//! `lina::core::Dates`: building dates and times from parts, the start of a
//! day, hour, week, month or year, and today's date. Also `>>`, the
//! zone-shift operator of `lina::Core`.

use lina_tree::Span;
use lina_value::temporal::{self, LocalTime, OffsetTime};
use lina_value::{Date, Number, Offset, TimeZone, Value, Zoned};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::numbers::expecting;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::no_overload;

pub(crate) const MODULE: &str = "lina::core::Dates";

pub(crate) fn register(r: &mut RegistryBuilder) {
    let unary: [(
        &'static str,
        &'static str,
        &'static str,
        crate::registry::BuiltinFn,
    ); 5] = [
        (
            "atBeginningOfDay",
            "atBeginningOfDay(dateTime: DateTime | LocalDateTime): DateTime | LocalDateTime",
            "The same date at midnight.",
            at_beginning_of_day,
        ),
        (
            "atBeginningOfHour",
            "atBeginningOfHour(value: DateTime | LocalDateTime | LocalTime | Time): DateTime | LocalDateTime | LocalTime | Time",
            "The same hour with minutes and seconds set to zero.",
            at_beginning_of_hour,
        ),
        (
            "atBeginningOfMonth",
            "atBeginningOfMonth(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime",
            "The first day of the month, at midnight.",
            at_beginning_of_month,
        ),
        (
            "atBeginningOfWeek",
            "atBeginningOfWeek(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime",
            "The Sunday on or before the date, at midnight.",
            at_beginning_of_week,
        ),
        (
            "atBeginningOfYear",
            "atBeginningOfYear(value: Date | DateTime | LocalDateTime): Date | DateTime | LocalDateTime",
            "January 1st of the year, at midnight.",
            at_beginning_of_year,
        ),
    ];
    for (name, signature, doc, imp) in unary {
        r.func(MODULE, name, 1, 1, signature, doc, imp);
    }
    let parts: [(
        &'static str,
        &'static str,
        &'static str,
        crate::registry::BuiltinFn,
    ); 5] = [
        (
            "date",
            "date(parts: DateFactory): Date",
            "A Date from its parts.",
            date,
        ),
        (
            "dateTime",
            "dateTime(parts: { day: Number, hour: Number, minutes: Number, month: Number, seconds: Number, timeZone: TimeZone, year: Number }): DateTime",
            "A DateTime from its parts; fractional seconds are kept to the nanosecond. The zone is a TimeZone, an offset such as `|+01:00|` or a region such as `\"Europe/Berlin\" as TimeZone`; a String that names one is not converted and fails with `TypeMismatch`.",
            date_time,
        ),
        (
            "localDateTime",
            "localDateTime(parts: { day: Number, hour: Number, minutes: Number, month: Number, seconds: Number, year: Number }): LocalDateTime",
            "A LocalDateTime from its parts, each a whole number but the seconds, for a date that exists in a year from -9999 to 9999; fractional seconds are kept to the nanosecond, and finer ones fail.",
            local_date_time,
        ),
        (
            "localTime",
            "localTime(parts: LocalTimeFactory): LocalTime",
            "A LocalTime from its parts; fractional seconds are kept to the nanosecond.",
            local_time,
        ),
        (
            "time",
            "time(parts: { hour: Number, minutes: Number, seconds: Number, timeZone: TimeZone }): Time",
            "A Time from its parts; fractional seconds are kept to the nanosecond. The zone is a TimeZone with a fixed offset, such as `|+01:00|`; a String that names one is not converted and fails with `TypeMismatch`.",
            time,
        ),
    ];
    for (name, signature, doc, imp) in parts {
        r.func(MODULE, name, 1, 1, signature, doc, imp);
    }
    r.func(
        MODULE,
        "today",
        0,
        0,
        "today(): Date",
        "Today's date.",
        today,
    )
    .effects(Effects::CLOCK)
    .example_call(r#"Dates::today() > |2024-01-01|"#);
    r.func(
        MODULE,
        "tomorrow",
        0,
        0,
        "tomorrow(): Date",
        "Tomorrow's date.",
        tomorrow,
    )
    .effects(Effects::CLOCK)
    .example_call(r#"Dates::tomorrow() > Dates::today()"#);
    r.func(
        MODULE,
        "yesterday",
        0,
        0,
        "yesterday(): Date",
        "Yesterday's date.",
        yesterday,
    )
    .effects(Effects::CLOCK)
    .example_call(r#"Dates::yesterday() < Dates::today()"#);
    r.func(
        CORE,
        ">>",
        2,
        2,
        ">>(dateTime: DateTime | LocalDateTime, zone: TimeZone | String): DateTime\n>>(item: T, array: Array<T>): Array<T>",
        "Shifts a date-time to another zone, keeping the instant; or prepends an item to an array.",
        shift,
    ).example(r#"|2024-03-15T09:30:00Z| >> "Asia/Tokyo""#, r#"|2024-03-15T18:30:00+09:00|"#);
    // Examples of the builtins registered in the loops above.
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"atBeginningOfDay"#) {
        builtin.example(
            r#"Dates::atBeginningOfDay(|2024-03-15T17:45:10|)"#,
            r#"|2024-03-15T00:00:00|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"atBeginningOfHour"#) {
        builtin.example(
            r#"Dates::atBeginningOfHour(|2024-03-15T17:45:10|)"#,
            r#"|2024-03-15T17:00:00|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"atBeginningOfMonth"#) {
        builtin.example(
            r#"Dates::atBeginningOfMonth(|2024-03-15|)"#,
            r#"|2024-03-01|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"atBeginningOfWeek"#) {
        builtin.example(
            r#"Dates::atBeginningOfWeek(|2024-03-15|)"#,
            r#"|2024-03-10|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"atBeginningOfYear"#) {
        builtin.example(
            r#"Dates::atBeginningOfYear(|2024-03-15|)"#,
            r#"|2024-01-01|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"date"#) {
        builtin.example(
            r#"Dates::date({year: 2024, month: 3, day: 15})"#,
            r#"|2024-03-15|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"dateTime"#) {
        builtin.example(r#"Dates::dateTime({year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0, timeZone: |+01:00|})"#, r#"|2024-03-15T09:30:00+01:00|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"localDateTime"#) {
        builtin.example(r#"Dates::localDateTime({year: 2024, month: 3, day: 15, hour: 9, minutes: 30, seconds: 0})"#, r#"|2024-03-15T09:30:00|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"localTime"#) {
        builtin.example(
            r#"Dates::localTime({hour: 9, minutes: 30, seconds: 15})"#,
            r#"|09:30:15|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::core::Dates"#, r#"time"#) {
        builtin.example(
            r#"Dates::time({hour: 9, minutes: 30, seconds: 0, timeZone: |-05:00|})"#,
            r#"|09:30:00-05:00|"#,
        );
    }
}

fn out_of_range() -> RuntimeError {
    RuntimeError::arithmetic("the date or time is out of range")
}

/// A zoned date-time's zone at another wall-clock time, keeping its
/// offset in a repeated hour.
fn zoned_at(zoned: &Zoned, date: Date, time: LocalTime) -> Result<Zoned> {
    crate::coerce::resolve_local(
        date.to_datetime(time),
        zoned.time_zone(),
        Some(zoned.offset()),
    )
    .map_err(|_| out_of_range())
}

/// Applies a date adjustment to a date, keeping the kind of value; times
/// become midnight.
fn at_date(
    value: &Value,
    name: &str,
    adjust: fn(Date) -> Option<Date>,
    args: &[Value],
) -> Result<Value> {
    Ok(match value.plain() {
        Value::Date(date) => Value::Date(adjust(*date).ok_or_else(out_of_range)?),
        Value::LocalDateTime(local) => Value::LocalDateTime(
            adjust(local.date())
                .ok_or_else(out_of_range)?
                .to_datetime(LocalTime::midnight()),
        ),
        Value::DateTime(zoned) => {
            let date = adjust(zoned.date()).ok_or_else(out_of_range)?;
            Value::datetime(zoned_at(zoned, date, LocalTime::midnight())?)
        }
        _ => return Err(no_overload(name, args)),
    })
}

fn at_beginning_of_day(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Date(_) => Err(no_overload("atBeginningOfDay", args)),
        value => at_date(value, "atBeginningOfDay", Some, args),
    }
}

fn at_beginning_of_month(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_date(
        arg_at(args, 0),
        "atBeginningOfMonth",
        |date| date.first_of_month().into(),
        args,
    )
}

fn at_beginning_of_year(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_date(
        arg_at(args, 0),
        "atBeginningOfYear",
        |date| Date::new(date.year(), 1, 1).ok(),
        args,
    )
}

fn at_beginning_of_week(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    at_date(
        arg_at(args, 0),
        "atBeginningOfWeek",
        |date| {
            let back = i64::from(date.weekday().to_sunday_zero_offset());
            date.checked_sub(jiff::Span::new().days(back)).ok()
        },
        args,
    )
}

fn hour_start(time: LocalTime) -> LocalTime {
    LocalTime::new(time.hour(), 0, 0, 0).unwrap_or(time)
}

fn at_beginning_of_hour(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(match arg_at(args, 0).plain() {
        Value::LocalTime(time) => Value::LocalTime(hour_start(*time)),
        Value::Time(time) => Value::Time(OffsetTime {
            time: hour_start(time.time),
            offset: time.offset,
        }),
        Value::LocalDateTime(local) => {
            Value::LocalDateTime(local.date().to_datetime(hour_start(local.time())))
        }
        Value::DateTime(zoned) => {
            Value::datetime(zoned_at(zoned, zoned.date(), hour_start(zoned.time()))?)
        }
        _ => return Err(no_overload("atBeginningOfHour", args)),
    })
}

/// A numeric part of a parts object.
fn part(object: &Value, name: &str) -> Result<Number> {
    let value = object
        .as_object()
        .and_then(|object| object.get(name))
        .cloned()
        .unwrap_or(Value::Null);
    match value.plain() {
        Value::Number(number) => Ok(number.clone()),
        // An object without the part, or with text for it, is not a
        // factory: the error lists the call.
        _ => Err(expecting("Number", &value).for_argument()),
    }
}

/// A whole part within a range; the error names the field. A fraction is
/// an error, not cut off.
fn ranged(value: &Number, field: &str, low: i64, high: i64) -> Result<i64> {
    let whole = crate::stdlib::util::whole_number(value, field)?;
    if (low..=high).contains(&whole) {
        Ok(whole)
    } else {
        Err(crate::message::invalid_argument(format!(
            "the {field} {value} is out of range ({low} to {high})"
        )))
    }
}

fn date_part(args: &[Value]) -> Result<Date> {
    let year = ranged(&part(arg_at(args, 0), "year")?, "year", -9999, 9999)?;
    let month = ranged(&part(arg_at(args, 0), "month")?, "month", 1, 12)?;
    let day = ranged(&part(arg_at(args, 0), "day")?, "day", 1, 31)?;
    let invalid = || {
        RuntimeError::coercion(format!(
            "the date `{year:04}-{month:02}-{day:02}` does not exist"
        ))
    };
    Date::new(year as i16, month as i8, day as i8).map_err(|_| invalid())
}

/// The time of a parts object. `seconds` may have a fraction, kept to the
/// nanosecond; a finer fraction is an error.
fn time_part(args: &[Value]) -> Result<LocalTime> {
    let hour = ranged(&part(arg_at(args, 0), "hour")?, "hour", 0, 23)?;
    let minute = ranged(&part(arg_at(args, 0), "minutes")?, "minute", 0, 59)?;
    let seconds = part(arg_at(args, 0), "seconds")?;
    let out_of_range = || {
        crate::message::invalid_argument(format!("the second {seconds} is out of range (0 to 59)"))
    };
    if seconds.is_negative() || seconds.cmp_value(&Number::from_i64(60)).is_ge() {
        return Err(out_of_range());
    }
    let nanos = seconds
        .mul(&Number::from_i64(1_000_000_000))
        .ok()
        .and_then(|nanos| nanos.to_i64())
        .ok_or_else(|| {
            crate::message::invalid_argument(format!(
                "the second {seconds} is finer than a nanosecond"
            ))
        })?;
    LocalTime::new(
        hour as i8,
        minute as i8,
        (nanos / 1_000_000_000) as i8,
        (nanos % 1_000_000_000) as i32,
    )
    .map_err(|_| out_of_range())
}

/// The `timeZone` of a parts object, a TimeZone. A String that names one
/// is not converted: the help shows the `as` that does.
fn zone_part(args: &[Value]) -> Result<TimeZone> {
    let zone = arg_at(args, 0)
        .as_object()
        .and_then(|object| object.get("timeZone"))
        .cloned()
        .unwrap_or(Value::Null);
    match zone.plain() {
        Value::TimeZone(zone) => Ok(zone.clone()),
        _ => Err(expecting("TimeZone", &zone)),
    }
}

/// The fixed offset a Time needs. A region zone (`Europe/Berlin`) has none,
/// since its offset depends on the date.
fn offset_part(args: &[Value]) -> Result<Offset> {
    let zone = zone_part(args)?;
    zone.to_fixed_offset().map_err(|_| {
        crate::message::invalid_argument(format!(
            "a Time needs a zone with a fixed offset, but the offset of `{}` depends on the date",
            temporal::format_time_zone(&zone)
        ))
        .with_help("use an offset such as |+01:00|, or build a DateTime, which can carry the zone")
    })
}

/// Fails on a field of the parts object that the factory does not take.
fn known_parts(args: &[Value], known: &[&str], what: &str) -> Result<()> {
    match arg_at(args, 0).as_object() {
        Some(object) => crate::stdlib::util::only_known_fields(object, known, what, "part"),
        None => Ok(()),
    }
}

const DATE_PARTS: [&str; 3] = ["year", "month", "day"];
const TIME_PARTS: [&str; 3] = ["hour", "minutes", "seconds"];

fn date(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    known_parts(args, &DATE_PARTS, "a Date")?;
    Ok(Value::Date(date_part(args)?))
}

fn local_date_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    known_parts(args, &[DATE_PARTS, TIME_PARTS].concat(), "a LocalDateTime")?;
    let date = date_part(args)?;
    let time = time_part(args)?;
    Ok(Value::LocalDateTime(date.to_datetime(time)))
}

/// A DateTime in the given zone. In a region zone, a local time that occurs
/// twice (when clocks go back) takes the earlier offset, and one that does
/// not occur (when clocks go forward) moves forward by the gap.
fn date_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    known_parts(
        args,
        &[&DATE_PARTS[..], &TIME_PARTS[..], &["timeZone"]].concat(),
        "a DateTime",
    )?;
    let local = date_part(args)?.to_datetime(time_part(args)?);
    let zone = zone_part(args)?;
    // A zone with a fixed offset (`Z`, `+01:00`) is kept as that offset.
    let zone = match zone.to_fixed_offset() {
        Ok(offset) => TimeZone::fixed(offset),
        Err(_) => zone,
    };
    let zoned = zone
        .to_ambiguous_zoned(local)
        .compatible()
        .map_err(|_| out_of_range())?;
    Ok(Value::datetime(zoned))
}

fn local_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    known_parts(args, &TIME_PARTS, "a LocalTime")?;
    Ok(Value::LocalTime(time_part(args)?))
}

fn time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    known_parts(args, &[&TIME_PARTS[..], &["timeZone"]].concat(), "a Time")?;
    let time = time_part(args)?;
    let offset = offset_part(args)?;
    Ok(Value::Time(OffsetTime { time, offset }))
}

fn today_plus(interp: &mut Interp<'_>, days: i64) -> Result<Value> {
    let today = interp.now()?.date();
    today
        .checked_add(jiff::Span::new().days(days))
        .map(Value::Date)
        .map_err(|_| out_of_range())
}

fn today(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    today_plus(interp, 0)
}

fn tomorrow(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    today_plus(interp, 1)
}

fn yesterday(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    today_plus(interp, -1)
}

/// `>>`: a DateTime (or a LocalDateTime taken as UTC) seen in another zone,
/// or an item prepended to an array.
fn shift(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if let Some(items) = interp.items(arg_at(args, 1))? {
        let mut prepended = Vec::with_capacity(items.len().saturating_add(1));
        prepended.push(arg_at(args, 0).clone());
        prepended.extend(items.iter().cloned());
        return Ok(Value::array(prepended));
    }
    let zone = match arg_at(args, 1).plain() {
        Value::TimeZone(zone) => Some(zone.clone()),
        // Text that names no zone says so, when the left side can shift.
        Value::String(text)
            if matches!(
                arg_at(args, 0).plain(),
                Value::DateTime(_) | Value::LocalDateTime(_)
            ) =>
        {
            Some(crate::stdlib::util::zone_from_text(text)?)
        }
        _ => None,
    };
    zone.and_then(|zone| coerce::shift_zone(arg_at(args, 0), &zone))
        .ok_or_else(|| crate::stdlib::util::no_overload(">>", args))
}
