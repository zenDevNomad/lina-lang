//! `lina::core::Binaries`: base64 and hex text, line-oriented reading and
//! writing in a charset, and concatenation.
//!
//! Binary arguments also accept Strings (as UTF-8) and other values that
//! coerce to text.

// Allowed: the base-16 and base-64 codecs: arithmetic on digits masked to
// their range, and lengths of inputs within the string limit.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use lina_tree::Span;
use lina_value::{ObjectBuilder, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{Charset, bytes_arg, expecting, text_arg, unknown_charset};

pub(crate) const MODULE: &str = "lina::core::Binaries";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "toBase64",
        1,
        1,
        "toBase64(content: Binary): String",
        "Base64 text for the bytes, with padding.",
        to_base64,
    )
    .example(r#"Binaries::toBase64("Lina" as Binary)"#, r#""TGluYQ==""#);
    r.func(
        MODULE,
        "fromBase64",
        1,
        1,
        "fromBase64(base64String: String): Binary",
        "The bytes of base64 text. Whitespace (as `Strings::isWhitespace` defines it) is skipped and padding is optional. Unused bits in the last group must be zero.",
        from_base64,
    )
    .example(
        r#"Binaries::fromBase64("TGluYQ==")"#,
        r#""TGluYQ==" as Binary {base: "64"}"#,
    );
    r.func(
        MODULE,
        "toHex",
        1,
        1,
        "toHex(content: Binary): String",
        "Upper-case hexadecimal text for the bytes.",
        to_hex,
    )
    .example(
        r#"Binaries::toHex("Lina" as Binary)"#,
        r#""4C696E61" as String {base: "16"}"#,
    );
    r.func(
        MODULE,
        "fromHex",
        1,
        1,
        "fromHex(hexString: String): Binary",
        "The bytes of hexadecimal text, in either case.",
        from_hex,
    )
    .example(
        r#"Binaries::fromHex("4c696e61")"#,
        r#""4C696E61" as Binary {base: "16"}"#,
    );
    r.func(
        MODULE,
        "readLinesWith",
        2,
        2,
        "readLinesWith(content: Binary, charset: String): Array<String>",
        "Decodes the bytes and splits them into lines at `\\n`, `\\r\\n` or `\\r`.",
        read_lines_with,
    )
    .example(
        r#"Binaries::readLinesWith("sku,qty\nA1,2" as Binary, "UTF-8")"#,
        r#"["sku,qty", "A1,2"]"#,
    );
    r.func(
        MODULE,
        "writeLinesWith",
        2,
        2,
        "writeLinesWith(content: Array<String>, charset: String): Binary",
        "Encodes each line followed by `\\n`.",
        write_lines_with,
    )
    .example(
        r#"Binaries::writeLinesWith(["sku,qty", "A1,2"], "UTF-8")"#,
        r#""c2t1LHF0eQpBMSwyCg==" as Binary {base: "64"}"#,
    );
    r.func(
        MODULE,
        "concatWith",
        2,
        2,
        "concatWith(source: Binary, with: Binary): Binary\nconcatWith(source: Binary, with: Null): Binary\nconcatWith(source: Null, with: Binary): Binary",
        "The bytes of both binaries, one after the other.",
        concat_with,
    ).example(r#"Binaries::concatWith(Binaries::fromHex("CAFE"), Binaries::fromHex("F00D"))"#, r#""yv7wDQ==" as Binary {base: "64"}"#);
}

fn to_base64(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = bytes_arg(args, 0)?;
    // Whole groups of three bytes encode alone.
    Ok(Value::string(encode_pieces(
        interp,
        &bytes,
        3 * 21_845,
        bytes.len().div_ceil(3) * 4,
        encode_base64,
    )?))
}

/// `encode` of `bytes` a piece of `piece` bytes at a time, with the
/// deadline checked in between: for an encoding whose pieces encode as
/// the whole does.
fn encode_pieces(
    interp: &mut Interp<'_>,
    bytes: &[u8],
    piece: usize,
    capacity: usize,
    encode: fn(&[u8]) -> String,
) -> Result<String> {
    let mut out = String::with_capacity(capacity);
    for chunk in bytes.chunks(piece) {
        out.push_str(&encode(chunk));
        interp.work(chunk.len())?;
    }
    Ok(out)
}

fn from_base64(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    decode_base64_checked(&text, &mut || interp.check_interrupt())?
        .map(Value::binary)
        .map_err(|reason| invalid_base64(&text, &reason))
}

/// The error for text that is not Base64.
pub(crate) fn invalid_base64(text: &str, reason: &str) -> RuntimeError {
    RuntimeError::coercion(format!(
        "`{}` is not valid Base64: {reason}",
        crate::message::cut(text)
    ))
    .with_kind_label(crate::error::kind::INVALID_ENCODING)
}

/// The error for text that is not hexadecimal.
pub(crate) fn invalid_hex(text: &str, reason: &str) -> RuntimeError {
    RuntimeError::coercion(format!(
        "`{}` is not valid hexadecimal: {reason}",
        crate::message::cut(text)
    ))
    .with_kind_label(crate::error::kind::INVALID_ENCODING)
}

fn to_hex(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = bytes_arg(args, 0)?;
    // The text is marked as hexadecimal.
    Ok(Value::string(encode_pieces(
        interp,
        &bytes,
        1 << 16,
        bytes.len() * 2,
        encode_hex,
    )?)
    .with_metadata(lina_value::Object::from_entries(vec![(
        lina_value::Key::new("base"),
        Value::string("16"),
    )])))
}

fn from_hex(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_arg(args, 0)?;
    let bytes = decode_hex_checked(&text, &mut || interp.check_interrupt())?
        .map_err(|reason| invalid_hex(&text, &reason))?;
    // The bytes remember that they came from hexadecimal text.
    let mut metadata = ObjectBuilder::new();
    metadata.push("base", Value::string("16"));
    Ok(Value::binary(bytes).with_metadata(metadata.build()))
}

fn read_lines_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let bytes = bytes_arg(args, 0)?;
    let name = text_arg(args, 1)?;
    let charset = Charset::lookup(&name).ok_or_else(|| unknown_charset(&name))?;
    let text = charset.decode(&bytes)?;
    interp.tick(text.len() as u64 / 64)?;
    let lines = split_lines(&text);
    interp.check_len(lines.len())?;
    Ok(Value::array(lines.into_iter().map(Value::string).collect()))
}

fn write_lines_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(lines) = arg_at(args, 0).items() else {
        return Err(expecting("Array<String>", arg_at(args, 0).plain()));
    };
    let name = text_arg(args, 1)?;
    let charset = Charset::lookup(&name).ok_or_else(|| unknown_charset(&name))?;
    // The lines are encoded as one text, so a charset with a byte order mark
    // (UTF-16) writes it once, at the start.
    let mut text = String::new();
    for line in lines.iter() {
        let Some(line) = line.as_str() else {
            return Err(expecting("String", &line));
        };
        text.push_str(line);
        text.push('\n');
        interp.check_string_len(text.len())?;
    }
    interp.tick(lines.len() as u64)?;
    let out = charset.encode(&text)?;
    interp.check_string_len(out.len())?;
    Ok(Value::binary(out))
}

fn concat_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match (arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        // The other Binary is the result, with its metadata (`fromHex`'s
        // base); no overload takes two nulls.
        (Value::Null, Value::Null) => Err(crate::stdlib::util::no_overload_in(
            "lina::core::Binaries",
            "concatWith",
            args,
        )),
        (Value::Null, Value::Binary(_)) => Ok(arg_at(args, 1).clone()),
        (Value::Binary(_), Value::Null) => Ok(arg_at(args, 0).clone()),
        (Value::Null, _) => Ok(Value::binary(bytes_arg(args, 1)?)),
        (_, Value::Null) => Ok(Value::binary(bytes_arg(args, 0)?)),
        _ => {
            let left = bytes_arg(args, 0)?;
            let right = bytes_arg(args, 1)?;
            interp.check_string_len(left.len() + right.len())?;
            let mut out = Vec::with_capacity(left.len() + right.len());
            out.extend_from_slice(&left);
            out.extend_from_slice(&right);
            Ok(Value::binary(out))
        }
    }
}

/// Splits text into lines as a line reader does: at `\n`, `\r\n` or `\r`,
/// with no extra line after a final line break.
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    let mut open = false;
    while let Some(c) = chars.next() {
        match c {
            '\n' => {
                lines.push(std::mem::take(&mut current));
                open = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
                open = false;
            }
            other => {
                current.push(other);
                open = true;
            }
        }
    }
    if open {
        lines.push(current);
    }
    lines
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (index, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(BASE64[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn base64_digit(c: char) -> Option<u32> {
    Some(match c {
        'A'..='Z' => c as u32 - 'A' as u32,
        'a'..='z' => c as u32 - 'a' as u32 + 26,
        '0'..='9' => c as u32 - '0' as u32 + 52,
        '+' => 62,
        '/' => 63,
        _ => return None,
    })
}

/// Decodes base64: whitespace (spec 4.8) is skipped, padding is
/// optional, and an error names the reason.
pub(crate) fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    decode_base64_checked(text, &mut || Ok(())).unwrap_or_else(|error| Err(error.message))
}

/// The bytes of Base64 text, or why it is not Base64; `check` is called
/// every 65,536 characters and stops the decoding when it fails.
pub(crate) fn decode_base64_checked(
    text: &str,
    check: &mut dyn FnMut() -> Result<()>,
) -> Result<Result<Vec<u8>, String>> {
    let mut chars = text
        .chars()
        .filter(|&c| !crate::stdlib::strings::unicode::is_whitespace(c))
        .peekable();
    let mut probe = chars.clone();
    match (probe.next(), probe.next()) {
        (None, _) => return Ok(Ok(Vec::new())),
        (Some(_), None) => return Ok(Err("a single character is too short".to_owned())),
        _ => {}
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let mut bits: u32 = 0;
    let mut count = 0;
    let mut index = 0usize;
    while let Some(c) = chars.next() {
        if index & 0xFFFF == 0xFFFF {
            check()?;
        }
        if c == '=' {
            match count {
                2 if chars.peek() == Some(&'=') => {
                    chars.next();
                    index += 2;
                }
                3 => index += 1,
                _ => return Ok(Err("the `=` padding is in the wrong place".to_owned())),
            }
            if chars.peek().is_some() {
                return Ok(Err(format!(
                    "unexpected text after the `=` padding at position {index}"
                )));
            }
            break;
        }
        let Some(digit) = base64_digit(c) else {
            return Ok(Err(format!("`{c}` is not a Base64 character")));
        };
        bits = (bits << 6) | digit;
        count += 1;
        if count == 4 {
            out.extend_from_slice(&[(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
            bits = 0;
            count = 0;
        }
        index += 1;
    }
    if count == 1 {
        return Ok(Err("the last group of characters is incomplete".to_owned()));
    }
    if (count == 2 && bits & 0x0f != 0) || (count == 3 && bits & 0x03 != 0) {
        return Ok(Err("non-zero trailing bits in the last group".to_owned()));
    }
    match count {
        2 => out.push((bits >> 4) as u8),
        3 => out.extend_from_slice(&[(bits >> 10) as u8, (bits >> 2) as u8]),
        _ => {}
    }
    Ok(Ok(out))
}

pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    out
}

/// Lower-case hexadecimal text, as the Crypto digests print it.
pub(crate) fn encode_hex_lower(bytes: &[u8]) -> String {
    encode_hex(bytes).to_ascii_lowercase()
}

pub(crate) fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    decode_hex_checked(text, &mut || Ok(())).unwrap_or_else(|error| Err(error.message))
}

/// The bytes of hexadecimal text, or why it is not hexadecimal; `check` is
/// called every 65,536 characters and stops the decoding when it fails.
pub(crate) fn decode_hex_checked(
    text: &str,
    check: &mut dyn FnMut() -> Result<()>,
) -> Result<Result<Vec<u8>, String>> {
    let mut count = 0usize;
    for piece in text.as_bytes().chunks(1 << 16) {
        // Characters start at the bytes that do not continue one.
        count += piece.iter().filter(|byte| **byte & 0xC0 != 0x80).count();
        check()?;
    }
    if !count.is_multiple_of(2) {
        return Ok(Err("it has an odd number of digits".to_owned()));
    }
    let mut out = Vec::with_capacity(count / 2);
    let mut high = None;
    for (index, c) in text.chars().enumerate() {
        if index & 0xFFFF == 0xFFFF {
            check()?;
        }
        let Some(digit) = c.to_digit(16) else {
            return Ok(Err(format!("`{c}` is not a hexadecimal digit")));
        };
        match high.take() {
            None => high = Some(digit as u8),
            Some(high) => out.push((high << 4) | digit as u8),
        }
    }
    Ok(Ok(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RunOptions;
    use crate::stdlib::util::call_builtin;

    fn call(name: &str, args: &[Value]) -> Result<Value> {
        call_builtin(MODULE, name, args, &RunOptions::default())
    }

    #[test]
    fn base64_round_trips_and_pads() {
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(encode_base64(b"ab"), "YWI=");
        assert_eq!(encode_base64(b"abc"), "YWJj");
        assert_eq!(encode_base64(&[0xfb, 0xff, 0x3e]), "+/8+");
        assert_eq!(decode_base64("YWJjZA==").unwrap(), b"abcd");
        assert_eq!(decode_base64("YWJjZA").unwrap(), b"abcd");
        assert_eq!(decode_base64("YW Jj\nZA==").unwrap(), b"abcd");
        assert_eq!(decode_base64("YW\u{3000}Jj\u{c}ZA==").unwrap(), b"abcd");
        assert!(decode_base64("YW\u{a0}JjZA==").is_err());
        assert_eq!(decode_base64("").unwrap(), b"");
    }

    #[test]
    fn base64_errors_say_why() {
        for text in ["YR==", "YR", "YWJ=", "YWJ", "YU J="] {
            assert!(
                decode_base64(text).unwrap_err().contains("trailing bits"),
                "{text}"
            );
        }
        assert_eq!(
            decode_base64("ab#c").unwrap_err(),
            "`#` is not a Base64 character"
        );
        assert_eq!(
            decode_base64("-_").unwrap_err(),
            "`-` is not a Base64 character"
        );
        assert_eq!(
            decode_base64("U").unwrap_err(),
            "a single character is too short"
        );
        assert_eq!(
            decode_base64("U2hpcG1lbnQ=x").unwrap_err(),
            "unexpected text after the `=` padding at position 12"
        );
        assert_eq!(
            decode_base64("YWJjZ").unwrap_err(),
            "the last group of characters is incomplete"
        );
    }

    #[test]
    fn hex_is_upper_case_and_checks_its_input() {
        assert_eq!(encode_hex(&[0xca, 0xfe, 0x00]), "CAFE00");
        let bytes = call("fromHex", &[Value::string("deadBEEF")]).unwrap();
        assert_eq!(
            bytes
                .metadata()
                .and_then(|m| m.get("base"))
                .and_then(Value::as_str),
            Some("16")
        );
        let text = call("toHex", &[bytes]).unwrap();
        assert_eq!(text.as_str(), Some("DEADBEEF"));
        let odd = call("fromHex", &[Value::string("a1b")]).unwrap_err();
        assert_eq!(
            odd.message,
            "`a1b` is not valid hexadecimal: it has an odd number of digits"
        );
        let bad = call("fromHex", &[Value::string("zz10")]).unwrap_err();
        assert_eq!(
            bad.message,
            "`zz10` is not valid hexadecimal: `z` is not a hexadecimal digit"
        );
        let null = call("toHex", &[Value::Null]).unwrap_err();
        assert!(
            null.message.starts_with("`toHex` cannot take null"),
            "{null:?}"
        );
    }

    #[test]
    fn lines_split_like_a_line_reader() {
        assert_eq!(split_lines("a\nb\n"), ["a", "b"]);
        assert_eq!(split_lines("a\r\n\r\nb\r"), ["a", "", "b"]);
        assert_eq!(split_lines("\n"), [""]);
        assert!(split_lines("").is_empty());
    }

    #[test]
    fn write_lines_writes_one_byte_order_mark() {
        let lines = Value::array(vec![Value::string("Ok"), Value::string("a")]);
        let bytes = call("writeLinesWith", &[lines.clone(), Value::string("UTF-16")]).unwrap();
        let Value::Binary(bytes) = &bytes else {
            panic!("expected a binary")
        };
        assert_eq!(encode_hex(bytes), "FEFF004F006B000A0061000A");
        let bytes = call("writeLinesWith", &[lines, Value::string("UTF-16LE")]).unwrap();
        let Value::Binary(bytes) = &bytes else {
            panic!("expected a binary")
        };
        assert_eq!(encode_hex(bytes), "4F006B000A0061000A00");
        let latin = call(
            "readLinesWith",
            &[
                Value::binary(vec![0x4d, 0xfc, 0x0a, 0x4b]),
                Value::string("ISO-8859-1"),
            ],
        )
        .unwrap();
        assert_eq!(format!("{latin:?}"), "[\"Mü\", \"K\"]");
    }
}
