//! CSV (`application/csv`, alias `text/csv`): reading and writing.
//!
//! # Reader
//!
//! The input is decoded in `encoding` (default `UTF-8`); a leading UTF-8
//! or UTF-16 byte order mark is dropped and chooses the encoding, and
//! malformed input is an error at its byte offset. The result
//! is an array with one object per record; every value is a string, exactly
//! as written (no type guessing, leading zeros and surrounding spaces kept).
//!
//! Properties: `separator` (default `,`), `quote` (default `"`), `escape`
//! (default none, as in RFC 4180), `header` (default `true`), `headerLineNumber`,
//! `bodyStartLineNumber`, `ignoreEmptyLine` (default `true`),
//! `rejectDuplicateHeaders`, `maxFilledFields` (default 1,000,000 or 4 per
//! byte read, whichever is more) and
//! `streaming` (on the command line, asks to read the payload record by
//! record). The properties `separator`, `quote` and `escape` each take
//! one character. An empty `quote` or `escape` turns quoting or escaping
//! off. An empty `separator` is an error. Quoted fields can contain
//! separators and line breaks. A doubled quote stands for one quote.
//!
//! # Writer
//!
//! The root must be an array of objects or a single object (one record).
//! The header comes from the keys of the first record (local names only);
//! every record writes its values in those columns, matched by key, never
//! by position. By default, the writer quotes fields containing a separator,
//! a quote or a line break and doubles quotes inside those fields.
//!
//! Properties: `separator`, `quote`, `escape`, `header`, `quoteHeader`,
//! `quoteValues`, `lineSeparator` (default `\n`, written after every line
//! including the last), `encoding` (default `UTF-8`), `neutralizeFormulas` and
//! `deferred` (on the command line, asks to write record by record).

pub(crate) mod reader;
pub(crate) mod writer;

use std::io::Read;

use lina_value::Value;

use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};
use crate::streaming::{RecordEncoder, Records};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("streaming"),
    PropertySpec::string("separator"),
    PropertySpec::string("quote"),
    PropertySpec::string("escape"),
    PropertySpec::string("encoding"),
    PropertySpec::number("bodyStartLineNumber"),
    PropertySpec::boolean("ignoreEmptyLine"),
    PropertySpec::boolean("header"),
    PropertySpec::number("headerLineNumber"),
    PropertySpec::boolean("rejectDuplicateHeaders"),
    PropertySpec::number("maxFilledFields"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("separator"),
    PropertySpec::string("encoding"),
    PropertySpec::string("quote"),
    PropertySpec::string("escape"),
    PropertySpec::string("lineSeparator"),
    PropertySpec::boolean("header"),
    PropertySpec::boolean("quoteHeader"),
    PropertySpec::boolean("quoteValues"),
    PropertySpec::boolean("neutralizeFormulas"),
    PropertySpec::boolean("deferred"),
];

/// The separator, quote and escape characters shared by reader and writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dialect {
    pub separator: char,
    /// `None` when quoting is off (`quote=""`).
    pub quote: Option<char>,
    /// `None` when escaping is off (`escape=""`).
    pub escape: Option<char>,
}

impl Dialect {
    pub(crate) fn from_props(props: &Properties) -> Result<Dialect> {
        let separator = character(props, "separator", Some(','))?.ok_or_else(|| {
            FormatError::new(
                "the empty string is not a valid value for the property `separator`: expected a character",
            )
        })?;
        let dialect = Dialect {
            separator,
            quote: character(props, "quote", Some('"'))?,
            // RFC 4180 doubles quotes. A backslash is an ordinary character.
            escape: character(props, "escape", None)?,
        };
        // A dialect whose characters overlap cannot be read back.
        if matches!(separator, '\n' | '\r') {
            return Err(FormatError::new(
                "the property `separator` cannot be a line break: records end at line breaks",
            ));
        }
        for (name, ch) in [("quote", dialect.quote), ("escape", dialect.escape)] {
            if ch == Some(separator) {
                return Err(FormatError::new(format!(
                    "the properties `{name}` and `separator` cannot be the same character `{separator}`"
                )));
            }
            if matches!(ch, Some('\n' | '\r')) {
                return Err(FormatError::new(format!(
                    "the property `{name}` cannot be a line break"
                )));
            }
        }
        Ok(dialect)
    }

    fn is_quote(&self, ch: char) -> bool {
        self.quote == Some(ch)
    }

    fn is_escape(&self, ch: char) -> bool {
        self.escape == Some(ch)
    }
}

/// An empty value disables quoting or escaping. A longer delimiter
/// would lose data if the reader used only the first character.
fn character(props: &Properties, name: &str, default: Option<char>) -> Result<Option<char>> {
    let Some(text) = props.string(name)? else {
        return Ok(default);
    };
    let mut chars = text.chars();
    let first = chars.next();
    if chars.next().is_some() {
        return Err(FormatError::new(format!(
            "the property `{name}` must be a single character"
        )));
    }
    Ok(first)
}

/// A line-number property as an integer, truncating fractions and
/// saturating huge values.
fn line_number(props: &Properties, name: &str) -> Result<i64> {
    Ok(props
        .number(name)?
        .map_or(0, |number| number.trunc_i64_saturating()))
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let options = reader::Options::from_props(props)?;
    let text = crate::encoding::decode_strict(bytes, options.charset)?;
    let progress = props.progress();
    let mut records =
        reader::RecordReader::new(reader::StrSource::new(&text), options).watched(progress.clone());
    let mut items = Vec::new();
    let read = (|| {
        while let Some(record) = records.next_record()? {
            progress.check(0)?;
            items.push(record);
        }
        Ok(())
    })();
    match read {
        Ok(()) => Ok(Value::array(items)),
        // A stopped run's records go to the dropping thread at once.
        Err(error) => {
            lina_value::drop_later(items);
            Err(error)
        }
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    writer::write(value, props)
}

pub(crate) fn records<'a>(reader: Box<dyn Read + 'a>, props: &Properties) -> Result<Records<'a>> {
    let options = reader::Options::from_props(props)?;
    let charset = options.charset;
    let records = reader::RecordReader::new(reader::ReadSource::new(reader, charset), options)
        .watched(props.progress());
    Ok(Records::new(records))
}

pub(crate) fn record_encoder(props: &Properties) -> Result<Box<dyn RecordEncoder>> {
    Ok(Box::new(writer::CsvEncoder::from_props(props)?))
}
