//! Data format readers and writers for Lina.
//!
//! Every format reads bytes into a [`Value`] and writes a [`Value`] back to
//! bytes. Formats are chosen by MIME type (or a short id such as `json`),
//! never by file extension, and configured with reader and writer
//! properties in `input` and `output` directives. Unknown properties and values
//! of the wrong type are errors.
//!
//! ```
//! use lina_formats::{Properties, read, write};
//!
//! let value = read("application/json", br#"{"id": 12345678901234567890123}"#, &Properties::new())?;
//! let props = Properties::new().with("indent", false);
//! assert_eq!(write(&value, "json", &props)?, br#"{"id":12345678901234567890123}"#);
//! # Ok::<(), lina_formats::FormatError>(())
//! ```
//!
//! Readers never panic and never recurse without bound: nesting deeper than
//! [`MAX_DEPTH`] is an error. All readers run in linear time.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod codec;
mod error;
mod media;
mod props;
mod registry;
mod streaming;
mod watch;

pub mod encoding;
pub mod scalar;
pub use scalar::set_number_formatter;

pub mod binary;
pub mod csv;
pub mod javaprops;
pub mod json;
pub mod literal;
pub mod multipart;
pub mod ndjson;
pub mod text;
pub mod urlencoded;
pub mod xml;
pub mod yaml;

#[cfg(feature = "avro")]
pub mod avro;
#[cfg(feature = "xlsx")]
pub mod excel;
pub mod flatfile;
#[cfg(feature = "protobuf")]
pub mod protobuf;

use lina_value::{Key, Object, Value};

pub use codec::{Codec, RecordSink, RecordSource, codec, codec_for};
pub use error::{
    FormatError, Location, Result, format_name, index_segment, input_error_message, key_segment,
};
pub use props::{MAX_RESOURCE_SIZE, Properties, PropertyKind, PropertySpec, ResourceLoader};
pub use registry::{Format, FormatInfo, formats, resolve_mime};
pub use streaming::{RecordWriter, Records, read_records, read_records_at, streams_at};
pub use watch::ProgressWatch;

/// The deepest nesting of arrays, objects or elements a reader accepts,
/// and a writer writes.
pub const MAX_DEPTH: usize = 1000;

/// Reads `bytes` as the format named by `mime`, with reader properties
/// `props`.
pub fn read(mime: &str, bytes: &[u8], props: &Properties) -> Result<Value> {
    read_bytes(mime, bytes, props, false)
}

/// Reads a String that the host has already decoded. The encoding of a
/// text transport does not reinterpret its UTF-8 storage. An encoding
/// that describes data *inside* the text (form escapes or byte fields)
/// still applies.
pub fn read_text(mime: &str, text: &str, props: &Properties) -> Result<Value> {
    let info = require_mime(mime)?;
    let mut settings = media::Reader::new(mime, info, props)?;
    if !matches!(info.format, Format::UrlEncoded | Format::FlatFile) {
        if let Some(name) = settings.props.string("encoding")? {
            encoding::Charset::require(name)?;
            settings.props.to_mut().push("encoding", "UTF-8");
        } else if info.format == Format::Xml {
            // The declaration describes the original bytes too.
            settings.props.to_mut().push("encoding", "UTF-8");
        }
    }
    codec::codec(info.format)?.read(text.as_bytes(), &settings.props)
}

fn read_bytes(mime: &str, bytes: &[u8], props: &Properties, input: bool) -> Result<Value> {
    let info = require_mime(mime)?;
    let settings = media::Reader::new(mime, info, props)?;
    let decoded;
    let bytes = if let Some(charset) = settings.decode {
        decoded = encoding::decode_strict(bytes, charset)?;
        decoded.as_bytes()
    } else {
        bytes
    };
    if input && info.format == Format::Json {
        return json::read_input(bytes, &settings.props);
    }
    codec::codec(info.format)?.read(bytes, &settings.props)
}

/// Reads `bytes` bound as an input of a script. As [`read`], except that
/// JSON numbers keep the text they were written as, which the JSON writer
/// prints again when such a number is written unchanged (`1.50` stays
/// `1.50`; `1.50 + 0` is `1.5`).
pub fn read_input(mime: &str, bytes: &[u8], props: &Properties) -> Result<Value> {
    read_bytes(mime, bytes, props, true)
}

/// Reads an input from a stream, as [`read_input`] reads its bytes, for
/// the formats that need not hold the whole input while they read it
/// (JSON). `None` for the others: read their bytes and use [`read_input`].
pub fn read_input_from(
    mime: &str,
    reader: &mut dyn std::io::Read,
    props: &Properties,
) -> Option<Result<Value>> {
    let info = require_mime(mime).ok()?;
    if info.format != Format::Json {
        return None;
    }
    Some(media::Reader::new(mime, info, props).and_then(|settings| {
        if let Some(charset) = settings.decode {
            json::read_input_from(
                &mut encoding::Utf8Reader::strict(reader, charset),
                &settings.props,
            )
        } else {
            json::read_input_from(reader, &settings.props)
        }
    }))
}

/// Writes `value` as the format named by `mime`, with writer properties
/// `props`.
pub fn write(value: &Value, mime: &str, props: &Properties) -> Result<Vec<u8>> {
    let info = require_mime(mime)?;
    let props = &*media::writer(mime, info, props)?;
    if info.format == Format::Multipart {
        // The subtype written (`multipart/mixed`) comes from the MIME type.
        let base = mime.split(';').next().unwrap_or(mime).trim();
        let subtype = if base.contains('/') { base } else { info.mime };
        return multipart::write_with_mime(value, props, subtype);
    }
    codec::codec(info.format)?.write(value, props)
}

/// Sends the bytes that [`write()`] would return to `out`. UTF-8 JSON
/// streams in chunks. Other formats are buffered in full first.
/// On error, `out` may already have received part of the output.
pub fn write_to(
    value: &Value,
    mime: &str,
    props: &Properties,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let info = require_mime(mime)?;
    if info.format == Format::Multipart {
        let bytes = write(value, mime, props)?;
        return out
            .write_all(&bytes)
            .map_err(|error| FormatError::new(format!("cannot write the output: {error}")));
    }
    let props = media::writer(mime, info, props)?;
    codec::codec(info.format)?.write_to(value, &props, out)
}

/// Whether a host should return encoded bytes for `write`. UTF-8 and
/// US-ASCII output are always text, as is the ASCII output of form
/// encoding. Other charsets return bytes even for an all-ASCII document.
/// The writer validates the name, including format-specific code pages
/// such as IBM037 for a flat file.
pub fn writes_binary(mime: &str, props: &Properties) -> Result<bool> {
    let info = require_mime(mime)?;
    if info.format.is_binary() || info.format == Format::UrlEncoded {
        return Ok(info.format.is_binary());
    }
    let parameter = media::charset(mime, info, props);
    match props.string("encoding")?.or(parameter.as_deref()) {
        Some(name) => Ok(!matches!(
            encoding::Charset::lookup(name),
            Some(encoding::Charset::Utf8 | encoding::Charset::Ascii)
        )),
        None => Ok(false),
    }
}

/// Whether [`write_to`] passes the output on as it writes it: JSON in
/// UTF-8. Every other writer builds the whole document in memory first.
pub fn writes_as_it_goes(mime: &str, props: &Properties) -> bool {
    let Some(info) = resolve_mime(mime) else {
        return false;
    };
    let Ok(props) = media::writer(mime, info, props) else {
        return false;
    };
    info.format == Format::Json
        && match props.string("encoding") {
            Ok(None) => true,
            Ok(Some(name)) => encoding::Charset::require(name)
                .is_ok_and(|charset| charset == encoding::Charset::Utf8),
            Err(_) => false,
        }
}

/// The schema attached to a value read from an input: its
/// encoding and media type. `output application/lina` prints it as
/// `as Object {encoding: "UTF-8", mediaType: "application/json"}`; attach
/// it with [`Value::with_metadata`] where a host binds an input.
pub fn input_schema(mime: &str, props: &Properties) -> Result<Object> {
    let info = require_mime(mime)?;
    let parameter = media::charset(mime, info, props);
    let encoding = match props.string("encoding")?.or(parameter.as_deref()) {
        Some(name) => encoding::Charset::require(name)?.name(),
        None => "UTF-8",
    };
    let media_type = mime.split(';').next().unwrap_or(mime).trim();
    let media_type = if media_type.contains('/') {
        media_type
    } else {
        info.mime
    };
    Ok(Object::from_entries(vec![
        (Key::new("encoding"), Value::from(encoding)),
        (Key::new("mediaType"), Value::from(media_type)),
    ]))
}

fn require_mime(mime: &str) -> Result<&'static FormatInfo> {
    resolve_mime(mime).ok_or_else(|| unknown_format(mime))
}

/// Fails for a MIME type or format name no format handles.
pub fn check_mime(mime: &str) -> Result<()> {
    require_mime(mime).map(|_| ())
}

/// Checks the format and properties of an `input` (`writer` false) or
/// `output` directive before anything is read or written: the format must
/// exist, and each property must be one of its reader or writer
/// properties, with a value of the property's kind. Checks that need the
/// data, or a format's own limits, are left to reading and writing.
pub fn check_directive(mime: &str, props: &Properties, writer: bool) -> Result<()> {
    let info = require_mime(mime)?;
    if writer {
        props.validate(info.writer_properties, "writer", info.mime)
    } else {
        props.validate(info.reader_properties, "reader", info.mime)
    }
}

/// The error for an unknown MIME type (`application/x`) or format name
/// (`x`), with the list of the supported ones.
fn unknown_format(mime: &str) -> FormatError {
    let list = |names: &mut Vec<&str>| {
        names.sort_unstable();
        names.dedup();
        names
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    FormatError::new(if mime.contains('/') {
        let mut names: Vec<&str> = formats().iter().map(|info| info.mime).collect();
        format!(
            "unknown content type `{mime}`; supported content types are {}",
            list(&mut names)
        )
    } else {
        let mut names: Vec<&str> = formats().iter().map(|info| info.id).collect();
        format!(
            "unknown data format `{mime}`; supported formats are {}",
            list(&mut names)
        )
    })
}

/// The error for a format whose cargo feature is off. Such a format is not
/// in the registry, so this is reached only through a stale `Format`.
#[allow(dead_code)]
fn disabled(format: Format) -> FormatError {
    FormatError::new(format!("the {format:?} format is not built in"))
}

/// Builds the error for nesting deeper than [`MAX_DEPTH`].
/// Runs one level of a recursive writer, growing the stack when it runs
/// low: writers recurse up to [`MAX_DEPTH`] levels, more than a host
/// thread's stack may hold.
pub(crate) fn with_stack<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(64 * 1024, 1024 * 1024, f)
}

pub(crate) fn depth_error() -> FormatError {
    depth_error_at(MAX_DEPTH)
}

/// The error for nesting deeper than `limit`.
pub(crate) fn depth_error_at(limit: usize) -> FormatError {
    FormatError::new(format!("the data is nested more than {limit} levels deep"))
}
