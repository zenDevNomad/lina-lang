//! The YAML writer.
//!
//! Layout: entries of a collection start at its indentation; an entry's
//! value follows on the same line (`key: value`, `- value`) when it is a
//! scalar or an empty collection (`{}`, `[]`). Scalars without a YAML type
//! of their own (dates, times, periods, binaries, regexes, …) are written as
//! their text. A non-empty collection under a key starts on the next line,
//! two spaces deeper; one in an array starts on the dash's line (`- a: 1`,
//! `- - 1`), its other entries two spaces deeper. There is never a trailing
//! newline, except the one a `|` block scalar ends with.
//!
//! A mapping has each key once, as YAML requires: a repeated key is an
//! error.
//!
//! Strings are plain when the reader would read them back as the same
//! string, double quoted otherwise, and literal block scalars (`|-` or `|`)
//! when they hold line breaks and nothing that needs escaping. Printable
//! characters are written as they are, in any script; only characters YAML
//! does not allow unescaped, and those the output charset lacks, are
//! escaped, which needs double quotes.

use std::borrow::Cow;

use lina_value::Value;

use super::resolve::looks_typed;
use crate::encoding::Charset;
use crate::error::{FormatError, Result};
use crate::json::SkipNull;
use crate::scalar::{scalar_text, with_temporal_format};
use crate::watch::Progress;

pub(crate) struct Options {
    pub declaration: bool,
    pub skip_null: SkipNull,
    /// The output charset: characters it lacks are escaped.
    pub charset: Charset,
    pub growth: Progress,
}

pub(crate) struct Writer<'o> {
    options: &'o Options,
    pub out: String,
    /// Why the host's watch stopped the writer. The recursive walk only
    /// tests it, so that its frames stay small in debug builds.
    stopped: Option<FormatError>,
}

/// How an entry's value is laid out.
enum Shape<'v> {
    /// On the entry's line.
    Inline,
    /// A non-empty collection on the following lines.
    Collection,
    /// `{}` or `[]` on the entry's line.
    Empty(&'static str),
    /// A scalar without a YAML type, as text on the entry's line.
    Text(Cow<'v, str>),
    /// A date or date-time, which may stay plain where a YAML 1.1 reader
    /// takes it for a timestamp.
    Timestamp(Cow<'v, str>),
}

impl<'o> Writer<'o> {
    pub(crate) fn new(options: &'o Options) -> Writer<'o> {
        Writer {
            options,
            out: String::new(),
            stopped: None,
        }
    }

    pub(crate) fn document(&mut self, value: &Value) -> Result<()> {
        if self.options.declaration {
            self.out.push_str("%YAML 1.2\n---\n");
        }
        match documents(value) {
            Some(items) => {
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        self.out.push_str("\n---\n");
                    }
                    self.root(item)?;
                }
            }
            None => self.root(value)?,
        }
        match self.stopped.take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn root(&mut self, value: &Value) -> Result<()> {
        match self.shape(value)? {
            Shape::Inline => self.inline(value, 2),
            Shape::Collection => self.collection(value, 0, 1)?,
            Shape::Empty(text) => self.out.push_str(text),
            Shape::Text(text) => write_str(&mut self.out, &text, 2, self.options.charset),
            Shape::Timestamp(text) => {
                write_scalar(&mut self.out, &text, 2, self.options.charset, true)
            }
        }
        Ok(())
    }

    fn shape<'v>(&self, value: &'v Value) -> Result<Shape<'v>> {
        let skip = self.options.skip_null;
        if let Cow::Owned(Value::String(text)) = &with_temporal_format(value)? {
            return Ok(Shape::Text(Cow::Owned(text.to_string())));
        }
        Ok(match value.plain() {
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Shape::Inline,
            Value::Array(items) => {
                if items.iter().any(|item| !(skip.arrays && item.is_null())) {
                    Shape::Collection
                } else {
                    Shape::Empty("[]")
                }
            }
            Value::Range(range) => {
                if range.is_empty() {
                    Shape::Empty("[]")
                } else {
                    Shape::Collection
                }
            }
            Value::Object(object) => {
                if object
                    .values()
                    .any(|entry| !(skip.objects && entry.is_null()))
                {
                    Shape::Collection
                } else {
                    Shape::Empty("{}")
                }
            }
            Value::Binary(bytes) => Shape::Text(Cow::Owned(binary_text(value, bytes))),
            // A zone at offset zero prints as `Z`.
            Value::TimeZone(_) => match crate::text::scalar_string(value) {
                Some(text) => Shape::Text(Cow::Owned(text)),
                None => Shape::Empty("null"),
            },
            Value::Function(_) => {
                return Err(FormatError::new("cannot write a Function as YAML"));
            }
            Value::Date(_) | Value::DateTime(_) | Value::LocalDateTime(_) => {
                Shape::Timestamp(scalar_text(value.plain()).unwrap_or_default())
            }
            other => match scalar_text(other) {
                Some(text) => Shape::Text(text),
                None => {
                    return Err(FormatError::new(format!(
                        "cannot write {} as YAML",
                        crate::error::a(other.type_name())
                    )));
                }
            },
        })
    }

    /// Writes a string, number, boolean or null at the current position;
    /// block scalar lines are indented by `indent`.
    fn inline(&mut self, value: &Value, indent: usize) {
        match value.plain() {
            Value::Null => self.out.push_str("null"),
            Value::Bool(true) => self.out.push_str("true"),
            Value::Bool(false) => self.out.push_str("false"),
            Value::Number(number) => self.out.push_str(&number.to_canonical_string()),
            Value::String(text) => write_str(&mut self.out, text, indent, self.options.charset),
            _ => {}
        }
    }

    /// Writes the entries of a non-empty collection, each on its own line
    /// at `indent`; the first starts at the current position.
    fn collection(&mut self, value: &Value, indent: usize, depth: usize) -> Result<()> {
        if depth > crate::MAX_DEPTH || self.stopped.is_some() {
            return Err(self.stop_error());
        }
        crate::with_stack(|| self.collection_entries(value, indent, depth))
    }

    fn collection_entries(&mut self, value: &Value, indent: usize, depth: usize) -> Result<()> {
        let skip = self.options.skip_null;
        let mut first = true;
        match value.plain() {
            Value::Array(items) => {
                for item in items.iter() {
                    if skip.arrays && item.is_null() {
                        continue;
                    }
                    if self.line_start(&mut first, indent) {
                        break;
                    }
                    self.out.push('-');
                    self.child_of(item, indent, depth, true)?;
                }
            }
            Value::Range(range) => {
                for item in range.iter() {
                    if self.line_start(&mut first, indent) {
                        break;
                    }
                    self.out.push_str("- ");
                    self.out.push_str(&item.to_string());
                }
            }
            Value::Object(object) => {
                // YAML keys are unique: a reader refuses a repeated one, or
                // keeps only one of its values.
                let mut seen = std::collections::HashSet::with_capacity(object.len());
                for (key, entry) in object.iter() {
                    if skip.objects && entry.is_null() {
                        continue;
                    }
                    if !seen.insert(&*key.name) {
                        return Err(FormatError::new(format!(
                            "cannot write the key `{}` twice in a YAML mapping: YAML keys are unique; put the values in an array instead",
                            key.name
                        )));
                    }
                    if self.line_start(&mut first, indent) {
                        break;
                    }
                    let mut written = String::new();
                    write_key(&mut written, &key.name, self.options.charset);
                    if written.chars().count() > MAX_IMPLICIT_KEY {
                        // Too long for an implicit key: an explicit `? key`
                        // with the `:` on the next line.
                        self.out.push_str("? ");
                        self.out.push_str(&written);
                        self.out.push('\n');
                        push_spaces(&mut self.out, indent);
                    } else {
                        self.out.push_str(&written);
                    }
                    self.out.push(':');
                    self.child_of(entry, indent, depth, false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Starts the line of an entry; true when the host's watch stopped
    /// the writer.
    fn line_start(&mut self, first: &mut bool, indent: usize) -> bool {
        if !*first {
            self.out.push('\n');
            push_spaces(&mut self.out, indent);
        }
        *first = false;
        self.watch()
    }

    #[inline(never)]
    fn watch(&mut self) -> bool {
        if self.stopped.is_none()
            && let Err(error) = self.options.growth.check(self.out.len())
        {
            self.stopped = Some(error);
        }
        self.stopped.is_some()
    }

    #[inline(never)]
    fn stop_error(&mut self) -> FormatError {
        self.stopped.take().unwrap_or_else(crate::depth_error)
    }

    /// Writes the value of an entry whose key or dash is at `indent`. A
    /// collection in an array (`in_array`) starts on the dash's line.
    fn child_of(
        &mut self,
        value: &Value,
        indent: usize,
        depth: usize,
        in_array: bool,
    ) -> Result<()> {
        let inner = indent + 2;
        match self.shape(value)? {
            Shape::Inline => {
                self.out.push(' ');
                self.inline(value, inner);
            }
            Shape::Collection => {
                if in_array {
                    self.out.push(' ');
                } else {
                    self.out.push('\n');
                    push_spaces(&mut self.out, inner);
                }
                self.collection(value, inner, depth + 1)?;
            }
            Shape::Empty(text) => {
                self.out.push(' ');
                self.out.push_str(text);
            }
            Shape::Text(text) => {
                self.out.push(' ');
                write_str(&mut self.out, &text, inner, self.options.charset);
            }
            Shape::Timestamp(text) => {
                self.out.push(' ');
                write_scalar(&mut self.out, &text, inner, self.options.charset, true);
            }
        }
        Ok(())
    }
}

/// The items of a top-level array marked as a multi-document stream (the
/// reader marks streams of several documents with `documents: true`).
fn documents(value: &Value) -> Option<&[Value]> {
    let marked = value
        .metadata()
        .and_then(|metadata| metadata.get("documents"))
        .is_some_and(|flag| matches!(flag.plain(), Value::Bool(true)));
    if marked { value.as_array() } else { None }
}

/// A binary's text: Base64, or hexadecimal when its schema says
/// `base: "16"`.
fn binary_text(value: &Value, bytes: &[u8]) -> String {
    crate::scalar::binary_text(value, bytes)
}

fn push_spaces(out: &mut String, count: usize) {
    out.extend(std::iter::repeat_n(' ', count));
}

/// Characters that must be escaped, so that a string holding one is
/// written double quoted: the characters outside YAML's printable set (C0
/// controls but tab and line feed, DEL, C1 controls, U+FFFE, U+FFFF), and
/// those that some readers take for line breaks or a byte order mark
/// (NEL, U+2028, U+2029, U+FEFF).
fn needs_escape(ch: char) -> bool {
    matches!(ch,
        '\u{0}'..='\u{8}'
            | '\u{b}'..='\u{1f}'
            | '\u{7f}'..='\u{9f}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{feff}'
            | '\u{fffe}'
            | '\u{ffff}')
}

/// The longest key, as written, that YAML allows as an implicit key
/// (`key: value`); longer keys are written as explicit keys (`? key`).
const MAX_IMPLICIT_KEY: usize = 1024;

/// Writes a mapping key: plain when it can be, otherwise double quoted.
/// A key is never a block scalar, which YAML does not allow as an
/// implicit key, so a key with a line break is double quoted.
fn write_key(out: &mut String, text: &str, charset: Charset) {
    let escape = |ch: char| needs_escape(ch) || !charset.can_encode(ch);
    if !text.contains('\n') && !text.chars().any(escape) && plain_allowed(text, false) {
        out.push_str(text);
    } else {
        write_quoted(out, text, escape);
    }
}

/// Writes `text` as a plain, double-quoted or literal block scalar; block
/// scalar lines are indented by `indent`. Characters `charset` lacks are
/// escaped.
pub(crate) fn write_str(out: &mut String, text: &str, indent: usize, charset: Charset) {
    write_scalar(out, text, indent, charset, false);
}

/// [`write_str`]; `timestamp` lets text that a YAML 1.1 reader takes for
/// a timestamp stay plain, for the text of a date or date-time.
fn write_scalar(out: &mut String, text: &str, indent: usize, charset: Charset, timestamp: bool) {
    let escape = |ch: char| needs_escape(ch) || !charset.can_encode(ch);
    if text.chars().any(escape) {
        write_quoted(out, text, escape);
    } else if text.contains('\n') {
        if literal_allowed(text) {
            write_literal(out, text, indent);
        } else {
            write_quoted(out, text, escape);
        }
    } else if plain_allowed(text, timestamp) {
        out.push_str(text);
    } else {
        write_quoted(out, text, escape);
    }
}

/// Whether a string with line breaks (and nothing that needs escaping)
/// can be a literal block scalar. It cannot when its first line that is
/// not empty starts with a space or tab (the reader takes the indentation
/// of the block from that line), when it ends with more than one line
/// break, or when it holds nothing but tabs and line breaks after an
/// optional leading indicator character.
fn literal_allowed(text: &str) -> bool {
    let first_line = text.split('\n').find(|line| !line.is_empty());
    if first_line.is_some_and(|line| line.starts_with([' ', '\t'])) || text.ends_with("\n\n") {
        return false;
    }
    let mut chars = text.chars();
    let rest = match chars.next() {
        Some(first) if is_indicator(first) => chars.as_str(),
        _ => text,
    };
    !rest.chars().all(|ch| matches!(ch, '\t' | '\n'))
}

/// Indicator characters that may never start a plain scalar.
fn is_indicator(ch: char) -> bool {
    matches!(
        ch,
        '#' | '&'
            | '*'
            | '!'
            | '|'
            | '>'
            | '\''
            | '"'
            | '%'
            | '@'
            | '`'
            | '['
            | ']'
            | '{'
            | '}'
            | ','
    )
}

/// What the writer treats as a separating space next to `:`, `#`, `-` and
/// `?`: the space, and, to be safe with readers that count them, the other
/// Unicode space separators.
fn is_separator(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

fn write_literal(out: &mut String, text: &str, indent: usize) {
    let (body, keep) = match text.strip_suffix('\n') {
        Some(body) => (body, true),
        None => (text, false),
    };
    out.push_str(if keep { "|" } else { "|-" });
    for line in body.split('\n') {
        out.push('\n');
        if !line.is_empty() {
            push_spaces(out, indent);
            out.push_str(line);
        }
    }
    if keep {
        out.push('\n');
    }
}

/// Whether a single-line string can be written plain: whether YAML 1.2
/// reads it as a plain scalar (`ns-plain-one-line`) holding the same text,
/// and the reader resolves that scalar to a string. It cannot be plain
/// when it
/// - is empty, looks like null, a boolean or a number, or is `<<`, which
///   would be a merge key;
/// - starts with a document marker, `---` or `...` alone or before a space
///   or tab;
/// - starts with an indicator, or with `-`, `?` or `:` that no other
///   character than a space follows (`-`, `? x`);
/// - starts or ends with a space, or holds a tab;
/// - holds `:` before a space or at its end (`a: b`, `a:`), or `#` after a
///   space (`a #b`).
fn plain_allowed(text: &str, timestamp: bool) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    if looks_typed(text)
        || typed_in_yaml_1_1(text, timestamp)
        || text == "<<"
        || is_document_marker(text)
        || is_indicator(first)
    {
        return false;
    }
    let mut previous: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let next = chars.peek().copied();
        let at_start = previous.is_none();
        let blocked = match ch {
            '\t' => true,
            ' ' => at_start || next.is_none(),
            '-' | '?' if at_start => next.is_none_or(is_separator),
            ':' => next.is_none_or(is_separator),
            '#' => previous.is_some_and(is_separator),
            _ => false,
        };
        if blocked {
            return false;
        }
        previous = Some(ch);
    }
    true
}

/// Whether a YAML 1.1 reader (PyYAML, SnakeYAML 1.x, go-yaml v2, …) takes
/// the plain scalar `text` for something other than the string that a YAML
/// 1.2 reader reads: a Boolean (`yes`, `NO`, `on`, `y`), a number with
/// `_` separators, a binary or sexagesimal number (`0b101`, `12:30`), the
/// value key `=`, or, unless `timestamp` allows it, a timestamp
/// (`2024-01-01`). Text of the forms these resolve, `_` and `:` with
/// digits, is caught a little more widely than YAML 1.1 types it, which
/// only quotes it.
fn typed_in_yaml_1_1(text: &str, timestamp: bool) -> bool {
    const BOOLEANS: &[&str] = &[
        "y", "Y", "yes", "Yes", "YES", "n", "N", "no", "No", "NO", "on", "On", "ON", "off", "Off",
        "OFF",
    ];
    if BOOLEANS.contains(&text) || text == "=" {
        return true;
    }
    let bytes = text.as_bytes();
    let body = match bytes.first() {
        Some(b'-' | b'+') => &bytes[1..],
        _ => bytes,
    };
    if is_sexagesimal(body) {
        return true;
    }
    // A number with `_` separators, in any base.
    let starts_numeric = body
        .first()
        .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.');
    let numeric = |byte: &u8| {
        byte.is_ascii_hexdigit() || matches!(byte, b'_' | b'.' | b'+' | b'-' | b'x' | b'o' | b'b')
    };
    if starts_numeric && body.contains(&b'_') && body.iter().all(numeric) {
        return true;
    }
    if let Some(digits) = body.strip_prefix(b"0b")
        && !digits.is_empty()
        && digits.iter().all(|byte| matches!(byte, b'0' | b'1' | b'_'))
    {
        return true;
    }
    !timestamp
        && bytes.len() >= 6
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5].is_ascii_digit()
}

/// YAML 1.1's base 60 numbers, without the sign:
/// `[0-9][0-9_]*(:[0-5]?[0-9])+(\.[0-9_]*)?` (`12:30`, `1:20:30.5`).
fn is_sexagesimal(body: &[u8]) -> bool {
    let (whole, fraction) = match body.iter().position(|byte| *byte == b'.') {
        Some(dot) => (&body[..dot], Some(&body[dot + 1..])),
        None => (body, None),
    };
    let mut parts = whole.split(|byte| *byte == b':');
    let first = parts.next().unwrap_or_default();
    let mut count = 0;
    let groups_ok = parts.all(|part| {
        count += 1;
        match part {
            [digit] => digit.is_ascii_digit(),
            [tens, digit] => matches!(tens, b'0'..=b'5') && digit.is_ascii_digit(),
            _ => false,
        }
    });
    count > 0
        && groups_ok
        && first.first().is_some_and(u8::is_ascii_digit)
        && first
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'_')
        && fraction.is_none_or(|digits| {
            digits
                .iter()
                .all(|byte| byte.is_ascii_digit() || *byte == b'_')
        })
}

/// Whether `text` starts with a document marker, which a reader takes for
/// the start or end of a document when it begins a line: `---` or `...`,
/// alone or before a space or tab.
fn is_document_marker(text: &str) -> bool {
    (text.starts_with("---") || text.starts_with("..."))
        && text[3..]
            .chars()
            .next()
            .is_none_or(|ch| matches!(ch, ' ' | '\t'))
}

/// Writes a double-quoted scalar: `"` and `\` escaped, `\b \t \n \f \r`,
/// the characters `escape` selects as `\xXX`, `\uXXXX` or `\UXXXXXXXX`,
/// and everything else as it is.
fn write_quoted(out: &mut String, text: &str, escape: impl Fn(char) -> bool) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            _ if escape(ch) => {
                let code = u32::from(ch);
                out.push_str(&match code {
                    0..=0xFF => format!("\\x{code:02X}"),
                    0x100..=0xFFFF => format!("\\u{code:04X}"),
                    _ => format!("\\U{code:08X}"),
                });
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalar(text: &str) -> String {
        let mut out = String::new();
        write_str(&mut out, text, 2, Charset::Utf8);
        out
    }

    fn latin1(text: &str) -> String {
        let mut out = String::new();
        write_str(&mut out, text, 2, Charset::Latin1);
        out
    }

    #[test]
    fn quotes_when_needed() {
        assert_eq!(scalar("yes"), "\"yes\"");
        assert_eq!(scalar("true"), "\"true\"");
        assert_eq!(scalar("123"), "\"123\"");
        assert_eq!(scalar(".5"), "\".5\"");
        assert_eq!(scalar("tRuE"), "\"tRuE\"");
        assert_eq!(scalar("0o17"), "\"0o17\"");
        assert_eq!(scalar(".inf"), "\".inf\"");
        assert_eq!(scalar("0X1F"), "0X1F");
        assert_eq!(scalar("a: b"), "\"a: b\"");
        assert_eq!(scalar("a:"), "\"a:\"");
        assert_eq!(scalar("-"), "\"-\"");
        assert_eq!(scalar("é"), "é");
        assert_eq!(scalar(" é"), "\" é\"");
        assert_eq!(scalar("😀"), "😀");
        assert_eq!(scalar("x 😀 ü"), "x 😀 ü");
        assert_eq!(scalar("a\\b: c"), "\"a\\\\b: c\"");
        assert_eq!(scalar("a:\\b"), "a:\\b");
        assert_eq!(scalar("a\u{85}b"), "\"a\\x85b\"");
        assert_eq!(scalar("a\u{1}b"), "\"a\\x01b\"");
        assert_eq!(scalar("\u{feff}x"), "\"\\uFEFFx\"");
        assert_eq!(scalar(""), "\"\"");
    }

    #[test]
    fn quotes_indicators_and_document_markers() {
        for text in [
            "?", ":", "-", "::", "? x", ": x", "- x", "-\u{a0}x", "---", "...", "--- x", "... x",
            "---\tx", "#c", "a #c", "a: b", "k:", "&a", "*a", "!t", "|", ">", "%TAG", "@x", "`t`",
            "[1]", "{a}", ",", "'q'", "\"", " a", "a ", " ", "x\ty", "<<", "~", "null", "False",
            "-1.5", "0o7", "+1", ".NaN",
        ] {
            assert!(
                scalar(text).starts_with('"'),
                "{text:?} is written {}",
                scalar(text)
            );
        }
        for text in [
            "?x",
            ":x",
            "-x",
            "a:b",
            "a::b",
            "a#b",
            "a-",
            "a?",
            "----",
            "...x",
            "--x",
            "a ---",
            "x...",
            "a - b",
            "a ? b",
            "0X1F",
            "\u{1F600}",
        ] {
            assert_eq!(scalar(text), text);
        }
    }

    #[test]
    fn quotes_what_yaml_1_1_types() {
        for text in [
            "yes",
            "NO",
            "on",
            "Off",
            "y",
            "N",
            "=",
            "1_000",
            "+1_0.5",
            "12:30",
            "-1:20:30.5",
            "0b101",
            "0b1_0",
            "2024-01-01",
            "2024-1-1",
            "2024-01-01T10:00:00Z",
            "2001-12-14 21:59",
            ".5_0",
        ] {
            assert!(
                scalar(text).starts_with('"'),
                "{text:?} is written {}",
                scalar(text)
            );
        }
        for text in [
            "yesno",
            "Yes!",
            "10:00 PM",
            "a_b",
            "1-2",
            "12a",
            "x:1",
            "0b",
            "0b12",
            "10.0.0.1:8080",
            "12:60",
            "1:2:345",
            "a1_0",
        ] {
            assert_eq!(scalar(text), text);
        }
        let mut out = String::new();
        write_scalar(&mut out, "2024-01-01", 2, Charset::Utf8, true);
        assert_eq!(out, "2024-01-01");
    }

    #[test]
    fn writes_keys_on_one_line() {
        let key = |text: &str| {
            let mut out = String::new();
            write_key(&mut out, text, Charset::Utf8);
            out
        };
        assert_eq!(key("a\nb"), "\"a\\nb\"");
        assert_eq!(key("a\n"), "\"a\\n\"");
        assert_eq!(key("--- x"), "\"--- x\"");
        assert_eq!(key("a"), "a");
    }

    #[test]
    fn escapes_what_the_charset_lacks() {
        assert_eq!(latin1("café"), "café");
        assert_eq!(latin1("€ 😀"), "\"\\u20AC \\U0001F600\"");
        assert_eq!(latin1("a\n€"), "\"a\\n\\u20AC\"");
    }

    #[test]
    fn writes_literal_blocks() {
        assert_eq!(scalar("a\nb"), "|-\n  a\n  b");
        assert_eq!(scalar("a\n"), "|\n  a\n");
        assert_eq!(scalar("\na"), "|-\n\n  a");
        assert_eq!(scalar("\n a"), "\"\\n a\"");
        assert_eq!(scalar("\n\ta\nb"), "\"\\n\\ta\\nb\"");
        assert_eq!(scalar("a\n b"), "|-\n  a\n   b");
        assert_eq!(scalar("a\n\n"), "\"a\\n\\n\"");
        assert_eq!(scalar("\t\n"), "\"\\t\\n\"");
        assert_eq!(scalar("a\r\nb"), "\"a\\r\\nb\"");
    }
}
