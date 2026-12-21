//! Record streaming: reading the items of a top-level collection one at a
//! time, and writing a top-level array record by record, so neither side
//! has to hold the whole document in memory.

use std::io::{Read, Write};

use lina_value::{FieldRef, Key, Value};

use crate::encoding::{Charset, StreamEncoder};
use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::registry::Format;

/// The records of a streamed input, in order. Iteration stops after the
/// first error.
pub struct Records<'a> {
    inner: RecordSource<'a>,
    failed: bool,
}

type JsonRecords<'a> = crate::json::RecordIter<crate::json::ReadSource<Box<dyn Read + 'a>>>;

enum RecordSource<'a> {
    General(Box<dyn Iterator<Item = Result<Value>> + 'a>),
    Json(Box<JsonRecords<'a>>),
}

impl<'a> Records<'a> {
    pub(crate) fn new(inner: impl Iterator<Item = Result<Value>> + 'a) -> Records<'a> {
        Records {
            inner: RecordSource::General(Box::new(inner)),
            failed: false,
        }
    }

    pub(crate) fn json(inner: JsonRecords<'a>) -> Self {
        Self {
            inner: RecordSource::Json(Box::new(inner)),
            failed: false,
        }
    }

    /// A JSON array is a single document. Its closing delimiters and
    /// trailing input need validation even after a fold has its answer.
    #[doc(hidden)]
    pub fn is_json_document(&self) -> bool {
        matches!(self.inner, RecordSource::Json(_))
    }

    /// Check for a complete first object without constructing it. If
    /// present, it can still be consumed by either project() or next().
    #[doc(hidden)]
    pub fn first_buffered(&mut self) -> Result<bool> {
        match &mut self.inner {
            RecordSource::Json(records) if !self.failed => {
                let ready = records.first_buffered();
                self.failed = ready.is_err();
                ready
            }
            _ => Ok(false),
        }
    }

    /// Validate and consume an unobserved record already in the buffer.
    /// If this returns false, the record must still be read with `next`.
    #[doc(hidden)]
    pub fn discard_buffered(&mut self) -> bool {
        match &mut self.inner {
            RecordSource::Json(records) if !self.failed => records.discard_buffered(),
            _ => false,
        }
    }

    /// Try a whole record without copying its input fields. If the reader
    /// or the consumer declines, the next call to `next` reads that record
    /// in full. No consumer may retain a reference to the reader's buffer.
    #[doc(hidden)]
    pub fn project<T>(
        &mut self,
        consume: impl FnOnce(&[lina_value::FieldRef<'_>]) -> Option<T>,
    ) -> Option<T> {
        match &mut self.inner {
            RecordSource::Json(records) if !self.failed => records.project(consume),
            _ => None,
        }
    }
}

impl Iterator for Records<'_> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        if self.failed {
            return None;
        }
        let item = match &mut self.inner {
            RecordSource::Json(iter) => iter.next(),
            RecordSource::General(iter) => iter.next(),
        };
        if matches!(item, Some(Err(_))) {
            self.failed = true;
        }
        item
    }
}

/// Reads the records of a document incrementally: the items of a top-level
/// JSON array, NDJSON lines, CSV rows, or the elements an XML reader's
/// `collectionPath` selects. A JSON document that is not an array yields
/// itself as the only record.
pub fn read_records<'a>(
    mime: &str,
    reader: impl Read + 'a,
    props: &Properties,
) -> Result<Records<'a>> {
    let info = crate::require_mime(mime)?;
    let settings = crate::media::Reader::new(mime, info, props)?;
    let records = crate::codec(info.format)?.records(settings.stream(reader), &settings.props)?;
    Ok(Records::new(records))
}

/// Reads the items selectors such as `payload.items` (JSON) or
/// `payload.root.*item` (XML) select, incrementally. `path` holds the
/// names: for JSON the items of the array at that path of objects, for XML
/// the elements at that path, each as a one-entry object with its key; for
/// CSV and NDJSON, whose documents are arrays, `path` must be empty. When
/// the document has nothing at the path (a missing name, a value of
/// another type), the records end without an item, and the caller should
/// read the document as a whole instead.
pub fn read_records_at<'a>(
    mime: &str,
    reader: impl Read + 'a,
    props: &Properties,
    path: &[String],
) -> Result<Records<'a>> {
    let info = crate::require_mime(mime)?;
    let settings = crate::media::Reader::new(mime, info, props)?;
    let reader = settings.stream(reader);
    let props = &settings.props;
    match info.format {
        Format::Json => crate::json::records_at(reader, props, path),
        Format::Xml if !path.is_empty() => crate::xml::records_at(reader, props, path),
        Format::Ndjson if path.is_empty() => crate::ndjson::records(reader, props),
        Format::Csv if path.is_empty() => crate::csv::records(reader, props),
        Format::FlatFile if path.is_empty() => crate::flatfile::records(reader, props),
        #[cfg(feature = "avro")]
        Format::Avro if path.is_empty() => crate::avro::records(reader, props),
        _ => Err(FormatError::new(format!(
            "reading records at a path is not supported for {}",
            crate::format_name(info.mime)
        ))),
    }
}

/// Whether [`read_records_at`] can read `mime` at a path of `depth` names,
/// the last selecting all elements with its name (`multi`).
pub fn streams_at(mime: &str, depth: usize, multi: bool) -> bool {
    let Some(info) = crate::resolve_mime(mime) else {
        return false;
    };
    match info.format {
        Format::Json => !multi,
        Format::Xml => depth > 0 && multi,
        Format::Ndjson | Format::Csv | Format::FlatFile | Format::Avro => depth == 0,
        _ => false,
    }
}

/// Turns records into text for a [`RecordWriter`].
pub(crate) trait RecordEncoder {
    /// Text that comes before the first record; called once.
    fn begin(&mut self, out: &mut String) -> Result<()>;
    /// Text for one record; `index` counts from 0.
    fn record(&mut self, index: usize, value: &Value, out: &mut String) -> Result<()>;
    /// Encoders may write a borrowed flat object directly.
    fn fields(
        &mut self,
        index: usize,
        fields: &[(&Key, FieldRef<'_>)],
        out: &mut String,
    ) -> Result<()> {
        self.record(index, &FieldRef::object(fields), out)
    }
    /// Text after the last record; `count` is the number of records.
    fn finish(&mut self, count: usize, out: &mut String) -> Result<()>;
    /// Whether characters the output charset lacks may be written as
    /// `\uXXXX` escapes (JSON and NDJSON) instead of failing.
    fn escapes_unencodable(&self) -> bool {
        false
    }
}

/// Writes a top-level array one record at a time. The bytes are exactly
/// what [`crate::write`] produces for the whole array: a JSON array, NDJSON
/// lines, CSV rows (columns from the first record), or XML records inside a
/// root element.
pub struct RecordWriter<W: Write> {
    out: W,
    encoder: Box<dyn RecordEncoder>,
    charset: StreamEncoder,
    text: String,
    bytes: Vec<u8>,
    count: usize,
    started: bool,
}

impl<W: Write> std::fmt::Debug for RecordWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordWriter")
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl<W: Write> RecordWriter<W> {
    /// A writer for `application/json`, `application/x-ndjson` or
    /// `application/csv` output with writer properties `props`.
    pub fn new(mime: &str, props: &Properties, out: W) -> Result<RecordWriter<W>> {
        let info = crate::require_mime(mime)?;
        let props = &*crate::media::writer(mime, info, props)?;
        let encoder: Box<dyn RecordEncoder> = match info.format {
            Format::Json => crate::json::record_encoder(props)?,
            Format::Ndjson => crate::ndjson::record_encoder(props)?,
            Format::Csv => crate::csv::record_encoder(props)?,
            _ => {
                return Err(FormatError::new(format!(
                    "writing records one at a time is not supported for {}; use `RecordWriter::xml` for XML",
                    crate::format_name(info.mime)
                )));
            }
        };
        RecordWriter::with_encoder(encoder, props, out)
    }

    /// A writer for XML output: the records become repeated `record`
    /// elements inside a single `root` element, exactly as writing
    /// `{root: {record: r1, record: r2, …}}` would.
    pub fn xml(props: &Properties, root: &str, record: &str, out: W) -> Result<RecordWriter<W>> {
        let info = crate::require_mime("application/xml")?;
        props.validate(info.writer_properties, "writer", info.mime)?;
        let encoder = crate::xml::record_encoder(props, root, record)?;
        RecordWriter::with_encoder(encoder, props, out)
    }

    fn with_encoder(
        encoder: Box<dyn RecordEncoder>,
        props: &Properties,
        out: W,
    ) -> Result<RecordWriter<W>> {
        let charset = match props.string("encoding")? {
            Some(name) => Charset::require(name)?,
            None => Charset::Utf8,
        };
        Ok(RecordWriter {
            out,
            encoder,
            charset: StreamEncoder::new(charset),
            text: String::new(),
            bytes: Vec::new(),
            count: 0,
            started: false,
        })
    }

    fn start(&mut self) -> Result<()> {
        if !self.started {
            self.started = true;
            self.encoder.begin(&mut self.text)?;
        }
        Ok(())
    }

    fn flush_text(&mut self) -> Result<()> {
        if self.text.is_empty() {
            return Ok(());
        }
        let bytes = if self.charset.charset() == Charset::Utf8 {
            self.text.as_bytes()
        } else {
            self.bytes.clear();
            let text = if self.encoder.escapes_unencodable() {
                crate::encoding::escape_unencodable(&self.text, self.charset.charset())
            } else {
                std::borrow::Cow::Borrowed(self.text.as_str())
            };
            self.charset.encode(&text, &mut self.bytes)?;
            &self.bytes
        };
        let result = self.out.write_all(bytes);
        self.text.clear();
        result.map_err(|error| FormatError::io(&error))
    }

    /// Writes one record.
    pub fn write(&mut self, value: &Value) -> Result<()> {
        self.append(|encoder, index, text| encoder.record(index, value, text))
    }

    #[doc(hidden)]
    pub fn write_fields(&mut self, fields: &[(&Key, FieldRef<'_>)]) -> Result<()> {
        self.append(|encoder, index, text| encoder.fields(index, fields, text))
    }

    fn append(
        &mut self,
        encode: impl FnOnce(&mut dyn RecordEncoder, usize, &mut String) -> Result<()>,
    ) -> Result<()> {
        self.start()?;
        let index = self.count;
        encode(&mut *self.encoder, index, &mut self.text)
            .map_err(|error| error.under(|| crate::index_segment(index)))?;
        self.count += 1;
        self.flush_text()
    }

    /// Number of records written so far.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Ends the document and returns the underlying writer.
    pub fn finish(mut self) -> Result<W> {
        self.start()?;
        self.encoder.finish(self.count, &mut self.text)?;
        self.flush_text()?;
        self.out.flush().map_err(|error| FormatError::io(&error))?;
        Ok(self.out)
    }
}
