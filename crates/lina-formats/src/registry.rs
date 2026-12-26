//! The MIME registry: which names select which format.

use crate::props::PropertySpec;

/// A data format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Json,
    Xml,
    Csv,
    Yaml,
    Text,
    Binary,
    UrlEncoded,
    Multipart,
    JavaProperties,
    /// Newline-delimited JSON, a Lina extension.
    Ndjson,
    /// Lina's literal syntax.
    Lina,
    /// Excel workbooks (`xlsx` feature).
    Excel,
    /// Flat files: fixed-width and COBOL copybook records described by a
    /// schema.
    FlatFile,
    /// Avro object container files (`avro` feature).
    Avro,
    /// Protobuf messages (`protobuf` feature).
    Protobuf,
}

impl Format {
    /// Whether the writer produces bytes rather than text, so that
    /// `write` returns a Binary.
    pub fn is_binary(self) -> bool {
        matches!(
            self,
            Format::Binary | Format::Multipart | Format::Excel | Format::Avro | Format::Protobuf
        )
    }
}

/// A format with its names and the properties its reader and writer accept.
#[derive(Debug)]
pub struct FormatInfo {
    pub format: Format,
    /// The canonical MIME type, such as `application/json`.
    pub mime: &'static str,
    /// The short id, as in `output json`.
    pub id: &'static str,
    /// Other MIME types that select this format.
    pub aliases: &'static [&'static str],
    /// A structured-syntax suffix that selects this format, such as `+json`
    /// in `application/hal+json`.
    pub suffix: Option<&'static str>,
    /// Whether any type with the canonical subtype selects this format, so
    /// that `text/json` and even `applicaton/json` are JSON.
    pub any_type: bool,
    /// File extensions conventionally used for this format, for hosts that
    /// map files to MIME types. Lina itself never chooses a format by them.
    pub extensions: &'static [&'static str],
    pub reader_properties: &'static [PropertySpec],
    pub writer_properties: &'static [PropertySpec],
}

static FORMATS: &[FormatInfo] = &[
    FormatInfo {
        format: Format::Json,
        mime: "application/json",
        id: "json",
        aliases: &["text/json"],
        suffix: Some("+json"),
        any_type: true,
        extensions: &["json"],
        reader_properties: crate::json::READER_PROPERTIES,
        writer_properties: crate::json::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Xml,
        mime: "application/xml",
        id: "xml",
        aliases: &["text/xml"],
        suffix: Some("+xml"),
        any_type: true,
        extensions: &["xml"],
        reader_properties: crate::xml::READER_PROPERTIES,
        writer_properties: crate::xml::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Csv,
        mime: "application/csv",
        id: "csv",
        aliases: &["text/csv"],
        suffix: None,
        any_type: true,
        extensions: &["csv"],
        reader_properties: crate::csv::READER_PROPERTIES,
        writer_properties: crate::csv::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Yaml,
        mime: "application/yaml",
        id: "yaml",
        aliases: &["text/yaml", "application/x-yaml", "text/x-yaml"],
        suffix: None,
        any_type: false,
        extensions: &["yaml", "yml"],
        reader_properties: crate::yaml::READER_PROPERTIES,
        writer_properties: crate::yaml::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Text,
        mime: "text/plain",
        id: "text",
        aliases: &[],
        suffix: None,
        any_type: false,
        extensions: &["txt"],
        reader_properties: crate::text::READER_PROPERTIES,
        writer_properties: crate::text::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Binary,
        mime: "application/octet-stream",
        id: "binary",
        aliases: &["application/x-binary"],
        suffix: None,
        any_type: false,
        extensions: &["bin"],
        reader_properties: crate::binary::READER_PROPERTIES,
        writer_properties: crate::binary::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::UrlEncoded,
        mime: "application/x-www-form-urlencoded",
        id: "urlencoded",
        aliases: &[],
        suffix: None,
        any_type: false,
        extensions: &["urlencoded"],
        reader_properties: crate::urlencoded::READER_PROPERTIES,
        writer_properties: crate::urlencoded::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Multipart,
        mime: "multipart/form-data",
        id: "multipart",
        aliases: &[
            "multipart/mixed",
            "multipart/related",
            "multipart/alternative",
        ],
        suffix: None,
        any_type: false,
        extensions: &["multipart"],
        reader_properties: crate::multipart::READER_PROPERTIES,
        writer_properties: crate::multipart::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::JavaProperties,
        mime: "text/x-java-properties",
        id: "properties",
        aliases: &["application/x-java-properties", "text/properties"],
        suffix: None,
        any_type: true,
        extensions: &["properties"],
        reader_properties: crate::javaprops::READER_PROPERTIES,
        writer_properties: crate::javaprops::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Ndjson,
        mime: "application/x-ndjson",
        id: "ndjson",
        aliases: &[
            "application/ndjson",
            "application/jsonl",
            "application/x-jsonlines",
        ],
        suffix: None,
        any_type: false,
        extensions: &["ndjson", "jsonl"],
        reader_properties: crate::ndjson::READER_PROPERTIES,
        writer_properties: crate::ndjson::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::Lina,
        mime: "application/lina",
        id: "lina",
        aliases: &["application/dw"],
        suffix: None,
        any_type: true,
        extensions: &["lina"],
        reader_properties: crate::literal::READER_PROPERTIES,
        writer_properties: crate::literal::WRITER_PROPERTIES,
    },
    #[cfg(feature = "xlsx")]
    FormatInfo {
        format: Format::Excel,
        mime: "application/xlsx",
        id: "excel",
        aliases: &["application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"],
        suffix: None,
        any_type: false,
        extensions: &["xlsx"],
        reader_properties: crate::excel::READER_PROPERTIES,
        writer_properties: crate::excel::WRITER_PROPERTIES,
    },
    FormatInfo {
        format: Format::FlatFile,
        mime: "application/flatfile",
        id: "flatfile",
        aliases: &[],
        suffix: None,
        any_type: false,
        extensions: &[],
        reader_properties: crate::flatfile::READER_PROPERTIES,
        writer_properties: crate::flatfile::WRITER_PROPERTIES,
    },
    #[cfg(feature = "avro")]
    FormatInfo {
        format: Format::Avro,
        mime: "application/avro",
        id: "avro",
        aliases: &["avro/binary", "application/x-avro-binary"],
        suffix: None,
        any_type: false,
        extensions: &["avro"],
        reader_properties: crate::avro::READER_PROPERTIES,
        writer_properties: crate::avro::WRITER_PROPERTIES,
    },
    #[cfg(feature = "protobuf")]
    FormatInfo {
        format: Format::Protobuf,
        mime: "application/protobuf",
        id: "protobuf",
        aliases: &["application/x-protobuf", "application/vnd.google.protobuf"],
        suffix: None,
        any_type: false,
        extensions: &["protobuf"],
        reader_properties: crate::protobuf::READER_PROPERTIES,
        writer_properties: crate::protobuf::WRITER_PROPERTIES,
    },
];

/// All formats.
pub fn formats() -> &'static [FormatInfo] {
    FORMATS
}

/// Finds the format for a MIME type or short id, ignoring case and MIME
/// parameters: `json`, `application/json`, `text/json`,
/// `application/hal+json` and `application/json; charset=UTF-8` all give
/// JSON. `text/csv` is CSV, `application/octet-stream` and `binary` are
/// binary, `multipart/*` is multipart.
pub fn resolve_mime(name_or_id: &str) -> Option<&'static FormatInfo> {
    let base = name_or_id
        .split_once(';')
        .map_or(name_or_id, |(name, _)| name)
        .trim();
    let Some((kind, subtype)) = base.split_once('/') else {
        return FORMATS
            .iter()
            .find(|info| info.id.eq_ignore_ascii_case(base));
    };
    if let Some(info) = FORMATS.iter().find(|info| {
        info.mime.eq_ignore_ascii_case(base)
            || info
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(base))
    }) {
        return Some(info);
    }
    if kind.is_empty() || subtype.is_empty() {
        return None;
    }
    if kind.eq_ignore_ascii_case("multipart") {
        return FORMATS.iter().find(|info| info.format == Format::Multipart);
    }
    let lower = subtype.to_ascii_lowercase();
    let subtype = lower.as_str();
    if let Some(info) = FORMATS.iter().find(|info| {
        info.any_type && info.mime.split_once('/').map(|(_, own)| own) == Some(subtype)
    }) {
        return Some(info);
    }
    FORMATS
        .iter()
        .find(|info| info.suffix.is_some_and(|suffix| subtype.ends_with(suffix)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_names_aliases_and_suffixes() {
        let format = |name| resolve_mime(name).map(|info| info.format);
        assert_eq!(format("json"), Some(Format::Json));
        assert_eq!(format(" JsOn ; charset=utf-8"), Some(Format::Json));
        assert_eq!(format("TEXT/JSON"), Some(Format::Json));
        assert_eq!(format("Foo/HAL+JsOn"), Some(Format::Json));
        assert_eq!(format("MULTIPART/form-data"), Some(Format::Multipart));
        assert_eq!(format("application/JSON"), Some(Format::Json));
        assert_eq!(
            format("application/json; charset=UTF-8"),
            Some(Format::Json)
        );
        assert_eq!(format("application/hal+json"), Some(Format::Json));
        assert_eq!(format("application/soap+xml"), Some(Format::Xml));
        assert_eq!(format("text/csv"), Some(Format::Csv));
        assert_eq!(format("csv"), Some(Format::Csv));
        assert_eq!(format("binary"), Some(Format::Binary));
        assert_eq!(format("application/octet-stream"), Some(Format::Binary));
        assert_eq!(format("multipart/mixed"), Some(Format::Multipart));
        assert_eq!(
            format("text/x-java-properties"),
            Some(Format::JavaProperties)
        );
        assert_eq!(format("lina"), Some(Format::Lina));
        assert_eq!(format("application/lina"), Some(Format::Lina));
        assert_eq!(format("application/dw"), Some(Format::Lina));
        assert_eq!(format("APPLICATION/DW"), Some(Format::Lina));
        assert_eq!(format("applicaton/json"), Some(Format::Json));
        assert_eq!(format("foo/csv"), Some(Format::Csv));
        assert_eq!(format("foo/yaml"), None);
        assert_eq!(format("text/html"), None);
        assert_eq!(format("yml"), None);
    }
}
