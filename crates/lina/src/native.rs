//! Native values: a compact binary form of Lina values, so hosts can pass
//! their own objects (maps, lists, numbers, dates, bytes) in and get the
//! result back as objects, without a data format in between. It also
//! serves scripts that declare `output application/java`.
//!
//! Every host encodes the same way: the C ABI (and through it Java on
//! both backends) and the Node binding. The media type is
//! [`VALUE_MEDIA_TYPE`]. Every value is a tag byte and a
//! payload; integers are little-endian, lengths and counts are `u32`, and
//! text is UTF-8 prefixed with its byte length.
//!
//! | Tag | Value | Payload |
//! | --- | --- | --- |
//! | 0 | null | |
//! | 1, 2 | false, true | |
//! | 3 | integer | `i64` |
//! | 4 | double | `f64` |
//! | 5 | decimal | canonical decimal text (`1.50`, `1E+30`) |
//! | 6 | string | text |
//! | 7 | binary | `u32` length, bytes |
//! | 8 | array | `u32` count, values |
//! | 9 | object | `u32` count, (text key, value) pairs |
//! | 10 | date | `i32` year, `u8` month, `u8` day |
//! | 11 | local time | `u8` hour, `u8` minute, `u8` second, `u32` nanosecond |
//! | 12 | time | local time, `i32` offset seconds |
//! | 13 | local date-time | date, local time |
//! | 14 | date-time | date, local time, `i32` offset seconds, text zone (empty for a fixed offset) |
//! | 15 | time zone | text: an IANA name or an offset such as `+02:00` |
//! | 16 | period | `i32` years, `i32` months, `i32` days |
//! | 17 | duration | `i64` seconds, `i32` nanoseconds (0 to 999,999,999) |

//!
//! Arrays and objects may nest [`MAX_DEPTH`] levels deep, as the readers
//! allow. Encoding and decoding keep the containers they are in on a stack
//! of their own, so a deep value needs no more of the host thread's stack
//! than a flat one.

use std::str::FromStr;
use std::sync::Arc;

use lina_value::temporal::{Date, LocalDateTime, LocalTime, Offset, OffsetTime, Period, TimeZone};
use lina_value::{BigDecimal, Zoned};
use lina_value::{Key, Number, Object, Value};

/// The media type of native values, in inputs and results.
pub const VALUE_MEDIA_TYPE: &str = "application/vnd.lina.value";

/// The media type of Java object output. A script that writes it produces
/// a native value.
pub const JAVA_MEDIA_TYPE: &str = "application/java";

/// How deeply arrays and objects may nest.
pub const MAX_DEPTH: usize = 1_000;

const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const INTEGER: u8 = 3;
const DOUBLE: u8 = 4;
const DECIMAL: u8 = 5;
const STRING: u8 = 6;
const BINARY: u8 = 7;
const ARRAY: u8 = 8;
const OBJECT: u8 = 9;
const DATE: u8 = 10;
const LOCAL_TIME: u8 = 11;
const TIME: u8 = 12;
const LOCAL_DATE_TIME: u8 = 13;
const DATE_TIME: u8 = 14;
const TIME_ZONE: u8 = 15;
const PERIOD: u8 = 16;
const DURATION: u8 = 17;

/// Whether a media type is the native value type, ignoring parameters.
pub fn is_value_media_type(mime: &str) -> bool {
    base(mime).eq_ignore_ascii_case(VALUE_MEDIA_TYPE)
}

/// Whether a script output media type asks for a native value
/// (`application/java`, or the native value type itself).
pub fn is_native_output(mime: &str) -> bool {
    let base = base(mime);
    base.eq_ignore_ascii_case(JAVA_MEDIA_TYPE) || base.eq_ignore_ascii_case(VALUE_MEDIA_TYPE)
}

fn base(mime: &str) -> &str {
    mime.split(';').next().unwrap_or(mime).trim()
}

/// Writes a value in the native form. Fails for values that have none
/// (functions and types), and for arrays and objects nested more than
/// [`MAX_DEPTH`] levels deep.
pub fn encode(value: &Value) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    // The arrays and objects being written, innermost last, each with the
    // members it has left; the value written next is one level deeper.
    let mut open: Vec<Members<'_>> = Vec::new();
    let mut next = Some(value);
    loop {
        if let Some(value) = next.take() {
            if open.len() > MAX_DEPTH {
                return Err(format!("the value nests more than {MAX_DEPTH} levels deep"));
            }
            if let Some(members) = write_value(&mut out, value)? {
                open.push(members);
            }
        }
        let Some(members) = open.last_mut() else {
            return Ok(out);
        };
        match members {
            Members::Items(items) => next = items.next(),
            Members::Entries(entries) => {
                if let Some((key, item)) = entries.next() {
                    write_text(&mut out, &key.name)?;
                    next = Some(item);
                }
            }
        }
        if next.is_none() {
            open.pop();
        }
    }
}

/// The members of an array or object that are still to be written.
enum Members<'v> {
    Items(std::slice::Iter<'v, Value>),
    Entries(std::slice::Iter<'v, (Key, Value)>),
}

/// Writes a value's tag and payload; for an array or object, its tag and
/// count, and returns its members, which are written next.
fn write_value<'v>(out: &mut Vec<u8>, value: &'v Value) -> Result<Option<Members<'v>>, String> {
    match value.plain() {
        Value::Null => out.push(NULL),
        Value::Bool(false) => out.push(FALSE),
        Value::Bool(true) => out.push(TRUE),
        Value::Number(number) => write_number(out, number),
        Value::String(text) | Value::Uri(text) => {
            out.push(STRING);
            write_text(out, text)?;
        }
        Value::Binary(bytes) => {
            out.push(BINARY);
            write_len(out, bytes.len())?;
            out.extend_from_slice(bytes);
        }
        Value::Array(items) => {
            out.push(ARRAY);
            write_len(out, items.len())?;
            return Ok(Some(Members::Items(items.iter())));
        }
        Value::Range(range) => {
            out.push(ARRAY);
            write_len(out, range.len())?;
            for item in range.iter() {
                out.push(INTEGER);
                out.extend_from_slice(&item.to_le_bytes());
            }
        }
        Value::Object(object) => {
            out.push(OBJECT);
            write_len(out, object.len())?;
            return Ok(Some(Members::Entries(object.entries().iter())));
        }
        Value::Date(date) => {
            out.push(DATE);
            write_date(out, *date);
        }
        Value::LocalTime(time) => {
            out.push(LOCAL_TIME);
            write_time(out, *time);
        }
        Value::Time(time) => {
            out.push(TIME);
            write_time(out, time.time);
            out.extend_from_slice(&time.offset.seconds().to_le_bytes());
        }
        Value::LocalDateTime(datetime) => {
            out.push(LOCAL_DATE_TIME);
            write_date(out, datetime.date());
            write_time(out, datetime.time());
        }
        Value::DateTime(zoned) => {
            out.push(DATE_TIME);
            let civil = zoned.datetime();
            write_date(out, civil.date());
            write_time(out, civil.time());
            out.extend_from_slice(&zoned.offset().seconds().to_le_bytes());
            write_text(out, zoned.time_zone().iana_name().unwrap_or(""))?;
        }
        Value::TimeZone(zone) => {
            out.push(TIME_ZONE);
            write_text(out, &zone_id(zone))?;
        }
        Value::Period(Period::Date {
            years,
            months,
            days,
        }) => {
            out.push(PERIOD);
            for part in [years, months, days] {
                out.extend_from_slice(&part.to_le_bytes());
            }
        }
        Value::Period(Period::Duration { seconds, nanos }) => {
            out.push(DURATION);
            out.extend_from_slice(&seconds.to_le_bytes());
            out.extend_from_slice(&nanos.to_le_bytes());
        }
        // A period with both date and time parts has no native form: it is
        // passed as its ISO 8601 text (`P1Y2M3DT4H`).
        Value::Period(period @ Period::Combined { .. }) => {
            out.push(STRING);
            write_text(out, &period.to_string())?;
        }
        Value::Regex(regex) => {
            out.push(STRING);
            write_text(out, &regex.source)?;
        }
        Value::Key(key) => {
            out.push(STRING);
            write_text(out, &key.name)?;
        }
        Value::Namespace(namespace) => {
            out.push(STRING);
            write_text(out, &namespace.uri)?;
        }
        other @ (Value::Type(_) | Value::Function(_)) => {
            return Err(format!(
                "a {} cannot be written as a native value",
                other.type_name()
            ));
        }
        Value::Annotated(_) => unreachable!("plain() removes annotations"),
    }
    Ok(None)
}

fn write_number(out: &mut Vec<u8>, number: &Number) {
    if number.is_float() {
        out.push(DOUBLE);
        out.extend_from_slice(&number.to_f64().to_le_bytes());
        return;
    }
    if number.is_integer()
        && number.scale() <= 0
        && let Some(integer) = number.to_i64()
    {
        out.push(INTEGER);
        out.extend_from_slice(&integer.to_le_bytes());
        return;
    }
    out.push(DECIMAL);
    let text = number.to_decimal().to_string();
    // Decimal text is short; it always fits.
    let _ = write_text(out, &text);
}

fn write_len(out: &mut Vec<u8>, len: usize) -> Result<(), String> {
    let len = u32::try_from(len)
        .map_err(|_| format!("{len} items or bytes are too many for a native value"))?;
    out.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

fn write_text(out: &mut Vec<u8>, text: &str) -> Result<(), String> {
    write_len(out, text.len())?;
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn write_date(out: &mut Vec<u8>, date: Date) {
    out.extend_from_slice(&i32::from(date.year()).to_le_bytes());
    out.push(date.month() as u8);
    out.push(date.day() as u8);
}

fn write_time(out: &mut Vec<u8>, time: LocalTime) {
    out.push(time.hour() as u8);
    out.push(time.minute() as u8);
    out.push(time.second() as u8);
    out.extend_from_slice(&(time.subsec_nanosecond() as u32).to_le_bytes());
}

/// An IANA name, else the fixed offset as `+HH:MM` (with `:SS` when the
/// offset has seconds).
fn zone_id(zone: &TimeZone) -> String {
    if let Some(name) = zone.iana_name() {
        return name.to_owned();
    }
    let seconds = zone.to_fixed_offset().map_or(0, |offset| offset.seconds());
    offset_text(seconds)
}

fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let total = seconds.unsigned_abs();
    let (hours, minutes, rest) = (total / 3600, total / 60 % 60, total % 60);
    if rest == 0 {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        format!("{sign}{hours:02}:{minutes:02}:{rest:02}")
    }
}

/// Reads a value in the native form. The bytes must hold exactly one value,
/// whose arrays and objects nest at most [`MAX_DEPTH`] levels deep.
pub fn decode(bytes: &[u8]) -> Result<Value, String> {
    let mut reader = Reader { bytes, at: 0 };
    let value = reader.value()?;
    if reader.at != bytes.len() {
        return Err(format!(
            "{} bytes follow the native value",
            bytes.len() - reader.at
        ));
    }
    Ok(value)
}

/// An array or object being read, with the members it has left.
enum Open {
    Array {
        left: usize,
        items: Vec<Value>,
    },
    Object {
        left: usize,
        entries: Vec<(Key, Value)>,
        /// The key of the member being read.
        key: Key,
    },
}

impl Open {
    fn left(&self) -> usize {
        match self {
            Open::Array { left, .. } | Open::Object { left, .. } => *left,
        }
    }

    /// Adds the member just read.
    fn push(&mut self, value: Value) {
        match self {
            Open::Array { left, items } => {
                *left -= 1;
                items.push(value);
            }
            Open::Object { left, entries, key } => {
                *left -= 1;
                entries.push((std::mem::replace(key, Key::new("")), value));
            }
        }
    }

    fn finish(self) -> Value {
        match self {
            Open::Array { items, .. } => Value::array(items),
            Open::Object { entries, .. } => Value::Object(Object::from_entries(entries)),
        }
    }
}

/// What reading a tag gives: a whole value, or an array or object whose
/// members follow.
enum Read {
    Value(Value),
    Open(Open),
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| format!("the native value ends early at byte {}", self.at))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.array::<1>()?[0])
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn len(&mut self) -> Result<usize, String> {
        let len = u32::from_le_bytes(self.array()?) as usize;
        Ok(len)
    }

    /// A count of items, each at least one byte long, so a damaged count
    /// cannot make the reader allocate more than the input holds.
    fn count(&mut self) -> Result<usize, String> {
        let count = self.len()?;
        if count > self.bytes.len() - self.at {
            return Err(format!(
                "the native value claims {count} items at byte {}, more than it holds",
                self.at
            ));
        }
        Ok(count)
    }

    fn text(&mut self) -> Result<&'a str, String> {
        let len = self.len()?;
        let at = self.at;
        std::str::from_utf8(self.take(len)?)
            .map_err(|_| format!("the text at byte {at} of the native value is not UTF-8"))
    }

    /// Reads one value, keeping the arrays and objects it is in on a
    /// stack of its own.
    fn value(&mut self) -> Result<Value, String> {
        let mut open: Vec<Open> = Vec::new();
        loop {
            if let Some(Open::Object { key, .. }) = open.last_mut() {
                *key = Key::new(self.text()?);
            }
            if open.len() > MAX_DEPTH {
                return Err(format!(
                    "the native value nests more than {MAX_DEPTH} levels deep"
                ));
            }
            let mut value = match self.read()? {
                Read::Value(value) => value,
                Read::Open(container) if container.left() > 0 => {
                    open.push(container);
                    continue;
                }
                Read::Open(container) => container.finish(),
            };
            // The value completes the containers whose last member it is.
            loop {
                let Some(container) = open.last_mut() else {
                    return Ok(value);
                };
                container.push(value);
                if container.left() > 0 {
                    break;
                }
                value = match open.pop() {
                    Some(container) => container.finish(),
                    None => return Err("the native value reader lost its place".to_owned()),
                };
            }
        }
    }

    /// Reads a tag and its payload; for an array or object, its count.
    fn read(&mut self) -> Result<Read, String> {
        let at = self.at;
        let tag = self.u8()?;
        Ok(Read::Value(match tag {
            NULL => Value::Null,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            INTEGER => Value::Number(Number::from_i64(self.i64()?)),
            DOUBLE => {
                let double = f64::from_le_bytes(self.array()?);
                match Number::from_f64(double) {
                    Some(number) => Value::Number(number),
                    // NaN and the infinities are not Lina numbers.
                    None if double.is_nan() => Value::string("NaN"),
                    None if double > 0.0 => Value::string("Infinity"),
                    None => Value::string("-Infinity"),
                }
            }
            DECIMAL => {
                let text = self.text()?;
                // Parsing takes time quadratic in the digits.
                if Number::literal_digits(text) > lina_value::MAX_DIGITS {
                    return Err(format!(
                        "the decimal number at byte {at} has more than {} digits",
                        lina_value::MAX_DIGITS
                    ));
                }
                let decimal = BigDecimal::from_str(text)
                    .map_err(|_| format!("`{text}` at byte {at} is not a decimal number"))?;
                Value::Number(Number::from_decimal(decimal))
            }
            STRING => Value::string(self.text()?),
            BINARY => {
                let len = self.len()?;
                Value::binary(Arc::<[u8]>::from(self.take(len)?))
            }
            ARRAY => {
                let count = self.count()?;
                return Ok(Read::Open(Open::Array {
                    left: count,
                    items: Vec::with_capacity(count),
                }));
            }
            OBJECT => {
                let count = self.count()?;
                return Ok(Read::Open(Open::Object {
                    left: count,
                    entries: Vec::with_capacity(count),
                    key: Key::new(""),
                }));
            }
            DATE => Value::Date(self.date(at)?),
            LOCAL_TIME => Value::LocalTime(self.time(at)?),
            TIME => {
                let time = self.time(at)?;
                let offset = self.offset(at)?;
                Value::Time(OffsetTime { time, offset })
            }
            LOCAL_DATE_TIME => {
                let date = self.date(at)?;
                let time = self.time(at)?;
                Value::LocalDateTime(LocalDateTime::from_parts(date, time))
            }
            DATE_TIME => Value::datetime(self.zoned(at)?),
            TIME_ZONE => {
                let text = self.text()?;
                Value::TimeZone(
                    lina_value::temporal::parse_time_zone(text)
                        .ok_or_else(|| format!("`{text}` at byte {at} is not a time zone"))?,
                )
            }
            PERIOD => {
                let years = self.i32()?;
                let months = self.i32()?;
                let days = self.i32()?;
                Value::Period(Period::Date {
                    years,
                    months,
                    days,
                })
            }
            DURATION => {
                let seconds = self.i64()?;
                let nanos = self.i32()?;
                if !(0..1_000_000_000).contains(&nanos) {
                    return Err(format!("the duration at byte {at} has {nanos} nanoseconds"));
                }
                Value::Period(Period::Duration { seconds, nanos })
            }
            other => {
                return Err(format!("unknown native value tag {other} at byte {at}"));
            }
        }))
    }

    fn date(&mut self, at: usize) -> Result<Date, String> {
        let year = self.i32()?;
        let month = self.u8()?;
        let day = self.u8()?;
        let invalid = || format!("{year}-{month:02}-{day:02} at byte {at} is not a valid date");
        let year = i16::try_from(year).map_err(|_| invalid())?;
        let month = i8::try_from(month).map_err(|_| invalid())?;
        let day = i8::try_from(day).map_err(|_| invalid())?;
        Date::new(year, month, day).map_err(|_| invalid())
    }

    fn time(&mut self, at: usize) -> Result<LocalTime, String> {
        let hour = self.u8()?;
        let minute = self.u8()?;
        let second = self.u8()?;
        let nanos = u32::from_le_bytes(self.array()?);
        let invalid = || {
            format!("{hour:02}:{minute:02}:{second:02}.{nanos:09} at byte {at} is not a valid time")
        };
        let parts = (
            i8::try_from(hour),
            i8::try_from(minute),
            i8::try_from(second),
            i32::try_from(nanos),
        );
        let (Ok(hour), Ok(minute), Ok(second), Ok(nanos)) = parts else {
            return Err(invalid());
        };
        LocalTime::new(hour, minute, second, nanos).map_err(|_| invalid())
    }

    fn offset(&mut self, at: usize) -> Result<Offset, String> {
        let seconds = self.i32()?;
        Offset::from_seconds(seconds)
            .map_err(|_| format!("{seconds} seconds at byte {at} is not a valid UTC offset"))
    }

    fn zoned(&mut self, at: usize) -> Result<Zoned, String> {
        let date = self.date(at)?;
        let time = self.time(at)?;
        let offset = self.offset(at)?;
        let zone = self.text()?;
        let civil = LocalDateTime::from_parts(date, time);
        let instant = offset
            .to_timestamp(civil)
            .map_err(|_| format!("the date-time at byte {at} is out of range"))?;
        let zone = if zone.is_empty() {
            TimeZone::fixed(offset)
        } else {
            lina_value::temporal::parse_time_zone(zone)
                .ok_or_else(|| format!("`{zone}` at byte {at} is not a time zone"))?
        };
        Ok(instant.to_zoned(zone))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: &Value) -> Value {
        decode(&encode(value).expect("encodes")).expect("decodes")
    }

    #[test]
    fn scalars_round_trip() {
        for value in [
            Value::Null,
            Value::Bool(true),
            Value::Bool(false),
            Value::Number(Number::from_i64(-42)),
            Value::string("grüß dich"),
            Value::binary(vec![0u8, 1, 255]),
        ] {
            assert_eq!(round_trip(&value), value);
        }
    }

    #[test]
    fn decimals_keep_their_scale() {
        let number = Number::parse("1.50").unwrap();
        let back = round_trip(&Value::Number(number));
        assert_eq!(back.as_number().unwrap().to_decimal().to_string(), "1.50");
        let big = Number::parse("123456789012345678901234567890").unwrap();
        let bytes = encode(&Value::Number(big)).unwrap();
        assert_eq!(bytes[0], DECIMAL);
    }

    #[test]
    fn temporals_round_trip() {
        let date = Date::new(2026, 10, 20).unwrap();
        let time = LocalTime::new(13, 5, 7, 123_000_000).unwrap();
        let offset = Offset::from_seconds(7200).unwrap();
        let zoned = LocalDateTime::from_parts(date, time)
            .to_zoned(TimeZone::get("Europe/Vienna").unwrap())
            .unwrap();
        for value in [
            Value::Date(date),
            Value::LocalTime(time),
            Value::Time(OffsetTime { time, offset }),
            Value::LocalDateTime(LocalDateTime::from_parts(date, time)),
            Value::datetime(zoned),
            Value::Period(Period::Date {
                years: 1,
                months: 2,
                days: 3,
            }),
            Value::Period(Period::Duration {
                seconds: -1,
                nanos: 500_000_000,
            }),
        ] {
            assert_eq!(round_trip(&value), value, "{value:?}");
        }
        let zone = round_trip(&Value::TimeZone(TimeZone::fixed(offset)));
        let Value::TimeZone(zone) = &zone else {
            panic!("not a zone: {zone:?}");
        };
        assert_eq!(zone.to_fixed_offset().unwrap(), offset);
    }

    #[test]
    fn nested_values_round_trip() {
        let object = Object::from_entries(vec![
            (
                Key::new("a"),
                Value::array(vec![Value::Null, Value::Bool(true)]),
            ),
            (Key::new("a"), Value::string("duplicate keys stay")),
        ]);
        let value = Value::Object(object);
        assert_eq!(round_trip(&value), value);
    }

    #[test]
    fn damaged_bytes_are_refused() {
        assert!(decode(&[]).is_err());
        assert!(decode(&[99]).is_err());
        assert!(decode(&[ARRAY, 255, 255, 255, 255]).is_err());
        assert!(decode(&[STRING, 2, 0, 0, 0, 0xff, 0xfe]).is_err());
        assert!(decode(&[NULL, NULL]).is_err());
        let mut deep = [ARRAY, 1, 0, 0, 0].repeat(MAX_DEPTH + 2);
        deep.push(NULL);
        assert!(decode(&deep).is_err());
    }

    /// Arrays and objects nested `levels` deep around `null`.
    fn nested(levels: usize) -> Value {
        (0..levels).fold(Value::Null, |inner, level| {
            if level % 2 == 0 {
                Value::array(vec![Value::Bool(true), inner])
            } else {
                Value::Object(Object::from_entries(vec![(Key::new("k"), inner)]))
            }
        })
    }

    #[test]
    fn deep_values_need_no_deep_stack() {
        // A thread with a small stack encodes and decodes the deepest value
        // allowed, and refuses deeper ones, in either direction.
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(|| {
                let deepest = nested(MAX_DEPTH);
                let bytes = encode(&deepest).unwrap();
                assert_eq!(decode(&bytes).unwrap(), deepest);
                let error = encode(&nested(MAX_DEPTH + 1)).unwrap_err();
                assert!(error.contains("nests more than 1000 levels"), "{error}");
                let error = encode(&nested(200_000)).unwrap_err();
                assert!(error.contains("nests more than 1000 levels"), "{error}");
                let mut deep = [OBJECT, 1, 0, 0, 0, 1, 0, 0, 0, b'k'].repeat(200_000);
                deep.push(NULL);
                let error = decode(&deep).unwrap_err();
                assert!(error.contains("nests more than 1000 levels"), "{error}");
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn empty_and_sibling_containers_close_in_order() {
        let value = Value::array(vec![
            Value::array(vec![]),
            Value::Object(Object::new()),
            Value::array(vec![Value::array(vec![Value::Null])]),
            Value::Number(Number::from_i64(7)),
        ]);
        assert_eq!(round_trip(&value), value);
        assert_eq!(round_trip(&Value::array(vec![])), Value::array(vec![]));
    }
}
