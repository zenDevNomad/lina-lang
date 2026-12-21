//! XML (`application/xml`).
//!
//! The reader returns an object with a single key for the root element.
//! Element keys carry namespaces and attributes. Child elements keep
//! their document order, including repeated names. The writer also
//! expects a single root element.
//!
//! Reader properties:
//!
//! - `supportDtd` (default `false`): apply the internal DTD subset
//!   for entities and default attributes.
//! - `maxEntityCount` (default `1000000`): the most general entity
//!   expansions in a document, nested ones included; negative means
//!   unlimited.
//! - `maxEntitySize` (default `67108864`, 64 MiB): the most bytes of
//!   replacement text the entity expansions of a document add in all;
//!   negative means unlimited.
//! - `maxAttributeSize` (default `524288`): the longest attribute value,
//!   in UTF-16 units; negative means unlimited.
//! - `nullValueOn` (default `"blank"`): `"blank"` makes blank text null,
//!   `"empty"` only empty text, `"none"` nothing.
//! - `streaming`: on the command line, asks to read the payload record
//!   by record. External entities are never loaded.
//!
//! Writer properties: `writeDeclaration` (default `true`),
//! `doubleQuoteInDeclaration`, `indent` (default `true`), `encoding`
//! (default `UTF-8`), `escapeGT`, `escapeCR`, `defaultNamespace`,
//! `inlineCloseOn` (`"empty"`, the default, writes `<a/>`; any other value
//! `<a></a>`), `onInvalidChar` (`"ignore"` or `"base64"`; anything else
//! fails on characters XML does not allow), `writeNilOnNull`, `skipNullOn`
//! (`"everywhere"` drops null elements and attributes, `"elements"` null
//! elements, `"attributes"` null
//! attributes) and `deferred`, which on the command line asks to write
//! record by record.

mod chars;
mod decode;
pub(crate) mod dtd;
pub(crate) mod reader;
pub(crate) mod writer;

use std::sync::Arc;

use lina_value::{Key, Value};

use crate::encoding::{Charset, encode};
use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};
use crate::streaming::{RecordEncoder, Records};

use reader::{CollectionReader, NullValueOn, ReaderOptions, StreamingCollection};
use writer::{InvalidChar, WriterOptions, XmlWriter};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("supportDtd"),
    PropertySpec::boolean("streaming"),
    PropertySpec::number("maxEntityCount"),
    PropertySpec::number("maxEntitySize"),
    PropertySpec::number("maxAttributeSize"),
    PropertySpec::choice("nullValueOn", NULL_VALUE_ON),
    PropertySpec::string("encoding"),
];

/// The values of the reader's `nullValueOn`.
const NULL_VALUE_ON: &[&str] = &["blank", "empty", "none"];
/// The values of the writer's `skipNullOn`.
const SKIP_NULL_ON: &[&str] = &["elements", "attributes", "everywhere"];
/// The values of `inlineCloseOn`: `empty` writes `<a/>`, `none` `<a></a>`.
const INLINE_CLOSE_ON: &[&str] = &["empty", "none"];
/// The values of `onInvalidChar`; `error` is the default.
const ON_INVALID_CHAR: &[&str] = &["error", "ignore", "base64"];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::boolean("writeDeclaration"),
    PropertySpec::boolean("indent"),
    PropertySpec::boolean("doubleQuoteInDeclaration"),
    PropertySpec::string("encoding"),
    PropertySpec::boolean("escapeGT"),
    PropertySpec::string("defaultNamespace"),
    PropertySpec::choice("inlineCloseOn", INLINE_CLOSE_ON),
    PropertySpec::choice("onInvalidChar", ON_INVALID_CHAR),
    PropertySpec::boolean("writeNilOnNull"),
    PropertySpec::boolean("escapeCR"),
    PropertySpec::choice("skipNullOn", SKIP_NULL_ON),
    PropertySpec::boolean("deferred"),
];

fn reader_options(props: &Properties) -> Result<ReaderOptions> {
    // `streaming` only asks the command line to stream.
    props.bool("streaming")?;
    let defaults = ReaderOptions::default();
    Ok(ReaderOptions {
        support_dtd: props.bool_or("supportDtd", false)?,
        max_entity_count: props
            .int("maxEntityCount")?
            .unwrap_or(defaults.max_entity_count),
        max_entity_size: props
            .int("maxEntitySize")?
            .unwrap_or(defaults.max_entity_size),
        max_attribute_size: props
            .int("maxAttributeSize")?
            .unwrap_or(defaults.max_attribute_size),
        null_value_on: match props.choice("nullValueOn", NULL_VALUE_ON)? {
            None if props.preserve_empty_xml => NullValueOn::Declared,
            None | Some("blank") => NullValueOn::Blank,
            Some("empty") => NullValueOn::Empty,
            Some(_) => NullValueOn::Never,
        },
    })
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let options = reader_options(props)?;
    let progress = props.progress();
    // Checked, then copied once, from the input or its decoding.
    let text = decode::decode_document(bytes, props.string("encoding")?)?;
    progress.check(0)?;
    let text = Arc::new(text.into_owned());
    progress.check(0)?;
    reader::read_document(text, options, &progress)
}

pub(crate) fn records<'a>(
    mut reader: Box<dyn std::io::Read + 'a>,
    props: &Properties,
) -> Result<Records<'a>> {
    let options = reader_options(props)?;
    let mut bytes = Vec::new();
    props
        .progress()
        .read_into(&mut reader, &mut bytes, FormatError::io)?;
    let text = Arc::new(decode::decode_document(&bytes, props.string("encoding")?)?.into_owned());
    let document = reader::read_document(text, options, &props.progress());
    Ok(Records::new(std::iter::once(document)))
}

/// The elements a selector chain `payload.a.b.*c` selects, one at a time:
/// `path` is `["a", "b", "c"]`, the first element with each name is
/// followed above the last level, and every element is yielded as a
/// one-entry object holding its key (with attributes) and value. Nothing
/// when the document has no such elements.
pub(crate) fn records_at<'a>(
    mut reader: Box<dyn std::io::Read + 'a>,
    props: &Properties,
    path: &[String],
) -> Result<Records<'a>> {
    let options = reader_options(props)?;
    // UTF-8 documents are read in pieces; others are decoded whole.
    let progress = props.progress();
    let (mut first, done) = reader::initial_piece(&mut reader, &progress)?;
    if let Some(bom) = decode::streams_as_utf8(&first, props.string("encoding")?) {
        first.drain(..bom);
        return Ok(Records::new(StreamingCollection::new(
            reader,
            first,
            done,
            options,
            path.to_vec(),
            progress,
        )?));
    }
    let mut bytes = first;
    props
        .progress()
        .read_into(&mut reader, &mut bytes, FormatError::io)?;
    let text = Arc::new(decode::decode_document(&bytes, props.string("encoding")?)?.into_owned());
    drop(bytes);
    Ok(Records::new(
        CollectionReader::new(text, options, path.to_vec(), props.progress())?.selecting(),
    ))
}

fn writer_options(props: &Properties) -> Result<WriterOptions> {
    props.bool("deferred")?;
    let skip = props.choice("skipNullOn", SKIP_NULL_ON)?;
    Ok(WriterOptions {
        indent: props.bool_or("indent", true)?,
        write_declaration: props.bool_or("writeDeclaration", true)?,
        double_quote_declaration: props.bool_or("doubleQuoteInDeclaration", false)?,
        charset: match props.string("encoding")? {
            Some(name) => Charset::require(name)?,
            None => Charset::Utf8,
        },
        escape_gt: props.bool_or("escapeGT", false)?,
        escape_cr: props.bool_or("escapeCR", true)?,
        default_namespace: props.string("defaultNamespace")?.map(str::to_owned),
        inline_close_empty: matches!(
            props.choice("inlineCloseOn", INLINE_CLOSE_ON)?,
            None | Some("empty")
        ),
        invalid_char: match props.choice("onInvalidChar", ON_INVALID_CHAR)? {
            Some("ignore") => InvalidChar::Ignore,
            Some("base64") => InvalidChar::Base64,
            _ => InvalidChar::Error,
        },
        write_nil_on_null: props.bool_or("writeNilOnNull", false)?,
        skip_null_attributes: matches!(skip, Some("everywhere" | "attributes")),
        skip_null_elements: matches!(skip, Some("everywhere" | "elements")),
        growth: props.progress(),
    })
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let options = writer_options(props)?;
    let charset = options.charset;
    let mut writer = XmlWriter::new(options);
    writer.document(value)?;
    Ok(match charset {
        Charset::Utf8 => writer.out.into_bytes(),
        other => encode(&writer.out, other)?,
    })
}

/// Writes records as repeated elements inside one root element.
struct ElementEncoder {
    writer: XmlWriter,
    record: Key,
}

impl ElementEncoder {
    fn flush(&mut self, out: &mut String) {
        out.push_str(&self.writer.out);
        self.writer.out.clear();
    }
}

impl RecordEncoder for ElementEncoder {
    fn begin(&mut self, out: &mut String) -> Result<()> {
        self.flush(out);
        Ok(())
    }

    fn record(&mut self, _index: usize, value: &Value, out: &mut String) -> Result<()> {
        let record = self.record.clone();
        self.writer.entry(&record, value, 2)?;
        self.flush(out);
        Ok(())
    }

    fn finish(&mut self, _count: usize, out: &mut String) -> Result<()> {
        self.writer.close();
        self.flush(out);
        Ok(())
    }
}

pub(crate) fn record_encoder(
    props: &Properties,
    root: &str,
    record: &str,
) -> Result<Box<dyn RecordEncoder>> {
    let mut writer = XmlWriter::new(writer_options(props)?);
    writer.declaration();
    writer.open_plain(root)?;
    let record = Key::new(record);
    // Check the record name up front, so that an invalid name fails even
    // without records.
    let mut probe = XmlWriter::new(WriterOptions::default());
    probe.open_plain(&record.name)?;
    Ok(Box::new(ElementEncoder { writer, record }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RecordWriter;

    fn read_str(text: &str, props: &Properties) -> Result<Value> {
        read(text.as_bytes(), props)
    }

    fn json(value: &Value) -> String {
        String::from_utf8(
            crate::write(value, "json", &Properties::new().with("indent", false)).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn reads_the_document_model() {
        let props = Properties::new();
        let value = read_str("<a x='1'><b>1</b><b> 2 </b>t<c/></a>", &props).unwrap();
        assert_eq!(
            json(&value),
            r#"{"a":{"b":"1","b":" 2 ","__text":"t","c":null}}"#
        );
        assert!(read_str("<a>", &props).is_err());
        assert!(read_str("<a/><b/>", &props).is_err());
        assert!(read_str("", &props).is_err());
    }

    #[test]
    fn writes_records_like_the_whole_document() {
        let props = Properties::new();
        let mut out = RecordWriter::xml(&props, "root", "item", Vec::new()).unwrap();
        out.write(&Value::from(1i64)).unwrap();
        out.write(&lina_value::NULL).unwrap();
        let bytes = out.finish().unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "<?xml version='1.0' encoding='UTF-8'?>\n<root>\n  <item>1</item>\n  <item/>\n</root>"
        );
        let empty = RecordWriter::xml(&props, "root", "item", Vec::new()).unwrap();
        assert_eq!(
            String::from_utf8(empty.finish().unwrap()).unwrap(),
            "<?xml version='1.0' encoding='UTF-8'?>\n<root/>"
        );
        let compact = Properties::new().with("indent", false);
        let mut out = RecordWriter::xml(&compact, "root", "item", Vec::new()).unwrap();
        out.write(&Value::from(1i64)).unwrap();
        assert_eq!(
            String::from_utf8(out.finish().unwrap()).unwrap(),
            "<?xml version='1.0' encoding='UTF-8'?>\n<root><item>1</item></root>"
        );
    }

    #[test]
    fn names_entity_problems_clearly() {
        let doc: &[u8] = b"<!DOCTYPE r [<!ENTITY e \"x\">]><r>&e;&e;</r>";
        let error = read(doc, &Properties::new()).unwrap_err();
        assert!(
            error
                .message
                .contains("the entity `&e;` is declared in the DTD, but the DTD is not applied"),
            "{error}"
        );
        let error = read(b"<r>&f;</r>", &Properties::new()).unwrap_err();
        assert!(
            error.message.contains("the entity `&f;` is not declared"),
            "{error}"
        );
        let props = Properties::new()
            .with("supportDtd", true)
            .with("maxEntityCount", 1i64);
        let error = read(doc, &props).unwrap_err();
        assert!(
            error.message.starts_with(
                "the document expands more than 1 entity reference, the limit set by `maxEntityCount`"
            ),
            "{error}"
        );
        let props = props.with("maxEntityCount", 2i64);
        assert_eq!(json(&read(doc, &props).unwrap()), r#"{"r":"xx"}"#);
        // A negative limit is no limit, as for `maxEntitySize`.
        let props = props.with("maxEntityCount", -1i64);
        assert_eq!(json(&read(doc, &props).unwrap()), r#"{"r":"xx"}"#);
    }

    #[test]
    fn bounds_the_text_entity_expansions_add() {
        // Few references to one large entity: the count stays low, the size
        // limit stops the expansion before it grows quadratically.
        let entity = "x".repeat(100_000);
        let doc = format!(
            "<!DOCTYPE r [<!ENTITY a \"{entity}\">]><r a=\"&a;\">{}</r>",
            "&a;".repeat(2_000)
        );
        let props = Properties::new().with("supportDtd", true);
        let error = read_str(&doc, &props).unwrap_err();
        assert!(
            error.message.starts_with(
                "the document's entity expansions add more than 67108864 bytes, the limit set by `maxEntitySize`"
            ),
            "{error}"
        );
        let small = format!(
            "<!DOCTYPE r [<!ENTITY a \"{entity}\">]><r>{}</r>",
            "&a;".repeat(3)
        );
        let value = read_str(&small, &props).unwrap();
        assert_eq!(
            value
                .as_object()
                .unwrap()
                .get("r")
                .unwrap()
                .as_str()
                .unwrap()
                .len(),
            300_000
        );
        // Attribute values, nested entities and parameter entities count too.
        let props = props.with("maxEntitySize", 5i64);
        for doc in [
            "<!DOCTYPE r [<!ENTITY a \"xyz\">]><r a=\"&a;&a;\"/>",
            "<!DOCTYPE r [<!ENTITY a \"xyz\"><!ENTITY b \"&a;&a;\">]><r>&b;</r>",
            "<!DOCTYPE r [<!ENTITY % p \"<!ENTITY a 'x'>\"> %p;]><r/>",
        ] {
            let error = read_str(doc, &props).unwrap_err();
            assert!(
                error.message.contains("more than 5 bytes"),
                "{doc}: {error}"
            );
        }
        // The bound is inclusive; negative means unlimited.
        let exact = Properties::new()
            .with("supportDtd", true)
            .with("maxEntitySize", 300_000i64);
        assert!(read_str(&small, &exact).is_ok());
        let exact = exact.with("maxEntitySize", 299_999i64);
        assert!(read_str(&small, &exact).is_err());
        let exact = exact.with("maxEntitySize", -1i64);
        assert!(read_str(&small, &exact).is_ok());
    }

    #[test]
    fn reads_any_1x_version_as_xml_1_0() {
        let props = Properties::new();
        for version in ["1.0", "1.1", "1.7", "1.10"] {
            let doc = format!("<?xml version='{version}'?><d/>");
            assert!(read_str(&doc, &props).is_ok(), "{version}");
        }
        for version in ["2.0", "1.", "1.x", " 1.0", "1"] {
            let doc = format!("<?xml version='{version}'?><d/>");
            assert!(read_str(&doc, &props).is_err(), "{version}");
        }
        assert!(read_str("<?xml version='1.1'?><d>&#1;</d>", &props).is_err());
    }

    #[test]
    fn checks_encoding_names() {
        let props = Properties::new();
        assert!(read_str("<?xml version='1.0' encoding='utf-8'?><d/>", &props).is_ok());
        for name in [" UTF-8", "UTF-8 ", "8BIT", "", "UTF 8"] {
            let doc = format!("<?xml version='1.0' encoding='{name}'?><d/>");
            let error = read_str(&doc, &props).unwrap_err();
            assert!(error.message.contains("encoding"), "{name}: {error}");
        }
    }

    #[test]
    fn refuses_reserved_namespace_bindings() {
        let props = Properties::new();
        for doc in [
            r#"<d xmlns:p="http://www.w3.org/2000/xmlns/"/>"#,
            r#"<d xmlns="http://www.w3.org/2000/xmlns/"/>"#,
            r#"<d xmlns="http://www.w3.org/XML/1998/namespace"/>"#,
            r#"<d xmlns:p="http://www.w3.org/XML/1998/namespace"/>"#,
        ] {
            assert!(read_str(doc, &props).is_err(), "{doc}");
        }
        assert!(
            read_str(
                r#"<d xmlns:xml="http://www.w3.org/XML/1998/namespace"/>"#,
                &props
            )
            .is_ok()
        );
    }

    #[test]
    fn refuses_colons_in_pi_targets() {
        let props = Properties::new();
        assert!(read_str("<?a:b x?><d/>", &props).is_err());
        assert!(read_str("<d><?a:b?></d>", &props).is_err());
        assert!(read_str("<?a-b x?><d/>", &props).is_ok());
    }

    #[test]
    fn keeps_carriage_returns_from_entity_references() {
        let props = Properties::new().with("supportDtd", true);
        let doc = "<!DOCTYPE d [<!ENTITY e \"x&#13;y\">]><d>&e;|x&#13;y|a\r\nb</d>";
        assert_eq!(
            json(&read_str(doc, &props).unwrap()),
            r#"{"d":"x\ry|x\ry|a\nb"}"#
        );
    }

    #[test]
    fn checks_the_internal_subset_without_applying_it() {
        let ignored = Properties::new();
        let applied = Properties::new().with("supportDtd", true);
        for doc in [
            "<!DOCTYPE d [<!ELEMENT d whatever>]><d/>",
            "<!DOCTYPE d [<!NOTATION n>]><d/>",
            "<!DOCTYPE d [<?a+?>]><d/>",
            r#"<!DOCTYPE d [<!ENTITY % e "x"><!ELEMENT d (%e;)>]><d/>"#,
            r#"<!DOCTYPE d PUBLIC "[" "x"><d/>"#,
        ] {
            assert!(read_str(doc, &ignored).is_err(), "{doc}");
            assert!(read_str(doc, &applied).is_err(), "{doc}");
        }
        let doc = "<!DOCTYPE d [<!ELEMENT d (#PCDATA)><!ATTLIST d a CDATA 'v'>]><d/>";
        assert_eq!(json(&read_str(doc, &ignored).unwrap()), r#"{"d":null}"#);
    }

    #[test]
    fn skipped_elements_still_obey_nil_content_rules() {
        let props = Properties::new();
        let path = ["r".to_owned(), "item".to_owned()];
        for body in [
            "x",
            "<![CDATA[x]]>",
            "<!-- comment -->",
            "<?pi x?>x",
            "<child/>ok",
        ] {
            let input = format!(
                r#"<r xmlns:i="http://www.w3.org/2001/XMLSchema-instance"><skip i:nil="true">{body}</skip><item/></r>"#
            );
            let streamed =
                crate::read_records_at("application/xml", input.as_bytes(), &props, &path)
                    .unwrap()
                    .collect::<Result<Vec<_>>>();
            match read(input.as_bytes(), &props) {
                Ok(_) => assert_eq!(streamed.unwrap().len(), 1),
                Err(error) => assert_eq!(streamed.unwrap_err(), error),
            }
        }
    }

    #[test]
    fn streams_a_complete_record_before_reading_the_next_piece() {
        use std::io::Read;
        struct Pause;
        impl Read for Pause {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("read past the first record"))
            }
        }
        let path = ["r".to_owned(), "p".to_owned()];
        for prefix in [
            "",
            "\u{feff}",
            "<?xml version='1.0'?>",
            "<!DOCTYPE r [<!ENTITY x 'a]>b'>]>",
        ] {
            for item in ["<p>first</p>", "<p/>"] {
                let part = format!("{prefix}<r>{item}");
                let mut records = crate::read_records_at(
                    "application/xml",
                    part.as_bytes().chain(Pause),
                    &Properties::new(),
                    &path,
                )
                .unwrap();
                let first = records.next().unwrap().unwrap();
                let value = first.as_object().unwrap().get("p").unwrap();
                assert_eq!(value.as_str(), (item != "<p/>").then_some("first"));
                assert!(records.next().unwrap().is_err());
            }
        }
    }

    #[test]
    fn streams_collection_elements() {
        let input: &[u8] = b"<r><i>1</i><j>x</j><i><k>2</k></i></r>";
        let path = ["r".to_owned(), "i".to_owned()];
        let records: Vec<Value> =
            crate::read_records_at("application/xml", input, &Properties::new(), &path)
                .unwrap()
                .collect::<Result<_>>()
                .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(json(&records[0]), r#"{"i":"1"}"#);
        assert_eq!(json(&records[1]), r#"{"i":{"k":"2"}}"#);
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    #[test]
    fn reads_1000_nested_elements() {
        let text = format!("{}x{}", "<a>".repeat(1000), "</a>".repeat(1000));
        assert!(read(text.as_bytes(), &Properties::new()).is_ok());
        let deeper = format!("{}x{}", "<a>".repeat(1001), "</a>".repeat(1001));
        assert!(read(deeper.as_bytes(), &Properties::new()).is_err());
    }

    #[test]
    fn writes_1000_nested_elements() {
        let text = format!("{}1{}", "{\"a\":".repeat(1000), "}".repeat(1000));
        let value = crate::read("json", text.as_bytes(), &Properties::new()).unwrap();
        write(&value, &Properties::new()).unwrap();
    }
}
