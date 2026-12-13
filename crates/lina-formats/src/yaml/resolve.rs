//! Scalar typing, shared by the reader (which types plain scalars) and the
//! writer (which quotes strings the reader would not read back as strings).
//!
//! Untagged plain scalars are typed by YAML 1.2's core schema, with
//! booleans in any letter case:
//!
//! - null: the empty scalar, `~`, `null`, `Null`, `NULL`;
//! - booleans: `true` and `false` in any letter case (`TRUE`, `tRuE`),
//!   never `yes`/`no`/`on`/`off`;
//! - integers: `[-+]?[0-9]+`, `0x[0-9a-fA-F]+` and `0o[0-7]+`, of any size.
//!   Other spellings (`0X1F`, `0x-1`, `0b101`) are strings;
//! - floats: `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`, keeping
//!   the lexeme's scale;
//! - infinities and NaN: `[-+]?(.inf|.Inf|.INF)` and `.nan|.NaN|.NAN` are
//!   floats Lina's decimal numbers cannot hold, so they are an error.
//!
//! Everything else is a string.

use lina_value::{Number, Value};

/// What an untagged plain scalar resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Null,
    Bool(bool),
    Decimal,
    Hex,
    Octal,
    Float,
    Infinity,
    NaN,
    Str,
}

/// Classifies a plain scalar without converting it.
pub(crate) fn classify(text: &str) -> Class {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Class::Null,
        ".nan" | ".NaN" | ".NAN" => return Class::NaN,
        _ => {}
    }
    if text.eq_ignore_ascii_case("true") {
        return Class::Bool(true);
    }
    if text.eq_ignore_ascii_case("false") {
        return Class::Bool(false);
    }
    let bytes = text.as_bytes();
    if is_decimal_int(bytes) {
        Class::Decimal
    } else if digits_after(text, "0x", 16) {
        Class::Hex
    } else if digits_after(text, "0o", 8) {
        Class::Octal
    } else if is_float(bytes) {
        Class::Float
    } else if is_infinity(text) {
        Class::Infinity
    } else {
        Class::Str
    }
}

/// Whether the writer must quote `text` so that it does not read back as
/// another type (or fail, for `.inf` and `.nan`).
pub(crate) fn looks_typed(text: &str) -> bool {
    classify(text) != Class::Str
}

/// `[-+]?[0-9]+`
fn is_decimal_int(bytes: &[u8]) -> bool {
    let digits = match bytes.first() {
        Some(b'-' | b'+') => &bytes[1..],
        _ => bytes,
    };
    !digits.is_empty() && digits.iter().all(u8::is_ascii_digit)
}

/// `prefix` followed by one or more digits of `radix`.
fn digits_after(text: &str, prefix: &str, radix: u32) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|ch| ch.is_digit(radix)))
}

/// `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`
fn is_float(bytes: &[u8]) -> bool {
    let mut index = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let int_start = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    let int_digits = index - int_start;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if int_digits == 0 && index == start {
            return false;
        }
    } else if int_digits == 0 {
        return false;
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'-' | b'+')) {
            index += 1;
        }
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == start {
            return false;
        }
    }
    index == bytes.len()
}

/// `[-+]?(\.inf|\.Inf|\.INF)`
fn is_infinity(text: &str) -> bool {
    let rest = text.strip_prefix(['-', '+']).unwrap_or(text);
    matches!(rest, ".inf" | ".Inf" | ".INF")
}

/// The outcome of converting a scalar.
pub(crate) enum Converted {
    Value(Value),
    /// An infinity or NaN, which Lina's numbers cannot hold.
    NotANumber,
}

/// Resolves an untagged plain scalar to a value.
pub(crate) fn resolve_plain(text: &str) -> Converted {
    match classify(text) {
        Class::Null => Converted::Value(Value::Null),
        Class::Bool(value) => Converted::Value(Value::Bool(value)),
        Class::Decimal | Class::Hex | Class::Octal | Class::Float => match number(text) {
            Some(number) => Converted::Value(Value::Number(number)),
            // Only an exponent too large for Lina's numbers fails.
            None => Converted::NotANumber,
        },
        Class::Infinity | Class::NaN => Converted::NotANumber,
        Class::Str => Converted::Value(Value::from(text)),
    }
}

/// The number a decimal, hexadecimal (`0x`), octal (`0o`) or float lexeme
/// stands for, as `!!int` and `!!float` and plain scalars read them.
/// `None` also for a number beyond the bounds of Lina's numbers (more than
/// 100,000 digits), which is refused before it is parsed.
pub(crate) fn number(text: &str) -> Option<Number> {
    for (prefix, radix) in [("0x", 16), ("0o", 8)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            if !digits_after(text, prefix, radix) {
                return None;
            }
            return Number::parse_radix(digits, radix)?.bounded().ok();
        }
    }
    parse_decimal_lexeme(text)?.bounded().ok()
}

/// Parses a decimal lexeme: an optional sign,
/// digits with an optional fraction (either part may be empty, not both)
/// and an optional exponent. The value keeps the lexeme's scale.
pub(crate) fn parse_decimal_lexeme(text: &str) -> Option<Number> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let negative = match bytes.first() {
        Some(b'-') => {
            index += 1;
            true
        }
        Some(b'+') => {
            index += 1;
            false
        }
        _ => false,
    };
    let int_start = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    let int_part = text.get(int_start..index)?;
    let mut fraction = "";
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        fraction = text.get(start..index)?;
    }
    if int_part.is_empty() && fraction.is_empty() {
        return None;
    }
    let mut exponent = "";
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        let start = index + 1;
        index = start;
        if matches!(bytes.get(index), Some(b'-' | b'+')) {
            index += 1;
        }
        let digits = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == digits {
            return None;
        }
        exponent = text.get(start..index)?;
    }
    if index != bytes.len() {
        return None;
    }
    let int_part = int_part.trim_start_matches('0');
    let mut normalized = String::with_capacity(text.len() + 2);
    if negative {
        normalized.push('-');
    }
    normalized.push_str(if int_part.is_empty() { "0" } else { int_part });
    if !fraction.is_empty() {
        normalized.push('.');
        normalized.push_str(fraction);
    }
    if !exponent.is_empty() {
        normalized.push('e');
        normalized.push_str(exponent);
    }
    Number::parse(&normalized)
}

/// Whether `text` is a YAML 1.1 style timestamp, as `!!timestamp` requires:
/// `YYYY-M-D`, optionally followed by `T`, `t` or blanks, a time
/// `H:MM[:SS][.fraction]`, and an optional zone (`Z`, or `±H[:MM]`, after
/// optional blanks).
pub(crate) fn is_timestamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    let digits = |index: &mut usize, min: usize, max: usize| -> Option<u32> {
        let start = *index;
        let mut value = 0u32;
        while *index - start < max && bytes.get(*index).is_some_and(u8::is_ascii_digit) {
            value = value * 10 + u32::from(bytes[*index] - b'0');
            *index += 1;
        }
        (*index - start >= min).then_some(value)
    };
    let expect = |index: &mut usize, byte: u8| -> bool {
        if bytes.get(*index) == Some(&byte) {
            *index += 1;
            true
        } else {
            false
        }
    };
    if digits(&mut index, 4, 4).is_none() || !expect(&mut index, b'-') {
        return false;
    }
    let Some(month) = digits(&mut index, 1, 2) else {
        return false;
    };
    if !expect(&mut index, b'-') {
        return false;
    }
    let Some(day) = digits(&mut index, 1, 2) else {
        return false;
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return false;
    }
    if index == bytes.len() {
        return true;
    }
    match bytes.get(index) {
        Some(b'T' | b't') => index += 1,
        Some(b' ' | b'\t') => {
            while matches!(bytes.get(index), Some(b' ' | b'\t')) {
                index += 1;
            }
        }
        _ => return false,
    }
    if digits(&mut index, 1, 2).is_none() || !expect(&mut index, b':') {
        return false;
    }
    if digits(&mut index, 2, 2).is_none() {
        return false;
    }
    if expect(&mut index, b':') && digits(&mut index, 2, 2).is_none() {
        return false;
    }
    if expect(&mut index, b'.') {
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    while matches!(bytes.get(index), Some(b' ' | b'\t')) {
        index += 1;
    }
    match bytes.get(index) {
        None => true,
        Some(b'Z') => index + 1 == bytes.len(),
        Some(b'+' | b'-') => {
            index += 1;
            if digits(&mut index, 1, 2).is_none() {
                return false;
            }
            if expect(&mut index, b':') && digits(&mut index, 2, 2).is_none() {
                return false;
            }
            index == bytes.len()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        match &resolve_plain(text) {
            Converted::Value(Value::String(text)) => format!("str:{text}"),
            Converted::Value(Value::Number(number)) => number.to_canonical_string(),
            Converted::Value(value) => format!("{value:?}"),
            Converted::NotANumber => "error".to_owned(),
        }
    }

    #[test]
    fn resolves_plain_scalars() {
        assert_eq!(plain("123"), "123");
        assert_eq!(plain("+017"), "17");
        assert_eq!(plain("1.0e+3"), "1.0E+3");
        assert_eq!(plain("5."), "5");
        assert_eq!(plain("-1.e3"), "-1E+3");
        assert_eq!(plain("+1.5"), "1.5");
        assert_eq!(plain(".5"), "0.5");
        assert_eq!(plain("00.5"), "0.5");
        assert_eq!(plain("1_000"), "str:1_000");
        // Hexadecimal and octal integers of any size.
        assert_eq!(plain("0x1F"), "31");
        assert_eq!(plain("0x7FFFFFFF"), "2147483647");
        assert_eq!(plain("0x80000000"), "2147483648");
        assert_eq!(plain("0xFFFFFFFFFFFFFFFFFF"), "4722366482869645213695");
        assert_eq!(plain("0o17"), "15");
        assert_eq!(plain("0X1F"), "str:0X1F");
        assert_eq!(plain("0x-1"), "str:0x-1");
        assert_eq!(plain("0o8"), "str:0o8");
        // Infinities and NaN in every core spelling cannot be numbers.
        for text in [
            ".inf", ".Inf", ".INF", "+.inf", "-.inf", "-.Inf", ".nan", ".NaN", ".NAN",
        ] {
            assert_eq!(plain(text), "error", "{text}");
        }
        assert_eq!(plain("-.nan"), "str:-.nan");
        assert_eq!(plain(".iNf"), "str:.iNf");
        // Booleans in any letter case.
        assert_eq!(plain("yes"), "str:yes");
        assert_eq!(plain("tRuE"), "true");
        assert_eq!(plain("FALSE"), "false");
        // The writer quotes whatever reads as another type.
        for text in ["0x1F", "0o17", "+1.5", ".5", "tRuE", ".inf", ".NaN", "~"] {
            assert!(looks_typed(text), "{text}");
        }
        assert!(!looks_typed("0X1F"));
    }

    #[test]
    fn parses_decimal_lexemes() {
        let text = |t: &str| parse_decimal_lexeme(t).map(|n| n.to_canonical_string());
        assert_eq!(text("+.5e-3").as_deref(), Some("0.0005"));
        assert_eq!(text("007").as_deref(), Some("7"));
        assert_eq!(text("1."), Some("1".into()));
        assert_eq!(text("."), None);
        assert_eq!(text(" 12"), None);
        assert_eq!(text("0x10"), None);
    }

    #[test]
    fn recognises_timestamps() {
        assert!(is_timestamp("2020-01-01"));
        assert!(is_timestamp("2020-1-1"));
        assert!(is_timestamp("2001-12-14 21:59:43.10 -5"));
        assert!(is_timestamp("2020-01-01T10:20"));
        assert!(is_timestamp("2020-01-01  10:20:30  Z"));
        assert!(!is_timestamp("20200101"));
        assert!(!is_timestamp("2020-13-45"));
        assert!(!is_timestamp("2020-01-01T10:20:30+0200"));
        assert!(!is_timestamp("2020-01-01 "));
    }
}
