//! YAML (`application/yaml`, also `text/yaml`, `application/x-yaml`,
//! `text/x-yaml`): reading and writing.
//!
//! # Reader
//!
//! The input must be UTF-8 (a byte order mark is skipped); anything else
//! is an error. A stream with one document reads as that document; with
//! several, as an array of them carrying the metadata `documents: true`
//! (which the writer turns back into a stream). An empty stream, or one
//! holding only comments and `...` document end markers, is null.
//!
//! Untagged plain scalars follow the YAML 1.2 core schema. Lina accepts
//! `true` and `false` in any letter case. Quoted and block scalars are
//! strings (`'it''s'` reads as `it's`). The tags
//! `!!str`, `!!int` and `!!float` (decimal, `0x` and `0o` numbers; `.inf`
//! and `.nan` are errors), `!!bool` (`true`/`false` in any case), `!!null` and `!!timestamp` (validated, kept as a string)
//! are interpreted, `!` makes a string, and every other tag, including
//! `!!binary`, `!!set` and `!!omap`, is ignored. A `%TAG !!` directive
//! that points `!!` away from the YAML namespace makes `!!int` and the rest
//! custom tags, ignored like any other.
//!
//! Mapping keys are the scalar's text (`1: x` has the key `"1"`, `~: x` the
//! key `"~"`, and an alias that names a scalar the scalar's text);
//! collections cannot be keys, and duplicate keys are an error.
//! Merge keys (`<<`) are ordinary keys. Aliases expand to the anchored
//! value; each expansion adds the nodes of the anchored value (its own
//! aliases expanded) to a count limited by `maxEntityCount` (default
//! 1,000,000, `-1` for no limit), so anchors can be reused freely and
//! alias bombs fail early. Anchors belong to their document. Nesting is limited to depth 1000,
//! where block collections count 1, flow sequences 2, and flow mappings 2
//! inside block sequences and 1 elsewhere. A flow collection inside a
//! block collection must indent each line after its first more than the
//! block collection's entries.
//!
//! Reader properties: `maxEntityCount`.
//!
//! # Writer
//!
//! Output starts with `%YAML 1.2\n---\n` unless `writeDeclaration=false`.
//! The writer quotes strings that the reader would interpret as another
//! type, such as `"true"` or `"42"`.
//!
//! Writer properties: `writeDeclaration` (default `true`), `encoding`
//! (default `UTF-8`), and `skipNullOn` (`arrays`, `objects` or
//! `everywhere`).

mod foreign;
mod input;
mod reader;
mod resolve;
mod writer;

use lina_value::Value;

use crate::encoding::{Charset, encode};
use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

/// The most nodes alias expansions may add to a document by default.
const DEFAULT_MAX_ENTITY_COUNT: u64 = 1_000_000;

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[PropertySpec::number("maxEntityCount")];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("writeDeclaration"),
    PropertySpec::string("encoding"),
    PropertySpec::choice("skipNullOn", crate::json::SKIP_NULL_ON),
];

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let max_entity_count = match props.number("maxEntityCount")? {
        None => Some(DEFAULT_MAX_ENTITY_COUNT),
        Some(number) => match number.to_i64() {
            Some(-1) => None,
            Some(limit) if limit >= 0 => Some(limit.unsigned_abs()),
            _ => {
                return Err(FormatError::new(format!(
                    "`{}` is not a valid value for the reader property `maxEntityCount`: expected a whole number of at least 0, or -1 for no limit",
                    number.to_canonical_string()
                )));
            }
        },
    };
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return Err(FormatError::at(
            "invalid YAML: a byte order mark must not start a document",
            1,
            1,
        ));
    }
    let text = crate::encoding::utf8(bytes).map_err(|error| {
        FormatError::new("the input is not valid UTF-8")
            .with_location(crate::Location::Offset(error.valid_up_to() as u64))
    })?;
    reader::Reader {
        max_entity_count,
        progress: props.progress(),
    }
    .read(text)
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = match props.string("encoding")? {
        Some(name) => Charset::require(name)?,
        None => Charset::Utf8,
    };
    let options = writer::Options {
        declaration: props.bool_or("writeDeclaration", true)?,
        skip_null: crate::json::writer_skip_null(props)?,
        charset,
        growth: props.progress(),
    };
    let mut writer = writer::Writer::new(&options);
    writer.document(value)?;
    Ok(match charset {
        Charset::Utf8 => writer.out.into_bytes(),
        other => encode(&writer.out, other)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yaml(text: &str) -> Value {
        read(text.as_bytes(), &Properties::new()).unwrap()
    }

    fn json(value: &Value) -> String {
        let props = Properties::new().with("indent", false);
        String::from_utf8(crate::json::write(value, &props).unwrap()).unwrap()
    }

    /// Scalars, comments and lines longer than the 64 KiB the input reads
    /// between two calls of the watch read as shorter ones do, also where
    /// a window of the input ends next to what ends a scalar.
    #[test]
    fn reads_long_scalars_across_windows() {
        let entry = |key: &str, value: Value| {
            Value::Object(lina_value::Object::from_entries(vec![(
                lina_value::Key::new(key),
                value,
            )]))
        };
        let long = "k:v,x".repeat(40_000);
        let flow = "k:v-x".repeat(40_000);
        let ascii = "QUJD".repeat(50_000);
        let cases = [
            (format!("a: {long}"), entry("a", Value::from(long.as_str()))),
            (
                format!("[{flow}, b]"),
                Value::array(vec![Value::from(flow.as_str()), Value::from("b")]),
            ),
            (
                format!("a: \"{ascii}\""),
                entry("a", Value::from(ascii.as_str())),
            ),
            (
                format!("a: '{ascii}'"),
                entry("a", Value::from(ascii.as_str())),
            ),
            (
                format!("a: \"{ascii}\\n{ascii}\""),
                entry("a", Value::from(format!("{ascii}\n{ascii}").as_str())),
            ),
            (
                format!("a: |\n  {ascii}\n"),
                entry("a", Value::from(format!("{ascii}\n").as_str())),
            ),
            (format!("# {ascii}\na: 1"), entry("a", Value::from(1i64))),
        ];
        for (text, expected) in &cases {
            assert!(json(&yaml(text)) == json(expected), "{}", &text[..20]);
        }
        // A key that ends just before, at or after the end of a window.
        for len in (64 * 1024 - 4)..(64 * 1024 + 4) {
            let key = "k".repeat(len);
            let text = format!("{key}: v\nb: [{key}: w]");
            let value = yaml(&text);
            let Value::Object(object) = &value else {
                panic!("{len}");
            };
            assert_eq!(object.len(), 2, "{len}");
        }
    }

    #[test]
    fn applies_merge_keys() {
        let text = "base: &b {a: 1, b: 2}\nmore: &m {b: 3, c: 4}\nx:\n  <<: *b\n  b: 9\ny:\n  z: 0\n  <<: [*m, *b]\n  c: 5\n";
        assert_eq!(
            json(&yaml(text)),
            r#"{"base":{"a":1,"b":2},"more":{"b":3,"c":4},"x":{"a":1,"b":9},"y":{"z":0,"b":3,"a":1,"c":5}}"#
        );
        // A quoted `<<` is an ordinary key, and the writer quotes it.
        assert_eq!(json(&yaml("\"<<\": 1\n")), r#"{"<<":1}"#);
        let written = write(
            &yaml("\"<<\": {a: 1}\n"),
            &Properties::new().with("writeDeclaration", false),
        )
        .unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), "\"<<\":\n  a: 1");
        let error = read(b"x:\n  <<: 5\n", &Properties::new()).unwrap_err();
        assert!(error.message.contains("merge key"), "{error}");
    }

    #[test]
    fn checks_the_version_of_each_document() {
        let props = Properties::new();
        for version in ["1.1", "1.2", "1.3"] {
            let input = format!("%YAML {version}\n---\nflag: yes\n");
            assert_eq!(json(&yaml(&input)), r#"{"flag":"yes"}"#);
            let stream = format!("---\nfirst\n...\n{input}");
            assert_eq!(json(&yaml(&stream)), r#"["first",{"flag":"yes"}]"#);
        }
        for version in ["1.0", "2.0"] {
            for prefix in ["", "---\nfirst\n...\n"] {
                let input = format!("{prefix}%YAML {version}\n---\nflag: yes\n");
                assert!(read(input.as_bytes(), &props).is_err(), "{input}");
            }
        }
    }

    #[test]
    fn reads_documents_and_scalars() {
        assert_eq!(
            json(&yaml("a: 1\nb: [x, 'it''s', ~, 1.0e+3]\n")),
            r#"{"a":1,"b":["x","it's",null,1.0E+3]}"#
        );
        assert_eq!(json(&yaml("--- 1\n--- 2\n")), "[1,2]");
        assert!(yaml("").is_null());
        assert!(yaml("# only\n").is_null());
        assert!(yaml("...\n").is_null());
        assert!(yaml("# only\n...\n").is_null());
        assert_eq!(json(&yaml(": x\n")), r#"{"":"x"}"#);
        assert_eq!(json(&yaml("a: &x 1\nb: *x\n")), r#"{"a":1,"b":1}"#);
    }

    #[test]
    fn rejects_duplicates_bombs_and_complex_keys() {
        let props = Properties::new();
        assert!(read(b"a: 1\na: 2\n", &props).is_err());
        assert!(read(b"? [a]\n: 1\n", &props).is_err());
        // Anchors may be reused.
        assert_eq!(
            json(&yaml("base: &b 5\na: *b\nc: *b\n")),
            r#"{"base":5,"a":5,"c":5}"#
        );
        assert_eq!(json(&yaml("s: 'it''s'\n")), r#"{"s":"it's"}"#);
        assert!(read(b"a: *x\n", &props).is_err());
        // Each expansion adds the nodes of the anchored value: *a is 3
        // nodes, *b 7, *c 15, so the aliases add 2*3 + 2*7 + 2*15 = 50.
        let bomb = "a: &a [x, x]\nb: &b [*a, *a]\nc: &c [*b, *b]\nd: [*c, *c]\n";
        let limit = |n: i64| Properties::new().with("maxEntityCount", n);
        assert!(read(bomb.as_bytes(), &limit(49)).is_err());
        assert!(read(bomb.as_bytes(), &limit(50)).is_ok());
        assert!(read(bomb.as_bytes(), &limit(-1)).is_ok());
        assert!(read(bomb.as_bytes(), &limit(-2)).is_err());
        // A billion laughs fails under the default limit.
        let mut laughs =
            String::from("l0: &l0 [lol, lol, lol, lol, lol, lol, lol, lol, lol, lol]\n");
        for level in 1..10 {
            let prev = level - 1;
            laughs.push_str(&format!(
                "l{level}: &l{level} [{}]\n",
                vec![format!("*l{prev}"); 10].join(", ")
            ));
        }
        let error = read(laughs.as_bytes(), &props).unwrap_err();
        assert!(error.message.contains("more than 1000000 nodes"), "{error}");
    }

    #[test]
    fn honours_tag_directives() {
        // Once `!!` is redefined, `!!int` is a custom tag and the scalar
        // resolves as if untagged.
        let text = "%TAG !! tag:example.com,2000:app/\n---\n!!int 1 - 3\n";
        assert_eq!(json(&yaml(text)), r#""1 - 3""#);
        assert_eq!(
            json(&yaml("%TAG !! tag:example.com,2000:\n---\n!!str 7\n")),
            "7"
        );
        // Pointing `!!` at the YAML namespace changes nothing.
        let text = "%TAG !! tag:yaml.org,2002:\n---\n!!int x\n";
        assert!(read(text.as_bytes(), &Properties::new()).is_err());
        assert!(read(b"!!int 1 - 3\n", &Properties::new()).is_err());
    }

    #[test]
    fn checks_flow_indentation_in_block_collections() {
        let props = Properties::new();
        assert!(read(b"flow: [a,\nb,\nc]\n", &props).is_err());
        assert!(read(b"flow: [a,\n b,\n c]\n", &props).is_ok());
        assert!(read(b"flow: {a: 1,\nb: 2}\n", &props).is_err());
        assert!(read(b"- [a,\nb]\n", &props).is_err());
        assert!(read(b"- a: [b,\n  c]\n", &props).is_err());
        assert!(read(b"- a: [b,\n   c]\n", &props).is_ok());
        // Blank and comment lines may sit anywhere; a flow collection at the
        // top level has no indentation to keep.
        assert!(read(b"flow: [a,\n\n# note\n b]\n", &props).is_ok());
        assert!(read(b"[a,\nb]\n", &props).is_ok());
        let error = read(b"top:\n  flow: [a,\n  b]\n", &props).unwrap_err();
        assert!(error.message.contains("indented more"), "{error}");
    }

    #[test]
    fn limits_depth() {
        let nested = |n: usize| "[".repeat(n) + &"]".repeat(n);
        assert!(read(nested(500).as_bytes(), &Properties::new()).is_ok());
        assert!(read(nested(501).as_bytes(), &Properties::new()).is_err());
        // Every depth past the limit gives the same message, also where
        // the scanner stops first (past 1100 flow levels).
        for n in [501, 1_101, 5_000, 100_000] {
            let error = read(nested(n).as_bytes(), &Properties::new()).unwrap_err();
            assert!(
                error
                    .message
                    .starts_with("the data is nested more than 1000 levels deep"),
                "{n}: {error}"
            );
        }
        let block = |n: usize| {
            (0..n)
                .map(|level| " ".repeat(level) + "-\n")
                .collect::<String>()
                + &" ".repeat(n)
                + "x\n"
        };
        let error = read(block(1_200).as_bytes(), &Properties::new()).unwrap_err();
        assert!(
            error
                .message
                .starts_with("the data is nested more than 1000 levels deep"),
            "{error}"
        );
    }

    #[test]
    fn bounds_numbers() {
        // Past 100,000 digits a number is refused before it is parsed.
        let long = "9".repeat(100_001);
        for text in [long.clone(), format!("a: {long}"), format!("!!int {long}")] {
            let error = read(text.as_bytes(), &Properties::new()).unwrap_err();
            assert!(
                error.message.contains("has more than 100000 digits"),
                "{error}"
            );
        }
        let hex = format!("0x{}", "f".repeat(90_000));
        let error = read(hex.as_bytes(), &Properties::new()).unwrap_err();
        assert!(
            error.message.contains("has more than 100000 digits"),
            "{error}"
        );
        assert_eq!(json(&yaml(&"9".repeat(100_000))), "9".repeat(100_000));
        assert_eq!(json(&yaml(&format!("0x{}1", "0".repeat(200_000)))), "1");
        let error = read(b"1e100000", &Properties::new()).unwrap_err();
        assert!(error.message.contains("exponent is too large"), "{error}");
    }

    #[test]
    fn writes_yaml_text() {
        let value = yaml("a: 1\nb:\n  - x\n  - {c: 'true'}\nd: {}\n");
        let out = write(&value, &Properties::new()).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "%YAML 1.2\n---\na: 1\nb:\n  - x\n  - c: \"true\"\nd: {}"
        );
    }

    #[test]
    fn writes_keys_that_read_back() {
        let props = Properties::new().with("writeDeclaration", false);
        let long = "k".repeat(1025);
        let source = format!(
            r#"{{"a\nb": 1, "--- x": ":", "?": ["- x", "..."], "{long}": {{"c": 2}}, "x": [{{"{long}": 3}}]}}"#
        );
        let value = crate::json::read(source.as_bytes(), &Properties::new()).unwrap();
        let out = String::from_utf8(write(&value, &props).unwrap()).unwrap();
        assert_eq!(
            out,
            format!(
                "\"a\\nb\": 1\n\"--- x\": \":\"\n\"?\":\n  - \"- x\"\n  - \"...\"\n? {long}\n:\n  c: 2\nx:\n  - ? {long}\n    : 3"
            )
        );
        assert_eq!(json(&yaml(&out)), json(&value));
    }

    #[test]
    fn handles_tabs_controls_and_alias_keys() {
        let props = Properties::new();
        assert!(read(b"\tb: 1\n", &props).is_err());
        assert!(read(b"a:\n  \tb: 1\n", &props).is_err());
        assert!(read(b"[1,\n\t2]\n", &props).is_ok());
        assert_eq!(json(&yaml("a: \"x\u{1}y\"\n")), r#"{"a":"x\u0001y"}"#);
        assert!(read(b"a: x\x01y\n", &props).is_err());
        assert_eq!(json(&yaml("a: \u{feff}x\n")), r#"{"a":"\ufeffx"}"#);
        assert!(read("\u{feff}\u{feff}a: 1".as_bytes(), &props).is_err());
        // An alias that names a scalar is a key; one that names a
        // collection is not.
        assert_eq!(
            json(&yaml("x: &k name\n*k : 1\n")),
            r#"{"x":"name","name":1}"#
        );
        assert_eq!(json(&yaml("&a a: &b b\n*b : *a\n")), r#"{"a":"b","b":"a"}"#);
        let error = read(b"x: &k [name]\n*k : 1\n", &props).unwrap_err();
        assert!(error.message.contains("names a collection"), "{error}");
        assert!(read(b"x: &k name\n*k : 1\nname: 2\n", &props).is_err());
        assert!(read(b"\xFF\xFEa\x00", &props).is_err());
    }
}
