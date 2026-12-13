//! The shapes of Lina's runtime error messages.
//!
//! Every message follows the same rules: it starts in lower case, has no
//! trailing period, and names a value by its type and a short preview
//! (``Number `5` ``, ``Object `{city: 5}` ``, `null`). It says what was
//! expected; a hint at the fix goes in the error's `help`, not the message.
//! The helpers here build the shapes that recur across builtins.

// Allowed: counting characters of short message texts.
#![allow(clippy::arithmetic_side_effects)]

use lina_value::Value;

use crate::coerce;
use crate::error::{RuntimeError, kind};

/// The most characters of a value an error message shows; a longer value
/// is cut and ends in `…`.
pub const PREVIEW_CHARS: usize = 60;

/// A value as a message shows it, in Lina syntax, cut to
/// [`PREVIEW_CHARS`] characters: `{city: 5}`, `"abc"`, `(x) -> …`. Only the
/// start of a huge value is written.
pub fn preview(value: &Value) -> String {
    // A function's body is not shown: each `???` becomes `…`, so three
    // times the characters are written before the text is cut.
    let text = coerce::inline_text(value, PREVIEW_CHARS.saturating_mul(3)).replace("???", "…");
    cut(&text)
}

/// Text cut to [`PREVIEW_CHARS`] characters.
pub fn cut(text: &str) -> String {
    cut_to(text, PREVIEW_CHARS)
}

/// Text cut to `max_chars` characters, the last of which is then `…`.
pub fn cut_to(text: &str, max_chars: usize) -> String {
    if text.chars().nth(max_chars).is_none() {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

/// A value by type and preview: ``Number `5` ``, ``String `"a"` ``, or
/// `null`.
pub fn described(value: &Value) -> String {
    match value.plain() {
        Value::Null => "null".to_owned(),
        other => format!("{} `{}`", other.type_name(), preview(other)),
    }
}

/// Several values joined as a sentence lists them: `A`, `A and B`,
/// `A, B and C`.
pub fn listed(items: &[String]) -> String {
    match items {
        [] => "no arguments".to_owned(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// How a message names a function or operator: `` `upper` ``, `` `+` ``,
/// or a description for the selectors and other built-in operations.
pub fn function_name(name: &str) -> String {
    match name {
        "Dynamic Selector" => "the selector `x[…]`".to_owned(),
        "Value Selector" => "the selector `x.name`".to_owned(),
        "Descendants Selector .." => "the selector `x..name`".to_owned(),
        "MultiValue Selector (.*)" => "the selector `x.*name`".to_owned(),
        "Object Key Filter (.&)" => "the selector `x.&name`".to_owned(),
        "Append" => "string interpolation".to_owned(),
        "AnonymousFunction" => "the function".to_owned(),
        name => format!("`{name}`"),
    }
}

/// The error for a value of the wrong type: ``expected String, got Number
/// `5` ``.
pub fn mismatch(expected: &str, found: &Value) -> RuntimeError {
    RuntimeError::type_error(format!("expected {expected}, got {}", described(found)))
}

/// The error for a call whose arguments no overload of the function
/// takes: ```upper` cannot take Number `5` ``, with the parameter lists it
/// does take as help.
pub fn cannot_take(function: &str, args: &[String], takes: Option<&str>) -> RuntimeError {
    let error = RuntimeError::type_error(format!(
        "{} cannot take {}",
        function_name(function),
        listed(args)
    ))
    .with_kind_label(kind::TYPE_MISMATCH);
    match takes {
        Some(takes) => error.with_help(format!("{} takes {takes}", function_name(function))),
        None => error,
    }
}

/// The error for a call with the wrong number of arguments.
pub fn wrong_count(function: &str, expected: &str, given: usize) -> RuntimeError {
    RuntimeError::type_error(format!(
        "{} takes {expected}, but was called with {}",
        function_name(function),
        plural(given, "argument")
    ))
    .with_kind_label(kind::WRONG_ARGUMENT_COUNT)
}

/// `1 argument`, `2 arguments`.
pub fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// `1st`, `2nd`, `3rd`, `4th`.
pub fn ordinal(position: usize) -> String {
    let suffix = match (position % 10, position % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{position}{suffix}")
}

/// The error for an argument with a value the function does not accept.
pub fn invalid_argument(message: impl Into<String>) -> RuntimeError {
    RuntimeError::type_error(message).with_kind_label(kind::INVALID_ARGUMENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_described_by_type_and_preview() {
        assert_eq!(described(&lina_value::NULL), "null");
        assert_eq!(described(&Value::from(5i64)), "Number `5`");
        assert_eq!(described(&Value::string("a")), "String `\"a\"`");
        let long = Value::string("x".repeat(100));
        assert_eq!(preview(&long).chars().count(), PREVIEW_CHARS);
        assert!(preview(&long).ends_with('…'));
    }

    #[test]
    fn lists_read_as_sentences() {
        let items = |list: &[&str]| listed(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(items(&["a"]), "a");
        assert_eq!(items(&["a", "b"]), "a and b");
        assert_eq!(items(&["a", "b", "c"]), "a, b and c");
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(12), "12th");
        assert_eq!(ordinal(23), "23rd");
    }

    #[test]
    fn calls_name_the_function_and_arguments() {
        let error = cannot_take("upper", &["Number `5`".to_owned()], Some("(String)"));
        assert_eq!(error.message, "`upper` cannot take Number `5`");
        assert_eq!(
            error.help.as_deref().map(String::as_str),
            Some("`upper` takes (String)")
        );
        let error = wrong_count("f", "2 arguments", 3);
        assert_eq!(
            error.message,
            "`f` takes 2 arguments, but was called with 3 arguments"
        );
    }
}
