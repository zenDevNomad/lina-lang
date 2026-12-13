//! `lina::util::Coercions`: explicit conversions between strings, numbers,
//! booleans, binaries, dates, periods, zones, regexes and URIs.
//!
//! The `*OrNull` functions take a list of formatters (`{format, locale}`);
//! the first one that parses wins and its options stay as metadata. A
//! formatter parses only text that fits its pattern as a whole.

use std::sync::Arc;

use lina_tree::Span;
use lina_value::temporal;
use lina_value::{Key, Object, Period, Str, Type, Value};

use crate::coerce::{self, FormatOptions};
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::patterns;
use crate::registry::RegistryBuilder;
use crate::stdlib::numbers::expecting;
use crate::stdlib::util::arg_at;

pub(crate) const MODULE: &str = "lina::util::Coercions";

pub(crate) fn register(r: &mut RegistryBuilder) {
    let functions: [(
        &'static str,
        usize,
        usize,
        &'static str,
        &'static str,
        crate::registry::BuiltinFn,
    ); 20] = [
        (
            "toArray",
            1,
            1,
            "toArray(text: String): Array<String>",
            "The characters of a string, one string each.",
            to_array,
        ),
        (
            "toBinary",
            2,
            2,
            "toBinary(text: String, encoding: String): Binary",
            "Encodes a string.",
            to_binary,
        ),
        (
            "toBoolean",
            1,
            1,
            "toBoolean(text: String): Boolean",
            "`true` or `false`, ignoring case.",
            to_boolean,
        ),
        (
            "toDate",
            1,
            3,
            "toDate(text: String, format: String | Null = null, locale: String | Null = null): Date",
            "Parses a Date.",
            to_date,
        ),
        (
            "toDateOrNull",
            2,
            2,
            "toDateOrNull(text: String, formatters: Array<Formatter>): Date | Null",
            "Parses a Date with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_date_or_null,
        ),
        (
            "toDateTime",
            1,
            3,
            "toDateTime(value: String | Number, formatOrUnit: String | Null = null, locale: String | Null = null): DateTime",
            "Parses a DateTime or reads an epoch number.",
            to_date_time,
        ),
        (
            "toDateTimeOrNull",
            2,
            2,
            "toDateTimeOrNull(text: String, formatters: Array<Formatter>): DateTime | Null",
            "Parses a DateTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_date_time_or_null,
        ),
        (
            "toLocalDateTime",
            1,
            3,
            "toLocalDateTime(text: String, format: String | Null = null, locale: String | Null = null): LocalDateTime",
            "Parses a LocalDateTime.",
            to_local_date_time,
        ),
        (
            "toLocalDateTimeOrNull",
            2,
            2,
            "toLocalDateTimeOrNull(text: String, formatters: Array<Formatter>): LocalDateTime | Null",
            "Parses a LocalDateTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_local_date_time_or_null,
        ),
        (
            "toLocalTime",
            1,
            3,
            "toLocalTime(text: String, format: String | Null = null, locale: String | Null = null): LocalTime",
            "Parses a LocalTime.",
            to_local_time,
        ),
        (
            "toLocalTimeOrNull",
            2,
            2,
            "toLocalTimeOrNull(text: String, formatters: Array<Formatter>): LocalTime | Null",
            "Parses a LocalTime with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_local_time_or_null,
        ),
        (
            "toNumber",
            1,
            3,
            "toNumber(value: String | Key | DateTime | Period, formatOrUnit: String | Null = null, locale: String | Null = null): Number",
            "Parses a number, or converts a DateTime (epoch seconds, rounded down) or a Period (truncated toward zero).",
            to_number,
        ),
        (
            "toNumberOrNull",
            2,
            2,
            "toNumberOrNull(text: String, formatters: Array<Formatter>): Number | Null",
            "Parses a number with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_number_or_null,
        ),
        (
            "toPeriod",
            1,
            1,
            "toPeriod(text: String): Period",
            "Parses an ISO period or duration.",
            to_period,
        ),
        (
            "toRegex",
            1,
            1,
            "toRegex(text: String): Regex",
            "Compiles a regular expression.",
            to_regex,
        ),
        (
            "toString",
            1,
            4,
            "toString(arr: Array<String>): String\ntoString(binary: Binary, encoding: String): String\ntoString(date: Date | DateTime | LocalDateTime | LocalTime | Time, format: String | Null = null, locale: String | Null = null): String\ntoString(number: Number, format: String | Null = null, locale: String | Null = null, roundMode: String | Null = null): String\ntoString(data: TimeZone | Uri | Boolean | Period | Regex | Key): String",
            "Writes a value as text, optionally with a pattern.",
            to_string,
        ),
        (
            "toTime",
            1,
            3,
            "toTime(text: String, format: String | Null = null, locale: String | Null = null): Time",
            "Parses a Time.",
            to_time,
        ),
        (
            "toTimeOrNull",
            2,
            2,
            "toTimeOrNull(text: String, formatters: Array<Formatter>): Time | Null",
            "Parses a Time with the first formatter that fits, or gives null when none does; a formatter whose pattern is not valid fails.",
            to_time_or_null,
        ),
        (
            "toTimeZone",
            1,
            1,
            "toTimeZone(value: String | DateTime | Time): TimeZone",
            "The zone that text names, a zone id or an offset; or the offset of a DateTime or Time, as `as TimeZone` gives it.",
            to_time_zone,
        ),
        (
            "toUri",
            1,
            1,
            "toUri(text: String): Uri",
            "Checks that the text is a valid URI.",
            to_uri,
        ),
    ];
    for (name, min, max, signature, doc, imp) in functions {
        r.func(MODULE, name, min, max, signature, doc, imp);
    }
    // Examples of the builtins registered in the loops above.
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toArray"#) {
        builtin.example(r#"Coercions::toArray("A1B")"#, r#"["A", "1", "B"]"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toBinary"#) {
        builtin.example(
            r#"Coercions::toBinary("Lina", "UTF-8")"#,
            r#""TGluYQ==" as Binary {base: "64", encoding: "UTF-8"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toBoolean"#) {
        builtin.example(r#"Coercions::toBoolean("TRUE")"#, r#"true"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toDate"#) {
        builtin.example(
            r#"Coercions::toDate("15.03.2024", "dd.MM.yyyy")"#,
            r#"|2024-03-15| as Date {format: "dd.MM.yyyy"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toDateOrNull"#) {
        builtin.example(r#"Coercions::toDateOrNull("15/03/2024", [{format: "yyyy-MM-dd"}, {format: "dd/MM/yyyy"}])"#, r#"|2024-03-15| as Date {format: "dd/MM/yyyy"}"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toDateTime"#) {
        builtin.example(
            r#"Coercions::toDateTime(1710495000)"#,
            r#"|2024-03-15T09:30:00Z|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toDateTimeOrNull"#) {
        builtin.example(r#"Coercions::toDateTimeOrNull("2024-03-15 09:30 +0100", [{format: "yyyy-MM-dd HH:mm Z"}])"#, r#"|2024-03-15T09:30:00+01:00| as DateTime {format: "yyyy-MM-dd HH:mm Z"}"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toLocalDateTime"#) {
        builtin.example(
            r#"Coercions::toLocalDateTime("2024-03-15 09:30", "yyyy-MM-dd HH:mm")"#,
            r#"|2024-03-15T09:30:00| as LocalDateTime {format: "yyyy-MM-dd HH:mm"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toLocalDateTimeOrNull"#) {
        builtin.example(r#"Coercions::toLocalDateTimeOrNull("15/03/2024 09:30", [{format: "dd/MM/yyyy HH:mm"}])"#, r#"|2024-03-15T09:30:00| as LocalDateTime {format: "dd/MM/yyyy HH:mm"}"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toLocalTime"#) {
        builtin.example(
            r#"Coercions::toLocalTime("09.30", "HH.mm")"#,
            r#"|09:30:00| as LocalTime {format: "HH.mm"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toLocalTimeOrNull"#) {
        builtin.example(
            r#"Coercions::toLocalTimeOrNull("0930", [{format: "HHmm"}])"#,
            r#"|09:30:00| as LocalTime {format: "HHmm"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toNumber"#) {
        builtin.example(r#"Coercions::toNumber("42.50")"#, r#"42.5"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toNumberOrNull"#) {
        builtin.example(
            r##"Coercions::toNumberOrNull("n/a", [{format: "#0.00"}])"##,
            r#"null"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toPeriod"#) {
        builtin.example(r#"Coercions::toPeriod("P1Y2M10D")"#, r#"|P1Y2M10D|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toRegex"#) {
        builtin.example(r#"Coercions::toRegex("ORD-\\d+")"#, r#"/ORD-\d+/"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toString"#) {
        builtin.example(
            r#"Coercions::toString(|2024-03-15|, "dd.MM.yyyy")"#,
            r#""15.03.2024" as String {format: "dd.MM.yyyy"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toTime"#) {
        builtin.example(
            r#"Coercions::toTime("09:30:00+01:00")"#,
            r#"|09:30:00+01:00|"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toTimeOrNull"#) {
        builtin.example(
            r#"Coercions::toTimeOrNull("0930+0100", [{format: "HHmmZ"}])"#,
            r#"|09:30:00+01:00| as Time {format: "HHmmZ"}"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toTimeZone"#) {
        builtin.example(r#"Coercions::toTimeZone("+05:30")"#, r#"|+05:30|"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Coercions"#, r#"toUri"#) {
        builtin.example(
            r#"Coercions::toUri("https://shop.example/orders/42")"#,
            r#""https://shop.example/orders/42""#,
        );
    }
}

fn unable(name: &str, args: &[Value]) -> RuntimeError {
    crate::stdlib::util::unable_to_call(name, args)
}

/// A String argument (or a Key, as its name); other values fail.
fn text(args: &[Value], index: usize) -> Result<std::borrow::Cow<'_, str>> {
    let value = args.get(index).unwrap_or(&lina_value::NULL);
    match value.plain() {
        Value::String(text) => Ok(std::borrow::Cow::Borrowed(&**text)),
        other => crate::stdlib::util::coerced_text(other)
            .map(std::borrow::Cow::Owned)
            .ok_or_else(|| expecting("String", value)),
    }
}

/// An optional String argument; null means absent.
fn optional_text(args: &[Value], index: usize) -> Result<Option<std::borrow::Cow<'_, str>>> {
    match args.get(index).map(Value::plain) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => text(args, index).map(Some),
    }
}

fn options(format: Option<&str>, locale: Option<&str>) -> FormatOptions {
    FormatOptions {
        format: format.map(str::to_owned),
        locale: locale.map(str::to_owned),
        ..FormatOptions::default()
    }
}

fn cannot(text: &str, ty: &str, reason: Option<String>) -> RuntimeError {
    let message = format!(
        "cannot convert {} to {ty}",
        crate::message::described(&Value::string(text))
    );
    let error = RuntimeError::coercion(match reason {
        Some(reason) => format!("{message}: {reason}"),
        None => message,
    });
    if ty == "Number" {
        error.with_kind_label(crate::error::kind::INVALID_NUMBER)
    } else {
        error
    }
}

/// Parses temporal text with an optional format; the result keeps the
/// format and locale as metadata.
fn parse_temporal(
    text: &str,
    ty: &Type,
    format: Option<&str>,
    locale: Option<&str>,
) -> Result<Value> {
    patterns::check_locale(locale)?;
    match format {
        Some(format) => {
            let options = options(Some(format), locale);
            temporal::parse_with_pattern(text, ty, format, locale)
                .map(|value| coerce::with_format_metadata(value, &options))
                .map_err(|reason| cannot(text, &ty.name(), Some(reason)))
        }
        None => temporal::parse_iso(text, ty).ok_or_else(|| cannot(text, &ty.name(), None)),
    }
}

fn temporal_function(args: &[Value], ty: Type) -> Result<Value> {
    parse_temporal(
        &text(args, 0)?,
        &ty,
        optional_text(args, 1)?.as_deref(),
        optional_text(args, 2)?.as_deref(),
    )
}

/// The formatters of an `*OrNull` function, as (format, locale) pairs.
/// Each one is an object whose `format` and `locale`, when present, are
/// strings; any other item is rejected rather than read as no formatter.
fn formatters(args: &[Value]) -> Result<Vec<(Option<String>, Option<String>)>> {
    let Some(list) = arg_at(args, 1).as_array() else {
        return Err(expecting("Array<Formatter>", arg_at(args, 1)));
    };
    list.iter()
        .map(|formatter| {
            let Some(object) = formatter.as_object() else {
                return Err(not_a_formatter(formatter));
            };
            crate::stdlib::util::only_known_fields(
                object,
                &["format", "locale"],
                "a formatter",
                "field",
            )?;
            let field = |name: &str| match object.get(name).map(Value::plain) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) => Ok(Some(text.to_string())),
                Some(_) => Err(not_a_formatter(formatter)),
            };
            let locale = field("locale")?;
            patterns::check_locale(locale.as_deref())?;
            Ok((field("format")?, locale))
        })
        .collect()
}

fn not_a_formatter(value: &Value) -> RuntimeError {
    crate::message::invalid_argument(format!(
        "a formatter must be an object {{format: String, locale: String}}, got {}",
        crate::message::described(value)
    ))
}

fn temporal_or_null(args: &[Value], ty: Type) -> Result<Value> {
    // Only text is read (`toDateOrNull(1, …)` fails).
    let input = match crate::stdlib::util::coerced_text(arg_at(args, 0)) {
        Some(text) => text,
        None => return Err(expecting("String", arg_at(args, 0))),
    };
    let formatters = formatters(args)?;
    // A pattern that is not valid fits no text: it fails rather than make
    // every result null.
    for (format, _) in &formatters {
        if let Some(format) = format {
            temporal::format::check(format).map_err(|reason| invalid_pattern(format, &reason))?;
        }
    }
    for (format, locale) in formatters {
        if let Ok(value) = parse_temporal(&input, &ty, format.as_deref(), locale.as_deref()) {
            return Ok(value);
        }
    }
    Ok(Value::Null)
}

fn invalid_pattern(pattern: &str, reason: &str) -> RuntimeError {
    crate::message::invalid_argument(format!("`{pattern}` is not a valid pattern: {reason}"))
}

fn to_date(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_function(args, Type::Date)
}

fn to_date_or_null(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_or_null(args, Type::Date)
}

fn to_date_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if let Value::Number(number) = first {
        let unit = optional_text(args, 1)?;
        let unit = unit.as_deref();
        let value = Value::datetime(coerce::number_to_datetime(number, unit)?);
        return Ok(match unit {
            Some(unit) => value.with_metadata(Object::from_entries(vec![(
                Key::new("unit"),
                Value::string(unit),
            )])),
            None => value,
        });
    }
    // Other values are no date-time text: `toDateTime(true)` fails.
    if !matches!(first, Value::String(_) | Value::Bool(_)) {
        return Err(expecting("String", first));
    }
    temporal_function(args, Type::DateTime)
}

fn to_date_time_or_null(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_or_null(args, Type::DateTime)
}

fn to_local_date_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_function(args, Type::LocalDateTime)
}

fn to_local_date_time_or_null(
    _interp: &mut Interp<'_>,
    args: &[Value],
    _span: Span,
) -> Result<Value> {
    temporal_or_null(args, Type::LocalDateTime)
}

fn to_local_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_function(args, Type::LocalTime)
}

fn to_local_time_or_null(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_or_null(args, Type::LocalTime)
}

fn to_time(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_function(args, Type::Time)
}

fn to_time_or_null(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    temporal_or_null(args, Type::Time)
}

/// Parses a number with an optional pattern; with a pattern the result
/// keeps it (and the locale) as metadata.
fn parse_number(input: &str, format: Option<&str>, locale: Option<&str>) -> Result<Value> {
    patterns::check_locale(locale)?;
    match format {
        Some(format) => patterns::parse_number_in(input, format, locale)
            .map(|number| {
                coerce::with_format_metadata(Value::Number(number), &options(Some(format), locale))
            })
            .ok_or_else(|| {
                RuntimeError::coercion(format!(
                    "`{input}` does not match the number format `{format}`"
                ))
                .with_kind_label(crate::error::kind::INVALID_NUMBER)
            }),
        // The same rule as `as Number`.
        None => match coerce::parse_number(input) {
            Some(number) => Ok(Value::Number(number?)),
            None => Err(cannot(input, "Number", None)),
        },
    }
}

fn to_number(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let second = optional_text(args, 1)?;
    let second = second.as_deref();
    match arg_at(args, 0).plain() {
        // A Number is not read as an epoch date-time or as text to parse
        // with a format: `toNumber(1.5)` fails.
        Value::Number(_) => Err(unable("toNumber", args)),
        Value::String(input) => parse_number(input, second, optional_text(args, 2)?.as_deref()),
        Value::Key(key) => parse_number(&key.name, second, optional_text(args, 2)?.as_deref()),
        Value::DateTime(zoned) => {
            let number = Value::Number(coerce::datetime_to_number(zoned, second)?);
            Ok(match second {
                Some(unit) => number.with_metadata(Object::from_entries(vec![(
                    Key::new("unit"),
                    Value::string(unit),
                )])),
                None => number,
            })
        }
        Value::Period(period) => coerce::period_to_number(*period, second).map(Value::Number),
        _ => Err(unable("toNumber", args)),
    }
}

fn to_number_or_null(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = match crate::stdlib::util::coerced_text(arg_at(args, 0)) {
        Some(text) => text,
        None => return Err(expecting("String", arg_at(args, 0))),
    };
    let formatters = formatters(args)?;
    for (format, locale) in &formatters {
        if let Some(format) = format {
            patterns::check_number_pattern(format, locale.as_deref())
                .map_err(|reason| invalid_pattern(format, &reason))?;
        }
    }
    for (format, locale) in formatters {
        if let Ok(value) = parse_number(&input, format.as_deref(), locale.as_deref()) {
            return Ok(value);
        }
    }
    Ok(Value::Null)
}

fn to_array(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    let input = &*input;
    Ok(Value::array(
        input
            .chars()
            .map(|ch| Value::string(ch.to_string()))
            .collect(),
    ))
}

fn unsupported_charset(charset: &str) -> RuntimeError {
    crate::stdlib::util::unknown_charset(charset)
}

fn to_binary(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    let input = &*input;
    let charset = text(args, 1)?;
    let charset = &*charset;
    let bytes = crate::stdlib::util::Charset::lookup(charset)
        .ok_or_else(|| unsupported_charset(charset))?
        .encode(input)?;
    Ok(
        Value::binary(bytes).with_metadata(Object::from_entries(vec![(
            Key::new("encoding"),
            Value::string(charset),
        )])),
    )
}

fn to_boolean(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    let input = &*input;
    if input.eq_ignore_ascii_case("true") {
        Ok(Value::Bool(true))
    } else if input.eq_ignore_ascii_case("false") {
        Ok(Value::Bool(false))
    } else {
        Err(cannot(input, "Boolean", None))
    }
}

fn to_period(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    let input = &*input;
    Period::parse_detailed(input)
        .map(Value::Period)
        .map_err(|reason| {
            RuntimeError::coercion(format!(
                "cannot convert {} to Period: {reason}",
                crate::message::described(&Value::string(input))
            ))
        })
}

fn to_regex(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    let input = &*input;
    let regex = lina_value::RegexValue::new(&coerce::translate_regex(input)).map_err(|error| {
        RuntimeError::type_error(format!("invalid regular expression: {error}"))
    })?;
    Ok(Value::Regex(Arc::new(lina_value::RegexValue {
        source: Str::from(input),
        regex: regex.regex,
    })))
}

fn to_time_zone(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // A date-time or time gives its offset, as `as TimeZone` does.
    if matches!(arg_at(args, 0).plain(), Value::DateTime(_) | Value::Time(_)) {
        return coerce::convert(arg_at(args, 0), &lina_value::Type::TimeZone);
    }
    let input = text(args, 0)?;
    let input = &*input;
    crate::stdlib::util::zone_from_text(input).map(Value::TimeZone)
}

fn to_uri(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let input = text(args, 0)?;
    // The text is checked against the URI syntax, and the problem
    // reported.
    crate::stdlib::uri_syntax::check(&input).map_err(|reason| {
        crate::message::invalid_argument(format!("`{input}` is not a valid URI: {reason}"))
    })?;
    Ok(Value::string(&*input))
}

/// Text from bytes in `charset`, with an error for a charset Lina does not
/// know.
fn decode_text(bytes: &[u8], charset: &str) -> Result<Value> {
    crate::stdlib::util::Charset::lookup(charset)
        .ok_or_else(|| unsupported_charset(charset))?
        .decode(bytes)
        .map(Value::string)
}

/// `toString` as declared: `(Array)`, `(Binary, String)`, a date or
/// time with a format and locale, a number with a format, locale and
/// rounding mode, and `(TimeZone | Uri | Boolean | Period | Regex | Key)`.
/// Other arguments are coerced to the first of these they fit: text with
/// an encoding is read as Binary, text with a format and locale as a
/// Number, a period with a format as its number of months or seconds.
fn to_string(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // The format, locale and rounding mode are Strings or null: a date or a
    // number given as a pattern is a mistake, not a pattern.
    let names = ["format", "locale", "rounding mode"];
    for (arg, name) in args.iter().skip(1).zip(names) {
        if !matches!(arg.plain(), Value::Null | Value::String(_)) {
            return Err(crate::message::invalid_argument(format!(
                "the {name} of `toString` must be a String, got {}",
                crate::message::described(arg)
            )));
        }
    }
    patterns::rounding_mode(args.get(3).and_then(Value::as_str))?;
    let format = optional_text(args, 1)?;
    let format = format.as_deref();
    let locale = optional_text(args, 2)?;
    let locale = locale.as_deref();
    let mode = optional_text(args, 3)?;
    let mode = mode.as_deref();
    let number_with_format = |number: &lina_value::Number, format: &str| -> Result<Value> {
        let mode = patterns::rounding_mode(mode)?;
        let text = patterns::format_number_in(number, format, mode, locale).map_err(|cause| {
            patterns::format_failure(&Value::Number(number.clone()), format, &cause)
        })?;
        Ok(coerce::with_format_metadata(
            Value::string(text),
            &options(Some(format), locale),
        ))
    };
    match arg_at(args, 0).plain() {
        Value::Null | Value::Object(_) | Value::Function(_) => Err(unable("toString", args)),
        Value::Array(_) | Value::Range(_) if args.len() == 1 => {
            let items = arg_at(args, 0)
                .items()
                .ok_or_else(|| unable("toString", args))?;
            let mut joined = crate::grow::Text::new(interp);
            // An array joins its strings; a range its numbers.
            let range = matches!(arg_at(args, 0).plain(), Value::Range(_));
            for item in items.iter() {
                interp.tick(1)?;
                match item.plain() {
                    Value::String(part) => joined.push_str(part)?,
                    other if range => joined.push_str(&coerce::to_string(other, None)?)?,
                    _ => return Err(unable("toString", args)),
                }
            }
            Ok(Value::string(joined.into_string()))
        }
        Value::Array(_) | Value::Range(_) => Err(unable("toString", args)),
        Value::Binary(_) | Value::Namespace(_) if args.len() == 1 => Err(unable("toString", args)),
        Value::Binary(bytes) => decode_text(bytes, format.unwrap_or("UTF-8")),
        // Text and an encoding: the text's UTF-8 bytes in that encoding.
        Value::String(text) if args.len() == 2 => {
            decode_text(text.as_bytes(), format.unwrap_or("UTF-8"))
        }
        // Text is not formatted as a number, and a Period is not one:
        // `toString("3", "#.00")` fails, `toString("3" as Number, "#.00")`
        // does not.
        Value::String(_) if args.len() > 2 => Err(unable("toString", args)),
        Value::Period(_) if format.is_some() => Err(unable("toString", args)),
        Value::Bool(_)
        | Value::TimeZone(_)
        | Value::Regex(_)
        | Value::Key(_)
        | Value::Namespace(_)
            if args.len() > 1 =>
        {
            Err(unable("toString", args))
        }
        value => {
            let Some(format) = format else {
                return coerce::to_string(value, None).map(Value::string);
            };
            patterns::check_locale(locale)?;
            match value {
                Value::Number(number) => number_with_format(number, format),
                other => {
                    let text = match temporal::format_with_pattern(other, format, locale) {
                        Some(result) => result.map_err(RuntimeError::coercion)?,
                        None => coerce::to_string(other, None)?,
                    };
                    Ok(coerce::with_format_metadata(
                        Value::string(text),
                        &options(Some(format), locale),
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_charsets_without_losing_characters() {
        use crate::stdlib::util::Charset;
        let charset = |name: &str| Charset::lookup(name).unwrap();
        assert_eq!(charset("ISO-8859-1").encode("Grüße").unwrap().len(), 5);
        assert_eq!(charset("UTF-16").encode("Grüße").unwrap().len(), 12);
        assert_eq!(
            charset("ISO-8859-1")
                .decode(&charset("UTF-8").encode("año").unwrap())
                .unwrap(),
            "aÃ±o"
        );
        assert!(Charset::lookup("UTF-9000").is_none());
        let error = charset("ISO-8859-1").encode("5 €").unwrap_err();
        assert_eq!(
            error.message,
            "cannot encode the character `€` (U+20AC) in ISO-8859-1"
        );
        assert!(charset("US-ASCII").encode("é").is_err());
        assert!(charset("Shift_JIS").encode("€").is_err());
        assert_eq!(charset("windows-1252").encode("€").unwrap(), vec![0x80]);
        let error = charset("UTF-8").decode(&[b'a', 0xFF]).unwrap_err();
        assert_eq!(
            error.message,
            "the bytes are not valid UTF-8: byte 1 starts a bad sequence"
        );
        assert!(charset("US-ASCII").decode(&[0x80]).is_err());
        assert!(charset("UTF-16BE").decode(&[0xD8, 0x3D]).is_err());
        assert!(charset("UTF-16LE").decode(&[0x61]).is_err());
        assert!(charset("Shift_JIS").decode(&[0x82]).is_err());
        assert_eq!(
            charset("UTF-16").decode(&[0xFF, 0xFE, 0x61, 0]).unwrap(),
            "a"
        );
    }

    #[test]
    fn to_number_reads_text_as_as_number_does() {
        let read = |text: &str| match &parse_number(text, None, None) {
            Ok(Value::Number(number)) => Ok(number.to_canonical_string()),
            Ok(other) => panic!("{text} gave {other:?}"),
            Err(error) => Err(error.code()),
        };
        assert_eq!(read("+5"), Ok("5".to_owned()));
        assert_eq!(read(".5"), Ok("0.5".to_owned()));
        assert_eq!(read("5."), Ok("5".to_owned()));
        assert_eq!(read("-.5"), Ok("-0.5".to_owned()));
        // Text without a digit is not a number.
        for text in [".", "+.", "-.", ".e5", "+.E-2", "++5"] {
            assert_eq!(read(text), Err("LR002"), "{text}");
        }
        // A number beyond the bounds of a result is an overflow.
        assert_eq!(read("1e100000"), Err("LR003"));
        assert_eq!(read("1e99999"), Ok("1E+99999".to_owned()));
    }
}
