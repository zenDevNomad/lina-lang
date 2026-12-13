//! Reading flat file records.

use std::io::Read;
use std::ops::Deref;

use lina_value::{BigDecimal, Number, ObjectBuilder, Type, Value, temporal};

use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::streaming::Records;

use super::codec::Codec;
use super::schema::{Element, ElementKind, Field, FieldType, Item, ItemKind, Justify, Sign};
use super::{Missing, RECORD_PARSING, Setup};

/// How records are delimited (`recordParsing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parsing {
    /// Every record is a line of exactly its layout's length.
    Strict,
    /// Lines may be shorter or longer than their layout.
    Lenient,
    /// Records follow each other without terminators.
    NoTerminator,
    /// The whole input is one record.
    SingleRecord,
}

struct Options {
    parsing: Parsing,
    keep_empty: bool,
    /// The host's watch, called as records are read.
    progress: crate::watch::Progress,
}

impl Options {
    fn new(props: &Properties) -> Result<Options> {
        let parsing = match props.choice("recordParsing", RECORD_PARSING)? {
            Some("lenient") => Parsing::Lenient,
            Some("noTerminator") => Parsing::NoTerminator,
            Some("singleRecord") => Parsing::SingleRecord,
            _ => Parsing::Strict,
        };
        Ok(Options {
            parsing,
            keep_empty: props.bool_or("keepEmptyStrings", false)?,
            progress: props.progress(),
        })
    }
}

/// A unit records are measured in: a byte or a character.
pub(crate) trait Unit: Copy + Eq + std::fmt::Debug + 'static {
    /// The text of `units`; an error for bytes the encoding does not map.
    fn text(units: &[Self], codec: &Codec) -> std::result::Result<String, String>;
    fn bytes(units: &[Self]) -> Option<&[u8]>;
    fn of(ch: char, codec: &Codec) -> Self;
}

impl Unit for u8 {
    fn text(units: &[u8], codec: &Codec) -> std::result::Result<String, String> {
        codec.decode(units)
    }

    fn bytes(units: &[u8]) -> Option<&[u8]> {
        Some(units)
    }

    fn of(ch: char, codec: &Codec) -> u8 {
        codec.byte(ch)
    }
}

impl Unit for char {
    fn text(units: &[char], _codec: &Codec) -> std::result::Result<String, String> {
        Ok(units.iter().collect())
    }

    fn bytes(_units: &[char]) -> Option<&[u8]> {
        None
    }

    fn of(ch: char, _codec: &Codec) -> char {
        ch
    }
}

/// The characters that matter while reading, as units.
struct Marks<U> {
    lf: U,
    cr: U,
    /// EBCDIC's next-line character, a terminator too.
    nel: Option<U>,
    space: U,
    zero: U,
    nul: U,
}

impl<U: Unit> Marks<U> {
    fn new(codec: &Codec) -> Marks<U> {
        Marks {
            lf: U::of('\n', codec),
            cr: U::of('\r', codec),
            nel: codec.is_ebcdic().then(|| U::of('\u{85}', codec)),
            space: U::of(' ', codec),
            zero: U::of('0', codec),
            nul: U::of('\0', codec),
        }
    }

    fn is_terminator(&self, unit: U) -> bool {
        unit == self.lf || unit == self.cr || self.nel == Some(unit)
    }
}

/// Appends more units to a buffer; `false` at the end of the input.
type Fill<'r, U> = Box<dyn FnMut(&mut Vec<U>) -> Result<bool> + 'r>;

/// Buffered units, refilled from a reader when streaming.
pub(crate) struct Cursor<'r, U> {
    buf: Vec<U>,
    start: usize,
    eof: bool,
    fill: Option<Fill<'r, U>>,
}

impl<'r, U: Unit> Cursor<'r, U> {
    fn whole(units: Vec<U>) -> Cursor<'r, U> {
        Cursor {
            buf: units,
            start: 0,
            eof: true,
            fill: None,
        }
    }

    fn streaming(fill: Fill<'r, U>) -> Cursor<'r, U> {
        Cursor {
            buf: Vec::new(),
            start: 0,
            eof: false,
            fill: Some(fill),
        }
    }

    fn rest(&self) -> &[U] {
        &self.buf[self.start..]
    }

    /// Reads until at least `n` units are buffered or the input ends.
    fn ensure(&mut self, n: usize) -> Result<()> {
        while !self.eof && self.buf.len() - self.start < n {
            if self.start > 0 && self.start * 2 > self.buf.len() {
                self.buf.drain(..self.start);
                self.start = 0;
            }
            match &mut self.fill {
                Some(fill) => {
                    if !fill(&mut self.buf)? {
                        self.eof = true;
                    }
                }
                None => self.eof = true,
            }
        }
        Ok(())
    }

    fn consume(&mut self, n: usize) {
        self.start = (self.start + n).min(self.buf.len());
    }

    /// The next line and the length of its terminator, or `None` at the
    /// end of the input.
    fn line(&mut self, marks: &Marks<U>, limit: usize) -> Result<Option<(usize, usize)>> {
        let mut scanned = 0;
        loop {
            let rest = self.rest();
            if let Some(index) = rest[scanned..]
                .iter()
                .position(|unit| marks.is_terminator(*unit))
            {
                let end = scanned + index;
                if rest[end] == marks.cr {
                    if end + 1 == rest.len() && !self.eof {
                        self.ensure(rest.len() + 1)?;
                        continue;
                    }
                    let crlf = self.rest().get(end + 1) == Some(&marks.lf);
                    return Ok(Some((end, if crlf { 2 } else { 1 })));
                }
                return Ok(Some((end, 1)));
            }
            scanned = rest.len();
            if scanned > limit {
                return Err(FormatError::new(format!(
                    "a record is longer than {limit} without a terminator"
                )));
            }
            if self.eof {
                return Ok((scanned > 0).then_some((scanned, 0)));
            }
            self.ensure(scanned + 8192)?;
        }
    }
}

/// Reads the fields of one record.
struct Fields<'a, U: Unit> {
    setup: &'a Setup,
    options: &'a Options,
    marks: &'a Marks<U>,
    units: &'a [U],
    pos: usize,
    /// Whether the record may end early.
    lenient: bool,
    /// Numeric values read so far, for `dependsOn`.
    numbers: Vec<(String, i64)>,
    record: u64,
}

fn number(negative: bool, digits: &str, scale: u32) -> Option<Number> {
    let digits = digits.trim_start_matches('0');
    let mut text = String::with_capacity(digits.len() + 3);
    if negative {
        text.push('-');
    }
    if scale == 0 {
        text.push_str(if digits.is_empty() { "0" } else { digits });
    } else {
        let scale = scale as usize;
        // Padded by hand: `format!` widths stop at 65,535, and a copybook
        // may declare `V9(92002)`.
        let mut padded = "0".repeat((scale + 1).saturating_sub(digits.len()));
        padded.push_str(digits);
        let (int, fraction) = padded.split_at(padded.len() - scale);
        text.push_str(int);
        text.push('.');
        text.push_str(fraction);
    }
    let decimal: BigDecimal = text.parse().ok()?;
    Some(Number::from_decimal(decimal))
}

/// The digit and sign an overpunched character carries.
fn overpunch(ch: char) -> Option<(char, bool)> {
    Some(match ch {
        '0'..='9' => (ch, false),
        '{' => ('0', false),
        'A'..='I' => (char::from(b'1' + (ch as u8 - b'A')), false),
        '}' => ('0', true),
        'J'..='R' => (char::from(b'1' + (ch as u8 - b'J')), true),
        _ => return None,
    })
}

fn display_number(text: &str, field: &Field) -> std::result::Result<Number, String> {
    let invalid = || format!("`{text}` is not a valid number");
    let mut chars: Vec<char> = text.chars().collect();
    let mut negative = false;
    match field.sign {
        Sign::Leading if !chars.is_empty() => match chars.remove(0) {
            '-' => negative = true,
            '+' | ' ' => {}
            _ => return Err(invalid()),
        },
        Sign::Trailing if !chars.is_empty() => match chars.pop() {
            Some('-') => negative = true,
            Some('+' | ' ') => {}
            _ => return Err(invalid()),
        },
        Sign::Overpunch => {
            if let Some(last) = chars.iter().rposition(|ch| *ch != ' ')
                && let Some((digit, minus)) = overpunch(chars[last])
            {
                chars[last] = digit;
                negative = minus;
            } else if chars.iter().any(|ch| *ch != ' ') {
                return Err(invalid());
            }
        }
        _ => {}
    }
    let body: String = chars.into_iter().collect();
    let fill = field.fill.filter(|fill| *fill != '0' && *fill != ' ');
    let mut body = body.trim_matches(' ');
    if let Some(fill) = fill {
        body = body.trim_matches(fill).trim_matches(' ');
    }
    if let Some(rest) = body.strip_prefix('-') {
        negative = !negative;
        body = rest.trim_start_matches(' ');
    } else if let Some(rest) = body.strip_prefix('+') {
        body = rest.trim_start_matches(' ');
    } else if let Some(rest) = body.strip_suffix('-') {
        negative = !negative;
        body = rest.trim_end_matches(' ');
    } else if let Some(rest) = body.strip_suffix('+') {
        body = rest.trim_end_matches(' ');
    }
    if negative && field.sign == Sign::Unsigned {
        return Err(format!("`{text}` is negative, but the value is unsigned"));
    }
    let (int, fraction) = match body.split_once('.') {
        Some((int, fraction)) if field.implicit == 0 => (int, fraction),
        Some(_) => return Err(invalid()),
        None => (body, ""),
    };
    if !int
        .chars()
        .chain(fraction.chars())
        .all(|ch| ch.is_ascii_digit())
    {
        return Err(invalid());
    }
    let digits = format!("{int}{fraction}");
    let scale = field.implicit + fraction.len() as u32;
    number(negative, &digits, scale).ok_or_else(invalid)
}

fn zoned_bytes(bytes: &[u8], field: &Field) -> std::result::Result<Number, String> {
    let invalid = || format!("{bytes:02X?} is not a valid zoned decimal");
    let mut digits = String::with_capacity(bytes.len());
    let mut negative = false;
    for (index, byte) in bytes.iter().enumerate() {
        let (zone, digit) = (byte >> 4, byte & 0x0F);
        if *byte == 0x40 && digits.chars().all(|ch| ch == '0') && index + 1 < bytes.len() {
            digits.push('0');
            continue;
        }
        if digit > 9 {
            return Err(invalid());
        }
        if index + 1 == bytes.len() {
            match zone {
                0xD | 0xB => negative = true,
                0xC | 0xA | 0xE | 0xF => {}
                _ => return Err(invalid()),
            }
        } else if zone != 0xF {
            return Err(invalid());
        }
        digits.push(char::from(b'0' + digit));
    }
    if negative && !field.signed {
        return Err(invalid());
    }
    number(negative, &digits, field.implicit).ok_or_else(invalid)
}

fn packed(bytes: &[u8], field: &Field) -> std::result::Result<Number, String> {
    let invalid = || format!("{bytes:02X?} is not a valid packed decimal");
    let mut digits = String::with_capacity(bytes.len() * 2);
    let mut negative = false;
    for (index, byte) in bytes.iter().enumerate() {
        let (high, low) = (byte >> 4, byte & 0x0F);
        if high > 9 {
            return Err(invalid());
        }
        digits.push(char::from(b'0' + high));
        if index + 1 == bytes.len() {
            match low {
                0xD | 0xB => negative = true,
                0xC | 0xA | 0xE | 0xF => {}
                _ => return Err(invalid()),
            }
        } else {
            if low > 9 {
                return Err(invalid());
            }
            digits.push(char::from(b'0' + low));
        }
    }
    // The writer refuses a negative number for an unsigned field.
    if negative && !field.signed {
        return Err(format!(
            "{bytes:02X?} is negative, but the value is unsigned"
        ));
    }
    number(negative, &digits, field.implicit).ok_or_else(invalid)
}

fn binary(bytes: &[u8], field: &Field) -> std::result::Result<Number, String> {
    let mut value: i128 = if field.signed && bytes.first().is_some_and(|byte| byte & 0x80 != 0) {
        -1
    } else {
        0
    };
    for byte in bytes {
        value = (value << 8) | i128::from(*byte);
    }
    if !field.signed && bytes.len() == 16 && value < 0 {
        // An unsigned 128-bit value above `i128::MAX`.
        let unsigned = value as u128;
        return number(false, &unsigned.to_string(), field.implicit)
            .ok_or_else(|| "invalid binary value".to_owned());
    }
    let negative = value < 0;
    number(negative, &value.unsigned_abs().to_string(), field.implicit)
        .ok_or_else(|| "invalid binary value".to_owned())
}

fn temporal_value(text: &str, field: &Field) -> std::result::Result<Value, String> {
    let ty = match field.ty {
        FieldType::Date => Type::Date,
        FieldType::DateTime => Type::DateTime,
        FieldType::LocalDateTime => Type::LocalDateTime,
        FieldType::Time => Type::Time,
        _ => Type::LocalTime,
    };
    match &field.pattern {
        Some(pattern) => temporal::parse_with_pattern(text, &ty, pattern, None),
        None => temporal::parse_iso(text, &ty)
            .ok_or_else(|| format!("`{text}` is not a valid {}", ty.name())),
    }
}

impl<U: Unit> Fields<'_, U> {
    fn error(&self, message: impl Into<String>, name: &str) -> FormatError {
        FormatError::at(
            format!("{} (field `{name}`)", message.into()),
            self.record,
            self.pos as u64 + 1,
        )
    }

    fn elements(&mut self, elements: &[Element], out: &mut ObjectBuilder) -> Result<bool> {
        let mut any = false;
        for element in elements {
            let name = element.name.as_deref().unwrap_or("FILLER");
            let count = match &element.depends_on {
                Some(subject) => {
                    let actual = self
                        .numbers
                        .iter()
                        .rev()
                        .find(|(known, _)| known == subject)
                        .map_or(0, |(_, value)| *value);
                    if actual < 0 || actual as u64 > element.count as u64 {
                        return Err(self.error(
                            format!(
                                "`{subject}` is {actual}, but the value occurs at most {} times",
                                element.count
                            ),
                            name,
                        ));
                    }
                    actual as usize
                }
                None => element.count,
            };
            if element.name.is_none() {
                self.pos += element.unit_length() * count;
            } else if element.repeated {
                let mut items = Vec::with_capacity(count.min(1024));
                let mut present = 0;
                for _ in 0..count {
                    match self.occurrence(element)? {
                        Some(value) => {
                            items.push(value);
                            present = items.len();
                        }
                        None => items.push(Value::Null),
                    }
                }
                items.truncate(present);
                any |= present > 0;
                out.push(element.key.clone(), Value::array(items));
            } else if let Some(value) = self.occurrence(element)? {
                any = true;
                out.push(element.key.clone(), value);
            }
            if element.depends_on.is_some() && !self.setup.truncate_depending_on {
                self.pos += element.unit_length() * (element.count - count);
            }
        }
        Ok(any)
    }

    fn occurrence(&mut self, element: &Element) -> Result<Option<Value>> {
        match &element.kind {
            ElementKind::Group(children) => {
                let mut builder = ObjectBuilder::new();
                let any = self.elements(children, &mut builder)?;
                Ok(any.then(|| Value::object(builder.build())))
            }
            ElementKind::Field(field) => {
                let name = element.name.as_deref().unwrap_or("FILLER");
                let value = self.field(name, field)?;
                if value.is_none() && element.required && self.setup.check_required {
                    return Err(self.error("a required value is missing", name));
                }
                if let (Some(Value::Number(number)), true) = (&value, element.count == 1)
                    && let Some(int) = number.to_i64()
                {
                    self.numbers.push((name.to_owned(), int));
                }
                Ok(value)
            }
        }
    }

    fn is_missing(&self, units: &[U], field: &Field) -> bool {
        if units.is_empty() {
            return true;
        }
        // Every byte pattern of a binary field is a value: all NUL is 0, and
        // spaces or `0` characters are numbers too.
        if matches!(field.ty, FieldType::Binary | FieldType::Bytes) {
            return false;
        }
        let all = |unit: U| units.iter().all(|known| *known == unit);
        match self.setup.missing {
            Missing::None => false,
            Missing::Spaces => all(self.marks.space),
            Missing::Zeroes => all(self.marks.zero),
            Missing::Nulls => all(self.marks.nul),
        }
    }

    fn field(&mut self, name: &str, field: &Field) -> Result<Option<Value>> {
        let start = self.pos.min(self.units.len());
        let end = (self.pos + field.length).min(self.units.len());
        let units = &self.units[start..end];
        if end - start < field.length {
            if !self.lenient {
                return Err(self.error("the record ends inside the value", name));
            }
            if field.ty.is_binary() && !units.is_empty() {
                return Err(self.error("the record ends inside a binary value", name));
            }
        }
        let value = if self.is_missing(units, field) {
            match &field.default {
                Some(default) => Some(default.clone()),
                None if self.options.keep_empty && field.ty == FieldType::String => {
                    Some(Value::string(""))
                }
                None => None,
            }
        } else {
            Some(
                self.decode(units, field)
                    .map_err(|message| self.error(message, name))?,
            )
        };
        self.pos += field.length;
        Ok(value)
    }

    fn decode(&self, units: &[U], field: &Field) -> std::result::Result<Value, String> {
        let codec = &self.setup.codec;
        Ok(match field.ty {
            FieldType::String => {
                let text = U::text(units, codec)?;
                Value::string(match (field.justify, field.fill) {
                    (_, None) | (Justify::None, _) => text,
                    (Justify::Left, Some(fill)) => text.trim_end_matches(fill).to_owned(),
                    (Justify::Right, Some(fill)) => text.trim_start_matches(fill).to_owned(),
                })
            }
            FieldType::Integer | FieldType::Decimal => {
                Value::Number(display_number(&U::text(units, codec)?, field)?)
            }
            FieldType::Zoned => match U::bytes(units) {
                Some(bytes) if codec.is_ebcdic() => Value::Number(zoned_bytes(bytes, field)?),
                _ => Value::Number(display_number(&U::text(units, codec)?, field)?),
            },
            FieldType::Packed | FieldType::Binary | FieldType::Bytes => {
                let Some(bytes) = U::bytes(units) else {
                    return Err("binary values need byte records".to_owned());
                };
                match field.ty {
                    FieldType::Packed => Value::Number(packed(bytes, field)?),
                    FieldType::Binary => Value::Number(binary(bytes, field)?),
                    _ => Value::binary(bytes.to_vec()),
                }
            }
            FieldType::Boolean => {
                let text = U::text(units, codec)?;
                let text = text.trim();
                if text.eq_ignore_ascii_case(field.true_value.trim()) {
                    Value::Bool(true)
                } else if text.eq_ignore_ascii_case(field.false_value.trim()) {
                    Value::Bool(false)
                } else {
                    return Err(format!("`{text}` is not a valid Boolean"));
                }
            }
            _ => {
                let text = U::text(units, codec)?;
                temporal_value(text.trim(), field)?
            }
        })
    }
}

/// Reads records from a cursor.
struct RecordReader<'r, S: Deref<Target = Setup>, U: Unit> {
    setup: S,
    options: Options,
    marks: Marks<U>,
    cursor: Cursor<'r, U>,
    record: u64,
    /// The longest record any layout describes.
    max_length: usize,
    done: bool,
}

impl<'r, S: Deref<Target = Setup>, U: Unit> RecordReader<'r, S, U> {
    fn new(setup: S, options: Options, cursor: Cursor<'r, U>) -> RecordReader<'r, S, U> {
        let max_length = setup.schema.tag_length
            + setup
                .schema
                .segments
                .iter()
                .map(|segment| segment.length())
                .max()
                .unwrap_or(0);
        RecordReader {
            marks: Marks::new(&setup.codec),
            setup,
            options,
            cursor,
            record: 0,
            max_length,
            done: false,
        }
    }

    /// The layout of a record.
    fn segment_of(&self, units: &[U]) -> Result<usize> {
        let schema = &self.setup.schema;
        let tag_length = schema.tag_length;
        let tag = || {
            let end = tag_length.min(units.len());
            U::text(&units[..end], &self.setup.codec)
                .map_err(|message| FormatError::at(message, self.record, 1))
        };
        if let Some(index) = self.setup.single_segment() {
            if tag_length > 0
                && let Some(expected) = &schema.segments[index].tag
                && tag()?.trim_end() != expected.trim_end()
            {
                return Err(FormatError::at(
                    format!(
                        "the record has the tag `{}`, but the segment `{}` has `{expected}`",
                        tag()?.trim_end(),
                        schema.segments[index].id
                    ),
                    self.record,
                    1,
                ));
            }
            return Ok(index);
        }
        let found = tag()?;
        let found = found.trim_end();
        schema
            .segments
            .iter()
            .position(|segment| segment.tag.as_deref().map(str::trim_end) == Some(found))
            .ok_or_else(|| {
                FormatError::at(
                    format!("the record has the unknown tag `{found}`"),
                    self.record,
                    1,
                )
            })
    }

    /// Parses one record from `units`; returns its layout, its value and
    /// how many units it took.
    fn parse(&self, units: &[U], lenient: bool, exact: bool) -> Result<(usize, Value, usize)> {
        let index = self.segment_of(units)?;
        let segment = &self.setup.schema.segments[index];
        let tag_length = self.setup.schema.tag_length;
        let fixed = !self.setup.truncate_depending_on;
        if exact && fixed && units.len() != tag_length + segment.length() {
            return Err(FormatError::at(
                format!(
                    "the record is {} long, but the segment `{}` is {}",
                    units.len(),
                    segment.id,
                    tag_length + segment.length()
                ),
                self.record,
                1,
            ));
        }
        let mut fields = Fields {
            setup: &self.setup,
            options: &self.options,
            marks: &self.marks,
            units,
            pos: tag_length,
            lenient,
            numbers: Vec::new(),
            record: self.record,
        };
        let mut builder = ObjectBuilder::new();
        fields.elements(&segment.elements, &mut builder)?;
        if exact && fields.pos != units.len() {
            return Err(FormatError::at(
                format!(
                    "the record is {} long, but the segment `{}` takes {}",
                    units.len(),
                    segment.id,
                    fields.pos
                ),
                self.record,
                1,
            ));
        }
        Ok((
            index,
            Value::object(builder.build()),
            fields.pos.min(units.len()),
        ))
    }

    /// Whether records are split into lines before they are parsed.
    fn by_lines(&self) -> bool {
        matches!(self.options.parsing, Parsing::Strict | Parsing::Lenient)
            && !self.setup.schema.has_binary()
    }

    fn next_record(&mut self) -> Result<Option<(usize, Value)>> {
        if self.done {
            return Ok(None);
        }
        let parsing = self.options.parsing;
        if parsing == Parsing::SingleRecord {
            self.done = true;
            self.cursor.ensure(usize::MAX)?;
            let mut rest = self.cursor.rest();
            if let Some(last) = rest.last()
                && *last == self.marks.lf
            {
                rest = &rest[..rest.len() - 1];
            }
            if let Some(last) = rest.last()
                && *last == self.marks.cr
            {
                rest = &rest[..rest.len() - 1];
            }
            if rest.is_empty() {
                return Ok(None);
            }
            self.record = 1;
            let (index, value, _) = self.parse(rest, true, false)?;
            return Ok(Some((index, value)));
        }
        if self.by_lines() {
            loop {
                let Some((length, terminator)) = self
                    .cursor
                    .line(&self.marks, self.max_length.max(1) * 2 + 1024)?
                else {
                    self.done = true;
                    return Ok(None);
                };
                self.record += 1;
                if length == 0 {
                    self.cursor.consume(terminator);
                    if parsing == Parsing::Lenient {
                        continue;
                    }
                    if self.cursor.rest().is_empty() {
                        self.done = true;
                        return Ok(None);
                    }
                    return Err(FormatError::at("the record is empty", self.record, 1));
                }
                let lenient = parsing == Parsing::Lenient;
                let line = &self.cursor.rest()[..length];
                let (index, value, _) = self.parse(line, lenient, !lenient)?;
                self.cursor.consume(length + terminator);
                return Ok(Some((index, value)));
            }
        }
        // Records measured by their layouts.
        self.cursor.ensure(self.max_length + 2)?;
        let rest = self.cursor.rest();
        if rest.is_empty() || rest.iter().all(|unit| self.marks.is_terminator(*unit)) {
            self.done = true;
            return Ok(None);
        }
        self.record += 1;
        let (index, value, used) = self.parse(rest, false, false)?;
        self.cursor.consume(used);
        if parsing != Parsing::NoTerminator {
            let rest = self.cursor.rest();
            match rest {
                [first, second, ..] if *first == self.marks.cr && *second == self.marks.lf => {
                    self.cursor.consume(2)
                }
                [first, ..] if self.marks.is_terminator(*first) => self.cursor.consume(1),
                [] => {}
                _ if parsing == Parsing::Strict => {
                    return Err(FormatError::at(
                        "the record is longer than its segment",
                        self.record,
                        used as u64 + 1,
                    ));
                }
                _ => {}
            }
        }
        Ok(Some((index, value)))
    }

    fn wrap(&self, index: usize, value: Value) -> Value {
        if self.setup.single_segment().is_some() {
            return value;
        }
        let mut builder = ObjectBuilder::new();
        builder.push(self.setup.schema.segments[index].id.as_str(), value);
        Value::object(builder.build())
    }

    fn read_all(mut self) -> Result<Value> {
        let mut records = Vec::new();
        while let Some((index, value)) = self.next_record()? {
            self.options.progress.check(0)?;
            records.push((index, value, self.record));
        }
        match self.setup.structure {
            Some(structure) => {
                let items = &self.setup.schema.structures[structure].items;
                let mut pos = 0;
                let value = match_items(items, &records, &mut pos)?;
                if let Some((index, _, record)) = records.get(pos) {
                    return Err(FormatError::at(
                        format!(
                            "the segment `{}` is not expected here",
                            self.setup.schema.segments[*index].id
                        ),
                        *record,
                        1,
                    ));
                }
                Ok(value)
            }
            None => Ok(Value::array(
                records
                    .into_iter()
                    .map(|(index, value, _)| self.wrap(index, value))
                    .collect(),
            )),
        }
    }
}

fn starts(item: &Item, segment: usize) -> bool {
    match &item.kind {
        ItemKind::Segment(index) => *index == segment,
        ItemKind::Group(children) => {
            for child in children {
                if starts(child, segment) {
                    return true;
                }
                if child.min > 0 {
                    return false;
                }
            }
            false
        }
    }
}

fn match_items(items: &[Item], records: &[(usize, Value, u64)], pos: &mut usize) -> Result<Value> {
    let mut out = ObjectBuilder::new();
    for item in items {
        let mut values = Vec::new();
        loop {
            if item.max.is_some_and(|max| values.len() >= max) {
                break;
            }
            let Some((segment, value, _)) = records.get(*pos) else {
                break;
            };
            if !starts(item, *segment) {
                break;
            }
            match &item.kind {
                ItemKind::Segment(_) => {
                    values.push(value.clone());
                    *pos += 1;
                }
                ItemKind::Group(children) => {
                    let before = *pos;
                    values.push(match_items(children, records, pos)?);
                    if *pos == before {
                        break;
                    }
                }
            }
        }
        if values.len() < item.min {
            let record = records
                .get(*pos)
                .map_or(records.len() as u64 + 1, |(_, _, n)| *n);
            return Err(FormatError::at(
                format!("the required `{}` is missing", item.key),
                record,
                1,
            ));
        }
        if item.repeated {
            out.push(item.key.as_str(), Value::array(values));
        } else if let Some(value) = values.pop() {
            out.push(item.key.as_str(), value);
        }
    }
    Ok(Value::object(out.build()))
}

fn chars_of(bytes: &[u8], setup: &Setup) -> Result<Vec<char>> {
    match &setup.codec {
        Codec::Chars(charset) => Ok(crate::encoding::decode_strict(bytes, *charset)?
            .chars()
            .collect()),
        _ => Ok(Vec::new()),
    }
}

pub(crate) fn read(bytes: &[u8], setup: &Setup, props: &Properties) -> Result<Value> {
    let options = Options::new(props)?;
    if setup.codec.is_chars() {
        let cursor = Cursor::whole(chars_of(bytes, setup)?);
        RecordReader::new(setup, options, cursor).read_all()
    } else {
        let cursor = Cursor::whole(bytes.to_vec());
        RecordReader::new(setup, options, cursor).read_all()
    }
}

impl<S: Deref<Target = Setup>, U: Unit> Iterator for RecordReader<'_, S, U> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        match self.next_record() {
            Ok(Some((index, value))) => Some(Ok(self.wrap(index, value))),
            Ok(None) => None,
            Err(error) => {
                self.done = true;
                Some(Err(error))
            }
        }
    }
}

fn owned<'r, U: Unit>(
    setup: Setup,
    options: Options,
    cursor: Cursor<'r, U>,
) -> RecordReader<'r, Box<Setup>, U> {
    RecordReader::new(Box::new(setup), options, cursor)
}

pub(crate) fn records<'a>(
    mut input: Box<dyn Read + 'a>,
    setup: Setup,
    props: &Properties,
) -> Result<Records<'a>> {
    let options = Options::new(props)?;
    if setup.structure.is_some() {
        return Err(FormatError::new(
            "a flat file structure is read as a whole, not record by record",
        ));
    }
    match &setup.codec {
        Codec::Chars(charset) => {
            // The strict reader gives valid UTF-8, in chunks that may end
            // inside a character: `pending` holds such an end.
            let mut utf8 = crate::encoding::Utf8Reader::strict(input, *charset);
            let mut pending: Vec<u8> = Vec::new();
            let mut chunk = vec![0u8; 16 * 1024];
            let fill = move |buf: &mut Vec<char>| -> Result<bool> {
                let read = utf8
                    .read(&mut chunk)
                    .map_err(|error| FormatError::io(&error))?;
                if read == 0 {
                    return Ok(false);
                }
                pending.extend_from_slice(&chunk[..read]);
                let valid = match std::str::from_utf8(&pending) {
                    Ok(text) => text.len(),
                    Err(error) => error.valid_up_to(),
                };
                buf.extend(
                    crate::encoding::utf8(&pending[..valid])
                        .unwrap_or_default()
                        .chars(),
                );
                pending.drain(..valid);
                Ok(true)
            };
            let cursor = Cursor::streaming(Box::new(fill));
            Ok(Records::new(owned(setup, options, cursor)))
        }
        _ => {
            let mut chunk = vec![0u8; 16 * 1024];
            let fill = move |buf: &mut Vec<u8>| -> Result<bool> {
                let read = input
                    .read(&mut chunk)
                    .map_err(|error| FormatError::io(&error))?;
                buf.extend_from_slice(&chunk[..read]);
                Ok(read > 0)
            };
            let cursor = Cursor::streaming(Box::new(fill));
            Ok(Records::new(owned(setup, options, cursor)))
        }
    }
}

#[cfg(test)]
mod scale_tests {
    /// Found by the `flatfile` fuzzer: a copybook with `V9(92002)` made
    /// `format!` panic on its width limit (seed `copybook-huge-scale`).
    #[test]
    fn reads_numbers_with_scales_past_format_widths() {
        assert!(super::number(false, "15", 92_002).is_some());
        assert_eq!(
            super::number(true, "0012345", 2).unwrap().to_string(),
            "-123.45"
        );
    }
}
