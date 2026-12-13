//! URL-encoded forms (`application/x-www-form-urlencoded`).
//!
//! The `encoding` property, on both sides, is the charset of the bytes
//! behind `%XX` escapes (default `UTF-8`); `UTF-16` means big endian
//! without a byte order mark. The form text itself is ASCII.
//!
//! Reader: the input must be valid UTF-8; one leading byte order mark is
//! skipped. It is split at `&`, and empty pieces (from `&&` or a leading
//! or trailing `&`) are skipped; each piece splits at its first `=` into a
//! key and a value, and a piece without `=` has a `null` value. In keys
//! and values `+` is a space and each run of `%XX` escapes is decoded in
//! `encoding`; an escape without two hexadecimal digits, and escaped bytes
//! that are not valid in the charset, are errors at their offset. Repeated
//! keys stay repeated, in input order.
//!
//! Writer: the value must be an object. Each entry becomes `key=value`,
//! joined by `&`; a `null` value writes the key alone, an array writes one
//! pair per item, and objects (or nested arrays) are errors. In keys and
//! values ASCII letters, digits and `.-*_` stay, a space becomes `+`, and
//! every other character becomes `%XX` escapes of its bytes in
//! `encoding`; a character the charset lacks is an error. The output is
//! the ASCII bytes of that text, whatever the charset.

use lina_value::Value;

use crate::encoding::{Charset, decode_strict_without_bom, encode};
use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("encoding")];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("encoding")];

/// The charset of the escaped bytes: `encoding`, UTF-8 by default. UTF-16
/// escapes are big endian and carry no byte order mark.
fn escape_charset(props: &Properties) -> Result<Charset> {
    Ok(match props.string("encoding")? {
        Some(name) => match Charset::require(name)? {
            Charset::Utf16 => Charset::Utf16Be,
            other => other,
        },
        None => Charset::Utf8,
    })
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let charset = escape_charset(props)?;
    let skipped = if bytes.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    let text = crate::encoding::utf8(&bytes[skipped..]).map_err(|error| {
        FormatError::new("the input is not valid UTF-8").with_location(crate::Location::Offset(
            (skipped + error.valid_up_to()) as u64,
        ))
    })?;
    let mut entries = Vec::new();
    let mut offset = skipped;
    let progress = props.progress();
    for piece in text.split('&') {
        progress.check(offset)?;
        let start = offset;
        offset += piece.len() + 1;
        if piece.is_empty() {
            continue;
        }
        let (key, value) = match piece.split_once('=') {
            Some((key, value)) => (key, Some(value)),
            None => (piece, None),
        };
        let key = decode_component(key, start, charset)?;
        let value = match value {
            Some(value) => {
                Value::from(decode_component(value, start + key_length(piece), charset)?)
            }
            None => Value::Null,
        };
        entries.push((lina_value::Key::new(key), value));
    }
    Ok(Value::Object(lina_value::Object::from_entries(entries)))
}

/// The offset of a pair's value: after its key and `=`.
fn key_length(piece: &str) -> usize {
    piece.find('=').map_or(piece.len(), |index| index + 1)
}

/// Decodes a key or value that starts at byte `base` of the input: `+` is
/// a space, and each run of `%XX` escapes is decoded in `charset`. An
/// escape without two hexadecimal digits, and escapes that are not valid
/// in the charset, are errors at their offset.
fn decode_component(text: &str, base: usize, charset: Charset) -> Result<String> {
    let at = |index: usize, message: &str| {
        FormatError::new(message).with_location(crate::Location::Offset((base + index) as u64))
    };
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    let mut start = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push_str(&text[start..index]);
                out.push(' ');
                index += 1;
                start = index;
            }
            b'%' => {
                out.push_str(&text[start..index]);
                let run = index;
                let mut decoded = Vec::new();
                while bytes.get(index) == Some(&b'%') {
                    let digits = bytes.get(index + 1..index + 3).and_then(|pair| {
                        let high = char::from(pair[0]).to_digit(16)?;
                        let low = char::from(pair[1]).to_digit(16)?;
                        u8::try_from(high * 16 + low).ok()
                    });
                    let Some(byte) = digits else {
                        return Err(at(
                            index,
                            "invalid escape: expected two hexadecimal digits after `%`",
                        ));
                    };
                    decoded.push(byte);
                    index += 3;
                }
                match decode_strict_without_bom(&decoded, charset, 0) {
                    Ok(decoded) => out.push_str(&decoded),
                    Err(error) => {
                        let bad = match error.location {
                            Some(crate::Location::Offset(offset)) => offset as usize,
                            _ => 0,
                        };
                        return Err(at(
                            run + bad * 3,
                            &format!(
                                "invalid escape: the escaped bytes are not {}",
                                charset.name()
                            ),
                        ));
                    }
                }
                start = index;
            }
            _ => index += 1,
        }
    }
    out.push_str(&text[start..]);
    Ok(out)
}

/// Appends a key or value: ASCII letters, digits and `.-*_` as they are,
/// a space as `+`, and every other character as `%XX` escapes of its bytes
/// in `charset`. A character the charset lacks is an error.
fn encode_component(out: &mut String, text: &str, charset: Charset) -> Result<()> {
    let mut pending = String::new();
    let flush = |pending: &mut String, out: &mut String| -> Result<()> {
        if !pending.is_empty() {
            for byte in encode(pending, charset)? {
                out.push_str(&format!("%{byte:02X}"));
            }
            pending.clear();
        }
        Ok(())
    };
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '*' | '_') {
            flush(&mut pending, out)?;
            out.push(ch);
        } else if ch == ' ' {
            flush(&mut pending, out)?;
            out.push('+');
        } else {
            pending.push(ch);
        }
    }
    flush(&mut pending, out)
}

/// The text of a form value, or an error for values without one.
fn value_text(value: &Value) -> Result<String> {
    match value.plain() {
        Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
            Err(FormatError::new(format!(
                "cannot write {} as a URL-encoded form value",
                crate::error::a(value.type_name())
            )))
        }
        Value::Binary(bytes) => Ok(crate::scalar::binary_text(value, bytes)),
        other => Ok(crate::text::scalar_string(other).unwrap_or_default()),
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = escape_charset(props)?;
    let Value::Object(object) = value.plain() else {
        return Err(crate::text::coercion_error(value, "Object"));
    };
    let growth = props.progress();
    let mut out = String::new();
    let pair = |out: &mut String, key: &str, value: &Value| -> Result<()> {
        growth.check(out.len())?;
        if !out.is_empty() {
            out.push('&');
        }
        encode_component(out, key, charset)?;
        if !value.is_null() {
            out.push('=');
            encode_component(out, &value_text(value)?, charset)?;
        }
        Ok(())
    };
    for (key, value) in object.iter() {
        match value.plain() {
            Value::Array(items) => {
                for item in items.iter() {
                    pair(&mut out, &key.name, item)?;
                }
            }
            _ => pair(&mut out, &key.name, value)?,
        }
    }
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_escapes_strictly() {
        assert_eq!(
            decode_component("a+b%41%c3%a9", 0, Charset::Utf8).unwrap(),
            "a bA\u{e9}"
        );
        for (bad, offset) in [
            ("%ff", 10),
            ("x%", 11),
            ("%4", 10),
            ("%zz", 10),
            ("%+5", 10),
            ("a%c3%28", 11),
        ] {
            let error = decode_component(bad, 10, Charset::Utf8).unwrap_err();
            assert_eq!(
                error.location,
                Some(crate::Location::Offset(offset)),
                "{bad}"
            );
        }
    }

    #[test]
    fn skips_empty_pairs_and_a_bom() {
        let value = read(b"\xEF\xBB\xBF&&a=1&&b&=&", &Properties::new()).unwrap();
        let object = value.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(|key| &*key.name).collect();
        assert_eq!(keys, ["a", "b", ""]);
        let error = read(b"a=1&b=%e9", &Properties::new()).unwrap_err();
        assert_eq!(error.location, Some(crate::Location::Offset(6)));
    }

    #[test]
    fn encodes_bytes_of_the_charset() {
        let mut out = String::new();
        encode_component(&mut out, "a b~\u{e9}*", Charset::Utf8).unwrap();
        assert_eq!(out, "a+b%7E%C3%A9*");
        assert!(encode_component(&mut String::new(), "\u{20ac}", Charset::Latin1).is_err());
    }

    #[test]
    fn utf16_escapes_have_no_byte_order_mark() {
        let props = Properties::new().with("encoding", "UTF-16");
        let json = r#"{"a": "\u00e9 \ufeff", "\ud83d\ude00": "x"}"#;
        let form = crate::json::read(json.as_bytes(), &Properties::new()).unwrap();
        let out = write(&form, &props).unwrap();
        assert_eq!(out, b"a=%00%E9+%FE%FF&%D8%3D%DE%00=x");
        assert_eq!(read(&out, &props).unwrap(), form);
        let error = read(b"a=%D8%3D", &props).unwrap_err();
        assert!(error.message.contains("not UTF-16BE"), "{error}");
        assert_eq!(error.location, Some(crate::Location::Offset(2)));
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        assert_eq!(
            read(b"a=%E9", &latin1).unwrap(),
            read(b"a=%C3%A9", &Properties::new()).unwrap()
        );
    }
}
