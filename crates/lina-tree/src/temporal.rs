//! Temporal literals, `|2024-01-15|`, `|10:30:00Z|`, `|P1D|`, `|+02:00|`:
//! which texts between the bars Lina accepts.

/// Checks the text of a temporal literal against the accepted forms:
/// dates, times, date-times, zone offsets and periods, with valid field
/// values (`|2021-02-29|` and `|24:00|` are rejected).
pub fn check_temporal(text: &str) -> Result<(), String> {
    let b = text.as_bytes();
    let Some(&first) = b.first() else {
        return Err("empty temporal literal `||`".into());
    };
    let ok = match first {
        b'P' => period(&b[1..]),
        b'-' if b.get(1) == Some(&b'P') => period(&b[2..]),
        b'Z' | b'+' | b'-' => zone(b) == Some(b.len()),
        b'0'..=b'9' if b.get(2) == Some(&b':') => time(b) == Some(b.len()),
        b'0'..=b'9' => date_time(b),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("invalid temporal literal `|{text}|`"))
    }
}

fn digits(b: &[u8], at: usize, count: usize) -> bool {
    b.len() >= at + count && b[at..at + count].iter().all(u8::is_ascii_digit)
}

fn number(b: &[u8], at: usize, count: usize) -> u32 {
    b[at..at + count]
        .iter()
        .fold(0, |acc, d| acc * 10 + u32::from(d - b'0'))
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn date_time(b: &[u8]) -> bool {
    let shape = digits(b, 0, 4)
        && b.get(4) == Some(&b'-')
        && digits(b, 5, 2)
        && b.get(7) == Some(&b'-')
        && digits(b, 8, 2);
    if !shape {
        return false;
    }
    let (year, month, day) = (number(b, 0, 4), number(b, 5, 2), number(b, 8, 2));
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return false;
    }
    let rest = &b[10..];
    match rest.first() {
        None => true,
        Some(b'T') => time(&rest[1..]) == Some(rest.len() - 1),
        Some(_) => zone(rest) == Some(rest.len()),
    }
}

/// `HH:mm[:ss[.fff]][zone]`; returns the number of bytes read.
fn time(b: &[u8]) -> Option<usize> {
    if !(digits(b, 0, 2) && b.get(2) == Some(&b':') && digits(b, 3, 2)) {
        return None;
    }
    if number(b, 0, 2) > 23 || number(b, 3, 2) > 59 {
        return None;
    }
    let mut at = 5;
    if b.get(at) == Some(&b':') {
        if !digits(b, at + 1, 2) || number(b, at + 1, 2) > 59 {
            return None;
        }
        at += 3;
        if b.get(at) == Some(&b'.') {
            at += 1;
            let frac = at;
            while b.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            if at == frac {
                return None;
            }
        }
    }
    if at < b.len() {
        at += zone(&b[at..])?;
    }
    Some(at)
}

/// `Z` or `±HH:mm` up to `±18:00`; returns the number of bytes read.
fn zone(b: &[u8]) -> Option<usize> {
    match b.first()? {
        b'Z' => Some(1),
        b'+' | b'-' if digits(b, 1, 2) && b.get(3) == Some(&b':') && digits(b, 4, 2) => {
            let (hours, minutes) = (number(b, 1, 2), number(b, 4, 2));
            (minutes <= 59 && hours * 60 + minutes <= 18 * 60).then_some(6)
        }
        _ => None,
    }
}

/// The part after `P`, any ISO 8601 period or duration in designator form:
/// `[nY][nM][nW][nD][T[nH][nM][n[.n]S]]`, with at least one component.
fn period(b: &[u8]) -> bool {
    let (date_units, mut at) = period_units(b, 0, b"YMWD", false);
    if b.get(at) != Some(&b'T') {
        return !date_units.is_empty() && at == b.len();
    }
    let (time_units, end) = period_units(b, at + 1, b"HMS", true);
    at = end;
    !time_units.is_empty() && at == b.len()
}

/// Reads `n<unit>` components in the order of `units`; returns the units
/// read and where it stopped.
fn period_units(b: &[u8], mut at: usize, mut units: &[u8], fraction: bool) -> (Vec<u8>, usize) {
    let mut read = Vec::new();
    loop {
        let start = at;
        let mut end = at;
        // Each component may be negative: `|P1Y-2M|`, `|PT-45M|`.
        if b.get(end) == Some(&b'-') {
            end += 1;
        }
        let digits = end;
        while b.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == digits {
            return (read, start);
        }
        if fraction && b.get(end) == Some(&b'.') {
            end += 1;
            while b.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
            if b.get(end) != Some(&b'S') {
                return (read, start);
            }
        }
        let Some(position) = b
            .get(end)
            .and_then(|unit| units.iter().position(|u| u == unit))
        else {
            return (read, start);
        };
        read.push(units[position]);
        units = &units[position + 1..];
        at = end + 1;
    }
}
