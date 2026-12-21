//! Plain text (`text/plain`).
//!
//! Reader properties: `encoding` (default `UTF-8`). A leading UTF-8,
//! UTF-16 or UTF-32 byte order mark is dropped and chooses the encoding.
//! Input that is not valid in the encoding is an error at its byte offset.
//!
//! Writer properties: `encoding` (default `UTF-8`).
//! Scalars are written as their `as String` text, binaries as their UTF-8
//! text, which they must be (base64 or hex when their schema says
//! `base: "64"` or `"16"`),
//! regexes as their source,
//! `null` as nothing. Objects, arrays, ranges and functions are errors.

use lina_value::{Value, temporal};

use crate::encoding::{Charset, encode};
use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};
use crate::scalar::scalar_text;

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("encoding")];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("encoding")];

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let charset = match props.string("encoding")? {
        Some(name) => Charset::require(name)?,
        None => Charset::Utf8,
    };
    let text = crate::encoding::decode_strict(bytes, charset)?;
    // A long text is copied once more: the watch is called in between.
    props.progress().check(0)?;
    Ok(Value::from(&*text))
}

/// A binary's text: Base64 or hexadecimal when its schema says
/// `base: "64"` or `base: "16"`, otherwise its bytes, which MUST be UTF-8.
fn binary_text(value: &Value, bytes: &[u8]) -> Result<String> {
    match crate::scalar::binary_base(value).as_deref() {
        Some("64" | "16") => Ok(crate::scalar::binary_text(value, bytes)),
        _ => crate::scalar::binary_utf8(bytes).map(str::to_owned),
    }
}

/// `value as String` for scalars, as the text-based writers print them; a
/// zone at offset zero prints as `Z`. `None` for values without a text.
pub(crate) fn scalar_string(value: &Value) -> Option<String> {
    match value.plain() {
        Value::TimeZone(zone) => Some(match zone.iana_name() {
            Some("UTC") | None => match zone.to_fixed_offset() {
                Ok(offset) => temporal::format_offset(offset),
                Err(_) => temporal::format_time_zone(zone),
            },
            Some(_) => temporal::format_time_zone(zone),
        }),
        other => scalar_text(other).map(|text| text.into_owned()),
    }
}

/// The "cannot convert Kind `value` to Target" error, with the value
/// in single-line Lina syntax.
pub(crate) fn coercion_error(value: &Value, target: &str) -> FormatError {
    FormatError::new(format!(
        "cannot convert {} `{}` to {target}",
        value.type_name(),
        crate::literal::compact_text(value)
    ))
}

/// The text `text/plain` writes for a value.
fn text_of(value: &Value) -> Result<String> {
    let value = &*crate::scalar::with_temporal_format(value)?;
    Ok(match value.plain() {
        Value::Null => String::new(),
        Value::Binary(bytes) => binary_text(value, bytes)?,
        other => match other {
            Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
                return Err(FormatError::new(format!(
                    "cannot write {} as text",
                    crate::error::a(other.type_name())
                )));
            }
            Value::Number(_) if value.metadata().is_some() => {
                crate::scalar::formatted_scalar_text(value)
                    .map(|text| text.into_owned())
                    .unwrap_or_default()
            }
            _ => scalar_string(other).unwrap_or_default(),
        },
    })
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = match props.string("encoding")? {
        Some(name) => Charset::require(name)?,
        None => Charset::Utf8,
    };
    let text = text_of(value)?;
    Ok(match charset {
        _ if text.is_empty() => Vec::new(),
        Charset::Utf8 => text.into_bytes(),
        other => encode(&text, other)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_encoding_and_rejects_malformed_input() {
        let error = read(b"h\xc3\xa9\xffrest", &Properties::new()).unwrap_err();
        assert!(error.message.contains("not valid UTF-8"), "{error}");
        assert_eq!(error.location, Some(crate::Location::Offset(3)));
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        let value = read(b"caf\xe9 au lait", &latin1).unwrap();
        assert_eq!(value.as_str(), Some("caf\u{e9} au lait"));
        let value = read(b"\xEF\xBB\xBFhi", &Properties::new()).unwrap();
        assert_eq!(value.as_str(), Some("hi"));
        let value = read(&[0xFE, 0xFF, 0, b'h', 0, 0xE9], &Properties::new()).unwrap();
        assert_eq!(value.as_str(), Some("h\u{e9}"));
    }

    #[test]
    fn one_leading_byte_order_mark_is_consumed_per_read() {
        let props = Properties::new();
        let value = read(b"\xff\xfe\xff\xfeh\0i\0", &props).unwrap();
        assert_eq!(value.as_str(), Some("\u{feff}hi"));
        let bytes = write(&value, &props).unwrap();
        assert_eq!(bytes, b"\xef\xbb\xbfhi");
        assert_eq!(read(&bytes, &props).unwrap().as_str(), Some("hi"));
    }

    #[test]
    fn writes_scalars_and_rejects_containers() {
        let props = Properties::new();
        assert_eq!(write(&lina_value::NULL, &props).unwrap(), b"");
        assert_eq!(
            write(&Value::binary(b"hi".to_vec()), &props).unwrap(),
            b"hi"
        );
        assert!(write(&Value::array(vec![]), &props).is_err());
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        assert_eq!(write(&Value::from("\u{e9}"), &latin1).unwrap(), b"\xe9");
        let error = write(&Value::from("\u{20ac}"), &latin1).unwrap_err();
        assert!(error.message.contains("U+20AC"), "{error}");
    }
}
