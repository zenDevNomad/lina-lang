//! Date and time patterns (`dd.MM.yyyy HH:mm`), as Lina uses them for `as String {format}` and
//! `as Date {format}`: formatting, and strict parsing: text is matched
//! ignoring case, every field must be in its range (`HH` 0 to 23, `kk` 1
//! to 24, a day that the month has), and `yy` reads as 2000 to 2099.

use std::fmt::Write as _;

use jiff::Timestamp;
use jiff::civil::{Date, Time as LocalTime};
use jiff::tz::{Offset, TimeZone};

use super::locale::Locale;
use super::{format_offset, parse_time_zone};

/// One element of a compiled pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Literal(String),
    Field {
        letter: char,
        count: usize,
        /// Minimum digits needed by the following adjacent numeric fields.
        reserved: usize,
    },
    OptionalStart,
    OptionalEnd,
    /// `p`: pad the next element with spaces to this width.
    Pad(usize),
}

const LETTERS: &str = "GuyDMLdQqYwWEecFaKkhHmsSAnNVvzOXxZ";

/// A reusable date or time pattern. Parsing keeps all per-value state
/// separate from the pattern so concurrent runs can share it.
#[derive(Debug)]
pub struct DatePattern {
    items: Vec<Item>,
    capacity: usize,
}

impl DatePattern {
    pub fn new(pattern: &str) -> Result<Self, String> {
        Ok(Self {
            items: compile(pattern)?,
            capacity: pattern.len().min(128),
        })
    }

    pub fn format(&self, fields: &Fields<'_>, locale: &Locale) -> Result<String, String> {
        let mut out = String::with_capacity(self.capacity);
        format_items(&self.items, fields, locale, &mut out)?;
        Ok(out)
    }

    pub fn parse(&self, text: &str, locale: &Locale) -> Result<Parsed, ParseError> {
        let mut state = ParseState {
            text,
            pos: 0,
            digit_run: 0..0,
            parsed: Parsed::default(),
            locale,
        };
        state
            .parse_items(&self.items)
            .map_err(|pos| ParseError::At(text[..pos].chars().count()))?;
        if state.pos < text.len() {
            return Err(ParseError::Unparsed(text[..state.pos].chars().count()));
        }
        Ok(state.parsed)
    }
}

/// Checks a pattern without using it; an error names what is wrong.
pub fn check(pattern: &str) -> Result<(), String> {
    compile(pattern).map(|_| ())
}

/// Compiles a pattern; an error names what is wrong with it.
fn compile(pattern: &str) -> Result<Vec<Item>, String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\'' {
            if chars.get(index + 1) == Some(&'\'') {
                push_literal(&mut items, "'");
                index += 2;
                continue;
            }
            let mut literal = String::new();
            index += 1;
            loop {
                match chars.get(index) {
                    None => {
                        return Err(format!(
                            "the date pattern `{pattern}` has an unclosed quote"
                        ));
                    }
                    Some('\'') if chars.get(index + 1) == Some(&'\'') => {
                        literal.push('\'');
                        index += 2;
                    }
                    Some('\'') => {
                        index += 1;
                        break;
                    }
                    Some(other) => {
                        literal.push(*other);
                        index += 1;
                    }
                }
            }
            push_literal(&mut items, &literal);
        } else if ch.is_ascii_alphabetic() {
            let mut count = 1;
            while chars.get(index + count) == Some(&ch) {
                count += 1;
            }
            index += count;
            if ch == 'p' {
                let mut width = count;
                // `pp` followed by a count of letters is a width given by the count of `p`s.
                if width == 0 {
                    width = 1;
                }
                items.push(Item::Pad(width));
                continue;
            }
            if !LETTERS.contains(ch) {
                return Err(format!("`{ch}` is not a date pattern letter"));
            }
            check_count(ch, count)?;
            items.push(Item::Field {
                letter: ch,
                count,
                reserved: 0,
            });
        } else if ch == '[' {
            depth += 1;
            items.push(Item::OptionalStart);
            index += 1;
        } else if ch == ']' {
            if depth == 0 {
                return Err("the date pattern has a `]` without a `[` before it".to_owned());
            }
            depth -= 1;
            items.push(Item::OptionalEnd);
            index += 1;
        } else if matches!(ch, '{' | '}' | '#') {
            return Err(format!(
                "`{ch}` is reserved in date patterns; quote it as `'{ch}'` to use it as text"
            ));
        } else {
            push_literal(&mut items, ch.encode_utf8(&mut [0; 4]));
            index += 1;
        }
    }
    for _ in 0..depth {
        items.push(Item::OptionalEnd);
    }
    // A long compact date pattern must not scan the remaining fields
    // again at every digit. Compute each suffix width in one backward pass.
    let mut width = 0;
    for item in items.iter_mut().rev() {
        let Item::Field {
            letter,
            count,
            reserved,
        } = item
        else {
            width = 0;
            continue;
        };
        *reserved = width;
        if is_numeric(*letter, *count) {
            width += match (*letter, *count) {
                ('S', n) => n,
                ('u' | 'y' | 'Y', 2) => 2,
                (ch, n) => numeric_width(ch, n).0,
            };
        } else {
            width = 0;
        }
    }
    Ok(items)
}

fn push_literal(items: &mut Vec<Item>, text: &str) {
    if let Some(Item::Literal(previous)) = items.last_mut() {
        previous.push_str(text);
    } else {
        items.push(Item::Literal(text.to_owned()));
    }
}

fn check_count(letter: char, count: usize) -> Result<(), String> {
    let max = match letter {
        'G' | 'M' | 'L' | 'Q' | 'q' | 'E' | 'e' | 'c' | 'X' | 'x' | 'Z' => 5,
        'd' | 'h' | 'H' | 'k' | 'K' | 'm' | 's' | 'w' | 'V' | 'v' => 2,
        'D' => 3,
        'a' | 'W' | 'F' => 1,
        'z' | 'O' => 4,
        'S' => 9,
        _ => 19,
    };
    let invalid = match letter {
        'V' => count != 2,
        'v' => count != 1 && count != 4,
        'O' => count != 1 && count != 4,
        'c' => count == 2,
        _ => false,
    };
    if count > max || invalid {
        return Err(format!(
            "too many `{letter}` letters in a row in the date pattern"
        ));
    }
    Ok(())
}

/// What a value offers to a pattern.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fields<'a> {
    pub date: Option<Date>,
    pub time: Option<LocalTime>,
    pub offset: Option<Offset>,
    /// A region zone, for zone ids and names.
    pub zone: Option<&'a TimeZone>,
    /// The instant, for zone names that depend on daylight saving time.
    pub timestamp: Option<Timestamp>,
}

fn field_name(letter: char) -> &'static str {
    match letter {
        'G' => "era",
        'u' => "year",
        'y' => "year of era",
        'D' => "day of year",
        'M' | 'L' => "month",
        'd' => "day of month",
        'Q' | 'q' => "quarter",
        'Y' => "week-based year",
        'w' => "week of the year",
        'W' => "week of the month",
        'E' | 'e' | 'c' => "day of the week",
        'F' => "aligned week of the month",
        'a' => "AM/PM marker",
        'h' => "clock hour of AM/PM",
        'K' => "hour of AM/PM",
        'k' => "clock hour of the day",
        'H' => "hour of the day",
        'm' => "minute",
        's' => "second",
        'S' | 'n' => "fraction of a second",
        'A' => "millisecond of the day",
        'N' => "nanosecond of the day",
        _ => "offset",
    }
}

/// Formats with a pattern. Errors name the first field the value lacks
/// (`the value has no hour of the day`) or the pattern problem.
pub fn format(pattern: &str, fields: &Fields<'_>, locale: &Locale) -> Result<String, String> {
    DatePattern::new(pattern)?.format(fields, locale)
}

fn format_items(
    items: &[Item],
    fields: &Fields<'_>,
    locale: &Locale,
    out: &mut String,
) -> Result<(), String> {
    let mut pad = None;
    let mut sections = Vec::new();
    let mut index = 0;
    while let Some(item) = items.get(index) {
        index += 1;
        match item {
            Item::Literal(text) => out.push_str(text),
            Item::Pad(width) => pad = Some(*width),
            Item::OptionalStart => sections.push((out.len(), pad.take())),
            Item::OptionalEnd => pad = sections.pop().and_then(|(_, pad)| pad),
            Item::Field { letter, count, .. } => {
                let start = out.len();
                let result = format_field(out, *letter, *count, fields, locale).and_then(|()| {
                    if let Some(width) = pad.take() {
                        let length = out[start..].chars().count();
                        if length > width {
                            return Err(format!(
                                "the field has {length} characters, more than its pad width {width}"
                            ));
                        }
                        if length < width {
                            out.insert_str(start, &" ".repeat(width - length));
                        }
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    let Some((before, outer_pad)) = sections.pop() else {
                        return Err(error);
                    };
                    out.truncate(before);
                    pad = outer_pad;
                    skip_section(items, &mut index);
                }
            }
        }
    }
    Ok(())
}

fn skip_section(items: &[Item], index: &mut usize) {
    let mut depth = 1;
    while *index < items.len() && depth > 0 {
        match items[*index] {
            Item::OptionalStart => depth += 1,
            Item::OptionalEnd => depth -= 1,
            _ => {}
        }
        *index += 1;
    }
}

fn pad_number(out: &mut String, value: i64, width: usize) {
    if value < 0 {
        out.push('-');
    }
    let _ = write!(out, "{:0width$}", value.unsigned_abs());
}

/// Two year digits for a count of 2. At a count of 4 or more, a longer
/// positive year carries an explicit sign.
fn format_year(out: &mut String, value: i64, count: usize) {
    if count == 2 {
        pad_number(out, value.rem_euclid(100), 2);
    } else {
        if count >= 4 && value > 0 && value.ilog10() as usize >= count {
            out.push('+');
        }
        pad_number(out, value, count);
    }
}

/// Day of week counted from the locale's first day (1 to 7).
fn localized_day_of_week(date: Date, locale: &Locale) -> i64 {
    let monday_based = i64::from(date.weekday().to_monday_one_offset());
    if locale.week_starts_sunday() {
        monday_based % 7 + 1
    } else {
        monday_based
    }
}

/// The first day of week 1 of `year` under the locale's week rules.
fn week_one_start(year: i16, locale: &Locale) -> Option<Date> {
    let january_first = Date::new(year, 1, 1).ok()?;
    let offset = localized_day_of_week(january_first, locale) - 1;
    let days_in_first_week = 7 - offset;
    let start = if days_in_first_week >= i64::from(locale.minimal_days_in_first_week()) {
        -offset
    } else {
        7 - offset
    };
    january_first
        .checked_add(jiff::Span::new().days(start))
        .ok()
}

/// The week-based year and week number of a date.
fn week_of_year(date: Date, locale: &Locale) -> Option<(i64, i64)> {
    let year = date.year();
    let mut base_year = year;
    let mut start = week_one_start(year, locale)?;
    if date < start {
        base_year = year.checked_sub(1)?;
        start = week_one_start(base_year, locale)?;
    } else if let Some(next) = year
        .checked_add(1)
        .and_then(|next| week_one_start(next, locale))
        && date >= next
    {
        base_year = year + 1;
        start = next;
    }
    let days = (date - start).get_days();
    Some((i64::from(base_year), i64::from(days) / 7 + 1))
}

fn week_of_month(date: Date, locale: &Locale) -> i64 {
    let day = i64::from(date.day());
    let index = localized_day_of_week(date, locale) - 1;
    let first_index = (index - (day - 1)).rem_euclid(7);
    if 7 - first_index >= i64::from(locale.minimal_days_in_first_week()) {
        (day - 1 + first_index) / 7 + 1
    } else {
        (day - 1 + first_index) / 7
    }
}

fn format_offset_field(letter: char, count: usize, offset: Offset, locale: &Locale) -> String {
    let seconds = offset.seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    let (hours, minutes, secs) = (abs / 3600, (abs % 3600) / 60, abs % 60);
    if seconds == 0 && letter == 'X' {
        return "Z".to_owned();
    }
    match (letter, count) {
        ('X' | 'x', 1) => {
            if minutes == 0 {
                format!("{sign}{hours:02}")
            } else {
                format!("{sign}{hours:02}{minutes:02}")
            }
        }
        ('X' | 'x', 2) | ('Z', 1..=3) => format!("{sign}{hours:02}{minutes:02}"),
        ('X' | 'x', 3) => format!("{sign}{hours:02}:{minutes:02}"),
        ('X' | 'x', 4) => {
            if secs == 0 {
                format!("{sign}{hours:02}{minutes:02}")
            } else {
                format!("{sign}{hours:02}{minutes:02}{secs:02}")
            }
        }
        ('Z', 5) if seconds == 0 => "Z".to_owned(),
        ('O', 1) => {
            let prefix = locale.gmt_prefix();
            if seconds == 0 {
                prefix.to_owned()
            } else if minutes == 0 && secs == 0 {
                format!("{prefix}{sign}{hours}")
            } else if secs == 0 {
                format!("{prefix}{sign}{hours}:{minutes:02}")
            } else {
                format!("{prefix}{sign}{hours}:{minutes:02}:{secs:02}")
            }
        }
        ('O', _) | ('Z', 4) => {
            let prefix = locale.gmt_prefix();
            if seconds == 0 {
                prefix.to_owned()
            } else if secs == 0 {
                format!("{prefix}{sign}{hours:02}:{minutes:02}")
            } else {
                format!("{prefix}{sign}{hours:02}:{minutes:02}:{secs:02}")
            }
        }
        _ => {
            if secs == 0 {
                format!("{sign}{hours:02}:{minutes:02}")
            } else {
                format!("{sign}{hours:02}:{minutes:02}:{secs:02}")
            }
        }
    }
}

/// The zone id printed for `VV`: the region id, or the offset id.
fn zone_id(fields: &Fields<'_>) -> Option<String> {
    if let Some(name) = fields.zone.and_then(super::region_name) {
        return Some(name.to_owned());
    }
    fields.offset.map(format_offset)
}

fn zone_text(fields: &Fields<'_>, locale: &Locale, full: bool, generic: bool) -> Option<String> {
    let Some(zone) = fields.zone else {
        return fields.offset.map(format_offset);
    };
    let Some(name) = super::region_name(zone) else {
        return fields.offset.map(format_offset);
    };
    let daylight = fields
        .timestamp
        .is_some_and(|timestamp| zone.to_offset_info(timestamp).dst().is_dst());
    if generic && let Some(text) = locale.generic_zone_name(name, full) {
        return Some(text.to_owned());
    }
    if let Some(text) = locale.zone_name(name, daylight, full) {
        return Some(text.to_owned());
    }
    match fields.timestamp {
        Some(timestamp) => Some(zone.to_offset_info(timestamp).abbreviation().to_owned()),
        None => Some(name.to_owned()),
    }
}

fn format_field(
    out: &mut String,
    letter: char,
    count: usize,
    fields: &Fields<'_>,
    locale: &Locale,
) -> Result<(), String> {
    let unsupported = || format!("the value has no {}", field_name(letter));
    let date = || fields.date.ok_or_else(unsupported);
    let time = || fields.time.ok_or_else(unsupported);
    let names = locale.names;
    match letter {
        'G' => {
            let index = usize::from(date()?.year() > 0);
            match count {
                1..=3 => out.push_str(names.eras_short[index]),
                4 => out.push_str(names.eras_full[index]),
                _ => out.push_str(names.eras_narrow[index]),
            }
        }
        'u' => format_year(out, i64::from(date()?.year()), count),
        'y' => {
            let year = i64::from(date()?.year());
            format_year(out, if year <= 0 { 1 - year } else { year }, count)
        }
        'Y' => {
            let (year, _) = week_of_year(date()?, locale).ok_or_else(unsupported)?;
            format_year(out, year, count)
        }
        'w' => {
            let (_, week) = week_of_year(date()?, locale).ok_or_else(unsupported)?;
            pad_number(out, week, count)
        }
        'W' => pad_number(out, week_of_month(date()?, locale), count),
        'F' => pad_number(out, (i64::from(date()?.day()) - 1) / 7 + 1, count),
        'D' => pad_number(out, i64::from(date()?.day_of_year()), count),
        'd' => pad_number(out, i64::from(date()?.day()), count),
        'M' | 'L' => {
            let month = date()?.month();
            let index = (month - 1) as usize;
            match (count, letter) {
                (1 | 2, _) => pad_number(out, i64::from(month), count),
                (3, 'M') => out.push_str(names.months_short[index]),
                (3, _) => out.push_str(names.standalone_months_short[index]),
                (4, 'M') => out.push_str(names.months[index]),
                (4, _) => out.push_str(names.standalone_months[index]),
                _ => out.push_str(names.months_narrow[index]),
            }
        }
        'Q' | 'q' => {
            let quarter = (date()?.month() - 1) / 3 + 1;
            let index = (quarter - 1) as usize;
            match count {
                1 | 2 => pad_number(out, i64::from(quarter), count),
                3 => out.push_str(names.quarters_short[index]),
                4 => out.push_str(names.quarters_full[index]),
                _ => pad_number(out, i64::from(quarter), 1),
            }
        }
        'E' | 'e' | 'c' => {
            let date = date()?;
            let index = date.weekday().to_monday_zero_offset() as usize;
            match count {
                1 | 2 if letter != 'E' => {
                    pad_number(out, localized_day_of_week(date, locale), count)
                }
                1..=3 if letter == 'c' => out.push_str(names.standalone_days_short[index]),
                1..=3 => out.push_str(names.days_short[index]),
                4 => out.push_str(names.days[index]),
                _ => out.push_str(names.days_narrow[index]),
            }
        }
        'a' => out.push_str(names.am_pm[usize::from(time()?.hour() >= 12)]),
        'H' => pad_number(out, i64::from(time()?.hour()), count),
        'k' => {
            let hour = time()?.hour();
            pad_number(out, if hour == 0 { 24 } else { i64::from(hour) }, count)
        }
        'K' => pad_number(out, i64::from(time()?.hour() % 12), count),
        'h' => {
            let hour = time()?.hour() % 12;
            pad_number(out, if hour == 0 { 12 } else { i64::from(hour) }, count)
        }
        'm' => pad_number(out, i64::from(time()?.minute()), count),
        's' => pad_number(out, i64::from(time()?.second()), count),
        'S' => {
            let nanos = i64::from(time()?.subsec_nanosecond());
            pad_number(out, nanos / 10_i64.pow(9 - count as u32), count)
        }
        'n' => pad_number(out, i64::from(time()?.subsec_nanosecond()), count),
        'A' => {
            let time = time()?;
            let millis = i64::from(time.hour()) * 3_600_000
                + i64::from(time.minute()) * 60_000
                + i64::from(time.second()) * 1000
                + i64::from(time.subsec_nanosecond()) / 1_000_000;
            pad_number(out, millis, count)
        }
        'N' => {
            let time = time()?;
            let nanos = (i64::from(time.hour()) * 3600
                + i64::from(time.minute()) * 60
                + i64::from(time.second()))
                * 1_000_000_000
                + i64::from(time.subsec_nanosecond());
            pad_number(out, nanos, count)
        }
        'V' | 'z' | 'v' => {
            let zone = if letter == 'V' {
                zone_id(fields)
            } else {
                zone_text(fields, locale, count == 4, letter == 'v')
            };
            out.push_str(&zone.ok_or_else(|| "the value has no time zone".to_owned())?);
        }
        _ => {
            let offset = fields.offset.ok_or_else(unsupported)?;
            out.push_str(&format_offset_field(letter, count, offset, locale))
        }
    }
    Ok(())
}

/// Fields read by [`parse`], before resolution.
#[derive(Clone, Debug, Default)]
pub struct Parsed {
    era: Option<i64>,
    year: Option<i64>,
    year_of_era: Option<i64>,
    week_based_year: Option<i64>,
    week: Option<i64>,
    week_of_month: Option<i64>,
    aligned_week_of_month: Option<i64>,
    quarter: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    day_of_year: Option<i64>,
    /// ISO day of week, Monday 1.
    day_of_week: Option<i64>,
    /// Day of week counted from the locale's first day.
    local_day_of_week: Option<i64>,
    hour_of_day: Option<i64>,
    clock_hour_of_day: Option<i64>,
    hour_of_am_pm: Option<i64>,
    clock_hour_of_am_pm: Option<i64>,
    am_pm: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    nano: Option<i64>,
    milli_of_day: Option<i64>,
    nano_of_day: Option<i64>,
    pub offset: Option<Offset>,
    pub zone: Option<TimeZone>,
    /// The first field the text gives twice with different values.
    conflict: Option<String>,
}

/// A field of [`Parsed`] that a pattern letter sets.
#[derive(Clone, Copy)]
enum Field {
    Era,
    Year,
    YearOfEra,
    WeekBasedYear,
    Week,
    WeekOfMonth,
    AlignedWeekOfMonth,
    Quarter,
    Month,
    Day,
    DayOfYear,
    DayOfWeek,
    LocalDayOfWeek,
    HourOfDay,
    ClockHourOfDay,
    HourOfAmPm,
    ClockHourOfAmPm,
    AmPm,
    Minute,
    Second,
    Nano,
    MilliOfDay,
    NanoOfDay,
}

fn range(name: &str, value: i64, low: i64, high: i64) -> Result<i64, String> {
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "the {name} {value} is out of range ({low} to {high})"
        ))
    }
}

/// Fails when a field the text gives disagrees with the value resolved
/// from the other fields: `"2024-03-15"` read with `yyyy-MM-DD` gives day
/// 15 of the year, which is not in March.
fn agrees(
    name: &str,
    given: Option<i64>,
    actual: i64,
    resolved: impl FnOnce() -> String,
) -> Result<(), String> {
    match given {
        Some(given) if given != actual => {
            Err(format!("the {name} {given} does not match {}", resolved()))
        }
        _ => Ok(()),
    }
}

impl Parsed {
    /// Records a field; a second, different value for it is a conflict.
    fn set(&mut self, field: Field, value: i64) {
        let (slot, name) = match field {
            Field::Era => (&mut self.era, "era"),
            Field::Year => (&mut self.year, "year"),
            Field::YearOfEra => (&mut self.year_of_era, "year of era"),
            Field::WeekBasedYear => (&mut self.week_based_year, "week-based year"),
            Field::Week => (&mut self.week, "week of the year"),
            Field::WeekOfMonth => (&mut self.week_of_month, "week of the month"),
            Field::AlignedWeekOfMonth => {
                (&mut self.aligned_week_of_month, "aligned week of the month")
            }
            Field::Quarter => (&mut self.quarter, "quarter"),
            Field::Month => (&mut self.month, "month"),
            Field::Day => (&mut self.day, "day of month"),
            Field::DayOfYear => (&mut self.day_of_year, "day of year"),
            Field::DayOfWeek => (&mut self.day_of_week, "day of the week"),
            Field::LocalDayOfWeek => (&mut self.local_day_of_week, "day of the week"),
            Field::HourOfDay => (&mut self.hour_of_day, "hour of the day"),
            Field::ClockHourOfDay => (&mut self.clock_hour_of_day, "clock hour of the day"),
            Field::HourOfAmPm => (&mut self.hour_of_am_pm, "hour of AM/PM"),
            Field::ClockHourOfAmPm => (&mut self.clock_hour_of_am_pm, "clock hour of AM/PM"),
            Field::AmPm => (&mut self.am_pm, "AM/PM marker"),
            Field::Minute => (&mut self.minute, "minute"),
            Field::Second => (&mut self.second, "second"),
            Field::Nano => (&mut self.nano, "fraction of a second"),
            Field::MilliOfDay => (&mut self.milli_of_day, "millisecond of the day"),
            Field::NanoOfDay => (&mut self.nano_of_day, "nanosecond of the day"),
        };
        match *slot {
            Some(old) if old != value => {
                if self.conflict.is_none() {
                    self.conflict = Some(format!(
                        "the text gives two values for the {name}: {old} and {value}"
                    ));
                }
            }
            _ => *slot = Some(value),
        }
    }

    /// Records the offset; a second, different one is a conflict.
    fn set_offset(&mut self, offset: Offset) {
        match self.offset {
            Some(old) if old != offset => {
                if self.conflict.is_none() {
                    self.conflict = Some("the text gives two different offsets".to_owned());
                }
            }
            _ => self.offset = Some(offset),
        }
    }

    /// Records the zone; a second, different one is a conflict.
    fn set_zone(&mut self, zone: TimeZone) {
        match &self.zone {
            Some(old) if *old != zone => {
                if self.conflict.is_none() {
                    self.conflict = Some("the text gives two different time zones".to_owned());
                }
            }
            _ => self.zone = Some(zone),
        }
    }

    /// The date the fields describe, if they describe one. Every date
    /// field the text gives must agree with it.
    pub fn date(&self, locale: &Locale) -> Result<Option<Date>, String> {
        if let Some(conflict) = &self.conflict {
            return Err(conflict.clone());
        }
        let year = match (self.year, self.year_of_era) {
            (Some(year), _) => Some(year),
            (None, Some(year)) => Some(if self.era == Some(0) { 1 - year } else { year }),
            _ => None,
        };
        let date = if let (Some(year), Some(month), Some(day)) = (year, self.month, self.day) {
            let year = range("year", year, -9999, 9999)?;
            let month = range("month", month, 1, 12)?;
            let first =
                Date::new(year as i16, month as i8, 1).map_err(|error| error.to_string())?;
            let day = range("day of month", day, 1, i64::from(first.days_in_month()))?;
            Some(
                Date::new(year as i16, month as i8, day as i8)
                    .map_err(|error| error.to_string())?,
            )
        } else if let (Some(year), Some(day_of_year)) = (year, self.day_of_year) {
            let year = range("year", year, -9999, 9999)?;
            let first = Date::new(year as i16, 1, 1).map_err(|error| error.to_string())?;
            let day = range(
                "day of year",
                day_of_year,
                1,
                i64::from(first.days_in_year()),
            )?;
            Some(
                first
                    .checked_add(jiff::Span::new().days(day - 1))
                    .map_err(|error| error.to_string())?,
            )
        } else if let (Some(year), Some(week), Some(day)) =
            (self.week_based_year, self.week, self.local_day_of_week)
        {
            let year = range("year", year, -9999, 9999)?;
            let start = week_one_start(year as i16, locale)
                .ok_or_else(|| "the week-based year is out of range".to_owned())?;
            let next = week_one_start(year as i16 + 1, locale)
                .ok_or_else(|| "the week-based year is out of range".to_owned())?;
            let weeks = i64::from((next - start).get_days()) / 7;
            let week = range("week of the year", week, 1, weeks)?;
            let day = range("day of the week", day, 1, 7)?;
            Some(
                start
                    .checked_add(jiff::Span::new().days((week - 1) * 7 + (day - 1)))
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        let Some(date) = date else {
            return Ok(None);
        };
        if let Some(day_of_week) = self.day_of_week {
            let actual = i64::from(date.weekday().to_monday_one_offset());
            if actual != day_of_week {
                return Err(format!(
                    "the day of the week does not match the date {}",
                    super::format_date(date)
                ));
            }
        }
        let resolved = || format!("the date {}", super::format_date(date));
        let year = i64::from(date.year());
        agrees("year", self.year, year, resolved)?;
        let year_of_era = match self.era {
            Some(_) if year <= 0 => 1 - year,
            _ => year,
        };
        agrees("year of era", self.year_of_era, year_of_era, resolved)?;
        agrees("era", self.era, i64::from(year > 0), resolved)?;
        agrees("month", self.month, i64::from(date.month()), resolved)?;
        agrees("day of month", self.day, i64::from(date.day()), resolved)?;
        if self.day_of_year.is_some() {
            agrees(
                "day of year",
                self.day_of_year,
                i64::from(date.day_of_year()),
                resolved,
            )?;
        }
        agrees(
            "quarter",
            self.quarter,
            i64::from((date.month() - 1) / 3 + 1),
            resolved,
        )?;
        if self.week_based_year.is_some() || self.week.is_some() {
            let (week_year, week) = week_of_year(date, locale)
                .ok_or_else(|| "the week-based year is out of range".to_owned())?;
            agrees("week-based year", self.week_based_year, week_year, resolved)?;
            agrees("week of the year", self.week, week, resolved)?;
        }
        if self.local_day_of_week.is_some() {
            agrees(
                "day of the week",
                self.local_day_of_week,
                localized_day_of_week(date, locale),
                resolved,
            )?;
        }
        if self.week_of_month.is_some() {
            agrees(
                "week of the month",
                self.week_of_month,
                week_of_month(date, locale),
                resolved,
            )?;
        }
        agrees(
            "aligned week of the month",
            self.aligned_week_of_month,
            (i64::from(date.day()) - 1) / 7 + 1,
            resolved,
        )?;
        Ok(Some(date))
    }

    /// The time of day the fields describe, if they describe one. Every
    /// hour field the text gives must agree: `"10:00 PM"` read with
    /// `HH:mm a` fails rather than give 10:00.
    pub fn time(&self) -> Result<Option<LocalTime>, String> {
        if let Some(conflict) = &self.conflict {
            return Err(conflict.clone());
        }
        let day = self
            .hour_of_day
            .map(|hour| range("hour of the day", hour, 0, 23))
            .transpose()?;
        let clock = self
            .clock_hour_of_day
            .map(|hour| range("clock hour of the day", hour, 1, 24))
            .transpose()?
            .map(|h| h % 24);
        let half_clock = self
            .clock_hour_of_am_pm
            .map(|hour| range("clock hour of AM/PM", hour, 1, 12))
            .transpose()?
            .map(|h| h % 12);
        let half = self
            .hour_of_am_pm
            .map(|hour| range("hour of AM/PM", hour, 0, 11))
            .transpose()?;
        let mut halves = [half_clock, half].into_iter().flatten();
        let mut hours = [day, clock].into_iter().flatten().chain(
            halves
                .clone()
                .filter_map(|half| self.am_pm.map(|ampm| half + ampm * 12)),
        );
        let Some(hour) = hours.next() else {
            return Ok(None);
        };
        let mismatch = || "the hour fields of the text do not agree".to_owned();
        if hours.any(|other| other != hour)
            || halves.any(|half| half != hour % 12)
            || self.am_pm.is_some_and(|am_pm| am_pm != hour / 12)
        {
            return Err(mismatch());
        }
        let minute = range("minute", self.minute.unwrap_or(0), 0, 59)?;
        let second = range("second", self.second.unwrap_or(0), 0, 59)?;
        let nano = range(
            "fraction of a second",
            self.nano.unwrap_or(0),
            0,
            999_999_999,
        )?;
        let time = LocalTime::new(hour as i8, minute as i8, second as i8, nano as i32)
            .map_err(|error| error.to_string())?;
        if self.milli_of_day.is_none() && self.nano_of_day.is_none() {
            return Ok(Some(time));
        }
        let nanos = time.duration_since(LocalTime::midnight()).as_nanos();
        let resolved = || format!("the time {}", time);
        agrees(
            "millisecond of the day",
            self.milli_of_day,
            (nanos / 1_000_000) as i64,
            resolved,
        )?;
        agrees(
            "nanosecond of the day",
            self.nano_of_day,
            nanos as i64,
            resolved,
        )?;
        Ok(Some(time))
    }
}

/// Where parsing failed: a character index into the text.
#[derive(Debug)]
pub enum ParseError {
    At(usize),
    Unparsed(usize),
    Pattern(String),
}

/// Parses text with a pattern into unresolved fields.
pub fn parse(text: &str, pattern: &str, locale: &Locale) -> Result<Parsed, ParseError> {
    DatePattern::new(pattern)
        .map_err(ParseError::Pattern)?
        .parse(text, locale)
}

struct ParseState<'t, 'l> {
    text: &'t str,
    pos: usize,
    // Adjacent numeric fields consume the same run of ASCII digits.
    digit_run: std::ops::Range<usize>,
    parsed: Parsed,
    locale: &'l Locale,
}

impl ParseState<'_, '_> {
    fn rest(&self) -> &str {
        &self.text[self.pos..]
    }

    /// Optional sections restore both the text position and any fields
    /// already read if a later item in that section fails.
    fn parse_items(&mut self, items: &[Item]) -> Result<(), usize> {
        let mut saved = Vec::new();
        let mut index = 0;
        while let Some(item) = items.get(index) {
            index += 1;
            let result = match item {
                Item::Literal(literal) => {
                    let rest = self.rest();
                    if rest
                        .get(..literal.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(literal))
                    {
                        self.pos += literal.len();
                        Ok(())
                    } else {
                        Err(self.pos)
                    }
                }
                Item::Pad(_) => {
                    self.pos += self.rest().len() - self.rest().trim_start_matches(' ').len();
                    Ok(())
                }
                Item::OptionalStart => {
                    saved.push((self.pos, self.parsed.clone()));
                    continue;
                }
                Item::OptionalEnd => {
                    saved.pop();
                    continue;
                }
                Item::Field {
                    letter,
                    count,
                    reserved,
                } => self.parse_field(*letter, *count, *reserved),
            };
            if let Err(pos) = result {
                let Some((before, fields)) = saved.pop() else {
                    return Err(pos);
                };
                self.pos = before;
                self.parsed = fields;
                skip_section(items, &mut index);
            }
        }
        Ok(())
    }

    /// Reads up to `max` digits (at least `min`), leaving `reserved` digits
    /// for adjacent fields.
    fn digits(&mut self, min: usize, max: usize, reserved: usize) -> Result<i64, usize> {
        if !self.digit_run.contains(&self.pos) {
            let digits = self.rest().bytes().take_while(u8::is_ascii_digit).count();
            self.digit_run = self.pos..self.pos + digits;
        }
        let available = self.digit_run.end - self.pos;
        let take = available.saturating_sub(reserved).min(max);
        if take < min || take == 0 {
            return Err(self.pos);
        }
        let digits = &self.rest()[..take];
        let value = digits.parse::<i64>().map_err(|_| self.pos)?;
        self.pos += take;
        Ok(value)
    }

    fn signed_digits(
        &mut self,
        min: usize,
        max: usize,
        exceeds_pad: bool,
        reserved: usize,
    ) -> Result<i64, usize> {
        let start = self.pos;
        let sign = match self.rest().as_bytes().first() {
            Some(b'+') => {
                self.pos += 1;
                1
            }
            Some(b'-') => {
                self.pos += 1;
                -1
            }
            _ => 0,
        };
        let digit_start = self.pos;
        let max = if exceeds_pad && sign == 0 { min } else { max };
        let value = match self.digits(min, max, reserved) {
            Ok(value) => value,
            Err(_) => return Err(start),
        };
        let width = self.pos - digit_start;
        if exceeds_pad && sign == 1 && width <= min {
            return Err(start);
        }
        Ok(if sign < 0 { -value } else { value })
    }

    /// Matches the longest of the names, ignoring case; returns its index.
    fn text(&mut self, names: &[&str]) -> Result<usize, usize> {
        let rest = self.rest();
        let mut best: Option<(usize, usize)> = None;
        for (index, name) in names.iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            if let Some(length) = prefix_ignore_case(rest, name)
                && best.is_none_or(|(_, best_length)| length > best_length)
            {
                best = Some((index, length));
            }
        }
        match best {
            Some((index, length)) => {
                self.pos += length;
                Ok(index)
            }
            None => Err(self.pos),
        }
    }

    fn parse_field(&mut self, letter: char, count: usize, reserved: usize) -> Result<(), usize> {
        let names = self.locale.names;
        let (min, max) = numeric_width(letter, count);
        match letter {
            'G' => {
                let list = match count {
                    1..=3 => &names.eras_short,
                    4 => &names.eras_full,
                    _ => &names.eras_narrow,
                };
                let era = self.text(list)? as i64;
                self.parsed.set(Field::Era, era);
            }
            'u' | 'y' | 'Y' => {
                let value = if count == 2 {
                    2000 + self.digits(2, 2, reserved)?
                } else {
                    self.signed_digits(min, max, count >= 4, reserved)?
                };
                let field = match letter {
                    'u' => Field::Year,
                    'y' => Field::YearOfEra,
                    _ => Field::WeekBasedYear,
                };
                self.parsed.set(field, value);
            }
            'M' | 'L' if count >= 3 => {
                let list = match (count, letter) {
                    (3, 'M') => &names.months_short,
                    (3, _) => &names.standalone_months_short,
                    (4, 'M') => &names.months,
                    (4, _) => &names.standalone_months,
                    _ => &names.months_narrow,
                };
                let month = self.text(list)? as i64 + 1;
                self.parsed.set(Field::Month, month);
            }
            'E' | 'e' | 'c' if count >= 3 || letter == 'E' => {
                let list = match count {
                    1..=3 if letter == 'c' => &names.standalone_days_short,
                    1..=3 => &names.days_short,
                    4 => &names.days,
                    _ => &names.days_narrow,
                };
                let day = self.text(list)? as i64 + 1;
                self.parsed.set(Field::DayOfWeek, day);
            }
            'e' | 'c' => {
                let value = self.digits(min, max, reserved)?;
                self.parsed.set(Field::LocalDayOfWeek, value);
            }
            'Q' | 'q' if count >= 3 => {
                let list = if count == 3 {
                    &names.quarters_short
                } else {
                    &names.quarters_full
                };
                // A quarter alone does not resolve a date; it must
                // agree with the date the other fields give.
                let quarter = self.text(list)? as i64 + 1;
                self.parsed.set(Field::Quarter, quarter);
            }
            'a' => {
                let am_pm = self.text(&names.am_pm)? as i64;
                self.parsed.set(Field::AmPm, am_pm);
            }
            'S' => {
                let start = self.pos;
                let value = self.digits(count, count, 0)?;
                let width = self.pos - start;
                self.parsed
                    .set(Field::Nano, value * 10i64.pow(9 - width as u32));
            }
            'X' | 'x' | 'Z' | 'O' => {
                let offset = self.offset(letter, count)?;
                self.parsed.set_offset(offset);
            }
            'V' | 'z' | 'v' => {
                let zone = self.zone()?;
                self.parsed.set_zone(zone);
            }
            _ => {
                let value = self.digits(min, max, reserved)?;
                let field = match letter {
                    'D' => Field::DayOfYear,
                    'M' | 'L' => Field::Month,
                    'd' => Field::Day,
                    'Q' | 'q' => Field::Quarter,
                    'w' => Field::Week,
                    'W' => Field::WeekOfMonth,
                    'F' => Field::AlignedWeekOfMonth,
                    'H' => Field::HourOfDay,
                    'k' => Field::ClockHourOfDay,
                    'h' => Field::ClockHourOfAmPm,
                    'K' => Field::HourOfAmPm,
                    'm' => Field::Minute,
                    's' => Field::Second,
                    'n' => Field::Nano,
                    'A' => Field::MilliOfDay,
                    'N' => Field::NanoOfDay,
                    _ => return Ok(()),
                };
                self.parsed.set(field, value);
            }
        }
        Ok(())
    }

    fn two_digits(&mut self) -> Option<i64> {
        let rest = self.rest().as_bytes();
        if rest.len() >= 2 && rest[0].is_ascii_digit() && rest[1].is_ascii_digit() {
            let value = i64::from(rest[0] - b'0') * 10 + i64::from(rest[1] - b'0');
            self.pos += 2;
            Some(value)
        } else {
            None
        }
    }

    fn offset(&mut self, letter: char, count: usize) -> Result<Offset, usize> {
        let start = self.pos;
        let fail = |_: ()| start;
        if letter == 'O' || (letter == 'Z' && count == 4) {
            let prefix = self.locale.gmt_prefix();
            let length = prefix_ignore_case(self.rest(), prefix).ok_or(start)?;
            self.pos += length;
            if !matches!(self.rest().as_bytes().first(), Some(b'+' | b'-')) {
                return Ok(Offset::UTC);
            }
            let negative = self.rest().starts_with('-');
            self.pos += 1;
            let digits = self
                .rest()
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count()
                .min(2);
            if digits == 0 {
                return Err(start);
            }
            let hours: i64 = self.rest()[..digits].parse().map_err(|_| start)?;
            self.pos += digits;
            let mut minutes = 0;
            if self.rest().starts_with(':') {
                self.pos += 1;
                minutes = self.two_digits().ok_or(start)?;
            }
            return make_offset(negative, hours, minutes, 0).ok_or(start);
        }
        let zero_as_z = letter == 'X' || (letter == 'Z' && count == 5);
        if zero_as_z && matches!(self.rest().as_bytes().first(), Some(b'Z' | b'z')) {
            self.pos += 1;
            return Ok(Offset::UTC);
        }
        let negative = match self.rest().as_bytes().first() {
            Some(b'+') => false,
            Some(b'-') => true,
            _ => return Err(start),
        };
        self.pos += 1;
        let hours = self.two_digits().ok_or(start)?;
        let colon = matches!((letter, count), ('X' | 'x', 3 | 5) | ('Z', 5));
        let minutes_optional = matches!((letter, count), ('X' | 'x', 1));
        let seconds_allowed = matches!((letter, count), ('X' | 'x', 4 | 5) | ('Z', 5));
        let mut minutes = 0;
        let mut seconds = 0;
        let before_minutes = self.pos;
        if colon {
            if self.rest().starts_with(':') {
                self.pos += 1;
            } else {
                return Err(start);
            }
        }
        match self.two_digits() {
            Some(value) => minutes = value,
            None if minutes_optional => self.pos = before_minutes,
            None => return Err(start),
        }
        if seconds_allowed {
            let before = self.pos;
            if colon && self.rest().starts_with(':') {
                self.pos += 1;
            }
            match self.two_digits() {
                Some(value) => seconds = value,
                None => self.pos = before,
            }
        }
        make_offset(negative, hours, minutes, seconds)
            .ok_or(())
            .map_err(fail)
    }

    fn zone(&mut self) -> Result<TimeZone, usize> {
        let start = self.pos;
        let length = self
            .rest()
            .char_indices()
            .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || "/_+-:".contains(*ch))
            .last()
            .map_or(0, |(index, ch)| index + ch.len_utf8());
        let candidate = &self.rest()[..length];
        if let Some(zone) = parse_time_zone(candidate).or_else(|| zone_abbreviation(candidate)) {
            self.pos += length;
            return Ok(zone);
        }
        Err(start)
    }
}

fn make_offset(negative: bool, hours: i64, minutes: i64, seconds: i64) -> Option<Offset> {
    if hours > 18 || minutes > 59 || seconds > 59 {
        return None;
    }
    let total = (hours * 3600 + minutes * 60 + seconds) as i32;
    Offset::from_seconds(if negative { -total } else { total }).ok()
}

/// Zones for the abbreviations `z` parses.
fn zone_abbreviation(text: &str) -> Option<TimeZone> {
    let name = match text.to_ascii_uppercase().as_str() {
        "CET" | "CEST" | "MEZ" | "MESZ" => "Europe/Paris",
        "EST" | "EDT" => "America/New_York",
        "CST" | "CDT" => "America/Chicago",
        "MST" | "MDT" => "America/Denver",
        "PST" | "PDT" => "America/Los_Angeles",
        "JST" => "Asia/Tokyo",
        "BST" => "Europe/London",
        "GMT" | "UTC" => return Some(TimeZone::UTC),
        _ => return None,
    };
    TimeZone::get(name).ok()
}

/// The byte length of `prefix` at the start of `text`, ignoring case.
fn prefix_ignore_case(text: &str, prefix: &str) -> Option<usize> {
    let mut text_chars = text.char_indices();
    let mut end = 0;
    for expected in prefix.chars() {
        let (index, actual) = text_chars.next()?;
        if actual != expected && !actual.to_lowercase().eq(expected.to_lowercase()) {
            return None;
        }
        end = index + actual.len_utf8();
    }
    Some(end)
}

/// The digit widths of a numeric field: (minimum, maximum).
fn numeric_width(letter: char, count: usize) -> (usize, usize) {
    match (letter, count) {
        ('u' | 'y' | 'Y', 1) => (1, 19),
        ('u' | 'y' | 'Y', n) => (n, 19),
        ('D', 2) => (2, 3),
        ('n' | 'A' | 'N', n) => (n, 19),
        (_, 1) => (1, 19),
        (_, n) => (n, n),
    }
}

fn is_numeric(letter: char, count: usize) -> bool {
    match letter {
        'M' | 'L' | 'Q' | 'q' | 'e' | 'c' => count <= 2,
        'G' | 'E' | 'a' | 'V' | 'v' | 'z' | 'O' | 'X' | 'x' | 'Z' => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en() -> Locale {
        Locale::default()
    }

    fn date_fields(date: Date) -> Fields<'static> {
        Fields {
            date: Some(date),
            ..Fields::default()
        }
    }

    #[test]
    fn optional_sections_nest_without_using_the_call_stack() {
        let fields = date_fields(Date::new(2024, 9, 5).unwrap());
        let pattern = format!(
            "{}yyyy-MM-dd[ HH:mm]{}",
            "[".repeat(15_000),
            "]".repeat(15_000)
        );
        let text = format(&pattern, &fields, &en()).unwrap();
        assert_eq!(text, "2024-09-05");
        assert_eq!(
            parse(&text, &pattern, &en()).unwrap().date(&en()).unwrap(),
            fields.date
        );
        // Failing after a nested section committed must discard that
        // section too, including a date read before the failure.
        let mask = "[[yyyy]'-'MM'-'dd'!']yyyyMMdd";
        assert_eq!(
            parse("20240509", mask, &en()).unwrap().date(&en()).unwrap(),
            Some(Date::new(2024, 5, 9).unwrap())
        );
        assert_eq!(format("[[MM] h]dd", &fields, &en()).unwrap(), "05");
    }

    #[test]
    fn adjacent_numeric_fields_reserve_each_following_width() {
        let fields = date_fields(Date::new(2024, 9, 5).unwrap());
        let pattern = format!("yyyy{}", "MMdd".repeat(4_000));
        let text = format(&pattern, &fields, &en()).unwrap();
        assert_eq!(
            parse(&text, &pattern, &en()).unwrap().date(&en()).unwrap(),
            fields.date
        );
    }

    #[test]
    fn formats_dates() {
        let date = Date::new(2024, 9, 5).unwrap();
        let fields = date_fields(date);
        let f = |pattern: &str| format(pattern, &fields, &en()).unwrap();
        assert_eq!(f("dd.MM.yyyy"), "05.09.2024");
        assert_eq!(f("EEE, dd MMM yyyy"), "Thu, 05 Sep 2024");
        assert_eq!(f("MMMMM"), "S");
        assert_eq!(f("'Day' D 'of' yyyy"), "Day 249 of 2024");
        assert_eq!(f("dd MMM ''yy"), "05 Sep '24");
        assert_eq!(f("QQQ Q G"), "Q3 3 AD");
        assert_eq!(f(""), "");
        assert_eq!(
            format("yyyy-MM-dd HH:mm", &fields, &en()).unwrap_err(),
            "the value has no hour of the day"
        );
        assert_eq!(
            format("yyyy 'at", &fields, &en()).unwrap_err(),
            "the date pattern `yyyy 'at` has an unclosed quote"
        );
        assert_eq!(
            format("yyyy-bb", &fields, &en()).unwrap_err(),
            "`b` is not a date pattern letter"
        );
    }

    #[test]
    fn week_fields_follow_the_locale() {
        let us = Locale::from_tag(Some("en-US")).unwrap();
        let de = Locale::from_tag(Some("de-DE")).unwrap();
        let date = Date::new(2024, 12, 29).unwrap();
        let fields = date_fields(date);
        assert_eq!(format("YYYY-'W'ww-e", &fields, &us).unwrap(), "2025-W01-1");
        assert_eq!(format("YYYY-'W'ww-e", &fields, &de).unwrap(), "2024-W52-7");
    }

    #[test]
    fn formats_times_and_offsets() {
        let time = LocalTime::new(0, 15, 9, 123_456_789).unwrap();
        let fields = Fields {
            time: Some(time),
            offset: Some(Offset::from_seconds(5 * 3600 + 1800).unwrap()),
            ..Fields::default()
        };
        let f = |pattern: &str| format(pattern, &fields, &en()).unwrap();
        assert_eq!(f("h:mm a"), "12:15 AM");
        assert_eq!(f("k:mm"), "24:15");
        assert_eq!(f("ss.S"), "09.1");
        assert_eq!(f("n"), "123456789");
        assert_eq!(
            f("X|XX|XXX|xx|Z|ZZZZ|ZZZZZ|O"),
            "+0530|+0530|+05:30|+0530|+0530|GMT+05:30|+05:30|GMT+5:30"
        );
    }

    #[test]
    fn parses_with_patterns() {
        let locale = en();
        let date = |text: &str, pattern: &str| {
            parse(text, pattern, &locale)
                .ok()
                .and_then(|parsed| parsed.date(&locale).ok().flatten())
        };
        assert_eq!(date("20240307", "yyyyMMdd"), Date::new(2024, 3, 7).ok());
        assert_eq!(
            date("07-MAR-2024", "dd-MMM-yyyy"),
            Date::new(2024, 3, 7).ok()
        );
        // A day the month does not have is an error, not clamped.
        assert!(date("31.04.2024", "dd.MM.yyyy").is_none());
        assert!(date("29.02.2023", "dd.MM.yyyy").is_none());
        assert_eq!(
            parse("31.02.2024", "dd.MM.yyyy", &locale)
                .unwrap()
                .date(&locale)
                .unwrap_err(),
            "the day of month 31 is out of range (1 to 29)"
        );
        assert!(date("2024-W53-1", "YYYY-'W'ww-e").is_none());
        assert_eq!(date("01-02-99", "dd-MM-yy"), Date::new(2099, 2, 1).ok());
        assert_eq!(date("2024-065", "yyyy-DDD"), Date::new(2024, 3, 5).ok());
        assert_eq!(
            date("2024-W10-4", "YYYY-'W'ww-e"),
            Date::new(2024, 3, 6).ok()
        );
        assert!(date("02024-03-07", "yyyy-MM-dd").is_none());
        assert!(date("Mar 7 2024", "MMMM d yyyy").is_none());
        assert!(matches!(
            parse("2024-03-07 extra", "yyyy-MM-dd", &locale),
            Err(ParseError::Unparsed(10))
        ));
        let parsed = parse(
            "Mar 7, 2024 10:20 PM -0500",
            "MMM d, yyyy hh:mm a Z",
            &locale,
        )
        .unwrap();
        assert_eq!(parsed.time().unwrap(), LocalTime::new(22, 20, 0, 0).ok());
        assert_eq!(parsed.offset.unwrap().seconds(), -5 * 3600);
        assert!(parse("2024-03-07T10:20:30Z", "yyyy-MM-dd'T'HH:mm:ssZ", &locale).is_err());
    }

    #[test]
    fn hours_out_of_range_are_errors() {
        let locale = en();
        let time = |text: &str, pattern: &str| parse(text, pattern, &locale).unwrap().time();
        assert_eq!(
            time("24:30", "HH:mm").unwrap_err(),
            "the hour of the day 24 is out of range (0 to 23)"
        );
        assert!(time("23:60", "HH:mm").is_err());
        assert!(time("13:00 PM", "hh:mm a").is_err());
        // `k` counts 1 to 24, and 24 is midnight.
        assert_eq!(
            time("24:30", "kk:mm").unwrap(),
            LocalTime::new(0, 30, 0, 0).ok()
        );
        assert!(time("00:30", "kk:mm").is_err());
    }

    #[test]
    fn fields_that_disagree_are_errors() {
        let locale = en();
        let date = |text: &str, pattern: &str| parse(text, pattern, &locale).unwrap().date(&locale);
        let time = |text: &str, pattern: &str| parse(text, pattern, &locale).unwrap().time();
        // `DD` is the day of the year: 15 is not in March.
        assert_eq!(
            date("2024-03-15", "yyyy-MM-DD").unwrap_err(),
            "the month 3 does not match the date 2024-01-15"
        );
        assert_eq!(
            date("2024-03-05 12", "yyyy-MM-dd MM").unwrap_err(),
            "the text gives two values for the month: 3 and 12"
        );
        assert!(date("2024-03-05 066", "yyyy-MM-dd DDD").is_err());
        assert_eq!(
            date("2024-03-05 065", "yyyy-MM-dd DDD").unwrap(),
            Date::new(2024, 3, 5).ok()
        );
        assert!(date("2024-03-15 Q4", "yyyy-MM-dd 'Q'Q").is_err());
        assert_eq!(
            date("2024-03-15 Q1", "yyyy-MM-dd 'Q'Q").unwrap(),
            Date::new(2024, 3, 15).ok()
        );
        assert!(date("2024-03-15 3rd quarter", "yyyy-MM-dd QQQQ").is_err());
        assert!(date("2024-03-05 2025", "yyyy-MM-dd uuuu").is_err());
        assert!(date("2024-03-06 W09", "yyyy-MM-dd 'W'ww").is_err());
        assert_eq!(
            date("2024-03-06 W10", "yyyy-MM-dd 'W'ww").unwrap(),
            Date::new(2024, 3, 6).ok()
        );
        assert_eq!(
            time("10:00 PM", "HH:mm a").unwrap_err(),
            "the hour fields of the text do not agree"
        );
        assert!(time("13:00 AM", "HH:mm a").is_err());
        assert_eq!(
            time("22:00 PM", "HH:mm a").unwrap(),
            LocalTime::new(22, 0, 0, 0).ok()
        );
        assert!(time("22:00 11", "HH:mm h").is_err());
        assert_eq!(
            time("22:00 10", "HH:mm h").unwrap(),
            LocalTime::new(22, 0, 0, 0).ok()
        );
        assert!(time("10:00:00 36000001", "HH:mm:ss A").is_err());
    }
}
