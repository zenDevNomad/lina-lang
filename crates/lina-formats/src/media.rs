//! Media type parameters common to readers, writers and multipart parts.

use std::borrow::Cow;
use std::io::Read;

use crate::encoding::{Charset, Utf8Reader};
use crate::{FormatError, FormatInfo, Properties, Result};

/// A media type split into its lowercase bare type and its parameters
/// (names as written, values without quotes).
pub(crate) struct MediaType {
    pub(crate) mime: String,
    pub(crate) params: Vec<(String, String)>,
}

pub(crate) fn parse_media_type(value: &str) -> MediaType {
    let mut pieces = split_params(value).into_iter();
    let mime = pieces
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let params = pieces
        .filter_map(|piece| {
            let (name, value) = piece.split_once('=')?;
            Some((name.trim().to_owned(), unquote(value)))
        })
        .collect();
    MediaType { mime, params }
}

/// Splits a header value at the `;` that are not inside double quotes.
pub(crate) fn split_params(value: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            // A quoted pair: the next character is taken as it is.
            '\\' if quoted => {
                current.push(ch);
                current.extend(chars.next());
            }
            ';' if !quoted => pieces.push(std::mem::take(&mut current)),
            ch => current.push(ch),
        }
    }
    pieces.push(current);
    pieces
}

/// A parameter value: the text of a quoted string (RFC 2045, with `\`
/// quoting the next character), or a token as it is.
pub(crate) fn unquote(value: &str) -> String {
    let value = value.trim();
    let Some(inner) = value.strip_prefix('"') else {
        return value.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.extend(chars.next()),
            '"' => break,
            ch => out.push(ch),
        }
    }
    out
}

/// An explicit encoding property takes precedence over a MIME parameter.
/// The charset describes text, never the container of a binary format.
pub(crate) fn charset(mime: &str, info: &FormatInfo, props: &Properties) -> Option<String> {
    if !mime.contains(';') || info.format.is_binary() || props.get("encoding").is_some() {
        return None;
    }
    parse_media_type(mime)
        .params
        .into_iter()
        .find_map(|(name, value)| name.eq_ignore_ascii_case("charset").then_some(value))
}

pub(crate) fn writer<'a>(
    mime: &str,
    info: &FormatInfo,
    props: &'a Properties,
) -> Result<Cow<'a, Properties>> {
    props.validate(info.writer_properties, "writer", info.mime)?;
    if let Some(name) = charset(mime, info, props) {
        if info
            .writer_properties
            .iter()
            .any(|spec| spec.name == "encoding")
        {
            return Ok(Cow::Owned(props.clone().with("encoding", name)));
        }
        if Charset::require(&name)? != Charset::Utf8 {
            return Err(FormatError::new(format!(
                "{} output requires UTF-8",
                info.mime
            )));
        }
    }
    Ok(Cow::Borrowed(props))
}

/// Formats with their own encoding option decode the original bytes.
/// For a UTF-8 reader, transcode the stream before the parser sees it.
pub(crate) struct Reader<'p> {
    pub props: Cow<'p, Properties>,
    pub decode: Option<Charset>,
}

impl<'p> Reader<'p> {
    pub fn new(mime: &str, info: &FormatInfo, props: &'p Properties) -> Result<Self> {
        props.validate(info.reader_properties, "reader", info.mime)?;
        let mut settings = Self {
            props: Cow::Borrowed(props),
            decode: None,
        };
        if let Some(name) = charset(mime, info, props) {
            if info
                .reader_properties
                .iter()
                .any(|spec| spec.name == "encoding")
            {
                settings.props.to_mut().push("encoding", name);
            } else {
                let charset = Charset::require(&name)?;
                if charset != Charset::Utf8 {
                    settings.decode = Some(charset);
                }
            }
        }
        Ok(settings)
    }

    pub fn stream<'a>(&self, reader: impl Read + 'a) -> Box<dyn Read + 'a> {
        match self.decode {
            Some(charset) => Box::new(Utf8Reader::strict(reader, charset)),
            None => Box::new(reader),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Properties, RecordWriter, Result, read, read_input_from, read_records, read_records_at,
        read_text, write, write_to, writes_binary,
    };
    use lina_value::Value;

    #[test]
    fn charset_applies_to_bytes_and_never_redecodes_a_string() {
        let props = Properties::new();
        let mime = r#"text/plain; name="a;b"; CHARSET="ISO-8859-1""#;
        let text = Value::from("é");
        assert_eq!(write(&text, mime, &props).unwrap(), b"\xe9");
        assert!(writes_binary(mime, &props).unwrap());
        assert!(!writes_binary("application/json; charset=US-ASCII", &props).unwrap());
        assert_eq!(read(mime, b"\xe9", &props).unwrap(), text);
        assert_eq!(read_text(mime, "é", &props).unwrap(), text);
        let explicit = props.clone().with("encoding", "UTF-8");
        assert_eq!(write(&text, mime, &explicit).unwrap(), "é".as_bytes());
        assert!(!writes_binary(mime, &explicit).unwrap());
        assert_eq!(read(mime, "é".as_bytes(), &explicit).unwrap(), text);
        assert!(read("text/plain; charset=bad", b"", &props).is_err());
        assert!(read_text("text/plain; charset=bad", "", &props).is_err());
        assert!(write(&text, "text/plain; charset=bad", &props).is_err());
        assert!(write(&text, "text/plain; charset=us-ascii", &props).is_err());
        assert_eq!(
            read("application/octet-stream; charset=bad", b"\xe9", &props).unwrap(),
            Value::binary(vec![0xe9])
        );
    }

    #[test]
    fn whole_and_streamed_codecs_apply_the_same_charset() {
        let props = Properties::new();
        let value = read("json", r#"[{"name":"Zoë"}]"#.as_bytes(), &props).unwrap();
        for mime in ["application/json", "application/x-ndjson", "text/csv"] {
            for charset in ["ISO-8859-1", "UTF-16", "UTF-16LE", "UTF-32BE"] {
                let mime = format!("{mime}; charset={charset}");
                let bytes = write(&value, &mime, &props).unwrap();
                let mut sink = Vec::new();
                write_to(&value, &mime, &props, &mut sink).unwrap();
                assert_eq!(bytes, sink, "{mime}");
                let mut writer = RecordWriter::new(&mime, &props, Vec::new()).unwrap();
                writer.write(&value.as_array().unwrap()[0]).unwrap();
                assert_eq!(bytes, writer.finish().unwrap(), "{mime}");
                assert_eq!(read(&mime, &bytes, &props).unwrap(), value, "{mime}");
                let records = read_records(&mime, bytes.as_slice(), &props)
                    .unwrap()
                    .collect::<Result<Vec<_>>>()
                    .unwrap();
                assert_eq!(Value::array(records), value, "{mime}");
                if mime.starts_with("application/json") {
                    let streamed = read_input_from(&mime, &mut bytes.as_slice(), &props)
                        .unwrap()
                        .unwrap();
                    assert_eq!(streamed, value, "{mime}");
                }
            }
        }
        let mime = "application/json; charset=ISO-8859-1";
        let bytes = b"{\"rows\":[{\"name\":\"Zo\xeb\"}]}";
        let records = read_records_at(mime, bytes.as_slice(), &props, &["rows".to_owned()])
            .unwrap()
            .collect::<Result<Vec<_>>>()
            .unwrap();
        assert_eq!(Value::array(records), value);
    }

    #[test]
    fn xml_uses_bom_then_transport_then_declaration() {
        let props = Properties::new();
        let xml = "application/xml; charset=ISO-8859-1";
        let value = read("xml", "<r><v>é</v></r>".as_bytes(), &props).unwrap();
        let declared = b"<?xml version='1.0' encoding='UTF-8'?><r><v>\xe9</v></r>";
        assert_eq!(read(xml, declared, &props).unwrap(), value);
        let marked = b"\xef\xbb\xbf<r><v>\xc3\xa9</v></r>";
        assert_eq!(read(xml, marked, &props).unwrap(), value);
        let items = read_records_at(
            xml,
            declared.as_slice(),
            &props,
            &["r".to_owned(), "v".to_owned()],
        )
        .unwrap()
        .collect::<Result<Vec<_>>>()
        .unwrap();
        assert_eq!(
            items,
            vec![read("xml", "<v>é</v>".as_bytes(), &props).unwrap()]
        );
    }
}
