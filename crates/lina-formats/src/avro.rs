//! Avro (`application/avro`): object container files, and single values
//! in Avro's binary encoding. Built with the `avro` feature.
//!
//! # Reader
//!
//! An object container file (it starts with `Obj` and the byte 1) reads as
//! an array of its values, decoded with the schema in the file; the
//! `null`, `deflate` and `snappy` codecs are supported. Other input is a
//! single value in the binary encoding, decoded with the schema
//! `schemaUrl` names.
//!
//! Values map as follows: `null` to null, `boolean` to a Boolean, `int`,
//! `long`, `float` and `double` to numbers (NaN and the infinities to
//! null), `string` and `enum` to strings, `bytes` and `fixed` to binaries,
//! records and maps to objects, arrays to arrays, a union to its branch.
//! Logical types: `decimal` is a number with its scale, `uuid` a string,
//! `date` a Date, `time-millis` and `time-micros` LocalTimes,
//! `timestamp-millis` and `timestamp-micros` DateTimes in UTC, and
//! `local-timestamp-millis` and `local-timestamp-micros` LocalDateTimes.
//!
//! # Writer
//!
//! The writer needs `schemaUrl`. It writes an object container file with
//! the `null` codec: an array (unless the schema itself is an array) is
//! written as one value per item, anything else as a single value. The
//! sync marker is derived from the schema, so the same value and schema
//! always give the same bytes. A record field without a value takes the
//! field's default, or null when its type allows null.
//!
//! # Limits
//!
//! Schemas and values nest at most [`MAX_NESTING`] (200) levels deep,
//! counting records, arrays, maps and unions. A
//! read decodes at most 64 values per input byte plus one million, so
//! blocks of empty values cannot expand without bound, and inflates at
//! most [`MAX_INFLATED`] bytes.

use std::collections::HashMap;
use std::io::Read;

use lina_value::{BigDecimal, Items, Number, Object, ObjectBuilder, Value};

use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};
use crate::streaming::Records;

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("schemaUrl"),
    PropertySpec::boolean("streaming"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[PropertySpec::string("schemaUrl")];

/// The deepest nesting of schemas and values.
pub const MAX_NESTING: usize = 200;

/// The most bytes the blocks of a file may inflate to: 512 MiB.
pub const MAX_INFLATED: usize = 512 * 1024 * 1024;

const MAGIC: &[u8; 4] = b"Obj\x01";

fn error(message: impl Into<String>) -> FormatError {
    FormatError::new(message)
}

fn depth_error() -> FormatError {
    error(format!(
        "the Avro data is nested more than {MAX_NESTING} levels deep"
    ))
}

fn schema_error(message: impl Into<String>) -> FormatError {
    FormatError::new(format!("invalid Avro schema: {}", message.into()))
}

// ------------------------------------------------------------------ schema

#[derive(Clone, Debug)]
enum Schema {
    Null,
    Boolean,
    Int,
    Long,
    Float,
    Double,
    Bytes,
    String,
    Array(Box<Schema>),
    Map(Box<Schema>),
    Union(Vec<Schema>),
    /// A named type: record, enum or fixed.
    Named(usize),
    Logical(Logical, Box<Schema>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Logical {
    /// `precision` is the most digits; `None` when the schema gives none.
    Decimal {
        scale: u32,
        precision: Option<u32>,
    },
    Uuid,
    Date,
    TimeMillis,
    TimeMicros,
    TimestampMillis,
    TimestampMicros,
    LocalTimestampMillis,
    LocalTimestampMicros,
}

impl Logical {
    fn name(self) -> &'static str {
        match self {
            Logical::Decimal { .. } => "decimal",
            Logical::Uuid => "uuid",
            Logical::Date => "date",
            Logical::TimeMillis => "time-millis",
            Logical::TimeMicros => "time-micros",
            Logical::TimestampMillis => "timestamp-millis",
            Logical::TimestampMicros => "timestamp-micros",
            Logical::LocalTimestampMillis => "local-timestamp-millis",
            Logical::LocalTimestampMicros => "local-timestamp-micros",
        }
    }
}

#[derive(Debug)]
struct FieldDef {
    name: String,
    schema: Schema,
    default: Option<Value>,
}

#[derive(Debug)]
enum Named {
    Record { name: String, fields: Vec<FieldDef> },
    Enum { name: String, symbols: Vec<String> },
    Fixed { name: String, size: usize },
}

impl Named {
    fn name(&self) -> &str {
        match self {
            Named::Record { name, .. } | Named::Enum { name, .. } | Named::Fixed { name, .. } => {
                name
            }
        }
    }
}

#[derive(Debug)]
struct Schemas {
    root: Schema,
    named: Vec<Named>,
    /// The schema document, for the container header.
    text: String,
}

struct SchemaParser {
    named: Vec<Named>,
    /// What a reference by full name stands for: the named type, with its
    /// logical type when it has one (a `decimal` fixed).
    names: HashMap<String, Schema>,
}

fn fullname(name: &str, namespace: Option<&str>) -> String {
    match namespace {
        Some(namespace) if !name.contains('.') && !namespace.is_empty() => {
            format!("{namespace}.{name}")
        }
        _ => name.to_owned(),
    }
}

impl SchemaParser {
    fn parse(&mut self, value: &Value, namespace: Option<&str>, depth: usize) -> Result<Schema> {
        if depth > MAX_NESTING {
            return Err(schema_error("nested too deeply"));
        }
        match value.plain() {
            Value::String(name) => self.reference(name, namespace),
            Value::Array(branches) => {
                let branches = branches
                    .iter()
                    .map(|branch| self.parse(branch, namespace, depth + 1))
                    .collect::<Result<Vec<_>>>()?;
                if branches
                    .iter()
                    .any(|branch| matches!(branch, Schema::Union(_)))
                {
                    return Err(schema_error("a union cannot hold a union"));
                }
                Ok(Schema::Union(branches))
            }
            Value::Object(object) => self.complex(object, namespace, depth),
            other => Err(schema_error(format!(
                "expected a type name, a union or an Object, not {}",
                crate::error::a(other.type_name())
            ))),
        }
    }

    fn reference(&self, name: &str, namespace: Option<&str>) -> Result<Schema> {
        Ok(match name {
            "null" => Schema::Null,
            "boolean" => Schema::Boolean,
            "int" => Schema::Int,
            "long" => Schema::Long,
            "float" => Schema::Float,
            "double" => Schema::Double,
            "bytes" => Schema::Bytes,
            "string" => Schema::String,
            _ => self
                .names
                .get(&fullname(name, namespace))
                .or_else(|| self.names.get(name))
                .ok_or_else(|| schema_error(format!("unknown type `{name}`")))?
                .clone(),
        })
    }

    fn register(&mut self, name: String, named: Named) -> Result<usize> {
        if self.names.contains_key(&name) {
            return Err(schema_error(format!("`{name}` is defined twice")));
        }
        let index = self.named.len();
        self.named.push(named);
        self.names.insert(name, Schema::Named(index));
        Ok(index)
    }

    fn complex(
        &mut self,
        object: &Object,
        namespace: Option<&str>,
        depth: usize,
    ) -> Result<Schema> {
        let text = |key: &str| object.get(key).and_then(Value::as_str);
        let Some(kind) = object.get("type") else {
            return Err(schema_error("a schema object needs a `type`"));
        };
        let kind_name = match kind.as_str() {
            Some(name) => name,
            None => return self.parse(kind, namespace, depth + 1),
        };
        let base = match kind_name {
            "record" | "error" => {
                let name = text("name").ok_or_else(|| schema_error("a record needs a `name`"))?;
                let own_namespace = text("namespace").or(namespace);
                let full = fullname(name, own_namespace);
                let inner_namespace = full.rsplit_once('.').map(|(space, _)| space.to_owned());
                let index = self.register(
                    full.clone(),
                    Named::Record {
                        name: full,
                        fields: Vec::new(),
                    },
                )?;
                let fields = object
                    .get("fields")
                    .and_then(Value::as_array)
                    .ok_or_else(|| schema_error(format!("the record `{name}` needs `fields`")))?;
                let mut defs = Vec::with_capacity(fields.len());
                for field in fields {
                    let field = field
                        .as_object()
                        .ok_or_else(|| schema_error("a field must be an object"))?;
                    let field_name = field
                        .get("name")
                        .and_then(Value::as_str)
                        .ok_or_else(|| schema_error("a field needs a `name`"))?;
                    let schema = field.get("type").ok_or_else(|| {
                        schema_error(format!("the field `{field_name}` needs a `type`"))
                    })?;
                    let schema = self.parse(schema, inner_namespace.as_deref(), depth + 1)?;
                    defs.push(FieldDef {
                        name: field_name.to_owned(),
                        schema,
                        default: field.get("default").cloned(),
                    });
                }
                if let Named::Record { fields, .. } = &mut self.named[index] {
                    *fields = defs;
                }
                Schema::Named(index)
            }
            "enum" => {
                let name = text("name").ok_or_else(|| schema_error("an enum needs a `name`"))?;
                let symbols = object
                    .get("symbols")
                    .and_then(Value::as_array)
                    .ok_or_else(|| schema_error(format!("the enum `{name}` needs `symbols`")))?
                    .iter()
                    .map(|symbol| {
                        symbol
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| schema_error("enum symbols must be strings"))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let full = fullname(name, text("namespace").or(namespace));
                Schema::Named(self.register(
                    full.clone(),
                    Named::Enum {
                        name: full,
                        symbols,
                    },
                )?)
            }
            "fixed" => {
                let name = text("name").ok_or_else(|| schema_error("a fixed needs a `name`"))?;
                let size = object
                    .get("size")
                    .and_then(Value::as_number)
                    .and_then(Number::to_i64)
                    .and_then(|size| usize::try_from(size).ok())
                    .filter(|size| *size <= crate::MAX_RESOURCE_SIZE)
                    .ok_or_else(|| schema_error(format!("the fixed `{name}` needs a `size`")))?;
                let full = fullname(name, text("namespace").or(namespace));
                Schema::Named(self.register(full.clone(), Named::Fixed { name: full, size })?)
            }
            "array" => {
                let items = object
                    .get("items")
                    .ok_or_else(|| schema_error("an array needs `items`"))?;
                Schema::Array(Box::new(self.parse(items, namespace, depth + 1)?))
            }
            "map" => {
                let values = object
                    .get("values")
                    .ok_or_else(|| schema_error("a map needs `values`"))?;
                Schema::Map(Box::new(self.parse(values, namespace, depth + 1)?))
            }
            other => self.reference(other, namespace)?,
        };
        let Some(logical) = text("logicalType") else {
            return Ok(base);
        };
        let logical = match (logical, &base) {
            ("decimal", Schema::Bytes) | ("decimal", Schema::Named(_)) => {
                if let Schema::Named(index) = &base
                    && !matches!(self.named[*index], Named::Fixed { .. })
                {
                    return Ok(base);
                }
                let scale = object
                    .get("scale")
                    .and_then(Value::as_number)
                    .and_then(Number::to_i64)
                    .unwrap_or(0);
                let scale = u32::try_from(scale)
                    .ok()
                    .filter(|scale| *scale <= 1000)
                    .ok_or_else(|| schema_error("invalid decimal scale"))?;
                let precision = match object.get("precision") {
                    None => None,
                    Some(precision) => Some(
                        precision
                            .as_number()
                            .and_then(Number::to_i64)
                            .and_then(|precision| u32::try_from(precision).ok())
                            .filter(|precision| *precision >= 1 && *precision >= scale)
                            .ok_or_else(|| schema_error("invalid decimal precision"))?,
                    ),
                };
                Logical::Decimal { scale, precision }
            }
            ("uuid", Schema::String) => Logical::Uuid,
            ("date", Schema::Int) => Logical::Date,
            ("time-millis", Schema::Int) => Logical::TimeMillis,
            ("time-micros", Schema::Long) => Logical::TimeMicros,
            ("timestamp-millis", Schema::Long) => Logical::TimestampMillis,
            ("timestamp-micros", Schema::Long) => Logical::TimestampMicros,
            ("local-timestamp-millis", Schema::Long) => Logical::LocalTimestampMillis,
            ("local-timestamp-micros", Schema::Long) => Logical::LocalTimestampMicros,
            // Unknown logical types read as their base type.
            _ => return Ok(base),
        };
        let schema = Schema::Logical(logical, Box::new(base));
        if let Schema::Logical(_, base) = &schema
            && let Schema::Named(index) = **base
            && kind_name == "fixed"
        {
            let name = self.named[index].name().to_owned();
            self.names.insert(name, schema.clone());
        }
        Ok(schema)
    }
}

/// The text of a schema, which MUST be UTF-8.
fn schema_text(bytes: &[u8]) -> Result<&str> {
    crate::encoding::utf8(bytes).map_err(|error| {
        schema_error(format!(
            "the schema is not valid UTF-8 (offset {})",
            error.valid_up_to()
        ))
    })
}

fn parse_schema(text: &str) -> Result<Schemas> {
    let document = crate::json::parse_str(text.trim())
        .map_err(|cause| schema_error(format!("not JSON: {cause}")))?;
    let mut parser = SchemaParser {
        named: Vec::new(),
        names: HashMap::new(),
    };
    let root = parser.parse(&document, None, 0)?;
    let compact = crate::json::write(&document, &Properties::new().with("indent", false))?;
    Ok(Schemas {
        root,
        named: parser.named,
        text: String::from_utf8(compact).unwrap_or_default(),
    })
}

fn load_schema(props: &Properties) -> Result<Schemas> {
    let bytes = props.load_resource("schemaUrl")?;
    parse_schema(schema_text(&bytes)?)
}

// ------------------------------------------------------------------ decoding

struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// Values left to decode before the read is refused.
    budget: &'a mut usize,
    /// The host's watch, called for every value: one record can hold
    /// millions of them.
    progress: &'a crate::watch::Progress,
}

fn days_to_date(days: i64) -> Option<Value> {
    let epoch = jiff::civil::Date::constant(1970, 1, 1);
    epoch
        .checked_add(jiff::Span::new().try_days(days).ok()?)
        .ok()
        .map(Value::Date)
}

fn micros_to_time(micros: i64) -> Option<Value> {
    if !(0..86_400_000_000).contains(&micros) {
        return None;
    }
    let seconds = micros / 1_000_000;
    jiff::civil::Time::new(
        (seconds / 3600) as i8,
        (seconds / 60 % 60) as i8,
        (seconds % 60) as i8,
        ((micros % 1_000_000) * 1000) as i32,
    )
    .ok()
    .map(Value::LocalTime)
}

fn micros_to_timestamp(micros: i64) -> Option<jiff::Timestamp> {
    jiff::Timestamp::from_microsecond(micros).ok()
}

impl Decoder<'_> {
    fn fail(&self, message: impl Into<String>) -> FormatError {
        FormatError::new(format!("invalid Avro data: {}", message.into()))
            .with_location(crate::Location::Offset(self.pos as u64))
    }

    /// A string of `length` bytes, which MUST be UTF-8.
    fn text(&mut self, length: usize) -> Result<&str> {
        let start = self.pos;
        let bytes = self.take(length)?;
        crate::encoding::utf8(bytes).map_err(|error| {
            FormatError::new("invalid Avro data: a string is not valid UTF-8").with_location(
                crate::Location::Offset((start + error.valid_up_to()) as u64),
            )
        })
    }

    fn take(&mut self, length: usize) -> Result<&[u8]> {
        if length > self.bytes.len() - self.pos {
            return Err(self.fail("the data ends early"));
        }
        let slice = &self.bytes[self.pos..self.pos + length];
        self.pos += length;
        Ok(slice)
    }

    fn long(&mut self) -> Result<i64> {
        let mut value: u64 = 0;
        let mut shift = 0;
        loop {
            let byte = *self.take(1)?.first().unwrap_or(&0);
            if shift == 63 && byte > 1 {
                return Err(self.fail("a varint overflows"));
            }
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 63 {
                return Err(self.fail("a varint overflows"));
            }
        }
        Ok(((value >> 1) as i64) ^ -((value & 1) as i64))
    }

    fn int(&mut self) -> Result<i64> {
        let value = self.long()?;
        if i32::try_from(value).is_err() {
            return Err(self.fail("an int is out of range"));
        }
        Ok(value)
    }

    /// A length: negative fails, and one too large for a `usize` (on a
    /// 32-bit target) is `usize::MAX`, so it fails as it does on a 64-bit
    /// target, as more than the data holds.
    fn length(&mut self) -> Result<usize> {
        let length = self.long()?;
        if length < 0 {
            return Err(self.fail("a negative length"));
        }
        Ok(usize::try_from(length).unwrap_or(usize::MAX))
    }

    fn spend(&mut self) -> Result<()> {
        if *self.budget == 0 {
            return Err(self.fail("too many values for the size of the input"));
        }
        *self.budget -= 1;
        Ok(())
    }

    fn value(&mut self, schema: &Schema, schemas: &Schemas, depth: usize) -> Result<Value> {
        if depth > MAX_NESTING {
            return Err(depth_error());
        }
        self.spend()?;
        self.progress.check(0)?;
        Ok(match schema {
            Schema::Null => Value::Null,
            Schema::Boolean => match self.take(1)?[0] {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                _ => return Err(self.fail("a boolean is not 0 or 1")),
            },
            Schema::Int => Value::Number(Number::from_i64(self.int()?)),
            Schema::Long => Value::Number(Number::from_i64(self.long()?)),
            Schema::Float => {
                let bytes: [u8; 4] = self.take(4)?.try_into().unwrap_or([0; 4]);
                float32(f32::from_le_bytes(bytes))
            }
            Schema::Double => {
                let bytes: [u8; 8] = self.take(8)?.try_into().unwrap_or([0; 8]);
                float(f64::from_le_bytes(bytes))
            }
            Schema::Bytes => {
                let length = self.length()?;
                Value::binary(self.take(length)?.to_vec())
            }
            Schema::String => {
                let length = self.length()?;
                Value::string(self.text(length)?)
            }
            Schema::Array(items) => {
                let mut out = Vec::new();
                self.blocks(|decoder| {
                    out.push(decoder.value(items, schemas, depth + 1)?);
                    Ok(())
                })?;
                Value::array(out)
            }
            Schema::Map(values) => {
                let mut out = ObjectBuilder::new();
                self.blocks(|decoder| {
                    let length = decoder.length()?;
                    let key = decoder.text(length)?.to_owned();
                    let value = decoder.value(values, schemas, depth + 1)?;
                    out.push(key.as_str(), value);
                    Ok(())
                })?;
                Value::object(out.build())
            }
            Schema::Union(branches) => {
                let index = self.long()?;
                let branch = usize::try_from(index)
                    .ok()
                    .and_then(|index| branches.get(index))
                    .ok_or_else(|| self.fail(format!("the union branch {index} does not exist")))?;
                self.value(branch, schemas, depth + 1)?
            }
            Schema::Named(index) => match &schemas.named[*index] {
                Named::Record { fields, .. } => {
                    let mut out = ObjectBuilder::new();
                    for field in fields {
                        let value = self.value(&field.schema, schemas, depth + 1)?;
                        out.push(field.name.as_str(), value);
                    }
                    Value::object(out.build())
                }
                Named::Enum { symbols, .. } => {
                    let index = self.int()?;
                    let symbol = usize::try_from(index)
                        .ok()
                        .and_then(|index| symbols.get(index))
                        .ok_or_else(|| {
                            self.fail(format!("the enum symbol {index} does not exist"))
                        })?;
                    Value::string(symbol.as_str())
                }
                Named::Fixed { size, .. } => Value::binary(self.take(*size)?.to_vec()),
            },
            Schema::Logical(logical, base) => {
                let raw = self.value(base, schemas, depth + 1)?;
                logical_value(*logical, raw).map_err(|message| self.fail(message))?
            }
        })
    }

    /// Reads the blocks of an array or map, calling `item` for each item.
    fn blocks(&mut self, mut item: impl FnMut(&mut Self) -> Result<()>) -> Result<()> {
        loop {
            let mut count = self.long()?;
            if count == 0 {
                return Ok(());
            }
            if count < 0 {
                count = count
                    .checked_neg()
                    .ok_or_else(|| self.fail("an invalid block count"))?;
                // The size of the block in bytes, which is not needed.
                self.long()?;
            }
            for _ in 0..count {
                item(self)?;
            }
        }
    }
}

fn float(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return Value::Number(Number::from_i64(value as i64));
    }
    Number::from_f64(value)
        .and_then(|_| Number::parse(&format!("{value}")))
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// A `float` as the shortest text that reads back as the same `float`
/// (`0.1`), not as the double it widens to (`0.10000000149011612`).
fn float32(value: f32) -> Value {
    if !value.is_finite() {
        return Value::Null;
    }
    Number::parse(&format!("{value}"))
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn twos_complement(bytes: &[u8]) -> (bool, Vec<u8>) {
    let negative = bytes.first().is_some_and(|byte| byte & 0x80 != 0);
    if !negative {
        return (false, bytes.to_vec());
    }
    // Negate: invert and add one.
    let mut out: Vec<u8> = bytes.iter().map(|byte| !byte).collect();
    for byte in out.iter_mut().rev() {
        let (sum, carry) = byte.overflowing_add(1);
        *byte = sum;
        if !carry {
            break;
        }
    }
    (true, out)
}

/// The decimal digits of a big-endian unsigned integer.
fn decimal_digits(bytes: &[u8]) -> String {
    let mut digits: Vec<u8> = vec![0];
    for byte in bytes {
        let mut carry = u32::from(*byte);
        for digit in digits.iter_mut() {
            let value = u32::from(*digit) * 256 + carry;
            *digit = (value % 10) as u8;
            carry = value / 10;
        }
        while carry > 0 {
            digits.push((carry % 10) as u8);
            carry /= 10;
        }
    }
    digits
        .iter()
        .rev()
        .map(|digit| char::from(b'0' + digit))
        .collect()
}

fn logical_value(logical: Logical, raw: Value) -> std::result::Result<Value, String> {
    let long = |value: &Value| value.as_number().and_then(Number::to_i64);
    Ok(match logical {
        Logical::Decimal { scale, .. } => {
            let Value::Binary(bytes) = raw.plain() else {
                return Ok(raw);
            };
            if bytes.len() > 4096 {
                return Err("a decimal is too long".to_owned());
            }
            let (negative, magnitude) = twos_complement(bytes);
            let digits = decimal_digits(&magnitude);
            let text = format!("{}{digits}E-{scale}", if negative { "-" } else { "" });
            let decimal: BigDecimal = text.parse().map_err(|_| "an invalid decimal".to_owned())?;
            Value::Number(Number::from_decimal(decimal))
        }
        Logical::Uuid => raw,
        Logical::Date => long(&raw).and_then(days_to_date).ok_or("an invalid date")?,
        Logical::TimeMillis => long(&raw)
            .and_then(|millis| micros_to_time(millis.checked_mul(1000)?))
            .ok_or("an invalid time")?,
        Logical::TimeMicros => long(&raw)
            .and_then(micros_to_time)
            .ok_or("an invalid time")?,
        Logical::TimestampMillis | Logical::TimestampMicros => {
            let micros = match logical {
                Logical::TimestampMillis => long(&raw).and_then(|millis| millis.checked_mul(1000)),
                _ => long(&raw),
            };
            let timestamp = micros
                .and_then(micros_to_timestamp)
                .ok_or("an invalid timestamp")?;
            Value::datetime(timestamp.to_zoned(jiff::tz::TimeZone::UTC))
        }
        Logical::LocalTimestampMillis | Logical::LocalTimestampMicros => {
            let micros = match logical {
                Logical::LocalTimestampMillis => {
                    long(&raw).and_then(|millis| millis.checked_mul(1000))
                }
                _ => long(&raw),
            };
            let timestamp = micros
                .and_then(micros_to_timestamp)
                .ok_or("an invalid timestamp")?;
            Value::LocalDateTime(timestamp.to_zoned(jiff::tz::TimeZone::UTC).datetime())
        }
    })
}

// ------------------------------------------------------------------ containers

/// Decompresses snappy block format, at most `limit` bytes.
fn snappy(input: &[u8], limit: usize, progress: &crate::watch::Progress) -> Result<Vec<u8>> {
    let bad = || error("invalid Avro data: a snappy block is corrupt");
    let mut pos = 0;
    let mut length: u64 = 0;
    let mut shift = 0;
    loop {
        let byte = *input.get(pos).ok_or_else(bad)?;
        pos += 1;
        length |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 35 {
            return Err(bad());
        }
    }
    // At most 35 bits; on a 32-bit target, more than any limit.
    let length = usize::try_from(length).unwrap_or(usize::MAX);
    if length > limit {
        return Err(error(format!(
            "the Avro blocks inflate to more than {MAX_INFLATED} bytes"
        )));
    }
    let mut out = Vec::new();
    while pos < input.len() {
        progress.check(out.len())?;
        let tag = input[pos];
        pos += 1;
        let (copy_length, offset) = match tag & 3 {
            0 => {
                let mut literal = usize::from(tag >> 2);
                if literal >= 60 {
                    let extra = literal - 59;
                    let bytes = input.get(pos..pos + extra).ok_or_else(bad)?;
                    literal = bytes
                        .iter()
                        .rev()
                        .fold(0usize, |acc, byte| (acc << 8) | usize::from(*byte));
                    pos += extra;
                }
                let literal = literal.checked_add(1).ok_or_else(bad)?;
                if literal > length - out.len() || literal > input.len() - pos {
                    return Err(bad());
                }
                for bytes in input[pos..pos + literal].chunks(64 * 1024) {
                    progress.check(out.len())?;
                    progress.reserve(&mut out, bytes.len())?;
                    out.extend_from_slice(bytes);
                }
                pos += literal;
                continue;
            }
            1 => {
                let next = usize::from(*input.get(pos).ok_or_else(bad)?);
                pos += 1;
                (
                    4 + usize::from((tag >> 2) & 7),
                    (usize::from(tag >> 5) << 8) | next,
                )
            }
            2 => {
                let bytes = input.get(pos..pos + 2).ok_or_else(bad)?;
                pos += 2;
                (
                    usize::from(tag >> 2) + 1,
                    usize::from(u16::from_le_bytes([bytes[0], bytes[1]])),
                )
            }
            _ => {
                let bytes = input.get(pos..pos + 4).ok_or_else(bad)?;
                pos += 4;
                (
                    usize::from(tag >> 2) + 1,
                    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize,
                )
            }
        };
        if offset == 0 || offset > out.len() || out.len() + copy_length > length {
            return Err(bad());
        }
        progress.reserve(&mut out, copy_length)?;
        let start = out.len() - offset;
        for index in 0..copy_length {
            let byte = out[start + index];
            out.push(byte);
        }
    }
    if out.len() != length {
        return Err(bad());
    }
    Ok(out)
}

fn inflate(input: &[u8], limit: usize, progress: &crate::watch::Progress) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let decoder = flate2::read::DeflateDecoder::new(input);
    progress.read_into(decoder.take(limit as u64 + 1), &mut out, |cause| {
        error(format!("invalid Avro data: {cause}"))
    })?;
    if out.len() > limit {
        return Err(error(format!(
            "the Avro blocks inflate to more than {MAX_INFLATED} bytes"
        )));
    }
    Ok(out)
}

#[derive(Clone, Copy)]
enum Codec {
    Null,
    Deflate,
    Snappy,
}

/// Reads an object container file block by block.
struct Container<'a> {
    input: Box<dyn Read + 'a>,
    schemas: Schemas,
    codec: Codec,
    sync: [u8; 16],
    block: Vec<u8>,
    pos: usize,
    remaining: u64,
    inflated: usize,
    budget: usize,
    done: bool,
    progress: crate::watch::Progress,
}

fn read_exact(input: &mut dyn Read, buffer: &mut [u8]) -> Result<bool> {
    let mut filled = 0;
    while filled < buffer.len() {
        let read = input
            .read(&mut buffer[filled..])
            .map_err(|cause| FormatError::io(&cause))?;
        if read == 0 {
            if filled == 0 {
                return Ok(false);
            }
            return Err(error("invalid Avro data: the file ends early"));
        }
        filled += read;
    }
    Ok(true)
}

fn read_long(input: &mut dyn Read) -> Result<Option<i64>> {
    let mut value: u64 = 0;
    let mut shift = 0;
    let mut byte = [0u8; 1];
    loop {
        if !read_exact(input, &mut byte)? {
            if shift == 0 {
                return Ok(None);
            }
            return Err(error("invalid Avro data: the file ends early"));
        }
        value |= u64::from(byte[0] & 0x7F) << shift;
        if byte[0] & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 63 {
            return Err(error("invalid Avro data: a varint overflows"));
        }
    }
    Ok(Some(((value >> 1) as i64) ^ -((value & 1) as i64)))
}

fn read_sized(
    input: &mut dyn Read,
    length: usize,
    progress: &crate::watch::Progress,
    short: &str,
) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    progress.read_into(input.take(length as u64), &mut buffer, FormatError::io)?;
    if buffer.len() != length {
        return Err(error(short));
    }
    Ok(buffer)
}

fn read_bytes(
    input: &mut dyn Read,
    limit: usize,
    progress: &crate::watch::Progress,
) -> Result<Vec<u8>> {
    let length =
        read_long(input)?.ok_or_else(|| error("invalid Avro data: the file ends early"))?;
    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length <= limit)
        .ok_or_else(|| error("invalid Avro data: a length is negative or too large"))?;
    read_sized(
        input,
        length,
        progress,
        "invalid Avro data: the file ends early",
    )
}

impl<'a> Container<'a> {
    /// Reads the header after the magic bytes.
    fn open(
        mut input: Box<dyn Read + 'a>,
        budget: usize,
        progress: crate::watch::Progress,
    ) -> Result<Container<'a>> {
        let mut metadata: HashMap<String, Vec<u8>> = HashMap::new();
        loop {
            let mut count = read_long(&mut input)?
                .ok_or_else(|| error("invalid Avro data: the header ends early"))?;
            if count == 0 {
                break;
            }
            if count < 0 {
                count = count.saturating_neg();
                read_long(&mut input)?;
            }
            if count > 10_000 || metadata.len() > 10_000 {
                return Err(error("invalid Avro data: the header has too many entries"));
            }
            for _ in 0..count {
                let key = read_bytes(&mut input, 1024 * 1024, &progress)?;
                let value = read_bytes(&mut input, crate::MAX_RESOURCE_SIZE, &progress)?;
                let key = crate::encoding::utf8(&key)
                    .map_err(|_| error("invalid Avro data: a header key is not valid UTF-8"))?;
                metadata.insert(key.to_owned(), value);
            }
        }
        let mut sync = [0u8; 16];
        if !read_exact(&mut input, &mut sync)? {
            return Err(error("invalid Avro data: the header ends early"));
        }
        let schema = metadata
            .get("avro.schema")
            .ok_or_else(|| error("invalid Avro data: the file has no schema"))?;
        let schemas = parse_schema(schema_text(schema)?)?;
        let codec = match metadata.get("avro.codec").map(|codec| codec.as_slice()) {
            None | Some(b"null") => Codec::Null,
            Some(b"deflate") => Codec::Deflate,
            Some(b"snappy") => Codec::Snappy,
            Some(other) => {
                return Err(error(format!(
                    "the Avro codec `{}` is not supported; supported codecs are `null`, `deflate` and `snappy`",
                    String::from_utf8_lossy(other)
                )));
            }
        };
        Ok(Container {
            input,
            schemas,
            codec,
            sync,
            block: Vec::new(),
            pos: 0,
            remaining: 0,
            inflated: 0,
            budget,
            done: false,
            progress,
        })
    }

    fn next_block(&mut self) -> Result<bool> {
        let Some(count) = read_long(&mut self.input)? else {
            return Ok(false);
        };
        let size = read_long(&mut self.input)?
            .ok_or_else(|| error("invalid Avro data: a block ends early"))?;
        let count = u64::try_from(count)
            .map_err(|_| error("invalid Avro data: a block has a negative count"))?;
        let size = usize::try_from(size)
            .ok()
            .filter(|size| *size <= MAX_INFLATED)
            .ok_or_else(|| error("invalid Avro data: a block size is negative or too large"))?;
        // The last block has been consumed. Drop it before collecting
        // the next, which can be as large as the entire input.
        self.block = Vec::new();
        let limit = MAX_INFLATED - self.inflated;
        if matches!(self.codec, Codec::Null) && size > limit {
            return Err(error(format!(
                "the Avro blocks inflate to more than {MAX_INFLATED} bytes"
            )));
        }
        let data = read_sized(
            &mut self.input,
            size,
            &self.progress,
            "invalid Avro data: a block ends early",
        )?;
        let mut sync = [0u8; 16];
        if !read_exact(&mut self.input, &mut sync)? || sync != self.sync {
            return Err(error(
                "invalid Avro data: a block has the wrong sync marker",
            ));
        }
        let block = match self.codec {
            Codec::Null => data,
            Codec::Deflate => inflate(&data, limit, &self.progress)?,
            Codec::Snappy => {
                if data.len() < 4 {
                    return Err(error("invalid Avro data: a snappy block is too short"));
                }
                let (body, checksum) = data.split_at(data.len() - 4);
                let block = snappy(body, limit, &self.progress)?;
                let expected =
                    u32::from_be_bytes([checksum[0], checksum[1], checksum[2], checksum[3]]);
                if crc32(&block, &self.progress)? != expected {
                    return Err(error(
                        "invalid Avro data: a snappy block fails its checksum",
                    ));
                }
                block
            }
        };
        // A block's data are its values: a block without values has none.
        if count == 0 && !block.is_empty() {
            return Err(error(
                "invalid Avro data: a block has bytes after its values",
            ));
        }
        self.inflated += block.len();
        self.budget = self.budget.saturating_add(block.len().saturating_mul(64));
        self.block = block;
        self.pos = 0;
        self.remaining = count;
        Ok(true)
    }

    fn next_value(&mut self) -> Result<Option<Value>> {
        while self.remaining == 0 {
            if self.done || !self.next_block()? {
                self.done = true;
                return Ok(None);
            }
        }
        self.remaining -= 1;
        let mut decoder = Decoder {
            bytes: &self.block,
            pos: self.pos,
            budget: &mut self.budget,
            progress: &self.progress,
        };
        let value = decoder.value(&self.schemas.root, &self.schemas, 0)?;
        self.pos = decoder.pos;
        if self.remaining == 0 && self.pos != self.block.len() {
            return Err(error(
                "invalid Avro data: a block has bytes after its values",
            ));
        }
        Ok(Some(value))
    }
}

impl Iterator for Container<'_> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        match self.next_value() {
            Ok(Some(value)) => Some(Ok(value)),
            Ok(None) => None,
            Err(error) => {
                self.done = true;
                self.remaining = 0;
                Some(Err(error))
            }
        }
    }
}

fn crc32(bytes: &[u8], progress: &crate::watch::Progress) -> Result<u32> {
    let mut crc = flate2::Crc::new();
    for chunk in bytes.chunks(64 * 1024) {
        progress.check(crc.amount() as usize)?;
        crc.update(chunk);
    }
    Ok(crc.sum())
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    if bytes.is_empty() && props.string("schemaUrl")?.is_none() {
        return Err(error(
            "the Avro input is empty: expected an object container file, or a single value with `schemaUrl`",
        ));
    }
    let budget = bytes.len().saturating_mul(64).saturating_add(1_000_000);
    if let Some(rest) = bytes.strip_prefix(MAGIC) {
        let container = Container::open(Box::new(rest), budget, props.progress())?;
        let values = container.collect::<Result<Vec<_>>>()?;
        return Ok(Value::array(values));
    }
    let schemas = load_schema(props)?;
    let mut budget = budget;
    let progress = props.progress();
    let mut decoder = Decoder {
        bytes,
        pos: 0,
        budget: &mut budget,
        progress: &progress,
    };
    let value = decoder.value(&schemas.root, &schemas, 0)?;
    if decoder.pos != bytes.len() {
        return Err(decoder.fail("bytes after the value"));
    }
    Ok(value)
}

pub(crate) fn records<'a>(
    mut reader: Box<dyn Read + 'a>,
    props: &Properties,
) -> Result<Records<'a>> {
    let mut magic = [0u8; 4];
    if !read_exact(&mut reader, &mut magic)? || &magic != MAGIC {
        // A single value: read it whole.
        let mut bytes = magic.to_vec();
        props
            .progress()
            .read_into(reader, &mut bytes, FormatError::io)?;
        let value = read(&bytes, props)?;
        return Ok(Records::new(std::iter::once(Ok(value))));
    }
    let container = Container::open(reader, 1_000_000, props.progress())?;
    Ok(Records::new(container))
}

// ------------------------------------------------------------------ encoding

struct Encoder<'a> {
    schemas: &'a Schemas,
    out: Vec<u8>,
    growth: crate::watch::Progress,
}

fn write_long(out: &mut Vec<u8>, value: i64) {
    let mut zigzag = ((value << 1) ^ (value >> 63)) as u64;
    loop {
        let byte = (zigzag & 0x7F) as u8;
        zigzag >>= 7;
        if zigzag == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn write_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    write_long(out, bytes.len() as i64);
    out.extend_from_slice(bytes);
}

fn integer(value: &Value) -> Option<i64> {
    match value.plain() {
        Value::Number(number) => number.to_i64().filter(|_| number.is_integer()),
        _ => None,
    }
}

/// The big-endian two's complement bytes of an integer given as decimal
/// digits, at least `size` bytes long.
fn twos_bytes(negative: bool, digits: &str, size: usize) -> Vec<u8> {
    // Decimal digits to base 256, little endian.
    let mut bytes: Vec<u8> = vec![0];
    for digit in digits.bytes() {
        let mut carry = u32::from(digit - b'0');
        for byte in bytes.iter_mut() {
            let value = u32::from(*byte) * 10 + carry;
            *byte = (value & 0xFF) as u8;
            carry = value >> 8;
        }
        while carry > 0 {
            bytes.push((carry & 0xFF) as u8);
            carry >>= 8;
        }
    }
    // Room for the sign bit.
    if bytes.last().is_some_and(|byte| byte & 0x80 != 0) {
        bytes.push(0);
    }
    if negative {
        for byte in bytes.iter_mut() {
            *byte = !*byte;
        }
        for byte in bytes.iter_mut() {
            let (sum, carry) = byte.overflowing_add(1);
            *byte = sum;
            if !carry {
                break;
            }
        }
    }
    // Minimal length: drop redundant sign bytes.
    while bytes.len() > 1 {
        let top = bytes[bytes.len() - 1];
        let next = bytes[bytes.len() - 2];
        let redundant = (top == 0 && next & 0x80 == 0) || (top == 0xFF && next & 0x80 != 0);
        if redundant {
            bytes.pop();
        } else {
            break;
        }
    }
    let fill = if negative { 0xFF } else { 0 };
    while bytes.len() < size {
        bytes.push(fill);
    }
    bytes.reverse();
    bytes
}

impl Encoder<'_> {
    fn mismatch(&self, schema: &Schema, value: &Value, path: &str) -> FormatError {
        FormatError::at_path(
            format!(
                "cannot write {} as the Avro type `{}`",
                crate::error::a(value.type_name()),
                self.describe(schema)
            ),
            if path.is_empty() { "(root)" } else { path },
        )
    }

    fn describe(&self, schema: &Schema) -> String {
        match schema {
            Schema::Null => "null".into(),
            Schema::Boolean => "boolean".into(),
            Schema::Int => "int".into(),
            Schema::Long => "long".into(),
            Schema::Float => "float".into(),
            Schema::Double => "double".into(),
            Schema::Bytes => "bytes".into(),
            Schema::String => "string".into(),
            Schema::Array(_) => "array".into(),
            Schema::Map(_) => "map".into(),
            Schema::Union(_) => "union".into(),
            Schema::Named(index) => self.schemas.named[*index].name().to_owned(),
            Schema::Logical(logical, _) => logical.name().into(),
        }
    }

    /// Repeating a key would either drop its value from a record or
    /// encode a map that readers can interpret differently.
    fn unique_keys(&self, object: &Object, path: &str) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for key in object.keys() {
            self.growth.check(self.out.len())?;
            if !seen.insert(&key.name) {
                return Err(FormatError::at_path(
                    format!("the Avro key `{}` is given twice", key.name),
                    format!("{path}.{}", key.name),
                ));
            }
        }
        Ok(())
    }

    fn branch(&self, branches: &[Schema], value: &Value, depth: usize) -> Result<Option<usize>> {
        for (index, branch) in branches.iter().enumerate() {
            if self.fits(branch, value, depth)? {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    /// Whether `value` can be written as `schema`, for choosing a union
    /// branch. An entire array can be visited before any bytes are written.
    fn fits(&self, schema: &Schema, value: &Value, depth: usize) -> Result<bool> {
        if depth > MAX_NESTING {
            return Ok(false);
        }
        self.growth.check(self.out.len())?;
        let plain = value.plain();
        Ok(match schema {
            Schema::Null => plain.is_null(),
            Schema::Boolean => matches!(plain, Value::Bool(_)),
            Schema::Int => integer(plain).is_some_and(|value| i32::try_from(value).is_ok()),
            Schema::Long => integer(plain).is_some(),
            Schema::Float | Schema::Double => {
                matches!(plain, Value::Number(number) if fits_float(schema, number))
            }
            Schema::Bytes => matches!(plain, Value::Binary(_)),
            Schema::String => matches!(plain, Value::String(_) | Value::Uri(_)),
            Schema::Array(items) => {
                let Some(values) = plain.items() else {
                    return Ok(false);
                };
                if let Items::Range(range) = values {
                    // A range holds i64s. Among the numeric branches, only
                    // int narrows their domain. Both endpoints must fit.
                    for end in [range.start, range.end] {
                        if !self.fits(items, &Value::Number(Number::from_i64(end)), depth + 1)? {
                            return Ok(false);
                        }
                    }
                } else {
                    for item in values {
                        if !self.fits(items, &item, depth + 1)? {
                            return Ok(false);
                        }
                    }
                }
                true
            }
            Schema::Map(values) => {
                let Value::Object(object) = plain else {
                    return Ok(false);
                };
                for item in object.values() {
                    if !self.fits(values, item, depth + 1)? {
                        return Ok(false);
                    }
                }
                true
            }
            Schema::Union(branches) => self.branch(branches, value, depth + 1)?.is_some(),
            Schema::Named(index) => match &self.schemas.named[*index] {
                Named::Record { fields, .. } => {
                    let Value::Object(object) = plain else {
                        return Ok(false);
                    };
                    if object
                        .keys()
                        .any(|key| !fields.iter().any(|field| *field.name == *key.name))
                    {
                        return Ok(false);
                    }
                    for field in fields {
                        let item = match object.get(&field.name) {
                            Some(item) => item,
                            None if field.default.is_some() => continue,
                            None => &lina_value::NULL,
                        };
                        if !self.fits(&field.schema, item, depth + 1)? {
                            return Ok(false);
                        }
                    }
                    true
                }
                Named::Enum { symbols, .. } => plain
                    .as_str()
                    .is_some_and(|text| symbols.iter().any(|symbol| symbol == text)),
                Named::Fixed { size, .. } => {
                    matches!(plain, Value::Binary(bytes) if bytes.len() == *size)
                }
            },
            Schema::Logical(logical, _) => match logical {
                Logical::Decimal { .. } => matches!(plain, Value::Number(_)),
                Logical::Uuid => matches!(plain, Value::String(_)),
                Logical::Date => matches!(plain, Value::Date(_)),
                Logical::TimeMillis | Logical::TimeMicros => {
                    matches!(plain, Value::LocalTime(_))
                }
                Logical::TimestampMillis | Logical::TimestampMicros => {
                    matches!(plain, Value::DateTime(_))
                }
                Logical::LocalTimestampMillis | Logical::LocalTimestampMicros => {
                    matches!(plain, Value::LocalDateTime(_))
                }
            },
        })
    }

    fn value(&mut self, schema: &Schema, value: &Value, path: &str, depth: usize) -> Result<()> {
        if depth > MAX_NESTING {
            return Err(depth_error());
        }
        self.growth.check(self.out.len())?;
        let plain = value.plain();
        match schema {
            Schema::Null => {
                if !plain.is_null() {
                    return Err(self.mismatch(schema, value, path));
                }
            }
            Schema::Boolean => match plain {
                Value::Bool(value) => self.out.push(u8::from(*value)),
                _ => return Err(self.mismatch(schema, value, path)),
            },
            Schema::Int | Schema::Long => {
                let Some(number) = integer(plain) else {
                    return Err(self.mismatch(schema, value, path));
                };
                if matches!(schema, Schema::Int) && i32::try_from(number).is_err() {
                    return Err(FormatError::at_path(
                        format!("`{number}` does not fit in an Avro `int`"),
                        path,
                    ));
                }
                write_long(&mut self.out, number);
            }
            Schema::Float | Schema::Double => {
                let Value::Number(number) = plain else {
                    return Err(self.mismatch(schema, value, path));
                };
                if !fits_float(schema, number) {
                    return Err(FormatError::at_path(
                        format!(
                            "`{}` is too large for an Avro `{}`",
                            number.to_canonical_string(),
                            self.describe(schema)
                        ),
                        path,
                    ));
                }
                if matches!(schema, Schema::Float) {
                    self.out.extend(number.to_f32().to_le_bytes());
                } else {
                    self.out.extend(number.to_f64().to_le_bytes());
                }
            }
            Schema::Bytes => match plain {
                Value::Binary(bytes) => write_bytes(&mut self.out, bytes),
                _ => return Err(self.mismatch(schema, value, path)),
            },
            Schema::String => match plain {
                Value::String(text) | Value::Uri(text) => {
                    write_bytes(&mut self.out, text.as_bytes())
                }
                _ => return Err(self.mismatch(schema, value, path)),
            },
            Schema::Array(items) => {
                let Some(values) = plain.items() else {
                    return Err(self.mismatch(schema, value, path));
                };
                if !values.is_empty() {
                    write_long(&mut self.out, item_count(values)?);
                    for (index, item) in values.iter().enumerate() {
                        self.value(items, &item, &format!("{path}[{index}]"), depth + 1)?;
                    }
                }
                write_long(&mut self.out, 0);
            }
            Schema::Map(values) => {
                let Value::Object(object) = plain else {
                    return Err(self.mismatch(schema, value, path));
                };
                self.unique_keys(object, path)?;
                if !object.is_empty() {
                    write_long(&mut self.out, object.len() as i64);
                    for (key, item) in object.iter() {
                        write_bytes(&mut self.out, key.name.as_bytes());
                        self.value(values, item, &format!("{path}.{}", key.name), depth + 1)?;
                    }
                }
                write_long(&mut self.out, 0);
            }
            Schema::Union(branches) => {
                let index = self
                    .branch(branches, value, depth)?
                    .ok_or_else(|| self.mismatch(schema, value, path))?;
                write_long(&mut self.out, index as i64);
                self.value(&branches[index], value, path, depth + 1)?;
            }
            Schema::Named(index) => match &self.schemas.named[*index] {
                Named::Record { fields, name } => {
                    let Value::Object(object) = plain else {
                        return Err(self.mismatch(schema, value, path));
                    };
                    self.unique_keys(object, path)?;
                    if let Some(key) = object
                        .keys()
                        .find(|key| !fields.iter().any(|field| *field.name == *key.name))
                    {
                        return Err(FormatError::at_path(
                            format!("the Avro record `{name}` has no field `{}`", key.name),
                            format!("{path}.{}", key.name),
                        ));
                    }
                    for field in fields {
                        let child = format!("{path}.{}", field.name);
                        let item = match object.get(&field.name) {
                            Some(item) => item.clone(),
                            None => match &field.default {
                                Some(default) => default.clone(),
                                None if self.fits(&field.schema, &lina_value::NULL, depth)? => {
                                    Value::Null
                                }
                                None => {
                                    return Err(FormatError::at_path(
                                        format!("the Avro field `{}` has no value", field.name),
                                        child,
                                    ));
                                }
                            },
                        };
                        self.value(&field.schema, &item, &child, depth + 1)?;
                    }
                }
                Named::Enum { symbols, name } => {
                    let symbol = plain
                        .as_str()
                        .and_then(|text| symbols.iter().position(|symbol| symbol == text))
                        .ok_or_else(|| {
                            FormatError::at_path(
                                format!(
                                    "`{}` is not a symbol of the Avro enum `{name}`",
                                    crate::scalar::scalar_text(plain).unwrap_or_default()
                                ),
                                path,
                            )
                        })?;
                    write_long(&mut self.out, symbol as i64);
                }
                Named::Fixed { size, name } => match plain {
                    Value::Binary(bytes) if bytes.len() == *size => {
                        self.out.extend_from_slice(bytes)
                    }
                    _ => {
                        return Err(FormatError::at_path(
                            format!("the Avro fixed type `{name}` needs a Binary of {size} bytes"),
                            path,
                        ));
                    }
                },
            },
            Schema::Logical(logical, base) => self.logical(*logical, base, value, path, depth)?,
        }
        Ok(())
    }

    fn logical(
        &mut self,
        logical: Logical,
        base: &Schema,
        value: &Value,
        path: &str,
        depth: usize,
    ) -> Result<()> {
        let plain = value.plain();
        let epoch = jiff::civil::Date::constant(1970, 1, 1);
        let number = |value: i64| Value::Number(Number::from_i64(value));
        let converted = match (logical, plain) {
            (Logical::Decimal { scale, precision }, Value::Number(number)) => {
                // Writers never round: a value that does not fit is an error.
                let rounded =
                    number.round_to_scale(i64::from(scale), lina_value::RoundingMode::Down);
                if rounded.cmp_value(number).is_ne() {
                    return Err(FormatError::at_path(
                        format!(
                            "`{}` has more decimal places than the Avro decimal's scale {scale}",
                            number.to_canonical_string()
                        ),
                        path,
                    ));
                }
                let text = rounded.to_plain_string();
                let negative = text.starts_with('-');
                let body = text.trim_start_matches('-');
                let (int, fraction) = body.split_once('.').unwrap_or((body, ""));
                let fraction: String = fraction
                    .chars()
                    .chain(std::iter::repeat('0'))
                    .take(scale as usize)
                    .collect();
                let digits = format!("{int}{fraction}");
                let digits = digits.trim_start_matches('0');
                let digits = if digits.is_empty() { "0" } else { digits };
                if let Some(precision) = precision
                    && digits.len() > precision as usize
                {
                    return Err(FormatError::at_path(
                        format!(
                            "`{}` has more digits than the Avro decimal's precision {precision}",
                            number.to_canonical_string()
                        ),
                        path,
                    ));
                }
                let size = match base {
                    Schema::Named(index) => match &self.schemas.named[*index] {
                        Named::Fixed { size, .. } => *size,
                        _ => 0,
                    },
                    _ => 0,
                };
                let bytes = twos_bytes(negative && digits != "0", digits, size);
                if size > 0 && bytes.len() > size {
                    return Err(FormatError::at_path(
                        format!(
                            "{} does not fit in {size} bytes",
                            number.to_canonical_string()
                        ),
                        path,
                    ));
                }
                Value::binary(bytes)
            }
            (Logical::Date, Value::Date(date)) => {
                let days = epoch
                    .until(*date)
                    .map_err(|cause| FormatError::at_path(cause.to_string(), path))?
                    .get_days();
                number(i64::from(days))
            }
            (Logical::TimeMillis | Logical::TimeMicros, Value::LocalTime(time)) => {
                let nanos = lina_value::temporal::nanos_of_day(*time);
                let unit = time_unit(logical);
                exact(nanos, unit, logical, value, path)?;
                number(nanos / unit)
            }
            (Logical::TimestampMillis | Logical::TimestampMicros, Value::DateTime(_))
            | (
                Logical::LocalTimestampMillis | Logical::LocalTimestampMicros,
                Value::LocalDateTime(_),
            ) => {
                let timestamp = match plain {
                    Value::DateTime(zoned) => zoned.timestamp(),
                    Value::LocalDateTime(local) => local
                        .to_zoned(jiff::tz::TimeZone::UTC)
                        .map_err(|cause| FormatError::at_path(cause.to_string(), path))?
                        .timestamp(),
                    _ => return Err(self.mismatch(base, value, path)),
                };
                let unit = time_unit(logical);
                exact(
                    i64::from(timestamp.subsec_nanosecond()),
                    unit,
                    logical,
                    value,
                    path,
                )?;
                number(if unit == 1_000_000 {
                    timestamp.as_millisecond()
                } else {
                    timestamp.as_microsecond()
                })
            }
            (Logical::Uuid, Value::String(_)) => value.clone(),
            _ => {
                return Err(self.mismatch(
                    &Schema::Logical(logical, Box::new(base.clone())),
                    value,
                    path,
                ));
            }
        };
        self.value(base, &converted, path, depth + 1)
    }
}

/// Whether a number is within the range of a `float` or `double`: it
/// does not round to an infinity.
fn fits_float(schema: &Schema, number: &Number) -> bool {
    if matches!(schema, Schema::Float) {
        number.to_f32().is_finite()
    } else {
        number.to_f64().is_finite()
    }
}

/// Nanoseconds per unit of a time or timestamp logical type.
fn time_unit(logical: Logical) -> i64 {
    match logical {
        Logical::TimeMillis | Logical::TimestampMillis | Logical::LocalTimestampMillis => 1_000_000,
        _ => 1000,
    }
}

/// Writers never round: a time finer than its logical type's unit is an error.
fn exact(nanos: i64, unit: i64, logical: Logical, value: &Value, path: &str) -> Result<()> {
    if nanos % unit == 0 {
        return Ok(());
    }
    let unit = if unit == 1_000_000 {
        "milliseconds"
    } else {
        "microseconds"
    };
    let text = crate::scalar::scalar_text(value).unwrap_or_default();
    Err(FormatError::at_path(
        format!(
            "`{text}` is more precise than the Avro `{}`, which holds whole {unit}",
            logical.name()
        ),
        path,
    ))
}

/// The sync marker of written files, derived from the schema text so that
/// output is deterministic. An FNV-style mix is enough: the marker only has
/// to be unlikely to occur in the data.
fn sync_marker(text: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (index, slot) in out.iter_mut().enumerate() {
        for byte in text.bytes().chain([index as u8]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        *slot = (hash >> 32) as u8 ^ hash as u8;
    }
    out
}

fn item_count(values: Items<'_>) -> Result<i64> {
    let len = match values {
        Items::Range(range) => range.count(),
        Items::Array(items) => items.len() as u64,
    };
    i64::try_from(len).map_err(|_| error("the item count is too large for an Avro block"))
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let schemas = load_schema(props)?;
    let is_array_schema = matches!(schemas.root, Schema::Array(_));
    let plain = value.plain();
    let values = match plain.items() {
        Some(items) if !is_array_schema => items,
        _ => Items::Array(std::slice::from_ref(value)),
    };
    let count = item_count(values)?;
    let mut encoder = Encoder {
        schemas: &schemas,
        out: Vec::new(),
        growth: props.progress(),
    };
    for (index, item) in values.iter().enumerate() {
        let path = if values.len() == 1 && !matches!(plain, Value::Array(_)) {
            String::new()
        } else {
            format!("[{index}]")
        };
        encoder.value(&schemas.root, &item, &path, 0)?;
    }
    let body = encoder.out;
    let sync = sync_marker(&schemas.text);
    let mut out = Vec::with_capacity(body.len() + schemas.text.len() + 64);
    out.extend_from_slice(MAGIC);
    write_long(&mut out, 2);
    write_bytes(&mut out, b"avro.codec");
    write_bytes(&mut out, b"null");
    write_bytes(&mut out, b"avro.schema");
    write_bytes(&mut out, schemas.text.as_bytes());
    write_long(&mut out, 0);
    out.extend_from_slice(&sync);
    if !values.is_empty() {
        write_long(&mut out, count);
        write_long(&mut out, body.len() as i64);
        out.extend_from_slice(&body);
        out.extend_from_slice(&sync);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct One(&'static str);

    impl crate::ResourceLoader for One {
        fn load(&self, _name: &str) -> Result<Vec<u8>> {
            Ok(self.0.as_bytes().to_vec())
        }
    }

    const SCHEMA: &str = r#"{"type": "record", "name": "Order", "namespace": "shop",
      "fields": [
        {"name": "id", "type": "long"},
        {"name": "note", "type": ["null", "string"], "default": null},
        {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID"]}},
        {"name": "amount", "type": {"type": "bytes", "logicalType": "decimal", "precision": 9, "scale": 2}},
        {"name": "placed", "type": {"type": "int", "logicalType": "date"}},
        {"name": "at", "type": {"type": "long", "logicalType": "timestamp-millis"}},
        {"name": "tags", "type": {"type": "array", "items": "string"}},
        {"name": "attrs", "type": {"type": "map", "values": "double"}},
        {"name": "next", "type": ["null", "Order"], "default": null}
      ]}"#;

    fn props() -> Properties {
        Properties::new()
            .with("schemaUrl", "order.avsc")
            .with_loader(Arc::new(One(SCHEMA)))
    }

    #[test]
    fn rejects_values_that_would_change() {
        let props = |schema: &'static str| {
            Properties::new()
                .with("schemaUrl", "x.avsc")
                .with_loader(Arc::new(One(schema)))
        };
        let decimal =
            props(r#"{"type": "bytes", "logicalType": "decimal", "precision": 4, "scale": 2}"#);
        let number = |text: &str| Value::Number(Number::parse(text).unwrap());
        assert!(write(&number("12.34"), &decimal).is_ok());
        assert!(write(&number("12.3"), &decimal).is_ok());
        let error = write(&number("12.345"), &decimal).unwrap_err();
        assert!(error.message.contains("scale 2"), "{error}");
        let error = write(&number("123.4"), &decimal).unwrap_err();
        assert!(error.message.contains("precision 4"), "{error}");
        let float = props(r#""float""#);
        assert!(write(&number("1.5"), &float).is_ok());
        let error = write(&number("1e300"), &float).unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
        let double = props(r#""double""#);
        assert!(write(&number("1e400"), &double).is_err());
        // No implicit conversions.
        let string = props(r#""string""#);
        assert!(write(&number("5"), &string).is_err());
        assert!(write(&Value::Bool(true), &string).is_err());
        let long = props(r#""long""#);
        assert!(write(&Value::from("5"), &long).is_err());
        let bytes = props(r#""bytes""#);
        assert!(write(&Value::from("x"), &bytes).is_err());
        let date = props(r#"{"type": "int", "logicalType": "date"}"#);
        assert!(write(&number("19000"), &date).is_err());
        let local = props(r#"{"type": "long", "logicalType": "local-timestamp-millis"}"#);
        let zoned =
            crate::literal::read(b"|2024-03-05T10:00:00+01:00|", &Properties::new()).unwrap();
        assert!(write(&zoned, &local).is_err());
    }

    #[test]
    fn rejects_times_finer_than_their_unit() {
        let props = |schema: &'static str| {
            Properties::new()
                .with("schemaUrl", "x.avsc")
                .with_loader(Arc::new(One(schema)))
        };
        let value = |text: &str| crate::literal::read(text.as_bytes(), &Properties::new()).unwrap();
        let millis = props(r#"{"type": "int", "logicalType": "time-millis"}"#);
        assert!(write(&value("|10:00:00.001|"), &millis).is_ok());
        let error = write(&value("|10:00:00.0001|"), &millis).unwrap_err();
        assert!(error.message.contains("whole milliseconds"), "{error}");
        let micros = props(r#"{"type": "long", "logicalType": "timestamp-micros"}"#);
        assert!(write(&value("|1960-01-01T00:00:00.000001Z|"), &micros).is_ok());
        assert!(write(&value("|1960-01-01T00:00:00.0000005Z|"), &micros).is_err());
        let local = props(r#"{"type": "long", "logicalType": "local-timestamp-millis"}"#);
        assert!(write(&value("|1969-12-31T23:59:59.9995|"), &local).is_err());
    }

    #[test]
    fn rejects_a_block_of_no_values_with_data() {
        let long = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(r#""long""#)));
        let mut bytes = write(&Value::from(1i64), &long).unwrap();
        // The block: count 1, size 1, the value 1, the sync marker.
        let at = bytes.len() - 19;
        assert_eq!(bytes[at..at + 3], [2, 2, 2]);
        assert!(read(&bytes, &Properties::new()).is_ok());
        bytes[at] = 0;
        let error = read(&bytes, &Properties::new()).unwrap_err();
        assert!(error.message.contains("bytes after its values"), "{error}");
    }

    #[test]
    fn reads_a_float_as_its_shortest_text() {
        let float = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(r#""float""#)));
        for text in ["0.1", "19.99", "-3.5", "16777216", "1E-45"] {
            let number = Value::Number(Number::parse(text).unwrap());
            let back = read(&write(&number, &float).unwrap(), &Properties::new()).unwrap();
            assert_eq!(back, Value::array(vec![number]), "{text}");
        }
    }

    #[test]
    fn floats_round_once_and_reach_the_largest_single() {
        let float = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(r#""float""#)));
        let data = |text: &str| {
            let bytes = write(&Value::Number(Number::parse(text).unwrap()), &float).unwrap();
            let value: [u8; 4] = bytes[bytes.len() - 20..bytes.len() - 16]
                .try_into()
                .unwrap();
            f32::from_le_bytes(value)
        };
        // The shortest text of the largest single, and a number just below
        // the midpoint to the next power of two, are not beyond the range.
        assert_eq!(data("3.4028235E+38"), f32::MAX);
        assert_eq!(data("3.40282356e38"), f32::MAX);
        // Halfway between 1 and the next single, plus a little: through a
        // double it would round to 1.
        assert_eq!(data("1.00000005960464477550"), 1.000_000_1);
        let error = write(&Value::Number(Number::parse("3.5e38").unwrap()), &float).unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
    }

    #[test]
    fn rejects_duplicate_record_and_map_keys() {
        let value = crate::literal::read(br#"{x: 1, x: 2}"#, &Properties::new()).unwrap();
        for schema in [
            r#"{"type":"record","name":"R","fields":[{"name":"x","type":"int"}]}"#,
            r#"{"type":"map","values":"int"}"#,
        ] {
            let props = Properties::new()
                .with("schemaUrl", "row.avsc")
                .with_loader(Arc::new(One(schema)));
            let error = write(&value, &props).unwrap_err();
            assert!(error.message.contains("given twice"), "{error}");
        }
    }

    #[test]
    fn records_take_only_their_fields() {
        let schema = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(
                r#"[{"type": "record", "name": "Empty", "fields": []},
                {"type": "record", "name": "Full", "fields": [{"name": "a", "type": "int"}]}]"#,
            )));
        let value = crate::literal::read(b"{a: 1}", &Properties::new()).unwrap();
        let back = read(&write(&value, &schema).unwrap(), &Properties::new()).unwrap();
        assert_eq!(
            back,
            crate::literal::read(b"[{a: 1}]", &Properties::new()).unwrap()
        );
        let record = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(
                r#"{"type": "record", "name": "R", "fields": [{"name": "a", "type": "int"}]}"#,
            )));
        // A branch fits only when the whole value does: not the map of ints.
        let union = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(r#"[{"type": "map", "values": "int"},
                {"type": "record", "name": "S", "fields": [{"name": "a", "type": "string"}]}]"#)));
        let text = crate::literal::read(br#"{a: "x"}"#, &Properties::new()).unwrap();
        let back = read(&write(&text, &union).unwrap(), &Properties::new()).unwrap();
        assert_eq!(
            back,
            crate::literal::read(br#"[{a: "x"}]"#, &Properties::new()).unwrap()
        );
        let extra = crate::literal::read(b"{a: 1, b: 2}", &Properties::new()).unwrap();
        let error = write(&extra, &record).unwrap_err();
        assert!(error.message.contains("has no field `b`"), "{error}");
    }

    #[test]
    fn a_named_decimal_keeps_its_logical_type() {
        let schema = Properties::new().with("schemaUrl", "x.avsc").with_loader(Arc::new(One(
            r#"{"type": "record", "name": "R", "fields": [
                {"name": "a", "type": {"type": "fixed", "name": "D", "size": 2, "logicalType": "decimal", "precision": 4, "scale": 1}},
                {"name": "b", "type": "D"}]}"#,
        )));
        let value = read(&[0x00, 0x7B, 0xFF, 0x85], &schema).unwrap();
        assert_eq!(
            value,
            crate::literal::read(b"{a: 12.3, b: -12.3}", &Properties::new()).unwrap()
        );
    }

    #[test]
    fn reports_an_empty_input() {
        let error = read(b"", &Properties::new()).unwrap_err();
        assert!(error.message.contains("the Avro input is empty"), "{error}");
        // A `null` value is no bytes at all.
        let null = Properties::new()
            .with("schemaUrl", "x.avsc")
            .with_loader(Arc::new(One(r#""null""#)));
        assert!(read(b"", &null).unwrap().is_null());
    }

    #[test]
    fn round_trips_a_container() {
        let input = crate::literal::read(
            br#"[{id: 1, note: "hi", status: "PAID", amount: -12.34, placed: |2024-03-05|,
                 at: |2024-03-05T10:00:00Z|, tags: ["a", "b"], attrs: {x: 1.5},
                 next: {id: 2, status: "NEW", amount: 0, placed: |1970-01-01|, at: |1970-01-01T00:00:00Z|, tags: [], attrs: {}}}]"#,
            &Properties::new(),
        )
        .unwrap();
        let bytes = write(&input, &props()).unwrap();
        assert_eq!(bytes, write(&input, &props()).unwrap());
        let back = read(&bytes, &Properties::new()).unwrap();
        let text = String::from_utf8(
            crate::json::write(&back, &Properties::new().with("indent", false)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            text,
            r#"[{"id":1,"note":"hi","status":"PAID","amount":-12.34,"placed":"2024-03-05","at":"2024-03-05T10:00:00Z","tags":["a","b"],"attrs":{"x":1.5},"next":{"id":2,"note":null,"status":"NEW","amount":0,"placed":"1970-01-01","at":"1970-01-01T00:00:00Z","tags":[],"attrs":{},"next":null}}]"#
        );
        let streamed: Vec<Value> = records(Box::new(&bytes[..]), &Properties::new())
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(Value::array(streamed), back);
    }

    #[test]
    fn decimals_use_twos_complement() {
        assert_eq!(twos_bytes(false, "0", 0), [0]);
        assert_eq!(twos_bytes(false, "128", 0), [0, 128]);
        assert_eq!(twos_bytes(true, "1", 0), [0xFF]);
        assert_eq!(twos_bytes(true, "128", 0), [0x80]);
        assert_eq!(twos_bytes(true, "129", 0), [0xFF, 0x7F]);
        assert_eq!(twos_bytes(true, "1", 4), [0xFF; 4]);
        assert_eq!(decimal_digits(&[1, 0]), "256");
    }

    #[test]
    fn reads_single_values_and_rejects_bad_data() {
        let props = Properties::new()
            .with("schemaUrl", "x")
            .with_loader(Arc::new(One(r#"{"type": "array", "items": "null"}"#)));
        // An array block claiming 2^62 nulls.
        let error = read(
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x40],
            &props,
        )
        .unwrap_err();
        assert!(error.message.contains("too many values"), "{error}");
        let value = read(&[0x04, 0x00], &props).unwrap();
        assert_eq!(value.as_array().unwrap().len(), 2);
        assert!(read(b"Obj\x01\x02", &Properties::new()).is_err());
        assert!(write(&lina_value::NULL, &Properties::new()).is_err());
    }

    /// Files fastavro wrote with each codec (`tests/data/avro`).
    #[test]
    fn reads_files_from_another_implementation() {
        let null = read(
            include_bytes!("../tests/data/avro/readings-null.avro"),
            &Properties::new(),
        )
        .unwrap();
        let deflate = read(
            include_bytes!("../tests/data/avro/readings-deflate.avro"),
            &Properties::new(),
        )
        .unwrap();
        let snappy = read(
            include_bytes!("../tests/data/avro/readings-snappy.avro"),
            &Properties::new(),
        )
        .unwrap();
        assert_eq!(null, deflate);
        assert_eq!(null, snappy);
        let items = null.as_array().unwrap();
        assert_eq!(items.len(), 300);
        let json = |value: &Value| {
            String::from_utf8(
                crate::json::write(value, &Properties::new().with("indent", false)).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(
            json(&items[1]),
            r#"{"sensor":"s1","seq":-148999997,"value":0.125,"ok":false,"kind":"TEMP","price":-1.963,"day":"2024-01-02","at":"2024-01-01T00:00:01.234567Z","tags":{"a":1,"b":-1},"raw":"AQD/"}"#
        );
        let props = Properties::new()
            .with("schemaUrl", "reading.avsc")
            .with_loader(Arc::new(One(include_str!(
                "../tests/data/avro/reading.avsc"
            ))));
        let bytes = write(&null, &props).unwrap();
        assert_eq!(read(&bytes, &Properties::new()).unwrap(), null);
    }

    #[test]
    fn bounds_nesting() {
        let props = Properties::new()
            .with("schemaUrl", "x")
            .with_loader(Arc::new(One(
                r#"{"type": "record", "name": "N", "fields": [{"name": "n", "type": ["null", "N"]}]}"#,
            )));
        let mut bytes = vec![0x02; 5000];
        bytes.push(0);
        let error = read(&bytes, &props).unwrap_err();
        assert!(error.message.contains("levels deep"), "{error}");
        let mut value = Value::object(Object::new());
        for _ in 0..1200 {
            value = Value::object(Object::from_entries(vec![("n".into(), value)]));
        }
        assert!(write(&value, &props).is_err());
    }

    #[test]
    fn compressed_blocks_stop_during_inflation() {
        use std::io::Write;
        struct Stop;
        impl crate::ProgressWatch for Stop {
            fn check(&self, len: usize) -> Result<()> {
                if len >= 64 * 1024 {
                    return Err(error("stopped"));
                }
                Ok(())
            }
        }
        let data = vec![b'a'; 128 * 1024];
        let mut deflate =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        deflate.write_all(&data).unwrap();
        let compressed = deflate.finish().unwrap();
        // One literal preceded by an unsigned varint and length - 1.
        let mut literal = vec![0x80, 0x80, 0x08, 62 << 2, 0xff, 0xff, 0x01];
        literal.extend_from_slice(&data);
        type Decode = fn(&[u8], usize, &crate::watch::Progress) -> Result<Vec<u8>>;
        for (decode, bytes) in [(inflate as Decode, compressed), (snappy, literal)] {
            assert_eq!(
                decode(&bytes, data.len(), &crate::watch::Progress::default()).unwrap(),
                data
            );
            let progress = crate::watch::Progress::new(Some(std::sync::Arc::new(Stop)));
            assert_eq!(
                decode(&bytes, data.len(), &progress).unwrap_err().message,
                "stopped"
            );
        }
    }

    #[test]
    fn decompresses_snappy() {
        // "abcabcabc": literal "abc" then a copy of 6 at offset 3.
        let block = [9, 0b0000_1000, b'a', b'b', b'c', 0b0000_1001, 3];
        let progress = crate::watch::Progress::default();
        assert_eq!(snappy(&block, 100, &progress).unwrap(), b"abcabcabc");
        assert!(snappy(&[9, 0b0000_1000, b'a'], 100, &progress).is_err());
        assert_eq!(crc32(b"123456789", &progress).unwrap(), 0xCBF4_3926);
    }
}
