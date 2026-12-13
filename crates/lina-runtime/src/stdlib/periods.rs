//! `lina::core::Periods`: building periods and durations, and the period
//! between two dates.

// Allowed: calendar arithmetic on dates jiff keeps within its year range.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use lina_tree::Span;
use lina_value::{Date, Number, Period, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::numbers::expecting;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::no_overload;

pub(crate) const MODULE: &str = "lina::core::Periods";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "between",
        2,
        2,
        "between(endDateExclusive: Date, startDateInclusive: Date): Period",
        "The years, months and days from the second date to the first.",
        between,
    )
    .example(
        r#"Periods::between(|2024-12-25|, |2024-03-15|)"#,
        r#"|P9M10D|"#,
    );
    r.func(
        MODULE,
        "period",
        1,
        1,
        "period(period: { years?: Number, months?: Number, days?: Number }): Period",
        "A date-based period from its parts.",
        period,
    )
    .example(
        r#"Periods::period({years: 1, months: 2, days: 3})"#,
        r#"|P1Y2M3D|"#,
    );
    r.func(
        MODULE,
        "duration",
        1,
        1,
        "duration(duration: { days?: Number, hours?: Number, minutes?: Number, seconds?: Number }): Period",
        "A time-based duration from its parts; the parts are summed, and a part finer than a nanosecond fails.",
        duration,
    ).example(r#"Periods::duration({hours: 1, minutes: 30})"#, r#"|PT1H30M|"#);
    r.func(
        MODULE,
        "years",
        1,
        1,
        "years(nYears: Number): Period",
        "A period of whole years.",
        years,
    )
    .example(r#"|2024-02-29| + Periods::years(1)"#, r#"|2025-02-28|"#);
    r.func(
        MODULE,
        "months",
        1,
        1,
        "months(nMonths: Number): Period",
        "A period of whole months.",
        months,
    )
    .example(r#"|2024-01-31| + Periods::months(1)"#, r#"|2024-02-29|"#);
    r.func(
        MODULE,
        "days",
        1,
        1,
        "days(nDays: Number): Period",
        "A period of days; a fractional count gives an hour-based duration, which fails when it is finer than a nanosecond.",
        days,
    )
    .example(r#"|2024-03-15| + Periods::days(10)"#, r#"|2024-03-25|"#);
    r.func(
        MODULE,
        "hours",
        1,
        1,
        "hours(nHours: Number): Period",
        "A duration of hours; one finer than a nanosecond fails.",
        hours,
    )
    .example(
        r#"|2024-03-15T09:30:00| + Periods::hours(5)"#,
        r#"|2024-03-15T14:30:00|"#,
    );
    r.func(
        MODULE,
        "minutes",
        1,
        1,
        "minutes(nMinutes: Number): Period",
        "A duration of minutes; one finer than a nanosecond fails.",
        minutes,
    )
    .example(r#"|09:30:00| + Periods::minutes(45)"#, r#"|10:15:00|"#);
    r.func(
        MODULE,
        "seconds",
        1,
        1,
        "seconds(nSeconds: Number): Period",
        "A duration of seconds; one finer than a nanosecond fails.",
        seconds,
    )
    .example(r#"|23:59:30| + Periods::seconds(45)"#, r#"|00:00:15|"#);
}

fn number(value: &Value) -> Result<Number> {
    match value.plain() {
        Value::Number(number) => Ok(number.clone()),
        _ => Err(expecting("Number", value)),
    }
}

fn out_of_range() -> RuntimeError {
    RuntimeError::arithmetic("the period is out of range")
}

/// A whole count for a date-based field; fractions are rejected.
fn whole(name: &str, value: &Number) -> Result<i32> {
    if !value.is_integer() {
        return Err(crate::message::invalid_argument(format!(
            "the {name} must be a whole number, got {value}"
        )));
    }
    value
        .to_i64()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(out_of_range)
}

/// `value * unit` seconds as nanoseconds; a finer part is an error, as a
/// period keeps whole nanoseconds.
fn nanos(value: &Number, unit_seconds: i64, unit: &str) -> Result<i128> {
    let total = value.mul(&Number::from_i64(
        unit_seconds.saturating_mul(1_000_000_000),
    ))?;
    if !total.is_integer() {
        return Err(crate::message::invalid_argument(format!(
            "{value} {unit} is finer than a nanosecond"
        )));
    }
    total.to_i64().map(i128::from).ok_or_else(out_of_range)
}

fn duration_of(total: i128) -> Result<Value> {
    Period::from_nanos(total)
        .map(Value::Period)
        .ok_or_else(out_of_range)
}

fn years(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let years = whole("years", &number(arg_at(args, 0))?)?;
    Ok(Value::Period(Period::Date {
        years,
        months: 0,
        days: 0,
    }))
}

fn months(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let months = whole("months", &number(arg_at(args, 0))?)?;
    Ok(Value::Period(Period::Date {
        years: 0,
        months,
        days: 0,
    }))
}

fn days(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let value = number(arg_at(args, 0))?;
    if value.is_integer() {
        return Ok(Value::Period(Period::days(whole("days", &value)?)));
    }
    duration_of(nanos(&value, 86_400, "days")?)
}

fn hours(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    duration_of(nanos(&number(arg_at(args, 0))?, 3600, "hours")?)
}

fn minutes(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    duration_of(nanos(&number(arg_at(args, 0))?, 60, "minutes")?)
}

fn seconds(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    duration_of(nanos(&number(arg_at(args, 0))?, 1, "seconds")?)
}

fn field(value: &Value, name: &str) -> Result<Option<Number>> {
    match value.as_object().and_then(|object| object.get(name)) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => number(value).map(Some),
    }
}

fn period(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(object) = arg_at(args, 0).as_object() else {
        return Err(no_overload("period", args));
    };
    crate::stdlib::util::only_known_fields(
        object,
        &["years", "months", "days"],
        "a period",
        "field",
    )?;
    let part = |name: &str| -> Result<i32> {
        match field(arg_at(args, 0), name)? {
            Some(value) => whole(name, &value),
            None => Ok(0),
        }
    };
    Ok(Value::Period(Period::Date {
        years: part("years")?,
        months: part("months")?,
        days: part("days")?,
    }))
}

fn duration(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(object) = arg_at(args, 0).as_object() else {
        return Err(no_overload("duration", args));
    };
    crate::stdlib::util::only_known_fields(
        object,
        &["days", "hours", "minutes", "seconds"],
        "a duration",
        "field",
    )?;
    let mut total: i128 = 0;
    for (name, unit) in [
        ("days", 86_400),
        ("hours", 3600),
        ("minutes", 60),
        ("seconds", 1),
    ] {
        if let Some(value) = field(arg_at(args, 0), name)? {
            total = total
                .checked_add(nanos(&value, unit, name)?)
                .ok_or_else(out_of_range)?;
        }
    }
    duration_of(total)
}

/// A Date argument. Text and date-times are not dates: `"2024-01-01" as
/// Date` and `now() as Date` are.
pub(crate) fn date_of(value: &Value) -> Option<Date> {
    match value.plain() {
        Value::Date(date) => Some(*date),
        _ => None,
    }
}

/// `Period.between(start, end)`: whole months first, then the days left.
pub(crate) fn period_between(start: Date, end: Date) -> Option<Period> {
    let month_index = |date: Date| i64::from(date.year()) * 12 + i64::from(date.month()) - 1;
    let mut total_months = month_index(end) - month_index(start);
    let mut days = i64::from(end.day()) - i64::from(start.day());
    if total_months > 0 && days < 0 {
        total_months -= 1;
        let anchor = start
            .checked_add(jiff::Span::new().try_months(total_months).ok()?)
            .ok()?;
        days = i64::from((end - anchor).get_days());
    } else if total_months < 0 && days > 0 {
        total_months += 1;
        days -= i64::from(end.days_in_month());
    }
    Some(Period::Date {
        years: i32::try_from(total_months / 12).ok()?,
        months: i32::try_from(total_months % 12).ok()?,
        days: i32::try_from(days).ok()?,
    })
}

fn between(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(end), Some(start)) = (date_of(arg_at(args, 0)), date_of(arg_at(args, 1))) else {
        return Err(no_overload("between", args));
    };
    period_between(start, end)
        .map(Value::Period)
        .ok_or_else(out_of_range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Date {
        lina_value::temporal::parse_date(text).unwrap()
    }

    #[test]
    fn durations_keep_whole_nanoseconds() {
        let n = |text: &str| Number::parse(text).unwrap();
        assert_eq!(nanos(&n("1.5"), 1, "seconds").unwrap(), 1_500_000_000);
        assert_eq!(nanos(&n("0.000000001"), 1, "seconds").unwrap(), 1);
        let error = nanos(&n("1.0000000005"), 1, "seconds").unwrap_err();
        assert_eq!(
            error.message,
            "1.0000000005 seconds is finer than a nanosecond"
        );
    }

    #[test]
    fn between_counts_months_then_days() {
        let p = |end: &str, start: &str| period_between(d(start), d(end)).unwrap().to_string();
        assert_eq!(p("2024-03-15", "2021-01-10"), "P3Y2M5D");
        assert_eq!(p("2021-01-10", "2024-03-15"), "P-3Y-2M-5D");
        assert_eq!(p("2024-02-29", "2024-01-31"), "P29D");
        assert_eq!(p("2025-02-28", "2024-02-29"), "P11M30D");
        assert_eq!(p("2028-02-29", "2024-02-29"), "P4Y");
        assert_eq!(p("2024-03-15", "2024-03-15"), "P0D");
    }
}
