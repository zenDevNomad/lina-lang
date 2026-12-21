//! JSON (`application/json`).
//!
//! Reader properties: `streaming` (on the command line, asks to read the
//! payload record by record; [`crate::read_records`] is the streaming
//! interface). The input is UTF-8; a UTF-8 byte order mark is
//! skipped.
//!
//! Writer properties: `indent` (default `true`), `skipNullOn` (`arrays`,
//! `objects` or `everywhere`), `writeAttributes` (write key attributes as
//! `@name` members and the value as `__text`), `duplicateKeyAsArray`
//! (repeated keys become one array), `encoding` (default `UTF-8`), and
//! `deferred` (on the command line, asks to write record by record).

mod reader;
mod writer;

use std::io::Read;

use lina_value::Value;

use crate::encoding::{Charset, encode, escape_unencodable};
use crate::error::Result;
use crate::props::{Properties, PropertySpec};
use crate::streaming::{RecordEncoder, Records};

pub use reader::JSON_MAX_DEPTH;
pub(crate) use reader::{Documents, Parser, ReadSource, RecordIter};
pub(crate) use writer::{Options, SkipNull, Writer};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[PropertySpec::boolean("streaming")];

/// The values of `skipNullOn` for JSON, NDJSON and YAML.
pub(crate) const SKIP_NULL_ON: &[&str] = &["arrays", "objects", "everywhere"];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("writeAttributes"),
    PropertySpec::boolean("indent"),
    PropertySpec::string("encoding"),
    PropertySpec::choice("skipNullOn", SKIP_NULL_ON),
    PropertySpec::boolean("deferred"),
    PropertySpec::boolean("duplicateKeyAsArray"),
];

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    reader::read_bytes(
        bytes,
        reader::ReadMode {
            max_depth: Some(props.max_depth()),
            ..reader::ReadMode::default()
        },
        props.progress(),
    )
}

/// Reads a document bound as a script input, strictly as `read` does.
/// Numbers remember their text when it is not their canonical form
/// (`1.50`, `2.0`, `1.0E-12`), and the JSON writer prints that text again
/// for a number that reaches it unchanged; see
/// [`lina_value::Number::source_text`]. Streamed records do the same.
pub(crate) fn read_input(bytes: &[u8], props: &Properties) -> Result<Value> {
    reader::read_bytes(bytes, input_mode(props), props.progress())
}

/// Reads an input from a stream as [`read_input`] reads its bytes.
pub(crate) fn read_input_from(reader: &mut dyn Read, props: &Properties) -> Result<Value> {
    reader::read_reader(reader, input_mode(props), props.progress())
}

fn input_mode(props: &Properties) -> reader::ReadMode {
    reader::ReadMode {
        keep_number_text: true,
        max_depth: Some(props.max_depth()),
    }
}

/// Writes `value` as JSON text, before character encoding.
pub(crate) fn write_text(value: &Value, options: &Options) -> Result<String> {
    let mut writer = Writer::new(options);
    writer.value(value, 0)?;
    Ok(writer.out)
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = output_charset(props)?;
    let options = Options::from_props(props)?;
    let text = write_text(value, &options)?;
    Ok(match charset {
        Charset::Utf8 => text.into_bytes(),
        // JSON text holds non-ASCII characters only inside strings, where
        // a `\uXXXX` escape means the same character.
        other => encode(&escape_unencodable(&text, other), other)?,
    })
}

/// Writes `value` to `out` as [`write`] does, in chunks for UTF-8 output.
pub(crate) fn write_to(
    value: &Value,
    props: &Properties,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let charset = output_charset(props)?;
    let options = Options::from_props(props)?;
    if charset != Charset::Utf8 {
        let bytes = write(value, props)?;
        return out
            .write_all(&bytes)
            .map_err(|error| crate::FormatError::new(format!("cannot write the output: {error}")));
    }
    let mut writer = Writer::streaming(&options, out, value);
    writer.value(value, 0)?;
    writer.finish()
}

fn output_charset(props: &Properties) -> Result<Charset> {
    match props.string("encoding")? {
        Some(name) => Charset::require(name),
        None => Ok(Charset::Utf8),
    }
}

pub(crate) fn records<'a>(reader: Box<dyn Read + 'a>, props: &Properties) -> Result<Records<'a>> {
    Ok(Records::new(RecordIter::new(
        Parser::new(ReadSource::new(reader))
            .limited(props)
            .keeping_number_text(),
    )))
}

/// The items of the array at `path` (see [`RecordIter::at_path`]).
pub(crate) fn records_at<'a>(
    reader: Box<dyn Read + 'a>,
    props: &Properties,
    path: &[String],
) -> Result<Records<'a>> {
    Ok(Records::json(RecordIter::at_path(
        Parser::new(ReadSource::new(reader))
            .limited(props)
            .projecting(props.projection.clone())
            .keeping_number_text(),
        path.to_vec(),
    )))
}

/// Writes records as the items of one JSON array.
struct ArrayEncoder {
    options: Options,
    written: usize,
}

impl RecordEncoder for ArrayEncoder {
    fn begin(&mut self, out: &mut String) -> Result<()> {
        out.push('[');
        Ok(())
    }

    fn record(&mut self, _index: usize, value: &Value, out: &mut String) -> Result<()> {
        if self.options.skip_null.arrays && value.is_null() {
            return Ok(());
        }
        let prefix = match (self.written > 0, self.options.indent) {
            (false, false) => "",
            (true, false) => ",",
            (false, true) => "\n  ",
            (true, true) => ",\n  ",
        };
        Writer::append(&self.options, out, prefix, value, 1)?;
        self.written += 1;
        Ok(())
    }

    fn fields(
        &mut self,
        index: usize,
        fields: &[(&lina_value::Key, lina_value::FieldRef<'_>)],
        out: &mut String,
    ) -> Result<()> {
        if self.options.indent
            || self.options.skip_null.objects
            || self.options.duplicate_key_as_array
            || self.options.write_attributes
        {
            return self.record(index, &lina_value::FieldRef::object(fields), out);
        }
        writer::append_fields(&self.options, out, self.written != 0, fields)?;
        self.written += 1;
        Ok(())
    }

    fn finish(&mut self, _count: usize, out: &mut String) -> Result<()> {
        // No records: `[]`, as the writer prints an empty array.
        if self.options.indent && self.written > 0 {
            out.push('\n');
        }
        out.push(']');
        Ok(())
    }

    fn escapes_unencodable(&self) -> bool {
        true
    }
}

pub(crate) fn record_encoder(props: &Properties) -> Result<Box<dyn RecordEncoder>> {
    output_charset(props)?;
    Ok(Box::new(ArrayEncoder {
        options: Options::from_props(props)?,
        written: 0,
    }))
}

/// The `skipNullOn` writer property.
pub(crate) fn writer_skip_null(props: &Properties) -> Result<SkipNull> {
    Ok(SkipNull::parse(props.choice("skipNullOn", SKIP_NULL_ON)?))
}

/// Parses a JSON document from a string; used by other formats that embed
/// JSON.
/// One strict JSON document, such as an Avro schema: text after the value
/// is an error.
#[cfg(feature = "avro")]
pub(crate) fn parse_str(text: &str) -> Result<Value> {
    let mut parser = Parser::new(reader::SliceSource::new(text.as_bytes()));
    parser.document()
}
