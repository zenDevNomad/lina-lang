//! `lina::Runtime::dataFormatsDescriptor()`: the formats of `lina-formats`
//! described as data: each format's id, media types, extensions and
//! reader and writer properties.

use lina_formats::{FormatInfo, PropertyKind, PropertySpec};
use lina_value::{ObjectBuilder, Value};

/// One `{name, binary, defaultEncoding, extensions, defaultMimeType,
/// acceptedMimeTypes, readerProperties, writerProperties}` per format.
/// Property defaults are not recorded in the registry and show as null.
pub(crate) fn descriptors() -> Vec<Value> {
    lina_formats::formats().iter().map(descriptor).collect()
}

fn descriptor(info: &FormatInfo) -> Value {
    let binary = info.format.is_binary();
    let mut accepted: Vec<String> = Vec::new();
    match info.mime.split_once('/') {
        Some((_, subtype)) if info.any_type => accepted.push(format!("*/{subtype}")),
        _ => accepted.push(info.mime.to_owned()),
    }
    for alias in info.aliases {
        if !accepted.iter().any(|known| known_matches(known, alias)) {
            accepted.push((*alias).to_owned());
        }
    }
    if let Some(suffix) = info.suffix {
        accepted.push(format!("*/*{suffix}"));
    }
    let mut object = ObjectBuilder::new();
    object.push("name", Value::string(info.id));
    object.push("binary", Value::Bool(binary));
    object.push("defaultEncoding", Value::string("UTF-8"));
    object.push(
        "extensions",
        Value::array(
            info.extensions
                .iter()
                .map(|extension| Value::string(format!(".{extension}")))
                .collect(),
        ),
    );
    object.push("defaultMimeType", Value::string(info.mime));
    object.push(
        "acceptedMimeTypes",
        Value::array(accepted.into_iter().map(Value::string).collect()),
    );
    object.push("readerProperties", properties(info.reader_properties));
    object.push("writerProperties", properties(info.writer_properties));
    Value::object(object.build())
}

/// Whether the accepted pattern `known` (`*/json` or a MIME type) already
/// covers `alias`.
fn known_matches(known: &str, alias: &str) -> bool {
    match known.strip_prefix("*/") {
        Some(subtype) => alias.split_once('/').is_some_and(|(_, own)| own == subtype),
        None => known == alias,
    }
}

fn properties(specs: &[PropertySpec]) -> Value {
    Value::array(
        specs
            .iter()
            .map(|spec| {
                let mut object = ObjectBuilder::new();
                object.push("name", Value::string(spec.name));
                object.push("optional", Value::Bool(true));
                object.push("defaultValue", Value::Null);
                object.push("description", Value::string(""));
                let possible = match spec.kind {
                    PropertyKind::Boolean => vec![Value::Bool(true), Value::Bool(false)],
                    _ => spec
                        .values
                        .iter()
                        .map(|value| Value::string(*value))
                        .collect(),
                };
                object.push("possibleValues", Value::array(possible));
                Value::object(object.build())
            })
            .collect(),
    )
}

/// Where the values of an input in the format `mime` come from, for input
/// contracts: formats that have only text give Strings for every scalar,
/// which a declared type reads as its scalar types; formats with typed
/// values must hold the declared types. Multipart messages are text, and
/// each part's content has the source of its own format. Flat files are
/// text: the fields their schema types are already typed, and the rest
/// are text.
pub(crate) fn input_source(mime: &str) -> lina_runtime::contract::Source {
    use lina_formats::Format;
    use lina_runtime::contract::Source;
    match lina_formats::resolve_mime(mime).map(|info| info.format) {
        Some(
            Format::Csv
            | Format::Xml
            | Format::Text
            | Format::UrlEncoded
            | Format::Multipart
            | Format::JavaProperties
            | Format::FlatFile,
        ) => Source::Text,
        _ => Source::Typed,
    }
}

/// What the reader of `mime` gives, when the format has only text, and
/// the format's name, for the check of declared input types.
pub(crate) fn input_shape(mime: &str) -> Option<(lina_runtime::contract::Shape, &'static str)> {
    use lina_formats::Format;
    use lina_runtime::contract::Shape;
    match lina_formats::resolve_mime(mime)?.format {
        Format::Csv => Some((Shape::Table, "CSV")),
        Format::Xml => Some((Shape::Markup, "XML")),
        Format::JavaProperties => Some((Shape::Pairs, "Java properties")),
        Format::UrlEncoded => Some((Shape::Pairs, "a URL-encoded form")),
        Format::Text => Some((Shape::Text, "plain text")),
        _ => None,
    }
}

/// The problem with an `input` or `output` directive's format or
/// properties, checked when the script is compiled. Hosts give the
/// outputs `application/java` and `application/vnd.lina.value` as native
/// values, so those are left to the host.
pub(crate) fn directive_check(
    output: bool,
    mime: &str,
    properties: &[(String, Value)],
) -> Option<String> {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    if output
        && ["application/java", "application/vnd.lina.value"]
            .iter()
            .any(|native| base.eq_ignore_ascii_case(native))
    {
        return None;
    }
    lina_formats::check_directive(mime, &crate::io::properties(properties), output)
        .err()
        .map(|error| error.to_string())
}
