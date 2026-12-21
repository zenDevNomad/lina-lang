//! Format patterns:
//! decimal patterns for numbers (`#,##0.00`, `0.##E0`,
//! `#,##0.00;(#,##0.00)`) and date-time patterns for dates and
//! times (`dd.MM.yyyy HH:mm`).
//!
//! Date and time patterns live in [`lina_value::temporal::format`], so the
//! format writers can re-render parsed dates with their format; this module
//! adds the number patterns and the glue to `as` options. Locale data comes
//! from [`lina_value::temporal::locale`].

// Allowed: a cursor over the characters of a date or number pattern, compared
// with the pattern's length before each use.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::str::FromStr;
use std::sync::OnceLock;

use lina_value::temporal::locale::{Locale, NumberSymbols};
use lina_value::temporal::{self, format::DatePattern};
use lina_value::{BigDecimal, Number, RoundingMode, Type, Value};

use crate::coerce::FormatOptions;
use crate::error::{Result, RuntimeError};

/// A literal mask may be used for numbers and dates by the same
/// expression. Compile only the form actually requested by each value.
#[derive(Debug)]
pub(crate) struct Compiled {
    locale: Locale,
    decimal: OnceLock<Result<DecimalPattern, String>>,
    date: OnceLock<Result<DatePattern, String>>,
}

impl Compiled {
    pub fn new(locale: Option<&str>) -> Option<Self> {
        Some(Self {
            locale: Locale::from_tag(locale).ok()?,
            decimal: OnceLock::new(),
            date: OnceLock::new(),
        })
    }

    fn date(&self, pattern: &str) -> Result<&DatePattern, String> {
        self.date
            .get_or_init(|| DatePattern::new(pattern))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn decimal(&self, pattern: &str) -> Result<&DecimalPattern, String> {
        self.decimal
            .get_or_init(|| compile_decimal(pattern, &self.locale))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// Formats a value with `options.format`; `None` when there is no pattern
/// or the value has no pattern-based form (a String keeps its text).
pub fn format_value(value: &Value, options: &FormatOptions) -> Result<Option<String>> {
    format_prepared(value, options, None)
}

pub(crate) fn format_prepared(
    value: &Value,
    options: &FormatOptions,
    prepared: Option<&Compiled>,
) -> Result<Option<String>> {
    let Some(pattern) = options.format.as_deref() else {
        return Ok(None);
    };
    let locale = options.locale.as_deref();
    let failed = |cause: String| format_failure(value, pattern, &cause);
    match value.plain() {
        Value::Number(number) => {
            let mode = rounding_mode(options.mode.as_deref())?;
            match prepared {
                Some(mask) => mask
                    .decimal(pattern)
                    .and_then(|parsed| format_decimal(number, parsed, mode, &mask.locale)),
                None => format_number_in(number, pattern, mode, locale),
            }
            .map(Some)
            .map_err(failed)
        }
        other => {
            let Some(fields) = temporal::pattern_fields(other) else {
                return Ok(None);
            };
            match prepared {
                Some(mask) => mask
                    .date(pattern)
                    .and_then(|date| date.format(&fields, &mask.locale)),
                None => Locale::from_tag(locale)
                    .and_then(|locale| temporal::format::format(pattern, &fields, &locale)),
            }
            .map(Some)
            .map_err(failed)
        }
    }
}

/// The error for a value a pattern cannot format, with the reason.
pub fn format_failure(value: &Value, pattern: &str, cause: &str) -> RuntimeError {
    RuntimeError::coercion(format!(
        "cannot format {} with the pattern `{pattern}`: {cause}",
        crate::message::described(value)
    ))
}

/// A rounding mode by name; `HALF_UP` when absent.
pub fn rounding_mode(name: Option<&str>) -> Result<RoundingMode> {
    let Some(name) = name else {
        return Ok(RoundingMode::HalfUp);
    };
    Ok(match name {
        "UP" => RoundingMode::Up,
        "DOWN" => RoundingMode::Down,
        "CEILING" => RoundingMode::Ceiling,
        "FLOOR" => RoundingMode::Floor,
        "HALF_UP" => RoundingMode::HalfUp,
        "HALF_DOWN" => RoundingMode::HalfDown,
        "HALF_EVEN" => RoundingMode::HalfEven,
        other => {
            return Err(crate::message::invalid_argument(format!(
                "`{other}` is not a rounding mode"
            ))
            .with_help(
                "the rounding modes are \"UP\", \"DOWN\", \"CEILING\", \"FLOOR\", \"HALF_UP\", \"HALF_DOWN\" and \"HALF_EVEN\"",
            ));
        }
    })
}

/// A compiled decimal pattern (`#,##0.00`).
#[derive(Debug)]
struct DecimalPattern {
    positive_prefix: String,
    positive_suffix: String,
    negative_prefix: String,
    negative_suffix: String,
    /// Power of ten the value is scaled by: 2 for `%`, 3 for `‰`.
    scale_exponent: i64,
    grouping: Option<usize>,
    min_integer: usize,
    max_integer: usize,
    min_fraction: usize,
    max_fraction: usize,
    /// Minimum exponent digits of a scientific pattern.
    exponent_digits: Option<usize>,
    decimal_always_shown: bool,
    currency: bool,
}

/// The prefix, body and suffix of one subpattern, with quotes resolved
/// and special characters expanded.
struct Subpattern {
    prefix: String,
    body: String,
    suffix: String,
    scale_exponent: i64,
    currency: bool,
}

fn split_subpattern(pattern: &str, locale: &Locale) -> Result<Subpattern, String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut prefix = String::new();
    let mut body = String::new();
    let mut suffix = String::new();
    let mut scale_exponent = 0;
    let mut currency = false;
    // 0: prefix, 1: body, 2: suffix.
    let mut phase = 0;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let in_body = matches!(ch, '0' | '#' | ',' | '.')
            || (phase == 1 && ch == 'E' && chars.get(index + 1) == Some(&'0'));
        if in_body && phase < 2 {
            phase = 1;
            body.push(ch);
            if ch == 'E' {
                index += 1;
                while chars.get(index) == Some(&'0') {
                    body.push('0');
                    index += 1;
                }
                continue;
            }
            index += 1;
            continue;
        }
        if phase == 1 {
            phase = 2;
        }
        let target = if phase == 0 { &mut prefix } else { &mut suffix };
        match ch {
            '\'' => {
                if chars.get(index + 1) == Some(&'\'') {
                    target.push('\'');
                    index += 2;
                    continue;
                }
                index += 1;
                loop {
                    match chars.get(index) {
                        None => {
                            return Err("the number pattern has an unclosed quote".to_owned());
                        }
                        Some('\'') if chars.get(index + 1) == Some(&'\'') => {
                            target.push('\'');
                            index += 2;
                        }
                        Some('\'') => {
                            index += 1;
                            break;
                        }
                        Some(other) => {
                            target.push(*other);
                            index += 1;
                        }
                    }
                }
                continue;
            }
            '%' => {
                scale_exponent = 2;
                target.push('%');
            }
            '\u{2030}' => {
                scale_exponent = 3;
                target.push('\u{2030}');
            }
            '\u{a4}' => {
                currency = true;
                let (symbol, code) = locale.currency();
                if chars.get(index + 1) == Some(&'\u{a4}') {
                    target.push_str(code);
                    index += 1;
                } else {
                    target.push_str(symbol);
                }
            }
            other => target.push(other),
        }
        index += 1;
    }
    Ok(Subpattern {
        prefix,
        body,
        suffix,
        scale_exponent,
        currency,
    })
}

/// Why a number pattern is rejected, reported as the cause of a failed
/// coercion (`Malformed pattern "0,"`). Only the positive subpattern is
/// checked; the negative one is read leniently.
pub(crate) fn decimal_pattern_error(pattern: &str) -> Option<String> {
    let chars: Vec<char> = pattern.chars().collect();
    let in_pattern = |message: &str| Some(format!("the number pattern {message}"));
    let mut phase = 0;
    let mut quoted = false;
    let mut percent = false;
    let mut exponent = false;
    let (mut left, mut zeros, mut right) = (0i64, 0i64, 0i64);
    let mut decimal: i64 = -1;
    let mut grouping: i64 = -1;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if phase != 1 {
            if quoted {
                if ch == '\'' {
                    if chars.get(index + 1) == Some(&'\'') {
                        index += 1;
                    } else {
                        quoted = false;
                    }
                }
                index += 1;
                continue;
            }
            match ch {
                '#' | '0' | ',' | '.' => {
                    phase = 1;
                    continue;
                }
                '\'' => {
                    if chars.get(index + 1) == Some(&'\'') {
                        index += 1;
                    } else {
                        quoted = true;
                    }
                }
                ';' if phase == 0 => return in_pattern("has a `;` before any digit"),
                ';' => break,
                '%' | '\u{2030}' => {
                    if percent {
                        return in_pattern("has more than one `%` or `‰`");
                    }
                    percent = true;
                }
                _ => {}
            }
            index += 1;
            continue;
        }
        match ch {
            '#' => {
                if zeros > 0 {
                    right += 1;
                } else {
                    left += 1;
                }
                if grouping >= 0 && decimal < 0 {
                    grouping += 1;
                }
            }
            '0' => {
                if right > 0 {
                    return in_pattern("has a `0` after a `#` in the fraction");
                }
                zeros += 1;
                if grouping >= 0 && decimal < 0 {
                    grouping += 1;
                }
            }
            ',' => grouping = 0,
            '.' => {
                if decimal >= 0 {
                    return in_pattern("has more than one `.`");
                }
                decimal = left + zeros + right;
            }
            'E' => {
                if exponent {
                    return in_pattern("has more than one `E`");
                }
                exponent = true;
                index += 1;
                let mut digits = 0;
                while chars.get(index) == Some(&'0') {
                    digits += 1;
                    index += 1;
                }
                if left + zeros < 1 || digits < 1 {
                    return Some(
                        "the number pattern has an exponent `E` without digits before and after it"
                            .to_owned(),
                    );
                }
                phase = 2;
                continue;
            }
            _ => {
                phase = 2;
                continue;
            }
        }
        index += 1;
    }
    // `###.###` counts as `##0.###`.
    if zeros == 0 && left > 0 && decimal >= 0 {
        let n = decimal.max(1);
        right = left - n;
        left = n - 1;
        zeros = 1;
    }
    let malformed = (decimal < 0 && right > 0)
        || (decimal >= 0 && (decimal < left || decimal > left + zeros))
        || grouping == 0
        || quoted;
    malformed.then(|| "it is not a valid number pattern".to_owned())
}

fn compile_decimal(pattern: &str, locale: &Locale) -> Result<DecimalPattern, String> {
    if let Some(error) = decimal_pattern_error(pattern) {
        return Err(error);
    }
    let (positive, negative) = split_unquoted(pattern);
    let positive = split_subpattern(positive, locale)?;
    let negative = negative
        .map(|negative| split_subpattern(negative, locale))
        .transpose()?;
    let (mantissa, exponent_digits) = match positive.body.split_once('E') {
        Some((mantissa, exponent)) => (mantissa, Some(exponent.len().max(1))),
        None => (positive.body.as_str(), None),
    };
    if mantissa.matches('.').count() > 1 {
        return Err("the number pattern has more than one `.`".to_owned());
    }
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let grouping = integer
        .rfind(',')
        .map(|position| integer.len() - position - 1)
        .filter(|size| *size > 0);
    let mut min_integer = integer.bytes().filter(|ch| *ch == b'0').count();
    let max_integer = integer.bytes().filter(|ch| *ch != b',').count();
    // `#.##` behaves as `0.##`: one integer digit is always shown.
    if min_integer == 0 && max_integer > 0 && mantissa.contains('.') {
        min_integer = 1;
    }
    let (negative_prefix, negative_suffix) = match negative {
        Some(negative) => (negative.prefix, negative.suffix),
        None => (format!("-{}", positive.prefix), positive.suffix.clone()),
    };
    Ok(DecimalPattern {
        positive_prefix: positive.prefix,
        positive_suffix: positive.suffix,
        negative_prefix,
        negative_suffix,
        scale_exponent: positive.scale_exponent,
        grouping,
        min_integer,
        max_integer,
        min_fraction: fraction.chars().filter(|ch| *ch == '0').count(),
        max_fraction: fraction
            .chars()
            .filter(|ch| matches!(ch, '0' | '#'))
            .count(),
        exponent_digits,
        decimal_always_shown: mantissa.ends_with('.'),
        currency: positive.currency,
    })
}

/// Splits at the first `;` outside quotes.
fn split_unquoted(pattern: &str) -> (&str, Option<&str>) {
    let mut quoted = false;
    for (index, ch) in pattern.char_indices() {
        match ch {
            '\'' => quoted = !quoted,
            ';' if !quoted => return (&pattern[..index], Some(&pattern[index + 1..])),
            _ => {}
        }
    }
    (pattern, None)
}

fn symbols(pattern: &DecimalPattern, locale: &Locale) -> (char, char) {
    let NumberSymbols {
        grouping,
        decimal,
        monetary_decimal,
    } = locale.number_symbols();
    (
        grouping,
        if pattern.currency {
            monetary_decimal
        } else {
            decimal
        },
    )
}

/// Formats a number with a decimal pattern in the default locale.
pub fn format_number(number: &Number, pattern: &str, mode: RoundingMode) -> Result<String> {
    format_number_in(number, pattern, mode, None)
        .map_err(|cause| format_failure(&Value::Number(number.clone()), pattern, &cause))
}

/// Formats a number with a decimal pattern and a locale tag.
pub fn format_number_in(
    number: &Number,
    pattern: &str,
    mode: RoundingMode,
    locale: Option<&str>,
) -> std::result::Result<String, String> {
    let locale = Locale::from_tag(locale)?;
    let parsed = compile_decimal(pattern, &locale)?;
    format_decimal(number, &parsed, mode, &locale)
}

fn format_decimal(
    number: &Number,
    parsed: &DecimalPattern,
    mode: RoundingMode,
    locale: &Locale,
) -> Result<String, String> {
    let (grouping_symbol, decimal_symbol) = symbols(parsed, locale);
    // Guard absurd values: plain printing of 1E+100000000 is not useful.
    if number.scale().unsigned_abs() > 1_000_000 {
        return Err("the number is too large to format with a pattern".to_owned());
    }
    let negative = number.is_negative();
    let magnitude = if parsed.scale_exponent == 0 {
        number.abs()
    } else {
        let (digits, scale) = number.to_decimal().as_bigint_and_exponent();
        Number::from_decimal(BigDecimal::new(digits, scale - parsed.scale_exponent).abs())
    };
    // The digits are rounded as a magnitude, so directed modes flip sides.
    let mode = match (negative, mode) {
        (true, RoundingMode::Ceiling) => RoundingMode::Floor,
        (true, RoundingMode::Floor) => RoundingMode::Ceiling,
        _ => mode,
    };
    let body = match parsed.exponent_digits {
        Some(exponent_digits) => scientific(
            &magnitude.to_decimal(),
            parsed,
            exponent_digits,
            mode,
            decimal_symbol,
        ),
        None => plain(&magnitude, parsed, mode, grouping_symbol, decimal_symbol),
    };
    // A negative value the pattern rounds to zero prints no sign, as `-0`
    // and `formatNumber` print none.
    let shows_sign = negative && body.bytes().any(|byte| matches!(byte, b'1'..=b'9'));
    let (prefix, suffix) = if shows_sign {
        (&parsed.negative_prefix, &parsed.negative_suffix)
    } else {
        (&parsed.positive_prefix, &parsed.positive_suffix)
    };
    if prefix.is_empty() && suffix.is_empty() {
        return Ok(body);
    }
    Ok(format!("{prefix}{body}{suffix}"))
}

fn plain(
    magnitude: &Number,
    pattern: &DecimalPattern,
    mode: RoundingMode,
    grouping_symbol: char,
    decimal_symbol: char,
) -> String {
    // Extra optional places need no rounding or expansion of the
    // coefficient. Pad only the places actually required by the mask.
    let scale = pattern.max_fraction as i64;
    let text = if magnitude.scale() > scale {
        magnitude.round_to_scale(scale, mode).to_plain_string()
    } else {
        magnitude.to_plain_string()
    };
    let (integer, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let fraction = fraction.trim_end_matches('0');
    let fraction_len = fraction.len().max(pattern.min_fraction);
    let integer = if integer == "0" && pattern.min_integer == 0 {
        ""
    } else {
        integer
    };
    let integer_len = integer.len().max(pattern.min_integer);
    let mut out = String::with_capacity(integer_len + fraction_len + 4);
    if let Some(size) = pattern.grouping {
        let padding = std::iter::repeat_n(b'0', integer_len - integer.len());
        for (index, digit) in padding.chain(integer.bytes()).enumerate() {
            if index > 0 && (integer_len - index).is_multiple_of(size) {
                out.push(grouping_symbol);
            }
            out.push(char::from(digit));
        }
    } else {
        out.extend(std::iter::repeat_n('0', integer_len - integer.len()));
        out.push_str(integer);
    }
    if integer_len == 0 && fraction_len == 0 {
        out.push('0');
    }
    if fraction_len > 0 || pattern.decimal_always_shown {
        out.push(decimal_symbol);
        out.push_str(fraction);
        out.extend(std::iter::repeat_n('0', fraction_len - fraction.len()));
    }
    out
}

fn scientific(
    magnitude: &BigDecimal,
    pattern: &DecimalPattern,
    exponent_digits: usize,
    mode: RoundingMode,
    decimal_symbol: char,
) -> String {
    let engineering = pattern.max_integer > pattern.min_integer && pattern.max_integer > 1;
    let zero = Number::from_decimal(magnitude.clone()).is_zero();
    let (mut exponent, integer_digits, significant) = if zero {
        (
            0i64,
            pattern.min_integer.max(1),
            pattern.min_integer.max(1) + pattern.max_fraction,
        )
    } else {
        let (digits, scale) = magnitude.as_bigint_and_exponent();
        let adjusted = digits.to_string().len() as i64 - 1 - scale;
        if engineering {
            let group = pattern.max_integer as i64;
            let exponent = adjusted.div_euclid(group) * group;
            (
                exponent,
                (adjusted - exponent + 1) as usize,
                pattern.max_integer + pattern.max_fraction,
            )
        } else {
            let integer_digits = pattern.min_integer.max(1);
            (
                adjusted - (integer_digits as i64 - 1),
                integer_digits,
                integer_digits + pattern.max_fraction,
            )
        }
    };
    let mut fraction_digits = significant.saturating_sub(integer_digits);
    let shift = |exponent: i64| {
        let (digits, scale) = magnitude.as_bigint_and_exponent();
        BigDecimal::new(digits, scale + exponent)
    };
    let mut mantissa = shift(exponent).with_scale_round(fraction_digits as i64, mode);
    // Rounding up can add an integer digit (9.99 → 10.0).
    if !zero {
        let limit = BigDecimal::from_str(&format!("1E{integer_digits}")).unwrap_or_default();
        if mantissa >= limit {
            if engineering && integer_digits as i64 >= pattern.max_integer as i64 {
                exponent += pattern.max_integer as i64;
                fraction_digits = significant.saturating_sub(1);
            } else if !engineering {
                exponent += 1;
            } else {
                fraction_digits = fraction_digits.saturating_sub(1);
            }
            mantissa = shift(exponent).with_scale_round(fraction_digits as i64, mode);
        }
    }
    let text = Number::from_decimal(mantissa).to_plain_string();
    let (integer, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut fraction = fraction.to_owned();
    while fraction.len() > pattern.min_fraction && fraction.ends_with('0') {
        fraction.pop();
    }
    while fraction.len() < pattern.min_fraction {
        fraction.push('0');
    }
    let mut out = format!("{integer:0>width$}", width = pattern.min_integer);
    if !fraction.is_empty() || pattern.decimal_always_shown {
        out.push(decimal_symbol);
        out.push_str(&fraction);
    }
    out.push('E');
    if exponent < 0 {
        out.push('-');
    }
    out.push_str(&format!(
        "{:0width$}",
        exponent.unsigned_abs(),
        width = exponent_digits
    ));
    out
}

/// Parses a number written in a decimal pattern. The whole text
/// must fit: the prefix, the digits, and the suffix. The integer digits
/// are either not grouped or grouped as the pattern groups them (a plain
/// space standing for a no-break space separator), so `"12,50"` does not
/// fit `#,##0.00`. `"12abc"` and `"1.5.5"` give `None` rather than the
/// part that fits.
pub fn parse_number(text: &str, options: &FormatOptions) -> Option<Number> {
    parse_number_prepared(text, options, None)
}

pub(crate) fn parse_number_prepared(
    text: &str,
    options: &FormatOptions,
    prepared: Option<&Compiled>,
) -> Option<Number> {
    let pattern = options.format.as_deref()?;
    match prepared {
        Some(mask) => parse_decimal(text, mask.decimal(pattern).ok()?, &mask.locale),
        None => parse_number_in(text, pattern, options.locale.as_deref()),
    }
}

/// Checks a number pattern without using it; an error names what is
/// wrong.
pub fn check_number_pattern(
    pattern: &str,
    locale: Option<&str>,
) -> std::result::Result<(), String> {
    compile_decimal(pattern, &Locale::from_tag(locale)?).map(|_| ())
}

/// Checks a locale tag of an option or argument: one Lina has no data for,
/// or that is not well-formed, fails rather than format with other data.
pub fn check_locale(locale: Option<&str>) -> Result<()> {
    Locale::from_tag(locale)
        .map(|_| ())
        .map_err(crate::message::invalid_argument)
}

/// [`parse_number`] with an explicit pattern and locale tag. A locale
/// without data fits no text; [`check_locale`] says why.
pub fn parse_number_in(text: &str, pattern: &str, locale: Option<&str>) -> Option<Number> {
    let locale = Locale::from_tag(locale).ok()?;
    let parsed = compile_decimal(pattern, &locale).ok()?;
    parse_decimal(text, &parsed, &locale)
}

fn parse_decimal(text: &str, parsed: &DecimalPattern, locale: &Locale) -> Option<Number> {
    let (grouping_symbol, decimal_symbol) = symbols(parsed, locale);
    // A minus sign or other marker can be a suffix. Strip both ends
    // before scanning the number, including any quoted digits. Where
    // both pairs match, prefer the more specific pair.
    let body = |prefix: &str, suffix: &str| text.strip_prefix(prefix)?.strip_suffix(suffix);
    let positive = body(&parsed.positive_prefix, &parsed.positive_suffix);
    let negative = body(&parsed.negative_prefix, &parsed.negative_suffix);
    let (number, is_negative) = match (positive, negative) {
        (Some(p), Some(n)) if n.len() < p.len() => (n, true),
        (Some(p), _) => (p, false),
        (None, Some(n)) => (n, true),
        (None, None) => return None,
    };
    let (mantissa, exponent) = match number.split_once('E') {
        Some((mantissa, exponent)) => {
            let digits = exponent.strip_prefix('-').unwrap_or(exponent);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            (mantissa, Some(exponent))
        }
        None => (number, None),
    };
    let mut digits = String::with_capacity(number.len());
    let mut integer = 0usize;
    let mut fraction = 0usize;
    let mut decimal = false;
    let mut grouped = false;
    let mut group = 0;
    for ch in mantissa.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            if decimal {
                fraction += 1;
            } else {
                integer += 1;
                group += 1;
            }
        } else if ch == decimal_symbol && !decimal {
            decimal = true;
            digits.push('.');
        } else if !decimal
            && (ch == grouping_symbol
                || (ch == ' ' && matches!(grouping_symbol, '\u{a0}' | '\u{202f}')))
        {
            let size = parsed.grouping?;
            // Only the first group may contain fewer digits.
            if group == 0 || group > size || (grouped && group != size) {
                return None;
            }
            grouped = true;
            group = 0;
        } else {
            return None;
        }
    }
    if integer + fraction == 0 || (grouped && Some(group) != parsed.grouping) {
        return None;
    }
    // A decimal mask explicitly requests a range of fraction widths.
    // Engineering notation can use spare integer places for the fraction.
    if parsed.max_fraction > 0 {
        let spare = if parsed.exponent_digits.is_some() && parsed.max_integer > parsed.min_integer {
            parsed.max_integer.saturating_sub(integer)
        } else {
            0
        };
        if !(parsed.min_fraction..=parsed.max_fraction + spare).contains(&fraction) {
            return None;
        }
    }
    if decimal && fraction == 0 {
        digits.pop();
    }
    if let Some(exponent) = exponent {
        digits.push('E');
        digits.push_str(exponent);
    }
    let number = Number::parse(&digits)?;
    if number.scale().unsigned_abs() > 1_000_000 {
        return None;
    }
    let signed = if is_negative { number.neg() } else { number };
    if parsed.scale_exponent == 0 {
        return Some(signed);
    }
    let (digits, scale) = signed.to_decimal().as_bigint_and_exponent();
    Some(Number::from_decimal(BigDecimal::new(
        digits,
        scale + parsed.scale_exponent,
    )))
}

/// Parses text in a date pattern into the requested temporal type, with
/// the options' locale. `Err` says why the text does not match.
pub fn parse_temporal_with(
    text: &str,
    ty: &Type,
    options: &FormatOptions,
) -> std::result::Result<Value, String> {
    parse_date_prepared(text, ty, options, None)
}

pub(crate) fn parse_date_prepared(
    text: &str,
    ty: &Type,
    options: &FormatOptions,
    prepared: Option<&Compiled>,
) -> Result<Value, String> {
    let pattern = options.format.as_deref().unwrap_or_default();
    match prepared {
        Some(mask) => mask.date(pattern)?.parse_value(text, ty, &mask.locale),
        None => temporal::parse_with_pattern(text, ty, pattern, options.locale.as_deref()),
    }
}

/// Parses text in a date pattern into the requested temporal type.
pub fn parse_temporal(text: &str, ty: &Type, options: &FormatOptions) -> Option<Value> {
    options.format.as_deref()?;
    parse_temporal_with(text, ty, options).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Number {
        Number::parse(text).unwrap()
    }

    fn f(value: &str, pattern: &str) -> String {
        format_number_in(&n(value), pattern, RoundingMode::HalfUp, None).unwrap()
    }

    fn fl(value: &str, pattern: &str, locale: &str) -> String {
        format_number_in(&n(value), pattern, RoundingMode::HalfUp, Some(locale)).unwrap()
    }

    #[test]
    fn decimal_patterns() {
        assert_eq!(f("10", "#.00"), "10.00");
        assert_eq!(f("1.005", "#.00"), "1.01");
        assert_eq!(f("1234567.891", "#,##0.00"), "1,234,567.89");
        assert_eq!(f("0.5", "#"), "1");
        assert_eq!(f("7", "000"), "007");
        assert_eq!(f("0.25", "#%"), "25%");
        assert_eq!(f("-3.5", "0.0"), "-3.5");
        // A negative value rounded to zero prints no sign.
        assert_eq!(f("-0.001", "0.00"), "0.00");
        assert_eq!(f("-0.001", "#.##"), "0");
        assert_eq!(f("-0.004", "#,##0.00;(#,##0.00)"), "0.00");
        assert_eq!(f("-0.005", "0.00"), "-0.01");
        assert_eq!(f("0.5", "#.##"), "0.5");
        assert_eq!(f("0.5", ".00"), ".50");
        assert_eq!(f("-1234.5", "#,##0.00;(#,##0.00)"), "(1,234.50)");
        assert_eq!(f("-12", "#;#-"), "12-");
        assert_eq!(f("0.256", "0\u{2030}"), "256\u{2030}");
        assert_eq!(f("12", "it''s #"), "it's 12");
        assert_eq!(f("12", "'#'#"), "#12");
        assert_eq!(f("9.5", "'EUR' 0.00"), "EUR 9.50");
        assert_eq!(
            f("0.1", "0.0000000000000000000000001"),
            "0.1000000000000000000000001"
        );
        assert_eq!(f("123456789", "#,##,###"), "123,456,789");
        let mode = |value: &str, mode| format_number_in(&n(value), "0", mode, None).unwrap();
        assert_eq!(mode("-2.5", RoundingMode::Ceiling), "-2");
        assert_eq!(mode("-1.1", RoundingMode::Floor), "-2");
    }

    #[test]
    fn scientific_patterns() {
        assert_eq!(f("12345", "0.##E0"), "1.23E4");
        assert_eq!(f("0.00012345", "0.##E0"), "1.23E-4");
        assert_eq!(f("12345", "00.###E0"), "12.345E3");
        assert_eq!(f("12345", "##0.##E0"), "12.345E3");
        assert_eq!(f("12345", "0E00"), "1E04");
        assert_eq!(f("-12345", "0.0E0"), "-1.2E4");
        assert_eq!(f("99999", "0.0E0"), "1.0E5");
    }

    #[test]
    fn localized_numbers() {
        assert_eq!(fl("1234567.891", "#,##0.00", "de"), "1.234.567,89");
        assert_eq!(fl("1234.5", "#,##0.00", "fr"), "1\u{202f}234,50");
        assert_eq!(fl("1234.5", "#,##0.00", "de-CH"), "1\u{2019}234.50");
        assert_eq!(fl("1234.5", "\u{a4}#,##0.00", "en-US"), "$1,234.50");
        assert_eq!(
            fl("1234.5", "#,##0.00 \u{a4}", "de-DE"),
            "1.234,50 \u{20ac}"
        );
        assert_eq!(
            fl("1234.5", "\u{a4}\u{a4} #,##0.00", "de-DE"),
            "EUR 1.234,50"
        );
    }

    #[test]
    fn decimal_reading_respects_suffixes_and_fraction_places() {
        for (text, pattern, expected) in [
            ("12-", "#;#-", "-12"),
            ("12", "#;#-", "12"),
            ("1.25-", "0.00;0.00-", "-1.25"),
            ("26.50 CR", "0.00' DR';0.00' CR'", "-26.5"),
            ("12300", "0'00'", "123"),
            ("12.345E3", "##0.##E0", "12345"),
            ("1.2", "0.0#", "1.2"),
            ("1.23", "0.0#", "1.23"),
            ("1", "0.##", "1"),
        ] {
            assert_eq!(
                parse_number_in(text, pattern, None),
                Some(n(expected)),
                "{text} with {pattern}"
            );
        }
        for text in ["1", "1.2", "1.239", "1.239-", "2.3.4", "-1.23-", "1.23--"] {
            assert_eq!(parse_number_in(text, "0.00;0.00-", None), None, "{text}");
        }
        let mask = "#,##0.00;#,##0.00-";
        for locale in ["de", "en", "fr", "it"] {
            for number in ["1.25", "-1.25", "0", "-12000.00", "12000.47"] {
                let text = fl(number, mask, locale);
                assert_eq!(
                    parse_number_in(&text, mask, Some(locale)),
                    Some(n(number)),
                    "{text}"
                );
            }
            let over = fl("1.234", "0.000", locale);
            assert_eq!(parse_number_in(&over, mask, Some(locale)), None, "{over}");
        }
    }

    #[test]
    fn parses_the_whole_text() {
        let p = |text: &str, pattern: &str, locale: Option<&str>| {
            parse_number_in(text, pattern, locale).map(|number| number.to_canonical_string())
        };
        assert_eq!(p("1,234.50", "#,##0.00", None).as_deref(), Some("1234.5"));
        assert_eq!(
            p("(1,234.50)", "#,##0.00;(#,##0.00)", None).as_deref(),
            Some("-1234.5")
        );
        assert_eq!(p("25%", "0%", None).as_deref(), Some("0.25"));
        assert_eq!(p("25", "0%", None), None);
        assert_eq!(p("12abc", "#", None), None);
        assert_eq!(p("1.5.5", "#.#", None), None);
        assert_eq!(p("25%x", "0%", None), None);
        assert_eq!(
            p("1 234,5", "#,##0.0", Some("fr")).as_deref(),
            Some("1234.5")
        );
        assert_eq!(
            p("1.234,50", "#,##0.00", Some("de")).as_deref(),
            Some("1234.5")
        );
        // Separators must group the digits as the pattern does.
        assert_eq!(p("1234.50", "#,##0.00", None).as_deref(), Some("1234.5"));
        assert_eq!(p("1,234,567", "#,##0", None).as_deref(), Some("1234567"));
        assert_eq!(p("1234.5", "#,##0.00", Some("de")), None);
        assert_eq!(p("12,50", "#,##0.00", None), None);
        assert_eq!(p("1,2,3", "#,##0", None), None);
        assert_eq!(p("1,,5", "#,##0", None), None);
        assert_eq!(p(",123", "#,##0", None), None);
        assert_eq!(p("123,", "#,##0", None), None);
        assert_eq!(p("1234,567", "#,##0", None), None);
        assert_eq!(p("1,2345", "#,##0", None), None);
        assert_eq!(p("12,3456", "#,####", None).as_deref(), Some("123456"));
        assert_eq!(p("1,234", "#", None), None);
        assert_eq!(p("1E3", "0.##E0", None).as_deref(), Some("1E+3"));
        assert_eq!(p("-5", "0;(0)", None), None);
        assert_eq!(p("+12", "#", None), None);
        assert_eq!(p("", "#", None), None);
        assert_eq!(
            p("12345678901234567890.123", "#", None).as_deref(),
            Some("12345678901234567890.123")
        );
    }
}
