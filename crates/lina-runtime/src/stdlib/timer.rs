//! `lina::util::Timer`: the wall clock and measuring how long a function
//! takes.

use lina_tree::Span;
use lina_value::{Number, ObjectBuilder, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::RegistryBuilder;
use crate::stdlib::runtime::function_arg;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::expecting;

pub(crate) const MODULE: &str = "lina::util::Timer";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "currentMilliseconds",
        0,
        0,
        "currentMilliseconds(): Number",
        "Milliseconds since the Unix epoch, read from the system clock.",
        current_milliseconds,
    )
    .example_call(r#"Timer::currentMilliseconds() > 0"#)
    .effects(Effects::CLOCK);
    r.func(
        MODULE,
        "duration",
        1,
        1,
        "duration(valueToMeasure: () -> T): {time: Number, result: T}",
        "Calls the function and reports its result and how many milliseconds it took.",
        duration,
    )
    .example_call(r#"Timer::duration(() -> sum([19.99, 5.01])).result"#)
    .effects(Effects::CLOCK);
    r.func(
        MODULE,
        "time",
        1,
        1,
        "time(valueToMeasure: () -> T): {start: DateTime, result: T, end: DateTime}",
        "Calls the function and reports its result with the times it started and ended.",
        time,
    )
    .example_call(r#"Timer::time(() -> upper("lina")).result"#)
    .effects(Effects::CLOCK);
    r.func(
        MODULE,
        "toMilliseconds",
        1,
        1,
        "toMilliseconds(date: DateTime): Number",
        "Milliseconds since the Unix epoch for a date-time, rounded down. A LocalDateTime fails with `TypeMismatch`, since it names no instant: give it a zone first, `t >> \"Europe/Berlin\"`.",
        to_milliseconds,
    )
    .example(
        r#"Timer::toMilliseconds(|2024-03-15T00:00:00Z|)"#,
        r#"1710460800000 as Number {unit: "milliseconds"}"#,
    );
}

/// The current time, or the error of `what` without a clock.
fn timestamp(what: &str) -> Result<jiff::Timestamp> {
    lina_value::clock::now()
        .and_then(|now| jiff::Timestamp::try_from(now).ok())
        .ok_or_else(|| RuntimeError::no_clock(what))
}

fn current_milliseconds(_interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(Number::from_i64(
        timestamp("`Timer::currentMilliseconds`")?.as_millisecond(),
    )))
}

fn duration(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let delegate = function_arg(args, 0, "() -> T", 0)?;
    let started =
        lina_value::clock::instant().ok_or_else(|| RuntimeError::no_clock("`Timer::duration`"))?;
    let result = interp.call(delegate, &[], span)?;
    let millis = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let mut object = ObjectBuilder::new();
    object.push("time", Value::Number(Number::from_i64(millis)));
    object.push("result", result);
    Ok(Value::object(object.build()))
}

fn time(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let delegate = function_arg(args, 0, "() -> T", 0)?;
    let zone = interp.options().time_zone.clone();
    let start = timestamp("`Timer::time`")?.to_zoned(zone.clone());
    let result = interp.call(delegate, &[], span)?;
    let end = timestamp("`Timer::time`")?.to_zoned(zone);
    let mut object = ObjectBuilder::new();
    object.push("start", Value::datetime(start));
    object.push("result", result);
    object.push("end", Value::datetime(end));
    Ok(Value::object(object.build()))
}

fn to_milliseconds(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let instant = match arg_at(args, 0).plain() {
        Value::DateTime(zoned) => zoned.timestamp(),
        // A LocalDateTime has no instant: reading it in the run's time zone
        // would be a guess.
        other => {
            return Err(expecting("DateTime", other));
        }
    };
    let mut metadata = ObjectBuilder::new();
    metadata.push("unit", Value::string("milliseconds"));
    // Milliseconds are floored; jiff's `as_millisecond` truncates, which
    // differs before 1970 (`1969-12-31T23:59:59.9999Z` is -1, not 0).
    let millis = instant.as_nanosecond().div_euclid(1_000_000);
    let millis =
        i64::try_from(millis).map_err(|_| RuntimeError::coercion("the date is out of range"))?;
    Ok(Value::Number(Number::from_i64(millis)).with_metadata(metadata.build()))
}
