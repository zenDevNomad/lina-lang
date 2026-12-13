//! Java properties files (`text/x-java-properties`).
//!
//! Reader: no properties. The input is decoded as UTF-8 (malformed bytes
//! are an error, and one leading byte order mark is skipped) and parsed with the rules of `java.util.Properties`:
//! `#` and `!` comment lines, keys ending at the first unescaped `=`, `:`
//! or whitespace, a backslash at the end of a line continuing it on the
//! next (whose leading whitespace is dropped), `\uXXXX` (a surrogate pair
//! of two escapes is one character; a lone surrogate is an error), `\t`,
//! `\n`, `\r` and `\f` escapes, and any other escaped character standing for itself.
//! All values are strings. A repeated key keeps its last value.
//!
//! The keys come out in the order of the file; a repeated key keeps the
//! place of its first occurrence.
//!
//! Writer properties: `encoding` (default `UTF-8`).
//! The value must be an object of scalars. The output has one `key=value`
//! line per key, in the object's order, the last value winning for repeated
//! keys, and nothing else: no comment, so the same value always gives the
//! same bytes. A Binary value is written as Base64 text. `=`, `:`, `#`, `!`, `\`, tabs, line breaks, form
//! feeds and spaces in keys (or a leading space in values) are escaped
//! with a backslash; other characters are written as they are, except
//! those the output `encoding` lacks, which become `\uXXXX` escapes, and a
//! U+FEFF that starts the first key, which the reader would skip as a byte
//! order mark and so is written `\ufeff`.

use std::collections::HashMap;

use lina_value::{Key, Object, Value};

use crate::encoding::{Charset, encode, escape_unencodable};
use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("encoding")];

fn is_blank(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\u{c}')
}

/// Splits `text` into logical lines: comments and blank lines dropped,
/// continuations joined.
fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current: Option<String> = None;
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let natural = rest.get(..end).unwrap_or("");
        rest = rest.get(end..).unwrap_or("");
        if rest.starts_with("\r\n") {
            rest = rest.get(2..).unwrap_or("");
        } else if !rest.is_empty() {
            rest = rest.get(1..).unwrap_or("");
        }
        let trimmed = natural.trim_start_matches(is_blank);
        let mut line = match current.take() {
            Some(pending) => {
                if trimmed.is_empty() {
                    lines.push(pending);
                    continue;
                }
                let mut joined = pending;
                joined.push_str(trimmed);
                joined
            }
            None => {
                if trimmed.is_empty() || trimmed.starts_with(['#', '!']) {
                    continue;
                }
                trimmed.to_owned()
            }
        };
        let backslashes = line.chars().rev().take_while(|&ch| ch == '\\').count();
        if backslashes % 2 == 1 {
            line.pop();
            current = Some(line);
        } else {
            lines.push(line);
        }
    }
    if let Some(pending) = current {
        lines.push(pending);
    }
    lines
}

/// Resolves the escapes of a key or value.
fn unescape(text: &str) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('u') => out.push(crate::encoding::unicode_escape(|| chars.next())?),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some('f') => out.push('\u{c}'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    Ok(out)
}

/// Splits a logical line into its raw key and value.
fn split_line(line: &str) -> (&str, &str) {
    let mut escaped = false;
    let mut key_end = line.len();
    let mut value_start = line.len();
    let mut has_separator = false;
    for (index, ch) in line.char_indices() {
        if !escaped && (ch == '=' || ch == ':') {
            key_end = index;
            value_start = index + 1;
            has_separator = true;
            break;
        }
        if !escaped && is_blank(ch) {
            key_end = index;
            value_start = index + 1;
            break;
        }
        escaped = ch == '\\' && !escaped;
    }
    let mut rest = line.get(value_start..).unwrap_or("");
    while let Some(ch) = rest.chars().next() {
        if is_blank(ch) {
            rest = rest.get(1..).unwrap_or("");
        } else if !has_separator && (ch == '=' || ch == ':') {
            has_separator = true;
            rest = rest.get(1..).unwrap_or("");
        } else {
            break;
        }
    }
    (line.get(..key_end).unwrap_or(""), rest)
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let text = crate::encoding::decode_strict(bytes, Charset::Utf8)?;
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut positions: std::collections::HashMap<String, usize> = Default::default();
    let progress = props.progress();
    for line in logical_lines(&text) {
        progress.check(0)?;
        let (key, value) = split_line(&line);
        let key = unescape(key)?;
        let value = unescape(value)?;
        match positions.get(&key) {
            Some(&index) => {
                if let Some(entry) = entries.get_mut(index) {
                    entry.1 = value;
                }
            }
            None => {
                positions.insert(key.clone(), entries.len());
                entries.push((key, value));
            }
        }
    }
    Ok(Value::Object(Object::from_entries(
        entries
            .into_iter()
            .map(|(key, value)| (Key::new(key), Value::from(value)))
            .collect(),
    )))
}

fn escape(out: &mut String, text: &str, is_key: bool) {
    for (index, ch) in text.chars().enumerate() {
        match ch {
            ' ' if is_key || index == 0 => out.push_str("\\ "),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(ch);
            }
            ch => out.push(ch),
        }
    }
}

fn value_text(value: &Value) -> Result<String> {
    match value.plain() {
        Value::Null | Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
            Err(FormatError::new(format!(
                "cannot write {} as a property value",
                crate::error::a(value.type_name())
            )))
        }
        Value::Binary(bytes) => Ok(crate::scalar::binary_text(value, bytes)),
        other => Ok(crate::text::scalar_string(other).unwrap_or_default()),
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = match props.string("encoding")? {
        Some(name) => Charset::require(name)?,
        None => Charset::Utf8,
    };
    let Value::Object(object) = value.plain() else {
        return Err(FormatError::new(format!(
            "cannot write {} as properties: expected an Object",
            crate::error::a(value.type_name())
        )));
    };
    // A repeated key keeps its first place and its last value.
    let growth = props.progress();
    let mut entries: Vec<(&str, String)> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (key, value) in object.iter() {
        growth.check(0)?;
        let text = value_text(value)?;
        match index.get(&*key.name) {
            Some(&slot) => entries[slot].1 = text,
            None => {
                index.insert(&key.name, entries.len());
                entries.push((&key.name, text));
            }
        }
    }
    let mut out = String::new();
    for (key, value) in &entries {
        growth.check(out.len())?;
        match key.strip_prefix('\u{feff}') {
            Some(rest) if out.is_empty() => {
                out.push_str("\\ufeff");
                escape(&mut out, rest, true);
            }
            _ => escape(&mut out, key, true),
        }
        out.push('=');
        escape(&mut out, value, false);
        out.push('\n');
    }
    Ok(match charset {
        Charset::Utf8 => out.into_bytes(),
        // A `\uXXXX` escape means the character in keys and values alike.
        other => encode(&escape_unencodable(&out, other), other)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<String> {
        let value = read(text.as_bytes(), &Properties::new()).unwrap();
        value
            .as_object()
            .unwrap()
            .keys()
            .map(|key| key.name.to_string())
            .collect()
    }

    #[test]
    fn parses_java_syntax() {
        let value = read(
            b"# c\n! d\n  a = 1 \\\n   2\nk\\=x:v\\u0041\nb\n",
            &Properties::new(),
        )
        .unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.get("a").unwrap().as_str(), Some("1 2"));
        assert_eq!(object.get("k=x").unwrap().as_str(), Some("vA"));
        assert_eq!(object.get("b").unwrap().as_str(), Some(""));
        assert!(read(b"a=\\u00", &Properties::new()).is_err());
    }

    #[test]
    fn skips_a_bom_and_rejects_bad_text() {
        assert_eq!(keys("\u{feff}a=1\nb=2"), ["a", "b"]);
        assert!(read(b"a=caf\xe9", &Properties::new()).is_err());
        let value = read(b"e=\\uD83D\\uDE00", &Properties::new()).unwrap();
        assert_eq!(
            value.as_object().unwrap().get("e").unwrap().as_str(),
            Some("\u{1F600}")
        );
        for lone in [&b"e=\\uD83D"[..], b"e=\\uDE00x", b"e=\\uD83Dx"] {
            let error = read(lone, &Properties::new()).unwrap_err();
            assert!(error.message.contains("surrogate"), "{error}");
        }
        // Characters the charset lacks are escaped, and read back.
        let value = read("e=\u{e9}\u{20ac}\u{1F600}".as_bytes(), &Properties::new()).unwrap();
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        let bytes = write(&value, &latin1).unwrap();
        assert_eq!(bytes, b"e=\xe9\\u20ac\\ud83d\\ude00\n");
        let text: String = bytes.iter().map(|byte| char::from(*byte)).collect();
        assert_eq!(read(text.as_bytes(), &Properties::new()).unwrap(), value);
    }

    #[test]
    fn keeps_the_file_order() {
        assert_eq!(keys("k\\=x=1\nk\\:y=2\nk\\ z=3"), ["k=x", "k:y", "k z"]);
        assert_eq!(keys("b=0\na=1\nb=2\nc=3"), ["b", "a", "c"]);
    }

    #[test]
    fn writes_escaped_lines_in_object_order() {
        let object = Object::from_entries(vec![
            (Key::new("b c"), Value::from(" x=y")),
            (Key::new("a"), Value::from("1")),
            (Key::new("a"), Value::from("2")),
            (Key::new("bin"), Value::binary(b"hi".to_vec())),
        ]);
        let bytes = write(&Value::Object(object), &Properties::new()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(text, "b\\ c=\\ x\\=y\na=2\nbin=aGk\\=\n");
    }

    #[test]
    fn escapes_a_leading_byte_order_mark() {
        let object = Object::from_entries(vec![
            (Key::new("\u{feff}a"), Value::from("\u{feff}1")),
            (Key::new("\u{feff}b"), Value::from("2")),
        ]);
        let value = Value::Object(object);
        let bytes = write(&value, &Properties::new()).unwrap();
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            "\\ufeffa=\u{feff}1\n\u{feff}b=2\n"
        );
        assert_eq!(read(&bytes, &Properties::new()).unwrap(), value);
    }

    #[test]
    fn writes_properties_text() {
        let input = r##"{a: "1", "b c": "x y", "k=x": "v=w", "k:y": "v:w", "#c": "#v", "!d": "!", e: "é€😀", f: " lead", g: "tab\there\nnl\rcr\ffeed", h: "back\\slash", i: "", n: 12.50, t: true, d: |2020-01-01|}"##;
        let value = crate::literal::read(input.as_bytes(), &Properties::new()).unwrap();
        let bytes = write(&value, &Properties::new()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let expected = concat!(
            "a=1\nb\\ c=x y\nk\\=x=v\\=w\nk\\:y=v\\:w\n\\#c=\\#v\n\\!d=\\!\n",
            "e=é€😀\nf=\\ lead\ng=tab\\there\\nnl\\rcr\\ffeed\nh=back\\\\slash\ni=\n",
            "n=12.5\nt=true\nd=2020-01-01\n"
        );
        assert_eq!(text, expected);
        let latin = Properties::new().with("encoding", "ISO-8859-1");
        let object = Object::from_entries(vec![(Key::new("a"), Value::from("é€"))]);
        let bytes = write(&Value::Object(object), &latin).unwrap();
        assert_eq!(bytes, b"a=\xe9\\u20ac\n");
    }
}
