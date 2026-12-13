//! Choosing and applying the character encoding of an XML document.
//!
//! A byte order mark (UTF-8, UTF-16 or UTF-32) decides
//! the encoding and wins over the `encoding` of the XML declaration.
//! Without a mark the reader uses an explicit encoding, then the XML
//! declaration, then UTF-8. UTF-16 and UTF-32 need a mark or an explicit
//! encoding. Malformed input in the chosen encoding is an error.

use std::borrow::Cow;

use crate::encoding::{Charset, sniff_bom};
use crate::error::{FormatError, Result};

/// Decodes a whole document to text; UTF-8 is not copied.
pub(crate) fn decode_document<'a>(bytes: &'a [u8], encoding: Option<&str>) -> Result<Cow<'a, str>> {
    if bytes.is_empty() {
        return Err(FormatError::new(
            "the input is empty, expected an XML document",
        ));
    }
    if let Some((charset, length)) = sniff_bom(bytes) {
        let rest = bytes.get(length..).unwrap_or_default();
        return decode_strict(rest, charset);
    }
    if let Some(name) = encoding {
        return decode_strict(bytes, Charset::require(name)?);
    }
    let charset = match declared_encoding(bytes) {
        None => Charset::Utf8,
        Some(name) => {
            let charset = Charset::lookup(&name)
                .ok_or_else(|| FormatError::new(format!("unknown character encoding `{name}`")))?;
            if !charset.is_ascii_compatible() {
                return Err(FormatError::new(format!(
                    "the document declares the encoding `{name}` but has no byte order mark"
                )));
            }
            charset
        }
    };
    decode_strict(bytes, charset)
}

/// Whether a document that starts with `prefix` is UTF-8, so it can be
/// decoded piece by piece: the length of its byte order mark, if so.
pub(crate) fn streams_as_utf8(prefix: &[u8], encoding: Option<&str>) -> Option<usize> {
    if prefix.is_empty() {
        return None;
    }
    if let Some((charset, length)) = sniff_bom(prefix) {
        return (charset == Charset::Utf8).then_some(length);
    }
    if let Some(name) = encoding {
        return (Charset::lookup(name) == Some(Charset::Utf8)).then_some(0);
    }
    if prefix.starts_with(b"<?xml") && !prefix.windows(2).any(|pair| pair == b"?>") {
        return None;
    }
    match declared_encoding(prefix) {
        None => Some(0),
        Some(name) => (Charset::lookup(&name) == Some(Charset::Utf8)).then_some(0),
    }
}

/// The `encoding` pseudo-attribute of a leading XML declaration, read as
/// ASCII.
fn declared_encoding(bytes: &[u8]) -> Option<String> {
    let rest = bytes.strip_prefix(b"<?xml")?;
    if !matches!(rest.first(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
        return None;
    }
    let end = rest.windows(2).position(|pair| pair == b"?>")?;
    let declaration = rest.get(..end)?;
    let at = declaration
        .windows(8)
        .position(|window| window == b"encoding")?;
    let mut after = declaration.get(at + 8..)?;
    after = trim_start(after);
    after = after.strip_prefix(b"=")?;
    after = trim_start(after);
    let quote = *after.first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let value = after.get(1..)?;
    let close = value.iter().position(|byte| *byte == quote)?;
    let name = value.get(..close)?;
    if !name.is_ascii() {
        return None;
    }
    Some(String::from_utf8_lossy(name).into_owned())
}

fn trim_start(mut bytes: &[u8]) -> &[u8] {
    while let [b' ' | b'\t' | b'\r' | b'\n', rest @ ..] = bytes {
        bytes = rest;
    }
    bytes
}

fn decode_strict(bytes: &[u8], charset: Charset) -> Result<Cow<'_, str>> {
    let text = match charset {
        Charset::Utf8 => match crate::encoding::utf8(bytes) {
            Ok(text) => return Ok(Cow::Borrowed(text)),
            Err(error) => Err(FormatError::new(format!(
                "the input is not valid UTF-8 at byte offset {}",
                error.valid_up_to()
            ))),
        },
        Charset::Latin1 => Ok(bytes.iter().map(|byte| char::from(*byte)).collect()),
        Charset::Ascii => match bytes.iter().position(|byte| !byte.is_ascii()) {
            Some(offset) => Err(FormatError::new(format!(
                "the input is not valid ASCII at byte offset {offset}"
            ))),
            None => Ok(bytes.iter().map(|byte| char::from(*byte)).collect()),
        },
        Charset::Utf16 | Charset::Utf16Be => decode_utf16(bytes, true),
        Charset::Utf16Le => decode_utf16(bytes, false),
        Charset::Utf32Be => decode_utf32(bytes, true),
        Charset::Utf32Le => decode_utf32(bytes, false),
        Charset::Other(encoding) => encoding
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
            .ok_or_else(|| FormatError::new(format!("the input is not valid {}", encoding.name()))),
    };
    text.map(Cow::Owned)
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Result<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(FormatError::new(
            "the input ends in the middle of a UTF-16 code unit",
        ));
    }
    let units = pairs.iter().map(|pair| {
        if big_endian {
            u16::from_be_bytes(*pair)
        } else {
            u16::from_le_bytes(*pair)
        }
    });
    char::decode_utf16(units)
        .collect::<std::result::Result<String, _>>()
        .map_err(|_| FormatError::new("the input is not valid UTF-16: unpaired surrogate"))
}

fn decode_utf32(bytes: &[u8], big_endian: bool) -> Result<String> {
    let (quads, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(FormatError::new(
            "the input ends in the middle of a UTF-32 code unit",
        ));
    }
    quads
        .iter()
        .map(|quad| {
            let code = if big_endian {
                u32::from_be_bytes(*quad)
            } else {
                u32::from_le_bytes(*quad)
            };
            char::from_u32(code).ok_or_else(|| FormatError::new("the input is not valid UTF-32"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boms_win_over_declarations() {
        assert_eq!(
            decode_document(b"<a>\xc3\xa9</a>", None).unwrap(),
            "<a>\u{e9}</a>"
        );
        assert_eq!(
            decode_document(
                b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xe9</a>",
                None
            )
            .unwrap(),
            "<?xml version='1.0' encoding='ISO-8859-1'?><a>\u{e9}</a>"
        );
        assert_eq!(
            decode_document(
                b"\xef\xbb\xbf<?xml version='1.0' encoding='ISO-8859-1'?><a>\xc3\xa9</a>",
                None
            )
            .unwrap(),
            "<?xml version='1.0' encoding='ISO-8859-1'?><a>\u{e9}</a>"
        );
        assert_eq!(
            decode_document(b"\xff\xfe<\x00a\x00/\x00>\x00", None).unwrap(),
            "<a/>"
        );
        assert!(decode_document(b"<a>\xff</a>", None).is_err());
        assert!(decode_document(b"<?xml version='1.0' encoding='UTF-16'?><a/>", None).is_err());
        assert!(decode_document(b"<?xml version='1.0' encoding='bogus'?><a/>", None).is_err());
        assert!(decode_document(b"", None).is_err());
    }
}
