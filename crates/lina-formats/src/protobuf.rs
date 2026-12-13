//! Protobuf (`application/protobuf`): one message in the binary wire
//! format, described by a compiled descriptor set. Built with the
//! `protobuf` feature.
//!
//! Both reader and writer need `descriptorUrl`, a `FileDescriptorSet` as
//! `protoc --include_imports --descriptor_set_out` writes it, and
//! `messageType`, the full name of the message (`shop.Order`).
//!
//! # Reader
//!
//! A message reads as an object with its fields in declaration order;
//! fields not on the wire are left out (also proto3 fields at their
//! default). Repeated fields are arrays, map fields objects, enums the
//! names of their values (unknown numbers stay numbers), 64-bit integers
//! exact numbers, `bytes` binaries, and nested messages and groups objects.
//! For a singular field, later scalars replace earlier ones and embedded
//! messages merge recursively. Unknown fields are skipped.
//! Well-known types read as their values:
//! `google.protobuf.Timestamp` as a DateTime in UTC, `Duration` as a
//! Period, the wrappers (`Int32Value`, `StringValue`, …) as the value they
//! wrap, `Struct`, `Value` and `ListValue` as objects, values and arrays,
//! and `Empty` as an empty object.
//!
//! # Writer
//!
//! An object is written as the message, fields in field-number order.
//! Keys that are not fields of the message are an error. Null values are
//! not written, nor are proto3 fields without presence at their default;
//! repeated scalars are packed in proto3 and when the field says so.
//! Values must have the field's type: numbers for numeric fields (whole
//! numbers in range for the integer types; a `float` or `double` that
//! would overflow is an error), Booleans for `bool`, Strings for `string`,
//! Binaries for `bytes`, and an enum value's name or number for enums.
//! Nothing is converted implicitly.
//!
//! # Limits
//!
//! Messages nest at most [`MAX_MESSAGE_DEPTH`] (100) deep, as in the
//! reference runtimes, and descriptors at most 100 deep.

use std::collections::{BTreeMap, HashMap, HashSet};

use lina_value::{Number, Object, ObjectBuilder, Value};

use crate::error::{FormatError, Result};
use crate::props::{Properties, PropertySpec};

pub(crate) const READER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("descriptorUrl"),
    PropertySpec::string("messageType"),
];

pub(crate) const WRITER_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::string("descriptorUrl"),
    PropertySpec::string("messageType"),
];

const MAX_DESCRIPTOR_DEPTH: usize = 100;

/// The deepest nesting of messages, as in the reference Protobuf runtimes.
pub const MAX_MESSAGE_DEPTH: usize = 100;

fn error(message: impl Into<String>) -> FormatError {
    FormatError::new(message)
}

fn depth_error() -> FormatError {
    error(format!(
        "the Protobuf messages are nested more than {MAX_MESSAGE_DEPTH} levels deep"
    ))
}

// ---------------------------------------------------------------- wire

struct Wire<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Wire<'a> {
    fn new(bytes: &'a [u8]) -> Wire<'a> {
        Wire { bytes, pos: 0 }
    }

    fn done(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn fail(&self, message: &str) -> FormatError {
        error(format!("invalid Protobuf data: {message}"))
            .with_location(crate::Location::Offset(self.pos as u64))
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value: u64 = 0;
        for shift in (0..70).step_by(7) {
            let Some(byte) = self.bytes.get(self.pos) else {
                return Err(self.fail("the data ends inside a varint"));
            };
            self.pos += 1;
            if shift == 63 && *byte > 1 {
                return Err(self.fail("a varint overflows"));
            }
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(self.fail("a varint is too long"))
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        if length > self.bytes.len() - self.pos {
            return Err(self.fail("the data ends early"));
        }
        let slice = &self.bytes[self.pos..self.pos + length];
        self.pos += length;
        Ok(slice)
    }

    fn delimited(&mut self) -> Result<&'a [u8]> {
        let length = self.varint()?;
        // A length too large for a `usize` (on a 32-bit target) is more
        // than the data holds, as it is on a 64-bit target.
        self.take(usize::try_from(length).unwrap_or(usize::MAX))
    }

    fn fixed32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn fixed64(&mut self) -> Result<u64> {
        let bytes = self.take(8)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(array))
    }

    /// The next tag: field number and wire type.
    fn tag(&mut self) -> Result<(u32, u8)> {
        let tag = self.varint()?;
        Ok((self.field_number(tag >> 3)?, (tag & 7) as u8))
    }

    fn field_number(&self, number: u64) -> Result<u32> {
        // A tag has 32 bits, of which the wire type takes three.
        match number {
            0 => Err(self.fail("a field has the number 0")),
            1..=0x1fff_ffff => Ok(number as u32),
            _ => Err(self.fail("a field number is too large")),
        }
    }

    /// Skips a value of `wire_type`; groups are skipped to their end tag.
    fn skip(&mut self, number: u32, wire_type: u8, depth: usize) -> Result<()> {
        if depth > MAX_MESSAGE_DEPTH {
            return Err(depth_error());
        }
        match wire_type {
            0 => {
                self.varint()?;
            }
            1 => {
                self.take(8)?;
            }
            2 => {
                self.delimited()?;
            }
            3 => loop {
                if self.done() {
                    return Err(self.fail("a group does not end"));
                }
                let (inner, kind) = self.tag()?;
                if kind == 4 {
                    if inner != number {
                        return Err(self.fail("a group ends with the wrong number"));
                    }
                    break;
                }
                self.skip(inner, kind, depth + 1)?;
            },
            5 => {
                self.take(4)?;
            }
            _ => return Err(self.fail("a field has an unknown wire type")),
        }
        Ok(())
    }
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn put_tag(out: &mut Vec<u8>, number: u32, wire_type: u8) {
    put_varint(out, (u64::from(number) << 3) | u64::from(wire_type));
}

fn put_delimited(out: &mut Vec<u8>, number: u32, bytes: &[u8]) {
    put_tag(out, number, 2);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

// ---------------------------------------------------------------- descriptors

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Double,
    Float,
    Int64,
    Uint64,
    Int32,
    Fixed64,
    Fixed32,
    Bool,
    String,
    Group,
    Message,
    Bytes,
    Uint32,
    Enum,
    Sfixed32,
    Sfixed64,
    Sint32,
    Sint64,
}

impl Kind {
    fn from_number(number: u64) -> Option<Kind> {
        Some(match number {
            1 => Kind::Double,
            2 => Kind::Float,
            3 => Kind::Int64,
            4 => Kind::Uint64,
            5 => Kind::Int32,
            6 => Kind::Fixed64,
            7 => Kind::Fixed32,
            8 => Kind::Bool,
            9 => Kind::String,
            10 => Kind::Group,
            11 => Kind::Message,
            12 => Kind::Bytes,
            13 => Kind::Uint32,
            14 => Kind::Enum,
            15 => Kind::Sfixed32,
            16 => Kind::Sfixed64,
            17 => Kind::Sint32,
            18 => Kind::Sint64,
            _ => return None,
        })
    }

    /// The wire type of one value.
    fn wire_type(self) -> u8 {
        match self {
            Kind::Double | Kind::Fixed64 | Kind::Sfixed64 => 1,
            Kind::Float | Kind::Fixed32 | Kind::Sfixed32 => 5,
            Kind::String | Kind::Bytes | Kind::Message => 2,
            Kind::Group => 3,
            _ => 0,
        }
    }

    fn packable(self) -> bool {
        !matches!(
            self,
            Kind::String | Kind::Bytes | Kind::Message | Kind::Group
        )
    }
}

#[derive(Debug)]
struct FieldDesc {
    name: String,
    number: u32,
    kind: Kind,
    repeated: bool,
    /// The full name of the message or enum type, without the leading dot.
    type_name: String,
    packed: Option<bool>,
    /// Whether presence is tracked: proto2, `optional` in proto3, oneofs
    /// and messages.
    presence: bool,
    /// The index of the `oneof` the field is a member of; not for the
    /// oneof that `optional` makes in proto3, which has only the field.
    oneof: Option<u64>,
}

#[derive(Debug)]
struct MessageDesc {
    fields: Vec<FieldDesc>,
    by_number: HashMap<u32, usize>,
    by_name: HashMap<String, usize>,
    map_entry: bool,
    /// Whether the file is proto3 or uses editions, where repeated
    /// scalars are packed by default.
    packed_default: bool,
}

/// The key of a map entry from an object key, which is always text: the
/// number or Boolean the reader wrote as text for the key types other than
/// `string`. Text that is neither stays text, and the writer refuses it.
fn map_key(entry: &MessageDesc, key: &str) -> Value {
    let kind = entry
        .by_number
        .get(&1)
        .map(|&index| entry.fields[index].kind);
    match kind {
        Some(Kind::String) | None => Value::string(key),
        Some(Kind::Bool) => match key {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::string(key),
        },
        Some(_) => Number::parse(key)
            .filter(|number| number.to_canonical_string() == key)
            .map_or_else(|| Value::string(key), Value::Number),
    }
}

#[derive(Debug, Default)]
struct Pool {
    messages: HashMap<String, MessageDesc>,
    enums: HashMap<String, Vec<(String, i32)>>,
}

/// A `string` on the wire, which MUST be UTF-8.
fn string(bytes: &[u8]) -> Result<String> {
    crate::encoding::utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| error("invalid Protobuf data: a string is not valid UTF-8"))
}

fn join(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_owned()
    } else {
        format!("{scope}.{name}")
    }
}

impl Pool {
    fn load(bytes: &[u8]) -> Result<Pool> {
        let mut pool = Pool::default();
        let mut wire = Wire::new(bytes);
        let bad = |_| error("the descriptor set is not a valid Protobuf `FileDescriptorSet`");
        while !wire.done() {
            let (number, kind) = wire.tag().map_err(bad)?;
            if number == 1 && kind == 2 {
                let file = wire.delimited().map_err(bad)?;
                pool.file(file)?;
            } else {
                wire.skip(number, kind, 0).map_err(bad)?;
            }
        }
        if pool.messages.is_empty() {
            return Err(error("the Protobuf descriptor set declares no messages"));
        }
        Ok(pool)
    }

    fn file(&mut self, bytes: &[u8]) -> Result<()> {
        let mut package = String::new();
        let mut messages = Vec::new();
        let mut enums = Vec::new();
        let mut syntax = String::new();
        let mut edition = false;
        let mut wire = Wire::new(bytes);
        while !wire.done() {
            let (number, kind) = wire.tag()?;
            match (number, kind) {
                (2, 2) => package = string(wire.delimited()?)?,
                (4, 2) => messages.push(wire.delimited()?),
                (5, 2) => enums.push(wire.delimited()?),
                (12, 2) => syntax = string(wire.delimited()?)?,
                (14, 0) => {
                    wire.varint()?;
                    edition = true;
                }
                _ => wire.skip(number, kind, 0)?,
            }
        }
        let packed_default = syntax == "proto3" || syntax == "editions" || edition;
        for message in messages {
            self.message(message, &package, packed_default, 0)?;
        }
        for item in enums {
            self.enumeration(item, &package)?;
        }
        Ok(())
    }

    fn enumeration(&mut self, bytes: &[u8], scope: &str) -> Result<()> {
        let mut name = String::new();
        let mut values = Vec::new();
        let mut wire = Wire::new(bytes);
        while !wire.done() {
            let (number, kind) = wire.tag()?;
            match (number, kind) {
                (1, 2) => name = string(wire.delimited()?)?,
                (2, 2) => {
                    let mut value = Wire::new(wire.delimited()?);
                    let (mut symbol, mut code) = (String::new(), 0i32);
                    while !value.done() {
                        let (number, kind) = value.tag()?;
                        match (number, kind) {
                            (1, 2) => symbol = string(value.delimited()?)?,
                            (2, 0) => code = value.varint()? as i32,
                            _ => value.skip(number, kind, 0)?,
                        }
                    }
                    values.push((symbol, code));
                }
                _ => wire.skip(number, kind, 0)?,
            }
        }
        self.enums.insert(join(scope, &name), values);
        Ok(())
    }

    fn message(
        &mut self,
        bytes: &[u8],
        scope: &str,
        packed_default: bool,
        depth: usize,
    ) -> Result<()> {
        if depth > MAX_DESCRIPTOR_DEPTH {
            return Err(error(
                "the Protobuf descriptor set nests messages too deeply",
            ));
        }
        let mut name = String::new();
        let mut fields = Vec::new();
        let mut nested = Vec::new();
        let mut enums = Vec::new();
        let mut map_entry = false;
        let mut wire = Wire::new(bytes);
        while !wire.done() {
            let (number, kind) = wire.tag()?;
            match (number, kind) {
                (1, 2) => name = string(wire.delimited()?)?,
                (2, 2) => fields.push(wire.delimited()?),
                (3, 2) => nested.push(wire.delimited()?),
                (4, 2) => enums.push(wire.delimited()?),
                (7, 2) => {
                    let mut options = Wire::new(wire.delimited()?);
                    while !options.done() {
                        let (number, kind) = options.tag()?;
                        if (number, kind) == (7, 0) {
                            map_entry = options.varint()? != 0;
                        } else {
                            options.skip(number, kind, 0)?;
                        }
                    }
                }
                _ => wire.skip(number, kind, 0)?,
            }
        }
        let full = join(scope, &name);
        let fields = fields
            .into_iter()
            .map(|field| Pool::field(field, packed_default))
            .collect::<Result<Vec<_>>>()?;
        let mut by_number = HashMap::with_capacity(fields.len());
        let mut by_name = HashMap::with_capacity(fields.len());
        for (index, field) in fields.iter().enumerate() {
            if by_number.insert(field.number, index).is_some() {
                return Err(error(format!(
                    "the Protobuf message `{full}` declares field number {} twice",
                    field.number
                )));
            }
            if by_name.insert(field.name.clone(), index).is_some() {
                return Err(error(format!(
                    "the Protobuf message `{full}` declares the field `{}` twice",
                    field.name
                )));
            }
        }
        for child in nested {
            self.message(child, &full, packed_default, depth + 1)?;
        }
        for item in enums {
            self.enumeration(item, &full)?;
        }
        if self.messages.contains_key(&full) {
            return Err(error(format!(
                "the Protobuf descriptor set declares the message `{full}` twice"
            )));
        }
        self.messages.insert(
            full,
            MessageDesc {
                fields,
                by_number,
                by_name,
                map_entry,
                packed_default,
            },
        );
        Ok(())
    }

    fn field(bytes: &[u8], proto3: bool) -> Result<FieldDesc> {
        let mut field = FieldDesc {
            name: String::new(),
            number: 0,
            kind: Kind::Int32,
            repeated: false,
            type_name: String::new(),
            packed: None,
            presence: !proto3,
            oneof: None,
        };
        let mut wire = Wire::new(bytes);
        let mut optional = false;
        while !wire.done() {
            let (number, kind) = wire.tag()?;
            match (number, kind) {
                (1, 2) => field.name = string(wire.delimited()?)?,
                (3, 0) => {
                    let number = wire.varint()?;
                    field.number = wire.field_number(number)?;
                    if (19_000..=19_999).contains(&field.number) {
                        return Err(error(format!(
                            "the Protobuf field number {number} is reserved"
                        )));
                    }
                }
                (4, 0) => field.repeated = wire.varint()? == 3,
                (5, 0) => {
                    let code = wire.varint()?;
                    field.kind = Kind::from_number(code)
                        .ok_or_else(|| error(format!("unknown Protobuf field type {code}")))?;
                }
                (6, 2) => {
                    let name = string(wire.delimited()?)?;
                    field.type_name = name.trim_start_matches('.').to_owned();
                }
                (8, 2) => {
                    let mut options = Wire::new(wire.delimited()?);
                    while !options.done() {
                        let (number, kind) = options.tag()?;
                        if (number, kind) == (2, 0) {
                            field.packed = Some(options.varint()? != 0);
                        } else {
                            options.skip(number, kind, 0)?;
                        }
                    }
                }
                (9, 0) => field.oneof = Some(wire.varint()?),
                (17, 0) => optional = wire.varint()? != 0,
                _ => wire.skip(number, kind, 0)?,
            }
        }
        if field.number == 0 || field.name.is_empty() {
            return Err(error(
                "a Protobuf field in the descriptor set has no name or number",
            ));
        }
        if field.repeated && field.oneof.is_some() {
            return Err(error("a repeated Protobuf field cannot belong to a oneof"));
        }
        field.presence |=
            field.oneof.is_some() || optional || matches!(field.kind, Kind::Message | Kind::Group);
        if optional {
            field.oneof = None;
        }
        Ok(field)
    }

    fn message_desc(&self, name: &str) -> Result<&MessageDesc> {
        self.messages
            .get(name.trim_start_matches('.'))
            .ok_or_else(|| {
                error(format!(
                    "the Protobuf message type `{name}` is not in the descriptor set"
                ))
            })
    }
}

fn setup(props: &Properties) -> Result<(Pool, String)> {
    let Some(message) = props.string("messageType")? else {
        return Err(error("the property `messageType` is required"));
    };
    let pool = Pool::load(&props.load_resource("descriptorUrl")?)?;
    let message = message.trim_start_matches('.').to_owned();
    pool.message_desc(&message)?;
    Ok((pool, message))
}

// ---------------------------------------------------------------- reading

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

/// A singular message can arrive in several parts. Keep the decoded
/// fields until its parent is complete, before mapping well-known types
/// (for example Timestamp) to values that would lose field presence.
/// Keep only fields present on the wire, indexed by declaration order.
struct Fields<'p> {
    desc: &'p MessageDesc,
    values: BTreeMap<usize, Value>,
    lists: HashMap<usize, Vec<Value>>,
    messages: HashMap<usize, Fields<'p>>,
    selected: HashMap<u64, usize>,
}

impl<'p> Fields<'p> {
    fn new(desc: &'p MessageDesc) -> Self {
        Self {
            desc,
            values: BTreeMap::new(),
            lists: HashMap::new(),
            messages: HashMap::new(),
            selected: HashMap::new(),
        }
    }
}

struct Reader<'p> {
    pool: &'p Pool,
    /// The host's watch, called as fields are read.
    progress: crate::watch::Progress,
}

impl<'p> Reader<'p> {
    fn scalar(&self, field: &FieldDesc, wire: &mut Wire<'_>) -> Result<Value> {
        Ok(match field.kind {
            Kind::Double => float(f64::from_bits(wire.fixed64()?)),
            Kind::Float => float32(f32::from_bits(wire.fixed32()?)),
            Kind::Int64 => Value::Number(Number::from_i64(wire.varint()? as i64)),
            Kind::Uint64 => Value::Number(Number::from_u64(wire.varint()?)),
            Kind::Int32 => Value::Number(Number::from_i64(i64::from(wire.varint()? as i32))),
            Kind::Uint32 => Value::Number(Number::from_i64(i64::from(wire.varint()? as u32))),
            Kind::Fixed64 => Value::Number(Number::from_u64(wire.fixed64()?)),
            Kind::Fixed32 => Value::Number(Number::from_i64(i64::from(wire.fixed32()?))),
            Kind::Sfixed64 => Value::Number(Number::from_i64(wire.fixed64()? as i64)),
            Kind::Sfixed32 => Value::Number(Number::from_i64(i64::from(wire.fixed32()? as i32))),
            Kind::Sint32 | Kind::Sint64 => {
                let raw = wire.varint()?;
                let value = ((raw >> 1) as i64) ^ -((raw & 1) as i64);
                let value = if field.kind == Kind::Sint32 {
                    i64::from(value as i32)
                } else {
                    value
                };
                Value::Number(Number::from_i64(value))
            }
            Kind::Bool => Value::Bool(wire.varint()? != 0),
            Kind::Enum => {
                let code = wire.varint()? as i32;
                match self
                    .pool
                    .enums
                    .get(&field.type_name)
                    .and_then(|values| values.iter().find(|(_, known)| *known == code))
                {
                    Some((name, _)) => Value::string(name.as_str()),
                    None => Value::Number(Number::from_i64(i64::from(code))),
                }
            }
            Kind::String => Value::string(string(wire.delimited()?)?),
            Kind::Bytes => Value::binary(wire.delimited()?.to_vec()),
            Kind::Message | Kind::Group => return Err(wire.fail("expected a scalar field")),
        })
    }

    fn message(&self, name: &str, bytes: &[u8], depth: usize) -> Result<Value> {
        let mut fields = Fields::new(self.pool.message_desc(name)?);
        self.merge(name, &mut Wire::new(bytes), None, depth, &mut fields)?;
        self.finish(name, fields, depth)
    }

    /// Parse each length-delimited fragment in its own window. Concatenating
    /// the bytes could let a malformed record consume part of its successor.
    /// Groups instead share their parent's cursor up to their matching end.
    fn merge(
        &self,
        name: &str,
        wire: &mut Wire<'_>,
        group: Option<u32>,
        depth: usize,
        fields: &mut Fields<'p>,
    ) -> Result<()> {
        if depth > MAX_MESSAGE_DEPTH {
            return Err(depth_error());
        }
        let desc = fields.desc;
        while !wire.done() {
            self.progress.check(0)?;
            let (number, wire_type) = wire.tag()?;
            if wire_type == 4 {
                return if group == Some(number) {
                    Ok(())
                } else {
                    Err(wire.fail("a group ends with the wrong number"))
                };
            }
            let Some(&index) = desc.by_number.get(&number) else {
                wire.skip(number, wire_type, depth)?;
                continue;
            };
            let field = &desc.fields[index];
            if field.repeated && wire_type == 2 && field.kind.packable() {
                let mut packed = Wire::new(wire.delimited()?);
                if !packed.done() {
                    let list = fields.lists.entry(index).or_default();
                    while !packed.done() {
                        self.progress.check(0)?;
                        list.push(self.scalar(field, &mut packed)?);
                    }
                }
                continue;
            }
            if wire_type != field.kind.wire_type() {
                return Err(wire.fail(&format!(
                    "field `{name}.{}` (number {number}) has wire type {wire_type}, expected {}",
                    field.name,
                    field.kind.wire_type()
                )));
            }
            if let Some(oneof) = field.oneof
                && let Some(previous) = fields.selected.insert(oneof, index)
                && previous != index
            {
                fields.values.remove(&previous);
                fields.messages.remove(&previous);
            }
            let value = if matches!(field.kind, Kind::Message | Kind::Group) {
                let child = &field.type_name;
                let desc = self.pool.message_desc(child)?;
                let mut part = fields
                    .messages
                    .remove(&index)
                    .unwrap_or_else(|| Fields::new(desc));
                if field.kind == Kind::Group {
                    self.merge(child, wire, Some(number), depth + 1, &mut part)?;
                } else {
                    let mut fragment = Wire::new(wire.delimited()?);
                    self.merge(child, &mut fragment, None, depth + 1, &mut part)?;
                }
                if !field.repeated {
                    fields.messages.insert(index, part);
                    continue;
                }
                self.finish(child, part, depth + 1)?
            } else {
                self.scalar(field, wire)?
            };
            if field.repeated {
                fields.lists.entry(index).or_default().push(value);
            } else {
                fields.values.insert(index, value);
            }
        }
        if group.is_some() {
            return Err(wire.fail("a group does not end"));
        }
        Ok(())
    }

    fn finish(&self, name: &str, fields: Fields<'_>, depth: usize) -> Result<Value> {
        let Fields {
            desc,
            mut values,
            lists,
            messages,
            ..
        } = fields;
        for (index, parts) in messages {
            self.progress.check(0)?;
            let child = &desc.fields[index].type_name;
            values.insert(index, self.finish(child, parts, depth + 1)?);
        }
        for (index, items) in lists {
            self.progress.check(0)?;
            let field = &desc.fields[index];
            let value = if field.kind == Kind::Message
                && let Some(entry) = self.pool.messages.get(&field.type_name)
                && entry.map_entry
            {
                self.map(entry, items, depth)?
            } else {
                Value::array(items)
            };
            values.insert(index, value);
        }
        let mut out = ObjectBuilder::with_capacity(values.len());
        for (index, value) in values {
            self.progress.check(0)?;
            out.push(desc.fields[index].name.as_str(), value);
        }
        let object = out.build();
        Ok(well_known(name, &object).unwrap_or_else(|| Value::object(object)))
    }

    /// A map field from its entries. A key or value missing from an entry
    /// is its field's default, and a key that occurs more than once keeps
    /// its last value, in the place of its first.
    fn map(&self, entry: &MessageDesc, items: Vec<Value>, depth: usize) -> Result<Value> {
        let part = |number: u32| entry.by_number.get(&number).map(|&i| &entry.fields[i]);
        let mut keys: Vec<String> = Vec::with_capacity(items.len());
        let mut values: Vec<Value> = Vec::with_capacity(items.len());
        // Where each key is in `keys`, so a map of many entries is read in
        // linear time.
        let mut places: HashMap<String, usize> = HashMap::with_capacity(items.len());
        for item in items {
            self.progress.check(0)?;
            let Value::Object(pair) = item.plain() else {
                continue;
            };
            let key = match (pair.get("key"), part(1)) {
                (Some(key), _) => key.clone(),
                (None, Some(field)) => self.default_value(field, depth)?,
                (None, None) => Value::string(""),
            };
            let key = crate::scalar::scalar_text(&key)
                .map(|key| key.into_owned())
                .unwrap_or_default();
            let value = match (pair.get("value"), part(2)) {
                (Some(value), _) => value.clone(),
                (None, Some(field)) => self.default_value(field, depth)?,
                (None, None) => Value::Null,
            };
            match places.get(&key) {
                Some(&index) => values[index] = value,
                None => {
                    places.insert(key.clone(), keys.len());
                    keys.push(key);
                    values.push(value);
                }
            }
        }
        let mut map = ObjectBuilder::with_capacity(keys.len());
        for (key, value) in keys.into_iter().zip(values) {
            map.push(key.as_str(), value);
        }
        Ok(Value::object(map.build()))
    }

    /// The value of a field that is not on the wire: zero, `false`, empty,
    /// an enum's first value, or a message read from no fields.
    fn default_value(&self, field: &FieldDesc, depth: usize) -> Result<Value> {
        Ok(match field.kind {
            Kind::Bool => Value::Bool(false),
            Kind::String => Value::string(""),
            Kind::Bytes => Value::binary(Vec::new()),
            Kind::Enum => self
                .pool
                .enums
                .get(&field.type_name)
                .and_then(|values| values.first())
                .map_or_else(
                    || Value::Number(Number::from_i64(0)),
                    |(name, _)| Value::string(name.as_str()),
                ),
            Kind::Message | Kind::Group => self.message(&field.type_name, &[], depth + 1)?,
            _ => Value::Number(Number::from_i64(0)),
        })
    }
}

fn int_of(value: Option<&Value>) -> i64 {
    value
        .and_then(Value::as_number)
        .and_then(Number::to_i64)
        .unwrap_or(0)
}

/// The value a well-known type stands for.
fn well_known(name: &str, values: &Object) -> Option<Value> {
    let get = |field: &str| values.get(field);
    Some(match name {
        "google.protobuf.Timestamp" => {
            let seconds = int_of(get("seconds"));
            let nanos = int_of(get("nanos"));
            let timestamp = jiff::Timestamp::new(seconds, nanos as i32).ok()?;
            Value::datetime(timestamp.to_zoned(jiff::tz::TimeZone::UTC))
        }
        "google.protobuf.Duration" => {
            let seconds = int_of(get("seconds"));
            let nanos = int_of(get("nanos"));
            lina_value::Period::duration(seconds, nanos).map(Value::Period)?
        }
        "google.protobuf.DoubleValue"
        | "google.protobuf.FloatValue"
        | "google.protobuf.Int64Value"
        | "google.protobuf.UInt64Value"
        | "google.protobuf.Int32Value"
        | "google.protobuf.UInt32Value"
        | "google.protobuf.BoolValue"
        | "google.protobuf.StringValue"
        | "google.protobuf.BytesValue" => match get("value") {
            Some(value) => value.clone(),
            None => match name {
                "google.protobuf.BoolValue" => Value::Bool(false),
                "google.protobuf.StringValue" => Value::string(""),
                "google.protobuf.BytesValue" => Value::binary(Vec::new()),
                _ => Value::Number(Number::from_i64(0)),
            },
        },
        "google.protobuf.Empty" => Value::object(Object::new()),
        "google.protobuf.Struct" => get("fields")
            .cloned()
            .unwrap_or_else(|| Value::object(Object::new())),
        "google.protobuf.ListValue" => get("values")
            .cloned()
            .unwrap_or_else(|| Value::array(Vec::new())),
        "google.protobuf.Value" => {
            for field in [
                "null_value",
                "number_value",
                "string_value",
                "bool_value",
                "struct_value",
                "list_value",
            ] {
                if let Some(value) = get(field) {
                    return Some(if field == "null_value" {
                        Value::Null
                    } else {
                        value.clone()
                    });
                }
            }
            Value::Null
        }
        _ => return None,
    })
}

pub(crate) fn read(bytes: &[u8], props: &Properties) -> Result<Value> {
    let (pool, message) = setup(props)?;
    Reader {
        pool: &pool,
        progress: props.progress(),
    }
    .message(&message, bytes, 0)
}

// ---------------------------------------------------------------- writing

struct Writer<'p> {
    pool: &'p Pool,
    growth: crate::watch::Progress,
}

fn integer(value: &Value) -> Option<i128> {
    match value.plain() {
        Value::Number(number) if number.is_integer() => number
            .to_i64()
            .map(i128::from)
            .or_else(|| number.to_canonical_string().parse().ok()),
        _ => None,
    }
}

impl Writer<'_> {
    /// Whether a value is its field's default, which proto3 fields without
    /// presence do not write: an enum also by the name of its value 0.
    fn is_default(&self, field: &FieldDesc, value: &Value) -> bool {
        match value.plain() {
            Value::Bool(value) => !value,
            Value::Number(number) => number.is_zero(),
            Value::String(name) if field.kind == Kind::Enum => self
                .pool
                .enums
                .get(&field.type_name)
                .and_then(|values| values.iter().find(|(known, _)| known == &**name))
                .is_some_and(|(_, code)| *code == 0),
            Value::String(text) => text.is_empty(),
            Value::Binary(bytes) => bytes.is_empty(),
            _ => false,
        }
    }

    fn mismatch(&self, field: &FieldDesc, value: &Value, path: &str) -> FormatError {
        FormatError::at_path(
            format!(
                "cannot write {} as the Protobuf `{}` field `{}`",
                crate::error::a(value.type_name()),
                format!("{:?}", field.kind).to_lowercase(),
                field.name
            ),
            path,
        )
    }

    fn range(&self, field: &FieldDesc, value: i128, path: &str) -> FormatError {
        FormatError::at_path(
            format!(
                "{value} is out of range for the {:?} field `{}`",
                field.kind, field.name
            ),
            path,
        )
    }

    /// Encodes one value of `field` without its tag.
    fn scalar(
        &self,
        field: &FieldDesc,
        value: &Value,
        out: &mut Vec<u8>,
        path: &str,
        depth: usize,
    ) -> Result<()> {
        let plain = value.plain();
        let int = || integer(plain).ok_or_else(|| self.mismatch(field, value, path));
        match field.kind {
            Kind::Double | Kind::Float => {
                let Value::Number(number) = plain else {
                    return Err(self.mismatch(field, value, path));
                };
                let too_large = if field.kind == Kind::Float {
                    !number.to_f32().is_finite()
                } else {
                    !number.to_f64().is_finite()
                };
                if too_large {
                    return Err(FormatError::at_path(
                        format!(
                            "`{}` is too large for the {} field `{}`",
                            number.to_canonical_string(),
                            format!("{:?}", field.kind).to_lowercase(),
                            field.name
                        ),
                        path,
                    ));
                }
                if field.kind == Kind::Float {
                    out.extend(number.to_f32().to_le_bytes());
                } else {
                    out.extend(number.to_f64().to_le_bytes());
                }
            }
            Kind::Int64 | Kind::Int32 | Kind::Uint64 | Kind::Uint32 => {
                let value = int()?;
                let (min, max) = match field.kind {
                    Kind::Int64 => (i128::from(i64::MIN), i128::from(i64::MAX)),
                    Kind::Int32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
                    Kind::Uint64 => (0, i128::from(u64::MAX)),
                    _ => (0, i128::from(u32::MAX)),
                };
                if value < min || value > max {
                    return Err(self.range(field, value, path));
                }
                // Negative int32 values are sign-extended to 64 bits.
                put_varint(
                    out,
                    if value < 0 {
                        value as i64 as u64
                    } else {
                        value as u64
                    },
                );
            }
            Kind::Sint32 | Kind::Sint64 => {
                let value = int()?;
                let (min, max) = if field.kind == Kind::Sint32 {
                    (i128::from(i32::MIN), i128::from(i32::MAX))
                } else {
                    (i128::from(i64::MIN), i128::from(i64::MAX))
                };
                if value < min || value > max {
                    return Err(self.range(field, value, path));
                }
                let value = value as i64;
                put_varint(out, ((value << 1) ^ (value >> 63)) as u64);
            }
            Kind::Fixed32 | Kind::Sfixed32 => {
                let value = int()?;
                let ok = if field.kind == Kind::Fixed32 {
                    (0..=i128::from(u32::MAX)).contains(&value)
                } else {
                    (i128::from(i32::MIN)..=i128::from(i32::MAX)).contains(&value)
                };
                if !ok {
                    return Err(self.range(field, value, path));
                }
                out.extend((value as u32).to_le_bytes());
            }
            Kind::Fixed64 | Kind::Sfixed64 => {
                let value = int()?;
                let ok = if field.kind == Kind::Fixed64 {
                    (0..=i128::from(u64::MAX)).contains(&value)
                } else {
                    (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&value)
                };
                if !ok {
                    return Err(self.range(field, value, path));
                }
                out.extend((value as u64).to_le_bytes());
            }
            Kind::Bool => match plain {
                Value::Bool(value) => out.push(u8::from(*value)),
                _ => return Err(self.mismatch(field, value, path)),
            },
            Kind::Enum => {
                let code = match plain {
                    Value::String(name) => self
                        .pool
                        .enums
                        .get(&field.type_name)
                        .and_then(|values| values.iter().find(|(known, _)| known == &**name))
                        .map(|(_, code)| i128::from(*code))
                        .ok_or_else(|| {
                            FormatError::at_path(
                                format!(
                                    "`{name}` is not a value of the enum `{}`",
                                    field.type_name
                                ),
                                path,
                            )
                        })?,
                    _ => int()?,
                };
                if code < i128::from(i32::MIN) || code > i128::from(i32::MAX) {
                    return Err(self.range(field, code, path));
                }
                put_varint(out, code as i64 as u64);
            }
            Kind::String => {
                let (Value::String(text) | Value::Uri(text)) = plain else {
                    return Err(self.mismatch(field, value, path));
                };
                put_varint(out, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Kind::Bytes => {
                let Value::Binary(bytes) = plain else {
                    return Err(self.mismatch(field, value, path));
                };
                put_varint(out, bytes.len() as u64);
                out.extend_from_slice(bytes);
            }
            Kind::Message => {
                let body = self.message(&field.type_name, value, path, depth + 1)?;
                put_varint(out, body.len() as u64);
                out.extend_from_slice(&body);
            }
            Kind::Group => {
                let body = self.message(&field.type_name, value, path, depth + 1)?;
                out.extend_from_slice(&body);
                put_tag(out, field.number, 4);
            }
        }
        Ok(())
    }

    fn known(&self, name: &str, value: &Value, path: &str) -> Result<Option<Value>> {
        let plain = value.plain();
        let entries = |pairs: Vec<(&str, Value)>| {
            Value::object(Object::from_entries(
                pairs
                    .into_iter()
                    .map(|(key, value)| (key.into(), value))
                    .collect(),
            ))
        };
        let number = |value: i64| Value::Number(Number::from_i64(value));
        Ok(Some(match (name, plain) {
            ("google.protobuf.Timestamp", Value::DateTime(zoned)) => {
                let timestamp = zoned.timestamp();
                entries(vec![
                    ("seconds", number(timestamp.as_second())),
                    ("nanos", number(i64::from(timestamp.subsec_nanosecond()))),
                ])
            }
            ("google.protobuf.Duration", Value::Period(period)) => {
                let nanos = period.total_nanos().ok_or_else(|| {
                    FormatError::at_path(
                        "cannot write a Period with months or years as a `google.protobuf.Duration`",
                        path,
                    )
                })?;
                entries(vec![
                    ("seconds", number((nanos / 1_000_000_000) as i64)),
                    ("nanos", number((nanos % 1_000_000_000) as i64)),
                ])
            }
            (
                "google.protobuf.DoubleValue"
                | "google.protobuf.FloatValue"
                | "google.protobuf.Int64Value"
                | "google.protobuf.UInt64Value"
                | "google.protobuf.Int32Value"
                | "google.protobuf.UInt32Value"
                | "google.protobuf.BoolValue"
                | "google.protobuf.StringValue"
                | "google.protobuf.BytesValue",
                other,
            ) if !matches!(other, Value::Object(_)) => entries(vec![("value", other.clone())]),
            ("google.protobuf.Struct", Value::Object(_)) => {
                entries(vec![("fields", plain.clone())])
            }
            ("google.protobuf.ListValue", other)
                if other.items().is_some() =>
            {
                entries(vec![("values", other.clone())])
            }
            ("google.protobuf.Value", other) => struct_value(other).ok_or_else(|| {
                FormatError::at_path(
                    format!(
                        "cannot write {} as a `google.protobuf.Value`: it holds null, booleans, numbers, strings, objects and arrays",
                        crate::error::a(other.type_name())
                    ),
                    if path.is_empty() { "(root)" } else { path },
                )
            })?,
            _ => return Ok(None),
        }))
    }

    fn message(&self, name: &str, value: &Value, path: &str, depth: usize) -> Result<Vec<u8>> {
        if depth > MAX_MESSAGE_DEPTH {
            return Err(depth_error());
        }
        match self.known(name, value, path)? {
            Some(converted) => self.message_object(name, &converted, path, depth),
            None => self.message_object(name, value, path, depth),
        }
    }

    fn message_object(
        &self,
        name: &str,
        value: &Value,
        path: &str,
        depth: usize,
    ) -> Result<Vec<u8>> {
        let desc = self.pool.message_desc(name)?;
        let Value::Object(object) = value.plain() else {
            return Err(FormatError::at_path(
                format!(
                    "the Protobuf message `{name}` must be written from an Object, not {}",
                    crate::error::a(value.type_name())
                ),
                if path.is_empty() { "(root)" } else { path },
            ));
        };
        // Every key is a field, once, and of a oneof only one member has a
        // value: the reader would drop any other.
        let mut order = BTreeMap::new();
        let mut members: HashMap<u64, &str> = HashMap::new();
        for (key, value) in object.iter() {
            self.growth.check(0)?;
            let Some(&index) = desc.by_name.get(&*key.name) else {
                return Err(FormatError::at_path(
                    format!(
                        "`{}` is not a field of the Protobuf message `{name}`",
                        key.name
                    ),
                    format!("{path}.{}", key.name),
                ));
            };
            let field = &desc.fields[index];
            if order.insert(field.number, (field, value)).is_some() {
                return Err(FormatError::at_path(
                    format!(
                        "the field `{}` of the Protobuf message `{name}` is given twice",
                        key.name
                    ),
                    format!("{path}.{}", key.name),
                ));
            }
            if let Some(oneof) = field.oneof
                && !value.is_null()
                && let Some(first) = members.insert(oneof, &*key.name)
            {
                return Err(FormatError::at_path(
                    format!(
                        "`{first}` and `{}` are members of one oneof of the Protobuf message `{name}`, which holds one of them",
                        key.name
                    ),
                    format!("{path}.{}", key.name),
                ));
            }
        }
        let mut out = Vec::new();
        for (field, value) in order.into_values() {
            self.growth.check(out.len())?;
            if value.is_null() {
                continue;
            }
            let child = format!("{path}.{}", field.name);
            if !field.repeated {
                if !field.presence && self.is_default(field, value) {
                    continue;
                }
                put_tag(&mut out, field.number, field.kind.wire_type());
                self.scalar(field, value, &mut out, &child, depth)?;
                continue;
            }
            if field.kind == Kind::Message
                && let Some(entry) = self.pool.messages.get(&field.type_name)
                && entry.map_entry
            {
                let Some(map) = value.as_object() else {
                    return Err(FormatError::at_path(
                        format!("the map field `{}` must be an Object", field.name),
                        child,
                    ));
                };
                let mut seen = HashSet::new();
                for (index, (key, item)) in map.iter().enumerate() {
                    self.growth.check(out.len())?;
                    if !seen.insert(&key.name) {
                        return Err(FormatError::at_path(
                            format!("the Protobuf map key `{}` is given twice", key.name),
                            format!("{child}.{}", key.name),
                        ));
                    }
                    let pair = Value::object(Object::from_entries(vec![
                        ("key".into(), map_key(entry, &key.name)),
                        ("value".into(), item.clone()),
                    ]));
                    put_tag(&mut out, field.number, field.kind.wire_type());
                    self.scalar(field, &pair, &mut out, &format!("{child}[{index}]"), depth)?;
                }
                continue;
            }
            let Some(items) = value.items() else {
                return Err(FormatError::at_path(
                    format!("the repeated field `{}` must be an Array", field.name),
                    child,
                ));
            };
            let packed = field.kind.packable() && field.packed.unwrap_or(desc.packed_default);
            let mut body = Vec::new();
            for (index, item) in items.iter().enumerate() {
                self.growth.check(out.len().saturating_add(body.len()))?;
                let target = if packed {
                    &mut body
                } else {
                    put_tag(&mut out, field.number, field.kind.wire_type());
                    &mut out
                };
                self.scalar(field, &item, target, &format!("{child}[{index}]"), depth)?;
            }
            if !body.is_empty() {
                put_delimited(&mut out, field.number, &body);
            }
        }
        Ok(out)
    }
}

/// A value as the fields of a `google.protobuf.Value`, or `None` for a
/// value it cannot hold. Objects and arrays stay as they are: they are
/// converted again when they are written as a `Struct` or a `ListValue`.
fn struct_value(value: &Value) -> Option<Value> {
    let one =
        |key: &str, value: Value| Value::object(Object::from_entries(vec![(key.into(), value)]));
    Some(match value.plain() {
        Value::Null => one("null_value", Value::string("NULL_VALUE")),
        Value::Bool(value) => one("bool_value", Value::Bool(*value)),
        Value::Number(number) => one("number_value", Value::Number(number.clone())),
        Value::String(text) => one("string_value", Value::string(&**text)),
        Value::Object(_) => one("struct_value", value.plain().clone()),
        other if other.items().is_some() => one("list_value", other.clone()),
        _ => return None,
    })
}

pub(crate) fn write(value: &Value, props: &Properties) -> Result<Vec<u8>> {
    let (pool, message) = setup(props)?;
    Writer {
        pool: &pool,
        growth: props.progress(),
    }
    .message(&message, value, "", 0)
}

#[cfg(test)]
mod tests;
