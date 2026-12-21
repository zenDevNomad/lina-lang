//! Helpers shared by builtin implementations.

// Allowed: bracket depth while splitting type texts, range ends within the
// range, and buffer lengths an encoder reported.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::cmp::Ordering;
use std::sync::Arc;

use lina_value::{Key, Number, Object, Type, Value};

use super::overloads;
use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::message;

/// The standard error for an argument combination no overload accepts:
/// ```upper` cannot take Number `5` ``, with the parameter lists the
/// function declares in the registry as help.
pub fn no_overload(function: &str, args: &[Value]) -> RuntimeError {
    let shown: Vec<String> = args.iter().map(argument_text).collect();
    no_overload_shown(function, &shown)
}

/// [`no_overload`] for the function of a module, when several modules
/// declare the name (`toHex`).
pub fn no_overload_in(module: &str, function: &str, args: &[Value]) -> RuntimeError {
    let shown: Vec<String> = args.iter().map(argument_text).collect();
    let expects = overloads::lookup(module, function).and_then(overloads::parameters);
    no_overload_expecting(function, &shown, expects.as_deref())
}

/// [`no_overload`] with the arguments already described.
pub fn no_overload_shown(function: &str, args: &[String]) -> RuntimeError {
    let expects = overloads::unqualified(function).and_then(overloads::parameters);
    no_overload_expecting(function, args, expects.as_deref())
}

/// The call error with the parameter lists the function takes, one
/// `(A, B)` per line.
pub fn no_overload_expecting(
    function: &str,
    args: &[String],
    expects: Option<&str>,
) -> RuntimeError {
    let takes = expects.map(|expects| {
        let mut combinations: Vec<String> = expects.lines().map(str::to_owned).collect();
        // A long list is cut: the help names the first few.
        if combinations.len() > 6 {
            let more = combinations.len() - 5;
            combinations.truncate(5);
            combinations.push(format!("{more} more"));
        }
        match combinations.as_slice() {
            [init @ .., last] if !init.is_empty() => format!("{} or {last}", init.join(", ")),
            _ => combinations.concat(),
        }
    });
    message::cannot_take(function, args, takes.as_deref())
}

/// An argument as a call error lists it: ``Object `{a: 1}` ``.
pub fn argument_text(value: &Value) -> String {
    message::described(value)
}

/// A value as an error shows it, cut short.
pub fn value_text(value: &Value) -> String {
    message::preview(value)
}

/// The bytes of text a transform works on between two checks of the
/// deadline.
const TEXT_PIECE: usize = 64 * 1024;

/// Applies `apply` to `text` a piece of about 64 KiB at a time, each cut
/// after a character `cut_after` accepts, and checks the deadline and
/// cancellation between pieces: for a transform that gives the same for
/// the whole text as for its pieces cut there (`upper` anywhere, `lower`
/// after whitespace, where the final form of `Σ` cannot depend on what
/// follows). `apply` is told whether it has the first piece. Text without
/// such a character is transformed whole.
pub fn transform_text(
    interp: &crate::eval::Interp<'_>,
    text: &str,
    cut_after: impl Fn(char) -> bool,
    apply: impl Fn(&str, bool) -> String,
) -> Result<String> {
    if text.len() <= TEXT_PIECE {
        return Ok(apply(text, true));
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    while start < text.len() {
        let mut from = (start + TEXT_PIECE).min(text.len());
        while !text.is_char_boundary(from) {
            from -= 1;
        }
        let cut = text[from..]
            .char_indices()
            .find(|(_, ch)| cut_after(*ch))
            .map_or(text.len(), |(at, ch)| from + at + ch.len_utf8());
        out.push_str(&apply(&text[start..cut], start == 0));
        start = cut;
        if start < text.len() {
            interp.check_interrupt()?;
        }
    }
    Ok(out)
}

/// The end of the piece of `text` that starts at `start`: about 64 KiB
/// on, at a character boundary, or the end of the text.
fn piece_end(text: &str, start: usize) -> usize {
    let mut end = (start + TEXT_PIECE).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// The number of characters in `text` before byte `end`, counted 64 KiB at
/// a time with the deadline checked in between.
pub fn char_index_checked(
    interp: &mut crate::eval::Interp<'_>,
    text: &str,
    end: usize,
) -> Result<usize> {
    let text = text.get(..end).unwrap_or(text);
    let mut count = 0;
    let mut start = 0;
    while start < text.len() {
        let stop = piece_end(text, start);
        count += text[start..stop].chars().count();
        interp.work(stop - start)?;
        start = stop;
    }
    Ok(count)
}

/// The byte offset of the character at `index` in `text`, or its length
/// when it has fewer characters, found 64 KiB at a time with the deadline
/// checked in between.
pub fn char_offset_checked(
    interp: &mut crate::eval::Interp<'_>,
    text: &str,
    index: usize,
) -> Result<usize> {
    // A short prefix should not have to count a whole 64 KiB piece.
    if index <= TEXT_PIECE / 4 {
        return Ok(text
            .char_indices()
            .nth(index)
            .map_or(text.len(), |(at, _)| at));
    }
    let mut count = 0;
    let mut start = 0;
    while start < text.len() {
        let stop = piece_end(text, start);
        let piece = &text[start..stop];
        let chars = piece.chars().count();
        if count + chars > index {
            let within = piece
                .char_indices()
                .nth(index - count)
                .map_or(piece.len(), |(at, _)| at);
            return Ok(start + within);
        }
        count += chars;
        interp.work(stop - start)?;
        start = stop;
    }
    Ok(text.len())
}

/// The matches of `target` in `source`, from the start and not
/// overlapping, counted with the text they pass as work (4,096 matches as
/// much as 64 KiB).
pub fn count_matches_checked(
    interp: &mut crate::eval::Interp<'_>,
    source: &str,
    target: &str,
) -> Result<usize> {
    let mut count = 0;
    let mut last = 0;
    for (at, found) in source.match_indices(target) {
        interp.work(at - last + 16)?;
        count += 1;
        last = at + found.len();
    }
    Ok(count)
}

/// The text of a value that stands for text: a String, a Key (its name)
/// or a literal String type. Nothing else is text, so `upper(3)` fails:
/// `3 as String`, `"$(3)"` and `toString(3)` write a value as text.
pub fn coerced_text(value: &Value) -> Option<lina_value::Str> {
    match value.plain() {
        Value::String(text) => Some(text.clone()),
        Value::Key(key) => Some(key.name.clone()),
        Value::Type(ty) => match &*ty.resolved() {
            Type::Literal(Value::String(text)) => Some(text.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Types a call of this arity can take at the given position.
fn parameter_types(
    module: &str,
    function: &str,
    arity: usize,
    index: usize,
) -> impl Iterator<Item = &'static Type> {
    overloads::lookup(module, function)
        .into_iter()
        .flat_map(|builtin| builtin.signatures())
        .filter(move |sig| (sig.required()..=sig.params.len()).contains(&arity))
        .filter_map(move |sig| sig.params.get(index).map(|param| &param.ty))
}

/// Suggest an explicit text conversion only for text parameters.
pub fn text_param_help(module: &str, function: &str, args: &[Value]) -> Option<String> {
    args.iter().enumerate().find_map(|(index, arg)| {
        let help = as_text_help(arg)?;
        parameter_types(module, function, args.len(), index)
            .any(|ty| {
                crate::check::types::members(ty)
                    .iter()
                    .any(|member| matches!(&*member.resolved(), Type::String | Type::Key))
            })
            .then_some(help)
    })
}

/// Suggest a conversion supported by both the signature and the supplied text.
pub fn typed_param_help(module: &str, function: &str, args: &[Value]) -> Option<String> {
    args.iter().enumerate().find_map(|(index, arg)| {
        if !matches!(arg.plain(), Value::String(_)) {
            return None;
        }
        parameter_types(module, function, args.len(), index)
            .find_map(|ty| as_type_help(arg, &ty.resolved()))
    })
}

/// The help for a scalar given where text is expected: the explicit
/// form that writes it as text (``write `3 as String` ``), or `None` for a
/// value that is text already or has no text form.
pub fn as_text_help(value: &Value) -> Option<String> {
    let plain = value.plain();
    if coerced_text(plain).is_some()
        || matches!(
            plain,
            Value::Null
                | Value::Array(_)
                | Value::Range(_)
                | Value::Object(_)
                | Value::Function(_)
                | Value::Binary(_)
        )
        || coerce::to_string(plain, None).is_err()
    {
        return None;
    }
    let shown = coerce::inline_text(plain, 31);
    let shown = if shown.chars().count() <= 30 && !shown.contains('\n') {
        shown
    } else {
        "value".to_owned()
    };
    Some(format!(
        "only a String is text: write `{shown} as String` or `\"$({shown})\"`"
    ))
}

/// The help for a String where a Number, a Boolean or a date is expected:
/// the explicit conversion (``write `"3" as Number` ``). `None` when the
/// value is not a String, or its text does not convert to `target`.
pub fn as_type_help(value: &Value, target: &Type) -> Option<String> {
    if !matches!(value.plain(), Value::String(_)) {
        return None;
    }
    if let Type::Union(members) = target {
        return members
            .iter()
            .find_map(|member| as_type_help(value, &member.resolved()));
    }
    if !matches!(
        target,
        Type::Number
            | Type::Boolean
            | Type::Date
            | Type::DateTime
            | Type::LocalDateTime
            | Type::Time
            | Type::LocalTime
            | Type::Period
            | Type::TimeZone
    ) {
        return None;
    }
    coerce::convert(value, target).ok()?;
    let shown = coerce::inline_text(value, 31);
    let shown = if shown.chars().count() <= 30 && !shown.contains('\n') {
        shown
    } else {
        "value".to_owned()
    };
    let name = target.name();
    Some(format!(
        "a String is not a {name}: write `{shown} as {name}`"
    ))
}

/// [`as_type_help`] for a String that reads as a Number, a Boolean or a
/// date or time, whichever its text spells (`"2024-01-01"` is a Date).
pub fn as_spelled_type_help(value: &Value) -> Option<String> {
    let Value::String(text) = value.plain() else {
        return None;
    };
    if let Some(help) = as_type_help(value, &Type::Number) {
        return Some(help);
    }
    if matches!(&**text, "true" | "false") {
        return as_type_help(value, &Type::Boolean);
    }
    let target = match coerce::parse_temporal_literal(text)? {
        Value::Date(_) => Type::Date,
        Value::DateTime(_) => Type::DateTime,
        Value::LocalDateTime(_) => Type::LocalDateTime,
        Value::Time(_) => Type::Time,
        Value::LocalTime(_) => Type::LocalTime,
        _ => return None,
    };
    as_type_help(value, &target)
}

pub fn key_value(key: &Key) -> Value {
    Value::Key(Arc::new(key.clone()))
}

pub fn index_value(index: usize) -> Value {
    Value::Number(Number::from_usize(index))
}

pub fn object(value: &Value) -> Option<&Object> {
    value.as_object()
}

/// Requires a function argument.
pub fn function<'v>(args: &'v [Value], index: usize, name: &str) -> Result<&'v Value> {
    match args.get(index) {
        Some(value) if matches!(value.plain(), Value::Function(_)) => Ok(value),
        found => Err(crate::eval::expected(name, index, "Function", found)),
    }
}

/// `value` as a `usize`, clamped to `0..=usize::MAX`: the same on 32- and
/// 64-bit targets for every count and position that fits the text or
/// collection it applies to.
pub fn clamp_usize(value: i64) -> usize {
    if value <= 0 {
        0
    } else {
        usize::try_from(value).unwrap_or(usize::MAX)
    }
}

/// A whole number used as an index, count or size, saturating at the `i64`
/// range. A fractional number is rejected rather than rounded: `what` names
/// the argument in the error (`the index must be a whole number, got 1.5`).
pub fn whole_number(number: &Number, what: &str) -> Result<i64> {
    if number.is_integer() {
        Ok(number.trunc_i64_saturating())
    } else {
        Err(crate::message::invalid_argument(format!(
            "the {what} must be a whole number, got {number}"
        )))
    }
}

/// Total order used for sorting: values of the same kind compare naturally;
/// other combinations order by kind.
pub fn sort_compare(a: &Value, b: &Value) -> Ordering {
    a.op_compare(b)
        .unwrap_or_else(|| kind_rank(a).cmp(&kind_rank(b)))
}

fn kind_rank(value: &Value) -> u8 {
    match value.plain() {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        Value::String(_) | Value::Key(_) => 3,
        Value::Date(_) => 4,
        Value::LocalDateTime(_) => 5,
        Value::DateTime(_) => 6,
        Value::LocalTime(_) => 7,
        Value::Time(_) => 8,
        Value::Array(_) | Value::Range(_) => 9,
        Value::Object(_) => 10,
        _ => 11,
    }
}

/// String length in characters (Unicode scalar values).
pub fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// The characters (Unicode scalar values) of a string, as Lina indexes it.
pub fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// Rebuilds text from characters.
pub fn from_chars(chars: &[char]) -> String {
    chars.iter().collect()
}

/// A Unicode scalar and its byte offset. Negative positions count from
/// the end, including when a character takes multiple bytes.
pub fn character_at(text: &str, position: i64) -> Option<(usize, char)> {
    let index = if position < 0 {
        position.unsigned_abs() - 1
    } else {
        position as u64
    };
    let n = usize::try_from(index).ok()?;
    if n >= text.len() {
        return None;
    }
    if position < 0 {
        text.char_indices().nth_back(n)
    } else {
        text.char_indices().nth(n)
    }
}

/// Runs a step of a recursive walk over a value, growing the stack when it
/// runs low, so deep but depth-limited values cannot overflow it.
pub fn with_stack<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, f)
}

/// How a value appears in type errors: scalars as literals,
/// other values by type name.
pub fn shown(value: &Value) -> String {
    match value.plain() {
        // Combining marks are escaped (`"e\u0301"`).
        Value::String(text) => {
            let mut out = String::from("\"");
            for ch in text.chars() {
                if is_combining_mark(ch) {
                    out.push_str(&format!("\\u{:04x}", ch as u32));
                } else {
                    out.push(ch);
                }
            }
            out.push('"');
            out
        }
        Value::Number(number) => match number.source_text() {
            Some(text) => text.to_owned(),
            None => number.to_canonical_string(),
        },
        Value::Bool(value) => value.to_string(),
        other => other.type_name().to_owned(),
    }
}

/// Unicode's combining diacritical marks.
fn is_combining_mark(ch: char) -> bool {
    matches!(ch,
        '\u{300}'..='\u{36f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}')
}

/// A Binary argument. Strings and keys are accepted as their UTF-8 bytes;
/// numbers, booleans and structures are not.
pub fn bytes_arg(args: &[Value], index: usize) -> Result<Arc<[u8]>> {
    let value = args.get(index).unwrap_or(&lina_value::NULL);
    match value.plain() {
        Value::Binary(bytes) => Ok(bytes.clone()),
        // Text is its UTF-8 bytes. A Number is no byte: `toBase64(2)`
        // fails, `2 as Binary` is explicit.
        // Copied once, straight from the text.
        Value::String(text) => Ok(Arc::from(text.as_bytes())),
        Value::Key(key) => Ok(Arc::from(key.name.as_bytes())),
        other => Err(expecting("Binary", other).for_argument()),
    }
}

/// The argument at `index`. The evaluator checks a call's arity against
/// the registry before it calls a builtin, so the argument exists; a
/// missing one reads as `null` instead of panicking.
pub(crate) fn arg_at(args: &[Value], index: usize) -> &Value {
    args.get(index).unwrap_or(&lina_value::NULL)
}

/// A String argument (or a Key, as its name); other values fail.
pub fn text_arg(args: &[Value], index: usize) -> Result<String> {
    let value = args.get(index).unwrap_or(&lina_value::NULL);
    coerced_text(value)
        .map(|s| s.to_string())
        .ok_or_else(|| expecting("String", value.plain()).for_argument())
}

/// A character encoding, by its standard name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    /// Reads a byte order mark (big endian without one); writes a
    /// big-endian byte order mark before any non-empty text.
    Utf16,
    Utf16Be,
    Utf16Le,
    Utf32Be,
    Utf32Le,
    Latin1,
    Ascii,
    Other(&'static encoding_rs::Encoding),
}

impl Charset {
    /// Looks up a charset by its canonical or WHATWG name, ignoring case.
    pub fn lookup(name: &str) -> Option<Charset> {
        let lower = name.trim().to_ascii_lowercase();
        Some(match lower.as_str() {
            "utf-8" | "utf8" => Charset::Utf8,
            "utf-16" | "utf16" => Charset::Utf16,
            "utf-16be" | "utf16be" | "unicodebigunmarked" => Charset::Utf16Be,
            "utf-16le" | "utf16le" | "unicodelittleunmarked" => Charset::Utf16Le,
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
        })
    }

    /// The charset's canonical name, for messages.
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

    /// Encodes text. A character the charset cannot represent is an error
    /// (`LR002`), never replaced: the bytes always decode to the text.
    pub fn encode(self, text: &str) -> Result<Vec<u8>> {
        let unencodable = |ch: char| {
            RuntimeError::coercion(format!(
                "cannot encode the character `{ch}` (U+{:04X}) in {}",
                u32::from(ch),
                self.name()
            ))
            .with_help("choose an encoding that holds every character, such as UTF-8")
        };
        Ok(match self {
            Charset::Utf8 => text.as_bytes().to_vec(),
            Charset::Utf16 => {
                let mut out = Vec::with_capacity(text.len().saturating_mul(2).saturating_add(2));
                if !text.is_empty() {
                    out.extend_from_slice(&[0xFE, 0xFF]);
                }
                text.encode_utf16()
                    .for_each(|unit| out.extend_from_slice(&unit.to_be_bytes()));
                out
            }
            Charset::Utf16Be => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            Charset::Utf16Le => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            Charset::Utf32Be => text
                .chars()
                .flat_map(|c| u32::from(c).to_be_bytes())
                .collect(),
            Charset::Utf32Le => text
                .chars()
                .flat_map(|c| u32::from(c).to_le_bytes())
                .collect(),
            Charset::Latin1 => text
                .chars()
                .map(|c| u8::try_from(u32::from(c)).map_err(|_| unencodable(c)))
                .collect::<Result<_>>()?,
            Charset::Ascii => text
                .chars()
                .map(|c| {
                    if c.is_ascii() {
                        Ok(c as u8)
                    } else {
                        Err(unencodable(c))
                    }
                })
                .collect::<Result<_>>()?,
            Charset::Other(encoding) => encode_with(encoding, text).map_err(unencodable)?,
        })
    }

    /// Decodes bytes. Bytes that are not valid in the charset are an error
    /// (`LR002`) naming the offset of the first bad byte, never replaced.
    /// UTF-16 reads a byte order mark, and is big endian without one.
    pub fn decode(self, bytes: &[u8]) -> Result<String> {
        let malformed = |offset: usize| {
            RuntimeError::coercion(format!(
                "the bytes are not valid {}: byte {offset} starts a bad sequence",
                self.name()
            ))
            .with_help("name the encoding the bytes were written in")
        };
        match self {
            Charset::Utf8 => std::str::from_utf8(bytes)
                .map(str::to_owned)
                .map_err(|error| malformed(error.valid_up_to())),
            Charset::Utf16 => match bytes {
                [0xFF, 0xFE, rest @ ..] => {
                    decode_utf16_bytes(rest, false).map_err(|at| malformed(at + 2))
                }
                [0xFE, 0xFF, rest @ ..] => {
                    decode_utf16_bytes(rest, true).map_err(|at| malformed(at + 2))
                }
                _ => decode_utf16_bytes(bytes, true).map_err(malformed),
            },
            Charset::Utf16Be => decode_utf16_bytes(bytes, true).map_err(malformed),
            Charset::Utf16Le => decode_utf16_bytes(bytes, false).map_err(malformed),
            Charset::Utf32Be | Charset::Utf32Le => bytes
                .chunks(4)
                .enumerate()
                .map(|(index, quad)| match quad {
                    [a, b, c, d] => {
                        let code = if self == Charset::Utf32Be {
                            u32::from_be_bytes([*a, *b, *c, *d])
                        } else {
                            u32::from_le_bytes([*a, *b, *c, *d])
                        };
                        char::from_u32(code).ok_or_else(|| malformed(index * 4))
                    }
                    _ => Err(malformed(index * 4)),
                })
                .collect(),
            Charset::Latin1 => Ok(bytes.iter().map(|byte| char::from(*byte)).collect()),
            Charset::Ascii => match bytes.iter().position(|byte| !byte.is_ascii()) {
                Some(offset) => Err(malformed(offset)),
                None => Ok(bytes.iter().map(|byte| char::from(*byte)).collect()),
            },
            Charset::Other(encoding) => {
                let mut decoder = encoding.new_decoder_without_bom_handling();
                let mut out = String::with_capacity(bytes.len().saturating_mul(2));
                let mut offset = 0;
                loop {
                    out.reserve(bytes.len().saturating_sub(offset).saturating_mul(3) + 16);
                    let (result, read) = decoder.decode_to_string_without_replacement(
                        &bytes[offset..],
                        &mut out,
                        true,
                    );
                    offset += read;
                    match result {
                        encoding_rs::DecoderResult::InputEmpty => return Ok(out),
                        encoding_rs::DecoderResult::OutputFull => {}
                        encoding_rs::DecoderResult::Malformed(length, extra) => {
                            let bad = offset - usize::from(length) - usize::from(extra);
                            return Err(malformed(bad));
                        }
                    }
                }
            }
        }
    }
}

/// UTF-16 text; `Err` holds the byte offset of an odd trailing byte or an
/// unpaired surrogate.
fn decode_utf16_bytes(bytes: &[u8], big_endian: bool) -> std::result::Result<String, usize> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|[a, b]| {
        if big_endian {
            u16::from_be_bytes([*a, *b])
        } else {
            u16::from_le_bytes([*a, *b])
        }
    });
    let mut out = String::with_capacity(bytes.len());
    let mut offset = 0;
    for unit in char::decode_utf16(units) {
        match unit {
            Ok(ch) => {
                out.push(ch);
                offset += ch.len_utf16() * 2;
            }
            Err(_) => return Err(offset),
        }
    }
    if rest.is_empty() {
        Ok(out)
    } else {
        Err(bytes.len() - 1)
    }
}

/// Text in an `encoding_rs` encoding; `Err` holds the first character the
/// encoding cannot represent.
fn encode_with(
    encoding: &'static encoding_rs::Encoding,
    text: &str,
) -> std::result::Result<Vec<u8>, char> {
    let mut encoder = encoding.new_encoder();
    let mut out = Vec::with_capacity(text.len().saturating_add(16));
    let mut rest = text;
    loop {
        let mut buffer = [0u8; 1024];
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(rest, &mut buffer, true);
        out.extend_from_slice(&buffer[..written]);
        rest = &rest[read..];
        match result {
            encoding_rs::EncoderResult::InputEmpty => return Ok(out),
            encoding_rs::EncoderResult::OutputFull => {}
            encoding_rs::EncoderResult::Unmappable(ch) => return Err(ch),
        }
    }
}

/// Calls the builtin `module::name` with evaluated arguments, for tests of
/// the standard library.
#[cfg(test)]
pub(crate) fn call_builtin(
    module: &str,
    name: &str,
    args: &[Value],
    options: &crate::RunOptions,
) -> Result<Value> {
    let parsed = lina_lower::parse("---\nnull");
    let program = crate::compile(
        &parsed.module,
        &crate::NoModules,
        &crate::CompileOptions::default(),
    )
    .map_err(|errors| RuntimeError::internal(format!("{errors:?}")))?;
    let inputs = std::collections::HashMap::new();
    let mut interp = crate::eval::Interp::new(&program, options, &inputs);
    let id = crate::registry::registry()
        .lookup(module, name)
        .ok_or_else(|| RuntimeError::internal(format!("no builtin {module}::{name}")))?;
    interp.call_builtin(id, args, lina_tree::Span::new(0, 0))
}

/// The function value of a builtin, for tests that pass callbacks.
#[cfg(test)]
pub(crate) fn builtin_value(module: &str, name: &str) -> Value {
    let registry = crate::registry::registry();
    match registry.lookup(module, name) {
        Some(id) => registry.function_value(id),
        None => Value::Null,
    }
}
/// The error for a charset name Lina does not know.
pub fn unknown_charset(name: &str) -> RuntimeError {
    message::invalid_argument(format!("`{name}` is not a known charset"))
        .with_help("use a charset such as \"UTF-8\", \"UTF-16\", \"ISO-8859-1\" or \"US-ASCII\"")
}

/// Fails when an options or parts object has a field that is not one of
/// `known`, so a misspelt field (`minute` for `minutes`) is not silently
/// ignored.
pub fn only_known_fields(object: &Object, known: &[&str], what: &str, noun: &str) -> Result<()> {
    match object.iter().find(|(key, _)| !known.contains(&&*key.name)) {
        None => Ok(()),
        Some((key, _)) => Err(message::invalid_argument(format!(
            "{what} has no {noun} `{}`",
            key.name
        ))
        .with_help(format!(
            "the {noun}s are {}",
            known
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// A time zone named by text (`"Europe/Berlin"`, `"+02:00"`, `"Z"`), or
/// the error that the text is not a time zone.
pub fn zone_from_text(text: &str) -> Result<lina_value::TimeZone> {
    lina_value::temporal::parse_time_zone(text).ok_or_else(|| not_a_time_zone(text))
}

/// The error for text that names no time zone.
pub fn not_a_time_zone(text: &str) -> RuntimeError {
    RuntimeError::coercion(format!("`{}` is not a time zone", message::cut(text))).with_help(
        "write a zone id such as \"Europe/Berlin\" (case matters) or an offset such as \"+02:00\"",
    )
}

/// The error for an argument or result of the wrong type.
pub fn expecting(expected: &str, found: &Value) -> RuntimeError {
    let error = message::mismatch(expected, found);
    let help = match expected {
        "String" => as_text_help(found),
        "Number" => as_type_help(found, &Type::Number),
        "Boolean" => as_type_help(found, &Type::Boolean),
        "Date" => as_type_help(found, &Type::Date),
        "DateTime" => as_type_help(found, &Type::DateTime),
        "TimeZone" => as_type_help(found, &Type::TimeZone),
        _ => None,
    };
    match help {
        Some(help) => error.with_help(help),
        None => error,
    }
}

/// The error when no overload accepts the arguments, for example a
/// callback with the wrong number of parameters.
pub fn unable_to_call(function: &str, args: &[Value]) -> RuntimeError {
    let shown_args: Vec<String> = args
        .iter()
        .map(|arg| match lambda_params(arg) {
            Some(params) => format!("Function `({}) -> …`", params.join(", ")),
            None => message::described(arg),
        })
        .collect();
    message::cannot_take(function, &shown_args, None)
}

fn lambda_params(function: &Value) -> Option<Vec<String>> {
    let Value::Function(function) = function.plain() else {
        return None;
    };
    let closure = function.downcast::<crate::eval::Closure>()?;
    Some(
        closure
            .template
            .params
            .iter()
            .map(|param| param.name.to_string())
            .collect(),
    )
}

/// True when a callback can be called with exactly `count` arguments, as
/// function types require. Trailing lambda parameters with
/// defaults may stay unbound. Implicit `$` lambdas are built with the
/// callback's arity by the parser.
pub fn accepts_args(function: &Value, count: usize) -> bool {
    let Value::Function(callable) = function.plain() else {
        return false;
    };
    if let Some(closure) = callable.downcast::<crate::eval::Closure>() {
        let params = &closure.template.params;
        let required = params
            .iter()
            .take_while(|param| param.default.is_none())
            .count();
        // A lambda may declare fewer parameters than the callback receives
        // (`xs firstWith ((x) -> …)`); that is rejected only for
        // prefix calls, which the compiler checks.
        return required <= count;
    }
    if let Some(builtin) = callable.downcast::<crate::registry::BuiltinValue>() {
        let builtin = crate::registry::registry().get(builtin.id);
        return builtin.min_args <= count && count <= builtin.max_args;
    }
    callable.arity() == count
}

/// The callback argument at `index`, which must accept `count` arguments.
pub fn callback<'v>(
    function: &str,
    args: &'v [Value],
    index: usize,
    count: usize,
) -> Result<&'v Value> {
    match args.get(index) {
        Some(value) if accepts_args(value, count) => Ok(value),
        _ => Err(unable_to_call(function, args)),
    }
}

/// The Boolean a criteria callback returned. Nothing else counts: a
/// criteria that returns the String `"true"` fails.
pub fn criterion(value: &Value) -> Result<bool> {
    match value.plain() {
        Value::Bool(value) => Ok(*value),
        other => Err(boolean_expected(
            format!("expected Boolean, got {}", message::described(other)),
            other,
        )),
    }
}

/// A Boolean-expected error with the help for a String that spells one:
/// ``a String is not a Boolean: write `"true" as Boolean` ``.
pub fn boolean_expected(text: String, value: &Value) -> RuntimeError {
    let error = RuntimeError::type_error(text).with_kind_label(crate::error::kind::TYPE_MISMATCH);
    match as_type_help(value, &Type::Boolean) {
        Some(help) => error.with_help(help),
        None => error,
    }
}

/// A Number argument. Text is not read as one: `"3"` fails, with the
/// help ``write `"3" as Number` ``.
pub fn number_like(args: &[Value], index: usize) -> Result<Number> {
    let value = args.get(index).unwrap_or(&lina_value::NULL);
    match value.plain() {
        Value::Number(number) => Ok(number.clone()),
        other => Err(expecting("Number", other)),
    }
}

/// A key's attributes as an object; empty when it has none.
pub fn attributes_value(key: &Key) -> Value {
    let entries = key
        .attributes()
        .map(|attributes| {
            attributes
                .iter()
                .map(|(name, value)| {
                    (
                        Key::new(name.name.clone()).with_namespace(name.namespace.clone()),
                        value.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Value::Object(Object::from_entries(entries))
}

/// A Number argument; text is not one.
pub fn auto_number(value: &Value) -> Option<Number> {
    match value.plain() {
        Value::Number(number) => Some(number.clone()),
        _ => None,
    }
}

/// The parameter names of a builtin's first longest overload.
pub fn printed_param_names(module: &str, name: &str) -> Option<Vec<String>> {
    let registry = crate::registry::registry();
    let id = registry.lookup(module, name)?;
    let signature = registry
        .get(id)
        .signatures()
        .iter()
        .rev()
        .max_by_key(|signature| signature.params.len())?;
    Some(
        signature
            .params
            .iter()
            .map(|param| param.name.clone())
            .collect(),
    )
}

#[cfg(test)]
mod clamp_tests {
    #[test]
    fn signed_character_offsets_agree_with_indexed_scalars() {
        for text in ["", "ascii", "💚", "🇦🇹e\u{301}é\r\n𐐷"] {
            let indices = text.char_indices().collect::<Vec<_>>();
            for position in (-30i64..=30).chain([i64::MIN, i64::MAX]) {
                let index = if position < 0 {
                    indices.len() as i64 + position
                } else {
                    position
                };
                let expected = usize::try_from(index)
                    .ok()
                    .and_then(|i| indices.get(i))
                    .copied();
                assert_eq!(super::character_at(text, position), expected);
            }
        }
    }

    #[test]
    fn counts_clamp_instead_of_wrapping() {
        assert_eq!(super::clamp_usize(-5), 0);
        assert_eq!(super::clamp_usize(0), 0);
        assert_eq!(super::clamp_usize(7), 7);
        // `usize::MAX` on 32-bit targets, the value itself on 64-bit ones:
        // either is more than any text or collection holds.
        let huge = super::clamp_usize(i64::MAX);
        assert!(huge >= u32::MAX as usize, "{huge}");
    }
}
