//! Text in flat file records: which charset fields are decoded with, and
//! whether records are measured in bytes or in characters.

use std::collections::HashMap;

use crate::encoding::Charset;
use crate::error::{FormatError, Result};

use super::ebcdic;

/// A single-byte code page, as a table from byte to character and back.
#[derive(Debug)]
pub(crate) struct Table {
    pub name: &'static str,
    decode: [char; 256],
    encode: HashMap<char, u8>,
}

impl Table {
    fn new(name: &'static str, decode: [char; 256]) -> Table {
        let mut encode = HashMap::with_capacity(256);
        for (byte, ch) in decode.iter().enumerate().rev() {
            if *ch != char::REPLACEMENT_CHARACTER {
                encode.insert(*ch, byte as u8);
            }
        }
        Table {
            name,
            decode,
            encode,
        }
    }

    fn from_u16(name: &'static str, table: &[u16; 256], euro: bool) -> Table {
        let mut decode = ['\0'; 256];
        for (index, code) in table.iter().enumerate() {
            decode[index] = char::from_u32(u32::from(*code)).unwrap_or(char::REPLACEMENT_CHARACTER);
        }
        if euro {
            decode[0x9F] = '€';
        }
        Table::new(name, decode)
    }

    fn from_charset(charset: Charset) -> Option<Table> {
        let mut decode = ['\0'; 256];
        match charset {
            Charset::Latin1 => {
                for (index, slot) in decode.iter_mut().enumerate() {
                    *slot = char::from(index as u8);
                }
            }
            Charset::Ascii => {
                for (index, slot) in decode.iter_mut().enumerate() {
                    *slot = if index < 0x80 {
                        char::from(index as u8)
                    } else {
                        char::REPLACEMENT_CHARACTER
                    };
                }
            }
            Charset::Other(encoding) if encoding.is_single_byte() => {
                for (index, slot) in decode.iter_mut().enumerate() {
                    let byte = [index as u8];
                    let (text, _) = encoding.decode_without_bom_handling(&byte);
                    *slot = text.chars().next().unwrap_or(char::REPLACEMENT_CHARACTER);
                }
            }
            _ => return None,
        }
        Some(Table::new(charset.name(), decode))
    }

    /// The text of `bytes`; an error for a byte the code page does not
    /// map (above 0x7F in US-ASCII, 0x81 in windows-1252).
    pub fn decode(&self, bytes: &[u8]) -> std::result::Result<String, String> {
        bytes
            .iter()
            .map(|byte| match self.decode[*byte as usize] {
                char::REPLACEMENT_CHARACTER => Err(format!(
                    "the byte 0x{byte:02X} is not a character in {}",
                    self.name
                )),
                ch => Ok(ch),
            })
            .collect()
    }

    pub fn byte(&self, ch: char) -> Option<u8> {
        self.encode.get(&ch).copied()
    }
}

/// How record text is encoded.
#[derive(Debug)]
pub(crate) enum Codec {
    /// A single-byte code page: lengths count bytes.
    Table(Box<Table>),
    /// UTF-8 measured in bytes, for schemas with binary fields.
    Utf8Bytes,
    /// A multi-byte charset: records are decoded first and lengths count
    /// characters.
    Chars(Charset),
}

impl Codec {
    /// The codec for an `encoding` name; `bytes` asks for byte lengths,
    /// which a schema with binary fields needs.
    pub fn new(name: Option<&str>, bytes: bool) -> Result<Codec> {
        let name = name.unwrap_or("UTF-8");
        let lower = name.trim().to_ascii_lowercase();
        let ebcdic = match lower.as_str() {
            "ibm037" | "ibm-037" | "cp037" | "037" | "ibm-37" | "ibm37" | "ebcdic-cp-us"
            | "ebcdic-cp-ca" | "ebcdic-cp-nl" | "ebcdic-cp-wt" | "cpibm37" => {
                Some(Table::from_u16("IBM037", &ebcdic::CP037, false))
            }
            "ibm01140" | "ibm-1140" | "ibm1140" | "cp1140" | "1140" | "ccsid01140" => {
                Some(Table::from_u16("IBM01140", &ebcdic::CP037, true))
            }
            "ibm500" | "ibm-500" | "cp500" | "500" | "ebcdic-cp-be" | "ebcdic-cp-ch" => {
                Some(Table::from_u16("IBM500", &ebcdic::CP500, false))
            }
            _ => None,
        };
        if let Some(table) = ebcdic {
            return Ok(Codec::Table(Box::new(table)));
        }
        let charset = Charset::require(name)?;
        if let Some(table) = Table::from_charset(charset) {
            return Ok(Codec::Table(Box::new(table)));
        }
        match charset {
            Charset::Utf8 if bytes => Ok(Codec::Utf8Bytes),
            _ if bytes => Err(FormatError::new(format!(
                "the schema has binary fields, which need a single-byte encoding or UTF-8, not {}",
                charset.name()
            ))),
            other => Ok(Codec::Chars(other)),
        }
    }

    /// Whether the codec can represent `ch`.
    pub fn can_encode(&self, ch: char) -> bool {
        match self {
            Codec::Table(table) => table.byte(ch).is_some(),
            Codec::Utf8Bytes => true,
            Codec::Chars(charset) => charset.can_encode(ch),
        }
    }

    /// The name of the encoding, for messages.
    pub fn name(&self) -> &'static str {
        match self {
            Codec::Table(table) => table.name,
            Codec::Utf8Bytes => "UTF-8",
            Codec::Chars(charset) => charset.name(),
        }
    }

    pub fn is_chars(&self) -> bool {
        matches!(self, Codec::Chars(_))
    }

    /// Decodes the bytes of a field (byte mode). Bytes that are not text
    /// in the encoding are an error, never replaced with U+FFFD.
    pub fn decode(&self, bytes: &[u8]) -> std::result::Result<String, String> {
        match self {
            Codec::Table(table) => table.decode(bytes),
            Codec::Utf8Bytes | Codec::Chars(_) => {
                let charset = match self {
                    Codec::Chars(charset) => *charset,
                    _ => Charset::Utf8,
                };
                crate::encoding::decode_strict_without_bom(bytes, charset, 0)
                    .map(|text| text.into_owned())
                    .map_err(|error| error.message)
            }
        }
    }

    /// Encodes text for a field (byte mode). The writer checks text with
    /// [`Codec::can_encode`] first; anything left unmappable becomes `?`.
    pub fn encode(&self, text: &str, out: &mut Vec<u8>) {
        match self {
            Codec::Table(table) => {
                let question = table.byte('?').unwrap_or(b'?');
                out.extend(text.chars().map(|ch| table.byte(ch).unwrap_or(question)));
            }
            Codec::Utf8Bytes => out.extend_from_slice(text.as_bytes()),
            Codec::Chars(charset) => out.extend(
                crate::encoding::encode(text, *charset)
                    .unwrap_or_else(|_| text.as_bytes().to_vec()),
            ),
        }
    }

    /// The byte a single character encodes to (byte mode).
    pub fn byte(&self, ch: char) -> u8 {
        match self {
            Codec::Table(table) => table.byte(ch).unwrap_or(b'?'),
            _ => {
                let mut buffer = [0u8; 4];
                ch.encode_utf8(&mut buffer);
                buffer[0]
            }
        }
    }

    /// Whether the code page is EBCDIC, where zoned decimals carry the sign
    /// in the zone nibble.
    pub fn is_ebcdic(&self) -> bool {
        matches!(self, Codec::Table(table) if table.name.starts_with("IBM0") || table.name == "IBM500")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ebcdic_round_trips() {
        let codec = Codec::new(Some("IBM037"), false).unwrap();
        let mut bytes = Vec::new();
        codec.encode("AB 12", &mut bytes);
        assert_eq!(bytes, [0xC1, 0xC2, 0x40, 0xF1, 0xF2]);
        assert_eq!(codec.decode(&bytes).unwrap(), "AB 12");
        assert!(codec.is_ebcdic());
        assert!(
            Codec::new(Some("IBM01140"), false)
                .unwrap()
                .decode(&[0x9F])
                .unwrap()
                == "€"
        );
    }

    #[test]
    fn chooses_bytes_or_chars() {
        assert!(Codec::new(None, false).unwrap().is_chars());
        assert!(!Codec::new(None, true).unwrap().is_chars());
        assert!(!Codec::new(Some("ISO-8859-1"), false).unwrap().is_chars());
        assert!(Codec::new(Some("UTF-16"), true).is_err());
        assert!(Codec::new(Some("nope"), false).is_err());
    }
}
