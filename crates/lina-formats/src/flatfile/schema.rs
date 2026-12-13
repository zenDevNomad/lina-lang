//! Flat file schemas: the record layouts a flat file is read and written
//! with, loaded from a YAML schema document or a COBOL copybook.
//!
//! See the module documentation of [`super`] for the schema language.

use lina_value::{Object, Value};

use crate::error::{FormatError, Result};
use crate::props::Properties;

/// The deepest nesting of groups and structure groups.
pub(crate) const MAX_SCHEMA_DEPTH: usize = 32;
/// The most elements a schema may declare.
pub(crate) const MAX_ELEMENTS: usize = 100_000;
/// The longest record a schema may describe, in bytes or characters.
pub(crate) const MAX_RECORD_LENGTH: usize = 16 * 1024 * 1024;
/// The most occurrences an element may repeat.
pub(crate) const MAX_COUNT: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    FixedWidth,
    FlatFile,
    Copybook,
}

#[derive(Debug)]
pub(crate) struct Schema {
    pub form: Form,
    /// The length of the tag that starts every record and selects its
    /// segment; 0 when records carry no tag.
    pub tag_length: usize,
    pub segments: Vec<Segment>,
    pub structures: Vec<Structure>,
}

#[derive(Debug)]
pub(crate) struct Segment {
    pub id: String,
    pub tag: Option<String>,
    pub elements: Vec<Element>,
}

#[derive(Debug)]
pub(crate) struct Element {
    /// `None` for filler, which takes space but is never read or written.
    pub name: Option<String>,
    /// The key of the value in a record object, shared by all records.
    pub key: lina_value::Key,
    /// The most occurrences.
    pub count: usize,
    /// Whether the element reads as an array of its occurrences.
    pub repeated: bool,
    /// The earlier numeric field whose value is the actual count
    /// (COBOL `OCCURS … DEPENDING ON`).
    pub depends_on: Option<String>,
    /// Mandatory (`usage: M`); checked with `checkRequired`.
    pub required: bool,
    pub kind: ElementKind,
}

#[derive(Debug)]
pub(crate) enum ElementKind {
    Field(Field),
    Group(Vec<Element>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldType {
    String,
    Integer,
    Decimal,
    Boolean,
    Date,
    DateTime,
    LocalDateTime,
    Time,
    LocalTime,
    /// A big-endian two's complement integer (COBOL `COMP`).
    Binary,
    /// Packed decimal (COBOL `COMP-3`).
    Packed,
    /// Zoned decimal with the sign in the last digit (COBOL signed
    /// `DISPLAY`).
    Zoned,
    /// Raw bytes, read as a Binary.
    Bytes,
}

impl FieldType {
    fn parse(text: &str) -> Option<FieldType> {
        Some(match text.to_ascii_lowercase().as_str() {
            "string" | "text" | "alphanumeric" => FieldType::String,
            "integer" | "int" | "long" => FieldType::Integer,
            "decimal" | "number" => FieldType::Decimal,
            "boolean" => FieldType::Boolean,
            "date" => FieldType::Date,
            "datetime" => FieldType::DateTime,
            "localdatetime" => FieldType::LocalDateTime,
            "time" => FieldType::Time,
            "localtime" => FieldType::LocalTime,
            "binary" | "comp" | "comp-4" | "comp-5" => FieldType::Binary,
            "packed" | "comp-3" => FieldType::Packed,
            "zoned" => FieldType::Zoned,
            "bytes" => FieldType::Bytes,
            _ => return None,
        })
    }

    /// Whether the field holds bytes rather than text.
    pub fn is_binary(self) -> bool {
        matches!(
            self,
            FieldType::Binary | FieldType::Packed | FieldType::Bytes
        )
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            FieldType::Integer
                | FieldType::Decimal
                | FieldType::Binary
                | FieldType::Packed
                | FieldType::Zoned
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Justify {
    Left,
    Right,
    /// Neither padded nor trimmed: the value must fill the field.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    /// No sign; a negative value cannot be written.
    Unsigned,
    /// `-` before the digits of a negative value, nothing for others.
    NegativeOnly,
    /// `+` or `-` before the digits.
    Always,
    /// `+` or `-` in the first position of the field.
    Leading,
    /// `+` or `-` in the last position of the field.
    Trailing,
    /// The sign combined with the last digit (overpunch).
    Overpunch,
}

#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub ty: FieldType,
    /// Bytes for binary fields and in byte mode, characters otherwise.
    pub length: usize,
    pub justify: Justify,
    /// The padding character; `None` pads with nothing (`fill: NONE`).
    pub fill: Option<char>,
    pub sign: Sign,
    /// Implied decimal places.
    pub implicit: u32,
    pub pattern: Option<String>,
    pub true_value: String,
    pub false_value: String,
    /// For `Binary` and `Packed`: whether the value carries a sign.
    pub signed: bool,
    /// The value read for a missing field and written for an absent one.
    pub default: Option<Value>,
}

#[derive(Debug)]
pub(crate) struct Structure {
    pub id: String,
    pub items: Vec<Item>,
}

#[derive(Debug)]
pub(crate) struct Item {
    pub key: String,
    pub min: usize,
    /// `None` when unbounded (`count: '>1'`).
    pub max: Option<usize>,
    pub repeated: bool,
    pub kind: ItemKind,
}

#[derive(Debug)]
pub(crate) enum ItemKind {
    Segment(usize),
    Group(Vec<Item>),
}

impl Element {
    /// The length of one occurrence.
    pub fn unit_length(&self) -> usize {
        match &self.kind {
            ElementKind::Field(field) => field.length,
            ElementKind::Group(elements) => elements.iter().map(Element::length).sum(),
        }
    }

    /// The length of all occurrences.
    pub fn length(&self) -> usize {
        self.unit_length().saturating_mul(self.count)
    }
}

impl Segment {
    /// The length of a full record of this segment, tag excluded.
    pub fn length(&self) -> usize {
        self.elements.iter().map(Element::length).sum()
    }
}

impl Schema {
    pub fn has_binary(&self) -> bool {
        fn any(elements: &[Element]) -> bool {
            elements.iter().any(|element| match &element.kind {
                ElementKind::Field(field) => field.ty.is_binary(),
                ElementKind::Group(children) => any(children),
            })
        }
        self.segments.iter().any(|segment| any(&segment.elements))
    }

    pub fn segment_index(&self, id: &str) -> Option<usize> {
        self.segments.iter().position(|segment| segment.id == id)
    }
}

fn schema_error(message: impl Into<String>) -> FormatError {
    FormatError::new(format!("invalid flat file schema: {}", message.into()))
}

/// Loads the schema the `schemaPath` property names.
pub(crate) fn load(props: &Properties) -> Result<Schema> {
    let bytes = props.load_resource("schemaPath")?;
    let name = props
        .string("schemaPath")?
        .unwrap_or_default()
        .to_ascii_lowercase();
    parse(&bytes, &name)
}

/// Parses a schema document; `name` is its path, whose extension tells a
/// COBOL copybook (`.cpy`, `.cbl`, `.cob`) from a YAML schema.
pub(crate) fn parse(bytes: &[u8], name: &str) -> Result<Schema> {
    let copybook = [".cpy", ".cbl", ".cob", ".copybook"]
        .iter()
        .any(|extension| name.ends_with(extension));
    if copybook {
        return super::copybook::parse(bytes);
    }
    let document = crate::yaml::read(bytes, &Properties::new())
        .map_err(|error| schema_error(format!("not a YAML document: {error}")))?;
    match document.plain() {
        Value::Object(object) => from_document(object),
        _ => super::copybook::parse(bytes),
    }
}

struct Builder {
    elements: usize,
    /// The numeric single values declared so far in the segment, which
    /// `dependsOn` may name.
    numeric: Vec<String>,
}

fn text(value: &Value) -> Option<String> {
    match value.plain() {
        Value::String(text) => Some(text.to_string()),
        Value::Number(number) => Some(number.to_canonical_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn string_key(object: &Object, key: &str) -> Result<Option<String>> {
    match object.get(key) {
        None => Ok(None),
        Some(value) if value.is_null() => Ok(None),
        Some(value) => text(value)
            .map(Some)
            .ok_or_else(|| schema_error(format!("`{key}` must be text"))),
    }
}

fn usize_key(object: &Object, key: &str) -> Result<Option<usize>> {
    match object.get(key).map(Value::plain) {
        None | Some(Value::Null) => Ok(None),
        // A value too large for a `usize` (on a 32-bit target) is
        // `usize::MAX`, more than any record holds, as on a 64-bit target.
        Some(Value::Number(number)) => number
            .to_i64()
            .filter(|value| *value >= 0)
            .map(|value| Some(usize::try_from(value).unwrap_or(usize::MAX)))
            .ok_or_else(|| schema_error(format!("`{key}` must be a non-negative integer"))),
        Some(Value::String(text)) => text
            .trim()
            .parse::<u64>()
            .map(|value| Some(usize::try_from(value).unwrap_or(usize::MAX)))
            .map_err(|_| schema_error(format!("`{key}` must be a non-negative integer"))),
        Some(_) => Err(schema_error(format!("`{key}` must be a number"))),
    }
}

fn bool_key(object: &Object, key: &str) -> Result<Option<bool>> {
    match object.get(key).map(Value::plain) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(text)) => match text.to_ascii_lowercase().as_str() {
            "true" | "yes" => Ok(Some(true)),
            "false" | "no" => Ok(Some(false)),
            _ => Err(schema_error(format!("`{key}` must be `true` or `false`"))),
        },
        Some(_) => Err(schema_error(format!("`{key}` must be `true` or `false`"))),
    }
}

fn list<'a>(object: &'a Object, key: &str) -> Result<Option<Vec<&'a Object>>> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return Err(schema_error(format!("`{key}` must be a list")));
    };
    items
        .iter()
        .map(|item| {
            item.as_object()
                .ok_or_else(|| schema_error(format!("the items of `{key}` must be maps")))
        })
        .collect::<Result<Vec<_>>>()
        .map(Some)
}

fn from_document(document: &Object) -> Result<Schema> {
    let form = match string_key(document, "form")?.map(|form| form.to_ascii_uppercase()) {
        None => Form::FlatFile,
        Some(form) => match form.as_str() {
            "FIXEDWIDTH" | "FIXED-WIDTH" | "FIXED_WIDTH" => Form::FixedWidth,
            "FLATFILE" | "FLAT-FILE" | "FLAT_FILE" => Form::FlatFile,
            "COPYBOOK" => Form::Copybook,
            other => return Err(schema_error(format!("unknown form `{other}`"))),
        },
    };
    let mut builder = Builder {
        elements: 0,
        numeric: Vec::new(),
    };
    let tag_length = match document.get("tag").map(Value::plain) {
        None | Some(Value::Null) => 0,
        Some(Value::Object(tag)) => {
            if usize_key(tag, "start")?.unwrap_or(0) != 0 {
                return Err(schema_error("a tag must start at position 0"));
            }
            usize_key(tag, "length")?.ok_or_else(|| schema_error("`tag` needs a `length`"))?
        }
        Some(Value::Number(_)) => usize_key(document, "tag")?.unwrap_or(0),
        Some(_) => return Err(schema_error("`tag` must be a map with a `length`")),
    };
    let mut segments = Vec::new();
    if let Some(values) = list(document, "values")? {
        let id = string_key(document, "id")?
            .or(string_key(document, "name")?)
            .unwrap_or_else(|| "record".to_owned());
        let elements = elements(&values, &mut builder, 0)?;
        segments.push(Segment {
            id,
            tag: string_key(document, "tagValue")?,
            elements,
        });
    }
    for segment in list(document, "segments")?.unwrap_or_default() {
        let id = string_key(segment, "id")?
            .or(string_key(segment, "name")?)
            .ok_or_else(|| schema_error("every segment needs an `id`"))?;
        let values = list(segment, "values")?.unwrap_or_default();
        builder.numeric.clear();
        let elements = elements(&values, &mut builder, 0)?;
        let tag = string_key(segment, "tag")?.or(string_key(segment, "tagValue")?);
        if segments.iter().any(|known: &Segment| known.id == id) {
            return Err(schema_error(format!(
                "the segment `{id}` is declared twice"
            )));
        }
        segments.push(Segment { id, tag, elements });
    }
    if segments.is_empty() {
        return Err(schema_error(
            "the schema declares no `values` and no `segments`",
        ));
    }
    for segment in &segments {
        if segment.length().saturating_add(tag_length) > MAX_RECORD_LENGTH {
            return Err(schema_error(format!(
                "the segment `{}` is longer than {MAX_RECORD_LENGTH}",
                segment.id
            )));
        }
        if tag_length > 0 {
            match &segment.tag {
                Some(tag) if tag.chars().count() <= tag_length => {}
                Some(tag) => {
                    return Err(schema_error(format!(
                        "the tag `{tag}` of `{}` is longer than the tag length {tag_length}",
                        segment.id
                    )));
                }
                None if segments.len() > 1 => {
                    return Err(schema_error(format!(
                        "the segment `{}` needs a `tag`",
                        segment.id
                    )));
                }
                None => {}
            }
        }
    }
    if segments.len() > 1 && tag_length == 0 {
        return Err(schema_error(
            "a schema with several segments needs a `tag` with a `length`",
        ));
    }
    let mut structures = Vec::new();
    for structure in list(document, "structures")?.unwrap_or_default() {
        let id = string_key(structure, "id")?
            .or(string_key(structure, "name")?)
            .ok_or_else(|| schema_error("every structure needs an `id`"))?;
        let data = list(structure, "data")?
            .ok_or_else(|| schema_error(format!("the structure `{id}` needs `data`")))?;
        let items = items(&data, &segments, 0)?;
        structures.push(Structure { id, items });
    }
    Ok(Schema {
        form,
        tag_length,
        segments,
        structures,
    })
}

fn items(data: &[&Object], segments: &[Segment], depth: usize) -> Result<Vec<Item>> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(schema_error("structure groups nest too deeply"));
    }
    let mut out = Vec::new();
    for item in data {
        let usage = string_key(item, "usage")?.unwrap_or_else(|| "M".to_owned());
        let min = match usage.to_ascii_uppercase().as_str() {
            "M" | "MANDATORY" => 1,
            "O" | "OPTIONAL" | "C" | "CONDITIONAL" | "U" | "UNUSED" => 0,
            other => return Err(schema_error(format!("unknown usage `{other}`"))),
        };
        let (max, repeated) = match item.get("count").map(Value::plain) {
            None | Some(Value::Null) => (Some(1), false),
            Some(Value::String(text)) if text.trim() == ">1" => (None, true),
            Some(_) => {
                let count = usize_key(item, "count")?.unwrap_or(1);
                if count == 0 || count > MAX_COUNT {
                    return Err(schema_error(format!("`{count}` is not a valid count")));
                }
                (Some(count), count > 1)
            }
        };
        if let Some(id) = string_key(item, "idRef")? {
            let index = segments
                .iter()
                .position(|segment| segment.id == id)
                .ok_or_else(|| schema_error(format!("unknown segment `{id}`")))?;
            let key = string_key(item, "name")?.unwrap_or(id);
            out.push(Item {
                key,
                min,
                max,
                repeated,
                kind: ItemKind::Segment(index),
            });
        } else if let Some(id) = string_key(item, "groupId")? {
            let children = list(item, "items")?
                .ok_or_else(|| schema_error(format!("the group `{id}` needs `items`")))?;
            let children = items(&children, segments, depth + 1)?;
            if children.is_empty() {
                return Err(schema_error(format!("the group `{id}` is empty")));
            }
            out.push(Item {
                key: id,
                min,
                max,
                repeated,
                kind: ItemKind::Group(children),
            });
        } else {
            return Err(schema_error(
                "every structure item needs an `idRef` or a `groupId`",
            ));
        }
    }
    Ok(out)
}

fn elements(values: &[&Object], builder: &mut Builder, depth: usize) -> Result<Vec<Element>> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(schema_error("groups nest too deeply"));
    }
    let mut out: Vec<Element> = Vec::new();
    for value in values {
        builder.elements += 1;
        if builder.elements > MAX_ELEMENTS {
            return Err(schema_error(format!("more than {MAX_ELEMENTS} elements")));
        }
        let name = string_key(value, "name")?;
        let filler = bool_key(value, "filler")?.unwrap_or(false)
            || name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("filler"));
        let name = if filler { None } else { name };
        if name.is_none() && !filler {
            return Err(schema_error("every value needs a `name`"));
        }
        let explicit_count = usize_key(value, "count")?;
        let count = explicit_count.unwrap_or(1);
        if count == 0 || count > MAX_COUNT {
            return Err(schema_error(format!("`{count}` is not a valid count")));
        }
        let depends_on = string_key(value, "dependsOn")?;
        if let Some(subject) = &depends_on
            && !builder.numeric.iter().any(|known| known == subject)
        {
            return Err(schema_error(format!(
                "`dependsOn: {subject}` must name an earlier numeric value"
            )));
        }
        let required = string_key(value, "usage")?
            .is_some_and(|usage| usage.eq_ignore_ascii_case("M"))
            || bool_key(value, "required")?.unwrap_or(false);
        let kind = match list(value, "values")? {
            Some(children) => ElementKind::Group(elements(&children, builder, depth + 1)?),
            None => ElementKind::Field(field(value)?),
        };
        let element = Element {
            key: lina_value::Key::new(name.as_deref().unwrap_or("FILLER")),
            name,
            count,
            repeated: explicit_count.is_some_and(|count| count != 1) || depends_on.is_some(),
            depends_on,
            required,
            kind,
        };
        if element
            .unit_length()
            .checked_mul(count)
            .is_none_or(|length| length > MAX_RECORD_LENGTH)
        {
            return Err(schema_error("a record is longer than 16 MiB"));
        }
        if let (Some(name), 1, ElementKind::Field(field)) =
            (&element.name, element.count, &element.kind)
            && field.ty.is_numeric()
        {
            builder.numeric.push(name.clone());
        }
        out.push(element);
    }
    Ok(out)
}

fn field(value: &Object) -> Result<Field> {
    let ty = match string_key(value, "type")? {
        None => FieldType::String,
        Some(name) => {
            FieldType::parse(&name).ok_or_else(|| schema_error(format!("unknown type `{name}`")))?
        }
    };
    let format = match value.get("format").map(Value::plain) {
        None | Some(Value::Null) => Object::new(),
        Some(Value::Object(format)) => format.clone(),
        Some(_) => return Err(schema_error("`format` must be a map")),
    };
    let name = string_key(value, "name")?.unwrap_or_default();
    let length = usize_key(value, "length")?
        .or(usize_key(value, "size")?)
        .or(match ty {
            FieldType::Binary => Some(4),
            _ => None,
        })
        .ok_or_else(|| schema_error(format!("the value `{name}` needs a `length`")))?;
    if length == 0 || length > MAX_RECORD_LENGTH {
        return Err(schema_error(format!(
            "`{length}` is not a valid length for `{name}`"
        )));
    }
    if ty == FieldType::Binary && !matches!(length, 1 | 2 | 4 | 8 | 16) {
        return Err(schema_error(format!(
            "the Binary value `{name}` must be 1, 2, 4, 8 or 16 bytes long"
        )));
    }
    let numeric = ty.is_numeric();
    let justify = match string_key(&format, "justification")?.map(|j| j.to_ascii_uppercase()) {
        None if numeric => Justify::Right,
        None => Justify::Left,
        Some(text) => match text.as_str() {
            "LEFT" => Justify::Left,
            "RIGHT" => Justify::Right,
            "NONE" => Justify::None,
            other => return Err(schema_error(format!("unknown justification `{other}`"))),
        },
    };
    let fill = match string_key(&format, "fill")? {
        None if matches!(
            ty,
            FieldType::Integer | FieldType::Decimal | FieldType::Zoned
        ) =>
        {
            Some('0')
        }
        None => Some(' '),
        Some(text) => match text.to_ascii_uppercase().as_str() {
            "SPACE" | "SPACES" => Some(' '),
            "ZEROES" | "ZEROS" | "ZERO" => Some('0'),
            "NONE" => None,
            _ if text.chars().count() == 1 => text.chars().next(),
            other => return Err(schema_error(format!("unknown fill `{other}`"))),
        },
    };
    let sign = match string_key(&format, "sign")?.map(|sign| sign.to_ascii_uppercase()) {
        None if ty == FieldType::Zoned => Sign::Overpunch,
        None => Sign::NegativeOnly,
        Some(text) => match text.as_str() {
            "UNSIGNED" => Sign::Unsigned,
            "NEGATIVE_ONLY" | "NEGATIVE" | "FLOATING" => Sign::NegativeOnly,
            "ALWAYS" | "SIGNED" => Sign::Always,
            "LEADING" | "LEADING_SEPARATE" => Sign::Leading,
            "TRAILING" | "TRAILING_SEPARATE" => Sign::Trailing,
            "OVERPUNCH" | "ZONED" | "TRAILING_OVERPUNCH" => Sign::Overpunch,
            other => return Err(schema_error(format!("unknown sign `{other}`"))),
        },
    };
    let implicit = usize_key(&format, "implicit")?.unwrap_or(0);
    if implicit > 64 {
        return Err(schema_error("`implicit` must be at most 64"));
    }
    let signed = bool_key(&format, "signed")?.unwrap_or(sign != Sign::Unsigned);
    let default = match value.get("default") {
        None => None,
        Some(value) if value.is_null() => None,
        Some(value) => Some(value.plain().clone()),
    };
    Ok(Field {
        ty,
        length,
        justify,
        fill,
        sign,
        implicit: implicit as u32,
        pattern: string_key(&format, "pattern")?,
        true_value: string_key(&format, "trueValue")?.unwrap_or_else(|| "Y".to_owned()),
        false_value: string_key(&format, "falseValue")?.unwrap_or_else(|| "N".to_owned()),
        signed,
        default,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_fixed_width_schema() {
        let schema = parse(
            b"form: FIXEDWIDTH\nid: order\nvalues:\n- { name: id, type: Integer, length: 4 }\n- { name: note, length: 6 }\n- { name: lines, count: 2, values: [ { name: sku, length: 3 } ] }\n",
            "order.ffd",
        )
        .unwrap();
        assert_eq!(schema.form, Form::FixedWidth);
        assert_eq!(schema.segments.len(), 1);
        assert_eq!(schema.segments[0].length(), 16);
        assert!(schema.segments[0].elements[2].repeated);
    }

    #[test]
    fn rejects_bad_schemas() {
        assert!(parse(b"values:\n- { name: a }\n", "x.ffd").is_err());
        assert!(parse(b"values:\n- { name: a, length: 2, type: Nope }\n", "x.ffd").is_err());
        assert!(
            parse(
                b"segments:\n- { id: A, values: [] }\n- { id: B, values: [] }\n",
                "x.ffd"
            )
            .is_err()
        );
        assert!(
            parse(
                b"values:\n- { name: n, length: 2, count: 3, dependsOn: missing }\n",
                "x.ffd"
            )
            .is_err()
        );
    }
}
