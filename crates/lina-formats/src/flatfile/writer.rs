//! Writing flat file records.

use lina_value::{Items, Number, Object, RoundingMode, Value, temporal};

use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::scalar::scalar_text;

use super::codec::Codec;
use super::schema::{
    Element, ElementKind, Field, FieldType, Item, ItemKind, Justify, Segment, Sign,
};
use super::{Missing, RECORD_TERMINATORS, Setup};

struct Options {
    terminator: &'static str,
    trim: bool,
}

/// The output of a record being written: characters (char mode) or bytes.
enum Out {
    Chars(String),
    Bytes(Vec<u8>),
}

impl Out {
    fn len(&self) -> usize {
        match self {
            Out::Chars(text) => text.chars().count(),
            Out::Bytes(bytes) => bytes.len(),
        }
    }
}

struct Writer<'a> {
    setup: &'a Setup,
    options: Options,
    out: Out,
    record: usize,
    growth: crate::watch::Progress,
}

fn overpunch(digit: char, negative: bool) -> char {
    let value = digit as u8 - b'0';
    match (value, negative) {
        (0, false) => '{',
        (0, true) => '}',
        (_, false) => char::from(b'A' + value - 1),
        (_, true) => char::from(b'J' + value - 1),
    }
}

/// The unscaled digits and sign of `number` at `scale` decimal places.
/// The writer never rounds: a number with more decimal places is an error.
fn unscaled(number: &Number, scale: u32) -> std::result::Result<(bool, String), String> {
    let rounded = number.round_to_scale(i64::from(scale), RoundingMode::Down);
    if rounded.cmp_value(number).is_ne() {
        return Err(format!(
            "the value `{}` has more decimal places than the field's {scale}",
            number.to_canonical_string()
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
    let digits = format!("{int}{fraction}")
        .trim_start_matches('0')
        .to_owned();
    let digits = if digits.is_empty() {
        "0".to_owned()
    } else {
        digits
    };
    Ok((negative && digits != "0", digits))
}

fn number_of(value: &Value) -> Option<Number> {
    match value.plain() {
        Value::Number(number) => Some(number.clone()),
        _ => None,
    }
}

impl Writer<'_> {
    fn error(&self, message: impl Into<String>, name: &str) -> FormatError {
        FormatError::new(format!(
            "{} (record {}, field `{name}`)",
            message.into(),
            self.record
        ))
    }

    fn codec(&self) -> &Codec {
        &self.setup.codec
    }

    /// Appends text that must take exactly `length` units.
    fn push_exact(&mut self, text: &str) {
        match &mut self.out {
            Out::Chars(out) => out.push_str(text),
            Out::Bytes(out) => self.setup.codec.encode(text, out),
        }
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        if let Out::Bytes(out) = &mut self.out {
            out.extend_from_slice(bytes);
        }
    }

    fn push_units(&mut self, ch: char, count: usize) {
        match &mut self.out {
            Out::Chars(out) => out.extend(std::iter::repeat_n(ch, count)),
            Out::Bytes(out) => {
                let byte = self.setup.codec.byte(ch);
                out.extend(std::iter::repeat_n(byte, count));
            }
        }
    }

    /// The length of text in units.
    fn units(&self, text: &str) -> usize {
        match self.codec() {
            Codec::Chars(_) => text.chars().count(),
            Codec::Utf8Bytes => text.len(),
            Codec::Table(_) => text.chars().count(),
        }
    }

    /// The longest prefix of `text` within `length` units.
    fn prefix<'t>(&self, text: &'t str, length: usize) -> &'t str {
        let mut used = 0;
        for (index, ch) in text.char_indices() {
            let size = match self.codec() {
                Codec::Utf8Bytes => ch.len_utf8(),
                _ => 1,
            };
            if used + size > length {
                return &text[..index];
            }
            used += size;
        }
        text
    }

    /// Writes text into a field, padded by its justification.
    fn padded(&mut self, text: &str, field: &Field, name: &str, numeric: bool) -> Result<()> {
        let mut text = text;
        let mut size = self.units(text);
        if size > field.length {
            if numeric || !self.options.trim {
                return Err(self.error(
                    format!("the value `{text}` is longer than {} ", field.length)
                        .trim_end()
                        .to_owned(),
                    name,
                ));
            }
            text = self.prefix(text, field.length);
            size = self.units(text);
        }
        let pad = field.length - size;
        let fill = field.fill.unwrap_or(' ');
        match field.justify {
            Justify::Right => {
                self.push_units(fill, pad);
                self.push_exact(text);
            }
            Justify::Left => {
                self.push_exact(text);
                self.push_units(fill, pad);
            }
            Justify::None if pad == 0 => self.push_exact(text),
            Justify::None => {
                return Err(self.error(
                    format!("the value `{text}` must be exactly {} long", field.length),
                    name,
                ));
            }
        }
        Ok(())
    }

    fn missing(&mut self, field: &Field) {
        let missing = self.setup.missing;
        if field.ty.is_binary() {
            // A binary field has no missing pattern: an absent one is 0.
            let byte = match missing {
                _ if matches!(field.ty, FieldType::Binary | FieldType::Bytes) => 0,
                Missing::Spaces => self.codec().byte(' '),
                Missing::Zeroes => self.codec().byte('0'),
                Missing::Nulls | Missing::None => 0,
            };
            match &mut self.out {
                Out::Bytes(out) => out.extend(std::iter::repeat_n(byte, field.length)),
                Out::Chars(out) => out.extend(std::iter::repeat_n(char::from(byte), field.length)),
            }
            return;
        }
        let ch = missing.char().or(field.fill).unwrap_or(' ');
        self.push_units(ch, field.length);
    }

    fn display(&mut self, number: &Number, field: &Field, name: &str) -> Result<()> {
        let explicit =
            field.implicit == 0 && field.ty == FieldType::Decimal && !number.is_integer();
        let (negative, digits) = if explicit {
            let text = number.canonical().to_plain_string();
            (
                text.starts_with('-'),
                text.trim_start_matches('-').to_owned(),
            )
        } else {
            unscaled(number, field.implicit).map_err(|message| self.error(message, name))?
        };
        if negative && field.sign == Sign::Unsigned {
            return Err(self.error(
                format!(
                    "the value `{}` is negative, but the field is unsigned",
                    number.to_canonical_string()
                ),
                name,
            ));
        }
        let sign = if negative { "-" } else { "+" };
        let zero_fill = field.fill == Some('0') && field.justify == Justify::Right;
        match field.sign {
            Sign::Leading | Sign::Trailing => {
                if field.length < 2 {
                    return Err(self.error("a signed field needs at least two positions", name));
                }
                let inner = Field {
                    length: field.length - 1,
                    ..field.clone()
                };
                if field.sign == Sign::Leading {
                    self.push_exact(sign);
                    self.padded(&digits, &inner, name, true)
                } else {
                    self.padded(&digits, &inner, name, true)?;
                    self.push_exact(sign);
                    Ok(())
                }
            }
            Sign::Overpunch => {
                let width = field.length;
                if digits.len() > width {
                    return Err(self.error(
                        format!(
                            "the value `{}` does not fit in {width} digits",
                            number.to_canonical_string()
                        ),
                        name,
                    ));
                }
                let padded = format!("{digits:0>width$}");
                self.zoned_digits(&padded, negative, true);
                Ok(())
            }
            Sign::NegativeOnly | Sign::Always | Sign::Unsigned => {
                let prefix = match (field.sign, negative) {
                    (_, true) => "-",
                    (Sign::Always, false) => "+",
                    _ => "",
                };
                if zero_fill && !prefix.is_empty() {
                    let width = field.length.saturating_sub(1);
                    if digits.len() > width {
                        return Err(self.error(
                            format!(
                                "the value `{}` does not fit in {} positions",
                                number.to_canonical_string(),
                                field.length
                            ),
                            name,
                        ));
                    }
                    self.push_exact(prefix);
                    self.push_exact(&format!("{digits:0>width$}"));
                    Ok(())
                } else {
                    self.padded(&format!("{prefix}{digits}"), field, name, true)
                }
            }
        }
    }

    /// Writes zoned digits: the sign in the last digit.
    fn zoned_digits(&mut self, digits: &str, negative: bool, signed: bool) {
        if self.codec().is_ebcdic() {
            let mut bytes = Vec::with_capacity(digits.len());
            for (index, digit) in digits.bytes().enumerate() {
                let value = digit - b'0';
                let zone = if index + 1 == digits.len() && signed {
                    if negative { 0xD0 } else { 0xC0 }
                } else {
                    0xF0
                };
                bytes.push(zone | value);
            }
            self.push_bytes(&bytes);
            return;
        }
        let mut text: Vec<char> = digits.chars().collect();
        if signed && let Some(last) = text.last_mut() {
            *last = overpunch(*last, negative);
        }
        let text: String = text.into_iter().collect();
        self.push_exact(&text);
    }

    fn packed(&mut self, number: &Number, field: &Field, name: &str) -> Result<()> {
        let (negative, digits) =
            unscaled(number, field.implicit).map_err(|message| self.error(message, name))?;
        let width = field.length * 2 - 1;
        if digits.len() > width {
            return Err(self.error(
                format!(
                    "the value `{}` does not fit in {width} packed digits",
                    number.to_canonical_string()
                ),
                name,
            ));
        }
        if negative && !field.signed {
            return Err(self.error(
                "an unsigned packed field cannot hold a negative value",
                name,
            ));
        }
        let mut nibbles: Vec<u8> = format!("{digits:0>width$}")
            .bytes()
            .map(|digit| digit - b'0')
            .collect();
        nibbles.push(match (field.signed, negative) {
            (false, _) => 0xF,
            (true, false) => 0xC,
            (true, true) => 0xD,
        });
        let bytes: Vec<u8> = nibbles
            .chunks(2)
            .map(|pair| (pair[0] << 4) | pair[1])
            .collect();
        self.push_bytes(&bytes);
        Ok(())
    }

    fn binary(&mut self, number: &Number, field: &Field, name: &str) -> Result<()> {
        let (negative, digits) =
            unscaled(number, field.implicit).map_err(|message| self.error(message, name))?;
        let bits = field.length as u32 * 8;
        let too_big = || {
            self.error(
                format!(
                    "the value `{}` does not fit in {} bytes",
                    number.to_canonical_string(),
                    field.length
                ),
                name,
            )
        };
        let magnitude: u128 = digits.parse().map_err(|_| too_big())?;
        let fits = match (field.signed, negative) {
            (false, true) => false,
            (false, false) => bits == 128 || magnitude < (1u128 << bits),
            (true, false) => magnitude < (1u128 << (bits - 1)),
            (true, true) => magnitude <= (1u128 << (bits - 1)),
        };
        if !fits {
            return Err(too_big());
        }
        let value = if negative {
            (magnitude as i128).wrapping_neg() as u128
        } else {
            magnitude
        };
        let bytes = value.to_be_bytes();
        let start = 16 - field.length;
        let slice = bytes[start..].to_vec();
        self.push_bytes(&slice);
        Ok(())
    }

    fn field(&mut self, value: Option<&Value>, field: &Field, element: &Element) -> Result<()> {
        let name = element.name.as_deref().unwrap_or("FILLER");
        let value = value.filter(|value| !value.is_null());
        let value = match value {
            Some(value) => Some(value.clone()),
            None => field.default.clone(),
        };
        let Some(value) = value else {
            if element.required && self.setup.check_required {
                return Err(self.error("a required value is missing", name));
            }
            self.missing(field);
            return Ok(());
        };
        if field.ty.is_binary() && matches!(self.out, Out::Chars(_)) {
            return Err(self.error("binary values need a byte encoding", name));
        }
        let start = self.out.len();
        match field.ty {
            FieldType::String => {
                let text = match value.plain() {
                    Value::Array(_) | Value::Object(_) => {
                        return Err(self.error(
                            format!(
                                "cannot write {} as text",
                                crate::error::a(value.type_name())
                            ),
                            name,
                        ));
                    }
                    Value::Binary(bytes) => crate::scalar::binary_utf8(bytes)
                        .map_err(|error| self.error(error.message, name))?
                        .to_owned(),
                    other => scalar_text(other)
                        .map(|text| text.into_owned())
                        .unwrap_or_default(),
                };
                if let Some(ch) = text.chars().find(|ch| !self.codec().can_encode(*ch)) {
                    return Err(self.error(
                        format!(
                            "cannot write the character `{ch}` (U+{:04X}) in {}",
                            ch as u32,
                            self.codec().name()
                        ),
                        name,
                    ));
                }
                // A line break would end the record early for a reader
                // that reads records as lines.
                let breaks = |ch: char| {
                    ch == '\n' || ch == '\r' || (ch == '\u{85}' && self.codec().is_ebcdic())
                };
                if !self.options.terminator.is_empty() && text.contains(breaks) {
                    return Err(self.error(
                        format!(
                            "cannot write `{}` in a record that ends with a line break: the text holds one; write the records with `recordTerminator=\"none\"` instead",
                            text.escape_debug()
                        ),
                        name,
                    ));
                }
                self.padded(&text, field, name, false)?;
            }
            FieldType::Integer | FieldType::Decimal | FieldType::Zoned => {
                let number = number_of(&value).ok_or_else(|| {
                    self.error(
                        format!(
                            "cannot write {} as a number",
                            crate::error::a(value.type_name())
                        ),
                        name,
                    )
                })?;
                if field.ty == FieldType::Zoned {
                    let (negative, digits) = unscaled(&number, field.implicit)
                        .map_err(|message| self.error(message, name))?;
                    if digits.len() > field.length {
                        return Err(self.error(
                            format!(
                                "the value `{}` does not fit in {} digits",
                                number.to_canonical_string(),
                                field.length
                            ),
                            name,
                        ));
                    }
                    if negative && !field.signed {
                        return Err(self
                            .error("an unsigned zoned field cannot hold a negative value", name));
                    }
                    let width = field.length;
                    self.zoned_digits(&format!("{digits:0>width$}"), negative, field.signed);
                } else {
                    self.display(&number, field, name)?;
                }
            }
            FieldType::Packed | FieldType::Binary => {
                let number = number_of(&value).ok_or_else(|| {
                    self.error(
                        format!(
                            "cannot write {} as a number",
                            crate::error::a(value.type_name())
                        ),
                        name,
                    )
                })?;
                if field.ty == FieldType::Packed {
                    self.packed(&number, field, name)?;
                } else {
                    self.binary(&number, field, name)?;
                }
            }
            FieldType::Bytes => {
                let bytes: Vec<u8> = match value.plain() {
                    Value::Binary(bytes) => bytes.to_vec(),
                    other => {
                        return Err(self.error(
                            format!(
                                "cannot write {} as bytes",
                                crate::error::a(other.type_name())
                            ),
                            name,
                        ));
                    }
                };
                if bytes.len() > field.length && !self.options.trim {
                    return Err(self.error(
                        format!("{} bytes are longer than {}", bytes.len(), field.length),
                        name,
                    ));
                }
                let take = bytes.len().min(field.length);
                self.push_bytes(&bytes[..take]);
                self.push_bytes(&vec![0; field.length - take]);
            }
            FieldType::Boolean => {
                let truth = match value.plain() {
                    Value::Bool(value) => *value,
                    other => {
                        return Err(self.error(
                            format!(
                                "cannot write {} as a Boolean",
                                crate::error::a(other.type_name())
                            ),
                            name,
                        ));
                    }
                };
                let text = if truth {
                    field.true_value.clone()
                } else {
                    field.false_value.clone()
                };
                self.padded(&text, field, name, false)?;
            }
            _ => {
                let expected = match field.ty {
                    FieldType::Date => matches!(value.plain(), Value::Date(_)),
                    FieldType::DateTime => matches!(value.plain(), Value::DateTime(_)),
                    FieldType::LocalDateTime => matches!(value.plain(), Value::LocalDateTime(_)),
                    FieldType::Time => matches!(value.plain(), Value::Time(_)),
                    _ => matches!(value.plain(), Value::LocalTime(_)),
                };
                if !expected {
                    return Err(self.error(
                        format!(
                            "cannot write {} as {}",
                            crate::error::a(value.type_name()),
                            crate::error::a(&format!("{:?}", field.ty))
                        ),
                        name,
                    ));
                }
                let text = match &field.pattern {
                    Some(pattern) => {
                        match temporal::format_with_pattern(value.plain(), pattern, None) {
                            Some(Ok(text)) => text,
                            Some(Err(cause)) => return Err(self.error(cause, name)),
                            None => scalar_text(&value)
                                .map(|text| text.into_owned())
                                .unwrap_or_default(),
                        }
                    }
                    None => scalar_text(&value)
                        .map(|text| text.into_owned())
                        .unwrap_or_default(),
                };
                self.padded(&text, field, name, false)?;
            }
        }
        debug_assert_eq!(self.out.len() - start, field.length);
        Ok(())
    }

    fn elements(&mut self, elements: &[Element], object: Option<&Object>) -> Result<()> {
        if let Some(object) = object {
            self.every_key_written(elements, object)?;
        }
        for element in elements {
            let name = element.name.as_deref().unwrap_or("FILLER");
            let value = element
                .name
                .as_deref()
                .and_then(|name| object.and_then(|object| object.get(name)));
            if element.name.is_none() {
                self.filler(element);
                continue;
            }
            if !element.repeated {
                let value = match (value, &element.kind) {
                    (None, ElementKind::Field(_)) => self.subject_count(elements, name, object),
                    (value, _) => value.cloned(),
                };
                self.occurrence(element, value.as_ref(), name)?;
                continue;
            }
            let items = match value.map(Value::plain) {
                None | Some(Value::Null) => Items::Array(&[]),
                Some(other) => match other.items() {
                    Some(items) => items,
                    None => {
                        return Err(self.error(
                            format!(
                                "a repeated value must be an Array, not {}",
                                crate::error::a(other.type_name())
                            ),
                            name,
                        ));
                    }
                },
            };
            if items.len() > element.count {
                return Err(self.error(
                    format!("{} occurrences, but at most {}", items.len(), element.count),
                    name,
                ));
            }
            let count = match &element.depends_on {
                Some(subject) if self.setup.truncate_depending_on => {
                    let present = object.and_then(|object| object.get(subject));
                    match present
                        .and_then(number_of)
                        .and_then(|number| number.to_i64())
                    {
                        Some(count)
                            if usize::try_from(count).is_ok_and(|count| count <= element.count) =>
                        {
                            usize::try_from(count).unwrap_or(element.count)
                        }
                        Some(count) => {
                            return Err(self.error(
                                format!(
                                    "`{subject}` is {count}, but the value occurs at most {} times",
                                    element.count
                                ),
                                name,
                            ));
                        }
                        None => items.len(),
                    }
                }
                _ => element.count,
            };
            for index in 0..count {
                self.growth.check(self.out.len())?;
                self.occurrence(element, items.get(index).as_ref(), name)?;
            }
        }
        Ok(())
    }

    /// Fails unless every key of `object` is an element, once: the value of
    /// another key, or of a key's second occurrence, would be lost.
    fn every_key_written(&self, elements: &[Element], object: &Object) -> Result<()> {
        let written = elements
            .iter()
            .filter(|element| {
                element
                    .name
                    .as_deref()
                    .is_some_and(|name| object.get(name).is_some())
            })
            .count();
        if written == object.len() {
            return Ok(());
        }
        let mut seen = std::collections::HashSet::new();
        for key in object.keys() {
            let name = &*key.name;
            if !elements
                .iter()
                .any(|element| element.name.as_deref() == Some(name))
            {
                return Err(self.error(
                    format!("the record has the key `{name}`, which is not a field of the schema"),
                    name,
                ));
            }
            if !seen.insert(name) {
                return Err(self.error(
                    format!("the record has the key `{name}` twice; a field holds one value"),
                    name,
                ));
            }
        }
        Ok(())
    }

    /// For a `dependsOn` subject without a value, the number of
    /// occurrences of the element that depends on it.
    fn subject_count(
        &self,
        elements: &[Element],
        subject: &str,
        object: Option<&Object>,
    ) -> Option<Value> {
        let dependent = elements
            .iter()
            .find(|element| element.depends_on.as_deref() == Some(subject))?;
        let items = object?.get(dependent.name.as_deref()?)?.items()?;
        Some(Value::Number(Number::from_usize(items.len())))
    }

    fn filler(&mut self, element: &Element) {
        let length = element.length();
        let fill = match &element.kind {
            ElementKind::Field(field) if field.ty.is_binary() => '\0',
            ElementKind::Field(field) => field.fill.unwrap_or(' '),
            ElementKind::Group(_) => ' ',
        };
        self.push_units(fill, length);
    }

    fn occurrence(&mut self, element: &Element, value: Option<&Value>, name: &str) -> Result<()> {
        match &element.kind {
            ElementKind::Field(field) => self.field(value, field, element),
            ElementKind::Group(children) => {
                let object = match value.map(Value::plain) {
                    None | Some(Value::Null) => None,
                    Some(Value::Object(object)) => Some(object),
                    Some(other) => {
                        return Err(self.error(
                            format!(
                                "a group must be an Object, not {}",
                                crate::error::a(other.type_name())
                            ),
                            name,
                        ));
                    }
                };
                self.elements(children, object)
            }
        }
    }

    fn record(&mut self, segment: &Segment, value: &Value) -> Result<()> {
        self.growth.check(self.out.len())?;
        self.record += 1;
        let tag_length = self.setup.schema.tag_length;
        if tag_length > 0 {
            let tag = segment.tag.clone().unwrap_or_default();
            let field = Field {
                ty: FieldType::String,
                length: tag_length,
                justify: Justify::Left,
                fill: Some(' '),
                sign: Sign::Unsigned,
                implicit: 0,
                pattern: None,
                true_value: String::new(),
                false_value: String::new(),
                signed: false,
                default: None,
            };
            self.padded(&tag, &field, "tag", false)?;
        }
        let object = match value.plain() {
            Value::Object(object) => object,
            other => {
                return Err(FormatError::new(format!(
                    "a record must be an Object, not {} (record {})",
                    crate::error::a(other.type_name()),
                    self.record
                )));
            }
        };
        self.elements(&segment.elements, Some(object))?;
        let terminator = self.options.terminator;
        self.push_exact(terminator);
        Ok(())
    }

    fn items(&mut self, items: &[Item], object: &Object) -> Result<()> {
        // A key the structure has no item for would be lost.
        if let Some(key) = object
            .keys()
            .find(|key| !items.iter().any(|item| *item.key == *key.name))
        {
            return Err(FormatError::new(format!(
                "the structure has no item `{}`",
                key.name
            )));
        }
        for item in items {
            let value = object.get(&item.key);
            let occurrences = match value {
                None => Items::Array(&[]),
                Some(value) if value.is_null() => Items::Array(&[]),
                Some(value) => match value.items() {
                    Some(items) => items,
                    None if !item.repeated => Items::Array(std::slice::from_ref(value)),
                    None => {
                        return Err(FormatError::new(format!(
                            "`{}` must be an array, not {}",
                            item.key,
                            value.type_name()
                        )));
                    }
                },
            };
            if occurrences.len() < item.min {
                return Err(FormatError::new(format!(
                    "the required `{}` is missing",
                    item.key
                )));
            }
            if let Some(max) = item.max
                && occurrences.len() > max
            {
                return Err(FormatError::new(format!(
                    "`{}` occurs {} times, but at most {max}",
                    item.key,
                    occurrences.len()
                )));
            }
            for occurrence in occurrences {
                match &item.kind {
                    ItemKind::Segment(index) => {
                        let segment = &self.setup.schema.segments[*index];
                        self.record(segment, &occurrence)?;
                    }
                    ItemKind::Group(children) => {
                        let Some(object) = occurrence.as_object() else {
                            return Err(FormatError::new(format!(
                                "the group `{}` must be an Object",
                                item.key
                            )));
                        };
                        self.items(children, object)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn records_of(value: &Value) -> Result<Items<'_>> {
    match value.plain() {
        Value::Null => Ok(Items::Array(&[])),
        Value::Object(_) => Ok(Items::Array(std::slice::from_ref(value))),
        other => other.items().ok_or_else(|| {
            FormatError::new(format!(
                "flat file output must be an Array of records, not {}",
                crate::error::a(other.type_name())
            ))
        }),
    }
}

pub(crate) fn write(value: &Value, setup: &Setup, props: &Properties) -> Result<Vec<u8>> {
    let terminator = match props.choice("recordTerminator", RECORD_TERMINATORS)? {
        Some("cr") => "\r",
        Some("crlf") => "\r\n",
        Some("none") => "",
        _ => "\n",
    };
    let options = Options {
        terminator,
        trim: props.bool_or("trimValues", false)?,
    };
    let out = if setup.codec.is_chars() {
        Out::Chars(String::new())
    } else {
        Out::Bytes(Vec::new())
    };
    let mut writer = Writer {
        setup,
        options,
        out,
        record: 0,
        growth: props.progress(),
    };
    if let Some(structure) = setup.structure {
        let Some(object) = value.as_object() else {
            return Err(FormatError::new(format!(
                "a flat file structure must be written from an Object, not {}",
                crate::error::a(value.type_name())
            )));
        };
        let items = &setup.schema.structures[structure].items;
        writer.items(items, object)?;
    } else if let Some(index) = setup.single_segment() {
        let segment = &setup.schema.segments[index];
        for record in records_of(value)? {
            writer.record(segment, &record)?;
        }
    } else {
        for record in records_of(value)? {
            let Some((key, inner)) = record
                .as_object()
                .filter(|object| object.len() == 1)
                .and_then(|object| object.iter().next())
            else {
                return Err(FormatError::new(
                    "with several segments, every record must be an Object with one key: the segment id",
                ));
            };
            let segment = setup
                .schema
                .segments
                .iter()
                .find(|segment| *segment.id == *key.name)
                .ok_or_else(|| {
                    FormatError::new(format!("the schema has no segment `{}`", key.name))
                })?;
            writer.record(segment, inner)?;
        }
    }
    Ok(match writer.out {
        Out::Bytes(bytes) => bytes,
        Out::Chars(text) => match &setup.codec {
            Codec::Chars(charset) => crate::encoding::encode(&text, *charset)?,
            _ => text.into_bytes(),
        },
    })
}
