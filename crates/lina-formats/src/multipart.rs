//! Multipart bodies (`multipart/form-data`, `multipart/mixed`, …).
//!
//! The value is an object `{preamble?: String, parts: {name: {headers:
//! {…}, content: …}, …}}`.
//!
//! Reader properties: `boundary` (without it, the boundary of the first
//! line that starts with `--`) and `defaultContentType`, the type of parts
//! without a `Content-Type` header (default `application/octet-stream`).
//! Boundary lines are those of RFC 2046: `--` and the boundary at the
//! start of the input or right after a CRLF, then optional spaces and
//! tabs, then CRLF; the closing line has `--` after the boundary and may
//! end the input. Any other line, such as `--B` after a bare LF, is
//! content. Header lines may end in CRLF, LF or CR. Non-blank lines before
//! the first boundary form the preamble, each stripped of trailing
//! whitespace and ended by `\n`; text after the closing boundary is
//! dropped. A part runs until the CRLF before the next boundary line. A
//! body without a closing boundary line, or that ends inside a part's
//! headers, is an error.
//!
//! A part is named by the `name` parameter of its Content-Disposition
//! header (header names match in any case), or `part<index>`. Headers keep
//! their order, case and repetitions. A header named exactly
//! `Content-Disposition` becomes an object of its non-empty parameters
//! followed by `subtype`. The content is read with the reader for its
//! Content-Type (JSON, XML, CSV, YAML, plain text, URL-encoded,
//! properties, Lina, nested multipart), passing the type's parameters as
//! reader properties when that reader has them and decoding `charset`;
//! other types give a binary. The content carries metadata `raw` (the
//! bytes), `encoding` (the charset, when given), `mediaType` (the header
//! value) and `mimeType` (the bare type).
//!
//! Writer properties: `boundary`: 1 to 70 characters from RFC 2046's set,
//! not ending in a space; without it, a random one that occurs in no part
//! is generated. A given boundary that occurs in a part is an error. Parts
//! without `content` are skipped; no remaining part is an error. Each part
//! is written as `--boundary`, its headers, a blank line and the content,
//! with CRLF line breaks, and the body ends with `--boundary--` and CRLF.
//! Content that was read from a multipart body (it has `raw` metadata) is
//! written back unchanged. Headers are written exactly as the part gives
//! them: in their order, with their case and repetitions. For `form-data`
//! a `Content-Disposition: form-data; name="<part>"` header is added after
//! them when the part has none, and for `multipart/related` a `Content-ID`
//! when the part has none. A `Content-Type` selects the writer for the
//! content (its parameters become writer properties; XML and YAML never
//! get a declaration); without one, or for other types, the content is
//! written as a binary.

use std::sync::Arc;

use lina_value::{Key, Number, Object, Value};

use crate::encoding::{Charset, decode_strict};
use crate::error::{FormatError, Result};
use crate::media::{parse_media_type, split_params, unquote};
use crate::props::{Properties, PropertyKind, PropertySpec};
use crate::registry::{Format, FormatInfo, resolve_mime};
use crate::watch::Progress;

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("boundary"),
    PropertySpec::string("defaultContentType"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("boundary")];

// ---------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------

/// A line of the input: its text range and where the next line starts.
struct Line {
    start: usize,
    end: usize,
    next: usize,
}

fn line_at(bytes: &[u8], start: usize) -> Option<Line> {
    if start >= bytes.len() {
        return None;
    }
    let rest = bytes.get(start..).unwrap_or_default();
    match memchr::memchr2(b'\n', b'\r', rest) {
        None => Some(Line {
            start,
            end: bytes.len(),
            next: bytes.len(),
        }),
        Some(offset) => {
            let end = start + offset;
            let crlf = bytes.get(end) == Some(&b'\r') && bytes.get(end + 1) == Some(&b'\n');
            Some(Line {
                start,
                end,
                next: end + if crlf { 2 } else { 1 },
            })
        }
    }
}

fn trim_end_blank(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .rposition(|&byte| byte != b' ' && byte != b'\t')
        .map_or(0, |index| index + 1);
    bytes.get(..end).unwrap_or_default()
}

/// The text of a preamble or header line, which MUST be UTF-8; `offset`
/// is where `bytes` start in the body.
fn text(bytes: &[u8], offset: usize) -> Result<String> {
    crate::encoding::utf8(bytes)
        .map(str::to_owned)
        .map_err(|cause| {
            FormatError::new("the multipart headers are not valid UTF-8").with_location(
                crate::Location::Offset((offset + cause.valid_up_to()) as u64),
            )
        })
}

/// A boundary, for messages.
fn shown(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A quoted string for a parameter value, with `\` before `"` and `\`.
fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        if matches!(ch, '"' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// The parameters of a Content-Disposition value, then its `subtype`.
fn disposition_object(value: &str) -> Object {
    let mut pieces = split_params(value).into_iter();
    let subtype = pieces.next().unwrap_or_default().trim().to_owned();
    let mut entries: Vec<(Key, Value)> = pieces
        .filter_map(|piece| {
            let (name, value) = piece.split_once('=')?;
            let value = unquote(value);
            (!value.is_empty()).then(|| (Key::new(name.trim()), Value::from(value)))
        })
        .collect();
    entries.push((Key::new("subtype"), Value::from(subtype)));
    Object::from_entries(entries)
}

fn disposition_name(value: &str) -> Option<String> {
    split_params(value).into_iter().skip(1).find_map(|piece| {
        let (name, value) = piece.split_once('=')?;
        let value = unquote(value);
        (name.trim().eq_ignore_ascii_case("name") && !value.is_empty()).then_some(value)
    })
}

/// The format that reads or writes a bare MIME type inside a multipart
/// body, if there is one.
fn part_format(mime: &str) -> Option<&'static FormatInfo> {
    resolve_mime(mime).filter(|info| {
        !matches!(
            info.format,
            Format::Ndjson | Format::Excel | Format::FlatFile | Format::Avro | Format::Protobuf
        )
    })
}

/// Converts media type parameters to the properties `specs` accept, the
/// following these rules: booleans are `true` only for `true`, numbers that do
/// not parse and unknown names are dropped.
fn params_to_props(params: &[(String, String)], specs: &[PropertySpec]) -> Properties {
    let mut props = Properties::new();
    for (name, value) in params {
        if name.eq_ignore_ascii_case("charset") {
            continue;
        }
        let Some(spec) = specs.iter().find(|spec| spec.name == name) else {
            continue;
        };
        match spec.kind {
            PropertyKind::Boolean => props.push(name.clone(), value == "true"),
            PropertyKind::Number => {
                if let Some(number) = Number::parse(value) {
                    props.push(name.clone(), Value::Number(number));
                }
            }
            PropertyKind::String | PropertyKind::Any => props.push(name.clone(), value.as_str()),
        }
    }
    props
}

/// The content of a part, read with the watch of the body's `outer`
/// properties, which is also called between the copies of a large part.
fn read_content(name: &str, bytes: &[u8], media_type: &str, outer: &Properties) -> Result<Value> {
    let progress = outer.progress();
    let parsed = parse_media_type(media_type);
    let charset = parsed
        .params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("charset"))
        .map(|(_, value)| value.clone());
    let mut metadata = vec![(Key::new("raw"), Value::binary(bytes))];
    if let Some(charset) = &charset {
        metadata.push((Key::new("encoding"), Value::from(charset.as_str())));
    }
    metadata.push((Key::new("mediaType"), Value::from(media_type)));
    metadata.push((Key::new("mimeType"), Value::from(parsed.mime.as_str())));
    let metadata = Object::from_entries(metadata);
    progress.check(0)?;
    let mut text_props = Properties::new();
    text_props.inherit_watch(outer);
    let value = match part_format(&parsed.mime) {
        None => Value::binary(bytes),
        Some(info) => match info.format {
            Format::Binary => Value::binary(bytes),
            Format::Text => match &charset {
                Some(name) => {
                    Value::from(decode_strict(bytes, Charset::require(name)?)?.into_owned())
                }
                None => crate::text::read(bytes, &text_props)?,
            },
            _ => {
                let mut props = params_to_props(&parsed.params, info.reader_properties);
                props.inherit_watch(outer);
                let mut transcoded = None;
                if let Some(name) = &charset {
                    let charset = Charset::require(name)?;
                    if info
                        .reader_properties
                        .iter()
                        .any(|spec| spec.name == "encoding")
                    {
                        props.push("encoding", name.as_str());
                    } else if charset != Charset::Utf8 {
                        transcoded = Some(decode_strict(bytes, charset)?.into_owned().into_bytes());
                    }
                }
                let input = transcoded.as_deref().unwrap_or(bytes);
                crate::read(info.mime, input, &props).map_err(|error| {
                    FormatError::new(format!(
                        "cannot read the part `{name}` as {}: {}",
                        crate::format_name(info.mime),
                        error.message
                    ))
                })?
            }
        },
    };
    Ok(value.with_metadata(metadata))
}

/// Finds the next delimiter line after `from`: the start of the line break
/// before it, where the line after it starts, and whether it closes the
/// body. Only line starts are compared, so the scan is linear.
fn find_delimiter(
    bytes: &[u8],
    from: usize,
    boundary: &[u8],
    progress: &Progress,
) -> Result<Option<(usize, usize, bool)>> {
    let mut index = from;
    while index < bytes.len() {
        let rest = bytes.get(index..).unwrap_or_default();
        let Some(offset) =
            progress.search(rest, index, |bytes| memchr::memchr2(b'\n', b'\r', bytes))?
        else {
            return Ok(None);
        };
        let break_start = index + offset;
        let crlf =
            bytes.get(break_start) == Some(&b'\r') && bytes.get(break_start + 1) == Some(&b'\n');
        let line_start = break_start + if crlf { 2 } else { 1 };
        // RFC 2046: a delimiter follows a CRLF.
        if crlf && let Some(found) = delimiter_at(bytes, line_start, boundary) {
            return Ok(Some((break_start, found.0, found.1)));
        }
        index = line_start;
    }
    Ok(None)
}

/// Checks for a delimiter line at `start`, as RFC 2046 defines it: the
/// boundary line (`--` and the boundary), `--` for the closing one,
/// spaces or tabs, and CRLF (or the end of the input after the closing
/// one). Gives where the next line starts and whether it closes the body.
fn delimiter_at(bytes: &[u8], start: usize, boundary: &[u8]) -> Option<(usize, bool)> {
    let rest = bytes.get(start..)?;
    if !rest.starts_with(boundary) {
        return None;
    }
    let mut index = start + boundary.len();
    let close = bytes.get(index..index + 2) == Some(b"--");
    if close {
        index += 2;
    }
    while matches!(bytes.get(index), Some(b' ' | b'\t')) {
        index += 1;
    }
    if bytes.get(index..index + 2) == Some(b"\r\n") {
        Some((index + 2, close))
    } else if close && index == bytes.len() {
        Some((index, true))
    } else {
        None
    }
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let given = props
        .string("boundary")?
        .map(|boundary| format!("--{boundary}").into_bytes());
    let default_type = props.string("defaultContentType")?.map_or_else(
        || "application/octet-stream".to_owned(),
        normalize_media_type,
    );
    // The preamble, up to the first boundary line: the `boundary`
    // property's, or else the first line that starts with `--`. A boundary
    // line starts the input or follows a CRLF, and ends with CRLF.
    let mut preamble = String::new();
    let mut position = 0;
    let mut after_crlf = true;
    let boundary = loop {
        let Some(line) = line_at(bytes, position) else {
            return Err(FormatError::new(match &given {
                Some(boundary) => format!(
                    "unexpected end of the input, expected the boundary line `{}` ended by CRLF",
                    shown(boundary)
                ),
                None => "unexpected end of the input, expected a boundary line starting with `--` and ended by CRLF".to_owned(),
            }));
        };
        position = line.next;
        let content = trim_end_blank(bytes.get(line.start..line.end).unwrap_or_default());
        let crlf = bytes.get(line.end..line.next) == Some(b"\r\n");
        let candidate = match &given {
            Some(boundary) => content == boundary.as_slice(),
            None => content.len() > 2 && content.starts_with(b"--"),
        };
        if candidate && after_crlf && crlf {
            break content.to_vec();
        }
        after_crlf = crlf;
        if !content.is_empty() {
            preamble.push_str(&text(content, line.start)?);
            preamble.push('\n');
        }
    };
    let mut parts: Vec<(Key, Value)> = Vec::new();
    let mut index = 0usize;
    let progress = props.progress();
    while position <= bytes.len() {
        progress.check(position)?;
        // Headers, up to a blank line.
        let mut headers: Vec<(String, String)> = Vec::new();
        let mut previous_terminator: &[u8] = b"\r\n";
        loop {
            let Some(line) = line_at(bytes, position) else {
                return Err(FormatError::new(format!(
                    "the multipart body ends inside the headers of part {}, before the closing boundary `{}--`",
                    index + 1,
                    shown(&boundary)
                )));
            };
            let content = bytes.get(line.start..line.end).unwrap_or_default();
            let terminator = bytes.get(line.end..line.next).unwrap_or_default();
            position = line.next;
            if content.is_empty() {
                break;
            }
            if matches!(content.first(), Some(b' ' | b'\t'))
                && let Some(last) = headers.last_mut()
            {
                last.1.push_str(&text(previous_terminator, line.end)?);
                last.1.push_str(&text(content, line.start)?);
                previous_terminator = terminator;
                continue;
            }
            previous_terminator = terminator;
            let line_text = text(content, line.start)?;
            match line_text.split_once(':') {
                Some((name, value)) => headers.push((
                    name.trim().to_owned(),
                    value.trim_start_matches([' ', '\t']).to_owned(),
                )),
                None => headers.push((line_text.clone(), line_text)),
            }
        }
        // The body, up to the next delimiter.
        let Some((end, next, last)) =
            find_delimiter_from_start(bytes, position, &boundary, &progress)?
        else {
            return Err(FormatError::new(format!(
                "the multipart body has no closing boundary: part {} runs to the end of the input without a line `{}--`",
                index + 1,
                shown(&boundary)
            )));
        };
        let body = bytes.get(position..end).unwrap_or_default();
        let name = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Content-Disposition"))
            .and_then(|(_, value)| disposition_name(value))
            .unwrap_or_else(|| format!("part{index}"));
        let media_type = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
            .map_or_else(|| default_type.clone(), |(_, value)| value.clone());
        let header_object = Object::from_entries(
            headers
                .iter()
                .map(|(name, value)| {
                    let value = if name == "Content-Disposition" {
                        Value::Object(disposition_object(value))
                    } else {
                        Value::from(value.as_str())
                    };
                    (Key::new(name.as_str()), value)
                })
                .collect(),
        );
        let content = read_content(&name, body, &media_type, props)?;
        parts.push((
            Key::new(name),
            Value::Object(Object::from_entries(vec![
                (Key::new("headers"), Value::Object(header_object)),
                (Key::new("content"), content),
            ])),
        ));
        index += 1;
        position = next;
        if last {
            break;
        }
    }
    let mut entries = Vec::new();
    if !preamble.is_empty() {
        entries.push((Key::new("preamble"), Value::from(preamble)));
    }
    entries.push((
        Key::new("parts"),
        Value::Object(Object::from_entries(parts)),
    ));
    Ok(Value::Object(Object::from_entries(entries)))
}

/// Like [`find_delimiter`], but a delimiter may also start the body.
fn find_delimiter_from_start(
    bytes: &[u8],
    from: usize,
    boundary: &[u8],
    progress: &Progress,
) -> Result<Option<(usize, usize, bool)>> {
    // An empty body: the delimiter right after the headers' blank line.
    if from >= 2
        && bytes.get(from - 2..from) == Some(b"\r\n")
        && let Some((next, last)) = delimiter_at(bytes, from, boundary)
    {
        return Ok(Some((from, next, last)));
    }
    find_delimiter(bytes, from, boundary, progress)
}

/// `type/subtype; a=b` as a parsed media type prints:
/// `type/subtype;a=b`.
fn normalize_media_type(value: &str) -> String {
    value
        .split(';')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(";")
}

// ---------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------

/// Header lines, written in the order they were added.
#[derive(Default)]
struct HeaderList {
    entries: Vec<(Arc<str>, String)>,
}

impl HeaderList {
    fn add(&mut self, name: Arc<str>, value: String) {
        self.entries.push((name, value));
    }

    fn write(&self, out: &mut Vec<u8>) {
        for (name, value) in &self.entries {
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(b": ");
            out.extend_from_slice(value.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    }
}

fn header_text(value: &Value) -> Result<String> {
    match value.plain() {
        Value::Null | Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
            Err(FormatError::new(format!(
                "cannot write {} as a header value",
                crate::error::a(value.type_name())
            )))
        }
        Value::Binary(bytes) => crate::scalar::binary_utf8(bytes).map(str::to_owned),
        other => Ok(crate::text::scalar_string(other).unwrap_or_default()),
    }
}

fn disposition_text(object: &Object, form_data: bool) -> Result<String> {
    // RFC 7578: every part of a form-data body is `form-data`.
    let mut out = match object.get("subtype") {
        Some(subtype) if !form_data => header_text(subtype)?,
        _ => String::from(if form_data { "form-data" } else { "inline" }),
    };
    for (key, value) in object.iter() {
        if &*key.name == "subtype" {
            continue;
        }
        out.push_str("; ");
        out.push_str(&key.name);
        out.push('=');
        out.push_str(&quote(&header_text(value)?));
    }
    Ok(out)
}

/// A header line must stay one line: a line break in its name or value
/// would end it and start another header, or the content.
fn check_header(name: &str, value: &str) -> Result<()> {
    let bad_name = name.is_empty()
        || name
            .chars()
            .any(|ch| ch == ':' || ch.is_ascii_whitespace() || ch.is_control());
    if bad_name {
        return Err(FormatError::new(format!(
            "`{}` is not a header name: a header name has no spaces, colons or control characters",
            name.escape_debug()
        )));
    }
    if value.contains(['\r', '\n']) {
        return Err(FormatError::new(format!(
            "the value of the header `{name}` has a line break, which would end the header: `{}`",
            value.escape_debug()
        )));
    }
    Ok(())
}

/// Writes the content of a part; `depth` counts the multipart bodies it is
/// nested in, and `outer` holds the bounds of the whole body.
fn write_content(
    content: &Value,
    media_type: Option<&str>,
    depth: usize,
    outer: &Properties,
) -> Result<Vec<u8>> {
    // Content read from a multipart body is written back as it was read.
    if let Some(Value::Binary(raw)) = content
        .metadata()
        .and_then(|metadata| metadata.get("raw"))
        .map(Value::plain)
    {
        return Ok(raw.to_vec());
    }
    let plain = content.plain().clone();
    let binary = |value: &Value| crate::binary::write(value, &Properties::new());
    let Some(media_type) = media_type else {
        return binary(&plain);
    };
    let parsed = parse_media_type(media_type);
    let Some(info) = part_format(&parsed.mime) else {
        return binary(&plain);
    };
    if info.format == Format::Binary {
        return binary(&plain);
    }
    let mut props = params_to_props(&parsed.params, info.writer_properties);
    if let Some((_, charset)) = parsed
        .params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("charset"))
        && info
            .writer_properties
            .iter()
            .any(|spec| spec.name == "encoding")
    {
        props.push("encoding", charset.as_str());
    }
    if matches!(info.format, Format::Xml | Format::Yaml) {
        props.push("writeDeclaration", false);
    }
    // A part is written within the bounds of the whole.
    props.inherit_watch(outer);
    if info.format == Format::Multipart {
        return write_nested(&plain, &props, &parsed.mime, depth + 1);
    }
    crate::write(&plain, info.mime, &props)
}

/// A generated boundary, made from the clock; `attempt` counts the ones
/// that occurred in the content already. A host without a clock fails.
fn random_boundary(attempt: u32) -> Result<String> {
    let now = lina_value::clock::now().ok_or_else(|| {
        FormatError::new(
            "generating a multipart boundary needs a clock, and this host has none; set the writer property `boundary`",
        )
    })?;
    let nanos = now
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let mixed =
        (nanos as u64 ^ u64::from(attempt).rotate_left(29)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    Ok(format!("lina-boundary-{mixed:016x}-{attempt}"))
}

/// Checks a `boundary` property against RFC 2046: 1 to 70 characters
/// from its set, not ending in a space.
fn check_boundary(boundary: &str) -> Result<()> {
    let allowed = |ch: char| ch.is_ascii_alphanumeric() || "'()+_,-./:=? ".contains(ch);
    if boundary.is_empty()
        || boundary.len() > 70
        || boundary.ends_with(' ')
        || !boundary.chars().all(allowed)
    {
        return Err(FormatError::new(format!(
            "`{boundary}` is not a valid value for the writer property `boundary`: expected 1 to 70 letters, digits or `'()+_,-./:=?` and spaces, not ending in a space"
        )));
    }
    Ok(())
}

/// Whether `bytes` holds a line that starts with `--` and `boundary`,
/// which a reader could take for a delimiter.
fn contains_boundary_line(bytes: &[u8], boundary: &str) -> bool {
    let mut needle = Vec::with_capacity(boundary.len() + 2);
    needle.extend_from_slice(b"--");
    needle.extend_from_slice(boundary.as_bytes());
    bytes
        .windows(needle.len())
        .enumerate()
        .any(|(index, window)| {
            window == needle.as_slice()
                && (index == 0 || matches!(bytes.get(index - 1), Some(b'\n' | b'\r')))
        })
}

/// The part objects, named, of a `parts` value.
fn named_parts(parts: &Value) -> Result<Vec<(String, Value)>> {
    match parts.plain() {
        Value::Object(object) => Ok(object
            .iter()
            .map(|(key, value)| (key.name.to_string(), value.clone()))
            .collect()),
        Value::Array(items) => Ok(items
            .iter()
            .enumerate()
            .map(|(index, value)| (format!("part{index}"), value.clone()))
            .collect()),
        _ => Err(crate::text::coercion_error(parts, "Object")),
    }
}

/// Writes a multipart body; `mime` selects form-data behaviour.
pub(crate) fn write_with_mime(value: &Value, props: &Properties, mime: &str) -> Result<Vec<u8>> {
    write_nested(value, props, mime, 0)
}

/// [`write_with_mime`] for a body nested in `depth` others: a part's content
/// can be a multipart body, as deep as the writers' nesting limit allows.
fn write_nested(value: &Value, props: &Properties, mime: &str, depth: usize) -> Result<Vec<u8>> {
    if depth > crate::MAX_DEPTH {
        return Err(crate::depth_error());
    }
    crate::with_stack(|| write_body(value, props, mime, depth))
}

fn write_body(value: &Value, props: &Properties, mime: &str, depth: usize) -> Result<Vec<u8>> {
    let fixed = props.string("boundary")?;
    if let Some(boundary) = fixed {
        check_boundary(boundary)?;
    }
    let form_data = mime.eq_ignore_ascii_case("multipart/form-data");
    let Value::Object(root) = value.plain() else {
        return Err(FormatError::new(format!(
            "cannot write {} as multipart data: expected an Object with `parts` and an optional `preamble`",
            crate::error::a(value.type_name())
        )));
    };
    let Some(parts) = root.get("parts") else {
        return Err(FormatError::new(
            "the multipart Object has no `parts` field",
        ));
    };
    let mut out = Vec::new();
    let mut written = 0usize;
    // Each part's name, header lines and content.
    let mut body: Vec<(String, Vec<u8>, Vec<u8>)> = Vec::new();
    for (name, part) in named_parts(parts)? {
        let Value::Object(part) = part.plain() else {
            return Err(crate::text::coercion_error(&part, "Object"));
        };
        let Some(content) = part.get("content") else {
            continue;
        };
        let mut headers = HeaderList::default();
        let mut given: Vec<(Arc<str>, Value)> = Vec::new();
        if let Some(header_value) = part.get("headers") {
            let Value::Object(header_object) = header_value.plain() else {
                return Err(crate::text::coercion_error(header_value, "Object"));
            };
            for (key, value) in header_object.iter() {
                given.push((key.name.clone(), value.clone()));
            }
        }
        let mut media_type = None;
        let mut has_disposition = false;
        let mut lines: Vec<(Arc<str>, String)> = Vec::new();
        for (header, value) in &given {
            let text = if &**header == "Content-Disposition" {
                has_disposition = true;
                match value.plain() {
                    Value::Object(object) => disposition_text(object, form_data)?,
                    _ => header_text(value)?,
                }
            } else {
                header_text(value)?
            };
            if &**header == "Content-Type" {
                if !text.contains('/') {
                    return Err(FormatError::new(format!(
                        "the part's `Content-Type` `{text}` has no subtype: expected a MIME type such as `text/plain`"
                    )));
                }
                media_type = Some(text.clone());
            }
            lines.push((header.clone(), text));
        }
        if form_data && !has_disposition {
            lines.push((
                Arc::from("Content-Disposition"),
                format!("form-data; name={}", quote(&name)),
            ));
        }
        // multipart/related parts are referenced by Content-ID; the writer
        // adds the part name when the part has none.
        if mime.eq_ignore_ascii_case("multipart/related")
            && !lines
                .iter()
                .any(|(header, _)| header.eq_ignore_ascii_case("Content-ID"))
        {
            lines.push((Arc::from("Content-ID"), name.to_string()));
        }
        for (header, text) in lines {
            check_header(&header, &text)?;
            headers.add(header, text);
        }
        let bytes = write_content(content, media_type.as_deref(), depth, props)?;
        let mut head = Vec::new();
        headers.write(&mut head);
        body.push((name, head, bytes));
        written += 1;
    }
    let preamble = match root.get("preamble") {
        Some(preamble) => header_text(preamble)?,
        None => String::new(),
    };
    // The boundary must not occur in the preamble or any part, or the body
    // would not read back: a fixed one is checked, a generated one chosen
    // to fit.
    let collides = |boundary: &str| {
        if contains_boundary_line(preamble.as_bytes(), boundary) {
            return Some("the preamble".to_owned());
        }
        body.iter()
            .find(|(_, head, bytes)| {
                contains_boundary_line(head, boundary) || contains_boundary_line(bytes, boundary)
            })
            .map(|(name, _, _)| format!("the part `{name}`"))
    };
    let boundary = match fixed {
        Some(boundary) => {
            if let Some(part) = collides(boundary) {
                return Err(FormatError::new(format!(
                    "the boundary `{boundary}` occurs in {part}, so the body would not read back; choose another `boundary`, or leave it out to have one generated"
                )));
            }
            boundary.to_owned()
        }
        None => {
            let mut attempt = 0u32;
            loop {
                let candidate = random_boundary(attempt)?;
                if collides(&candidate).is_none() {
                    break candidate;
                }
                attempt += 1;
            }
        }
    };
    if written == 0 {
        return Err(FormatError::new(
            "the multipart Object has no parts with `content`: expected at least one",
        ));
    }
    if !preamble.is_empty() {
        out.extend_from_slice(preamble.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    for (_, head, bytes) in &body {
        out.extend_from_slice(b"--");
        out.extend_from_slice(boundary.as_bytes());
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(head);
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(b"--\r\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_parts() {
        let body = b"pre\r\n--XB\r\nContent-Disposition: form-data; name=\"a\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--XB\r\n\r\nraw\r\n--XB--\r\nepilogue";
        let value = read(body, &Properties::new()).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.get("preamble").unwrap().as_str(), Some("pre\n"));
        let parts = object.get("parts").unwrap().as_object().unwrap();
        let a = parts.get("a").unwrap().as_object().unwrap();
        assert_eq!(a.get("content").unwrap().as_str(), Some("hello"));
        assert!(parts.get("part1").is_some());
        assert!(read(b"no boundary", &Properties::new()).is_err());
    }

    #[test]
    fn reads_only_rfc_2046_delimiters() {
        let props = Properties::new();
        // A `--B` line after a bare LF is content, not a delimiter, so the
        // closing boundary is missing.
        let lf = b"--B\r\nContent-Type: text/plain\r\n\r\nline1\n--B\nnot a boundary\r\n--B--\r\n";
        let value = read(lf, &props).unwrap();
        let part = value
            .as_object()
            .unwrap()
            .get("parts")
            .unwrap()
            .as_object()
            .unwrap();
        let content = part
            .get("part0")
            .unwrap()
            .as_object()
            .unwrap()
            .get("content")
            .unwrap();
        assert_eq!(content.as_str(), Some("line1\n--B\nnot a boundary"));
        assert!(read(b"--B\nX: 1\n\nbody\n--B--\n", &props).is_err());
        // A missing closing boundary is an error.
        let error = read(b"--B\r\n\r\nbody\r\n", &props).unwrap_err();
        assert!(error.message.contains("no closing boundary"), "{error}");
        // The `boundary` property names the boundary.
        let given = Properties::new().with("boundary", "B");
        let body = b"--A\r\n--B\r\n\r\nx\r\n--B--";
        let value = read(body, &given).unwrap();
        assert_eq!(
            value.as_object().unwrap().get("preamble").unwrap().as_str(),
            Some("--A\n")
        );
    }

    #[test]
    fn the_boundary_never_occurs_in_the_content() {
        let value = crate::json::read(
            br#"{"parts": {"t": {"headers": {"Content-Type": "text/plain"}, "content": "line1\n--B\nnot a boundary"}}}"#,
            &Properties::new(),
        )
        .unwrap();
        let fixed = Properties::new().with("boundary", "B");
        let error = write_with_mime(&value, &fixed, "multipart/mixed").unwrap_err();
        assert!(error.message.contains("occurs in the part `t`"), "{error}");
        // A generated boundary reads back.
        let bytes = write_with_mime(&value, &Properties::new(), "multipart/mixed").unwrap();
        let back = read(&bytes, &Properties::new()).unwrap();
        let parts = back
            .as_object()
            .unwrap()
            .get("parts")
            .unwrap()
            .as_object()
            .unwrap();
        let content = parts
            .get("part0")
            .unwrap()
            .as_object()
            .unwrap()
            .get("content")
            .unwrap();
        assert_eq!(content.as_str(), Some("line1\n--B\nnot a boundary"));
        // A boundary outside RFC 2046's limits is an error.
        for bad in ["", "a b ", "x\"y", &"x".repeat(71)] {
            let props = Properties::new().with("boundary", bad);
            assert!(
                write_with_mime(&value, &props, "multipart/mixed").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn writes_headers_in_the_given_order() {
        let value = crate::json::read(
            br#"{"parts": {"p": {"headers": {"X-A": "1", "Status": "s", "Content-Type": "text/plain", "X-A": "2"}, "content": "hi"}}}"#,
            &Properties::new(),
        )
        .unwrap();
        let mut props = Properties::new();
        props.push("boundary", "B");
        let out = write_with_mime(&value, &props, "multipart/form-data").unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "--B\r\nX-A: 1\r\nStatus: s\r\nContent-Type: text/plain\r\nX-A: 2\r\nContent-Disposition: form-data; name=\"p\"\r\n\r\nhi\r\n--B--\r\n"
        );
    }
}
