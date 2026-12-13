//! Lina's literal syntax (`application/lina`).
//!
//! The reader takes no properties; it reads only literal data. The input
//! is UTF-8; a byte order mark is an error.
//!
//! Writer properties: `indent` (the text of one indentation level, default
//! two spaces; empty for single-line output), `ignoreSchema` (drop the
//! `as Type {…}` metadata suffixes), `maxCollectionSize` (write at most
//! that many members of each object and array; negative means no limit).
//! The output is always UTF-8.

mod reader;
mod writer;

use lina_value::Value;

use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

pub(crate) use writer::{Options, Writer};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("indent"),
    PropertySpec::boolean("ignoreSchema"),
    PropertySpec::number("maxCollectionSize"),
];

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let text = crate::encoding::utf8(bytes).map_err(|error| {
        FormatError::new("the input is not valid UTF-8")
            .with_location(crate::Location::Offset(error.valid_up_to() as u64))
    })?;
    reader::read_str(text, props.progress())
}

/// Writes `value` as Lina literal text.
pub(crate) fn write_text(value: &Value, options: &Options) -> Result<String> {
    let mut writer = Writer::new(options);
    writer.value(value, 0)?;
    Ok(writer.out)
}

/// The most characters of a value a format error message shows.
const MESSAGE_CHARS: usize = 60;

/// `value` on one line without metadata, as format errors show values:
/// `{a: 1}`, `[1, 2]`, `"text"`, cut to 60 characters.
pub(crate) fn compact_text(value: &Value) -> String {
    message_text(value, true, MESSAGE_CHARS)
}

/// `value` as error messages show argument values: the Lina
/// format without indentation and without line breaks, metadata included
/// (`{a: 1, b: "x"}`, `[1, 2]`, `"x" as String {format: "#"}`), cut to
/// `max_chars` characters, the last of which is then `…`.
///
/// Writing stops once the text is long enough to be cut, so a huge value
/// (a range of 10^12 items, an array whose parts are shared exponentially
/// often, a long string) costs no more than a short one.
pub fn error_text(value: &Value, max_chars: usize) -> String {
    message_text(value, false, max_chars)
}

fn message_text(value: &Value, ignore_schema: bool, max_chars: usize) -> String {
    let options = Options {
        indent: String::new(),
        ignore_schema,
        max_collection_size: None,
        messages: true,
        growth: Default::default(),
        // A character takes up to four bytes; one more shows the cut.
        budget: max_chars.saturating_add(1).saturating_mul(4),
    };
    let mut writer = Writer::new(&options);
    // A writer stopped by the budget, or by a value nested deeper than
    // writers go, has written the start of the text, which is cut.
    let _ = writer.value(value, 0);
    cut(&writer.out.replace('\n', ""), max_chars)
}

/// `text` cut to `max_chars` characters, the last of which is then `…`.
pub fn cut(text: &str, max_chars: usize) -> String {
    if text.chars().nth(max_chars).is_none() {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let options = Options::from_props(props)?;
    Ok(write_text(value, &options)?.into_bytes())
}

/// Writes `value` as the output of a script that declares the namespaces
/// `namespaces` (prefix and URI, in source order). For a script's
/// `output application/lina`, they are listed in a `%lina 0.1` header
/// (`ns prefix uri` lines and `---`) and keys in them use the declared
/// prefixes. Without namespaces this is the plain writer.
pub fn write_script_output(
    value: &Value,
    props: &Properties,
    namespaces: &[(&str, &str)],
) -> Result<Vec<u8>> {
    props.validate(WRITER_PROPERTIES, "writer", "application/lina")?;
    let options = Options::from_props(props)?;
    let mut writer = Writer::new(&options);
    writer.header(namespaces);
    writer.value(value, 0)?;
    Ok(writer.out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &str) -> String {
        let value = read(text.as_bytes(), &Properties::new()).unwrap();
        String::from_utf8(write(&value, &Properties::new()).unwrap()).unwrap()
    }

    #[test]
    fn messages_show_the_start_of_huge_values() {
        use lina_value::Range;
        // Each would take terabytes as text, or minutes to write.
        let range = Value::Range(Range {
            start: 1,
            end: 1_000_000_000_000,
        });
        assert_eq!(
            error_text(&Value::array(vec![range]), 20),
            "[[1, 2, 3, 4, 5, 6,…"
        );
        let shared = (0..60).fold(Value::from(1), |acc, _| {
            Value::array(vec![acc.clone(), acc])
        });
        let text = error_text(&shared, 70);
        assert_eq!(text.chars().count(), 70);
        assert!(
            text.starts_with(&format!("{}1, 1], [", "[".repeat(60))),
            "{text}"
        );
        assert!(text.ends_with('…'));
        let long = Value::string("ab\n".repeat(5_000_000));
        assert_eq!(error_text(&long, 10), "\"ab\\nab\\n…");
        let bytes = Value::binary(vec![0u8; 10_000_000]);
        assert_eq!(error_text(&bytes, 10), "\"AAAAAAAA…");
        let deep = (0..200_000).fold(Value::Null, |acc, _| Value::array(vec![acc]));
        assert_eq!(error_text(&deep, 5), "[[[[…");
        // Short values are shown whole, and so is a value of exactly the
        // length.
        assert_eq!(error_text(&Value::array(vec![Value::from(1)]), 3), "[1]");
        assert_eq!(compact_text(&Value::string("x")), "\"x\"");
    }

    #[test]
    fn metadata_inside_metadata_counts_towards_the_nesting_limit() {
        use lina_value::{Key, Object};
        let nested = |depth: usize| {
            (0..depth).fold(Value::from(1), |inner, _| {
                Value::from(1).with_metadata(Object::from_entries(vec![(Key::new("m"), inner)]))
            })
        };
        assert!(write(&nested(900), &Properties::new()).is_ok());
        let error = write(&nested(200_000), &Properties::new()).unwrap_err();
        assert!(
            error.message.contains("nested more than 1000 levels deep"),
            "{error}"
        );
    }

    #[test]
    fn reads_and_writes_literals() {
        assert_eq!(
            round_trip("{a: 1, \"b c\": [true, null, \"x\"], d: {}}"),
            "{\n  a: 1,\n  \"b c\": [\n    true,\n    null,\n    \"x\"\n  ],\n  d: {}\n}"
        );
        assert_eq!(round_trip("|2020-01-01|"), "|2020-01-01|");
        assert_eq!(round_trip("|PT1H|"), "|PT1H|");
        assert_eq!(
            round_trip("\"aGk=\" as Binary {base: \"64\"}"),
            "\"aGk=\" as Binary {base: \"64\"}"
        );
        assert_eq!(
            round_trip("\"6869\" as Binary {base: \"16\", raw: \"eQ==\" as Binary {base: \"64\"}}"),
            "\"6869\" as Binary {base: \"16\", raw: \"eQ==\" as Binary {base: \"64\"}}"
        );
        assert_eq!(round_trip("1 to 3"), "1 to 3");
        assert_eq!(
            round_trip("(-3 to -1) as Range {a: 1}"),
            "(-3 to -1) as Range {a: 1}"
        );
        assert_eq!(
            round_trip("%lina 0.1\nns p urn:p\n---\n{p#a @(p#b: 1): 2}"),
            "do {\n  ns p urn:p\n  ---\n  {\n    p#a @(p#b: 1): 2\n  }\n}"
        );
    }

    #[test]
    fn every_output_reads_back() {
        let values = [
            Value::binary(b"x".to_vec()).with_metadata(lina_value::Object::from_entries(vec![(
                lina_value::Key::new("raw"),
                Value::binary(b"y".to_vec()),
            )])),
            Value::Range(lina_value::Range { start: 1, end: 3 }),
            Value::ty(lina_value::Type::Number),
            Value::ty(lina_value::Type::Array(Box::new(lina_value::Type::Any))),
            Value::ty(lina_value::Type::Object(Default::default())),
        ];
        for value in values {
            let text = write(&value, &Properties::new()).unwrap();
            let back = read(&text, &Properties::new()).unwrap();
            assert_eq!(back, value, "{}", String::from_utf8_lossy(&text));
        }
    }

    #[test]
    fn writes_types_by_name() {
        assert_eq!(
            round_trip("{t: Number, u: [Object, Array]}"),
            "{\n  t: Number,\n  u: [\n    Object,\n    Array\n  ]\n}"
        );
        let typed = Value::ty(lina_value::Type::Array(Box::new(lina_value::Type::Number)));
        let error = write(&typed, &Properties::new()).unwrap_err();
        assert!(
            error.message.contains("cannot write the type `Array`"),
            "{error}"
        );
    }

    #[test]
    fn cuts_collections_and_checks_the_indent() {
        let value = read(b"{a: [1, 2], b: {c: 3}}", &Properties::new()).unwrap();
        let written =
            |props: &Properties| String::from_utf8(write(&value, props).unwrap()).unwrap();
        assert_eq!(
            written(&Properties::new().with("maxCollectionSize", 0i64)),
            "{}"
        );
        assert_eq!(
            written(
                &Properties::new()
                    .with("maxCollectionSize", 1i64)
                    .with("indent", "\t")
            ),
            "{\n\ta: [\n\t\t1\n\t]\n}"
        );
        let error = write(&value, &Properties::new().with("indent", "--")).unwrap_err();
        assert!(
            error.message.contains("expected spaces and tabs"),
            "{error}"
        );
    }

    #[test]
    fn rejects_deep_nesting() {
        let text = "[".repeat(5000);
        assert!(read(text.as_bytes(), &Properties::new()).is_err());
    }
}
