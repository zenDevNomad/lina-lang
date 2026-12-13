//! Newline-delimited JSON (`application/x-ndjson`): one JSON value per
//! line.
//!
//! The reader gives an array with one item per non-blank line; each line is
//! read with the JSON reader's rules. The writer writes each item of an
//! array as compact JSON (as `output application/json indent=false` writes
//! it) followed by `\n`; any other value is written as a single line.
//!
//! Reader property: `streaming`. Writer properties: `encoding`,
//! `skipNullOn` (with `arrays` or `everywhere`, null records are skipped
//! too) and `deferred`. `streaming` and `deferred` never change the value
//! or the bytes; on the command line they ask for streaming.

use std::io::{BufRead, BufReader, Read};

use lina_value::Value;

use crate::encoding::{Charset, encode, escape_unencodable};
use crate::error::{FormatError, Location, Result};
use crate::json::{self, Options, Writer};
use crate::props::{Properties, PropertySpec};
use crate::streaming::{RecordEncoder, Records};
use crate::watch::Progress;

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[PropertySpec::boolean("streaming")];
pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("encoding"),
    PropertySpec::choice("skipNullOn", crate::json::SKIP_NULL_ON),
    PropertySpec::boolean("deferred"),
];

fn line_error(error: FormatError, line: u64) -> FormatError {
    let column = match error.location {
        Some(Location::Text { column, .. }) => column,
        _ => 1,
    };
    FormatError {
        location: Some(Location::Text { line, column }),
        ..error
    }
}

fn parse_line(documents: &mut json::Documents, line: &[u8], number: u64) -> Result<Option<Value>> {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if is_blank(line) {
        return Ok(None);
    }
    documents
        .parse(line)
        .map(Some)
        .map_err(|error| line_error(error, number))
}

/// Whether a line of UTF-8 has only whitespace.
fn is_blank(line: &[u8]) -> bool {
    match line.iter().position(|byte| !byte.is_ascii_whitespace()) {
        None => true,
        Some(first) if line[first].is_ascii() => false,
        // Whitespace outside ASCII, perhaps.
        Some(_) => std::str::from_utf8(line).is_ok_and(|line| line.trim().is_empty()),
    }
}

/// Checks that a line is UTF-8, calling the watch as a long line is
/// checked; malformed UTF-8 is an error on line `number`.
fn check_line(bytes: &[u8], number: u64, progress: &Progress, offset: usize) -> Result<()> {
    progress.check_utf8(bytes, offset)?.map_err(|valid| {
        let column = String::from_utf8_lossy(&bytes[..valid]).chars().count() as u64 + 1;
        FormatError::new("the line is not valid UTF-8").with_location(Location::Text {
            line: number,
            column,
        })
    })
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut items = Vec::new();
    let progress = props.progress();
    let mut documents = json::Documents::watched(props.progress());
    let mut start = 0;
    let mut number = 0;
    let read = (|| {
        while start <= bytes.len() {
            progress.check(start)?;
            number += 1;
            let end = progress
                .search(&bytes[start..], start, |bytes| memchr::memchr(b'\n', bytes))?
                .map_or(bytes.len(), |end| start + end);
            let line = &bytes[start..end];
            check_line(line, number, &progress, start)?;
            if let Some(value) = parse_line(&mut documents, line, number)? {
                items.push(value);
            }
            start = end + 1;
        }
        Ok(())
    })();
    match read {
        Ok(()) => Ok(Value::array(items)),
        // A stopped run's lines go to the dropping thread at once.
        Err(error) => {
            lina_value::drop_later(items);
            Err(error)
        }
    }
}

/// Reads a line into `buffer`, its `\n` included, calling the watch as a
/// long line is read. Gives the bytes read.
fn read_line(lines: &mut impl BufRead, buffer: &mut Vec<u8>, progress: &Progress) -> Result<usize> {
    loop {
        let available = lines.fill_buf().map_err(|error| FormatError::io(&error))?;
        if available.is_empty() {
            return Ok(buffer.len());
        }
        if let Some(end) = memchr::memchr(b'\n', available) {
            buffer.extend_from_slice(&available[..=end]);
            lines.consume(end + 1);
            return Ok(buffer.len());
        }
        let read = available.len();
        buffer.extend_from_slice(available);
        lines.consume(read);
        progress.check(buffer.len())?;
    }
}

fn options(props: &Properties) -> Result<Options> {
    let mut options = Options::compact();
    options.skip_null = json::writer_skip_null(props)?;
    options.growth = props.progress();
    Ok(options)
}

fn charset(props: &Properties) -> Result<Charset> {
    match props.string("encoding")? {
        Some(name) => Charset::require(name),
        None => Ok(Charset::Utf8),
    }
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let charset = charset(props)?;
    let mut encoder = LineEncoder {
        options: options(props)?,
    };
    let mut text = String::new();
    match value.items() {
        Some(items) => {
            for (index, item) in items.iter().enumerate() {
                encoder.options.growth.check(text.len())?;
                encoder.record(index, &item, &mut text)?;
            }
        }
        None => encoder.record(0, value, &mut text)?,
    }
    encode(&escape_unencodable(&text, charset), charset)
}

pub(crate) fn records<'a>(reader: Box<dyn Read + 'a>, props: &Properties) -> Result<Records<'a>> {
    let mut lines = BufReader::new(reader);
    let mut number = 0u64;
    let mut buffer = Vec::new();
    let progress = props.progress();
    let mut documents = json::Documents::watched(props.progress());
    Ok(Records::new(std::iter::from_fn(move || {
        loop {
            buffer.clear();
            match read_line(&mut lines, &mut buffer, &progress) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(error) => return Some(Err(error)),
            }
            number += 1;
            let mut bytes = buffer.strip_suffix(b"\n").unwrap_or(&buffer);
            if number == 1 {
                bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
            }
            if let Err(error) = check_line(bytes, number, &progress, 0) {
                return Some(Err(error));
            }
            match parse_line(&mut documents, bytes, number) {
                Ok(Some(value)) => return Some(Ok(value)),
                Ok(None) => {}
                Err(error) => return Some(Err(error)),
            }
        }
    })))
}

struct LineEncoder {
    options: Options,
}

impl RecordEncoder for LineEncoder {
    fn begin(&mut self, _out: &mut String) -> Result<()> {
        Ok(())
    }

    fn escapes_unencodable(&self) -> bool {
        true
    }

    fn record(&mut self, _index: usize, value: &Value, out: &mut String) -> Result<()> {
        if self.options.skip_null.arrays && value.is_null() {
            return Ok(());
        }
        let mut writer = Writer::new(&self.options);
        writer.value(value, 0)?;
        out.push_str(&writer.out);
        out.push('\n');
        Ok(())
    }

    fn finish(&mut self, _count: usize, _out: &mut String) -> Result<()> {
        Ok(())
    }
}

pub(crate) fn record_encoder(props: &Properties) -> Result<Box<dyn RecordEncoder>> {
    charset(props)?;
    Ok(Box::new(LineEncoder {
        options: options(props)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_lines() {
        let value = read(b"{\"a\":1}\n\n[1,2]\r\n", &Properties::new()).unwrap();
        assert_eq!(value.as_array().unwrap().len(), 2);
        let bytes = write(&value, &Properties::new()).unwrap();
        assert_eq!(bytes, b"{\"a\":1}\n[1,2]\n");
        let error = read(b"1\n[1,,]\n", &Properties::new()).unwrap_err();
        assert!(matches!(
            error.location,
            Some(Location::Text { line: 2, .. })
        ));
    }

    #[test]
    fn rejects_malformed_utf8_and_escapes_what_the_charset_lacks() {
        let error = read(b"\"a\"\n\"caf\xe9\"\n", &Properties::new()).unwrap_err();
        assert!(error.message.contains("not valid UTF-8"), "{error}");
        assert!(matches!(
            error.location,
            Some(Location::Text { line: 2, column: 5 })
        ));
        let mut records = records(
            Box::new(&b"\xEF\xBB\xBF1\n\"\xff\"\n"[..]),
            &Properties::new(),
        )
        .unwrap();
        assert!(records.next().unwrap().is_ok());
        assert!(records.next().unwrap().is_err());
        let value = Value::array(vec![Value::from("\u{e9}\u{20ac}")]);
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        assert_eq!(write(&value, &latin1).unwrap(), b"\"\xe9\\u20ac\"\n");
    }
}
