//! The CSV writer.
//!
//! The output reads back with the reader and the same properties.
//!
//! - By default (RFC 4180) a field is quoted when it holds the separator,
//!   the quote, `\n` or `\r`, and a quote inside a quoted field is
//!   doubled. `quoteValues` quotes every value (an empty one and null
//!   too), `quoteHeader` every header name; header names are otherwise
//!   written as values are.
//! - With an `escape` character other than the quote, fields are not
//!   quoted for their content: the escape goes before every separator,
//!   quote, escape character, `\n` and `\r`. In a field quoted by
//!   `quoteValues` or `quoteHeader`, only quotes and escape characters get
//!   the escape.
//! - Without a quote and an escape character, a field holding the
//!   separator or a line break cannot be written and is an error.
//! - The first field of the output is quoted when it starts with U+FEFF,
//!   which the reader would drop as a byte order mark; without a quote
//!   character such a field is an error.
//! - With a single column, a field made only of characters up to U+0020
//!   (an empty one and null too) is quoted, since the reader skips a line
//!   of blanks; without a quote character it is an error.
//! - Null is an empty field; other scalars use their `as String` text
//!   (numbers in their canonical form, binaries as UTF-8). Arrays,
//!   objects, ranges and functions cannot be written.
//! - The columns are the keys of the first record (local names, in order;
//!   a repeated key is a column per occurrence). Every record writes its
//!   values in those columns, matched by key, never by position: a key the
//!   record lacks is an empty field, and a key that is not a column is an
//!   error, since its value would have nowhere to go.
//! - Every line, the last one included, ends with `lineSeparator`. An empty
//!   array writes nothing; an empty object writes an empty line.

use std::collections::HashMap;

use lina_value::{Object, Str, Value};

use super::Dialect;
use crate::encoding::{Charset, encode};
use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::scalar::{scalar_text, with_temporal_format};
use crate::streaming::RecordEncoder;

#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub dialect: Dialect,
    pub header: bool,
    pub quote_header: bool,
    pub quote_values: bool,
    pub line_separator: String,
    /// `neutralizeFormulas` (Lina): text a spreadsheet would run as a
    /// formula gets a leading `'`.
    pub neutralize: bool,
}

impl Options {
    pub(crate) fn from_props(props: &Properties) -> Result<Options> {
        // `deferred` only asks the command line to stream.
        props.bool("deferred")?;
        let line_separator = props.string("lineSeparator")?.unwrap_or("\n");
        if !matches!(line_separator, "\n" | "\r\n" | "\r") {
            return Err(FormatError::new(
                "the property `lineSeparator` must be LF, CRLF or CR",
            ));
        }
        Ok(Options {
            dialect: Dialect::from_props(props)?,
            header: props.bool_or("header", true)?,
            quote_header: props.bool_or("quoteHeader", false)?,
            quote_values: props.bool_or("quoteValues", false)?,
            line_separator: line_separator.to_owned(),
            neutralize: props.bool_or("neutralizeFormulas", false)?,
        })
    }
}

fn charset(props: &Properties) -> Result<Charset> {
    match props.string("encoding")? {
        Some(name) => Charset::require(name),
        None => Ok(Charset::Utf8),
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = charset(props)?;
    let mut encoder = CsvEncoder::from_props(props)?;
    let growth = props.progress();
    let mut text = String::new();
    match value.plain() {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                growth.check(text.len())?;
                encoder
                    .record(index, item, &mut text)
                    .map_err(|error| error.under(|| crate::index_segment(index)))?;
            }
        }
        Value::Range(range) => {
            for (index, item) in range.iter().enumerate() {
                growth.check(text.len())?;
                encoder
                    .record(index, &Value::from(item), &mut text)
                    .map_err(|error| error.under(|| crate::index_segment(index)))?;
            }
        }
        Value::Object(_) => encoder.record(0, value, &mut text)?,
        other => {
            return Err(FormatError::new(format!(
                "cannot write {} as CSV: expected an Array of Objects or an Object",
                crate::error::a(other.type_name())
            )));
        }
    }
    Ok(match charset {
        Charset::Utf8 => text.into_bytes(),
        other => encode(&text, other)?,
    })
}

/// Writes records as CSV lines; the header comes with the first record.
pub(crate) struct CsvEncoder {
    options: Options,
    /// The columns: the first record's key names.
    columns: Vec<Str>,
    /// Needed only if a record differs from the first record's layout.
    reorder: ColumnOrder,
}

#[derive(Default)]
struct Occurrences {
    columns: Vec<usize>,
    used: usize,
}

/// Match the n-th occurrence of each key to its n-th column. Build the
/// index once from the header and reuse the slot buffer across records.
#[derive(Default)]
struct ColumnOrder {
    names: HashMap<Str, Occurrences, foldhash::fast::RandomState>,
    slots: Vec<Option<usize>>,
}

impl ColumnOrder {
    fn new(columns: &[Str]) -> Self {
        let mut order = Self {
            names: HashMap::default(),
            slots: vec![None; columns.len()],
        };
        for (index, column) in columns.iter().enumerate() {
            order
                .names
                .entry(column.clone())
                .or_default()
                .columns
                .push(index);
        }
        order
    }

    /// The first extra key is reported after writing all known columns,
    /// so field errors still take precedence.
    fn arrange(&mut self, object: &Object) -> Option<usize> {
        self.slots.fill(None);
        for entry in self.names.values_mut() {
            entry.used = 0;
        }
        let mut extra = None;
        for (slot, key) in object.keys().enumerate() {
            if let Some(entry) = self.names.get_mut(&key.name)
                && let Some(&column) = entry.columns.get(entry.used)
            {
                self.slots[column] = Some(slot);
                entry.used += 1;
            } else if extra.is_none() {
                extra = Some(slot);
            }
        }
        extra
    }
}

impl CsvEncoder {
    pub(crate) fn from_props(props: &Properties) -> Result<CsvEncoder> {
        charset(props)?;
        Ok(CsvEncoder {
            options: Options::from_props(props)?,
            columns: Vec::new(),
            reorder: ColumnOrder::default(),
        })
    }

    fn header(&self, object: &Object, out: &mut String) -> Result<()> {
        for (index, key) in object.keys().enumerate() {
            if index > 0 {
                out.push(self.options.dialect.separator);
            }
            let name = self.neutralized(&key.name);
            let quote = self.options.quote_header
                || (index == 0 && self.starts_with_bom(&name)?)
                || self.is_blank_line(&name)?;
            self.put(&name, quote, out)
                .map_err(|error| error.under(|| crate::key_segment(&key.name)))?;
        }
        out.push_str(&self.options.line_separator);
        Ok(())
    }

    /// Writes the text of one field, quoted when `quote` asks for it or
    /// when its content needs it (see the module documentation).
    fn put(&self, text: &str, quote: bool, out: &mut String) -> Result<()> {
        let dialect = self.options.dialect;
        // An escape character equal to the quote is RFC 4180's doubling.
        let escape = dialect
            .escape
            .filter(|escape| dialect.quote != Some(*escape));
        let special =
            |ch: char| ch == dialect.separator || ch == '\n' || ch == '\r' || dialect.is_quote(ch);
        let special_text =
            escape.is_none() && (!quote || dialect.quote.is_none()) && text.chars().any(special);
        match (dialect.quote, escape) {
            (Some(mark), _) if quote || special_text => {
                out.push(mark);
                for ch in text.chars() {
                    if ch == mark || Some(ch) == escape {
                        out.push(escape.unwrap_or(mark));
                    }
                    out.push(ch);
                }
                out.push(mark);
            }
            (_, Some(escape)) => {
                for ch in text.chars() {
                    if ch == escape || special(ch) {
                        out.push(escape);
                    }
                    out.push(ch);
                }
            }
            (_, None) => {
                if special_text {
                    return Err(FormatError::new(format!(
                        "cannot write `{}` as a CSV field: it holds the separator or a line break, and the writer has neither a `quote` nor an `escape` character",
                        text.escape_debug()
                    )));
                }
                out.push_str(text);
            }
        }
        Ok(())
    }

    /// Writes a record's values in the columns, matched by key name; the
    /// n-th occurrence of a repeated key goes in the n-th column of that
    /// name.
    fn row(&mut self, object: &Object, at_start: bool, out: &mut String) -> Result<()> {
        let entries = object.entries();
        let in_order = entries.len() <= self.columns.len()
            && object
                .keys()
                .zip(&self.columns)
                .all(|(key, column)| &key.name == column);
        if in_order {
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(self.options.dialect.separator);
                }
                self.field(value, at_start && index == 0, out)
                    .map_err(|error| error.under(|| crate::key_segment(&key.name)))?;
            }
            if entries.len() < self.columns.len() {
                self.pad(entries.len(), out)?;
            }
        } else {
            self.reordered(object, at_start, out)?;
        }
        out.push_str(&self.options.line_separator);
        Ok(())
    }

    /// The first data row may have thousands of columns beyond the header.
    /// Short rows need the same suffix of empty fields, even if they have
    /// only one key. Double the suffix in place instead of indexing each
    /// absent column.
    fn pad(&self, mut filled: usize, out: &mut String) -> Result<()> {
        if filled == 0 {
            if self.options.quote_values || self.is_blank_line("")? {
                self.put("", true, out)?;
            }
            filled += 1;
        }
        let missing = self.columns.len() - filled;
        if missing > 0 {
            let start = out.len();
            out.push(self.options.dialect.separator);
            if self.options.quote_values {
                self.put("", true, out)?;
            }
            let width = out.len() - start;
            let mut written = 1;
            while written < missing {
                let more = written.min(missing - written);
                out.extend_from_within(start..start + more * width);
                written += more;
            }
        }
        Ok(())
    }

    fn reordered(&mut self, object: &Object, at_start: bool, out: &mut String) -> Result<()> {
        let entries = object.entries();
        if self.reorder.slots.len() != self.columns.len() {
            self.reorder = ColumnOrder::new(&self.columns);
        }
        let extra = self.reorder.arrange(object);
        let slots = &self.reorder.slots;
        for (index, column) in self.columns.iter().enumerate() {
            if index > 0 {
                out.push(self.options.dialect.separator);
            }
            match slots[index] {
                Some(slot) => {
                    self.field(&entries[slot].1, at_start && index == 0, out)
                        .map_err(|error| error.under(|| crate::key_segment(column)))?;
                }
                None if self.options.quote_values || self.is_blank_line("")? => {
                    self.put("", true, out)?
                }
                None => {}
            }
        }
        if let Some(slot) = extra {
            let name = &entries[slot].0.name;
            let header = self
                .columns
                .iter()
                .map(|column| format!("`{column}`"))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(FormatError::new(format!(
                "the record has the key `{name}`, which is not a column; the columns come from the first record: {}",
                if header.is_empty() { "none".to_owned() } else { header }
            ))
            .with_data_path(|| crate::key_segment(name)));
        }
        Ok(())
    }

    /// Writes one value; `first` when it is the first field of the output.
    fn field(&self, value: &Value, first: bool, out: &mut String) -> Result<()> {
        let value = &*with_temporal_format(value)?;
        let text = match value.plain() {
            Value::Null => std::borrow::Cow::Borrowed(""),
            Value::Binary(bytes) => {
                std::borrow::Cow::Owned(crate::scalar::binary_text(value, bytes))
            }
            other => match other {
                Value::Array(_)
                | Value::Range(_)
                | Value::Object(_)
                | Value::Function(_)
                | Value::Annotated(_) => None,
                _ => crate::scalar::formatted_scalar_text(value),
            }
            .ok_or_else(|| {
                FormatError::new(format!(
                    "cannot write {} as a CSV field",
                    crate::error::a(other.type_name())
                ))
            })?,
        };
        // Only text is neutralized: `-5` written from a Number stays.
        let text = if matches!(value.plain(), Value::String(_)) && self.is_formula(&text) {
            std::borrow::Cow::Owned(format!("'{text}"))
        } else {
            text
        };
        let quote = self.options.quote_values
            || (first && self.starts_with_bom(&text)?)
            || self.is_blank_line(&text)?;
        self.put(&text, quote, out)
    }
}

impl CsvEncoder {
    /// With `neutralizeFormulas`, text that starts as a spreadsheet
    /// formula (`=`, `+`, `-`, `@`, a tab or a carriage return) with `'`
    /// in front, as OWASP recommends against CSV injection.
    fn neutralized<'t>(&self, text: &'t str) -> std::borrow::Cow<'t, str> {
        if self.is_formula(text) {
            std::borrow::Cow::Owned(format!("'{text}"))
        } else {
            std::borrow::Cow::Borrowed(text)
        }
    }

    /// Whether the first field of the output starts with U+FEFF, which the
    /// reader would drop as a byte order mark, so that it must be quoted.
    /// Without a quote character it cannot be written.
    fn starts_with_bom(&self, text: &str) -> Result<bool> {
        if !text.starts_with('\u{feff}') {
            return Ok(false);
        }
        if self.options.dialect.quote.is_none() {
            return Err(FormatError::new(format!(
                "cannot write `{}` as the first CSV field: it starts with U+FEFF, which the reader drops as a byte order mark, and the writer has no `quote` character",
                text.escape_debug()
            )));
        }
        Ok(true)
    }

    /// Whether `text`, as the only field of a line, would make a line of
    /// characters up to U+0020, which the reader skips as an empty line
    /// (`ignoreEmptyLine`), so that it must be quoted. Without a quote
    /// character it cannot be written.
    fn is_blank_line(&self, text: &str) -> Result<bool> {
        if self.columns.len() != 1 || !text.chars().all(|ch| ch <= ' ') {
            return Ok(false);
        }
        if self.options.dialect.quote.is_none() {
            return Err(FormatError::new(format!(
                "cannot write `{}` as the only field of a CSV line: the reader skips a line of blanks, and the writer has no `quote` character",
                text.escape_debug()
            )));
        }
        Ok(true)
    }

    fn is_formula(&self, text: &str) -> bool {
        self.options.neutralize && text.starts_with(['=', '+', '-', '@', '\t', '\r'])
    }
}

fn require_object(value: &Value) -> Result<&Object> {
    match value.plain() {
        Value::Object(object) => Ok(object),
        other => {
            let shown = match other {
                Value::Array(_) | Value::Range(_) | Value::Object(_) | Value::Function(_) => None,
                _ => scalar_text(other).map(|text| text.into_owned()),
            };
            Err(FormatError::new(match shown {
                Some(text) => format!(
                    "cannot write {} `{text}` as a CSV row: expected an Object",
                    crate::error::a(other.type_name())
                ),
                None => format!(
                    "cannot write {} as a CSV row: expected an Object",
                    crate::error::a(other.type_name())
                ),
            }))
        }
    }
}

impl RecordEncoder for CsvEncoder {
    fn begin(&mut self, _out: &mut String) -> Result<()> {
        Ok(())
    }

    fn record(&mut self, index: usize, value: &Value, out: &mut String) -> Result<()> {
        let object = require_object(value)?;
        if index == 0 {
            self.columns = object.keys().map(|key| key.name.clone()).collect();
            self.reorder = ColumnOrder::default();
            if self.options.header {
                self.header(object, out)?;
            }
        }
        self.row(object, index == 0 && !self.options.header, out)
    }

    fn finish(&mut self, _count: usize, _out: &mut String) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Key;

    fn object(pairs: &[(&str, Value)]) -> Value {
        Value::object(Object::from_entries(
            pairs
                .iter()
                .map(|(key, value)| (Key::new(*key), value.clone()))
                .collect(),
        ))
    }

    #[test]
    fn formulas_are_neutralized_on_request() {
        let rows = Value::array(vec![object(&[
            ("=total", Value::from("=SUM(A1:A9)")),
            ("note", Value::from("@cmd")),
            ("delta", Value::from(-5i64)),
            ("text", Value::from("-5")),
            ("plain", Value::from("ok")),
        ])]);
        // Written as they are by default.
        assert_eq!(
            write(&rows, &Properties::new()).unwrap(),
            b"=total,note,delta,text,plain\n=SUM(A1:A9),@cmd,-5,-5,ok\n"
        );
        let props = Properties::new().with("neutralizeFormulas", true);
        assert_eq!(
            write(&rows, &props).unwrap(),
            b"'=total,note,delta,text,plain\n'=SUM(A1:A9),'@cmd,-5,'-5,ok\n"
        );
    }

    #[test]
    fn quotes_as_rfc_4180_and_escapes_on_request() {
        let rows = Value::array(vec![
            object(&[("a,b", Value::from("x,\"y\"\n")), ("c", Value::Null)]),
            object(&[("a,b", Value::from("C:\\p\\"))]),
        ]);
        let out = write(&rows, &Properties::new()).unwrap();
        assert_eq!(out, b"\"a,b\",c\n\"x,\"\"y\"\"\n\",\nC:\\p\\,\n");
        let props = Properties::new().with("quoteValues", true);
        let out = write(&rows, &props).unwrap();
        assert_eq!(
            out,
            b"\"a,b\",c\n\"x,\"\"y\"\"\n\",\"\"\n\"C:\\p\\\",\"\"\n"
        );
        let props = Properties::new().with("escape", "\\");
        let out = write(&rows, &props).unwrap();
        assert_eq!(out, b"a\\,b,c\nx\\,\\\"y\\\"\\\n,\nC:\\\\p\\\\,\n");
        // A header with a quote is quoted too.
        let rows = Value::array(vec![object(&[("a\"b", Value::from(1i64))])]);
        let props = Properties::new().with("quoteHeader", true);
        assert_eq!(write(&rows, &props).unwrap(), b"\"a\"\"b\"\n1\n");
        // Without quote and escape, a separator cannot be written.
        let rows = Value::array(vec![object(&[("a", Value::from("x,y"))])]);
        let props = Properties::new().with("quote", "").with("escape", "");
        assert!(write(&rows, &props).is_err());
    }

    #[test]
    fn matches_columns_by_key() {
        let rows = Value::array(vec![
            object(&[("a", Value::from(1i64)), ("b", Value::from(2i64))]),
            object(&[("b", Value::from(3i64)), ("a", Value::from(4i64))]),
            object(&[("a", Value::from(5i64))]),
        ]);
        assert_eq!(
            write(&rows, &Properties::new()).unwrap(),
            b"a,b\n1,2\n4,3\n5,\n"
        );
        let quoted = Properties::new().with("quoteValues", true);
        assert_eq!(
            write(&rows, &quoted).unwrap(),
            b"a,b\n\"1\",\"2\"\n\"4\",\"3\"\n\"5\",\"\"\n"
        );
        let extra = Value::array(vec![
            object(&[("a", Value::from(1i64))]),
            object(&[("c", Value::from(6i64)), ("a", Value::from(7i64))]),
        ]);
        let error = write(&extra, &Properties::new()).unwrap_err();
        assert_eq!(
            error.message,
            "the record has the key `c`, which is not a column; the columns come from the first record: `a`"
        );
        assert_eq!(error.data_path.as_deref(), Some("[1].c"));
        // A repeated key is a column per occurrence.
        let repeated = Value::array(vec![
            object(&[("id", Value::from(1i64)), ("id", Value::from(2i64))]),
            object(&[("id", Value::from(3i64))]),
        ]);
        assert_eq!(
            write(&repeated, &Properties::new()).unwrap(),
            b"id,id\n1,2\n3,\n"
        );
        let reordered = Value::array(vec![
            object(&[
                ("id", Value::from(1i64)),
                ("x", Value::from(2i64)),
                ("id", Value::from(3i64)),
            ]),
            object(&[
                ("x", Value::from(4i64)),
                ("id", Value::from(5i64)),
                ("id", Value::from(6i64)),
            ]),
        ]);
        assert_eq!(
            write(&reordered, &Properties::new()).unwrap(),
            b"id,x,id\n1,2,3\n5,4,6\n"
        );
    }

    #[test]
    fn short_rows_match_explicit_empty_fields() {
        let keys: Vec<String> = (0..119).map(|i| format!("column{i}")).collect();
        let row = |len, nonempty| {
            Value::object(Object::from_exact(keys[..len].iter().enumerate().map(
                |(i, name)| {
                    (
                        Key::new(name.as_str()),
                        Value::from(if i < nonempty { "x" } else { "" }),
                    )
                },
            )))
        };
        for n in [1, 2, 7, 64, 119] {
            let rows = |all| {
                Value::array(
                    (0..=n)
                        .rev()
                        .map(|len| row(if all { n } else { len }, len))
                        .collect::<Vec<_>>(),
                )
            };
            for props in [
                Properties::new(),
                Properties::new()
                    .with("quoteValues", true)
                    .with("separator", "→")
                    .with("quote", "🍏"),
                Properties::new()
                    .with("quoteValues", true)
                    .with("quote", ""),
            ] {
                assert_eq!(
                    write(&rows(false), &props).unwrap(),
                    write(&rows(true), &props).unwrap()
                );
            }
        }
    }

    /// Found by the `formats` fuzzer: every column searched the record's
    /// keys, so a row took time in the number of columns times its keys,
    /// and a 50 KB input of wide rows ran past the fuzzer's timeout.
    #[test]
    fn writes_wide_records_in_linear_time() {
        let names: Vec<String> = (0..20_000).map(|index| format!("c{index}")).collect();
        let row = |reversed: bool| {
            let mut pairs: Vec<(&str, Value)> = names
                .iter()
                .map(|name| (name.as_str(), Value::from(1i64)))
                .collect();
            if reversed {
                pairs.reverse();
            }
            object(&pairs)
        };
        let rows = Value::array(vec![row(false), row(true), row(true), row(false)]);
        let started = std::time::Instant::now();
        let written = write(&rows, &Properties::new()).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(written.iter().filter(|byte| **byte == b'\n').count(), 5);
    }

    #[test]
    fn written_values_read_back() {
        let values = [
            "plain",
            "x,y",
            "q\"q",
            "\"",
            "\"\"",
            "line\nbreak",
            "cr\rlf",
            "C:\\path\\",
            " lead",
            "trail ",
            "",
            "a\\\"b",
            "\\",
            "=1",
        ];
        let rows: Vec<Value> = values
            .iter()
            .map(|text| object(&[("k\"ey,", Value::from(*text)), ("n", Value::from(1i64))]))
            .collect();
        let dialects = [
            Properties::new(),
            Properties::new().with("quoteValues", true),
            Properties::new().with("quoteHeader", true),
            Properties::new().with("escape", "\\"),
            Properties::new()
                .with("escape", "\\")
                .with("quoteValues", true),
            Properties::new().with("escape", "\""),
            Properties::new().with("escape", ""),
            Properties::new().with("separator", ";").with("quote", "'"),
            Properties::new().with("quote", "").with("escape", "\\"),
        ];
        for props in dialects {
            let bytes = write(&Value::array(rows.clone()), &props).unwrap();
            let read_props = Properties::new().with("ignoreEmptyLine", false);
            let mut read_props = read_props;
            for (name, value) in props.iter() {
                if name != "quoteValues" && name != "quoteHeader" {
                    read_props.push(name, value.clone());
                }
            }
            let back = crate::csv::read(&bytes, &read_props).unwrap();
            assert_eq!(back.as_array().unwrap().len(), values.len(), "{props:?}");
            for (row, text) in back.as_array().unwrap().iter().zip(values) {
                let object = row.as_object().unwrap();
                assert_eq!(
                    object.get("k\"ey,").and_then(Value::as_str),
                    Some(text),
                    "{props:?}"
                );
                assert_eq!(
                    object.get("n").and_then(Value::as_str),
                    Some("1"),
                    "{props:?}"
                );
            }
        }
    }

    #[test]
    fn quotes_a_leading_byte_order_mark() {
        let rows = Value::array(vec![object(&[
            ("\u{feff}a", Value::from("\u{feff}x")),
            ("b", Value::from("\u{feff}y")),
        ])]);
        let bytes = write(&rows, &Properties::new()).unwrap();
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            "\"\u{feff}a\",b\n\u{feff}x,\u{feff}y\n"
        );
        assert_eq!(crate::csv::read(&bytes, &Properties::new()).unwrap(), rows);
        let bare = Properties::new().with("header", false);
        let bytes = write(&rows, &bare).unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "\"\u{feff}x\",\u{feff}y\n"
        );
        let unquoted = Properties::new().with("quote", "").with("escape", "\\");
        let error = write(&rows, &unquoted).unwrap_err();
        assert!(error.message.contains("starts with U+FEFF"), "{error}");
    }

    #[test]
    fn record_writer_matches_write() {
        let rows = vec![
            object(&[("a", Value::from("x;y")), ("b", Value::Null)]),
            object(&[]),
            object(&[("b", Value::from(2i64)), ("a", Value::from("\u{e9}"))]),
        ];
        let props = Properties::new()
            .with("separator", ";")
            .with("quoteHeader", true)
            .with("lineSeparator", "\r\n")
            .with("encoding", "UTF-16");
        let whole = write(&Value::array(rows.clone()), &props).unwrap();
        let mut writer = crate::RecordWriter::new("text/csv", &props, Vec::new()).unwrap();
        for row in &rows {
            writer.write(row).unwrap();
        }
        assert_eq!(writer.finish().unwrap(), whole);
        let empty = crate::RecordWriter::new("csv", &props, Vec::new()).unwrap();
        assert_eq!(empty.finish().unwrap(), b"");
    }

    #[test]
    fn rejects_non_tabular_values() {
        assert!(write(&Value::from("x"), &Properties::new()).is_err());
        assert!(write(&Value::array(vec![Value::from(1i64)]), &Properties::new()).is_err());
        let nested = Value::array(vec![object(&[("a", Value::array(vec![]))])]);
        assert!(write(&nested, &Properties::new()).is_err());
    }

    #[test]
    fn quotes_a_lone_blank_field() {
        let rows = Value::array(vec![
            object(&[("email", Value::from("a@x"))]),
            object(&[("email", Value::Null)]),
            object(&[("email", Value::from(" "))]),
            object(&[]),
        ]);
        let out = write(&rows, &Properties::new()).unwrap();
        assert_eq!(out, b"email\na@x\n\"\"\n\" \"\n\"\"\n");
        let back = crate::csv::read(&out, &Properties::new()).unwrap();
        assert_eq!(back.as_array().unwrap().len(), 4);
        let header = Value::array(vec![object(&[("", Value::from(1i64))])]);
        assert_eq!(write(&header, &Properties::new()).unwrap(), b"\"\"\n1\n");
        let unquoted = Properties::new().with("quote", "");
        assert!(write(&rows, &unquoted).is_err());
        // With two columns a blank field leaves the line non-empty.
        let two = Value::array(vec![object(&[("a", Value::Null), ("b", Value::Null)])]);
        assert_eq!(write(&two, &Properties::new()).unwrap(), b"a,b\n,\n");
    }
}
