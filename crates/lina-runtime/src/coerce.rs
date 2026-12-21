//! Conversions: `as`, how values become text, temporal literals and the
//! date arithmetic behind `+` and `-`.
//!
//! Format patterns (`as String { format: "#,##0.00" }`, `as Date { format:
//! "dd.MM.yyyy" }`) are resolved through [`crate::patterns`].

// Allowed: calendar and duration arithmetic in i64 and i128 on values jiff
// keeps within its year range, and offsets found in the text being parsed.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;

use lina_value::temporal::{self, LocalTime, OffsetTime};
use lina_value::{Key, Number, Object, Period, Str, TimeZone, Type, Value};

use crate::error::{ErrorKind, Result, RuntimeError, kind};
use crate::eval::Interp;
use crate::patterns;
use crate::stdlib::util::Charset;
use crate::typecheck;

/// Text for a value, as string interpolation, `joinBy` and `as String` write
/// it. Objects, arrays and functions have no text form.
pub fn to_string(value: &Value, format: Option<&FormatOptions>) -> Result<String> {
    to_string_with(value, format, None)
}

fn to_string_with(
    value: &Value,
    format: Option<&FormatOptions>,
    prepared: Option<&patterns::Compiled>,
) -> Result<String> {
    if let Some(options) = format
        && let Some(text) = patterns::format_prepared(value, options, prepared)?
    {
        return Ok(text);
    }
    Ok(match value.plain() {
        Value::Null => {
            return Err(RuntimeError::coercion("cannot convert null to String"));
        }
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.to_canonical_string(),
        Value::String(text) | Value::Uri(text) => text.to_string(),
        Value::Key(key) => key.name.to_string(),
        Value::Date(date) => temporal::format_date(*date),
        Value::Time(time) => temporal::format_offset_time(*time),
        Value::LocalTime(time) => temporal::format_local_time(*time),
        Value::DateTime(value) => temporal::format_zoned(value),
        Value::LocalDateTime(value) => temporal::format_local_date_time(*value),
        Value::TimeZone(zone) => temporal::format_time_zone(zone),
        Value::Period(period) => period.to_string(),
        Value::Regex(regex) => regex.source.to_string(),
        Value::Namespace(namespace) => namespace.uri.to_string(),
        Value::Type(ty) => ty.name(),
        // Decoded with the `encoding` option (UTF-8 by default); bytes that
        // are not valid in it are an error.
        Value::Binary(bytes) => match format.and_then(|options| options.base.as_deref()) {
            None => charset(format)?.decode(bytes)?,
            Some("64") => crate::stdlib::binaries::encode_base64(bytes),
            Some("16") => crate::stdlib::binaries::encode_hex(bytes),
            Some(base) => {
                return Err(invalid_base(base));
            }
        },
        other => {
            // Only the type is named: `describe` calls this function, so a
            // preview here could recurse.
            return Err(RuntimeError::coercion(format!(
                "cannot convert {} to String",
                other.type_name()
            )));
        }
    })
}

/// The charset named by the `encoding` option, UTF-8 without one.
fn charset(format: Option<&FormatOptions>) -> Result<Charset> {
    match format.and_then(|options| options.encoding.as_deref()) {
        None => Ok(Charset::Utf8),
        Some(name) => Charset::lookup(name)
            .ok_or_else(|| RuntimeError::coercion(format!("`{name}` is not a known charset"))),
    }
}

/// The error for a `base` option other than `"64"` and `"16"`.
fn invalid_base(base: &str) -> RuntimeError {
    RuntimeError::coercion(format!("`{base}` is not a valid base"))
        .with_help("the `base` option is \"64\" (Base64) or \"16\" (hexadecimal)")
}

static VALUE_PRINTER: std::sync::OnceLock<fn(&Value, usize) -> String> = std::sync::OnceLock::new();

/// Installs the function that writes a value on one line in the Lina format
/// for error messages (`{a: 1,b: "x"}`, `"x" as String {format: "#"}`), as
/// argument values are shown, cut to a number of characters. The format
/// writers live outside the runtime; the `lina` facade installs its Lina
/// writer. The first call wins.
pub fn set_value_printer(printer: fn(&Value, usize) -> String) {
    let _ = VALUE_PRINTER.set(printer);
}

/// A value as error messages show it: the Lina format on one line, with
/// metadata, cut to `max_chars` characters, the last of which is then `…`.
/// Without an installed printer, a short description. The cost is bounded
/// by `max_chars`, whatever the value's size.
pub fn inline_text(value: &Value, max_chars: usize) -> String {
    match VALUE_PRINTER.get() {
        Some(printer) => printer(value, max_chars),
        None => {
            let text = match value.plain() {
                // Only as much of the text as can be shown is quoted.
                Value::String(text) => {
                    let shown: String = text.chars().take(max_chars.saturating_add(1)).collect();
                    format!("{shown:?}")
                }
                other => describe(other),
            };
            crate::message::cut_to(&text, max_chars)
        }
    }
}

/// A short description of a value for error messages.
pub fn describe(value: &Value) -> String {
    match value.plain() {
        Value::String(text) => {
            let shown: String = text.chars().take(40).collect();
            format!("{:?}", shown)
        }
        Value::Array(items) => format!("Array of {} items", items.len()),
        Value::Object(object) => format!("Object with {} entries", object.len()),
        other => match to_string(other, None) {
            Ok(text) => text,
            Err(_) => other.type_name().to_owned(),
        },
    }
}

/// The message for a value `as` cannot convert to `ty`.
pub(crate) fn coercion_message(
    value: &Value,
    ty: &Type,
    options: Option<&FormatOptions>,
) -> String {
    let target = match ty {
        Type::Array(_) => "Array".to_owned(),
        Type::Object(_) => "Object".to_owned(),
        Type::Date | Type::DateTime | Type::LocalDateTime | Type::Time | Type::LocalTime => {
            match options.and_then(|options| options.format.as_deref()) {
                Some(format) => format!("{} with the format `{format}`", ty.name()),
                None => ty.name(),
            }
        }
        other => other.name(),
    };
    format!(
        "cannot convert {} to {target}",
        crate::message::described(value)
    )
}

/// An object type as a coercion error writes it: `{a: Number, b: String}`,
/// closed `{| a: Number |}`. Field marks other than closedness are left
/// out, a field of any name is `_`, and a field's type is written by name,
/// except that an inline object type is written out.
fn object_type_text(object: &lina_value::ObjectType) -> String {
    let fields = object
        .fields
        .iter()
        .map(|field| {
            let name = field.name.as_deref().unwrap_or("_");
            format!("{name}: {}", field_type_text(&field.value))
        })
        .collect::<Vec<_>>()
        .join(", ");
    if object.closed {
        format!("{{| {fields} |}}")
    } else {
        format!("{{{fields}}}")
    }
}

fn field_type_text(ty: &Type) -> String {
    match ty {
        // The type `Object`.
        Type::Object(object) if object.fields.is_empty() && !object.closed => "Object".to_owned(),
        Type::Object(object) => object_type_text(object),
        Type::WithMetadata { ty, .. } => field_type_text(ty),
        Type::Array(item) if !matches!(**item, Type::Any) => {
            format!("Array<{}>", field_type_text(item))
        }
        other => other.name(),
    }
}

/// Options of `as T { … }` that affect formatting and parsing.
#[derive(Clone, Debug, Default)]
pub struct FormatOptions {
    pub format: Option<String>,
    pub locale: Option<String>,
    pub unit: Option<String>,
    pub mode: Option<String>,
    pub encoding: Option<String>,
    /// `base: "64"` or `"16"`: the text of a String coerced to Binary.
    pub base: Option<String>,
}

impl FormatOptions {
    pub fn from_value(value: Option<&Value>) -> Result<Option<FormatOptions>> {
        let Some(value) = value else { return Ok(None) };
        let Some(object) = value.as_object() else {
            return Err(RuntimeError::type_error(format!(
                "the options of `as` must be an Object, got {}",
                crate::message::described(value)
            )));
        };
        // The options are text: `locale: 5` is an error, not `"5"`.
        let text = |name: &str| -> Result<Option<String>> {
            match object.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => crate::stdlib::util::coerced_text(value)
                    .map(|s| Some(s.to_string()))
                    .ok_or_else(|| {
                        RuntimeError::type_error(format!(
                            "the option `{name}` of `as` must be a String, got {}",
                            crate::message::described(value)
                        ))
                    }),
            }
        };
        let locale = text("locale")?;
        crate::patterns::check_locale(locale.as_deref())?;
        Ok(Some(FormatOptions {
            format: text("format")?,
            locale,
            unit: text("unit")?,
            mode: match text("roundMode")? {
                Some(mode) => Some(mode),
                None => text("mode")?,
            },
            encoding: text("encoding")?,
            base: text("base")?,
        }))
    }
}

/// A format mask belongs to the compiled expression. Captures, computed
/// keys and values, type metadata and invalid options use the ordinary
/// evaluation path so the chosen options and diagnostics stay local.
#[derive(Debug)]
pub(crate) struct LiteralOptions {
    value: Value,
    format: FormatOptions,
    patterns: patterns::Compiled,
}

impl LiteralOptions {
    pub(crate) fn new(expr: &crate::node::Node) -> Option<Box<Self>> {
        use crate::node::{KeyNameNode, MemberNode, Node};
        let Node::Object(members) = expr else {
            return None;
        };
        let mut entries = Vec::with_capacity(members.len());
        for member in members {
            let MemberNode::Field {
                key,
                value: Node::Const(value),
                condition: None,
            } = member
            else {
                return None;
            };
            let KeyNameNode::Static(name) = &key.name else {
                return None;
            };
            if !matches!(value, Value::String(_) | Value::Null)
                || key.namespace.is_some()
                || !key.attributes.is_empty()
            {
                return None;
            }
            entries.push((name.clone(), value.clone()));
        }
        let value = Value::object(Object::from_entries(entries));
        let format = FormatOptions::from_value(Some(&value)).ok()??;
        let patterns = patterns::Compiled::new(format.locale.as_deref())?;
        Some(Box::new(Self {
            value,
            format,
            patterns,
        }))
    }

    /// The script can be run with different limits on each call.
    pub(crate) fn checked(&self, interp: &Interp<'_>) -> Result<&Value> {
        if let Value::Object(object) = &self.value {
            for value in object.values() {
                interp.check_size(value)?;
            }
            interp.check_len(object.len())?;
        }
        Ok(&self.value)
    }
}

/// `value as Type { options }`.
pub fn coerce(
    interp: &mut Interp<'_>,
    value: &Value,
    ty: &Type,
    options: Option<&Value>,
    prepared: Option<&LiteralOptions>,
) -> Result<Value> {
    // The metadata of the type (`type Day = Date {format: "dd.MM.yyyy"}`)
    // are options too; options written with `as` come first.
    let type_metadata = ty.metadata_view();
    let merged;
    let options = if type_metadata.is_empty() {
        options
    } else {
        let mut entries = options
            .and_then(Value::as_object)
            .map(|own| own.entries().to_vec())
            .unwrap_or_default();
        for (key, value) in type_metadata.iter() {
            if !entries.iter().any(|(known, _)| known.name == key.name) {
                entries.push((key.clone(), value.clone()));
            }
        }
        merged = Value::object(Object::from_entries(entries));
        Some(&merged)
    };
    let dynamic;
    let (format, patterns) = if let Some(literal) = prepared.filter(|_| type_metadata.is_empty()) {
        (Some(&literal.format), Some(&literal.patterns))
    } else {
        dynamic = FormatOptions::from_value(options)?;
        (dynamic.as_ref(), None)
    };
    let result = coerce_to(Some(interp), value, &ty.resolved(), format, patterns)?;
    // `as CData` marks a String for the XML writer, as the reader marks
    // CDATA sections.
    if matches!(ty, Type::Named { name, .. } if &**name == "CData") {
        return Ok(result.with_metadata(Object::from_entries(vec![(
            Key::new("cdata"),
            Value::Bool(true),
        )])));
    }
    // The options become the result's metadata (`x.^format`, `x.^locale`).
    match options.and_then(Value::as_object) {
        Some(metadata) if !metadata.is_empty() => Ok(result.with_metadata(metadata.clone())),
        _ => Ok(result),
    }
}

/// The keys of a type's metadata that are options of `as`.
const OPTION_KEYS: [&str; 7] = [
    "format",
    "locale",
    "unit",
    "roundMode",
    "mode",
    "encoding",
    "base",
];

/// An option one insertion, deletion, substitution or transposition
/// away. Check lengths first so an arbitrary metadata key stays cheap.
pub(crate) fn similar_option(name: &str) -> Option<&'static str> {
    if !name.is_ascii() || OPTION_KEYS.contains(&name) {
        return None;
    }
    OPTION_KEYS
        .into_iter()
        .find(|key| key.len().abs_diff(name.len()) <= 1 && strsim::osa_distance(key, name) <= 1)
}

/// Text read as the declared type `ty` (`ty` itself, not resolved), as
/// `value as ty` reads it: the type's metadata (`type Day = Date {format:
/// "dd.MM.yyyy"}`) are the options, and those that are options of `as`
/// become the result's metadata. Input contracts read text inputs with it.
pub(crate) fn convert_declared(value: &Value, ty: &Type) -> Result<Value> {
    let metadata = ty.metadata();
    let options: Vec<(Key, Value)> = metadata
        .iter()
        .filter(|(key, _)| OPTION_KEYS.contains(&&*key.name))
        .cloned()
        .collect();
    if options.is_empty() {
        return coerce_to(None, value, &ty.resolved(), None, None);
    }
    let options = Object::from_entries(options);
    let format = FormatOptions::from_value(Some(&Value::object(options.clone())))?;
    let result = coerce_to(None, value, &ty.resolved(), format.as_ref(), None)?;
    Ok(result.with_metadata(options))
}

/// `value as ty` without options or metadata.
pub(crate) fn convert(value: &Value, ty: &Type) -> Result<Value> {
    coerce_to(None, value, &ty.resolved(), None, None)
}

// Only share the compiled pattern. Each conversion has a fresh identity for ==.
pub(crate) fn dynamic_regex(
    interp: Option<&Interp<'_>>,
    text: &str,
) -> std::result::Result<Value, lina_value::PatternError> {
    if let Some(interp) = interp
        && let Some(previous) = interp.last_regex.borrow().as_ref()
        && &*previous.source == text
    {
        return Ok(Value::Regex(Arc::new(lina_value::RegexValue {
            source: previous.source.clone(),
            regex: previous.regex.clone(),
        })));
    }
    let regex = lina_value::Pattern::new(&translate_regex(text))?;
    let source = Str::from(text);
    if let Some(interp) = interp {
        interp.last_regex.replace(Some(lina_value::RegexValue {
            source: source.clone(),
            regex: regex.clone(),
        }));
    }
    Ok(Value::Regex(Arc::new(lina_value::RegexValue {
        source,
        regex,
    })))
}

/// Only an explicit `as` has an interpreter and may build an array
/// from a range. Keep it through every branch of a compound target.
fn coerce_to(
    interp: Option<&Interp<'_>>,
    value: &Value,
    ty: &Type,
    options: Option<&FormatOptions>,
    prepared: Option<&patterns::Compiled>,
) -> Result<Value> {
    // A Key becomes a Number or Boolean as its name would (`$$ as Number`
    // in `pluck`); other targets do not take keys.
    if let Value::Key(key) = value.plain()
        && matches!(ty, Type::Number | Type::Boolean)
    {
        return coerce_to(
            interp,
            &Value::String(key.name.clone()),
            ty,
            options,
            prepared,
        )
        .map_err(|error| match error.kind {
            ErrorKind::Coercion => RuntimeError {
                message: coercion_message(value, ty, options),
                ..error
            },
            _ => error,
        });
    }
    // A literal type used as a value stands for its literal:
    // `FAILED as Status` with `type FAILED = "FAILED"`.
    if let Value::Type(own) = value.plain()
        && let Type::Literal(literal) = &*own.resolved()
        && !matches!(ty, Type::Type(_))
    {
        return coerce_to(interp, literal, ty, options, prepared);
    }
    let plain = value.plain();
    // The message, ``cannot convert Object `{a: 1}` to Number``, shows the
    // value in the Lina format, except that a String parsed as a scalar
    // shows its raw text (and nothing when it is empty) and null written as
    // text shows no value.
    let fail = || {
        let message = coercion_message(value, ty, options);
        let error = RuntimeError::coercion(message);
        match (ty, plain) {
            (Type::Number, Value::String(_)) => error.with_kind_label(kind::INVALID_NUMBER),
            _ => error,
        }
    };
    match ty {
        Type::Any => Ok(value.clone()),
        Type::String => to_string_with(plain, options, prepared)
            .map(Value::string)
            .map_err(|error| match error.kind {
                // A pattern that cannot format the value says why.
                ErrorKind::Coercion if error.message.starts_with("cannot format ") => error,
                // Bytes that are not valid in the encoding say where.
                ErrorKind::Coercion if error.message.starts_with("the bytes are not valid") => {
                    let failed = fail();
                    RuntimeError {
                        message: format!("{}: {}", failed.message, error.message),
                        ..error
                    }
                }
                ErrorKind::Coercion => fail(),
                _ => error,
            }),
        Type::Number => match plain {
            // Any unit is kept as metadata, as any other option.
            Value::Number(_) => Ok(plain.clone()),
            // A Binary of one byte is that byte, unsigned (`b[0] as
            // Number`); longer and empty ones fail rather than lose bytes.
            Value::Binary(bytes) if bytes.len() == 1 => Ok(Value::from(i64::from(bytes[0]))),
            Value::Binary(_) => Err(RuntimeError::coercion(format!(
                "{}: only a Binary of one byte converts to a Number",
                coercion_message(value, ty, options)
            ))),
            Value::String(text) => match options {
                Some(options) if options.format.is_some() => {
                    patterns::parse_number_prepared(text, options, prepared)
                        .map(Value::Number)
                        .ok_or_else(|| {
                            RuntimeError::coercion(format!(
                                "`{text}` does not match the number format `{}`",
                                options.format.as_deref().unwrap_or_default()
                            ))
                            .with_kind_label(kind::INVALID_NUMBER)
                        })
                }
                _ => match parse_number(text) {
                    Some(number) => Ok(Value::Number(number?)),
                    None => Err(fail()),
                },
            },
            Value::Bool(_) => Err(fail()),
            Value::DateTime(_) | Value::Period(_) => temporal_to_number(plain, options),
            _ => Err(fail()),
        },
        Type::Boolean => match plain {
            Value::Bool(_) => Ok(plain.clone()),
            Value::String(text) if text.eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
            Value::String(text) if text.eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
            _ => Err(fail()),
        },
        Type::Null => match plain {
            Value::Null => Ok(Value::Null),
            _ => Err(fail()),
        },
        Type::Date | Type::Time | Type::LocalTime | Type::DateTime | Type::LocalDateTime => {
            // Text in a pattern that does not match says why.
            if let (Value::String(text), Some(options)) = (plain, options)
                && options.format.is_some()
            {
                // Both explicit and declared conversions attach the full
                // option object to the result once the type is resolved.
                return match patterns::parse_date_prepared(text, ty, options, prepared) {
                    Ok(parsed) => Ok(parsed),
                    Err(reason) => {
                        let error = fail();
                        Err(RuntimeError {
                            message: format!("{}: {reason}", error.message),
                            ..error
                        })
                    }
                };
            }
            coerce_temporal(plain, ty, options).ok_or_else(fail)
        }
        Type::TimeZone => match plain {
            Value::TimeZone(_) => Ok(plain.clone()),
            // Text of a date-time or a time with an offset gives the offset.
            Value::String(text) => temporal::parse_time_zone(text)
                .map(Value::TimeZone)
                .or_else(|| {
                    [Type::DateTime, Type::Time]
                        .iter()
                        .find_map(|ty| temporal::parse_iso(text, ty))
                        .and_then(|value| match &value {
                            Value::DateTime(zoned) => {
                                Some(Value::TimeZone(TimeZone::fixed(zoned.offset())))
                            }
                            Value::Time(time) => {
                                Some(Value::TimeZone(TimeZone::fixed(time.offset)))
                            }
                            _ => None,
                        })
                })
                .ok_or_else(fail),
            // A date-time gives its zone, as `.timezone` does; a time its offset.
            Value::DateTime(zoned) => Ok(Value::TimeZone(zoned.time_zone().clone())),
            Value::Time(time) => Ok(Value::TimeZone(TimeZone::fixed(time.offset))),
            _ => Err(fail()),
        },
        Type::Period => match plain {
            Value::Period(_) => Ok(plain.clone()),
            Value::String(text) => Period::parse(text).map(Value::Period).ok_or_else(|| {
                let error = fail();
                let message = format!("{}: it is not an ISO 8601 duration", error.message);
                RuntimeError { message, ..error }
                    .with_help("write a period as `P1Y2M3D` or `PT4H5M6S`")
            }),
            _ => Err(fail()),
        },
        Type::Regex => match plain {
            Value::Regex(_) => Ok(plain.clone()),
            Value::Key(key) => coerce_to(
                interp,
                &Value::String(key.name.clone()),
                ty,
                options,
                prepared,
            ),
            Value::String(text) => dynamic_regex(interp, text).map_err(|_| fail()),
            _ => Err(fail()),
        },
        Type::Binary => match plain {
            Value::Binary(_) => Ok(plain.clone()),
            // A Number is one byte: the low byte of its integer part.
            Value::Number(number) => {
                let low = number.trunc_low_byte();
                Ok(Value::binary(vec![low]))
            }
            Value::String(text) => match options.and_then(|options| options.base.as_deref()) {
                None => Ok(Value::binary(charset(options)?.encode(text)?)),
                Some("64") => crate::stdlib::binaries::decode_base64(text)
                    .map(Value::binary)
                    .map_err(|reason| crate::stdlib::binaries::invalid_base64(text, &reason)),
                Some("16") => crate::stdlib::binaries::decode_hex(text)
                    .map(Value::binary)
                    .map_err(|reason| crate::stdlib::binaries::invalid_hex(text, &reason)),
                Some(base) => Err(invalid_base(base)),
            },
            _ => Err(fail()),
        },
        Type::Key => match plain {
            Value::Key(_) => Ok(plain.clone()),
            Value::String(text) => Ok(Value::Key(Arc::new(Key::new(text.clone())))),
            // Any scalar becomes the key its text names.
            Value::Null
            | Value::Array(_)
            | Value::Object(_)
            | Value::Range(_)
            | Value::Function(_) => Err(fail()),
            _ => to_string(plain, None)
                .map(|text| Value::Key(Arc::new(Key::new(text))))
                .map_err(|_| fail()),
        },
        // An array is not converted: its items must already have the item
        // type, as for `is`.
        Type::Array(_) => match plain {
            Value::Array(_) if typecheck::conforms(value, ty) => Ok(plain.clone()),
            Value::Array(_) => Err(RuntimeError::coercion(format!(
                "cannot convert {} to {}",
                crate::message::described(value),
                field_type_text(ty)
            ))),
            Value::Range(_) => {
                let interp = interp.ok_or_else(fail)?;
                let array = Value::Array(interp.items(value)?.ok_or_else(fail)?);
                coerce_to(Some(interp), &array, ty, options, prepared)
            }
            // Strings and objects do not become arrays (`toArray` splits
            // strings); the message quotes the text.
            Value::String(_) => Err(fail()),
            _ => Err(fail()),
        },
        // An object is not converted: it must already conform, field by
        // field, as for `is`, and is returned unchanged. Array items are not
        // checked.
        Type::Object(object) => match plain {
            Value::Object(_) if typecheck::conforms(value, ty) => Ok(plain.clone()),
            Value::Object(_) => Err(RuntimeError::coercion(format!(
                "cannot convert {} to {}",
                crate::message::described(value),
                object_type_text(object)
            ))),
            _ => Err(fail()),
        },
        Type::Intersection(members) => {
            // The first missing member determines the conversion. It
            // must not invalidate another part of the target.
            let Some(member) = members
                .iter()
                .find(|member| !typecheck::conforms(value, member))
            else {
                return Ok(value.clone());
            };
            let result = coerce_to(interp, value, &member.resolved(), options, prepared)?;
            if typecheck::conforms(&result, ty) {
                Ok(result)
            } else {
                Err(fail())
            }
        }
        Type::Range => match plain {
            Value::Range(_) => Ok(plain.clone()),
            _ => Err(fail()),
        },
        Type::Uri => match plain {
            Value::Uri(_) => Ok(plain.clone()),
            Value::String(text) => Ok(Value::Uri(text.clone())),
            _ => Err(fail()),
        },
        Type::Union(members) => {
            // The first member the value already belongs to, else the first
            // member it can be coerced to.
            if let Some(member) = members
                .iter()
                .find(|member| typecheck::conforms(value, member))
            {
                return coerce_to(interp, value, &member.resolved(), options, prepared);
            }
            for member in members {
                match coerce_to(interp, value, &member.resolved(), options, prepared) {
                    Ok(result) => return Ok(result),
                    Err(error) if !error.is_catchable() => return Err(error),
                    Err(_) => {}
                }
            }
            Err(fail())
        }
        Type::Literal(literal) => {
            if literal.op_equals(value) {
                Ok(value.clone())
            } else {
                Err(fail())
            }
        }
        Type::Named { target, .. } => coerce_to(interp, value, target, options, prepared),
        Type::Reference(_) => coerce_to(interp, value, &ty.resolved(), options, prepared),
        other => {
            if typecheck::conforms(value, other) {
                Ok(value.clone())
            } else {
                Err(fail())
            }
        }
    }
}

/// Parses a String as `as Number` does, with Lina's decimal grammar:
/// an optional sign (`+5`), digits with an optional point on
/// either side (`.5`, `5.`), leading zeros (`007`) and an optional exponent.
/// Whitespace, hex and `Infinity` are rejected (`None`). Text is read
/// exactly, so a number beyond the bounds of a result is an overflow, as
/// one computed is; it fails before it is parsed, in linear time.
pub(crate) fn parse_number(text: &str) -> Option<Result<Number, lina_value::ArithmeticError>> {
    let (sign, rest) = match text.as_bytes().first()? {
        b'+' => ("", &text[1..]),
        b'-' => ("-", &text[1..]),
        _ => ("", text),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (int.is_empty() && frac.is_empty()) || !digits(int) || !digits(frac) {
        return None;
    }
    let mut canonical = String::with_capacity(text.len() + 2);
    canonical.push_str(sign);
    let int = int.trim_start_matches('0');
    canonical.push_str(if int.is_empty() { "0" } else { int });
    if !frac.is_empty() {
        canonical.push('.');
        canonical.push_str(frac);
    }
    if let Some(exponent) = exponent {
        let unsigned = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if unsigned.is_empty() || !digits(unsigned) {
            return None;
        }
        canonical.push('e');
        canonical.push_str(exponent);
    }
    Number::parse_bounded(&canonical)
}

fn coerce_temporal(value: &Value, ty: &Type, options: Option<&FormatOptions>) -> Option<Value> {
    let unit = options.and_then(|options| options.unit.as_deref());
    let parsed = match value {
        Value::String(text) => parse_temporal_text(text, ty)?,
        Value::Number(number) if matches!(ty, Type::DateTime) => {
            let zoned = number_to_datetime(number, unit).ok()?;
            let result = Value::datetime(zoned);
            return Some(match unit {
                Some(unit) => result.with_metadata(Object::from_entries(vec![(
                    Key::new("unit"),
                    Value::string(unit),
                )])),
                None => result,
            });
        }
        other => other.clone(),
    };
    // Conversions between temporal kinds.
    Some(match (ty, &parsed) {
        (Type::Date, Value::Date(_))
        | (Type::Time, Value::Time(_))
        | (Type::LocalTime, Value::LocalTime(_))
        | (Type::DateTime, Value::DateTime(_))
        | (Type::LocalDateTime, Value::LocalDateTime(_)) => parsed,
        (Type::Date, Value::DateTime(value)) => Value::Date(value.date()),
        (Type::Date, Value::LocalDateTime(value)) => Value::Date(value.date()),
        (Type::LocalTime, Value::DateTime(value)) => Value::LocalTime(value.time()),
        (Type::LocalTime, Value::LocalDateTime(value)) => Value::LocalTime(value.time()),
        (Type::LocalTime, Value::Time(value)) => Value::LocalTime(value.time),
        (Type::Time, Value::DateTime(value)) => Value::Time(OffsetTime {
            time: value.time(),
            offset: value.offset(),
        }),
        (Type::Time, Value::LocalTime(time)) => Value::Time(OffsetTime {
            time: *time,
            offset: lina_value::Offset::UTC,
        }),
        (Type::Time, Value::LocalDateTime(value)) => Value::Time(OffsetTime {
            time: value.time(),
            offset: lina_value::Offset::UTC,
        }),
        (Type::LocalDateTime, Value::DateTime(value)) => Value::LocalDateTime(value.datetime()),
        (Type::DateTime, Value::LocalDateTime(value)) => Value::datetime(
            lina_value::Offset::UTC
                .to_timestamp(*value)
                .ok()?
                .to_zoned(TimeZone::UTC),
        ),
        _ => return None,
    })
}

/// Parses ISO text as the given temporal type: a Date also accepts a
/// date-time, a DateTime or Time without offset gets `Z`.
pub fn parse_temporal_text(text: &str, ty: &Type) -> Option<Value> {
    temporal::parse_iso(text, ty)
}

/// The value of a `|…|` literal: a date, time, date-time, period or zone.
pub fn parse_temporal_literal(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.starts_with('P') || text.starts_with("-P") {
        return Period::parse(text).map(Value::Period);
    }
    if let Some(parts) = temporal::parse_iso_parts(text) {
        return Some(match (parts.date, parts.time, parts.offset) {
            (Some(_), Some(_), Some(_)) => Value::datetime(temporal::parse_zoned(text)?),
            (Some(date), Some(time), None) => Value::LocalDateTime(date.to_datetime(time)),
            (Some(date), None, _) => Value::Date(date),
            (None, Some(time), Some(offset)) => Value::Time(OffsetTime { time, offset }),
            (None, Some(time), None) => Value::LocalTime(time),
            (None, None, _) => return None,
        });
    }
    // A date with an offset and no time (`|2024-01-01+01:00|`) is the date.
    if let Some(split) = text
        .get(10..)
        .and_then(|rest| rest.find(['Z', '+', '-']).map(|at| at + 10))
        && let Some(date) = text
            .get(..split)
            .filter(|date| date.len() >= 10)
            .and_then(temporal::parse_iso_parts)
            .and_then(|parts| parts.date.filter(|_| parts.time.is_none()))
        && (text[split..] == *"Z" || temporal::parse_time_zone(&text[split..]).is_some())
    {
        return Some(Value::Date(date));
    }
    temporal::parse_time_zone(text).map(Value::TimeZone)
}

pub(crate) fn is_temporal(value: &Value) -> bool {
    matches!(
        value.plain(),
        Value::Date(_)
            | Value::Time(_)
            | Value::LocalTime(_)
            | Value::DateTime(_)
            | Value::LocalDateTime(_)
    )
}

/// `temporal + period` and `temporal - period`, with calendar semantics:
/// months are added before days and clamp to the month end, a calendar day
/// keeps the wall-clock time across daylight saving changes while 24 hours
/// do not, and times of day wrap around midnight.
pub(crate) fn add_period(value: &Value, period: Period, subtract: bool) -> Result<Value> {
    // A combined period adds its date part, then its time part.
    if let Period::Combined { .. } = period {
        let (date, time) = period.split();
        let moved = add_period(value, date, subtract)?;
        return add_period(&moved, time, subtract);
    }
    let period = if subtract {
        negate_period(period)
    } else {
        period
    };
    let overflow = || RuntimeError::arithmetic("the date or time is out of range");
    let unsupported = |unit: &str| {
        RuntimeError::type_error(format!(
            "cannot {} a period of {unit} {} {}",
            if subtract { "subtract" } else { "add" },
            if subtract { "from" } else { "to" },
            crate::message::described(value)
        ))
        .with_kind_label(kind::INVALID_ARGUMENT)
    };
    Ok(match (value.plain(), period) {
        (Value::Date(date), Period::Date { .. }) => {
            Value::Date(add_date_period(*date, period).ok_or_else(overflow)?)
        }
        // A period of the wrong kind fails even when it is zero.
        (Value::Date(_), Period::Duration { seconds, nanos }) => {
            return Err(unsupported(if seconds == 0 && nanos != 0 {
                "nanoseconds"
            } else {
                "seconds"
            }));
        }
        (Value::LocalDateTime(datetime), Period::Date { .. }) => {
            let date = add_date_period(datetime.date(), period).ok_or_else(overflow)?;
            Value::LocalDateTime(date.to_datetime(datetime.time()))
        }
        (Value::LocalDateTime(datetime), Period::Duration { seconds, nanos }) => {
            let span = duration_span(seconds, nanos).ok_or_else(overflow)?;
            Value::LocalDateTime(datetime.checked_add(span).map_err(|_| overflow())?)
        }
        (Value::DateTime(zoned), Period::Date { .. }) => {
            let date = add_date_period(zoned.date(), period).ok_or_else(overflow)?;
            if date == zoned.date() {
                // `+ |P0D|` keeps the value, also in an overlap.
                return Ok(value.plain().clone());
            }
            // The new wall-clock time is resolved afresh: in an overlap it
            // takes the earlier offset, as `++` does.
            let local = date.to_datetime(zoned.time());
            Value::datetime(resolve_local(local, zoned.time_zone(), None)?)
        }
        (Value::DateTime(zoned), Period::Duration { seconds, nanos }) => {
            let span = duration_span(seconds, nanos).ok_or_else(overflow)?;
            Value::datetime(zoned.checked_add(span).map_err(|_| overflow())?)
        }
        (Value::LocalTime(_) | Value::Time(_), Period::Date { years, months, .. }) => {
            return Err(unsupported(if years != 0 || months != 0 {
                "months"
            } else {
                "days"
            }));
        }
        (Value::LocalTime(time), Period::Duration { seconds, nanos }) => {
            Value::LocalTime(wrap_time(*time, seconds, nanos))
        }
        (Value::Time(time), Period::Duration { seconds, nanos }) => Value::Time(OffsetTime {
            time: wrap_time(time.time, seconds, nanos),
            offset: time.offset,
        }),
        (other, _) => {
            return Err(RuntimeError::type_error(format!(
                "a period cannot be added to {}",
                other.type_name()
            )));
        }
    })
}

/// `period + period` and `period - period`: the years, months and days add
/// up, and so do the time parts (`|P1M| + |PT2H|` is `|P1MT2H|`).
pub(crate) fn sum_periods(a: Period, b: Period, subtract: bool) -> Result<Value> {
    let b = if subtract { negate_period(b) } else { b };
    let overflow = || RuntimeError::arithmetic("the period is out of range");
    // Two durations stay a duration, also when they cancel out (`PT0S`).
    if let (Some(x), Some(y)) = (a.total_nanos(), b.total_nanos()) {
        return Period::from_nanos(x + y)
            .map(Value::Period)
            .ok_or_else(overflow);
    }
    let parts = |period: Period| -> (i32, i32, i32, i128) {
        let (date, time) = period.split();
        let (years, months, days) = match date {
            Period::Date {
                years,
                months,
                days,
            } => (years, months, days),
            _ => (0, 0, 0),
        };
        (years, months, days, time.total_nanos().unwrap_or(0))
    };
    let (ya, ma, da, ta) = parts(a);
    let (yb, mb, db, tb) = parts(b);
    let years = ya.checked_add(yb).ok_or_else(overflow)?;
    let months = ma.checked_add(mb).ok_or_else(overflow)?;
    let days = da.checked_add(db).ok_or_else(overflow)?;
    Period::from_parts(years, months, days, ta + tb)
        .map(Value::Period)
        .ok_or_else(overflow)
}

/// A period times a whole number, component by component: `|P1M2D| * 3`
/// is `|P3M6D|`. A fractional factor is rejected: half a month has no
/// single meaning.
pub(crate) fn scale_period(period: Period, factor: &lina_value::Number) -> Result<Value> {
    let overflow = || RuntimeError::arithmetic("the period is out of range");
    if !factor.is_integer() {
        return Err(crate::message::invalid_argument(format!(
            "a period can only be multiplied by a whole number, got {factor}"
        )));
    }
    let factor = i32::try_from(factor.trunc_i64_saturating()).map_err(|_| overflow())?;
    if let Some(total) = period.total_nanos() {
        return total
            .checked_mul(i128::from(factor))
            .and_then(Period::from_nanos)
            .map(Value::Period)
            .ok_or_else(overflow);
    }
    let (date, time) = period.split();
    let (years, months, days) = match date {
        Period::Date {
            years,
            months,
            days,
        } => (years, months, days),
        _ => (0, 0, 0),
    };
    let scale = |part: i32| part.checked_mul(factor).ok_or_else(overflow);
    let nanos = time
        .total_nanos()
        .unwrap_or(0)
        .checked_mul(i128::from(factor))
        .ok_or_else(overflow)?;
    Period::from_parts(scale(years)?, scale(months)?, scale(days)?, nanos)
        .map(Value::Period)
        .ok_or_else(overflow)
}

/// `-p`: every component negated, keeping the period's kind, so `-|PT0S|`
/// is `PT0S`.
pub(crate) fn negate_period(period: Period) -> Period {
    match period {
        Period::Date {
            years,
            months,
            days,
        } => Period::Date {
            years: years.saturating_neg(),
            months: months.saturating_neg(),
            days: days.saturating_neg(),
        },
        Period::Duration { .. } => period
            .total_nanos()
            .and_then(|total| Period::from_nanos(-total))
            .unwrap_or(period),
        Period::Combined {
            years,
            months,
            days,
            nanos,
        } => Period::Combined {
            years: years.saturating_neg(),
            months: months.saturating_neg(),
            days: days.saturating_neg(),
            nanos: nanos.saturating_neg(),
        },
    }
}

/// Adds total months (clamping the day) and then days, as `LocalDate.plus(Period)`.
fn add_date_period(date: lina_value::Date, period: Period) -> Option<lina_value::Date> {
    let Period::Date {
        years,
        months,
        days,
    } = period
    else {
        return Some(date);
    };
    let total_months = i64::from(years) * 12 + i64::from(months);
    let date = if total_months != 0 {
        date.checked_add(jiff::Span::new().try_months(total_months).ok()?)
            .ok()?
    } else {
        date
    };
    if days != 0 {
        date.checked_add(jiff::Span::new().try_days(i64::from(days)).ok()?)
            .ok()
    } else {
        Some(date)
    }
}

fn duration_span(seconds: i64, nanos: i32) -> Option<jiff::Span> {
    jiff::Span::new()
        .try_seconds(seconds)
        .ok()?
        .try_nanoseconds(i64::from(nanos))
        .ok()
}

/// A local date-time in a zone, moving forward over a gap. In an overlap
/// it takes the `preferred` offset when that is one of the two, else the
/// earlier offset.
pub(crate) fn resolve_local(
    local: lina_value::LocalDateTime,
    zone: &TimeZone,
    preferred: Option<lina_value::Offset>,
) -> Result<lina_value::Zoned> {
    temporal::zoned_from_local(local, zone, preferred)
        .map_err(|_| RuntimeError::arithmetic("the date or time is out of range"))
}

fn wrap_time(time: LocalTime, seconds: i64, nanos: i32) -> LocalTime {
    const DAY: i128 = 86_400 * 1_000_000_000;
    let total = i128::from(temporal::nanos_of_day(time))
        + i128::from(seconds) * 1_000_000_000
        + i128::from(nanos);
    let wrapped = total.rem_euclid(DAY) as i64;
    let second = wrapped / 1_000_000_000;
    LocalTime::new(
        (second / 3600) as i8,
        ((second % 3600) / 60) as i8,
        (second % 60) as i8,
        (wrapped % 1_000_000_000) as i32,
    )
    .unwrap_or(time)
}

/// `temporal - temporal`: the period between two values of the same kind.
/// A Date minus a Date is a period of days (`P74D`); date-times and times
/// give a duration (`PT26H`). Values of different kinds do not subtract.
pub(crate) fn between(left: &Value, right: &Value) -> Result<Value> {
    let invalid = || {
        RuntimeError::type_error(format!(
            "the operator `-` cannot subtract {} from {}",
            right.type_name(),
            left.type_name()
        ))
    };
    let overflow = || RuntimeError::arithmetic("the duration is out of range");
    let nanos = |total: i128| {
        Period::from_nanos(total)
            .map(Value::Period)
            .ok_or_else(overflow)
    };
    match (left.plain(), right.plain()) {
        // Two Dates are a period of days (`P10D`).
        (Value::Date(a), Value::Date(b)) => {
            let days = a.since(*b).map_err(|_| overflow())?.get_days();
            Ok(Value::Period(Period::days(days)))
        }
        (Value::DateTime(a), Value::DateTime(b)) => {
            nanos(a.timestamp().as_nanosecond() - b.timestamp().as_nanosecond())
        }
        (Value::LocalDateTime(a), Value::LocalDateTime(b)) => {
            let duration = a.duration_since(*b);
            nanos(duration.as_nanos())
        }
        (Value::LocalTime(a), Value::LocalTime(b)) => nanos(i128::from(
            temporal::nanos_of_day(*a) - temporal::nanos_of_day(*b),
        )),
        (Value::Time(a), Value::Time(b)) => nanos(a.utc_nanos() - b.utc_nanos()),
        _ => Err(invalid()),
    }
}

/// Translates a Lina regular expression into the `regex` crate's syntax
/// where they differ. Constructs the crate cannot run in linear time
/// (backreferences, lookaround, `\G`, possessive quantifiers) are kept:
/// [`lina_value::Pattern`] runs them on its backtracking engine.
pub fn translate_regex(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            // POSIX classes in Lina's regex syntax.
            Some('p') if chars.peek() == Some(&'{') => {
                let mut name = String::new();
                chars.next();
                for next in chars.by_ref() {
                    if next == '}' {
                        break;
                    }
                    name.push(next);
                }
                out.push_str(match name.as_str() {
                    "Alpha" => "[a-zA-Z]",
                    "Digit" => "[0-9]",
                    "Alnum" => "[a-zA-Z0-9]",
                    "Upper" => "[A-Z]",
                    "Lower" => "[a-z]",
                    "Punct" => "[!-/:-@\\[-`{-~]",
                    "Space" => "[\\t\\n\\x0B\\x0C\\r\\x20]",
                    "XDigit" => "[0-9a-fA-F]",
                    "ASCII" => "[\\x00-\\x7F]",
                    "javaLowerCase" => "\\p{Ll}",
                    "javaUpperCase" => "\\p{Lu}",
                    other => {
                        out.push_str("\\p{");
                        out.push_str(other);
                        out.push('}');
                        continue;
                    }
                });
            }
            // \Q…\E quoting.
            Some('Q') => {
                let mut literal = String::new();
                while let Some(next) = chars.next() {
                    if next == '\\' && chars.peek() == Some(&'E') {
                        chars.next();
                        break;
                    }
                    literal.push(next);
                }
                // Whitespace by its code, which verbose mode keeps.
                for ch in regex::escape(&literal).chars() {
                    if ch.is_whitespace() {
                        out.push_str(&format!("\\x{{{:X}}}", u32::from(ch)));
                    } else {
                        out.push(ch);
                    }
                }
            }
            // A space is written `\x20`: in verbose mode (`(?x)`) a plain
            // one is dropped, also in a class.
            Some('h') => out.push_str("[\\x20\\t]"),
            // The predefined classes and word boundaries are ASCII. The
            // bracket forms also work inside a class, as nested classes.
            Some('w') => out.push_str("[0-9A-Za-z_]"),
            Some('W') => out.push_str("[^0-9A-Za-z_]"),
            Some('d') => out.push_str("[0-9]"),
            Some('D') => out.push_str("[^0-9]"),
            Some('s') => out.push_str("[\\t\\n\\x0B\\x0C\\r\\x20]"),
            Some('S') => out.push_str("[^\\t\\n\\x0B\\x0C\\r\\x20]"),
            Some('b') => out.push_str("(?-u:\\b)"),
            Some('B') => out.push_str("(?-u:\\B)"),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Attaches `{format, locale}` metadata, as a value parsed with a format
/// keeps it (the JSON writer re-renders such a date with its format).
pub(crate) fn with_format_metadata(value: Value, options: &FormatOptions) -> Value {
    let mut entries = Vec::new();
    if let Some(format) = &options.format {
        entries.push((Key::new("format"), Value::string(format.as_str())));
    }
    if let Some(locale) = &options.locale {
        entries.push((Key::new("locale"), Value::string(locale.as_str())));
    }
    if entries.is_empty() {
        return value;
    }
    value.with_metadata(Object::from_entries(entries))
}

/// The error for a `unit` option the conversion does not know.
fn invalid_unit(unit: &str, expected: &str) -> RuntimeError {
    RuntimeError::coercion(format!("`{unit}` is not a valid unit here"))
        .with_help(format!("the `unit` option is {expected}"))
}

/// An epoch number as a UTC DateTime; the unit is `seconds` (default) or
/// `milliseconds`, and a fraction is dropped.
pub(crate) fn number_to_datetime(number: &Number, unit: Option<&str>) -> Result<lina_value::Zoned> {
    let out_of_range = || RuntimeError::arithmetic("the epoch value is out of range");
    let whole = number.trunc_i64_saturating();
    let timestamp = match unit {
        None | Some("seconds") => jiff::Timestamp::from_second(whole),
        Some("milliseconds") => jiff::Timestamp::from_millisecond(whole),
        Some(other) => {
            return Err(invalid_unit(other, "\"milliseconds\" or \"seconds\""));
        }
    }
    .map_err(|_| out_of_range())?;
    Ok(timestamp.to_zoned(TimeZone::UTC))
}

/// A DateTime as an epoch number in `seconds` (default) or `milliseconds`,
/// rounded down as `Instant.getEpochSecond` and `toEpochMilli` do.
pub(crate) fn datetime_to_number(zoned: &lina_value::Zoned, unit: Option<&str>) -> Result<Number> {
    let nanos = zoned.timestamp().as_nanosecond();
    let divisor: i128 = match unit {
        None | Some("seconds") => 1_000_000_000,
        Some("milliseconds") => 1_000_000,
        Some(other) => {
            return Err(invalid_unit(other, "\"milliseconds\" or \"seconds\""));
        }
    };
    let value = nanos.div_euclid(divisor);
    i64::try_from(value)
        .map(Number::from_i64)
        .map_err(|_| RuntimeError::arithmetic("the epoch value is out of range"))
}

/// A Period as a number, truncated. A date period counts in months (or
/// `years`); one with only days counts in days, and also converts to `weeks`
/// and the duration units, a day being 24 hours. A duration counts in seconds
/// (or `nanos`, `milliseconds`, `minutes`, `hours`, `days`, `weeks`). A
/// period with both months and days, or both date and time parts, has no
/// single number without a unit that fits it.
pub(crate) fn period_to_number(period: Period, unit: Option<&str>) -> Result<Number> {
    match period {
        Period::Combined { .. } => Err(RuntimeError::coercion(format!(
            "the period `{period}` has both date and time parts, so it has no single number"
        ))
        .with_help("convert its date and time parts separately")),
        Period::Date {
            years,
            months,
            days,
        } => {
            let total = i64::from(years) * 12 + i64::from(months);
            let calendar = total != 0;
            match unit {
                Some("months") => Ok(Number::from_i64(total)),
                Some("years") => Ok(Number::from_i64(total / 12)),
                None if days == 0 => Ok(Number::from_i64(total)),
                None if !calendar => Ok(Number::from_i64(i64::from(days))),
                None => Err(RuntimeError::coercion(format!(
                    "the period `{period}` has both months and days, so it has no single number"
                ))
                .with_help("give a unit: \"months\" counts the months and years only")),
                Some(
                    unit @ ("weeks" | "days" | "hours" | "minutes" | "seconds" | "milliseconds"
                    | "nanos"),
                ) if calendar => Err(RuntimeError::coercion(format!(
                    "cannot count the period `{period}` in {unit}: months and years have no fixed number of days"
                ))),
                Some(other) if calendar => Err(invalid_unit(other, "\"years\" or \"months\"")),
                // Only days: a day is 24 hours.
                Some(unit) => {
                    period_to_number(Period::seconds(i64::from(days) * 86_400), Some(unit))
                }
            }
        }
        Period::Duration { .. } => {
            // The stored seconds are rounded down; divide the total so that a
            // negative fraction truncates toward zero (`PT-1.5S` is -1).
            let total = period.total_nanos().unwrap_or(0);
            const SECOND: i128 = 1_000_000_000;
            let divisor = match unit {
                None | Some("seconds") => SECOND,
                Some("nanos") => 1,
                Some("milliseconds") => 1_000_000,
                Some("minutes") => 60 * SECOND,
                Some("hours") => 3600 * SECOND,
                Some("days") => 86_400 * SECOND,
                Some("weeks") => 7 * 86_400 * SECOND,
                Some(other) => {
                    return Err(invalid_unit(
                        other,
                        "\"nanos\", \"milliseconds\", \"seconds\", \"minutes\", \"hours\", \"days\" or \"weeks\"",
                    ));
                }
            };
            let value = total / divisor;
            Ok(i64::try_from(value)
                .map(Number::from_i64)
                .unwrap_or_else(|_| {
                    Number::from_decimal(value.to_string().parse().unwrap_or_default())
                }))
        }
    }
}

/// `dateTime >> zone`: the same instant seen in another zone. A
/// LocalDateTime is taken as UTC. `None` for other values.
pub(crate) fn shift_zone(value: &Value, zone: &TimeZone) -> Option<Value> {
    let timestamp = match value.plain() {
        Value::DateTime(zoned) => zoned.timestamp(),
        Value::LocalDateTime(local) => lina_value::Offset::UTC.to_timestamp(*local).ok()?,
        _ => return None,
    };
    Some(Value::datetime(timestamp.to_zoned(zone.clone())))
}

/// `dateTime as Number {unit}` (epoch seconds or milliseconds; a unit is
/// kept as metadata) and `period as Number {unit}` (months for date
/// periods, seconds or the unit for durations).
pub(crate) fn temporal_to_number(value: &Value, options: Option<&FormatOptions>) -> Result<Value> {
    let unit = options.and_then(|options| options.unit.as_deref());
    match value {
        Value::DateTime(zoned) => {
            let number = Value::Number(datetime_to_number(zoned, unit)?);
            Ok(match unit {
                Some(unit) => number.with_metadata(Object::from_entries(vec![(
                    Key::new("unit"),
                    Value::string(unit),
                )])),
                None => number,
            })
        }
        Value::Period(period) => period_to_number(*period, unit).map(Value::Number),
        other => Err(RuntimeError::coercion(format!(
            "cannot coerce {} to Number",
            other.type_name()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn period(text: &str) -> Period {
        Period::parse(text).unwrap()
    }

    fn zoned(text: &str, zone: &str) -> Value {
        let instant: jiff::Timestamp = text.parse().unwrap();
        Value::datetime(instant.to_zoned(TimeZone::get(zone).unwrap()))
    }

    #[test]
    fn a_negative_fraction_of_a_duration_truncates() {
        let number = |text: &str, unit: Option<&str>| {
            period_to_number(period(text), unit).unwrap().to_string()
        };
        assert_eq!(number("PT-1.5S", None), "-1");
        assert_eq!(number("PT1.5S", None), "1");
        assert_eq!(number("PT-0.0015S", Some("milliseconds")), "-1");
        assert_eq!(number("PT-90S", Some("minutes")), "-1");
        assert_eq!(number("PT-0.5S", Some("nanos")), "-500000000");
    }

    #[test]
    fn negating_keeps_the_kind_of_a_zero_period() {
        assert_eq!(negate_period(period("PT0S")), period("PT0S"));
        assert_eq!(negate_period(period("P0D")), period("P0D"));
        assert_eq!(negate_period(period("PT-1.5S")), period("PT1.5S"));
    }

    #[test]
    fn a_zero_period_of_the_wrong_kind_fails() {
        let date = Value::Date(jiff::civil::date(2024, 1, 1));
        let time = Value::LocalTime(jiff::civil::time(10, 0, 0, 0));
        assert!(add_period(&date, period("PT0S"), false).is_err());
        assert!(add_period(&date, period("PT0S"), true).is_err());
        assert!(add_period(&time, period("P0D"), false).is_err());
        assert!(add_period(&time, period("P0D"), true).is_err());
    }

    #[test]
    fn a_date_period_into_an_overlap_takes_the_earlier_offset() {
        let start = zoned("2024-11-04T06:30:00Z", "America/New_York");
        let moved = add_period(&start, period("P1D"), true).unwrap();
        assert_eq!(format!("{moved:?}"), "|2024-11-03T01:30:00-04:00|");
        // A zero period keeps the later offset of a time in the overlap.
        let later = zoned("2024-11-03T06:30:00Z", "America/New_York");
        let same = add_period(&later, period("P0D"), false).unwrap();
        assert_eq!(format!("{same:?}"), "|2024-11-03T01:30:00-05:00|");
    }
}
