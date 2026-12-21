//! `lina::core::Strings`.
//!
//! Like the rest of Lina, these functions see a string as a sequence of
//! characters (Unicode scalar values): lengths, indexes, the characters handed
//! to callbacks and the character predicates all work on whole characters, so
//! an emoji counts as one character.
//! Numbers, booleans and dates given where text is expected are written as
//! text first. Most functions return null for a null text.

// Allowed: offsets into the text being processed, computed from its own
// length and character boundaries, and counters bounded by the string limit.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

mod inflect;
pub(crate) mod unicode;

use lina_tree::Span;
use lina_value::{Number, Value};
use regex::Regex;
use std::sync::OnceLock;

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::grow;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{
    char_index_checked, char_offset_checked, character_at, chars, coerced_text as text,
    count_matches_checked, from_chars, function, no_overload,
};

pub(crate) const MODULE: &str = "lina::core::Strings";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(MODULE, "appendIfMissing", 2, 2, "appendIfMissing(text: String, suffix: String): String\nappendIfMissing(text: Null, suffix: String): Null", "Adds the suffix unless the text already ends with it.", append_if_missing).example(r#"Strings::appendIfMissing("report", ".csv")"#, r#""report.csv""#);
    r.func(MODULE, "camelize", 1, 1, "camelize(text: String): String\ncamelize(text: Null): Null", "Removes underscores, upper-casing the character after each run, and lower-cases the first character.", camelize).example(r#"Strings::camelize("order_line_id")"#, r#""orderLineId""#);
    r.func(MODULE, "capitalize", 1, 1, "capitalize(text: String): String\ncapitalize(text: Null): Null", "Splits the text into lower-case words like `underscore`, joins them with spaces and capitalizes each word, in any script.", capitalize).example(r#"Strings::capitalize("shippingAddress")"#, r#""Shipping Address""#);
    r.func(
        MODULE,
        "charCode",
        1,
        1,
        "charCode(text: String): Number\ncharCode(text: Null): Null",
        "The Unicode code point of the first character.",
        char_code,
    )
    .example(r#"Strings::charCode("Lina")"#, r#"76"#);
    r.func(MODULE, "charCodeAt", 2, 2, "charCodeAt(content: String, position: Number): Number\ncharCodeAt(content: Null, position: Any): Null", "The code point of the character at a position; a negative position counts from the end.", char_code_at).example(r#"Strings::charCodeAt("Lina", 1)"#, r#"105"#);
    r.func(
        MODULE,
        "collapse",
        1,
        1,
        "collapse(text: String): Array<String>\ncollapse(text: Null): Null",
        "Splits the text into runs of the same character; empty text has none.",
        collapse,
    )
    .example(r#"Strings::collapse("aaabccc")"#, r#"["aaa", "b", "ccc"]"#);
    r.func(MODULE, "countCharactersBy", 2, 2, "countCharactersBy(text: String, predicate: (character: String) -> Boolean): Number\ncountCharactersBy(text: Null, predicate: (character: Nothing) -> Any): Null", "Counts the characters the predicate accepts.", count_characters_by).example(r#"Strings::countCharactersBy("A1B22C", (c) -> Strings::isNumeric(c))"#, r#"3"#);
    r.func(MODULE, "countMatches", 2, 2, "countMatches(text: String, pattern: String): Number\ncountMatches(text: String, pattern: Regex): Number\ncountMatches(text: Null, pattern: Any): Null", "Counts the non-overlapping occurrences of a string or matches of a regex.", count_matches).example(r#"Strings::countMatches("to be or not to be", "be")"#, r#"2"#);
    r.func(
        MODULE,
        "dasherize",
        1,
        1,
        "dasherize(text: String): String\ndasherize(text: Null): Null",
        "Like `underscore`, with dashes instead of underscores.",
        dasherize,
    )
    .example(r#"Strings::dasherize("orderLineId")"#, r#""order-line-id""#);
    r.func(MODULE, "everyCharacter", 2, 2, "everyCharacter(text: String, condition: (character: String) -> Boolean): Boolean\neveryCharacter(text: Null, condition: (character: Nothing) -> Boolean): true", "True when the condition holds for every character; true for empty text and null.", every_character).example(r#"Strings::everyCharacter("4711", (c) -> Strings::isNumeric(c))"#, r#"true"#);
    r.func(
        MODULE,
        "first",
        2,
        2,
        "first(text: String, amount: Number): String\nfirst(text: Null, amount: Any): Null",
        "The first characters of the text, at most `amount` of them; `amount` is a whole number.",
        first,
    )
    .example(r#"Strings::first("Lina runtime", 4)"#, r#""Lina""#);
    r.func(
        MODULE,
        "fromCharCode",
        1,
        1,
        "fromCharCode(charCode: Number): String\nfromCharCode(charCode: Null): Null",
        "The character for a Unicode code point.",
        from_char_code,
    )
    .example(r#"Strings::fromCharCode(76)"#, r#""L""#);
    r.func(MODULE, "hammingDistance", 2, 2, "hammingDistance(a: String, b: String): Number | Null", "The number of positions where two texts of the same length differ; null when the lengths differ.", hamming_distance).example(r#"Strings::hammingDistance("parcel", "pardon")"#, r#"3"#);
    r.func(
        MODULE,
        "isAlpha",
        1,
        1,
        "isAlpha(text: String): Boolean\nisAlpha(text: Null): false",
        "True when the text is not empty and has only letters.",
        is_alpha,
    )
    .example(r#"Strings::isAlpha("Lina")"#, r#"true"#);
    r.func(
        MODULE,
        "isAlphanumeric",
        1,
        1,
        "isAlphanumeric(text: String): Boolean\nisAlphanumeric(text: Null): false",
        "True when the text is not empty and has only letters and decimal digits.",
        is_alphanumeric,
    )
    .example(r#"Strings::isAlphanumeric("Order42")"#, r#"true"#);
    r.func(
        MODULE,
        "isLowerCase",
        1,
        1,
        "isLowerCase(text: String): Boolean\nisLowerCase(text: Null): false",
        "True when the text is not empty and every character is lower case.",
        is_lower_case,
    )
    .example(r#"Strings::isLowerCase("shipped")"#, r#"true"#);
    r.func(
        MODULE,
        "isNumeric",
        1,
        1,
        "isNumeric(text: String): Boolean\nisNumeric(text: Null): false",
        "True for a nonempty string of Unicode decimal digits. Parsing a Number requires ASCII digits.",
        is_numeric,
    )
    .example(r#"Strings::isNumeric("2024")"#, r#"true"#);
    r.func(
        MODULE,
        "isUpperCase",
        1,
        1,
        "isUpperCase(text: String): Boolean\nisUpperCase(text: Null): false",
        "True when the text is not empty and every character is upper case.",
        is_upper_case,
    )
    .example(r#"Strings::isUpperCase("EUR")"#, r#"true"#);
    r.func(
        MODULE,
        "isWhitespace",
        1,
        1,
        "isWhitespace(text: String): Boolean\nisWhitespace(text: Null): false",
        "True when every character is whitespace; true for empty text. Whitespace is the Unicode space, line and paragraph separators except the no-break spaces U+00A0, U+2007 and U+202F, plus U+0009 to U+000D and U+001C to U+001F; `trim`, `isBlank`, `words` and every other function that speaks of whitespace use this set.",
        is_whitespace,
    )
    .example(r#"Strings::isWhitespace("  \t ")"#, r#"true"#);
    r.func(
        MODULE,
        "last",
        2,
        2,
        "last(text: String, amount: Number): String\nlast(text: Null, amount: Any): Null",
        "The last characters of the text, at most `amount` of them; `amount` is a whole number.",
        last,
    )
    .example(r#"Strings::last("ORD-1042", 4)"#, r#""1042""#);
    r.func(MODULE, "leftPad", 2, 3, "leftPad(text: String, size: Number, padText: String = \" \"): String\nleftPad(text: Null, size: Any, padText: Any = \" \"): Null", "Prepends the pad text once per character the text is shorter than `size`.", left_pad).example(r#"Strings::leftPad("42", 6, "0")"#, r#""000042""#);
    r.func(MODULE, "levenshteinDistance", 2, 2, "levenshteinDistance(a: String, b: String): Number", "The minimum number of single-character insertions, deletions and substitutions that turn one text into the other.", levenshtein_distance).example(r#"Strings::levenshteinDistance("color", "colour")"#, r#"1"#);
    r.func(
        MODULE,
        "lines",
        1,
        1,
        "lines(text: String): Array<String>\nlines(text: Null): Null",
        "Splits the text at `\\n`, `\\r\\n` and `\\r`, dropping trailing empty lines, so empty text gives no lines.",
        lines,
    )
    .example(
        r#"Strings::lines("sku\r\nA1\nB2")"#,
        r#"["sku", "A1", "B2"]"#,
    );
    r.func(MODULE, "mapString", 2, 2, "mapString(text: String, mapper: (character: String, index: Number) -> String): String\nmapString(text: Null, mapper: (character: Nothing, index: Nothing) -> Any): Null", "Replaces each character with the mapper's result.", map_string).example(r#"Strings::mapString("a1b2", (c, i) -> if (isEven(i)) upper(c) else c)"#, r#""A1B2""#);
    r.func(
        MODULE,
        "ordinalize",
        1,
        1,
        "ordinalize(num: Number): String\nordinalize(num: Null): Null",
        "A whole number as an English ordinal, such as `1st`, `22nd` or `-3rd`.",
        ordinalize,
    )
    .example(r#"Strings::ordinalize(23)"#, r#""23rd""#);
    r.func(
        MODULE,
        "pluralize",
        1,
        1,
        "pluralize(text: String): String\npluralize(text: Null): Null",
        "The English plural of the last word.",
        pluralize,
    )
    .example(r#"Strings::pluralize("address")"#, r#""addresses""#);
    r.func(MODULE, "prependIfMissing", 2, 2, "prependIfMissing(text: String, prefix: String): String\nprependIfMissing(text: Null, prefix: String): Null", "Adds the prefix unless the text already starts with it.", prepend_if_missing).example(r#"Strings::prependIfMissing("1042", "ORD-")"#, r#""ORD-1042""#);
    r.func(
        MODULE,
        "remove",
        2,
        2,
        "remove(text: String, toRemove: String): String\nremove(text: Null, toRemove: Any): Null",
        "Removes every occurrence of a string.",
        remove,
    )
    .example(r#"Strings::remove("12-34-56", "-")"#, r#""123456""#);
    r.func(
        MODULE,
        "repeat",
        2,
        2,
        "repeat(text: String, times: Number): String\nrepeat(text: Null, times: Any): Null",
        "The text repeated the given whole number of times.",
        repeat,
    )
    .example(r#"Strings::repeat("ab", 3)"#, r#""ababab""#);
    r.func(MODULE, "replaceAll", 3, 3, "replaceAll(text: String, target: String, replacement: String): String\nreplaceAll(text: Null, target: String, replacement: String): Null", "Replaces every occurrence of a string, taken literally.", replace_all).example(r#"Strings::replaceAll("1.299.00", ".", ",")"#, r#""1,299,00""#);
    r.func(
        MODULE,
        "reverse",
        1,
        1,
        "reverse(text: String): String\nreverse(text: Null): Null",
        "The characters in reverse order.",
        reverse,
    )
    .example(r#"Strings::reverse("stressed")"#, r#""desserts""#);
    r.func(MODULE, "rightPad", 2, 3, "rightPad(text: String, size: Number, padChar: String = \" \"): String\nrightPad(text: Null, size: Any, padText: Any = \" \"): Null", "Appends the pad text once per character the text is shorter than `size`.", right_pad).example(r#"Strings::rightPad("A1", 5, ".")"#, r#""A1...""#);
    r.func(
        MODULE,
        "singularize",
        1,
        1,
        "singularize(text: String): String\nsingularize(text: Null): Null",
        "The English singular of the last word.",
        singularize,
    )
    .example(r#"Strings::singularize("categories")"#, r#""category""#);
    r.func(MODULE, "someCharacter", 2, 2, "someCharacter(text: String, condition: (character: String) -> Boolean): Boolean\nsomeCharacter(text: Null, condition: (character: Nothing) -> Any): false", "True when the condition holds for at least one character.", some_character).example(r#"Strings::someCharacter("pass word", (c) -> c == " ")"#, r#"true"#);
    r.func(MODULE, "substring", 3, 3, "substring(text: String, from: Number, until: Number): String\nsubstring(text: Null, from: Any, until: Any): Null", "The characters from index `from` up to, not including, `until`; out-of-range indexes are clamped.", substring).example(r#"Strings::substring("ORD-1042", 4, 8)"#, r#""1042""#);
    r.func(MODULE, "substringAfter", 2, 2, "substringAfter(text: String, separator: String): String\nsubstringAfter(text: Null, separator: String): Null", "The text after the first occurrence of the separator, or empty text.", substring_after).example(r#"Strings::substringAfter("user@shop.example", "@")"#, r#""shop.example""#);
    r.func(MODULE, "substringAfterLast", 2, 2, "substringAfterLast(text: String, separator: String): String\nsubstringAfterLast(text: Null, separator: String): Null", "The text after the last occurrence of the separator, or empty text.", substring_after_last).example(r#"Strings::substringAfterLast("archive.tar.gz", ".")"#, r#""gz""#);
    r.func(MODULE, "substringBefore", 2, 2, "substringBefore(text: String, separator: String): String\nsubstringBefore(text: Null, separator: String): Null", "The text before the first occurrence of the separator, or empty text.", substring_before).example(r#"Strings::substringBefore("user@shop.example", "@")"#, r#""user""#);
    r.func(MODULE, "substringBeforeLast", 2, 2, "substringBeforeLast(text: String, separator: String): String\nsubstringBeforeLast(text: Null, separator: String): Null", "The text before the last occurrence of the separator, or empty text.", substring_before_last).example(r#"Strings::substringBeforeLast("archive.tar.gz", ".")"#, r#""archive.tar""#);
    r.func(MODULE, "substringBy", 2, 2, "substringBy(text: String, predicate: (character: String, index: Number) -> Boolean): Array<String>\nsubstringBy(text: Null, predicate: (character: Nothing, index: Nothing) -> Any): Null", "Splits the text at every character the predicate accepts, dropping those characters.", substring_by).example(r#"Strings::substringBy("a1b2c", (c, i) -> Strings::isNumeric(c))"#, r#"["a", "b", "c"]"#);
    r.func(MODULE, "substringEvery", 2, 2, "substringEvery(text: String, amount: Number): Array<String>\nsubstringEvery(text: Null, amount: Any): Null", "Splits the text into pieces of `amount` characters, a whole number of at least 1; the last piece may be shorter.", substring_every).example(r#"Strings::substringEvery("ABCDEFG", 3)"#, r#"["ABC", "DEF", "G"]"#);
    r.func(MODULE, "underscore", 1, 1, "underscore(text: String): String\nunderscore(text: Null): Null", "Lower-cases the text and separates its words with underscores, splitting camel case, dashes and whitespace.", underscore).example(r#"Strings::underscore("orderLine-ID total")"#, r#""order_line_id_total""#);
    r.func(
        MODULE,
        "unwrap",
        2,
        2,
        "unwrap(text: String, wrapper: String): String\nunwrap(text: Null, wrapper: String): Null",
        "Drops the wrapper from both ends when the text starts and ends with it, the two not overlapping; an empty wrapper changes nothing.",
        unwrap,
    )
    .example(r#"Strings::unwrap("'A1'", "'")"#, r#""A1""#);
    r.func(MODULE, "withMaxSize", 2, 2, "withMaxSize(text: String, maxLength: Number): String\nwithMaxSize(text: Null, maxLength: Number): Null", "Truncates the text to at most `maxLength` characters; 0 gives empty text.", with_max_size).example(r#"Strings::withMaxSize("Lina runtime", 4)"#, r#""Lina""#);
    r.func(
        MODULE,
        "words",
        1,
        1,
        "words(text: String): Array<String>\nwords(text: Null): Null",
        "Splits the text at runs of whitespace.",
        words,
    )
    .example(
        r#"Strings::words("  fast   clean room ")"#,
        r#"["fast", "clean", "room"]"#,
    );
    r.func(MODULE, "wrapIfMissing", 2, 2, "wrapIfMissing(text: String, wrapper: String): String\nwrapIfMissing(text: Null, wrapper: String): Null", "Adds the wrapper at the start where it is missing, then at the end where the result lacks it: `wrapIfMissing(\"\", \"/\")` is `\"/\"`.", wrap_if_missing).example(r#"Strings::wrapIfMissing("/orders", "/")"#, r#""/orders/""#);
    r.func(
        MODULE,
        "wrapWith",
        2,
        2,
        "wrapWith(text: String, wrapper: String): String\nwrapWith(text: Null, wrapper: Any): Null",
        "Puts the wrapper before and after the text.",
        wrap_with,
    )
    .example(r#"Strings::wrapWith("A1", "*")"#, r#""*A1*""#);
    r.func(
        MODULE,
        "defaultIfBlank",
        2,
        2,
        "defaultIfBlank(text: String | Null, fallback: String): String",
        "Returns `fallback` when `text` is `null` or contains only whitespace, else returns `text` unchanged.",
        default_if_blank,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(r#"defaultIfBlank("   ", "N/A")"#, r#""N/A""#);
    r.func(
        MODULE,
        "normalizeWhitespace",
        1,
        1,
        "normalizeWhitespace(text: String): String\nnormalizeWhitespace(text: Null): Null",
        "Trims leading and trailing whitespace and collapses every internal run of whitespace into a single ASCII space.",
        normalize_whitespace,
    )
    .example(
        r#"normalizeWhitespace("  hello\t\n  world   ")"#,
        r#""hello world""#,
    );
    r.func(
        MODULE,
        "slugify",
        1,
        1,
        "slugify(text: String): String\nslugify(text: Null): Null",
        "Turns `text` into a lowercase URL-safe slug: folds common Latin diacritics, replaces non-alphanumeric runs with `-`, and trims leading or trailing hyphens.",
        slugify,
    )
    .example(r#"slugify("Über Order #42!")"#, r#""uber-order-42""#);
    r.func(
        MODULE,
        "truncate",
        2,
        3,
        "truncate(text: String, maxLength: Number, suffix: String = \"...\"): String\ntruncate(text: Null, maxLength: Number, suffix: String = \"...\"): Null",
        "Shortens `text` to at most `maxLength` characters, ending with `suffix` (default `\"...\"`) when truncated.",
        truncate,
    )
    .example(
        r#"truncate("Hello, Lina runtime", 12)"#,
        r#""Hello, Li...""#,
    );
    r.func(
        MODULE,
        "equalsIgnoreCase",
        2,
        2,
        "equalsIgnoreCase(left: String | Null, right: String | Null): Boolean",
        "True when both texts are equal ignoring Unicode case, or when both are `null`.",
        equals_ignore_case,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(r#"equalsIgnoreCase("Order", "ORDER")"#, r#"true"#);
    r.func(
        MODULE,
        "containsIgnoreCase",
        2,
        2,
        "containsIgnoreCase(text: String | Null, needle: String): Boolean",
        "True when `text` contains `needle` ignoring Unicode case; `false` when `text` is `null`.",
        contains_ignore_case,
    )
    .nulls(crate::registry::NullPolicy::Accepts)
    .example(r#"containsIgnoreCase("Lina Engine", "engine")"#, r#"true"#);
    r.func(
        MODULE,
        "toPascalCase",
        1,
        1,
        "toPascalCase(text: String): String\ntoPascalCase(text: Null): Null",
        "Splits `text` into words and joins them in UpperCamelCase (`PascalCase`).",
        to_pascal_case,
    )
    .example(r#"toPascalCase("order_line-id")"#, r#""OrderLineId""#);
    r.func(
        MODULE,
        "toConstantCase",
        1,
        1,
        "toConstantCase(text: String): String\ntoConstantCase(text: Null): Null",
        "Splits `text` into words and joins them in `UPPER_SNAKE_CASE`.",
        to_constant_case,
    )
    .example(r#"toConstantCase("orderLineId")"#, r#""ORDER_LINE_ID""#);
    r.func(
        MODULE,
        "toTitleCase",
        1,
        1,
        "toTitleCase(text: String): String\ntoTitleCase(text: Null): Null",
        "Splits `text` into words, capitalizes the first letter of each word, and joins them with spaces.",
        to_title_case,
    )
    .example(
        r#"toTitleCase("order_line-summary")"#,
        r#""Order Line Summary""#,
    );
}

// ---- argument helpers ----

/// A Number argument; text is not one (`"3" as Number` is).
fn number(value: &Value) -> Option<Number> {
    match value.plain() {
        Value::Number(number) => Some(number.clone()),
        _ => None,
    }
}

/// A whole-number argument; `what` names it when it has a fraction.
fn whole(args: &[Value], index: usize, name: &str, what: &str) -> Result<i64> {
    let number = args
        .get(index)
        .and_then(number)
        .ok_or_else(|| no_overload(name, args))?;
    crate::stdlib::util::whole_number(&number, what)
}

/// The text argument at `index`, or the no-overload error.
fn text_at(args: &[Value], index: usize, name: &str) -> Result<lina_value::Str> {
    args.get(index)
        .and_then(text)
        .ok_or_else(|| no_overload(name, args))
}

/// For functions whose null overload still requires a String second
/// argument: null when that argument is text, else the overload error.
fn null_if_text_at(args: &[Value], index: usize, name: &str) -> Result<Value> {
    // A Binary stands for its text there too (`prependIfMissing(null, b)`).
    if matches!(args.get(index).map(Value::plain), Some(Value::Binary(_))) {
        return Ok(Value::Null);
    }
    text_at(args, index, name).map(|_| Value::Null)
}

fn string(units: &[char]) -> Value {
    Value::string(from_chars(units))
}

/// A one-character string, as handed to character callbacks.
fn unit_string(unit: char) -> Value {
    Value::string(&*unit.encode_utf8(&mut [0; 4]))
}

fn index_value(index: usize) -> Value {
    Value::Number(Number::from_usize(index))
}

/// A whole-number count or position as a `usize`: 0 when negative, and
/// at most `usize::MAX`, so a number too large for a 32-bit `usize` acts
/// as it does on a 64-bit target (a count beyond any text) instead of
/// wrapping or becoming 0.
fn usize_of(value: i64) -> usize {
    crate::stdlib::util::clamp_usize(value)
}

/// Fails when a result of `count` copies of `piece` plus `extra` bytes would
/// exceed the string limit.
fn check_repeat(interp: &Interp<'_>, piece: usize, count: usize, extra: usize) -> Result<()> {
    interp.check_string_len(piece.saturating_mul(count).saturating_add(extra))
}

/// The message for an argument that is not a String at all.
fn expecting_string(found: &Value) -> RuntimeError {
    crate::message::mismatch("String", found)
}

fn unable_to_call(name: &str, args: &[Value]) -> RuntimeError {
    crate::stdlib::util::unable_to_call(name, args)
}

/// A callback that takes a single character: it may declare more parameters
/// only when they have defaults.
fn character_callback<'v>(interp: &Interp<'_>, args: &'v [Value], name: &str) -> Result<&'v Value> {
    let callback = function(args, 1, name)?;
    let arity = interp.arity(callback);
    if arity >= 1 && (1..arity).all(|index| crate::eval::param_has_default(callback, index)) {
        Ok(callback)
    } else {
        Err(unable_to_call(name, args))
    }
}

/// A callback that takes a character and its index; like any callback a
/// builtin calls, it may leave out the index (`(c) -> upper(c)`).
fn indexed_callback<'v>(interp: &Interp<'_>, args: &'v [Value], name: &str) -> Result<&'v Value> {
    let callback = function(args, 1, name)?;
    let arity = interp.arity(callback);
    if arity >= 1 && (2..arity).all(|index| crate::eval::param_has_default(callback, index)) {
        Ok(callback)
    } else {
        Err(unable_to_call(name, args))
    }
}

/// A criteria result: a Boolean.
fn truthy(value: &Value) -> Result<bool> {
    match value.plain() {
        Value::Bool(value) => Ok(*value),
        other => Err(crate::stdlib::util::boolean_expected(
            format!("expected Boolean, got {}", crate::message::described(other)),
            other,
        )),
    }
}

// ---- affixes and wrapping ----

fn append_if_missing(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "appendIfMissing");
    }
    let source = text_at(args, 0, "appendIfMissing")?;
    let suffix = text_at(args, 1, "appendIfMissing")?;
    Ok(Value::String(if source.ends_with(&*suffix) {
        source
    } else {
        format!("{source}{suffix}").into()
    }))
}

fn prepend_if_missing(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "prependIfMissing");
    }
    let source = text_at(args, 0, "prependIfMissing")?;
    let prefix = text_at(args, 1, "prependIfMissing")?;
    Ok(Value::String(if source.starts_with(&*prefix) {
        source
    } else {
        format!("{prefix}{source}").into()
    }))
}

fn wrap_with(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "wrapWith")?;
    let wrapper = text_at(args, 1, "wrapWith")?;
    Ok(Value::string(format!("{wrapper}{source}{wrapper}")))
}

fn wrap_if_missing(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "wrapIfMissing");
    }
    let source = text_at(args, 0, "wrapIfMissing")?;
    let wrapper = text_at(args, 1, "wrapIfMissing")?;
    let mut result = if source.starts_with(&*wrapper) {
        if source.ends_with(&*wrapper) {
            return Ok(Value::String(source));
        }
        source.to_string()
    } else {
        format!("{wrapper}{source}")
    };
    if !result.ends_with(&*wrapper) {
        result.push_str(&wrapper);
    }
    Ok(Value::string(result))
}

fn unwrap(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "unwrap");
    }
    let source = text_at(args, 0, "unwrap")?;
    let wrapper = text_at(args, 1, "unwrap")?;
    // The wrapper is dropped at both ends when it is there twice, without
    // overlapping: `unwrap("'", "'")` keeps its one quote.
    if !wrapper.is_empty()
        && source.len() >= 2 * wrapper.len()
        && source.starts_with(&*wrapper)
        && source.ends_with(&*wrapper)
    {
        Ok(Value::string(
            &source[wrapper.len()..source.len() - wrapper.len()],
        ))
    } else {
        Ok(Value::string(source))
    }
}

// ---- case conversion ----

/// Upper-cases one character, which can give several (`ß` gives `SS`).
fn upper_unit(unit: char, out: &mut Vec<char>) {
    out.extend(unit.to_uppercase());
}

fn lower_unit(unit: char, out: &mut Vec<char>) {
    out.extend(unit.to_lowercase());
}

/// `camelize` of a piece of text; only the first piece has its head
/// lowered.
fn camelize_text(source: &str, first: bool) -> String {
    let units = chars(source);
    let mut joined = Vec::with_capacity(units.len());
    let mut index = 0;
    while index < units.len() {
        if units[index] == '_' {
            while units.get(index) == Some(&'_') {
                index += 1;
            }
            if let Some(&next) = units.get(index) {
                upper_unit(next, &mut joined);
                index += 1;
            }
        } else {
            joined.push(units[index]);
            index += 1;
        }
    }
    if !first {
        return from_chars(&joined);
    }
    let mut out = Vec::with_capacity(joined.len());
    if let Some((&head, rest)) = joined.split_first() {
        lower_unit(head, &mut out);
        out.extend_from_slice(rest);
    }
    from_chars(&out)
}

/// The camel-case splitting patterns; constants, checked by the tests. A
/// combining mark belongs to the character before it, so marks after a
/// letter or digit do not hide the boundary (`cafe\u{301}Bar`).
fn underscore_regexes() -> Option<&'static (Regex, Regex)> {
    static REGEXES: OnceLock<Option<(Regex, Regex)>> = OnceLock::new();
    REGEXES
        .get_or_init(|| {
            Some((
                Regex::new(r"((?:[\p{Lu}0-9]\p{Mn}*)+)(\p{Lu}\p{Mn}*\p{Ll})").ok()?,
                Regex::new(r"([\p{Ll}0-9]\p{Mn}*)(\p{Lu})").ok()?,
            ))
        })
        .as_ref()
}

fn underscore_text(source: &str) -> String {
    let split = match underscore_regexes() {
        Some((acronym, camel)) => {
            let split = acronym.replace_all(source, "${1}_${2}");
            camel.replace_all(&split, "${1}_${2}").into_owned()
        }
        None => source.to_owned(),
    };
    let separated: String = split
        .chars()
        .map(|ch| {
            if ch == '-' || unicode::is_whitespace(ch) {
                '_'
            } else {
                ch
            }
        })
        .collect();
    separated.to_lowercase()
}

/// True for the letters and digits a word is made of.
fn is_word_char(ch: char) -> bool {
    let code = u32::from(ch);
    unicode::is_letter(code) || unicode::is_digit(code)
}

/// The character before `at`, skipping combining marks, which belong to the
/// character they follow.
fn base_before(chars: &[char], at: usize) -> Option<(usize, char)> {
    chars[..at]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, ch)| !unicode::is_non_spacing_mark(u32::from(**ch)))
        .map(|(index, ch)| (index, *ch))
}

/// True when the character at `at` continues a word: it follows a letter or
/// digit, or an apostrophe inside a word (`it's` is one word).
fn continues_word(chars: &[char], at: usize) -> bool {
    match base_before(chars, at) {
        Some((_, previous)) if is_word_char(previous) => true,
        Some((index, '\'' | '\u{2019}')) => {
            base_before(chars, index).is_some_and(|(_, ch)| is_word_char(ch))
        }
        _ => false,
    }
}

fn capitalize_text(source: &str) -> String {
    let words = underscore_text(source).replace('_', " ");
    let chars: Vec<char> = words.chars().collect();
    let mut out = String::with_capacity(words.len());
    for (index, &ch) in chars.iter().enumerate() {
        if ch.is_lowercase() && !continues_word(&chars, index) {
            push_titlecase(ch, &mut out);
        } else {
            out.push(ch);
        }
    }
    out
}

/// The title case of a letter that starts a word: the capital of a letter
/// with a single capital, and for one whose capital is several letters
/// only the first of them as a capital (`ß` gives `Ss`, not `SS`). The
/// digraphs `ǆ`, `ǉ`, `ǌ` and `ǳ` have title case letters of their own.
fn push_titlecase(ch: char, out: &mut String) {
    let title = match ch {
        '\u{1C4}'..='\u{1C6}' => Some('\u{1C5}'),
        '\u{1C7}'..='\u{1C9}' => Some('\u{1C8}'),
        '\u{1CA}'..='\u{1CC}' => Some('\u{1CB}'),
        '\u{1F1}'..='\u{1F3}' => Some('\u{1F2}'),
        _ => None,
    };
    if let Some(title) = title {
        out.push(title);
        return;
    }
    let mut upper = ch.to_uppercase();
    if let Some(first) = upper.next() {
        out.push(first);
    }
    for rest in upper {
        out.extend(rest.to_lowercase());
    }
}

fn text_transform(args: &[Value], name: &str, transform: fn(&str) -> String) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, name)?;
    Ok(Value::string(transform(&source)))
}

/// A transform that splits words, a piece at a time for long text: words
/// end at whitespace, which no part of the splitting looks across (see
/// [`crate::stdlib::util::transform_text`]).
fn word_transform(
    interp: &Interp<'_>,
    args: &[Value],
    name: &str,
    cut_after: fn(char) -> bool,
    transform: impl Fn(&str, bool) -> String,
) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, name)?;
    Ok(Value::string(crate::stdlib::util::transform_text(
        interp, &source, cut_after, transform,
    )?))
}

fn camelize(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    // An underscore capitalizes what follows it.
    word_transform(interp, args, "camelize", |ch| ch != '_', camelize_text)
}

fn capitalize(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    word_transform(
        interp,
        args,
        "capitalize",
        unicode::is_whitespace,
        |piece, _| capitalize_text(piece),
    )
}

fn underscore(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    word_transform(
        interp,
        args,
        "underscore",
        unicode::is_whitespace,
        |piece, _| underscore_text(piece),
    )
}

fn dasherize(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    word_transform(
        interp,
        args,
        "dasherize",
        unicode::is_whitespace,
        |piece, _| underscore_text(piece).replace('_', "-"),
    )
}

fn pluralize(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    text_transform(args, "pluralize", inflect::pluralize)
}

fn singularize(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    text_transform(args, "singularize", inflect::singularize)
}

// ---- character codes ----

fn char_code(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "charCode")?;
    match source.chars().next() {
        Some(ch) => Ok(Value::Number(Number::from_i64(i64::from(u32::from(ch))))),
        None => Err(crate::message::invalid_argument(
            "the text is empty, so it has no first character",
        )),
    }
}

fn char_code_at(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "charCodeAt")?;
    let index = whole(args, 1, "charCodeAt", "position")?;
    match character_at(&source, index) {
        Some((_, unit)) => Ok(Value::from(i64::from(u32::from(unit)))),
        None => Err(crate::message::invalid_argument(format!(
            "the index {index} is out of range for a text of {} characters",
            source.chars().count()
        ))),
    }
}

fn from_char_code(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let code = whole(args, 0, "fromCharCode", "character code")?;
    let Ok(code) = u32::try_from(code) else {
        return Err(invalid_code_point(code));
    };
    if code > 0x10FFFF {
        return Err(invalid_code_point(i64::from(code)));
    }
    // A surrogate on its own is not a character.
    match char::from_u32(code) {
        Some(ch) => Ok(Value::string(ch.to_string())),
        None => Err(crate::message::invalid_argument(format!(
            "{code} is a surrogate code point, which is not a character on its own"
        ))
        .with_help(
            "a code point is a whole number from 0 to 1114111 (0x10FFFF), except 55296 to 57343",
        )),
    }
}

fn invalid_code_point(code: i64) -> RuntimeError {
    crate::message::invalid_argument(format!("{code} is not a Unicode code point"))
        .with_help("a code point is a whole number from 0 to 1114111 (0x10FFFF)")
}

// ---- character predicates ----

/// Applies a character test to every character; null is false.
fn all_units(
    interp: &mut Interp<'_>,
    args: &[Value],
    name: &str,
    empty: bool,
    test: fn(char) -> bool,
) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    let source = text_at(args, 0, name)?;
    if source.is_empty() {
        return Ok(Value::Bool(empty));
    }
    for (index, unit) in source.chars().enumerate() {
        if index & 0xFFFF == 0xFFFF {
            interp.work(1 << 16)?;
        }
        if !test(unit) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn is_alpha(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isAlpha", false, |unit| {
        unicode::is_letter(u32::from(unit))
    })
}

fn is_alphanumeric(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isAlphanumeric", false, |unit| {
        unicode::is_letter(u32::from(unit)) || unicode::is_digit(u32::from(unit))
    })
}

fn is_numeric(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isNumeric", false, |unit| {
        unicode::is_digit(u32::from(unit))
    })
}

fn is_lower_case(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isLowerCase", false, char::is_lowercase)
}

fn is_upper_case(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isUpperCase", false, char::is_uppercase)
}

fn is_whitespace(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    all_units(interp, args, "isWhitespace", true, unicode::is_whitespace)
}

// ---- character callbacks ----

fn count_characters_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let callback = character_callback(interp, args, "countCharactersBy")?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let units = text_at(args, 0, "countCharactersBy")?;
    let mut count = 0usize;
    for unit in units.chars() {
        let result = interp.call(callback, &[unit_string(unit)], span)?;
        if truthy(&result)? {
            count += 1;
        }
    }
    Ok(index_value(count))
}

fn every_character(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let callback = character_callback(interp, args, "everyCharacter")?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(true));
    }
    for unit in text_at(args, 0, "everyCharacter")?.chars() {
        let result = interp.call(callback, &[unit_string(unit)], span)?;
        if !truthy(&result)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn some_character(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let callback = character_callback(interp, args, "someCharacter")?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    for unit in text_at(args, 0, "someCharacter")?.chars() {
        let result = interp.call(callback, &[unit_string(unit)], span)?;
        if truthy(&result)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn map_string(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = indexed_callback(interp, args, "mapString")?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let mut out = String::new();
    for (index, unit) in text_at(args, 0, "mapString")?.chars().enumerate() {
        let result = interp.call(mapper, &[unit_string(unit), index_value(index)], span)?;
        let Some(piece) = text(&result) else {
            return Err(expecting_string(&result));
        };
        out.push_str(&piece);
        interp.check_string_len(out.len())?;
    }
    Ok(Value::string(out))
}

fn substring_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let predicate = indexed_callback(interp, args, "substringBy")?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "substringBy")?;
    let mut pieces = Vec::new();
    let mut start = 0;
    for (index, (at, unit)) in source.char_indices().enumerate() {
        let result = interp.call(predicate, &[unit_string(unit), index_value(index)], span)?;
        if truthy(&result)? {
            pieces.push(Value::string(&source[start..at]));
            start = at + unit.len_utf8();
        }
    }
    pieces.push(Value::string(&source[start..]));
    Ok(Value::array(pieces))
}

// ---- slicing ----

/// Keep the complete shared string when the requested prefix includes it.
fn prefix(source: lina_value::Str, amount: usize) -> Value {
    if amount >= source.len() {
        return Value::String(source);
    }
    match source.char_indices().nth(amount) {
        Some((end, _)) => Value::string(&source[..end]),
        None => Value::String(source),
    }
}

fn first(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "first")?;
    Ok(prefix(source, usize_of(whole(args, 1, "first", "amount")?)))
}

fn last(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "last")?;
    let amount = usize_of(whole(args, 1, "last", "amount")?);
    if amount >= source.len() {
        return Ok(Value::String(source));
    }
    Ok(match source.char_indices().nth_back(amount) {
        Some((at, ch)) => Value::string(&source[at + ch.len_utf8()..]),
        None => Value::String(source),
    })
}

fn substring(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "substring")?;
    let from = usize_of(whole(args, 1, "substring", "start index")?);
    let until = usize_of(whole(args, 2, "substring", "end index")?);
    if from >= until {
        return Ok(Value::string(""));
    }
    let start = char_offset_checked(interp, &source, from)?;
    let end = start + char_offset_checked(interp, &source[start..], until - from)?;
    Ok(Value::string(&source[start..end]))
}

fn substring_every(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "substringEvery")?;
    let size = whole(args, 1, "substringEvery", "piece size")?;
    if size < 1 {
        return Err(crate::message::invalid_argument(format!(
            "the piece size must be at least 1, got {size}"
        )));
    }
    let size = usize_of(size);
    let mut parts = crate::grow::Items::new(interp);
    let mut start = 0;
    for (end, _) in source.char_indices().step_by(size).skip(1) {
        interp.work(end - start)?;
        parts.push(Value::string(&source[start..end]))?;
        start = end;
    }
    if start < source.len() {
        parts.push(Value::string(&source[start..]))?;
    }
    Ok(Value::array(parts.into_vec()))
}

fn with_max_size(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    let max = args
        .get(1)
        .and_then(number)
        .ok_or_else(|| no_overload("withMaxSize", args))?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    if max.is_negative() {
        return Err(crate::message::invalid_argument(format!(
            "the maximum size must not be negative, got {max}"
        )));
    }
    let max = usize_of(crate::stdlib::util::whole_number(&max, "maximum size")?);
    let source = text_at(args, 0, "withMaxSize")?;
    Ok(prefix(source, max))
}

fn substring_after(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "substringAfter");
    }
    let source = text_at(args, 0, "substringAfter")?;
    let separator = text_at(args, 1, "substringAfter")?;
    Ok(Value::string(match source.find(&*separator) {
        Some(at) => &source[at + separator.len()..],
        None => "",
    }))
}

fn substring_after_last(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "substringAfterLast");
    }
    let source = text_at(args, 0, "substringAfterLast")?;
    let separator = text_at(args, 1, "substringAfterLast")?;
    Ok(Value::string(match source.rfind(&*separator) {
        Some(at) => &source[at + separator.len()..],
        None => "",
    }))
}

fn substring_before(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "substringBefore");
    }
    let source = text_at(args, 0, "substringBefore")?;
    let separator = text_at(args, 1, "substringBefore")?;
    Ok(Value::string(match source.find(&*separator) {
        Some(at) => &source[..at],
        None => "",
    }))
}

fn substring_before_last(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return null_if_text_at(args, 1, "substringBeforeLast");
    }
    let source = text_at(args, 0, "substringBeforeLast")?;
    let separator = text_at(args, 1, "substringBeforeLast")?;
    Ok(Value::string(match source.rfind(&*separator) {
        Some(at) => &source[..at],
        None => "",
    }))
}

// ---- splitting ----

fn collapse(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "collapse")?;
    if source.is_empty() {
        return Ok(Value::array(Vec::new()));
    }
    // Runs of one character, checked against the collection limit as they
    // are found.
    let mut runs = grow::Items::new(interp);
    let mut start = 0;
    let mut previous = None;
    for (at, unit) in source.char_indices() {
        if previous.is_some_and(|previous| previous != unit) {
            interp.work(at - start + MATCH_WORK)?;
            runs.push(Value::string(&source[start..at]))?;
            start = at;
        }
        previous = Some(unit);
    }
    runs.push(Value::string(&source[start..]))?;
    Ok(Value::array(runs.into_vec()))
}

fn lines(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "lines")?;
    let mut pieces: Vec<&str> = Vec::new();
    let bytes = source.as_bytes();
    let mut start = 0;
    while let Some(found) = memchr::memchr2(b'\r', b'\n', &bytes[start..]) {
        let end = start + found;
        interp.work(found + MATCH_WORK)?;
        pieces.push(&source[start..end]);
        start = end
            + if bytes[end] == b'\r' && bytes.get(end + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
    }
    pieces.push(&source[start..]);
    // Trailing empty lines are dropped, so empty text has no lines.
    while pieces.last().is_some_and(|piece| piece.is_empty()) {
        pieces.pop();
    }
    let mut lines = grow::Items::with_capacity(interp, pieces.len());
    for piece in pieces {
        interp.work(piece.len() + MATCH_WORK)?;
        lines.push(Value::string(piece))?;
    }
    Ok(Value::array(lines.into_vec()))
}

fn words(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "words")?;
    let mut words = grow::Items::new(interp);
    for word in source.split(unicode::is_whitespace) {
        interp.work(word.len() + MATCH_WORK)?;
        if !word.is_empty() {
            words.push(Value::string(word))?;
        }
    }
    Ok(Value::array(words.into_vec()))
}

// ---- searching and replacing ----

fn count_matches(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "countMatches")?;
    if let Value::Regex(regex) = arg_at(args, 1).plain() {
        // Successive matches: unlike the regex crate's iterator, an
        // empty match right after a non-empty one counts.
        let mut count = 0;
        crate::stdlib::core::strings::for_each_match(interp, regex, &source, false, |_, _| {
            count += 1;
            Ok(())
        })?;
        return Ok(index_value(count));
    }
    let pattern = text_at(args, 1, "countMatches")?;
    if pattern.is_empty() {
        return Ok(index_value(char_index_checked(
            interp,
            &source,
            source.len(),
        )?));
    }
    Ok(index_value(count_matches_checked(
        interp, &source, &pattern,
    )?))
}

fn remove(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "remove")?;
    let target = text_at(args, 1, "remove")?;
    if target.is_empty() {
        return Ok(Value::string(source));
    }
    Ok(Value::string(replace_text(interp, &source, &target, "")?))
}

/// `source` with every `target` replaced, the matches counted as work.
fn replace_text(
    interp: &mut Interp<'_>,
    source: &str,
    target: &str,
    replacement: &str,
) -> Result<String> {
    let mut out = String::with_capacity(source.len());
    let mut last = 0;
    for (at, found) in source.match_indices(target) {
        interp.work(at - last + MATCH_WORK)?;
        out.push_str(&source[last..at]);
        out.push_str(replacement);
        last = at + found.len();
    }
    out.push_str(&source[last..]);
    Ok(out)
}

/// The work a match counts besides the text it passes: 4,096 matches count
/// as much as 64 KiB of text.
const MATCH_WORK: usize = 16;

fn replace_all(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        text_at(args, 1, "replaceAll")?;
        return null_if_text_at(args, 2, "replaceAll");
    }
    let source = text_at(args, 0, "replaceAll")?;
    let target = text_at(args, 1, "replaceAll")?;
    let replacement = text_at(args, 2, "replaceAll")?;
    if target.is_empty() {
        // The replacement goes around every character.
        let units = chars(&source);
        let insert = chars(&replacement);
        check_repeat(interp, replacement.len(), units.len() + 1, source.len())?;
        let mut out = insert.clone();
        for unit in units {
            out.push(unit);
            out.extend_from_slice(&insert);
        }
        return Ok(string(&out));
    }
    let count = count_matches_checked(interp, &source, &target)?;
    check_repeat(interp, replacement.len(), count, source.len())?;
    Ok(Value::string(replace_text(
        interp,
        &source,
        &target,
        &replacement,
    )?))
}

fn reverse(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "reverse")?;
    let mut out = String::with_capacity(source.len());
    for (index, unit) in source.chars().rev().enumerate() {
        if index & 0xFFFF == 0xFFFF {
            interp.work(1 << 16)?;
        }
        out.push(unit);
    }
    Ok(Value::string(out))
}

// ---- building ----

fn repeat(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, "repeat")?;
    let times = args
        .get(1)
        .and_then(number)
        .ok_or_else(|| no_overload("repeat", args))?;
    let count = usize_of(crate::stdlib::util::whole_number(&times, "count")?);
    if count == 0 {
        return Ok(Value::string(""));
    }
    check_repeat(interp, source.len(), count, 0)?;
    Ok(Value::string(source.repeat(count)))
}

fn pad(interp: &Interp<'_>, args: &[Value], name: &str, left: bool) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let source = text_at(args, 0, name)?;
    let size = whole(args, 1, name, "size")?;
    let padding = match args.get(2) {
        Some(value) => text(value).ok_or_else(|| no_overload(name, args))?,
        None => " ".into(),
    };
    let len = i64::try_from(source.chars().count()).unwrap_or(i64::MAX);
    let missing = usize_of(size.saturating_sub(len));
    if missing == 0 || padding.is_empty() {
        return Ok(Value::string(source));
    }
    check_repeat(interp, padding.len(), missing, source.len())?;
    let fill = padding.repeat(missing);
    Ok(Value::string(if left {
        fill + &source
    } else {
        source.to_string() + &fill
    }))
}

fn left_pad(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    pad(interp, args, "leftPad", true)
}

fn right_pad(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    pad(interp, args, "rightPad", false)
}

fn ordinalize(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let Some(value) = number(arg_at(args, 0)) else {
        return Err(no_overload("ordinalize", args));
    };
    if !value.is_integer() {
        return Err(crate::message::invalid_argument(format!(
            "`ordinalize` takes a whole number, got {value}"
        )));
    }
    let Some(value) = value.to_bigint() else {
        return Err(crate::message::invalid_argument(format!(
            "`ordinalize` cannot write {value} out in digits: it has more than 100000"
        )));
    };
    // The suffix follows the digits, so `-1` is "-1st" like `1`.
    let last_two = (value.magnitude() % 100u32)
        .to_u32_digits()
        .first()
        .copied()
        .unwrap_or(0);
    let suffix = if (11..=13).contains(&last_two) {
        "th"
    } else {
        match last_two % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    Ok(Value::string(format!("{value}{suffix}")))
}

// ---- distances ----

/// Both arguments as characters; null is rejected, as the type check does.
fn two_texts(args: &[Value], name: &str) -> Result<(Vec<char>, Vec<char>)> {
    for arg in &args[..2] {
        if arg.is_null() {
            return Err(expecting_string(arg));
        }
    }
    Ok((
        chars(&text_at(args, 0, name)?),
        chars(&text_at(args, 1, name)?),
    ))
}

fn hamming_distance(_: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    let (a, b) = two_texts(args, "hammingDistance")?;
    if a.len() != b.len() {
        return Ok(Value::Null);
    }
    Ok(index_value(
        a.iter().zip(&b).filter(|(x, y)| x != y).count(),
    ))
}

fn levenshtein_distance(interp: &mut Interp<'_>, args: &[Value], _: Span) -> Result<Value> {
    let (a, b) = two_texts(args, "levenshteinDistance")?;
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, &left) in a.iter().enumerate() {
        interp.tick(b.len() as u64 + 1)?;
        current[0] = i + 1;
        for (j, &right) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(left != right);
            current[j + 1] = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    Ok(index_value(previous[b.len()]))
}

fn default_if_blank(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let fallback = text_at(args, 1, "defaultIfBlank")?;
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::string(fallback));
    }
    let s = text_at(args, 0, "defaultIfBlank")?;
    if s.chars().all(char::is_whitespace) {
        Ok(Value::string(fallback))
    } else {
        Ok(Value::string(s))
    }
}

fn normalize_whitespace(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "normalizeWhitespace")?;
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    Ok(Value::string(out))
}

fn fold_latin_char(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ğ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ł' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ř' => "r",
        'ß' => "ss",
        'ś' | 'š' | 'ş' => "s",
        'ť' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "",
    }
}

fn slugify(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "slugify")?;
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = true;
    for ch in s.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else {
            let folded = fold_latin_char(ch);
            if !folded.is_empty() {
                out.push_str(folded);
                prev_dash = false;
            } else if ch.is_alphanumeric() {
                out.push(ch);
                prev_dash = false;
            } else if !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    let val = Value::string(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn truncate(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "truncate")?;
    let max_len = whole(args, 1, "truncate", "maxLength")?;
    let suffix = match args.get(2) {
        Some(v) if !v.plain().is_null() => text_at(args, 2, "truncate")?,
        _ => "...".into(),
    };
    if max_len <= 0 {
        return Ok(Value::string(""));
    }
    let limit = crate::stdlib::util::clamp_usize(max_len);
    let Some((end, _)) = s.char_indices().nth(limit) else {
        return Ok(Value::String(s));
    };
    let suffix_len = suffix.chars().take(limit).count();
    if suffix_len == limit {
        let val = prefix(suffix, limit);
        interp.check_size(&val)?;
        return Ok(val);
    }
    let keep = s[..end]
        .char_indices()
        .nth_back(suffix_len)
        .map_or(0, |(at, ch)| at + ch.len_utf8());
    let mut out = String::with_capacity(keep + suffix.len());
    out.push_str(&s[..keep]);
    out.push_str(&suffix);
    let val = Value::string(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn equals_ignore_case(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let a = arg_at(args, 0).plain();
    let b = arg_at(args, 1).plain();
    match (a.is_null(), b.is_null()) {
        (true, true) => Ok(Value::Bool(true)),
        (true, false) | (false, true) => Ok(Value::Bool(false)),
        (false, false) => {
            let sa = text_at(args, 0, "equalsIgnoreCase")?;
            let sb = text_at(args, 1, "equalsIgnoreCase")?;
            Ok(Value::Bool(if sa == sb {
                true
            } else if sa.is_ascii() && sb.is_ascii() {
                sa.eq_ignore_ascii_case(&sb)
            } else {
                sa.to_lowercase() == sb.to_lowercase()
            }))
        }
    }
}

fn contains_ignore_case(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    let s = text_at(args, 0, "containsIgnoreCase")?;
    let needle = text_at(args, 1, "containsIgnoreCase")?;
    Ok(Value::Bool(
        s.to_lowercase().contains(&needle.to_lowercase()),
    ))
}

fn split_identifier_words(s: &str) -> Vec<String> {
    underscore_text(s)
        .split('_')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::new();
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(&chars.as_str().to_lowercase());
            out
        }
    }
}

fn to_pascal_case(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "toPascalCase")?;
    let out: String = split_identifier_words(&s)
        .into_iter()
        .map(|w| capitalize_word(&w))
        .collect();
    Ok(Value::string(out))
}

fn to_constant_case(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "toConstantCase")?;
    Ok(Value::string(underscore_text(&s).to_uppercase()))
}

fn to_title_case(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let s = text_at(args, 0, "toTitleCase")?;
    let words: Vec<String> = split_identifier_words(&s)
        .into_iter()
        .map(|w| capitalize_word(&w))
        .collect();
    Ok(Value::string(words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substring_every_matches_splitting_a_list_of_characters() {
        for text in ["", "💚", "café", "🇦🇹e\u{301}é\r\n𐐷"] {
            let chars = text.chars().collect::<Vec<_>>();
            for len in (1..=12).chain([i64::MAX]) {
                let actual = crate::stdlib::util::call_builtin(
                    MODULE,
                    "substringEvery",
                    &[Value::string(text), Value::from(len)],
                    &crate::RunOptions::default(),
                )
                .unwrap();
                let expected = chars
                    .chunks(usize::try_from(len).unwrap_or(usize::MAX))
                    .map(|s| Value::string(s.iter().collect::<String>()))
                    .collect();
                assert_eq!(actual, Value::array(expected));
            }
        }
    }

    #[test]
    fn camelize_follows_underscores_only() {
        assert_eq!(
            camelize_text("shipment_tracking_id", true),
            "shipmentTrackingId"
        );
        assert_eq!(camelize_text("TOTAL_DUE_AMOUNT", true), "tOTALDUEAMOUNT");
        assert_eq!(camelize_text("_internal__ref_", true), "internalRef");
        assert_eq!(camelize_text("a-b c", true), "a-b c");
        assert_eq!(camelize_text("a_ß", true), "aSS");
        assert_eq!(camelize_text("a_\nb", true), "a\nb");
        assert_eq!(camelize_text("___", true), "");
    }

    #[test]
    fn underscore_splits_words() {
        assert!(underscore_regexes().is_some());
        assert_eq!(underscore_text("HRSystemID"), "hr_system_id");
        assert_eq!(underscore_text("ABCdEFg"), "ab_cd_e_fg");
        assert_eq!(underscore_text("ÉcoleNormale"), "école_normale");
        assert_eq!(underscore_text("Team-Lead name"), "team_lead_name");
        assert_eq!(underscore_text("a\u{a0}b"), "a\u{a0}b");
    }

    #[test]
    fn capitalize_uses_title_case() {
        assert_eq!(capitalize_text("ßtraße"), "Sstraße");
        assert_eq!(capitalize_text("ǆungla"), "ǅungla");
        assert_eq!(capitalize_text("ﬁsh"), "Fish");
    }

    #[test]
    fn capitalize_treats_every_letter_as_a_letter() {
        assert_eq!(capitalize_text("returnToSender"), "Return To Sender");
        assert_eq!(capitalize_text("müller"), "Müller");
        assert_eq!(capitalize_text("élan vital"), "Élan Vital");
        assert_eq!(capitalize_text("москва центр"), "Москва Центр");
        assert_eq!(capitalize_text("it's ok"), "It's Ok");
        assert_eq!(capitalize_text("e\u{301}tude etc"), "E\u{301}tude Etc");
        assert_eq!(capitalize_text(" \u{301}b"), " \u{301}B");
        assert_eq!(capitalize_text("  gate\tb12 "), "  Gate B12 ");
    }

    #[test]
    fn underscore_splits_camel_case_in_any_script() {
        assert_eq!(underscore_text("großÄrger"), "groß_ärger");
        assert_eq!(underscore_text("caféMenu"), "café_menu");
    }

    #[test]
    fn a_combining_mark_belongs_to_the_letter_before_it() {
        assert_eq!(underscore_text("cafe\u{301}Bar"), "cafe\u{301}_bar");
        assert_eq!(underscore_text("n\u{303}\u{308}Ola"), "n\u{303}\u{308}_ola");
        assert_eq!(underscore_text("A\u{301}BCDef"), "a\u{301}bc_def");
        assert_eq!(underscore_text("ABE\u{301}tat"), "ab_e\u{301}tat");
        assert_eq!(capitalize_text("cafe\u{301}Bar"), "Cafe\u{301} Bar");
        assert_eq!(camelize_text("cafe\u{301}_bar", true), "cafe\u{301}Bar");
    }

    /// A generator of text for the differential tests, seeded.
    struct Mix(u64);

    impl Mix {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// 150 to 300 KiB of text: ASCII and other letters, `Σ` and `σ` before
    /// and after whitespace, between letters and next to case-ignorable
    /// characters, combining marks, every kind of whitespace, runs of `_`
    /// and `-`, digits, acronyms, and now and then a long run without
    /// whitespace, so that pieces are cut far apart.
    fn mixed_text(mix: &mut Mix) -> String {
        const PIECES: &[&str] = &[
            " ",
            " ",
            " ",
            "\t",
            "\n",
            "\r\n",
            "\r",
            "\u{b}",
            "\u{c}",
            "\u{1c}",
            "\u{1f}",
            "\u{3000}",
            "\u{2028}",
            "\u{2003}",
            "\u{a0}",
            "\u{85}",
            "\u{202f}",
            "Σ",
            "σ",
            "ς",
            "ΣΑΣ",
            "ΟΔΟΣ",
            "Σ'",
            "Σ.",
            "'Σ",
            ".Σ",
            "Σ:",
            "aΣb",
            "AΣ",
            "Σa",
            "Σ\u{301}",
            "\u{301}Σ",
            "e\u{301}",
            "\u{301}",
            "\u{308}\u{303}",
            "_",
            "__",
            "-",
            "--",
            "_-_",
            "0",
            "42",
            "7Σ",
            "Σ9",
            "HTTPServer",
            "XMLHttpRequest",
            "ABCdef",
            "aBC",
            "abc",
            "Straße",
            "ÉLAN",
            "ǅemo",
            "ǆ",
            "it's",
            "it\u{2019}s",
            "x",
            "Y",
            "İ",
            "ŉ",
            "ﬁ",
            "日本語",
            "😀",
        ];
        let len = 150 * 1024 + mix.below(150 * 1024);
        let mut text = String::with_capacity(len + 64);
        while text.len() < len {
            if mix.below(400) == 0 {
                // A long run without whitespace.
                let run = ["ΣaΣ'Σ_", "Σσ", "AbC", "x\u{301}"][mix.below(4)];
                text.push_str(&run.repeat(70_000 / run.len()));
            } else {
                text.push_str(PIECES[mix.below(PIECES.len())]);
            }
        }
        text
    }

    /// `source` run with `text` as `payload.text`.
    fn run_on(source: &str, text: &str) -> crate::Result<Value> {
        let parsed = lina_lower::parse(&format!("---\n{source}"));
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = crate::compile(
            &parsed.module,
            &crate::NoModules,
            &crate::CompileOptions::default(),
        )
        .unwrap_or_else(|errors| panic!("{errors:?}"));
        let mut inputs = std::collections::HashMap::new();
        inputs.insert(
            "payload".to_owned(),
            Value::Object(lina_value::Object::from_entries(vec![(
                lina_value::Key::new("text"),
                Value::string(text),
            )])),
        );
        crate::run(&program, &inputs, &crate::RunOptions::default())
    }

    fn strings(parts: impl IntoIterator<Item = impl Into<lina_value::Str>>) -> Value {
        Value::array(parts.into_iter().map(Value::string).collect())
    }

    fn numbers(values: impl IntoIterator<Item = usize>) -> Value {
        Value::array(values.into_iter().map(Value::from).collect())
    }

    /// The character indices where `needle` is found, from the start and
    /// not overlapping, as `find` computed them in one call.
    fn find_whole(haystack: &str, needle: &str) -> Vec<usize> {
        let (haystack, needle) = (chars(haystack), chars(needle));
        let mut found = Vec::new();
        let mut index = 0;
        while index + needle.len() <= haystack.len() {
            if haystack[index..index + needle.len()] == needle[..] {
                found.push(index);
                index += needle.len();
            } else {
                index += 1;
            }
        }
        found
    }

    /// The first or last character index of `needle`, as `indexOf` and
    /// `lastIndexOf` computed it in one call.
    fn index_whole(haystack: &str, needle: &str, last: bool) -> i64 {
        let (haystack, needle) = (chars(haystack), chars(needle));
        let mut starts = 0..=haystack.len().saturating_sub(needle.len());
        let matches =
            |start: &usize| haystack.get(*start..*start + needle.len()) == Some(&needle[..]);
        let found = if last {
            starts.rfind(matches)
        } else {
            starts.find(matches)
        };
        found.map_or(-1, |index| index as i64)
    }

    /// The lines of `source`, as `lines` split them in one call: at `\n`,
    /// `\r` and `\r\n`.
    fn lines_whole(source: &str) -> Vec<String> {
        let bytes = source.as_bytes();
        let (mut pieces, mut start, mut index) = (Vec::new(), 0, 0);
        while index < bytes.len() {
            match bytes[index] {
                b'\r' => {
                    pieces.push(source[start..index].to_owned());
                    index += if bytes.get(index + 1) == Some(&b'\n') {
                        2
                    } else {
                        1
                    };
                    start = index;
                }
                b'\n' => {
                    pieces.push(source[start..index].to_owned());
                    index += 1;
                    start = index;
                }
                _ => index += 1,
            }
        }
        pieces.push(source[start..].to_owned());
        pieces
    }

    fn without_trailing_empty(mut parts: Vec<String>) -> Vec<String> {
        if parts.len() > 1 {
            while parts.last().is_some_and(String::is_empty) {
                parts.pop();
            }
        }
        parts
    }

    /// The builtins that work a piece at a time, or count their work as
    /// they go, give what the computation in one call gives, on long
    /// mixed text: a fixed seed and three more each run
    /// (`LINA_STRESS_SEED` repeats one).
    #[test]
    fn pieces_give_what_one_call_gives() {
        let fixed = std::env::var("LINA_STRESS_SEED")
            .ok()
            .and_then(|seed| seed.parse().ok())
            .unwrap_or(1);
        let mut seeds = vec![fixed];
        let mut more = Mix(std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |since| since.as_nanos() as u64));
        seeds.extend((0..3).map(|_| more.next()));
        let regex = |pattern: &str| regex::Regex::new(pattern).unwrap();
        for seed in seeds {
            let text = mixed_text(&mut Mix(seed));
            let check = |source: &str, expected: Value| {
                let got =
                    run_on(source, &text).unwrap_or_else(|error| panic!("{source}: {error:?}"));
                assert!(
                    got == expected,
                    "seed {seed}: `{source}` differs from one call"
                );
            };
            // Transforms a piece at a time.
            check("upper(payload.text)", Value::string(text.to_uppercase()));
            check("lower(payload.text)", Value::string(text.to_lowercase()));
            check(
                "lina::core::Strings::capitalize(payload.text)",
                Value::string(capitalize_text(&text)),
            );
            check(
                "lina::core::Strings::camelize(payload.text)",
                Value::string(camelize_text(&text, true)),
            );
            check(
                "lina::core::Strings::underscore(payload.text)",
                Value::string(underscore_text(&text)),
            );
            check(
                "lina::core::Strings::dasherize(payload.text)",
                Value::string(underscore_text(&text).replace('_', "-")),
            );
            // Searches that count their work.
            check(
                "payload.text replace \"Σ\" with \"<s>\"",
                Value::string(text.replace('Σ', "<s>")),
            );
            check(
                "payload.text replace /[oeΣ]+/ with \"0\"",
                Value::string(regex("[oeΣ]+").replace_all(&text, "0").into_owned()),
            );
            check(
                "payload.text scan /[A-Z][a-zß]+/",
                Value::array(
                    regex("[A-Z][a-zß]+")
                        .find_iter(&text)
                        .map(|found| strings([found.as_str()]))
                        .collect(),
                ),
            );
            for needle in ["Σ", "ΣΑ", "_-", "\r\n"] {
                let quoted = needle.replace('\r', "\\r").replace('\n', "\\n");
                check(
                    &format!("payload.text find \"{quoted}\""),
                    numbers(find_whole(&text, needle)),
                );
                check(
                    &format!("payload.text indexOf \"{quoted}\""),
                    Value::from(index_whole(&text, needle, false)),
                );
                check(
                    &format!("payload.text lastIndexOf \"{quoted}\""),
                    Value::from(index_whole(&text, needle, true)),
                );
                check(
                    &format!("lina::core::Strings::countMatches(payload.text, \"{quoted}\")"),
                    Value::from(text.matches(needle).count()),
                );
            }
            check(
                "payload.text splitBy \" \"",
                strings(without_trailing_empty(
                    text.split(' ').map(str::to_owned).collect(),
                )),
            );
            check(
                "payload.text splitBy /[_-]+/",
                strings(without_trailing_empty(
                    regex("[_-]+").split(&text).map(str::to_owned).collect(),
                )),
            );
            check(
                "lina::core::Strings::words(payload.text)",
                strings(
                    text.split(unicode::is_whitespace)
                        .filter(|word| !word.is_empty()),
                ),
            );
            check(
                "lina::core::Strings::collapse(payload.text)",
                Value::array(
                    chars(&text)
                        .chunk_by(|a, b| a == b)
                        .map(super::string)
                        .collect(),
                ),
            );
            check(
                "lina::core::Strings::lines(payload.text)",
                strings(without_trailing_empty(lines_whole(&text))),
            );
            let units = chars(&text);
            let (from, until) = (units.len() / 3, units.len() / 3 * 2 + 7);
            check(
                &format!("lina::core::Strings::substring(payload.text, {from}, {until})"),
                super::string(&units[from..until.min(units.len())]),
            );
            check(
                "lina::core::Strings::reverse(payload.text)",
                Value::string(text.chars().rev().collect::<String>()),
            );
            check(
                "lina::core::Strings::remove(payload.text, \"Σ'\")",
                Value::string(text.replace("Σ'", "")),
            );
            check(
                "lina::core::Strings::replaceAll(payload.text, \"__\", \"=\")",
                Value::string(text.replace("__", "=")),
            );
            check(
                "lina::core::Strings::isAlpha(payload.text)",
                Value::Bool(text.chars().all(|unit| unicode::is_letter(u32::from(unit)))),
            );
        }
    }

    /// Long text is transformed a piece at a time, cut where the pieces
    /// give what the whole gives: around a final `Σ`, combining marks,
    /// apostrophes, humps, underscores and runs without whitespace.
    #[test]
    fn long_text_transforms_as_a_whole() {
        let unit = "ΣΑΣ ΟΔΟΣ. Σ σ ΣΣ\u{301} ab'Σ café\u{301}Bar HTTPServer x_y-z 12Σ34_ \t\u{3000}Ǆemo it's __a ";
        let mut text = unit.repeat(2000);
        text.push_str(&"ΣaΣ'Σ_".repeat(20_000));
        text.push_str(&unit.repeat(1000));
        let call = |module: &str, name: &str| {
            crate::stdlib::util::call_builtin(
                module,
                name,
                &[Value::string(text.as_str())],
                &crate::RunOptions::default(),
            )
            .unwrap()
        };
        let same = |got: Value, expected: String, name: &str| {
            assert!(got == Value::string(expected), "{name}");
        };
        same(
            call(crate::registry::CORE, "upper"),
            text.to_uppercase(),
            "upper",
        );
        same(
            call(crate::registry::CORE, "lower"),
            text.to_lowercase(),
            "lower",
        );
        same(
            call(MODULE, "capitalize"),
            capitalize_text(&text),
            "capitalize",
        );
        same(
            call(MODULE, "underscore"),
            underscore_text(&text),
            "underscore",
        );
        same(
            call(MODULE, "dasherize"),
            underscore_text(&text).replace('_', "-"),
            "dasherize",
        );
        same(
            call(MODULE, "camelize"),
            camelize_text(&text, true),
            "camelize",
        );
    }

    #[test]
    fn whitespace_is_one_set() {
        assert_eq!(underscore_text("a\u{3000}b\u{1F}c"), "a_b_c");
        assert_eq!(underscore_text("a\u{85}b\u{1}c"), "a\u{85}b\u{1}c");
        let words = |text: &str| {
            crate::stdlib::util::call_builtin(
                MODULE,
                "words",
                &[Value::string(text)],
                &crate::RunOptions::default(),
            )
            .ok()
        };
        let list = |items: &[&str]| {
            Some(Value::array(
                items.iter().map(|item| Value::string(*item)).collect(),
            ))
        };
        assert_eq!(
            words(" a\u{3000}b\u{2028}\u{1C}c\u{85}d\u{1}e\u{A0}f "),
            list(&["a", "b", "c\u{85}d\u{1}e\u{A0}f"])
        );
        assert_eq!(words("\u{1}"), list(&["\u{1}"]));
        assert_eq!(words(" \u{2003}\t"), list(&[]));
    }

    #[test]
    fn counts_successive_matches() {
        let count = |pattern: &str, text: &str| {
            lina_value::Pattern::new(pattern).map(|regex| regex.find_iter(text).count())
        };
        assert_eq!(count("a*", "aaa").ok(), Some(2));
        assert_eq!(count("x*", "abc").ok(), Some(4));
        assert_eq!(count("x*", "😀😀").ok(), Some(3));
        assert_eq!(count(r"\d+", "a1b22").ok(), Some(2));
    }
}
