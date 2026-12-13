//! How scalar values turn into text when a format has no
//! dedicated representation for them (JSON strings, XML text, CSV fields,
//! YAML scalars, …).

use std::borrow::Cow;

use lina_value::{Value, temporal};

/// The text of a scalar value, as `value as String` gives it, or `None`
/// for arrays, objects, functions and other values without one.
///
/// Numbers print in their canonical form (`1E+30`, `1.5`), date-times
/// with their offset only, binaries as their bytes when they are UTF-8
/// (`None` otherwise: [`binary_utf8`] gives the error), regexes as their
/// source, keys as their local name, namespaces as their URI and types as
/// their name.
pub fn scalar_text(value: &Value) -> Option<Cow<'_, str>> {
    Some(match value.plain() {
        Value::Null => return None,
        Value::Bool(true) => Cow::Borrowed("true"),
        Value::Bool(false) => Cow::Borrowed("false"),
        Value::Number(number) => Cow::Owned(number.to_canonical_string()),
        Value::String(text) | Value::Uri(text) => Cow::Borrowed(&**text),
        Value::Date(date) => Cow::Owned(temporal::format_date(*date)),
        Value::Time(time) => Cow::Owned(temporal::format_offset_time(*time)),
        Value::LocalTime(time) => Cow::Owned(temporal::format_local_time(*time)),
        Value::DateTime(value) => Cow::Owned(temporal::format_zoned(value)),
        Value::LocalDateTime(value) => Cow::Owned(temporal::format_local_date_time(*value)),
        Value::TimeZone(zone) => Cow::Owned(temporal::format_time_zone(zone)),
        Value::Period(period) => Cow::Owned(period.to_string()),
        Value::Binary(bytes) => Cow::Borrowed(crate::encoding::utf8(bytes).ok()?),
        Value::Regex(regex) => Cow::Borrowed(&*regex.source),
        Value::Key(key) => Cow::Borrowed(&*key.name),
        Value::Namespace(namespace) => Cow::Borrowed(&*namespace.uri),
        Value::Type(ty) => Cow::Owned(ty.name()),
        Value::Array(_)
        | Value::Range(_)
        | Value::Object(_)
        | Value::Function(_)
        | Value::Annotated(_) => return None,
    })
}

/// The bytes of a Binary written as text, which they MUST be valid UTF-8
/// for: nothing is replaced with U+FFFD.
pub fn binary_utf8(bytes: &[u8]) -> crate::error::Result<&str> {
    crate::encoding::utf8(bytes).map_err(|error| {
        crate::error::FormatError::new(format!(
            "cannot write the Binary as text: its bytes are not valid UTF-8 (offset {})",
            error.valid_up_to()
        ))
    })
}

/// A binary's text in a text format: Base64, or upper-case hexadecimal
/// when its schema has `base: "16"` (as `"…" as Binary {base: "16"}`
/// gives), as the JSON, YAML, XML, CSV, properties and URL-encoded writers
/// write it.
pub fn binary_text(value: &Value, bytes: &[u8]) -> String {
    use base64::Engine as _;
    match binary_base(value).as_deref() {
        Some("16") => bytes.iter().map(|byte| format!("{byte:02X}")).collect(),
        _ => base64::engine::general_purpose::STANDARD.encode(bytes),
    }
}

/// The `base` of a binary's schema (`"64"`, `"16"`), if it has one.
pub fn binary_base(value: &Value) -> Option<String> {
    value
        .metadata()
        .and_then(|metadata| metadata.get("base"))
        .and_then(|base| scalar_text(base).map(Cow::into_owned))
}

/// A temporal value that carries a `format` (and optionally `locale`) in its
/// metadata, as `"5/3/2024" as Date {format: "d/M/yyyy"}` gives, is written
/// by the JSON, CSV, YAML and plain-text writers as the string that format
/// produces (`"5/3/2024"`), not in ISO form. Other values are returned
/// unchanged. XML and the Lina writer ignore the format.
pub fn with_temporal_format(value: &Value) -> crate::error::Result<Cow<'_, Value>> {
    let plain = value.plain();
    if !matches!(
        plain,
        Value::Date(_)
            | Value::Time(_)
            | Value::LocalTime(_)
            | Value::DateTime(_)
            | Value::LocalDateTime(_)
    ) {
        return Ok(Cow::Borrowed(value));
    }
    let Some(metadata) = value.metadata() else {
        return Ok(Cow::Borrowed(value));
    };
    let Some(pattern) = metadata.get("format").and_then(Value::as_str) else {
        return Ok(Cow::Borrowed(value));
    };
    let locale = metadata.get("locale").and_then(Value::as_str);
    match temporal::format_with_pattern(plain, pattern, locale) {
        Some(Ok(text)) => Ok(Cow::Owned(Value::from(text))),
        Some(Err(cause)) => Err(crate::error::FormatError::new(format!(
            "cannot convert {} `{}` to String: {cause}",
            plain.type_name(),
            crate::literal::compact_text(value)
        ))),
        None => Ok(Cow::Borrowed(value)),
    }
}

/// Formats a number with a decimal pattern, a locale tag and a
/// rounding mode name; installed by the `lina` facade, which has the
/// runtime's formatter.
pub type NumberFormatter =
    fn(&lina_value::Number, &str, Option<&str>, Option<&str>) -> Option<String>;

static NUMBER_FORMATTER: std::sync::OnceLock<NumberFormatter> = std::sync::OnceLock::new();

/// Installs the number formatter (the first call wins).
pub fn set_number_formatter(formatter: NumberFormatter) {
    let _ = NUMBER_FORMATTER.set(formatter);
}

/// The text of a scalar, with a number that carries `format` metadata
/// (`1 as Number {format: "#,##0.00"}`) written in that format, as the
/// CSV, XML and plain-text writers write it.
pub fn formatted_scalar_text(value: &Value) -> Option<Cow<'_, str>> {
    if let Value::Number(number) = value.plain()
        && let Some(metadata) = value.metadata()
        && let Some(pattern) = metadata.get("format").and_then(Value::as_str)
        && let Some(formatter) = NUMBER_FORMATTER.get()
    {
        let locale = metadata.get("locale").and_then(Value::as_str);
        let mode = metadata.get("roundMode").and_then(Value::as_str);
        if let Some(text) = formatter(number, pattern, locale, mode) {
            return Some(Cow::Owned(text));
        }
    }
    scalar_text(value)
}

/// The name for the kind of `value`, as used in "Cannot coerce …"
/// errors.
pub fn kind_name(value: &Value) -> &'static str {
    value.type_name()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Number;

    #[test]
    fn scalars_print_as_text() {
        let number = Value::Number(Number::parse("1e30").unwrap());
        assert_eq!(scalar_text(&number).unwrap(), "1E+30");
        assert_eq!(scalar_text(&Value::Bool(true)).unwrap(), "true");
        assert_eq!(scalar_text(&Value::binary(b"a".to_vec())).unwrap(), "a");
        assert!(scalar_text(&Value::binary(b"\xffa".to_vec())).is_none());
        let error = binary_utf8(b"a\xff").unwrap_err();
        assert!(error.message.contains("offset 1"), "{error}");
        assert!(scalar_text(&lina_value::NULL).is_none());
    }
}
