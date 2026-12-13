//! Character encodings, by their standard names (`UTF-8`, `ISO-8859-1`,
//! `UTF-16`, `windows-1252`, …), with byte order mark handling.
//!
//! Decoding replaces malformed input with U+FFFD; readers that must not
//! lose data check the input first (see [`decode_strict`]). Encoding a
//! character the charset cannot represent is an error: writers whose
//! syntax has an escape for it (JSON, YAML, XML, properties) write the
//! escape instead.

use std::borrow::Cow;
use std::io::{self, Read};

use crate::error::{FormatError, Result};

/// Decode the four hexadecimal digits after `\u` and a second escape
/// when the first one begins a UTF-16 surrogate pair.
pub(crate) fn unicode_escape(mut next: impl FnMut() -> Option<char>) -> Result<char> {
    fn unit(next: &mut impl FnMut() -> Option<char>) -> Result<u16> {
        let mut code = 0u16;
        for _ in 0..4 {
            let digit = next()
                .and_then(|ch| ch.to_digit(16))
                .ok_or_else(|| FormatError::new("a `\\u` escape needs four hexadecimal digits"))?;
            code = (code << 4) | digit as u16;
        }
        Ok(code)
    }
    let high = unit(&mut next)?;
    let lone = || {
        FormatError::new(format!(
            "the escape `\\u{high:04X}` is half of a surrogate pair, without its other half"
        ))
    };
    if let Some(ch) = char::from_u32(u32::from(high)) {
        return Ok(ch);
    }
    if high >= 0xDC00 || next() != Some('\\') || next() != Some('u') {
        return Err(lone());
    }
    let low = unit(&mut next)?;
    char::decode_utf16([high, low])
        .next()
        .and_then(|ch| ch.ok())
        .ok_or_else(lone)
}

/// A character encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    /// UTF-16 that detects the byte order from a BOM when reading (big
    /// endian without one) and writes a big-endian BOM.
    Utf16,
    Utf16Be,
    Utf16Le,
    Utf32Be,
    Utf32Le,
    /// ISO-8859-1: every byte is the code point of the same value.
    Latin1,
    /// 7-bit US-ASCII.
    Ascii,
    /// Any other encoding `encoding_rs` knows.
    Other(&'static encoding_rs::Encoding),
}

impl Charset {
    /// Looks up a charset by its canonical or WHATWG name, ignoring case.
    pub fn lookup(name: &str) -> Option<Charset> {
        let lower = name.trim().to_ascii_lowercase();
        let charset = match lower.as_str() {
            "utf-8" | "utf8" => Charset::Utf8,
            "utf-16" | "utf16" => Charset::Utf16,
            "utf-16be" | "utf-16-be" | "utf16be" | "unicodebigunmarked" => Charset::Utf16Be,
            "utf-16le" | "utf-16-le" | "utf16le" | "unicodelittleunmarked" => Charset::Utf16Le,
            "utf-32" | "utf32" | "utf-32be" | "utf32be" => Charset::Utf32Be,
            "utf-32le" | "utf32le" => Charset::Utf32Le,
            "iso-8859-1" | "iso8859-1" | "iso8859_1" | "iso_8859_1" | "iso_8859-1" | "latin1"
            | "l1" | "8859_1" | "cp819" | "ibm819" | "iso-ir-100" => Charset::Latin1,
            "us-ascii" | "ascii" | "us_ascii" | "iso646-us" | "646" | "ascii7" | "default" => {
                Charset::Ascii
            }
            "cp1252" => Charset::Other(encoding_rs::WINDOWS_1252),
            _ => {
                let encoding = encoding_rs::Encoding::for_label_no_replacement(lower.as_bytes())?;
                if encoding == encoding_rs::UTF_8 {
                    Charset::Utf8
                } else if encoding == encoding_rs::UTF_16BE {
                    Charset::Utf16Be
                } else if encoding == encoding_rs::UTF_16LE {
                    Charset::Utf16Le
                } else {
                    Charset::Other(encoding)
                }
            }
        };
        Some(charset)
    }

    /// Looks up a charset, or reports an error for unknown names.
    pub fn require(name: &str) -> Result<Charset> {
        Charset::lookup(name)
            .ok_or_else(|| FormatError::new(format!("unknown character encoding `{name}`")))
    }

    /// The canonical name.
    pub fn name(self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Utf16 => "UTF-16",
            Charset::Utf16Be => "UTF-16BE",
            Charset::Utf16Le => "UTF-16LE",
            Charset::Utf32Be => "UTF-32",
            Charset::Utf32Le => "UTF-32LE",
            Charset::Latin1 => "ISO-8859-1",
            Charset::Ascii => "US-ASCII",
            Charset::Other(encoding) => encoding.name(),
        }
    }

    /// Whether the charset can represent `ch`.
    pub fn can_encode(self, ch: char) -> bool {
        if ch.is_ascii() {
            return true;
        }
        match self {
            Charset::Utf8
            | Charset::Utf16
            | Charset::Utf16Be
            | Charset::Utf16Le
            | Charset::Utf32Be
            | Charset::Utf32Le => true,
            Charset::Latin1 => (ch as u32) <= 0xFF,
            Charset::Ascii => false,
            Charset::Other(encoding) => {
                let mut encoder = encoding.new_encoder();
                let mut buffer = [0u8; 16];
                let mut text = [0u8; 4];
                let (result, _, _) = encoder.encode_from_utf8_without_replacement(
                    ch.encode_utf8(&mut text),
                    &mut buffer,
                    true,
                );
                matches!(result, encoding_rs::EncoderResult::InputEmpty)
            }
        }
    }

    /// The first character of `text` the charset cannot represent. The
    /// Unicode charsets represent every character, and every charset ASCII.
    pub fn first_unencodable(self, text: &str) -> Option<char> {
        let unicode = matches!(
            self,
            Charset::Utf8
                | Charset::Utf16
                | Charset::Utf16Be
                | Charset::Utf16Le
                | Charset::Utf32Be
                | Charset::Utf32Le
        );
        if unicode || text.is_ascii() {
            return None;
        }
        text.chars().find(|ch| !self.can_encode(*ch))
    }

    /// True when this charset encodes ASCII as single ASCII bytes, so that
    /// byte-level scanning for ASCII delimiters is safe.
    pub fn is_ascii_compatible(self) -> bool {
        match self {
            Charset::Utf8 | Charset::Latin1 | Charset::Ascii => true,
            Charset::Utf16 | Charset::Utf16Be | Charset::Utf16Le => false,
            Charset::Utf32Be | Charset::Utf32Le => false,
            Charset::Other(encoding) => encoding.is_ascii_compatible(),
        }
    }
}

/// Detects a byte order mark: the charset it implies and its length.
pub fn sniff_bom(bytes: &[u8]) -> Option<(Charset, usize)> {
    match bytes {
        [0xEF, 0xBB, 0xBF, ..] => Some((Charset::Utf8, 3)),
        [0x00, 0x00, 0xFE, 0xFF, ..] => Some((Charset::Utf32Be, 4)),
        [0xFF, 0xFE, 0x00, 0x00, ..] => Some((Charset::Utf32Le, 4)),
        [0xFE, 0xFF, ..] => Some((Charset::Utf16Be, 2)),
        [0xFF, 0xFE, ..] => Some((Charset::Utf16Le, 2)),
        _ => None,
    }
}

/// Decodes `bytes`. A byte order mark wins over `charset` and is removed.
pub fn decode(bytes: &[u8], charset: Charset) -> Cow<'_, str> {
    if let Some((bom_charset, length)) = sniff_bom(bytes) {
        let compatible = match charset {
            // A UTF-8 BOM is stripped for any ASCII-compatible charset only
            // when the charset is UTF-8; elsewhere it is data.
            Charset::Utf8 => true,
            Charset::Utf16 | Charset::Utf16Be | Charset::Utf16Le => {
                matches!(bom_charset, Charset::Utf16Be | Charset::Utf16Le)
            }
            Charset::Utf32Be | Charset::Utf32Le => {
                matches!(bom_charset, Charset::Utf32Be | Charset::Utf32Le)
            }
            _ => false,
        };
        if compatible {
            return decode_without_bom(&bytes[length..], bom_charset);
        }
    }
    decode_without_bom(bytes, charset)
}

/// Decodes `bytes` like [`decode`], but fails on input that is not valid
/// in the charset instead of replacing it with U+FFFD. The error names the
/// byte offset of the first bad sequence.
pub fn decode_strict(bytes: &[u8], charset: Charset) -> Result<Cow<'_, str>> {
    let (charset, body, skipped) = match sniff_bom(bytes) {
        Some((Charset::Utf8, length)) if charset == Charset::Utf8 => {
            (Charset::Utf8, &bytes[length..], length)
        }
        Some((bom @ (Charset::Utf16Be | Charset::Utf16Le), length))
            if matches!(
                charset,
                Charset::Utf8 | Charset::Utf16 | Charset::Utf16Be | Charset::Utf16Le
            ) =>
        {
            (bom, &bytes[length..], length)
        }
        Some((bom @ (Charset::Utf32Be | Charset::Utf32Le), length))
            if matches!(charset, Charset::Utf8 | Charset::Utf32Be | Charset::Utf32Le) =>
        {
            (bom, &bytes[length..], length)
        }
        _ => (charset, bytes, 0),
    };
    decode_strict_without_bom(body, charset, skipped)
}

/// `bytes` as text when they are UTF-8. Checked with SIMD, several times
/// faster than `std::str::from_utf8` on text outside ASCII, so that a
/// large input is checked in milliseconds, between two calls of the
/// host's watch.
pub(crate) fn utf8(bytes: &[u8]) -> std::result::Result<&str, std::str::Utf8Error> {
    simdutf8::basic::from_utf8(bytes).or_else(|_| std::str::from_utf8(bytes))
}

/// [`decode_strict`] of text without a byte order mark that starts at
/// byte `skipped` of the input; `Charset::Utf16` is big endian.
pub(crate) fn decode_strict_without_bom(
    body: &[u8],
    charset: Charset,
    skipped: usize,
) -> Result<Cow<'_, str>> {
    let charset = if charset == Charset::Utf16 {
        Charset::Utf16Be
    } else {
        charset
    };
    let malformed = |offset: usize| {
        FormatError::new(format!("the input is not valid {}", charset.name()))
            .with_location(crate::Location::Offset((skipped + offset) as u64))
    };
    match charset {
        Charset::Utf8 => utf8(body)
            .map(Cow::Borrowed)
            .map_err(|error| malformed(error.valid_up_to())),
        Charset::Utf16 | Charset::Utf16Be | Charset::Utf16Le => {
            let big_endian = charset != Charset::Utf16Le;
            if !body.len().is_multiple_of(2) {
                return Err(malformed(body.len() - 1));
            }
            let units = body.chunks(2).map(|pair| {
                if big_endian {
                    u16::from_be_bytes([pair[0], pair[1]])
                } else {
                    u16::from_le_bytes([pair[0], pair[1]])
                }
            });
            let mut out = String::with_capacity(body.len() / 2);
            let mut offset = 0;
            for unit in char::decode_utf16(units) {
                match unit {
                    Ok(ch) => {
                        out.push(ch);
                        offset += ch.len_utf16() * 2;
                    }
                    Err(_) => return Err(malformed(offset)),
                }
            }
            Ok(Cow::Owned(out))
        }
        Charset::Utf32Be | Charset::Utf32Le => {
            if !body.len().is_multiple_of(4) {
                return Err(malformed(body.len() / 4 * 4));
            }
            body.chunks(4)
                .enumerate()
                .map(|(index, quad)| {
                    let quad = [quad[0], quad[1], quad[2], quad[3]];
                    let code = if charset == Charset::Utf32Be {
                        u32::from_be_bytes(quad)
                    } else {
                        u32::from_le_bytes(quad)
                    };
                    char::from_u32(code).ok_or_else(|| malformed(index * 4))
                })
                .collect::<Result<String>>()
                .map(Cow::Owned)
        }
        Charset::Latin1 => Ok(decode_without_bom(body, charset)),
        Charset::Ascii => match body.iter().position(|byte| !byte.is_ascii()) {
            Some(offset) => Err(malformed(offset)),
            None => Ok(decode_without_bom(body, charset)),
        },
        Charset::Other(encoding) => {
            match encoding.decode_without_bom_handling_and_without_replacement(body) {
                Some(text) => Ok(text),
                None => {
                    let mut decoder = encoding.new_decoder_without_bom_handling();
                    let mut out = String::with_capacity(body.len() * 3);
                    let (_, read) =
                        decoder.decode_to_string_without_replacement(body, &mut out, true);
                    Err(malformed(read.saturating_sub(1)))
                }
            }
        }
    }
}

/// Decodes `bytes` without looking for a byte order mark (except for
/// `Charset::Utf16`, which needs one to choose the byte order).
pub fn decode_without_bom(bytes: &[u8], charset: Charset) -> Cow<'_, str> {
    match charset {
        Charset::Utf8 => String::from_utf8_lossy(bytes),
        Charset::Utf16 => match bytes {
            [0xFF, 0xFE, rest @ ..] => decode_utf16(rest, false),
            [0xFE, 0xFF, rest @ ..] => decode_utf16(rest, true),
            _ => decode_utf16(bytes, true),
        },
        Charset::Utf16Be => decode_utf16(bytes, true),
        Charset::Utf16Le => decode_utf16(bytes, false),
        Charset::Utf32Be => decode_utf32(bytes, true),
        Charset::Utf32Le => decode_utf32(bytes, false),
        Charset::Latin1 => match std::str::from_utf8(bytes) {
            Ok(text) if text.is_ascii() => Cow::Borrowed(text),
            _ => Cow::Owned(bytes.iter().map(|byte| char::from(*byte)).collect()),
        },
        Charset::Ascii => match std::str::from_utf8(bytes) {
            Ok(text) if text.is_ascii() => Cow::Borrowed(text),
            _ => Cow::Owned(
                bytes
                    .iter()
                    .map(|byte| {
                        if byte.is_ascii() {
                            char::from(*byte)
                        } else {
                            '\u{fffd}'
                        }
                    })
                    .collect(),
            ),
        },
        Charset::Other(encoding) => {
            let (text, _) = encoding.decode_without_bom_handling(bytes);
            text
        }
    }
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Cow<'static, str> {
    let units = bytes.chunks(2).map(|pair| match pair {
        [a, b] if big_endian => u16::from_be_bytes([*a, *b]),
        [a, b] => u16::from_le_bytes([*a, *b]),
        _ => 0xFFFD,
    });
    Cow::Owned(
        char::decode_utf16(units)
            .map(|unit| unit.unwrap_or('\u{fffd}'))
            .collect(),
    )
}

fn decode_utf32(bytes: &[u8], big_endian: bool) -> Cow<'static, str> {
    Cow::Owned(
        bytes
            .chunks(4)
            .map(|quad| match quad {
                [a, b, c, d] => {
                    let code = if big_endian {
                        u32::from_be_bytes([*a, *b, *c, *d])
                    } else {
                        u32::from_le_bytes([*a, *b, *c, *d])
                    };
                    char::from_u32(code).unwrap_or('\u{fffd}')
                }
                _ => '\u{fffd}',
            })
            .collect(),
    )
}

/// Encodes `text`; a character the charset cannot represent is an error.
/// `Utf16` starts with a big-endian byte order mark.
pub fn encode(text: &str, charset: Charset) -> Result<Vec<u8>> {
    let mut encoder = StreamEncoder::new(charset);
    let mut out = Vec::with_capacity(text.len() + 4);
    encoder.encode(text, &mut out)?;
    Ok(out)
}

/// The error for a character `charset` cannot represent.
pub fn unencodable(ch: char, charset: Charset) -> FormatError {
    FormatError::new(format!(
        "cannot write the character `{ch}` (U+{:04X}) in {}",
        ch as u32,
        charset.name()
    ))
}

/// `text` with every character `charset` cannot represent replaced by
/// `\uXXXX` escapes of its UTF-16 units, as JSON and Java properties
/// write them. Only for text in which such characters can only stand in
/// places where the escape means the character.
pub fn escape_unencodable(text: &str, charset: Charset) -> Cow<'_, str> {
    if charset.first_unencodable(text).is_none() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        if charset.can_encode(ch) {
            out.push(ch);
        } else {
            let mut units = [0u16; 2];
            for unit in ch.encode_utf16(&mut units).iter() {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Cow::Owned(out)
}

/// Encodes text written in pieces, emitting a byte order mark only once.
#[derive(Debug)]
pub struct StreamEncoder {
    charset: Charset,
    started: bool,
}

impl StreamEncoder {
    pub fn new(charset: Charset) -> StreamEncoder {
        StreamEncoder {
            charset,
            started: false,
        }
    }

    pub fn charset(&self) -> Charset {
        self.charset
    }

    /// Appends the encoding of `text` to `out`. Pieces must split the text
    /// at character boundaries, which `&str` guarantees.
    /// The byte order mark comes with the first text: an empty document
    /// is no bytes in every encoding. A character the charset cannot
    /// represent is an error.
    pub fn encode(&mut self, text: &str, out: &mut Vec<u8>) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if let Some(ch) = self.charset.first_unencodable(text) {
            return Err(unencodable(ch, self.charset));
        }
        let first = !self.started;
        self.started = true;
        match self.charset {
            Charset::Utf8 => out.extend_from_slice(text.as_bytes()),
            Charset::Utf16 => {
                if first {
                    out.extend_from_slice(&[0xFE, 0xFF]);
                }
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_be_bytes());
                }
            }
            Charset::Utf16Be => {
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_be_bytes());
                }
            }
            Charset::Utf16Le => {
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_le_bytes());
                }
            }
            Charset::Utf32Be => {
                for ch in text.chars() {
                    out.extend_from_slice(&u32::from(ch).to_be_bytes());
                }
            }
            Charset::Utf32Le => {
                for ch in text.chars() {
                    out.extend_from_slice(&u32::from(ch).to_le_bytes());
                }
            }
            // Every character was checked above.
            Charset::Latin1 | Charset::Ascii => {
                out.extend(text.chars().map(|ch| u8::try_from(ch).unwrap_or(b'?')));
            }
            Charset::Other(encoding) => encode_other(text, encoding, out),
        }
        Ok(())
    }
}

fn encode_other(text: &str, encoding: &'static encoding_rs::Encoding, out: &mut Vec<u8>) {
    let mut encoder = encoding.new_encoder();
    let mut rest = text;
    let mut buffer = [0u8; 4096];
    loop {
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(rest, &mut buffer, true);
        out.extend_from_slice(&buffer[..written]);
        rest = &rest[read..];
        match result {
            encoding_rs::EncoderResult::InputEmpty => return,
            encoding_rs::EncoderResult::OutputFull => {}
            encoding_rs::EncoderResult::Unmappable(_) => out.push(b'?'),
        }
    }
}

/// A reader that turns input in any charset into UTF-8, for streaming
/// readers. A byte order mark is detected and removed when the charset
/// allows one (see [`decode`]).
pub struct Utf8Reader<R: Read> {
    inner: R,
    charset: Charset,
    /// Fail on malformed input instead of writing U+FFFD.
    strict: bool,
    /// Input bytes decoded so far, the byte order mark included.
    consumed: usize,
    decoder: Option<encoding_rs::Decoder>,
    started: bool,
    pending: Vec<u8>,
    raw: Vec<u8>,
    out: Vec<u8>,
    out_pos: usize,
    eof: bool,
}

impl<R: Read> Utf8Reader<R> {
    pub fn new(inner: R, charset: Charset) -> Utf8Reader<R> {
        Utf8Reader {
            inner,
            charset,
            strict: false,
            consumed: 0,
            decoder: None,
            started: false,
            pending: Vec::new(),
            raw: vec![0; 16 * 1024],
            out: Vec::new(),
            out_pos: 0,
            eof: false,
        }
    }

    /// A reader that fails with an `InvalidData` error wrapping a
    /// [`FormatError`] (with the byte offset) on input that is not valid
    /// in the charset.
    pub fn strict(inner: R, charset: Charset) -> Utf8Reader<R> {
        Utf8Reader {
            strict: true,
            ..Utf8Reader::new(inner, charset)
        }
    }

    fn malformed(&self, offset: usize) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            FormatError::new(format!("the input is not valid {}", self.charset.name()))
                .with_location(crate::Location::Offset(offset as u64)),
        )
    }

    fn start(&mut self) -> io::Result<()> {
        // Read enough bytes to see a byte order mark.
        while self.pending.len() < 4 {
            let read = self.inner.read(&mut self.raw)?;
            if read == 0 {
                break;
            }
            self.pending.extend_from_slice(&self.raw[..read]);
        }
        let mut charset = self.charset;
        let mut skip = 0;
        if let Some((bom_charset, length)) = sniff_bom(&self.pending) {
            let honour = match charset {
                Charset::Utf8 => true,
                Charset::Utf16 | Charset::Utf16Be | Charset::Utf16Le => {
                    matches!(bom_charset, Charset::Utf16Be | Charset::Utf16Le)
                }
                Charset::Utf32Be | Charset::Utf32Le => {
                    matches!(bom_charset, Charset::Utf32Be | Charset::Utf32Le)
                }
                _ => false,
            };
            if honour {
                charset = bom_charset;
                skip = length;
            }
        }
        if charset == Charset::Utf16 {
            charset = Charset::Utf16Be;
        }
        self.pending.drain(..skip);
        self.consumed = skip;
        self.charset = charset;
        self.decoder = match charset {
            Charset::Utf8 => Some(encoding_rs::UTF_8.new_decoder_without_bom_handling()),
            Charset::Utf16Be => Some(encoding_rs::UTF_16BE.new_decoder_without_bom_handling()),
            Charset::Utf16Le => Some(encoding_rs::UTF_16LE.new_decoder_without_bom_handling()),
            Charset::Other(encoding) => Some(encoding.new_decoder_without_bom_handling()),
            _ => None,
        };
        self.started = true;
        Ok(())
    }

    fn fill(&mut self) -> io::Result<()> {
        if !self.started {
            self.start()?;
        }
        self.out.clear();
        self.out_pos = 0;
        // Whether the last pass decoded nothing from the pending bytes, such
        // as the first bytes of a UTF-32 unit: then more must be read, or
        // the loop would never end.
        let mut stalled = false;
        while self.out.is_empty() && !(self.eof && self.pending.is_empty()) {
            if (self.pending.is_empty() || stalled) && !self.eof {
                let read = self.inner.read(&mut self.raw)?;
                if read == 0 {
                    self.eof = true;
                } else {
                    self.pending.extend_from_slice(&self.raw[..read]);
                }
            }
            let last = self.eof;
            let before = self.pending.len();
            match &mut self.decoder {
                Some(decoder) if self.strict => {
                    let mut text = String::with_capacity(self.pending.len() * 3 + 16);
                    let (result, read) = decoder.decode_to_string_without_replacement(
                        &self.pending,
                        &mut text,
                        last,
                    );
                    if let encoding_rs::DecoderResult::Malformed(bad, after) = result {
                        let offset = self.consumed + read - usize::from(bad) - usize::from(after);
                        return Err(self.malformed(offset));
                    }
                    self.pending.drain(..read);
                    self.consumed += read;
                    self.out.extend_from_slice(text.as_bytes());
                }
                Some(decoder) => {
                    let mut text = String::with_capacity(self.pending.len() * 3 + 16);
                    let (_, read, _) = decoder.decode_to_string(&self.pending, &mut text, last);
                    self.pending.drain(..read);
                    self.out.extend_from_slice(text.as_bytes());
                    if last {
                        self.pending.clear();
                    }
                }
                None => {
                    let unit = match self.charset {
                        Charset::Utf32Be | Charset::Utf32Le => 4,
                        _ => 1,
                    };
                    let usable = if last {
                        self.pending.len()
                    } else {
                        self.pending.len() - self.pending.len() % unit
                    };
                    if self.strict {
                        let text =
                            decode_strict_without_bom(&self.pending[..usable], self.charset, 0)
                                .map_err(|error| match error.location {
                                    Some(crate::Location::Offset(offset)) => {
                                        self.malformed(self.consumed + offset as usize)
                                    }
                                    _ => self.malformed(self.consumed),
                                })?;
                        self.out.extend_from_slice(text.as_bytes());
                    } else {
                        let text = decode_without_bom(&self.pending[..usable], self.charset);
                        self.out.extend_from_slice(text.as_bytes());
                    }
                    self.consumed += usable;
                    self.pending.drain(..usable);
                }
            }
            if last && self.out.is_empty() {
                break;
            }
            stalled = self.pending.len() == before;
        }
        Ok(())
    }
}

impl<R: Read> Read for Utf8Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.out_pos >= self.out.len() {
            self.fill()?;
        }
        let available = &self.out[self.out_pos..];
        let count = available.len().min(buf.len());
        buf[..count].copy_from_slice(&available[..count]);
        self.out_pos += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_java_names() {
        assert_eq!(Charset::lookup("utf-8"), Some(Charset::Utf8));
        assert_eq!(Charset::lookup("ISO-8859-1"), Some(Charset::Latin1));
        assert_eq!(Charset::lookup("UTF-16"), Some(Charset::Utf16));
        assert_eq!(
            Charset::lookup("windows-1252"),
            Some(Charset::Other(encoding_rs::WINDOWS_1252))
        );
        assert_eq!(Charset::lookup("FOO"), None);
    }

    #[test]
    fn decodes_with_boms_and_replacement() {
        assert_eq!(decode(b"\xEF\xBB\xBFab", Charset::Utf8), "ab");
        assert_eq!(decode(b"\xFE\xFF\x00a", Charset::Utf8), "a");
        assert_eq!(decode(b"a\xFF", Charset::Utf8), "a\u{fffd}");
        assert_eq!(decode(b"\xE9\x80", Charset::Latin1), "\u{e9}\u{80}");
    }

    #[test]
    fn encodes_or_names_the_missing_character() {
        assert_eq!(encode("é", Charset::Latin1).unwrap(), b"\xE9");
        assert_eq!(encode("é", Charset::Utf16).unwrap(), b"\xFE\xFF\x00\xE9");
        assert_eq!(
            encode("é€", Charset::Latin1).unwrap_err().message,
            "cannot write the character `€` (U+20AC) in ISO-8859-1"
        );
        assert!(encode("é", Charset::Ascii).is_err());
        let windows = Charset::require("windows-1252").unwrap();
        assert!(windows.can_encode('€') && !windows.can_encode('Ā'));
        assert_eq!(
            escape_unencodable("aé€😀", Charset::Latin1),
            "aé\\u20ac\\ud83d\\ude00"
        );
    }

    #[test]
    fn decodes_strictly() {
        assert_eq!(
            decode_strict(b"\xEF\xBB\xBFab", Charset::Utf8).unwrap(),
            "ab"
        );
        assert_eq!(decode_strict(b"\xFF\xFEa\x00", Charset::Utf8).unwrap(), "a");
        let error = decode_strict(b"ab\xFF", Charset::Utf8).unwrap_err();
        assert_eq!(error.location, Some(crate::Location::Offset(2)));
        let error = decode_strict(b"\xFF\xFEa\x00\x00\xD8", Charset::Utf8).unwrap_err();
        assert_eq!(error.message, "the input is not valid UTF-16LE");
        assert_eq!(error.location, Some(crate::Location::Offset(4)));
        assert!(decode_strict(b"a\x80", Charset::Ascii).is_err());
        assert_eq!(decode_strict(b"\xE9", Charset::Latin1).unwrap(), "\u{e9}");
        let mut reader = Utf8Reader::strict(&b"ab\xFFcd"[..], Charset::Utf8);
        let mut text = String::new();
        let error = reader.read_to_string(&mut text).unwrap_err();
        assert_eq!(
            crate::FormatError::io(&error).location,
            Some(crate::Location::Offset(2))
        );
    }

    #[test]
    fn streams_utf16_to_utf8() {
        let input: &[u8] = b"\xFF\xFEa\x00\xE9\x00";
        let mut reader = Utf8Reader::new(input, Charset::Utf8);
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "aé");
    }

    #[test]
    fn streams_utf32_units_split_between_reads() {
        // The first read stops inside a unit: two bytes of `a` after the
        // byte order mark. Decoding nothing from them must read on.
        let input: &[u8] = b"\xFF\xFE\x00\x00a\x00\x00\x00b\x00";
        let chunked = input[..6].chain(&input[6..]);
        let mut text = String::new();
        Utf8Reader::new(chunked, Charset::Utf8)
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "a\u{fffd}");
        let mut text = String::new();
        let error = Utf8Reader::strict(&input[..6], Charset::Utf8)
            .read_to_string(&mut text)
            .unwrap_err();
        assert_eq!(
            crate::FormatError::io(&error).location,
            Some(crate::Location::Offset(4))
        );
    }
}
