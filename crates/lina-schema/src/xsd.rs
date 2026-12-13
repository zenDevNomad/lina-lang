//! XSD to JSON Schema, which [`crate::json`] then reads as a type.
//!
//! The root element becomes an object with one field. Child elements are
//! fields (`maxOccurs > 1` makes an array), attributes are `@name` fields
//! and simple content is a `#text` field. Named types become `$defs`
//! entries referred to with `$ref`, so recursive types stay finite.

use roxmltree::Node;
use serde_json::{Map, Value as JsonValue, json};

use crate::{Result, SchemaError};

/// Simple types nest in each other through `restriction base`; deeper than
/// this is a cycle.
const MAX_SIMPLE_DEPTH: usize = 32;

pub(crate) fn to_json_schema(
    text: &str,
    root_name: Option<&str>,
    shown: &str,
    limits: crate::Limits,
) -> Result<JsonValue> {
    let document = roxmltree::Document::parse(text)
        .map_err(|error| SchemaError::new(format!("invalid XSD {shown}: {error}")))?;
    let schema = document.root_element();
    if local_name(&schema) != "schema" {
        return Err(SchemaError::new(format!(
            "expected a schema at the root of the XSD {shown}"
        )));
    }
    // Apply the schema bounds before descending into anonymous XML types,
    // including declarations the selected element does not reference.
    for (index, node) in schema.descendants().filter(Node::is_element).enumerate() {
        if index >= limits.max_nodes
            || node
                .ancestors()
                .nth(limits.max_depth.saturating_add(2))
                .is_some()
        {
            return Err(SchemaError::new(format!(
                "the XSD {shown} exceeds the schema size or depth limit"
            )));
        }
    }
    let element = schema
        .children()
        .find(|node| {
            node.is_element()
                && local_name(node) == "element"
                && root_name.is_none_or(|name| node.attribute("name") == Some(name))
        })
        .ok_or_else(|| SchemaError::new(format!("no matching root element in the XSD {shown}")))?;
    let name = element.attribute("name").ok_or_else(|| {
        SchemaError::new(format!("the root element of the XSD {shown} has no name"))
    })?;
    let mut definitions = Map::new();
    for child in schema.children().filter(Node::is_element) {
        let Some(type_name) = child.attribute("name") else {
            continue;
        };
        match local_name(&child).as_str() {
            "complexType" => {
                definitions.insert(type_name.to_owned(), complex_type(child, schema)?);
            }
            "simpleType" => {
                definitions.insert(type_name.to_owned(), simple_type(child, schema, 0)?);
            }
            _ => {}
        }
    }
    let root = element_schema(element, schema)?;
    let mut document = object_schema(vec![(name.to_owned(), root, false)]);
    if let JsonValue::Object(object) = &mut document {
        object.insert("$defs".to_owned(), JsonValue::Object(definitions));
    }
    Ok(document)
}

fn element_schema(node: Node<'_, '_>, schema: Node<'_, '_>) -> Result<JsonValue> {
    if let Some(type_name) = node.attribute("type") {
        return occurs(named_type(type_name, schema)?, node);
    }
    for child in node.children().filter(Node::is_element) {
        match local_name(&child).as_str() {
            "complexType" => return occurs(complex_type(child, schema)?, node),
            "simpleType" => return occurs(simple_type(child, schema, 0)?, node),
            _ => {}
        }
    }
    occurs(json!({}), node)
}

/// A type by name: a builtin, or a `$ref` to a declared type.
fn named_type(type_name: &str, schema: Node<'_, '_>) -> Result<JsonValue> {
    let local = type_name.rsplit(':').next().unwrap_or(type_name);
    if let Some(builtin) = builtin(local) {
        return Ok(builtin);
    }
    let declared = schema.children().any(|child| {
        child.is_element()
            && child.attribute("name") == Some(local)
            && matches!(local_name(&child).as_str(), "complexType" | "simpleType")
    });
    if declared {
        Ok(json!({ "$ref": format!("#/$defs/{local}") }))
    } else {
        Err(SchemaError::new(format!("unknown XSD type `{type_name}`")))
    }
}

fn complex_type(node: Node<'_, '_>, schema: Node<'_, '_>) -> Result<JsonValue> {
    let mut fields = Vec::new();
    let mut choices = Vec::new();
    for child in node.children().filter(Node::is_element) {
        match local_name(&child).as_str() {
            "sequence" | "all" | "choice" => {
                let choice = local_name(&child) == "choice";
                if ["minOccurs", "maxOccurs"]
                    .iter()
                    .any(|key| child.attribute(*key).is_some_and(|v| v != "1"))
                {
                    return Err(SchemaError::new(
                        "occurrence bounds on an XSD group are not supported",
                    ));
                }
                let mut alternatives = Vec::new();
                for element in child.children().filter(Node::is_element) {
                    match local_name(&element).as_str() {
                        "annotation" => continue,
                        "element" => {}
                        other => return Err(unsupported(other)),
                    }
                    let name = element
                        .attribute("name")
                        .ok_or_else(|| SchemaError::new("a child XSD element needs a name"))?
                        .to_owned();
                    let optional = element.attribute("minOccurs") == Some("0");
                    if choice {
                        if optional {
                            return Err(SchemaError::new(
                                "optional alternatives in an XSD choice are not supported",
                            ));
                        }
                        alternatives.push(json!({"required": [&name]}));
                    }
                    fields.push((name, element_schema(element, schema)?, choice || optional));
                }
                if choice {
                    choices.push(json!({ "oneOf": alternatives }));
                }
            }
            "attribute" => fields.push(attribute(child, schema)?),
            "simpleContent" => {
                for extension in child.children().filter(Node::is_element) {
                    match local_name(&extension).as_str() {
                        "annotation" => continue,
                        "extension" => {}
                        other => return Err(unsupported(other)),
                    }
                    let base = extension.attribute("base").unwrap_or("xs:string");
                    fields.push(("#text".to_owned(), named_type(base, schema)?, false));
                    for attr in extension
                        .children()
                        .filter(|node| node.is_element() && local_name(node) == "attribute")
                    {
                        fields.push(attribute(attr, schema)?);
                    }
                }
            }
            "annotation" => {}
            other => return Err(unsupported(other)),
        }
    }
    let mut result = object_schema(fields);
    if !choices.is_empty() {
        result["allOf"] = JsonValue::Array(choices);
    }
    Ok(result)
}

fn unsupported(name: &str) -> SchemaError {
    SchemaError::new(format!("the XSD construct `{name}` is not supported"))
}

fn attribute(node: Node<'_, '_>, schema: Node<'_, '_>) -> Result<(String, JsonValue, bool)> {
    let name = node
        .attribute("name")
        .ok_or_else(|| SchemaError::new("an XSD attribute needs a name"))?;
    let ty = if let Some(type_name) = node.attribute("type") {
        named_type(type_name, schema)?
    } else if let Some(simple) = node
        .children()
        .find(|child| child.is_element() && local_name(child) == "simpleType")
    {
        simple_type(simple, schema, 0)?
    } else {
        json!({ "type": "string" })
    };
    let (ty, optional) = match node.attribute("use") {
        None | Some("optional") => (ty, true),
        Some("required") => (ty, false),
        Some("prohibited") => (JsonValue::Bool(false), true),
        Some(other) => {
            return Err(SchemaError::new(format!(
                "invalid XSD attribute use `{other}`"
            )));
        }
    };
    Ok((format!("@{name}"), ty, optional))
}

fn simple_type(node: Node<'_, '_>, schema: Node<'_, '_>, depth: usize) -> Result<JsonValue> {
    if depth > MAX_SIMPLE_DEPTH {
        return Err(SchemaError::new(
            "the XSD simple types refer to each other in a cycle",
        ));
    }
    for child in node.children().filter(Node::is_element) {
        if local_name(&child) == "restriction" {
            let base = child.attribute("base").unwrap_or("xs:string");
            let local = base.rsplit(':').next().unwrap_or(base);
            let base = match builtin(local) {
                Some(builtin) => builtin,
                None => match schema.children().find(|candidate| {
                    candidate.is_element()
                        && local_name(candidate) == "simpleType"
                        && candidate.attribute("name") == Some(local)
                }) {
                    Some(declared) => simple_type(declared, schema, depth + 1)?,
                    None => return Err(SchemaError::new(format!("unknown XSD type `{base}`"))),
                },
            };
            return facets(base, child);
        } else if local_name(&child) != "annotation" {
            return Err(unsupported(&local_name(&child)));
        }
    }
    Ok(json!({ "type": "string" }))
}

fn facets(mut base: JsonValue, restriction: Node<'_, '_>) -> Result<JsonValue> {
    let Some(ty) = base.get("type").and_then(JsonValue::as_str) else {
        return Err(SchemaError::new(
            "a restricted XSD type needs a scalar base type",
        ));
    };
    let numeric = matches!(ty, "number" | "integer");
    // Each restriction narrows its base. An inherited bound must survive
    // even when a derived type supplies a looser bound of the same kind.
    let mut object = Map::new();
    object.insert("type".to_owned(), json!(ty));
    let mut values = Vec::new();
    let mut patterns = Vec::new();
    for facet in restriction.children().filter(Node::is_element) {
        let kind = local_name(&facet);
        if kind == "annotation" {
            continue;
        }
        let invalid = || SchemaError::new(format!("invalid XSD facet `{kind}`"));
        let raw = facet.attribute("value").ok_or_else(invalid)?;
        let number = || {
            raw.trim()
                .parse::<serde_json::Number>()
                .ok()
                .map(JsonValue::Number)
        };
        let count = || raw.trim().parse::<u64>().ok().map(JsonValue::from);
        let (key, value) = match kind.as_str() {
            "enumeration" => {
                let value = match object.get("type").and_then(JsonValue::as_str) {
                    Some("boolean") => match raw {
                        "true" | "1" => Some(JsonValue::Bool(true)),
                        "false" | "0" => Some(JsonValue::Bool(false)),
                        _ => None,
                    },
                    _ if numeric => number(),
                    _ => Some(JsonValue::String(raw.to_owned())),
                };
                values.push(value.ok_or_else(invalid)?);
                continue;
            }
            "minLength" => ("minLength", count()),
            "maxLength" => ("maxLength", count()),
            "length" => {
                if let Some(value) = count() {
                    object.insert("minLength".to_owned(), value);
                }
                ("maxLength", count())
            }
            "pattern" => {
                patterns.push(json!({"pattern":raw}));
                continue;
            }
            "minInclusive" => ("minimum", number()),
            "maxInclusive" => ("maximum", number()),
            "minExclusive" => ("exclusiveMinimum", number()),
            "maxExclusive" => ("exclusiveMaximum", number()),
            _ => return Err(unsupported(&kind)),
        };
        if object
            .insert(key.to_owned(), value.ok_or_else(invalid)?)
            .is_some()
        {
            return Err(SchemaError::new(format!("duplicate XSD facet `{kind}`")));
        }
    }
    if !values.is_empty() {
        object.insert("enum".to_owned(), JsonValue::Array(values));
    }
    if !patterns.is_empty() {
        object.insert("anyOf".to_owned(), JsonValue::Array(patterns));
    }
    if base.get("allOf").is_none() {
        base["allOf"] = json!([]);
    }
    if let Some(parts) = base["allOf"].as_array_mut() {
        parts.push(JsonValue::Object(object));
    }
    Ok(base)
}

/// `maxOccurs` above one makes an array of the element.
fn occurs(mut schema: JsonValue, node: Node<'_, '_>) -> Result<JsonValue> {
    let count = |key| {
        let raw = node.attribute(key).unwrap_or("1");
        raw.parse::<u64>()
            .map_err(|_| SchemaError::new(format!("invalid XSD `{key}` value `{raw}`")))
    };
    let min = count("minOccurs")?;
    let max = if node.attribute("maxOccurs") == Some("unbounded") {
        None
    } else {
        Some(count("maxOccurs")?)
    };
    if max.is_some_and(|max| max < min) {
        return Err(SchemaError::new("XSD `maxOccurs` is less than `minOccurs`"));
    }
    if matches!(node.attribute("nillable"), Some("true" | "1")) {
        schema["nullable"] = json!(true);
    }
    match max {
        Some(0) => Ok(JsonValue::Bool(false)),
        Some(1) => Ok(schema),
        _ => {
            let mut array = json!({ "type":"array", "items": schema, "minItems": min });
            if let Some(n) = max {
                array["maxItems"] = json!(n);
            }
            Ok(array)
        }
    }
}

fn object_schema(fields: Vec<(String, JsonValue, bool)>) -> JsonValue {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, schema, optional) in fields {
        if !optional {
            required.push(JsonValue::String(name.clone()));
        }
        properties.insert(name, schema);
    }
    let mut object = Map::new();
    object.insert("type".to_owned(), json!("object"));
    object.insert("properties".to_owned(), JsonValue::Object(properties));
    if !required.is_empty() {
        object.insert("required".to_owned(), JsonValue::Array(required));
    }
    JsonValue::Object(object)
}

fn builtin(local: &str) -> Option<JsonValue> {
    Some(match local {
        "boolean" => json!({ "type": "boolean" }),
        "integer" => json!({ "type": "integer" }),
        "byte" => json!({ "type": "integer", "minimum": i8::MIN, "maximum": i8::MAX }),
        "short" => json!({ "type": "integer", "minimum": i16::MIN, "maximum": i16::MAX }),
        "int" => json!({ "type": "integer", "minimum": i32::MIN, "maximum": i32::MAX }),
        "long" => json!({ "type": "integer", "minimum": i64::MIN, "maximum": i64::MAX }),
        "unsignedByte" => json!({ "type": "integer", "minimum": 0, "maximum": u8::MAX }),
        "unsignedShort" => json!({ "type": "integer", "minimum": 0, "maximum": u16::MAX }),
        "unsignedInt" => json!({ "type": "integer", "minimum": 0, "maximum": u32::MAX }),
        "unsignedLong" => json!({ "type": "integer", "minimum": 0, "maximum": u64::MAX }),
        "positiveInteger" => json!({ "type": "integer", "minimum": 1 }),
        "nonNegativeInteger" => json!({ "type": "integer", "minimum": 0 }),
        "negativeInteger" => json!({ "type": "integer", "maximum": -1 }),
        "nonPositiveInteger" => json!({ "type": "integer", "maximum": 0 }),
        "decimal" | "double" | "float" => json!({ "type": "number" }),
        "string" | "token" | "normalizedString" | "anyURI" | "ID" | "IDREF" | "NCName" | "Name"
        | "language" | "date" | "dateTime" | "time" | "duration" => {
            json!({ "type": "string" })
        }
        "anyType" | "anySimpleType" => json!({}),
        _ => return None,
    })
}

fn local_name(node: &Node<'_, '_>) -> String {
    node.tag_name().name().to_owned()
}
