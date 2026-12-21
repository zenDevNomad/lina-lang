//! `lina::Core` string functions.
//!
//! Lengths and indexes count characters (Unicode scalar values). Numbers, booleans and dates passed where a String is
//! expected are written as text first.

// Allowed: offsets into the text being searched, compared with its length,
// and arguments after the registry checked the arity.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;

use lina_tree::Span;
use lina_value::{Captures, Number, Pattern, RegexValue, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::grow;
use crate::registry::Streaming;
use crate::registry::{CORE, NativeClosure, RegistryBuilder};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{char_index_checked, coerced_text as text, no_overload};
use crate::stream::FoldKind;

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        CORE,
        "splitBy",
        2,
        2,
        "splitBy(text: String, separator: String | Regex): Array<String>\nsplitBy(text: Null, separator: Any): Null",
        "Splits text at each separator; trailing empty parts are dropped.",
        split_by,
    ).example(r#""sku,qty,price" splitBy ",""#, r#"["sku", "qty", "price"]"#);
    r.func(CORE, "contains", 2, 2, "contains(text: String, toFind: String | Regex): Boolean\ncontains(items: Array, item: Any): Boolean\ncontains(text: Null, toFind: Any): false", "True when the text contains the string or a regex match, or the array contains an item equal to the value by `==`.", contains).example(r#""ORD-2024-0042" contains "2024""#, r#"true"#).streams(Streaming::Fold(FoldKind::Contains));
    r.func(
        CORE,
        "startsWith",
        2,
        2,
        "startsWith(text: String, prefix: String): Boolean\nstartsWith(text: Null, prefix: Any): false",
        "True when the text starts with the prefix.",
        starts_with,
    ).example(r#"startsWith("ORD-1042", "ORD-")"#, r#"true"#);
    r.func(
        CORE,
        "endsWith",
        2,
        2,
        "endsWith(text: String, suffix: String): Boolean\nendsWith(text: Null, suffix: Any): false",
        "True when the text ends with the suffix.",
        ends_with,
    )
    .example(r#"endsWith("invoice.pdf", ".pdf")"#, r#"true"#);
    r.func(
        CORE,
        "indexOf",
        2,
        2,
        "indexOf(text: String, toFind: String): Number\nindexOf(items: Array, item: Any): Number\nindexOf(value: Null, toFind: Any): -1",
        "The first index of a substring, or of an item equal to the value by `==`, or -1.",
        index_of,
    ).example(r#"indexOf(["A1", "B2", "C3"], "B2")"#, r#"1"#);
    r.func(CORE, "lastIndexOf", 2, 2, "lastIndexOf(text: String, toFind: String): Number\nlastIndexOf(items: Array, item: Any): Number\nlastIndexOf(value: Null, toFind: Any): -1", "The last index of a substring or item, or -1; the empty text is found at the end.", last_index_of).example(r#"lastIndexOf("a/b/c.txt", "/")"#, r#"3"#);
    r.func(CORE, "replace", 2, 2, "replace(text: String, matcher: String | Regex): (replacement: String | ((Array<String>, Number) -> String)) -> String\nreplace(text: Null, matcher: Any): (replacement: String | ((Array<String>, Number) -> String)) -> Null", "Used as `text replace matcher with replacement`; the replacement is text or a function of the match and its index.", replace).example(r#""ORD-2024-0042" replace /\d+$/ with "0043""#, r#""ORD-2024-0043""#);
    r.func(
        CORE,
        "with",
        2,
        2,
        "with(toBeReplaced: (replacement: T) -> R, replacer: T): R",
        "Completes `replace` or `Values::update`: calls the function they return with the replacement, which takes what that function declares. `replace` takes text or a function of the match and its index, and fails with `TypeMismatch` for any other replacement, also for a null text; `update` takes any value.",
        with,
    )
    .example(
        r#""sku-a1" replace /[a-z]+/ with (m) -> upper(m[0])"#,
        r#""SKU-A1""#,
    );
    r.func(CORE, "match", 2, 2, "match(text: String, matcher: Regex): Array<String>\nmatch(text: Null, matcher: Any): Null", "The whole match and its groups when the regex matches the whole text, else an empty array.", match_fn).example(r#""ORD-1042" match /ORD-(\d+)/"#, r#"["ORD-1042", "1042"]"#);
    r.func(
        CORE,
        "matches",
        2,
        2,
        "matches(text: String, matcher: Regex): Boolean\nmatches(text: Null, matcher: Any): false",
        "True when the regex matches the whole text.",
        matches,
    )
    .example(r#""A7-2024" matches /[A-Z]\d-\d{4}/"#, r#"true"#);
    r.func(
        CORE,
        "scan",
        2,
        2,
        "scan(text: String, matcher: Regex): Array<Array<String>>\nscan(text: Null, matcher: Any): Null",
        "Every match, each with its groups.",
        scan,
    ).example(r#""A1 B22 C3" scan /([A-Z])(\d+)/"#, r#"[["A1", "A", "1"], ["B22", "B", "22"], ["C3", "C", "3"]]"#);
    r.func(
        CORE,
        "isBlank",
        1,
        1,
        "isBlank(text: String | Null): Boolean",
        "True for null and for text that is empty or only whitespace, the characters `Strings::isWhitespace` accepts.",
        is_blank,
    )
    .example(r#"isBlank("   ")"#, r#"true"#);
    r.func(CORE, "find", 2, 2, "find(text: String, matcher: String | Regex): Array<Number | Array<Number>>\nfind(items: Array, item: Any): Array<Number>\nfind(value: Null, item: Any): Array<Nothing>", "Indexes of every occurrence.", find).example(r#""banana bread" find "an""#, r#"[1, 3]"#).streams(Streaming::Fold(FoldKind::Find));
}

fn regex_of(value: &Value) -> Option<&Arc<RegexValue>> {
    match value.plain() {
        Value::Regex(regex) => Some(regex),
        _ => None,
    }
}

/// Checks the run's deadline and cancellation before a search of a
/// pattern that backtracks: one search may take up to a million steps
/// (about 20 ms), far more than the work between two checks of the step
/// counter, so each search is checked on its own.
/// The work a match counts besides the text it passes: 4,096 matches
/// count as much as 64 KiB of text.
const MATCH_WORK: usize = 16;

fn before_search(interp: &Interp<'_>, regex: &RegexValue) -> Result<()> {
    if regex.regex.is_backtracking() {
        interp.check_interrupt()?;
    }
    Ok(())
}

/// Calls `each` with every successive match of `regex` in `source`
/// (see [`lina_value::Pattern::matches`]), with its groups when `groups` is set. A
/// pattern that backtracks also stops at the run's deadline and on
/// cancellation, checked before every search, and fails with `LR012` when a
/// search gives up.
pub(crate) fn for_each_match<'p>(
    interp: &mut Interp<'p>,
    regex: &RegexValue,
    source: &str,
    groups: bool,
    mut each: impl FnMut(&mut Interp<'p>, Captures) -> Result<()>,
) -> Result<()> {
    let mut found = if groups {
        regex.regex.matches(source)
    } else {
        regex.regex.find_iter(source)
    };
    let mut searched = 0;
    loop {
        before_search(interp, regex)?;
        let Some(next) = found.next() else {
            return Ok(());
        };
        let next = next.map_err(|_| RuntimeError::backtracking(regex))?;
        // The text searched and the matches count as work, so that many
        // matches in a long text stop at the deadline.
        interp.work(next.end().saturating_sub(searched) + MATCH_WORK)?;
        searched = next.end();
        each(interp, next)?;
    }
}

/// Splits `source` at the matches of `regex`, before trailing empty
/// parts are dropped: a
/// zero-width match at the start does not produce a leading empty part.
fn regex_split(
    interp: &mut Interp<'_>,
    regex: &RegexValue,
    source: &lina_value::Str,
) -> Result<Vec<Value>> {
    let mut parts = grow::Items::new(interp);
    let mut index = 0;
    for_each_match(interp, regex, source, false, |_, found| {
        if !(index == 0 && found.start() == 0 && found.end() == 0) {
            parts.push(Value::string(&source[index..found.start()]))?;
            index = found.end();
        }
        Ok(())
    })?;
    if index == 0 {
        return Ok(vec![Value::String(source.clone())]);
    }
    parts.push(Value::string(&source[index..]))?;
    Ok(parts.into_vec())
}

fn split_by(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Some(source) = text(arg_at(args, 0)) else {
        return Err(no_overload("splitBy", args));
    };
    if source.is_empty() {
        return Ok(Value::array(vec![Value::String(source)]));
    }
    let mut parts = match regex_of(arg_at(args, 1)) {
        Some(regex) => regex_split(interp, regex, &source)?,
        None => {
            let Some(separator) = text(arg_at(args, 1)) else {
                return Err(no_overload("splitBy", args));
            };
            // Count before allocating a large result. A byte separator
            // can be counted in blocks with no UTF-8 boundary handling.
            let count = match separator.as_bytes() {
                [] => char_index_checked(interp, &source, source.len())?,
                [byte] => {
                    let mut count = 1;
                    for piece in source.as_bytes().chunks(64 * 1024) {
                        count += memchr::memchr_iter(*byte, piece).count();
                        interp.work(piece.len())?;
                    }
                    count
                }
                _ => crate::stdlib::util::count_matches_checked(interp, &source, &separator)? + 1,
            };
            interp.check_len(count)?;
            if count == 1 {
                return Ok(Value::array(vec![Value::String(source)]));
            }
            let mut parts = grow::Items::with_capacity(interp, count);
            if separator.is_empty() {
                for (offset, ch) in source.char_indices() {
                    interp.work(MATCH_WORK)?;
                    parts.push(Value::string(&source[offset..offset + ch.len_utf8()]))?;
                }
            } else if let [byte] = separator.as_bytes() {
                let mut start = 0;
                for end in memchr::memchr_iter(*byte, source.as_bytes()) {
                    interp.work(end - start + MATCH_WORK)?;
                    parts.push(Value::string(&source[start..end]))?;
                    start = end + 1;
                }
                parts.push(Value::string(&source[start..]))?;
            } else {
                for part in source.split(&*separator) {
                    interp.work(part.len() + MATCH_WORK)?;
                    parts.push(Value::string(part))?;
                }
            }
            parts.into_vec()
        }
    };
    // Keep an unmatched source, but discard all trailing empty parts.
    if parts.len() > 1 {
        while parts.last().is_some_and(|part| part.as_str() == Some("")) {
            parts.pop();
        }
    }
    Ok(Value::array(parts))
}

fn contains(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Bool(false)),
        Value::Array(items) => Ok(Value::Bool(
            items
                .iter()
                .any(|item| crate::ops::equals(item, arg_at(args, 1))),
        )),
        Value::Range(range) => Ok(Value::Bool(range.position(arg_at(args, 1)).is_some())),
        other => {
            let Some(source) = text(other) else {
                return Err(no_overload("contains", args));
            };
            match regex_of(arg_at(args, 1)) {
                Some(regex) => {
                    before_search(interp, regex)?;
                    let found = regex
                        .regex
                        .is_match(&source)
                        .map_err(|_| RuntimeError::backtracking(regex))?;
                    Ok(Value::Bool(found))
                }
                None => match text(arg_at(args, 1)) {
                    Some(needle) => Ok(Value::Bool(source.contains(&*needle))),
                    None => Err(no_overload("contains", args)),
                },
            }
        }
    }
}

fn starts_with(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    match (text(arg_at(args, 0)), text(arg_at(args, 1))) {
        (Some(source), Some(prefix)) => Ok(Value::Bool(source.starts_with(&*prefix))),
        _ => Err(no_overload("startsWith", args)),
    }
}

fn ends_with(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    match (text(arg_at(args, 0)), text(arg_at(args, 1))) {
        (Some(source), Some(suffix)) => Ok(Value::Bool(source.ends_with(&*suffix))),
        _ => Err(no_overload("endsWith", args)),
    }
}

/// The character indices where `needle` is found in `haystack`, from the
/// start and not overlapping; the empty needle at every character.
fn find_text(interp: &mut Interp<'_>, haystack: &str, needle: &str) -> Result<Vec<Value>> {
    let mut found = grow::Items::new(interp);
    if needle.is_empty() {
        for index in 0..char_index_checked(interp, haystack, haystack.len())? {
            interp.work(MATCH_WORK)?;
            found.push(Value::from(index))?;
        }
        return Ok(found.into_vec());
    }
    let (mut counted, mut index) = (0, 0);
    for (at, _) in haystack.match_indices(needle) {
        index += char_index_checked(interp, &haystack[counted..], at - counted)?;
        counted = at;
        interp.work(MATCH_WORK)?;
        found.push(Value::from(index))?;
    }
    Ok(found.into_vec())
}

fn index_of(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Range(range) => Ok(range
            .position(arg_at(args, 1))
            .map_or(Value::from(-1i64), |n| Value::Number(Number::from_u64(n)))),
        Value::Null => Ok(Value::from(-1i64)),
        Value::Array(items) => Ok(Value::from(
            items
                .iter()
                .position(|item| crate::ops::equals(item, arg_at(args, 1)))
                .map_or(-1, |index| index as i64),
        )),
        other => {
            let (Some(source), Some(needle)) = (text(other), text(arg_at(args, 1))) else {
                return Err(no_overload("indexOf", args));
            };
            // A match of UTF-8 text starts at a character.
            Ok(Value::from(match source.find(&*needle) {
                Some(at) => char_index_checked(interp, &source, at)? as i64,
                None => -1,
            }))
        }
    }
}

fn last_index_of(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Range(range) => Ok(range
            .position(arg_at(args, 1))
            .map_or(Value::from(-1i64), |n| Value::Number(Number::from_u64(n)))),
        Value::Null => Ok(Value::from(-1i64)),
        Value::Array(items) => Ok(Value::from(
            items
                .iter()
                .rposition(|item| crate::ops::equals(item, arg_at(args, 1)))
                .map_or(-1, |index| index as i64),
        )),
        other => {
            let (Some(source), Some(needle)) = (text(other), text(arg_at(args, 1))) else {
                return Err(no_overload("lastIndexOf", args));
            };
            // The empty text is found at the end, as `indexOf` finds it at
            // the start.
            Ok(Value::from(match source.rfind(&*needle) {
                Some(at) => char_index_checked(interp, &source, at)? as i64,
                None => -1,
            }))
        }
    }
}

fn replace(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // The text and the matcher are checked here, before `with` supplies
    // the replacement, so a wrong argument fails at the call.
    let subject = arg_at(args, 0);
    let matcher = arg_at(args, 1);
    let subject_ok = subject.is_null() || text(subject).is_some();
    let matcher_ok = subject.is_null() || regex_of(matcher).is_some() || text(matcher).is_some();
    if !subject_ok || !matcher_ok {
        return Err(no_overload("replace", args));
    }
    Ok(NativeClosure::value(
        "replace",
        1,
        args.to_vec(),
        apply_replace,
    ))
}

/// `with(replace(text, matcher), replacement)`: the function that
/// `replace` or `update` returns checks the replacement.
fn with(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    interp.call(arg_at(args, 0), &args[1..2], span)
}

/// The replacement of `replace … with`: text, or a function of the match
/// and its index. Any other value fails, also for a null text.
fn replacement(value: &Value) -> Result<&Value> {
    if matches!(value.plain(), Value::Function(_)) || text(value).is_some() {
        return Ok(value);
    }
    let error = RuntimeError::type_error(format!(
        "the replacement must be a String or a function, got {}",
        crate::message::described(value)
    ));
    Err(match crate::stdlib::util::as_text_help(value) {
        Some(help) => error.with_help(help),
        None => error,
    })
}

pub(crate) fn match_groups(captures: &Captures, source: &str) -> Vec<Value> {
    captures
        .iter()
        .map(|group| {
            group.map_or(Value::Null, |(start, end)| {
                Value::string(&source[start..end])
            })
        })
        .collect()
}

fn apply_replace(
    interp: &mut Interp<'_>,
    captured: &[Value],
    args: &[Value],
    span: Span,
) -> Result<Value> {
    // The replacement is text or a function: `with 1` fails.
    let replacement = replacement(arg_at(args, 0))?.clone();
    if arg_at(captured, 0).is_null() {
        return Ok(Value::Null);
    }
    let Some(source) = text(arg_at(captured, 0)) else {
        return Err(no_overload("replace", captured));
    };
    let literal = if matches!(replacement.plain(), Value::Function(_)) {
        None
    } else {
        text(&replacement)
    };
    // The result is checked against the string limit as it grows.
    let mut out = grow::Text::with_capacity(interp, source.len());
    let mut matched = false;
    let mut last = 0;
    let mut index = 0usize;
    let mut push_match =
        |interp: &mut Interp<'_>, out: &mut grow::Text, groups: Vec<Value>| -> Result<()> {
            match &literal {
                Some(literal) => out.push_str(literal)?,
                None => {
                    let value = interp.call(
                        &replacement,
                        &[Value::array(groups), Value::from(index)],
                        span,
                    )?;
                    out.push_str(&text(&value).ok_or_else(|| {
                        RuntimeError::type_error("the replacement must return a String")
                    })?)?;
                }
            }
            index = index.saturating_add(1);
            Ok(())
        };
    let literal_groups = |piece: &str| {
        if literal.is_none() {
            vec![Value::string(piece)]
        } else {
            Vec::new()
        }
    };
    match regex_of(arg_at(captured, 1)) {
        Some(regex) => {
            for_each_match(
                interp,
                regex,
                &source,
                literal.is_none(),
                |interp, captures| {
                    matched = true;
                    out.push_str(&source[last..captures.start()])?;
                    let groups = if literal.is_none() {
                        match_groups(&captures, &source)
                    } else {
                        Vec::new()
                    };
                    push_match(interp, &mut out, groups)?;
                    last = captures.end();
                    Ok(())
                },
            )?;
        }
        None => {
            let Some(needle) = text(arg_at(captured, 1)) else {
                return Err(no_overload("replace", captured));
            };
            if needle.is_empty() {
                // An empty needle matches at every position between characters.
                for ch in source.chars() {
                    interp.work(MATCH_WORK)?;
                    push_match(interp, &mut out, literal_groups(""))?;
                    out.push_str(ch.encode_utf8(&mut [0; 4]))?;
                }
                push_match(interp, &mut out, literal_groups(""))?;
                return Ok(Value::string(out.into_string()));
            }
            for (start, found) in source.match_indices(&*needle) {
                matched = true;
                interp.work(start - last + MATCH_WORK)?;
                out.push_str(&source[last..start])?;
                push_match(interp, &mut out, literal_groups(found))?;
                last = start + found.len();
            }
        }
    }
    // Text without a match is the result as it is, not copied.
    if !matched && let Value::String(text) = arg_at(captured, 0).plain() {
        return Ok(Value::String(text.clone()));
    }
    // A long rest is copied a piece at a time, counted as work.
    let rest = &source[last..];
    let mut start = 0;
    while start < rest.len() {
        let mut end = (start + (1 << 16)).min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        out.push_str(&rest[start..end])?;
        interp.work(end - start)?;
        start = end;
    }
    Ok(Value::string(out.into_string()))
}

/// The regex, or a String matcher used literally.
/// A Regex, or a String matched literally. Other values, a number or a
/// date, are no matcher.
fn regex_or_literal(value: &Value) -> Option<Arc<RegexValue>> {
    match value.plain() {
        Value::Regex(regex) => Some(regex.clone()),
        other @ (Value::String(_) | Value::Key(_)) => text(other).and_then(|text| {
            Some(Arc::new(RegexValue {
                regex: Pattern::literal(&text).ok()?,
                source: text.clone(),
            }))
        }),
        _ => None,
    }
}

/// The groups of a match of the whole of `source`.
pub(crate) fn whole_match(
    interp: &Interp<'_>,
    regex: &RegexValue,
    source: &str,
) -> Result<Option<Vec<Value>>> {
    before_search(interp, regex)?;
    let found = regex
        .regex
        .whole_match(source)
        .map_err(|_| RuntimeError::backtracking(regex))?;
    Ok(found.map(|captures| match_groups(&captures, source)))
}

fn match_fn(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let (Some(source), Some(regex)) = (text(arg_at(args, 0)), regex_or_literal(arg_at(args, 1)))
    else {
        return Err(no_overload("match", args));
    };
    Ok(Value::array(
        whole_match(interp, &regex, &source)?.unwrap_or_default(),
    ))
}

fn matches(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    let (Some(source), Some(regex)) = (text(arg_at(args, 0)), regex_or_literal(arg_at(args, 1)))
    else {
        return Err(no_overload("matches", args));
    };
    Ok(Value::Bool(whole_match(interp, &regex, &source)?.is_some()))
}

fn scan(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let (Some(source), Some(regex)) = (text(arg_at(args, 0)), regex_or_literal(arg_at(args, 1)))
    else {
        return Err(no_overload("scan", args));
    };
    let mut found = grow::Items::new(interp);
    for_each_match(interp, &regex, &source, true, |_, captures| {
        found.push(Value::array(match_groups(&captures, &source)))
    })?;
    Ok(Value::array(found.into_vec()))
}

fn is_blank(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Bool(true)),
        other => match text(other) {
            Some(source) => Ok(Value::Bool(
                source
                    .chars()
                    .all(crate::stdlib::strings::unicode::is_whitespace),
            )),
            None => Err(no_overload("isBlank", args)),
        },
    }
}

fn find(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Range(range) => Ok(Value::array(
            range
                .position(arg_at(args, 1))
                .map(|n| Value::Number(Number::from_u64(n)))
                .into_iter()
                .collect(),
        )),
        Value::Null => Ok(Value::array(Vec::new())),
        Value::Array(items) => Ok(Value::array(
            items
                .iter()
                .enumerate()
                .filter(|(_, item)| crate::ops::equals(item, arg_at(args, 1)))
                .map(|(index, _)| Value::from(index))
                .collect(),
        )),
        other => {
            let Some(source) = text(other) else {
                return Err(no_overload("find", args));
            };
            match regex_of(arg_at(args, 1)) {
                Some(regex) => {
                    let mut found = grow::Items::new(interp);
                    // Match positions are byte offsets. Count scalars only
                    // between consecutive positions. A capture can precede
                    // the last one (lookbehind or a repeated group).
                    let (mut byte, mut chars) = (0, 0usize);
                    for_each_match(interp, regex, &source, true, |interp, captures| {
                        let mut positions = Vec::with_capacity(captures.len());
                        for group in captures.iter() {
                            if let Some((at, _)) = group {
                                if at > byte {
                                    chars +=
                                        char_index_checked(interp, &source[byte..], at - byte)?;
                                } else if at < byte {
                                    chars -= char_index_checked(interp, &source[at..], byte - at)?;
                                }
                                byte = at;
                                positions.push(Value::from(chars));
                            } else {
                                positions.push(Value::from(-1));
                            }
                        }
                        found.push(Value::array(positions))
                    })?;
                    Ok(Value::array(found.into_vec()))
                }
                None => {
                    let Some(needle) = text(arg_at(args, 1)) else {
                        return Err(no_overload("find", args));
                    };
                    Ok(Value::array(find_text(interp, &source, &needle)?))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::RunOptions;
    use crate::stdlib::util::call_builtin;
    use lina_value::Value;

    fn call(name: &str, text: &str) -> Value {
        call_builtin(
            super::CORE,
            name,
            &[Value::string(text)],
            &RunOptions::default(),
        )
        .unwrap_or_else(|error| panic!("{name}: {}", error.message))
    }

    #[test]
    fn regex_positions_match_counting_scalars_from_the_start() {
        for pattern in [
            "()",
            "(a)?(b)",
            "(a|(💚))+",
            "(?<=(a))b",
            "(?=(..))",
            "(b)?(💚)?ȝ",
        ] {
            let regex = std::sync::Arc::new(lina_value::RegexValue::new(pattern).unwrap());
            for source in [
                "",
                "ab",
                "ab💚ab",
                "ȝa💚aabba💚ȝ",
                "💚e\u{301}👩‍💻ab\r\n💚💚a",
            ] {
                let expected = regex
                    .regex
                    .matches(source)
                    .map(|captures| {
                        let captures = captures.unwrap();
                        Value::array(
                            captures
                                .iter()
                                .map(|pos| {
                                    pos.map_or(Value::from(-1), |(start, _)| {
                                        Value::from(source[..start].chars().count())
                                    })
                                })
                                .collect(),
                        )
                    })
                    .collect();
                let actual = call_builtin(
                    super::CORE,
                    "find",
                    &[Value::string(source), Value::Regex(regex.clone())],
                    &RunOptions::default(),
                )
                .unwrap();
                assert_eq!(actual, Value::array(expected), "{pattern} in {source:?}");
            }
        }
    }

    #[test]
    fn literal_splits_follow_unicode_and_trailing_empty_rules() {
        for text in ["", "a", "💚", ",", "x,,💚,", "🇦🇹𐐷𐐷𐐷", "aaaa", "a💚b💚💚"]
        {
            for sep in ["", ",", "a", "aa", "💚", "𐐷𐐷", "a💚"] {
                let mut expected = if text.is_empty() {
                    vec![Value::string("")]
                } else if sep.is_empty() {
                    text.chars()
                        .map(|ch| Value::string(ch.to_string()))
                        .collect()
                } else {
                    text.split(sep).map(Value::string).collect()
                };
                if expected.len() > 1 {
                    while expected.last().and_then(Value::as_str) == Some("") {
                        expected.pop();
                    }
                }
                let actual = call_builtin(
                    super::CORE,
                    "splitBy",
                    &[Value::string(text), Value::string(sep)],
                    &RunOptions::default(),
                )
                .unwrap();
                assert_eq!(actual, Value::array(expected), "{text:?} split at {sep:?}");
            }
        }
    }

    #[test]
    fn trim_and_is_blank_use_the_whitespace_set() {
        let trimmed = |text: &str| call("trim", text).as_str().map(str::to_owned);
        assert_eq!(
            trimmed("\u{3000}\u{2003} a b\u{1680}\u{2028}\u{1F}").as_deref(),
            Some("a b")
        );
        assert_eq!(
            trimmed("\u{1}\u{7}a\u{1B}").as_deref(),
            Some("\u{1}\u{7}a\u{1B}")
        );
        assert_eq!(trimmed("\u{A0}a\u{85}").as_deref(), Some("\u{A0}a\u{85}"));
        assert_eq!(call("isBlank", " \t\u{3000}\u{1C}"), Value::Bool(true));
        assert_eq!(call("isBlank", " \u{85}"), Value::Bool(false));
        assert_eq!(call("isBlank", "\u{1}"), Value::Bool(false));
        assert_eq!(call("isBlank", ""), Value::Bool(true));
    }
}
