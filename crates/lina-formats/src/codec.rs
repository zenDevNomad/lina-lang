//! The codec interface: one data format's reader and writer, and record
//! sources and sinks for streaming.
//!
//! Every format implements [`Codec`]; [`crate::read`], [`crate::write`],
//! [`crate::write_to`] and the streaming functions dispatch through
//! [`codec`]. A [`RecordSource`] yields the records of a streamed input
//! one at a time, a [`RecordSink`] writes an output array record by
//! record. A host that streams through the facade or the C ABI uses
//! them without knowing the format.

use std::io::{Read, Write};

use lina_value::Value;

use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::registry::{Format, FormatInfo};
use crate::streaming::{RecordWriter, Records};

/// A data format: reads bytes into a value and writes a value as bytes.
/// The properties have been validated against the format's reader or
/// writer properties before a method is called.
pub trait Codec: Send + Sync {
    /// The format's entry in the registry: MIME types, properties.
    fn info(&self) -> &'static FormatInfo;

    /// Reads a whole document.
    fn read(&self, bytes: &[u8], props: &Properties) -> Result<Value>;

    /// Writes a whole value.
    fn write(&self, value: &Value, props: &Properties) -> Result<Vec<u8>>;

    /// Writes a value to `out`. Formats that can write as they go
    /// override this; the default writes the whole text first.
    fn write_to(&self, value: &Value, props: &Properties, out: &mut dyn Write) -> Result<()> {
        let bytes = self.write(value, props)?;
        out.write_all(&bytes)
            .map_err(|error| FormatError::new(format!("cannot write the output: {error}")))
    }

    /// The records of a document read incrementally, for formats whose
    /// documents are collections of records. The default reads none.
    fn records<'a>(
        &self,
        _reader: Box<dyn Read + 'a>,
        _props: &Properties,
    ) -> Result<Box<dyn RecordSource + 'a>> {
        Err(FormatError::new(format!(
            "reading records one at a time is not supported for {}",
            crate::format_name(self.info().mime)
        )))
    }

    /// A sink that writes an array of records one at a time, giving the
    /// bytes [`Codec::write`] gives for the whole array. The default
    /// writes none.
    fn record_sink<'a>(
        &self,
        _out: Box<dyn Write + 'a>,
        _props: &Properties,
    ) -> Result<Box<dyn RecordSink + 'a>> {
        Err(FormatError::new(format!(
            "writing records one at a time is not supported for {}",
            crate::format_name(self.info().mime)
        )))
    }
}

/// The records of a streamed input, in order; iteration stops after the
/// first error.
pub trait RecordSource: Iterator<Item = Result<Value>> {}

impl<T: Iterator<Item = Result<Value>>> RecordSource for T {}

/// Writes an array of records one at a time.
pub trait RecordSink {
    /// Writes the next record.
    fn write(&mut self, record: &Value) -> Result<()>;

    /// How many records were written.
    fn count(&self) -> usize;

    /// Ends the array and flushes the output.
    fn finish(self: Box<Self>) -> Result<()>;
}

impl<W: Write> RecordSink for RecordWriter<W> {
    fn write(&mut self, record: &Value) -> Result<()> {
        RecordWriter::write(self, record)
    }

    fn count(&self) -> usize {
        RecordWriter::count(self)
    }

    fn finish(self: Box<Self>) -> Result<()> {
        RecordWriter::finish(*self).map(|_| ())
    }
}

/// The codec of a format, or an error naming the build feature it needs.
pub fn codec(format: Format) -> Result<&'static dyn Codec> {
    if !builtin_enabled(format) {
        return Err(crate::disabled(format));
    }
    BUILTIN
        .iter()
        .find(|codec| codec.info.format == format)
        .map(|codec| codec as &dyn Codec)
        .ok_or_else(|| crate::disabled(format))
}

/// The codec of the format a MIME type or format id names.
pub fn codec_for(mime: &str) -> Result<&'static dyn Codec> {
    codec(crate::require_mime(mime)?.format)
}

/// Whether the build has the format: Excel, Avro and Protobuf are
/// features.
fn builtin_enabled(format: Format) -> bool {
    let optional = [
        (Format::Excel, cfg!(feature = "xlsx")),
        (Format::Avro, cfg!(feature = "avro")),
        (Format::Protobuf, cfg!(feature = "protobuf")),
    ];
    optional
        .iter()
        .all(|(optional, built)| *optional != format || *built)
}

/// A format of this crate.
struct BuiltinCodec {
    info: &'static FormatInfo,
}

static BUILTIN: std::sync::LazyLock<Vec<BuiltinCodec>> = std::sync::LazyLock::new(|| {
    crate::formats()
        .iter()
        .map(|info| BuiltinCodec { info })
        .collect()
});

impl Codec for BuiltinCodec {
    fn info(&self) -> &'static FormatInfo {
        self.info
    }

    fn read(&self, bytes: &[u8], props: &Properties) -> Result<Value> {
        use crate::*;
        match self.info.format {
            Format::Json => json::read(bytes, props),
            Format::Xml => xml::read(bytes, props),
            Format::Csv => csv::read(bytes, props),
            Format::Yaml => yaml::read(bytes, props),
            Format::Text => text::read(bytes, props),
            Format::Binary => binary::read(bytes, props),
            Format::UrlEncoded => urlencoded::read(bytes, props),
            Format::Multipart => multipart::read(bytes, props),
            Format::JavaProperties => javaprops::read(bytes, props),
            Format::Ndjson => ndjson::read(bytes, props),
            Format::Lina => literal::read(bytes, props),
            Format::FlatFile => flatfile::read(bytes, props),
            #[cfg(feature = "xlsx")]
            Format::Excel => excel::read(bytes, props),
            #[cfg(feature = "avro")]
            Format::Avro => avro::read(bytes, props),
            #[cfg(feature = "protobuf")]
            Format::Protobuf => protobuf::read(bytes, props),
            #[allow(unreachable_patterns)]
            other => Err(disabled(other)),
        }
    }

    fn write(&self, value: &Value, props: &Properties) -> Result<Vec<u8>> {
        use crate::*;
        match self.info.format {
            Format::Json => json::write(value, props),
            Format::Xml => xml::write(value, props),
            Format::Csv => csv::write(value, props),
            Format::Yaml => yaml::write(value, props),
            Format::Text => text::write(value, props),
            Format::Binary => binary::write(value, props),
            Format::UrlEncoded => urlencoded::write(value, props),
            Format::Multipart => multipart::write_with_mime(value, props, self.info.mime),
            Format::JavaProperties => javaprops::write(value, props),
            Format::Ndjson => ndjson::write(value, props),
            Format::Lina => literal::write(value, props),
            Format::FlatFile => flatfile::write(value, props),
            #[cfg(feature = "xlsx")]
            Format::Excel => excel::write(value, props),
            #[cfg(feature = "avro")]
            Format::Avro => avro::write(value, props),
            #[cfg(feature = "protobuf")]
            Format::Protobuf => protobuf::write(value, props),
            #[allow(unreachable_patterns)]
            other => Err(disabled(other)),
        }
    }

    fn write_to(&self, value: &Value, props: &Properties, out: &mut dyn Write) -> Result<()> {
        if self.info.format == Format::Json {
            return crate::json::write_to(value, props, out);
        }
        let bytes = self.write(value, props)?;
        out.write_all(&bytes)
            .map_err(|error| FormatError::new(format!("cannot write the output: {error}")))
    }

    fn records<'a>(
        &self,
        reader: Box<dyn Read + 'a>,
        props: &Properties,
    ) -> Result<Box<dyn RecordSource + 'a>> {
        let records: Records<'a> = match self.info.format {
            Format::Json => crate::json::records(reader, props)?,
            Format::Ndjson => crate::ndjson::records(reader, props)?,
            Format::Csv => crate::csv::records(reader, props)?,
            Format::Xml => crate::xml::records(reader, props)?,
            Format::FlatFile => crate::flatfile::records(reader, props)?,
            #[cfg(feature = "avro")]
            Format::Avro => crate::avro::records(reader, props)?,
            _ => {
                return Err(FormatError::new(format!(
                    "reading records one at a time is not supported for {}",
                    crate::format_name(self.info.mime)
                )));
            }
        };
        Ok(Box::new(records))
    }

    fn record_sink<'a>(
        &self,
        out: Box<dyn Write + 'a>,
        props: &Properties,
    ) -> Result<Box<dyn RecordSink + 'a>> {
        Ok(Box::new(RecordWriter::new(self.info.mime, props, out)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs_read_write_and_stream() {
        let json = codec_for("application/json").unwrap();
        assert_eq!(json.info().format, Format::Json);
        let value = json
            .read(br#"[{"a": 1}, {"a": 2}]"#, &Properties::new())
            .unwrap();
        let csv = codec_for("csv").unwrap();
        assert_eq!(csv.write(&value, &Properties::new()).unwrap(), b"a\n1\n2\n");

        let records: Vec<Value> = json
            .records(Box::new(&br#"[1, 2, 3]"#[..]), &Properties::new())
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(records.len(), 3);

        let mut out = Vec::new();
        let mut sink = csv
            .record_sink(Box::new(&mut out), &Properties::new())
            .unwrap();
        for record in [r#"{"a": 1}"#, r#"{"a": 2}"#] {
            sink.write(&json.read(record.as_bytes(), &Properties::new()).unwrap())
                .unwrap();
        }
        assert_eq!(sink.count(), 2);
        sink.finish().unwrap();
        assert_eq!(out, b"a\n1\n2\n");

        // Formats without streaming say so.
        assert!(
            codec_for("yaml")
                .unwrap()
                .records(Box::new(&b""[..]), &Properties::new())
                .is_err()
        );
    }
}
