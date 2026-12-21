//! Date and time values:
//! `Date`, `Time` (with offset), `LocalTime`, `DateTime` (with offset or
//! zone), `LocalDateTime`, `TimeZone` and `Period`.
//!
//! The runtime and format writers share ISO parsing and rendering,
//! [date-time patterns](mod@format) and [locale data](locale).

pub mod format;
pub mod locale;

use std::fmt::{self, Write as _};

pub use jiff::Zoned;
pub use jiff::civil::{Date, DateTime as LocalDateTime, Time as LocalTime};
pub use jiff::tz::{Offset, TimeZone};

use crate::{Type, Value};
use locale::Locale;

/// A time of day with a UTC offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OffsetTime {
    pub time: LocalTime,
    pub offset: Offset,
}

impl OffsetTime {
    /// The time of day in UTC, in nanoseconds since midnight, for comparing
    /// times with different offsets. It wraps at midnight: `01:00+02:00`
    /// is 23:00 UTC.
    pub fn utc_nanos(&self) -> i128 {
        const DAY: i128 = 86_400 * 1_000_000_000;
        (i128::from(nanos_of_day(self.time)) - i128::from(self.offset.seconds()) * 1_000_000_000)
            .rem_euclid(DAY)
    }
}

/// Nanoseconds since midnight.
pub fn nanos_of_day(time: LocalTime) -> i64 {
    (i64::from(time.hour()) * 3600 + i64::from(time.minute()) * 60 + i64::from(time.second()))
        * 1_000_000_000
        + i64::from(time.subsec_nanosecond())
}

/// A wall-clock date-time in a zone. In a repeated hour (clocks going
/// back) the `preferred` offset wins when it is one of the two, else the
/// earlier offset; in a skipped hour (clocks going forward) the time moves
/// forward by the gap. Functions that rebuild a date-time from its wall
/// clock pass its own offset, so `02:30+01:00` in the repeated hour stays
/// in that hour.
pub fn zoned_from_local(
    local: LocalDateTime,
    zone: &TimeZone,
    preferred: Option<Offset>,
) -> Result<Zoned, jiff::Error> {
    let ambiguous = zone.to_ambiguous_zoned(local);
    if let jiff::tz::AmbiguousOffset::Fold { before, after } = ambiguous.offset()
        && let Some(preferred) = preferred
    {
        if preferred == after {
            return ambiguous.later();
        }
        if preferred == before {
            return ambiguous.earlier();
        }
    }
    ambiguous.compatible()
}

const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// An ISO 8601 period: a date period (`P1Y2M3D`), a duration (`PT1H30M`),
/// or both (`P1Y2M3DT4H5M6S`).
///
/// A duration is stored as whole seconds (rounded down) and a non-negative
/// nanosecond part, so `PT-0.5S` is -1 second plus 500 000 000
/// nanoseconds. Days next to a time part count as 24 hours, so `P1DT2H` is
/// the duration `PT26H`; only a period with years or months and a time part
/// is `Combined`. A combined period keeps its years, months and days within
/// ±32767 and its time part in nanoseconds, so a `Period` stays 16 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Period {
    Date {
        years: i32,
        months: i32,
        days: i32,
    },
    Duration {
        seconds: i64,
        nanos: i32,
    },
    Combined {
        years: i16,
        months: i16,
        days: i16,
        nanos: i64,
    },
}

/// Why a period text did not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodError {
    /// Not an ISO 8601 period (`P1Y2M3D`).
    Period,
    /// Not an ISO 8601 duration (`PT4H5M6S`).
    Duration,
    /// A duration whose seconds are out of range.
    DurationSeconds,
}

impl fmt::Display for PeriodError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PeriodError::Period => "the text is not an ISO 8601 period such as `P1Y2M3D`",
            PeriodError::Duration => "the text is not an ISO 8601 duration such as `PT4H5M6S`",
            PeriodError::DurationSeconds => "the duration's seconds are out of range",
        })
    }
}

impl Period {
    pub fn days(days: i32) -> Period {
        Period::Date {
            years: 0,
            months: 0,
            days,
        }
    }

    pub fn seconds(seconds: i64) -> Period {
        Period::Duration { seconds, nanos: 0 }
    }

    /// A duration of `seconds` plus `nanos` (any sign), normalized.
    pub fn duration(seconds: i64, nanos: i64) -> Option<Period> {
        let total = i128::from(seconds) * i128::from(NANOS_PER_SECOND) + i128::from(nanos);
        Period::from_nanos(total)
    }

    /// A duration of a total number of nanoseconds.
    pub fn from_nanos(total: i128) -> Option<Period> {
        let per = i128::from(NANOS_PER_SECOND);
        let seconds = i64::try_from(total.div_euclid(per)).ok()?;
        let nanos = total.rem_euclid(per) as i32;
        Some(Period::Duration { seconds, nanos })
    }

    /// The total nanoseconds of a duration; `None` for a date period.
    pub fn total_nanos(&self) -> Option<i128> {
        match *self {
            Period::Duration { seconds, nanos } => {
                Some(i128::from(seconds) * i128::from(NANOS_PER_SECOND) + i128::from(nanos))
            }
            Period::Date { .. } | Period::Combined { .. } => None,
        }
    }

    /// A period from a date part and a time part in nanoseconds: a date
    /// period without a time part, a duration without years and months
    /// (days count as 24 hours), otherwise a combined period.
    pub fn from_parts(years: i32, months: i32, days: i32, time_nanos: i128) -> Option<Period> {
        if time_nanos == 0 {
            return Some(Period::Date {
                years,
                months,
                days,
            });
        }
        if years == 0 && months == 0 {
            let day = 86_400 * i128::from(NANOS_PER_SECOND);
            return Period::from_nanos(i128::from(days) * day + time_nanos);
        }
        Some(Period::Combined {
            years: i16::try_from(years).ok()?,
            months: i16::try_from(months).ok()?,
            days: i16::try_from(days).ok()?,
            nanos: i64::try_from(time_nanos).ok()?,
        })
    }

    /// The date part and the time part of a period: a date period and a
    /// duration, either of which may be zero.
    pub fn split(&self) -> (Period, Period) {
        match *self {
            Period::Date { .. } => (*self, Period::seconds(0)),
            Period::Duration { .. } => (Period::days(0), *self),
            Period::Combined {
                years,
                months,
                days,
                nanos,
            } => (
                Period::Date {
                    years: i32::from(years),
                    months: i32::from(months),
                    days: i32::from(days),
                },
                Period::from_nanos(i128::from(nanos)).unwrap_or(Period::seconds(0)),
            ),
        }
    }

    /// Parses ISO 8601 period text as `"…" as Period` does: `P1Y2M3D`,
    /// `P2W`, `PT1H30M`, `P1DT2H`, `P1Y2M3DT4H5M6S`, `PT1,5S`. Signs may
    /// precede the whole text and each number; the `P` and the units may be
    /// lower case, the `T` may not. Only seconds take a fraction.
    pub fn parse(text: &str) -> Option<Period> {
        Period::parse_detailed(text).ok()
    }

    /// [`Period::parse`] with the reason for a failure.
    pub fn parse_detailed(text: &str) -> Result<Period, PeriodError> {
        let error = if text.contains('T') {
            PeriodError::Duration
        } else {
            PeriodError::Period
        };
        let (sign, rest) = leading_sign(text);
        let rest = rest.strip_prefix(['P', 'p']).ok_or(error)?;
        let (date_part, time_part) = match rest.find('T') {
            Some(index) => (&rest[..index], Some(&rest[index + 1..])),
            None => (rest, None),
        };
        let date = parse_date_part(date_part).ok_or(error)?;
        let time = match time_part {
            Some(time) => Some(parse_time_part(time)?),
            None => None,
        };
        if date.is_none() && time.is_none() {
            return Err(error);
        }
        let [years, months, weeks, days] = date.unwrap_or([0; 4]);
        let part = |value: i64| -> Option<i32> { i32::try_from(value.checked_mul(sign)?).ok() };
        let range = || {
            if time.is_some() {
                PeriodError::DurationSeconds
            } else {
                error
            }
        };
        let years = part(years).ok_or_else(range)?;
        let months = part(months).ok_or_else(range)?;
        let days = weeks
            .checked_mul(7)
            .and_then(|week_days| week_days.checked_add(days))
            .and_then(part)
            .ok_or_else(range)?;
        let has_time = time.is_some();
        let time = time.unwrap_or(0) * i128::from(sign);
        // A time part without years and months is a duration, also when it
        // is zero (`PT0S`).
        if has_time && years == 0 && months == 0 {
            let day = 86_400 * i128::from(NANOS_PER_SECOND);
            return Period::from_nanos(i128::from(days) * day + time)
                .ok_or(PeriodError::DurationSeconds);
        }
        Period::from_parts(years, months, days, time).ok_or(PeriodError::DurationSeconds)
    }
}

/// Splits an optional leading sign; returns -1 or 1 and the rest.
fn leading_sign(text: &str) -> (i64, &str) {
    if let Some(rest) = text.strip_prefix('-') {
        (-1, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (1, rest)
    } else {
        (1, text)
    }
}

/// Reads `[+-]digits` at the start; returns the value and the rest.
fn signed_number(text: &str) -> Option<(i64, &str)> {
    let (sign, rest) = leading_sign(text);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let value: i64 = rest[..digits].parse().ok()?;
    Some((sign * value, &rest[digits..]))
}

/// The `nY nM nW nD` components before the `T`, in that order; `Some(None)`
/// when there are none.
fn parse_date_part(mut rest: &str) -> Option<Option<[i64; 4]>> {
    let mut values = [None::<i64>; 4];
    let mut next_unit = 0;
    while !rest.is_empty() {
        let (value, after) = signed_number(rest)?;
        let unit = after.chars().next()?.to_ascii_uppercase();
        let index = "YMWD".find(unit)?;
        if index < next_unit {
            return None;
        }
        values[index] = Some(value);
        next_unit = index + 1;
        rest = &after[1..];
    }
    if values.iter().all(Option::is_none) {
        return Some(None);
    }
    Some(Some(values.map(|value| value.unwrap_or(0))))
}

/// The `nH nM n[.n]S` components after the `T`, as nanoseconds.
fn parse_time_part(mut time: &str) -> Result<i128, PeriodError> {
    let error = PeriodError::Duration;
    if time.is_empty() {
        return Err(error);
    }
    let mut total: i128 = 0;
    let mut next_unit = 0;
    while !time.is_empty() {
        let (negative, unsigned) = match leading_sign(time) {
            (-1, rest) => (true, rest),
            (_, rest) => (false, rest),
        };
        let digits = unsigned.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return Err(error);
        }
        let whole: i128 = unsigned[..digits]
            .parse::<i64>()
            .map_err(|_| PeriodError::DurationSeconds)?
            .into();
        let mut after = &unsigned[digits..];
        let mut fraction: i128 = 0;
        if let Some(stripped) = after.strip_prefix(['.', ',']) {
            let length = stripped.bytes().take_while(u8::is_ascii_digit).count();
            if length > 9 {
                return Err(error);
            }
            fraction = i128::from(fraction_nanos(&stripped[..length]));
            after = &stripped[length..];
            if !after.starts_with(['S', 's']) {
                return Err(error);
            }
        }
        let unit = after.chars().next().ok_or(error)?.to_ascii_uppercase();
        let index = "HMS".find(unit).ok_or(error)?;
        if index < next_unit {
            return Err(error);
        }
        next_unit = index + 1;
        let scale: i128 = [3600, 60, 1][index];
        let mut value = whole * scale * i128::from(NANOS_PER_SECOND) + fraction;
        if negative {
            value = -value;
        }
        total += value;
        time = &after[1..];
    }
    Ok(total)
}

/// Writes the date part of a period (`1Y2M3D`), skipping zero components.
fn write_date_part(f: &mut fmt::Formatter<'_>, years: i32, months: i32, days: i32) -> fmt::Result {
    if years != 0 {
        write!(f, "{years}Y")?;
    }
    if months != 0 {
        write!(f, "{months}M")?;
    }
    if days != 0 {
        write!(f, "{days}D")?;
    }
    Ok(())
}

/// Writes the time part of a duration after its `T` (`1H30M`, `-0.5S`).
fn write_time_part(f: &mut fmt::Formatter<'_>, seconds: i64, nanos: i32) -> fmt::Result {
    // A negative fractional duration counts from the next whole second
    // towards zero.
    let effective = if seconds < 0 && nanos > 0 {
        seconds + 1
    } else {
        seconds
    };
    let hours = effective / 3600;
    let minutes = (effective % 3600) / 60;
    let secs = effective % 60;
    if hours != 0 {
        write!(f, "{hours}H")?;
    }
    if minutes != 0 {
        write!(f, "{minutes}M")?;
    }
    if secs == 0 && nanos == 0 && (hours != 0 || minutes != 0) {
        return Ok(());
    }
    if seconds < 0 && nanos > 0 && secs == 0 {
        f.write_str("-0")?;
    } else {
        write!(f, "{secs}")?;
    }
    if nanos > 0 {
        let fraction = if seconds < 0 {
            2 * NANOS_PER_SECOND - i64::from(nanos)
        } else {
            i64::from(nanos) + NANOS_PER_SECOND
        };
        let digits = fraction.to_string();
        let digits = digits[1..].trim_end_matches('0');
        write!(f, ".{digits}")?;
    }
    f.write_str("S")
}

impl fmt::Display for Period {
    /// ISO 8601: `P1Y2M3D`, `PT1H30M`, `P1Y2M3DT4H5M6S`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Period::Date {
                years,
                months,
                days,
            } => {
                if years == 0 && months == 0 && days == 0 {
                    return f.write_str("P0D");
                }
                f.write_str("P")?;
                write_date_part(f, years, months, days)
            }
            Period::Duration { seconds, nanos } => {
                if seconds == 0 && nanos == 0 {
                    return f.write_str("PT0S");
                }
                f.write_str("PT")?;
                write_time_part(f, seconds, nanos)
            }
            Period::Combined { .. } => {
                let (date, time) = self.split();
                let (
                    Period::Date {
                        years,
                        months,
                        days,
                    },
                    Period::Duration { seconds, nanos },
                ) = (date, time)
                else {
                    return Ok(());
                };
                f.write_str("P")?;
                write_date_part(f, years, months, days)?;
                f.write_str("T")?;
                write_time_part(f, seconds, nanos)
            }
        }
    }
}
/// At most nine ASCII digits, starting at tenths of a second.
fn fraction_nanos(digits: &str) -> i32 {
    debug_assert!(digits.len() <= 9 && digits.bytes().all(|ch| ch.is_ascii_digit()));
    let value = digits
        .bytes()
        .fold(0, |value, ch| value * 10 + i32::from(ch - b'0'));
    value * 10_i32.pow(9 - digits.len() as u32)
}

/// Always the seconds, and only the fraction digits up to the last
/// non-zero one.
pub fn format_local_time(time: LocalTime) -> String {
    let mut out = String::with_capacity(18);
    push_time(&mut out, time);
    out
}

fn push_time(out: &mut String, time: LocalTime) {
    let _ = write!(
        out,
        "{:02}:{:02}:{:02}",
        time.hour(),
        time.minute(),
        time.second()
    );
    let mut nanos = time.subsec_nanosecond();
    if nanos != 0 {
        let mut width = 9;
        while nanos % 10 == 0 {
            nanos /= 10;
            width -= 1;
        }
        let _ = write!(out, ".{nanos:0width$}");
    }
}

/// `Z` for UTC, otherwise `+HH:MM` (with seconds when present).
pub fn format_offset(offset: Offset) -> String {
    let mut out = String::with_capacity(9);
    push_offset(&mut out, offset);
    out
}

fn push_offset(out: &mut String, offset: Offset) {
    let seconds = offset.seconds();
    if seconds == 0 {
        out.push('Z');
        return;
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    let (hours, minutes, secs) = (abs / 3600, (abs % 3600) / 60, abs % 60);
    let _ = write!(out, "{sign}{hours:02}:{minutes:02}");
    if secs != 0 {
        let _ = write!(out, ":{secs:02}");
    }
}

pub fn format_date(date: Date) -> String {
    let mut out = String::with_capacity(11);
    push_date(&mut out, date);
    out
}

fn push_date(out: &mut String, date: Date) {
    let year = date.year();
    if year < 0 {
        out.push('-');
    } else if year > 9999 {
        out.push('+');
    }
    let _ = write!(
        out,
        "{:04}-{:02}-{:02}",
        year.unsigned_abs(),
        date.month(),
        date.day()
    );
}

pub fn format_local_date_time(value: LocalDateTime) -> String {
    let mut out = String::with_capacity(30);
    push_date(&mut out, value.date());
    out.push('T');
    push_time(&mut out, value.time());
    out
}

pub fn format_offset_time(value: OffsetTime) -> String {
    let mut out = String::with_capacity(27);
    push_time(&mut out, value.time);
    push_offset(&mut out, value.offset);
    out
}

/// ISO date-time with offset, as date-times are written in every
/// format and in `as String`: a named zone is never printed, only the
/// offset it has at that instant (`2020-07-01T10:00:00-04:00`).
pub fn format_zoned(value: &Zoned) -> String {
    let mut out = String::with_capacity(39);
    let dt = value.datetime();
    push_date(&mut out, dt.date());
    out.push('T');
    push_time(&mut out, dt.time());
    push_offset(&mut out, value.offset());
    out
}

/// The region id of a zone (`Europe/Berlin`, `UTC`), or `None` for a fixed
/// offset. The zero offset `Z` is a fixed offset, while `"UTC" as TimeZone`
/// is the region `UTC`.
pub fn region_name(zone: &TimeZone) -> Option<&str> {
    if zone.to_fixed_offset().is_ok() {
        return None;
    }
    zone.iana_name()
}

/// The region `UTC`, as `"UTC" as TimeZone` gives it.
pub fn utc_region() -> TimeZone {
    static UTC: std::sync::LazyLock<TimeZone> = std::sync::LazyLock::new(|| {
        // jiff's database answers `UTC` with its fixed UTC zone, which is
        // indistinguishable from the offset `Z`; a one-rule TZif keeps the name.
        const HEADER: &[u8] = b"TZif";
        let mut data = Vec::with_capacity(54);
        data.extend_from_slice(HEADER);
        data.extend_from_slice(&[0; 16]);
        for count in [0u32, 0, 0, 0, 1, 4] {
            data.extend_from_slice(&count.to_be_bytes());
        }
        data.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        data.extend_from_slice(b"UTC\0");
        TimeZone::tzif("UTC", &data).unwrap_or(TimeZone::UTC)
    });
    UTC.clone()
}

pub fn format_time_zone(zone: &TimeZone) -> String {
    match region_name(zone) {
        Some(name) => name.to_owned(),
        None => match zone.to_fixed_offset() {
            Ok(offset) => format_offset(offset),
            Err(_) => zone.iana_name().unwrap_or("Z").to_owned(),
        },
    }
}

/// The parts of an ISO date, time or date-time text.
#[derive(Clone, Debug, Default)]
pub struct IsoParts {
    pub date: Option<Date>,
    pub time: Option<LocalTime>,
    pub offset: Option<Offset>,
    pub zone: Option<TimeZone>,
}

fn take_digits(text: &str, count: usize) -> Option<(i64, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < count || !bytes[..count].iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((text[..count].parse().ok()?, &text[count..]))
}

/// `[+-]yyyy-MM-dd`; more than four year digits need a sign.
fn iso_date(text: &str) -> Option<(Date, &str)> {
    let (sign, rest) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => (0, text),
    };
    let year_digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if year_digits < 4 || (year_digits > 4 && sign == 0) || year_digits > 9 {
        return None;
    }
    let year: i64 = rest[..year_digits].parse().ok()?;
    let year = if sign < 0 { -year } else { year };
    let rest = rest[year_digits..].strip_prefix('-')?;
    let (month, rest) = take_digits(rest, 2)?;
    let rest = rest.strip_prefix('-')?;
    let (day, rest) = take_digits(rest, 2)?;
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some((date, rest))
}

/// `HH:mm[:ss[.fffffffff]]`.
fn iso_time(text: &str) -> Option<(LocalTime, &str)> {
    let (hour, rest) = take_digits(text, 2)?;
    let rest = rest.strip_prefix(':')?;
    let (minute, mut rest) = take_digits(rest, 2)?;
    let mut second = 0;
    let mut nanos = 0;
    if let Some(after) = rest.strip_prefix(':') {
        let (value, after) = take_digits(after, 2)?;
        second = value;
        rest = after;
        if let Some(after) = rest.strip_prefix('.') {
            let length = after.bytes().take_while(u8::is_ascii_digit).count();
            if length == 0 || length > 9 {
                return None;
            }
            nanos = fraction_nanos(&after[..length]);
            rest = &after[length..];
        }
    }
    let time = LocalTime::new(
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        nanos,
    )
    .ok()?;
    Some((time, rest))
}

/// `Z`, `±HH`, `±HH:mm` or `±HH:mm:ss`.
fn iso_offset(text: &str) -> Option<(Offset, &str)> {
    if let Some(rest) = text.strip_prefix(['Z', 'z']) {
        return Some((Offset::UTC, rest));
    }
    let negative = match text.as_bytes().first()? {
        b'+' => false,
        b'-' => true,
        _ => return None,
    };
    let (hours, mut rest) = take_digits(&text[1..], 2)?;
    let mut minutes = 0;
    let mut seconds = 0;
    if let Some(after) = rest.strip_prefix(':') {
        let (value, after) = take_digits(after, 2)?;
        minutes = value;
        rest = after;
        if let Some(after) = rest.strip_prefix(':') {
            let (value, after) = take_digits(after, 2)?;
            seconds = value;
            rest = after;
        }
    }
    if hours > 18
        || minutes > 59
        || seconds > 59
        || hours * 3600 + minutes * 60 + seconds > 18 * 3600
    {
        return None;
    }
    let total = (hours * 3600 + minutes * 60 + seconds) as i32;
    let offset = Offset::from_seconds(if negative { -total } else { total }).ok()?;
    Some((offset, rest))
}

/// Parses ISO text: a date, a time, or a date-time, each time with an
/// optional offset, and after an offset an optional `[Region/Zone]`. The
/// `T` and `Z` may be lowercase.
pub fn parse_iso_parts(text: &str) -> Option<IsoParts> {
    let mut parts = IsoParts::default();
    let rest = if let Some((date, rest)) = iso_date(text) {
        parts.date = Some(date);
        match rest.strip_prefix(['T', 't']) {
            Some(rest) => rest,
            None => return rest.is_empty().then_some(parts),
        }
    } else {
        text
    };
    let (time, mut rest) = iso_time(rest)?;
    parts.time = Some(time);
    if let Some((offset, after)) = iso_offset(rest) {
        parts.offset = Some(offset);
        rest = after;
        if let Some(after) = rest.strip_prefix('[') {
            let name = after.strip_suffix(']')?;
            parts.zone = Some(parse_region(name)?);
            rest = "";
        }
    }
    rest.is_empty().then_some(parts)
}

/// `yyyy-Www-D` and `yyyy-DDD`, which `as Date` also accepts.
fn parse_week_or_ordinal_date(text: &str) -> Option<Date> {
    let year_digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if year_digits != 4 {
        return None;
    }
    let year: i16 = text[..4].parse().ok()?;
    let rest = text[4..].strip_prefix('-')?;
    if let Some(week_part) = rest.strip_prefix('W') {
        let (week, rest) = take_digits(week_part, 2)?;
        let rest = rest.strip_prefix('-')?;
        let (day, rest) = take_digits(rest, 1)?;
        if !rest.is_empty() || !(1..=53).contains(&week) || !(1..=7).contains(&day) {
            return None;
        }
        let weekday = jiff::civil::Weekday::from_monday_one_offset(i8::try_from(day).ok()?).ok()?;
        return jiff::civil::ISOWeekDate::new(year, i8::try_from(week).ok()?, weekday)
            .ok()
            .map(|week_date| week_date.date());
    }
    let (day, rest) = take_digits(rest, 3)?;
    if !rest.is_empty() {
        return None;
    }
    let first = Date::new(year, 1, 1).ok()?;
    if !(1..=i64::from(first.days_in_year())).contains(&day) {
        return None;
    }
    first.checked_add(jiff::Span::new().days(day - 1)).ok()
}

/// ISO text as the temporal type, the way `"…" as Date` and friends read it
/// without a format: a Date accepts a date-time (and keeps its date), a
/// DateTime or Time without an offset gets `Z`, LocalDateTime and LocalTime
/// drop an offset.
pub fn parse_iso(text: &str, ty: &Type) -> Option<Value> {
    if matches!(ty, Type::Date)
        && let Some(date) = parse_week_or_ordinal_date(text)
    {
        return Some(Value::Date(date));
    }
    let parts = parse_iso_parts(text)?;
    Some(match ty {
        Type::Date => Value::Date(parts.date?),
        Type::DateTime => {
            let local = parts.date?.to_datetime(parts.time?);
            let offset = match (parts.offset, &parts.zone) {
                (Some(offset), _) => offset,
                (None, Some(_)) => return None,
                (None, None) => Offset::UTC,
            };
            let timestamp = offset.to_timestamp(local).ok()?;
            let zone = parts.zone.unwrap_or_else(|| TimeZone::fixed(offset));
            Value::datetime(timestamp.to_zoned(zone))
        }
        Type::LocalDateTime if parts.zone.is_none() => {
            Value::LocalDateTime(parts.date?.to_datetime(parts.time?))
        }
        Type::LocalTime if parts.zone.is_none() => Value::LocalTime(parts.time?),
        Type::Time if parts.zone.is_none() => Value::Time(OffsetTime {
            time: parts.time?,
            offset: parts.offset.unwrap_or(Offset::UTC),
        }),
        _ => return None,
    })
}

/// A date literal or text: `2020-03-05`.
pub fn parse_date(text: &str) -> Option<Date> {
    let (date, rest) = iso_date(text)?;
    rest.is_empty().then_some(date)
}

/// A time without offset: `10:00` or `10:00:00.5`.
pub fn parse_local_time(text: &str) -> Option<LocalTime> {
    let (time, rest) = iso_time(text)?;
    rest.is_empty().then_some(time)
}

/// A time with offset: `10:00:00-03:00`.
pub fn parse_offset_time(text: &str) -> Option<OffsetTime> {
    let (time, rest) = iso_time(text)?;
    let (offset, rest) = iso_offset(rest)?;
    rest.is_empty().then_some(OffsetTime { time, offset })
}

pub fn parse_offset(text: &str) -> Option<Offset> {
    let (offset, rest) = iso_offset(text)?;
    rest.is_empty().then_some(offset)
}

/// A date-time without offset: `2020-01-01T10:00:00`.
pub fn parse_local_date_time(text: &str) -> Option<LocalDateTime> {
    let parts = parse_iso_parts(text)?;
    if parts.offset.is_some() {
        return None;
    }
    Some(parts.date?.to_datetime(parts.time?))
}

/// Parses `2020-01-01T10:00:00Z`, `…+02:00` and `…+02:00[Europe/Berlin]`.
pub fn parse_zoned(text: &str) -> Option<Zoned> {
    let parts = parse_iso_parts(text)?;
    let local = parts.date?.to_datetime(parts.time?);
    let offset = parts.offset?;
    let timestamp = offset.to_timestamp(local).ok()?;
    Some(timestamp.to_zoned(parts.zone.unwrap_or_else(|| TimeZone::fixed(offset))))
}

/// A region zone by its exact (case-sensitive) IANA name.
fn parse_region(name: &str) -> Option<TimeZone> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/_+-".contains(&byte))
    {
        return None;
    }
    let zone = TimeZone::get(name).ok()?;
    (zone.iana_name() == Some(name)).then_some(zone)
}

/// An IANA zone name such as `America/New_York` (case-sensitive), `UTC`,
/// `Z`, or an offset: `-05:00`, `+0530`, `+05`, `+5`.
pub fn parse_time_zone(text: &str) -> Option<TimeZone> {
    if text == "Z" {
        return Some(TimeZone::fixed(Offset::UTC));
    }
    if let Some(digits) = text.strip_prefix(['+', '-']) {
        let negative = text.starts_with('-');
        let (hours, minutes, seconds) = match (digits.len(), digits.contains(':')) {
            (1 | 2, false) => (digits.parse::<i32>().ok()?, 0, 0),
            (4, false) => (digits[..2].parse().ok()?, digits[2..].parse().ok()?, 0),
            (6, false) => (
                digits[..2].parse().ok()?,
                digits[2..4].parse().ok()?,
                digits[4..].parse().ok()?,
            ),
            _ => {
                let offset = parse_offset(text)?;
                return Some(TimeZone::fixed(offset));
            }
        };
        if !digits.bytes().all(|byte| byte.is_ascii_digit())
            || hours > 18
            || minutes > 59
            || seconds > 59
            || hours * 3600 + minutes * 60 + seconds > 18 * 3600
        {
            return None;
        }
        let total = hours * 3600 + minutes * 60 + seconds;
        let offset = Offset::from_seconds(if negative { -total } else { total }).ok()?;
        return Some(TimeZone::fixed(offset));
    }
    if text == "UTC" {
        return Some(utc_region());
    }
    parse_region(text)
}

/// The fields a temporal value offers to a pattern.
pub fn pattern_fields(value: &Value) -> Option<format::Fields<'_>> {
    Some(match value.plain() {
        Value::Date(date) => format::Fields {
            date: Some(*date),
            ..format::Fields::default()
        },
        Value::LocalDateTime(value) => format::Fields {
            date: Some(value.date()),
            time: Some(value.time()),
            ..format::Fields::default()
        },
        Value::DateTime(value) => format::Fields {
            date: Some(value.date()),
            time: Some(value.time()),
            offset: Some(value.offset()),
            zone: region_name(value.time_zone()).map(|_| value.time_zone()),
            timestamp: Some(value.timestamp()),
        },
        Value::LocalTime(time) => format::Fields {
            time: Some(*time),
            ..format::Fields::default()
        },
        Value::Time(time) => format::Fields {
            time: Some(time.time),
            offset: Some(time.offset),
            ..format::Fields::default()
        },
        _ => return None,
    })
}

/// Formats a temporal value with a date and time pattern and an
/// optional locale tag. `None` when the value is not a date or time;
/// `Some(Err(reason))` when the pattern does not fit the value.
pub fn format_with_pattern(
    value: &Value,
    pattern: &str,
    locale: Option<&str>,
) -> Option<Result<String, String>> {
    let fields = pattern_fields(value)?;
    Some(Locale::from_tag(locale).and_then(|locale| format::format(pattern, &fields, &locale)))
}

/// Parses text with a pattern into a temporal type. The error says why
/// (`the text does not match the pattern at position 2`).
pub fn parse_with_pattern(
    text: &str,
    ty: &Type,
    pattern: &str,
    locale: Option<&str>,
) -> Result<Value, String> {
    let locale = Locale::from_tag(locale)?;
    format::DatePattern::new(pattern)?.parse_value(text, ty, &locale)
}

impl format::DatePattern {
    /// Resolve the parsed fields into a value of the requested type.
    pub fn parse_value(&self, text: &str, ty: &Type, locale: &Locale) -> Result<Value, String> {
        let parsed = self.parse(text, locale).map_err(|error| match error {
            format::ParseError::At(index) => {
                format!("the text does not match the pattern at position {index}")
            }
            format::ParseError::Unparsed(index) => {
                format!("unexpected text at position {index}, after the end of the pattern")
            }
            format::ParseError::Pattern(message) => message,
        })?;
        let date = parsed.date(locale)?;
        let time = parsed.time()?;
        let obtain = |what: &str| format!("the pattern gives no {what}");
        Ok(match ty {
            Type::Date => match date {
                Some(date) => Value::Date(date),
                None => return Err(obtain("date")),
            },
            Type::LocalDateTime => match (date, time) {
                (Some(date), Some(time)) => Value::LocalDateTime(date.to_datetime(time)),
                (None, _) => return Err(obtain("date")),
                _ => return Err(obtain("time of day")),
            },
            Type::LocalTime => match time {
                Some(time) => Value::LocalTime(time),
                None => return Err(obtain("time of day")),
            },
            Type::Time => match (time, parsed.offset) {
                (Some(time), Some(offset)) => Value::Time(OffsetTime { time, offset }),
                (None, _) => return Err(obtain("time of day")),
                _ => return Err(obtain("offset")),
            },
            Type::DateTime => {
                let (Some(date), Some(time)) = (date, time) else {
                    return Err(obtain(if date.is_none() {
                        "date"
                    } else {
                        "time of day"
                    }));
                };
                let local = date.to_datetime(time);
                let zoned = match (&parsed.zone, parsed.offset) {
                    // The offset fixes the instant, as in ISO text
                    // (`…+05:00[Europe/Berlin]`); the zone is how it reads.
                    (Some(zone), Some(offset)) => offset
                        .to_timestamp(local)
                        .map_err(|error| error.to_string())?
                        .to_zoned(zone.clone()),
                    (Some(zone), None) => {
                        zoned_from_local(local, zone, None).map_err(|error| error.to_string())?
                    }
                    (None, Some(offset)) => offset
                        .to_timestamp(local)
                        .map_err(|error| error.to_string())?
                        .to_zoned(TimeZone::fixed(offset)),
                    (None, None) => return Err(obtain("time zone or offset")),
                };
                Value::datetime(zoned)
            }
            _ => return Err(format!("cannot parse a {} with a pattern", ty.name())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_iso_forms() {
        let zoned = parse_zoned("2020-01-01T10:00:00.120+02:00").unwrap();
        assert_eq!(format_zoned(&zoned), "2020-01-01T10:00:00.12+02:00");
        let utc = parse_zoned("2020-01-01T00:00:00Z").unwrap();
        assert_eq!(format_zoned(&utc), "2020-01-01T00:00:00Z");
        let named = parse_zoned("2020-07-01T10:00:00-04:00[America/New_York]").unwrap();
        assert_eq!(format_zoned(&named), "2020-07-01T10:00:00-04:00");
        assert_eq!(format_date(parse_date("2020-03-05").unwrap()), "2020-03-05");
        let time = parse_offset_time("23:59:59-03:00").unwrap();
        assert_eq!(format_offset_time(time), "23:59:59-03:00");
        assert!(parse_local_date_time("2020-01-01T10:00:00Z").is_none());
        assert_eq!(
            format_local_date_time(parse_local_date_time("2020-01-01T10:00:00").unwrap()),
            "2020-01-01T10:00:00"
        );
    }

    #[test]
    fn coerces_iso_text() {
        let text = |value: Option<Value>| value.map(|value| format!("{value:?}"));
        assert_eq!(
            text(parse_iso("2024-03-07T10:20:30+05:00", &Type::Date)),
            Some("|2024-03-07|".to_owned())
        );
        assert_eq!(
            text(parse_iso("2024-W10-4", &Type::Date)),
            Some("|2024-03-07|".to_owned())
        );
        assert_eq!(
            text(parse_iso("2024-067", &Type::Date)),
            Some("|2024-03-07|".to_owned())
        );
        assert!(parse_iso("2023-02-29", &Type::Date).is_none());
        assert!(parse_iso("2024-03-07", &Type::DateTime).is_none());
        assert_eq!(
            text(parse_iso("2024-03-07t10:20:30z", &Type::DateTime)),
            Some("|2024-03-07T10:20:30Z|".to_owned())
        );
        assert_eq!(
            text(parse_iso(
                "2024-03-07T10:20:30+05:00[Europe/Berlin]",
                &Type::DateTime
            )),
            Some("|2024-03-07T06:20:30+01:00|".to_owned())
        );
        assert!(parse_iso("2024-03-07T10:20:30[Europe/Berlin]", &Type::DateTime).is_none());
        assert!(parse_iso("2024-03-07T10:20:30+0500", &Type::DateTime).is_none());
        assert_eq!(
            text(parse_iso("10:00", &Type::Time)),
            Some("|10:00:00Z|".to_owned())
        );
        assert!(parse_iso("24:00", &Type::LocalTime).is_none());
        assert!(parse_time_zone("Europe/berlin").is_none());
        assert_eq!(format_time_zone(&parse_time_zone("+5").unwrap()), "+05:00");
        assert_eq!(
            format_time_zone(&parse_time_zone("+0530").unwrap()),
            "+05:30"
        );
        assert_eq!(format_time_zone(&parse_time_zone("-00:00").unwrap()), "Z");
        assert!(parse_time_zone("+19:00").is_none());
        assert_eq!(format_time_zone(&parse_time_zone("UTC").unwrap()), "UTC");
        assert_eq!(format_time_zone(&parse_time_zone("Z").unwrap()), "Z");
    }

    #[test]
    fn periods() {
        let p = |text: &str| Period::parse(text).map(|period| period.to_string());
        assert_eq!(p("P1Y2M3D").as_deref(), Some("P1Y2M3D"));
        assert_eq!(p("PT1H30M").as_deref(), Some("PT1H30M"));
        assert_eq!(p("P1DT2H").as_deref(), Some("PT26H"));
        assert_eq!(p("PT0.5S").as_deref(), Some("PT0.5S"));
        assert_eq!(p("PT-0.5S").as_deref(), Some("PT-0.5S"));
        assert_eq!(p("PT-1.5S").as_deref(), Some("PT-1.5S"));
        assert_eq!(p("PT1,5S").as_deref(), Some("PT1.5S"));
        assert_eq!(p("P2W").as_deref(), Some("P14D"));
        assert_eq!(p("P1Y2W").as_deref(), Some("P1Y14D"));
        assert_eq!(p("-P1D").as_deref(), Some("P-1D"));
        assert_eq!(p("-P1Y-2M").as_deref(), Some("P-1Y2M"));
        assert_eq!(p("p1d").as_deref(), Some("P1D"));
        assert_eq!(p("P-1DT-2H").as_deref(), Some("PT-26H"));
        assert_eq!(p("PT-1H30M").as_deref(), Some("PT-30M"));
        assert_eq!(p("PT0.0S").as_deref(), Some("PT0S"));
        assert_eq!(p("PT150M").as_deref(), Some("PT2H30M"));
        assert_eq!(p("PT-26H-30M-15S").as_deref(), Some("PT-26H-30M-15S"));
        for invalid in [
            "P",
            "1D",
            "P1DT",
            "PT",
            "P1.5D",
            "pt1h",
            "P1D1D",
            " P1D",
            "P10000000000D",
            "PT1.5H",
            "P1Y2M3DT",
        ] {
            assert!(Period::parse(invalid).is_none(), "{invalid}");
        }
        assert_eq!(p("P1Y2M3DT4H5M6S").as_deref(), Some("P1Y2M3DT4H5M6S"));
        assert_eq!(p("P1MT2H").as_deref(), Some("P1MT2H"));
        assert_eq!(p("P1WT1H").as_deref(), Some("PT169H"));
        assert_eq!(p("P1YT0S").as_deref(), Some("P1Y"));
        assert_eq!(p("-P1MT-30M").as_deref(), Some("P-1MT30M"));
        assert_eq!(
            Period::parse_detailed("P1Y2M3DT").unwrap_err(),
            PeriodError::Duration
        );
        assert_eq!(
            Period::parse_detailed("3 days").unwrap_err(),
            PeriodError::Period
        );
    }

    #[test]
    fn patterns_on_values() {
        let date = Value::Date(Date::new(2024, 3, 10).unwrap());
        assert_eq!(
            format_with_pattern(&date, "EEEE d MMMM", Some("es")),
            Some(Ok("domingo 10 marzo".to_owned()))
        );
        let parsed = parse_with_pattern(
            "lunes, 20 mayo 2024",
            &Type::Date,
            "EEEE, d MMMM yyyy",
            Some("es"),
        );
        assert_eq!(
            parsed.map(|value| format!("{value:?}")).as_deref(),
            Ok("|2024-05-20|")
        );
        let error = parse_with_pattern(
            "2024-03-07 10:20",
            &Type::DateTime,
            "yyyy-MM-dd HH:mm",
            None,
        )
        .unwrap_err();
        assert_eq!(error, "the pattern gives no time zone or offset");
        let zoned = parse_with_pattern(
            "2024-07-07 10:20 Europe/Berlin",
            &Type::DateTime,
            "yyyy-MM-dd HH:mm VV",
            None,
        );
        assert_eq!(
            zoned.map(|value| format!("{value:?}")).as_deref(),
            Ok("|2024-07-07T10:20:00+02:00|")
        );
        // An offset with a zone fixes the instant, as in ISO text.
        let both = parse_with_pattern(
            "2024-03-05T10:00:00+05:00 Europe/Berlin",
            &Type::DateTime,
            "yyyy-MM-dd'T'HH:mm:ssXXX VV",
            None,
        );
        assert_eq!(
            both.map(|value| format!("{value:?}")).as_deref(),
            Ok("|2024-03-05T06:00:00+01:00|")
        );
    }

    #[test]
    fn times_compare_by_their_utc_time_of_day_wrapping_at_midnight() {
        let at = |hour: i8, offset: i8| OffsetTime {
            time: LocalTime::constant(hour, 0, 0, 0),
            offset: Offset::constant(offset),
        };
        assert_eq!(at(1, 2).utc_nanos(), at(23, 0).utc_nanos());
        assert!(at(1, 2).utc_nanos() > at(22, 0).utc_nanos());
        assert_eq!(at(22, -3).utc_nanos(), at(1, 0).utc_nanos());
    }

    #[test]
    fn wall_clock_times_keep_their_offset_in_a_repeated_hour() {
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let local = LocalDateTime::constant(2024, 10, 27, 2, 0, 0, 0);
        let at = |preferred: Option<i8>| {
            zoned_from_local(local, &berlin, preferred.map(Offset::constant))
                .map(|zoned| format_zoned(&zoned))
                .unwrap()
        };
        assert!(at(Some(1)).starts_with("2024-10-27T02:00:00+01:00"));
        assert!(at(Some(2)).starts_with("2024-10-27T02:00:00+02:00"));
        assert!(at(None).starts_with("2024-10-27T02:00:00+02:00"));
        assert!(at(Some(5)).starts_with("2024-10-27T02:00:00+02:00"));
        // A skipped hour moves forward by the gap.
        let gap = LocalDateTime::constant(2024, 3, 31, 2, 30, 0, 0);
        let zoned = zoned_from_local(gap, &berlin, Some(Offset::constant(1))).unwrap();
        assert!(format_zoned(&zoned).starts_with("2024-03-31T03:30:00+02:00"));
        // A pattern with an offset and a zone takes the offset in the
        // repeated hour.
        let parsed = parse_with_pattern(
            "2024-10-27 02:30 +01:00 Europe/Berlin",
            &Type::DateTime,
            "yyyy-MM-dd HH:mm xxx VV",
            None,
        );
        assert_eq!(
            parsed.map(|value| format!("{value:?}")).as_deref(),
            Ok("|2024-10-27T02:30:00+01:00|")
        );
    }
}
