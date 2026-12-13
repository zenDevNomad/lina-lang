//! Native values: Python objects to Lina values and back, without a data
//! format in between.
//!
//! | Python | Lina | Back to Python |
//! | --- | --- | --- |
//! | `None` | Null | `None` |
//! | `bool` | Boolean | `bool` |
//! | `int` | Number | `int` |
//! | `float` (NaN and the infinities become Strings) | Number | `float` |
//! | `decimal.Decimal` | Number, with its scale | `Decimal` |
//! | `str` | String | `str` |
//! | `bytes`, `bytearray`, `memoryview` | Binary | `bytes` |
//! | `dict` and other mappings | Object | `dict`; of repeated keys the last wins |
//! | `list`, `tuple`, `set`, `frozenset`, `range` | Array | `list` |
//! | `datetime.date` | Date | `date` |
//! | `datetime.time`, naive or with a fixed offset | LocalTime, Time | `time` |
//! | `datetime.datetime`, naive or aware | LocalDateTime, DateTime | `datetime` |
//! | `datetime.timedelta` | Period (duration) | `timedelta` |
//! | `zoneinfo.ZoneInfo`, `datetime.timezone` | TimeZone | the same types |
//! | `lina.Period` | Period (years, months, days) | `lina.Period` |

use std::str::FromStr;

use lina::{Key, Number, Object, Value};
use lina_value::temporal::{Date, LocalDateTime, LocalTime, Offset, OffsetTime, Period, TimeZone};
use lina_value::{BigDecimal, Zoned};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{
    PyBool, PyByteArray, PyBytes, PyDict, PyFloat, PyFrozenSet, PyInt, PyList, PyMemoryView,
    PyRange, PySet, PyString, PyTuple, PyType,
};

use crate::PyPeriod;

/// How deeply arrays and objects may nest, either way. Deeper values (and
/// containers that hold themselves) are refused.
const MAX_DEPTH: usize = 1_000;

static DECIMAL: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static DATETIME: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static DATE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static TIME: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static TIMEDELTA: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static TZINFO: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static TIMEZONE: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static ZONEINFO: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static MAPPING: PyOnceLock<Py<PyType>> = PyOnceLock::new();

fn decimal_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    DECIMAL.import(py, "decimal", "Decimal")
}

fn datetime_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    DATETIME.import(py, "datetime", "datetime")
}

fn date_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    DATE.import(py, "datetime", "date")
}

fn time_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    TIME.import(py, "datetime", "time")
}

fn timedelta_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    TIMEDELTA.import(py, "datetime", "timedelta")
}

fn tzinfo_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    TZINFO.import(py, "datetime", "tzinfo")
}

fn timezone_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    TIMEZONE.import(py, "datetime", "timezone")
}

fn zoneinfo_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    ZONEINFO.import(py, "zoneinfo", "ZoneInfo")
}

fn mapping_type(py: Python<'_>) -> PyResult<&Bound<'_, PyType>> {
    MAPPING.import(py, "collections.abc", "Mapping")
}

/// What one Python object converts to: a value, or a container whose
/// items are still Python objects.
enum Step<'py> {
    Leaf(Value),
    Array(Vec<Bound<'py, PyAny>>),
    Object(Vec<(Key, Bound<'py, PyAny>)>),
}

/// A container being converted: the items done and the items to do.
enum Open<'py> {
    Array {
        done: Vec<Value>,
        todo: std::vec::IntoIter<Bound<'py, PyAny>>,
    },
    Object {
        done: Vec<(Key, Value)>,
        todo: std::vec::IntoIter<(Key, Bound<'py, PyAny>)>,
        key: Option<Key>,
    },
}

impl<'py> Open<'py> {
    fn new(step: Step<'py>) -> Open<'py> {
        match step {
            Step::Array(items) => Open::Array {
                done: Vec::with_capacity(items.len()),
                todo: items.into_iter(),
            },
            Step::Object(entries) => Open::Object {
                done: Vec::with_capacity(entries.len()),
                todo: entries.into_iter(),
                key: None,
            },
            Step::Leaf(_) => unreachable!("a leaf is no container"),
        }
    }

    fn push(&mut self, value: Value) {
        match self {
            Open::Array { done, .. } => done.push(value),
            Open::Object { done, key, .. } => {
                done.push((key.take().unwrap_or_else(|| Key::new("")), value));
            }
        }
    }

    fn next(&mut self) -> Option<Bound<'py, PyAny>> {
        match self {
            Open::Array { todo, .. } => todo.next(),
            Open::Object { todo, key, .. } => todo.next().map(|(name, item)| {
                *key = Some(name);
                item
            }),
        }
    }

    fn finish(self) -> Value {
        match self {
            Open::Array { done, .. } => Value::array(done),
            Open::Object { done, .. } => Value::Object(Object::from_entries(done)),
        }
    }
}

/// A Python object as a Lina value. Containers are converted with a
/// stack of their own rather than by recursion, so deep values need no
/// deep native stack.
pub fn to_value(object: &Bound<'_, PyAny>) -> PyResult<Value> {
    let mut stack: Vec<Open<'_>> = Vec::new();
    let mut step = step(object)?;
    loop {
        let mut value = match step {
            Step::Leaf(value) => Some(value),
            container => {
                if stack.len() >= MAX_DEPTH {
                    return Err(PyValueError::new_err(format!(
                        "the value nests more than {MAX_DEPTH} levels deep, or contains itself"
                    )));
                }
                stack.push(Open::new(container));
                None
            }
        };
        loop {
            let Some(top) = stack.last_mut() else {
                return Ok(value.unwrap_or(Value::Null));
            };
            if let Some(value) = value.take() {
                top.push(value);
            }
            match top.next() {
                Some(item) => {
                    step = self::step(&item)?;
                    break;
                }
                None => {
                    let done = stack.pop().map(Open::finish);
                    value = done;
                }
            }
        }
    }
}

fn items<'py>(iterable: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    iterable.try_iter()?.collect()
}

fn step<'py>(object: &Bound<'py, PyAny>) -> PyResult<Step<'py>> {
    let py = object.py();
    let leaf = |value| Ok(Step::Leaf(value));
    if object.is_none() {
        return leaf(Value::Null);
    }
    if let Ok(flag) = object.cast::<PyBool>() {
        return leaf(Value::Bool(flag.is_true()));
    }
    if object.is_instance_of::<PyInt>() {
        if let Ok(integer) = object.extract::<i64>() {
            return leaf(Value::Number(Number::from_i64(integer)));
        }
        let text = object.str()?;
        return leaf(decimal_number(&text.to_cow()?)?);
    }
    if let Ok(float) = object.cast::<PyFloat>() {
        return leaf(double(float.value()));
    }
    if let Ok(text) = object.cast::<PyString>() {
        return leaf(Value::string(text.to_cow()?));
    }
    if let Ok(bytes) = object.cast::<PyBytes>() {
        return leaf(Value::binary(bytes.as_bytes()));
    }
    if let Ok(bytes) = object.cast::<PyByteArray>() {
        return leaf(Value::binary(bytes.to_vec()));
    }
    if object.is_instance_of::<PyMemoryView>() {
        return leaf(Value::binary(bytes_of(object)?));
    }
    if let Ok(dict) = object.cast::<PyDict>() {
        let mut entries = Vec::with_capacity(dict.len());
        for (key, item) in dict.iter() {
            entries.push((key_of(&key)?, item));
        }
        return Ok(Step::Object(entries));
    }
    if let Ok(list) = object.cast::<PyList>() {
        return Ok(Step::Array(list.iter().collect()));
    }
    if let Ok(tuple) = object.cast::<PyTuple>() {
        return Ok(Step::Array(tuple.iter().collect()));
    }
    if object.is_instance(decimal_type(py)?)? {
        let text = object.str()?;
        if !object.call_method0("is_finite")?.is_truthy()? {
            return leaf(non_finite(&text.to_cow()?));
        }
        return leaf(decimal_number(&text.to_cow()?)?);
    }
    // `datetime` is a `date`: test it first.
    if object.is_instance(datetime_type(py)?)? {
        return leaf(datetime_value(object)?);
    }
    if object.is_instance(date_type(py)?)? {
        return leaf(Value::Date(date_of(object)?));
    }
    if object.is_instance(time_type(py)?)? {
        let time = time_of(object)?;
        let offset = object.call_method0("utcoffset")?;
        if offset.is_none() {
            return leaf(Value::LocalTime(time));
        }
        let offset = offset_of(&offset)?;
        return leaf(Value::Time(OffsetTime { time, offset }));
    }
    if object.is_instance(timedelta_type(py)?)? {
        let days: i64 = object.getattr("days")?.extract()?;
        let seconds: i64 = object.getattr("seconds")?.extract()?;
        let micros: i32 = object.getattr("microseconds")?.extract()?;
        return leaf(Value::Period(Period::Duration {
            seconds: days * 86_400 + seconds,
            nanos: micros * 1_000,
        }));
    }
    if object.is_instance(tzinfo_type(py)?)? {
        return leaf(Value::TimeZone(zone_of(object, None)?));
    }
    if let Ok(period) = object.cast::<PyPeriod>() {
        let period = period.get();
        return leaf(Value::Period(Period::Date {
            years: period.years,
            months: period.months,
            days: period.days,
        }));
    }
    if object.is_instance(mapping_type(py)?)? {
        let mut entries = Vec::new();
        for pair in object.call_method0("items")?.try_iter()? {
            let (key, item): (Bound<'py, PyAny>, Bound<'py, PyAny>) = pair?.extract()?;
            entries.push((key_of(&key)?, item));
        }
        return Ok(Step::Object(entries));
    }
    if object.is_instance_of::<PySet>()
        || object.is_instance_of::<PyFrozenSet>()
        || object.is_instance_of::<PyRange>()
    {
        return Ok(Step::Array(items(object)?));
    }
    Err(PyTypeError::new_err(format!(
        "a {} cannot be passed to Lina as a value; convert it to a str, dict or list first",
        object.get_type().name()?
    )))
}

/// An object key: a `str` as it is, anything else as its `str()`.
fn key_of(key: &Bound<'_, PyAny>) -> PyResult<Key> {
    match key.cast::<PyString>() {
        Ok(text) => Ok(Key::new(text.to_cow()?)),
        Err(_) => Ok(Key::new(key.str()?.to_cow()?)),
    }
}

fn decimal_number(text: &str) -> PyResult<Value> {
    let decimal = BigDecimal::from_str(text)
        .map_err(|_| PyValueError::new_err(format!("`{text}` is not a decimal number")))?;
    Ok(Value::Number(Number::from_decimal(decimal)))
}

/// NaN and the infinities are not Lina numbers; they pass as Strings.
fn non_finite(text: &str) -> Value {
    let lower = text.to_ascii_lowercase();
    if lower.contains("nan") {
        Value::string("NaN")
    } else if lower.starts_with('-') {
        Value::string("-Infinity")
    } else {
        Value::string("Infinity")
    }
}

fn double(value: f64) -> Value {
    match Number::from_f64(value) {
        Some(number) => Value::Number(number),
        None if value.is_nan() => Value::string("NaN"),
        None if value > 0.0 => Value::string("Infinity"),
        None => Value::string("-Infinity"),
    }
}

fn invalid(what: &str, object: &Bound<'_, PyAny>) -> PyErr {
    let shown = object
        .repr()
        .ok()
        .and_then(|text| text.to_cow().ok().map(|text| text.into_owned()))
        .unwrap_or_default();
    PyValueError::new_err(format!("{shown} is not a {what} Lina can represent"))
}

fn date_of(object: &Bound<'_, PyAny>) -> PyResult<Date> {
    let year: i16 = object.getattr("year")?.extract()?;
    let month: i8 = object.getattr("month")?.extract()?;
    let day: i8 = object.getattr("day")?.extract()?;
    Date::new(year, month, day).map_err(|_| invalid("date", object))
}

fn time_of(object: &Bound<'_, PyAny>) -> PyResult<LocalTime> {
    let hour: i8 = object.getattr("hour")?.extract()?;
    let minute: i8 = object.getattr("minute")?.extract()?;
    let second: i8 = object.getattr("second")?.extract()?;
    let micros: i32 = object.getattr("microsecond")?.extract()?;
    LocalTime::new(hour, minute, second, micros * 1_000).map_err(|_| invalid("time", object))
}

/// A `timedelta` offset from UTC.
fn offset_of(delta: &Bound<'_, PyAny>) -> PyResult<Offset> {
    let seconds: f64 = delta.call_method0("total_seconds")?.extract()?;
    // Offsets are whole seconds in Lina.
    let seconds = seconds.round() as i32;
    Offset::from_seconds(seconds).map_err(|_| invalid("UTC offset", delta))
}

/// A `tzinfo` as a time zone: a `ZoneInfo` by its key, anything else by
/// its offset at `at` (a `datetime`, or `None`).
fn zone_of(zone: &Bound<'_, PyAny>, at: Option<&Bound<'_, PyAny>>) -> PyResult<TimeZone> {
    let py = zone.py();
    if let Ok(zoneinfo) = zoneinfo_type(py)
        && zone.is_instance(zoneinfo)?
    {
        let key = zone.getattr("key")?;
        if let Ok(key) = key.extract::<String>()
            && let Some(named) = lina_value::temporal::parse_time_zone(&key)
        {
            return Ok(named);
        }
    }
    let offset = zone.call_method1(
        "utcoffset",
        (at.map_or_else(|| py.None(), |at| at.clone().unbind()),),
    )?;
    if offset.is_none() {
        return Err(invalid("time zone with an offset", zone));
    }
    Ok(TimeZone::fixed(offset_of(&offset)?))
}

fn datetime_value(object: &Bound<'_, PyAny>) -> PyResult<Value> {
    let civil = LocalDateTime::from_parts(date_of(object)?, time_of(object)?);
    let tzinfo = object.getattr("tzinfo")?;
    let offset = object.call_method0("utcoffset")?;
    if tzinfo.is_none() || offset.is_none() {
        return Ok(Value::LocalDateTime(civil));
    }
    let offset = offset_of(&offset)?;
    let zone = zone_of(&tzinfo, Some(object))?;
    let instant = offset
        .to_timestamp(civil)
        .map_err(|_| invalid("date-time", object))?;
    Ok(Value::datetime(instant.to_zoned(zone)))
}

/// A Python `datetime` as a zoned date-time; a naive one is in `zone`.
pub fn zoned_of(object: &Bound<'_, PyAny>, zone: &TimeZone) -> PyResult<Zoned> {
    let py = object.py();
    if !object.is_instance(datetime_type(py)?)? {
        return Err(PyTypeError::new_err("`now` must be a datetime.datetime"));
    }
    match &datetime_value(object)? {
        Value::DateTime(zoned) => Ok(zoned.timestamp().to_zoned(zone.clone())),
        Value::LocalDateTime(civil) => civil
            .to_zoned(zone.clone())
            .map_err(|_| invalid("date-time", object)),
        _ => unreachable!("a datetime converts to a date-time"),
    }
}

/// A Python `tzinfo` (or `None`) as a time zone.
pub fn zone_from(zone: &Bound<'_, PyAny>) -> PyResult<TimeZone> {
    let py = zone.py();
    if !zone.is_instance(tzinfo_type(py)?)? {
        return Err(PyTypeError::new_err(
            "`time_zone` must be a str such as \"Europe/Berlin\" or a datetime.tzinfo",
        ));
    }
    zone_of(zone, None)
}

/// Why a value has no Python form.
pub struct Unconvertible(pub String);

/// A container being filled: the Python list or dict and the items left.
enum Filling<'py, 'v> {
    List(Bound<'py, PyList>, std::slice::Iter<'v, Value>),
    Dict(
        Bound<'py, PyDict>,
        Box<dyn Iterator<Item = &'v (Key, Value)> + 'v>,
    ),
}

/// What one value converts to: a Python object, and the container to
/// fill when it is a list or a dict.
fn start<'py, 'v>(
    py: Python<'py>,
    value: &'v Value,
) -> PyResult<(Bound<'py, PyAny>, Option<Filling<'py, 'v>>)> {
    Ok(match value.plain() {
        Value::Array(items) => {
            let list = PyList::empty(py);
            (
                list.clone().into_any(),
                Some(Filling::List(list, items.iter())),
            )
        }
        Value::Object(object) => {
            let dict = PyDict::new(py);
            (
                dict.clone().into_any(),
                Some(Filling::Dict(dict, Box::new(object.iter()))),
            )
        }
        other => (convert_out(py, other)?, None),
    })
}

/// A Lina value as a Python object. Arrays and objects are filled with a
/// stack of their own rather than by recursion.
pub fn to_python<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    let (root, filling) = start(py, value)?;
    let mut stack: Vec<Filling<'py, '_>> = filling.into_iter().collect();
    while let Some(top) = stack.last_mut() {
        let next = match top {
            Filling::List(list, items) => match items.next() {
                Some(item) => {
                    let (object, filling) = start(py, item)?;
                    list.append(object)?;
                    filling
                }
                None => {
                    stack.pop();
                    continue;
                }
            },
            Filling::Dict(dict, entries) => match entries.next() {
                Some((key, item)) => {
                    let (object, filling) = start(py, item)?;
                    dict.set_item(&*key.name, object)?;
                    filling
                }
                None => {
                    stack.pop();
                    continue;
                }
            },
        };
        if let Some(filling) = next {
            if stack.len() >= MAX_DEPTH {
                return Err(PyValueError::new_err(format!(
                    "the result nests more than {MAX_DEPTH} levels deep"
                )));
            }
            stack.push(filling);
        }
    }
    Ok(root)
}

/// A value that is no array or object as a Python object.
fn convert_out<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    Ok(match value {
        Value::Null => py.None().into_bound(py),
        Value::Bool(flag) => PyBool::new(py, *flag).to_owned().into_any(),
        Value::Number(number) => number_out(py, number)?,
        Value::String(text) | Value::Uri(text) => PyString::new(py, text).into_any(),
        Value::Binary(bytes) => PyBytes::new(py, bytes).into_any(),
        Value::Array(_) | Value::Object(_) => unreachable!("`start` fills containers"),
        Value::Range(range) => {
            let list = PyList::empty(py);
            for item in range.iter() {
                list.append(item)?;
            }
            list.into_any()
        }
        Value::Date(date) => date_out(py, *date)?,
        Value::LocalTime(time) => time_out(py, *time, None)?,
        Value::Time(time) => {
            let zone = fixed_zone(py, time.offset.seconds())?;
            time_out(py, time.time, Some(zone))?
        }
        Value::LocalDateTime(civil) => datetime_out(py, *civil, None)?,
        Value::DateTime(zoned) => {
            let fixed = fixed_zone(py, zoned.offset().seconds())?;
            let at = datetime_out(py, zoned.datetime(), Some(fixed))?;
            match zoned.time_zone().iana_name() {
                // Converting keeps the instant and picks the right fold.
                Some(name) => match zoneinfo_type(py).and_then(|ty| ty.call1((name,))) {
                    Ok(zone) => at.call_method1("astimezone", (zone,))?,
                    Err(_) => at,
                },
                None => at,
            }
        }
        Value::TimeZone(zone) => zone_out(py, zone)?,
        Value::Period(Period::Date {
            years,
            months,
            days,
        }) => Bound::new(
            py,
            PyPeriod {
                years: *years,
                months: *months,
                days: *days,
            },
        )?
        .into_any(),
        Value::Period(Period::Duration { seconds, nanos }) => {
            timedelta_type(py)?.call1((0, *seconds, *nanos / 1_000))?
        }
        // A period with both date and time parts has no Python type: it is
        // returned as its ISO 8601 text (`P1Y2M3DT4H`).
        Value::Period(period @ Period::Combined { .. }) => {
            PyString::new(py, &period.to_string()).into_any()
        }
        Value::Regex(regex) => PyString::new(py, &regex.source).into_any(),
        Value::Key(key) => PyString::new(py, &key.name).into_any(),
        Value::Namespace(namespace) => PyString::new(py, &namespace.uri).into_any(),
        other @ (Value::Type(_) | Value::Function(_)) => {
            return Err(crate::errors::unconvertible(
                py,
                Unconvertible(format!(
                    "a {} cannot be returned as a Python value",
                    other.type_name()
                )),
            ));
        }
        Value::Annotated(_) => unreachable!("plain() removes annotations"),
    })
}

fn number_out<'py>(py: Python<'py>, number: &Number) -> PyResult<Bound<'py, PyAny>> {
    if number.is_float() {
        return Ok(PyFloat::new(py, number.to_f64()).into_any());
    }
    if number.is_integer() && number.scale() <= 0 {
        if let Some(integer) = number.to_i64() {
            return Ok(integer.into_pyobject(py)?.into_any());
        }
        let text = number.to_decimal().to_string();
        let decimal = decimal_type(py)?.call1((text,))?;
        return py.get_type::<PyInt>().call1((decimal,));
    }
    let text = number.to_decimal().to_string();
    decimal_type(py)?.call1((text,))
}

fn date_out(py: Python<'_>, date: Date) -> PyResult<Bound<'_, PyAny>> {
    date_type(py)?.call1((date.year(), date.month(), date.day()))
}

fn time_out<'py>(
    py: Python<'py>,
    time: LocalTime,
    zone: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    time_type(py)?.call1((
        time.hour(),
        time.minute(),
        time.second(),
        time.subsec_nanosecond() / 1_000,
        zone,
    ))
}

fn datetime_out<'py>(
    py: Python<'py>,
    civil: LocalDateTime,
    zone: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let (date, time) = (civil.date(), civil.time());
    datetime_type(py)?.call1((
        date.year(),
        date.month(),
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
        time.subsec_nanosecond() / 1_000,
        zone,
    ))
}

/// `datetime.timezone` for a fixed offset; `timezone.utc` for zero.
fn fixed_zone(py: Python<'_>, seconds: i32) -> PyResult<Bound<'_, PyAny>> {
    let timezone = timezone_type(py)?;
    if seconds == 0 {
        return timezone.getattr("utc");
    }
    let delta = timedelta_type(py)?.call1((0, seconds))?;
    timezone.call1((delta,))
}

fn zone_out<'py>(py: Python<'py>, zone: &TimeZone) -> PyResult<Bound<'py, PyAny>> {
    if let Some(name) = zone.iana_name()
        && let Ok(zone) = zoneinfo_type(py).and_then(|ty| ty.call1((name,)))
    {
        return Ok(zone);
    }
    let seconds = zone.to_fixed_offset().map_or(0, |offset| offset.seconds());
    fixed_zone(py, seconds)
}

/// Bytes held by a Python object: `bytes`, `bytearray`, `memoryview`, or
/// a `str` as UTF-8.
pub fn bytes_of(object: &Bound<'_, PyAny>) -> PyResult<Vec<u8>> {
    if let Ok(bytes) = object.cast::<PyBytes>() {
        return Ok(bytes.as_bytes().to_vec());
    }
    if let Ok(text) = object.cast::<PyString>() {
        return Ok(text.to_cow()?.as_bytes().to_vec());
    }
    if let Ok(bytes) = object.cast::<PyByteArray>() {
        return Ok(bytes.to_vec());
    }
    if object.is_instance_of::<PyMemoryView>() {
        let py = object.py();
        let bytes = py
            .get_type::<PyBytes>()
            .call1((object,))?
            .cast_into::<PyBytes>()?;
        return Ok(bytes.as_bytes().to_vec());
    }
    Err(PyTypeError::new_err(format!(
        "input data must be bytes or str, not {}",
        object.get_type().name()?
    )))
}
