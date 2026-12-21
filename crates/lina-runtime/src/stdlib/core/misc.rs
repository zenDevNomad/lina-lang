//! `lina::Core` functions that fit no other family: pairing, null handling,
//! identifiers, the calendar, and reading and writing data formats.

use lina_tree::Span;
use lina_value::{Key, Object, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::util::{arg_at, callback};
use crate::stdlib::util::{coerced_text, no_overload};

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        CORE,
        "zip",
        2,
        2,
        "zip(left: Array<T>, right: Array<R>): Array<Array<T | R>>",
        "Pairs items by position, stopping at the shorter array.",
        zip,
    )
    .example(
        r#"zip(["A1", "B2", "C3"], [2, 5])"#,
        r#"[["A1", 2], ["B2", 5]]"#,
    );
    r.func(
        CORE,
        "unzip",
        1,
        1,
        "unzip(items: Array<Array<T>>): Array<Array<T>>",
        "Splits pairs back into arrays, as many as the shortest item has. An item that is not an array fails.",
        unzip,
    )
    .example(
        r#"unzip([["A1", 2], ["B2", 5]])"#,
        r#"[["A1", "B2"], [2, 5]]"#,
    );
    r.func(
        CORE,
        "then",
        2,
        2,
        "then(value: T, callback: (value: T) -> R): R\nthen(value: Null, callback: (value: Nothing) -> Any): Null",
        "Calls the callback with the value; a null value gives null without calling it. The callback must take one argument, also for a null value: `then(null, null)` fails with `TypeMismatch`.",
        then,
    )
    .example(r#"[19.99, 5.01] then (prices) -> sum(prices)"#, r#"25"#);
    r.func(
        CORE,
        "onNull",
        2,
        2,
        "onNull(value: T | Null, callback: () -> R): T | R",
        "The callback's result when the value is null, else the value. The callback must be a function without parameters, also for a value that is not null: `onNull(\"a\", 2)` and `onNull(\"a\", (x) -> x)` fail with `TypeMismatch`. A constant after infix `onNull` is a compile error (`LC024`): write `x onNull () -> \"n/a\"`, or `x default \"n/a\"`.",
        on_null,
    )
    .example(r#"onNull(null, () -> "n/a")"#, r#""n/a""#);
    r.func(
        CORE,
        "uuid",
        0,
        0,
        "uuid(): String",
        "A random version-4 UUID: 122 random bits. Without a seed from the host, earlier values of the run do not give away the next one.",
        uuid,
    )
    .example_call(r#"sizeOf(uuid())"#)
    .effects(Effects::RANDOM);
    r.func(
        CORE,
        "isLeapYear",
        1,
        1,
        "isLeapYear(date: Date | DateTime | LocalDateTime): Boolean",
        "True when the date's year is a leap year.",
        is_leap_year,
    )
    .example(r#"isLeapYear(|2024-03-15|)"#, r#"true"#);
    r.func(
        CORE,
        "daysBetween",
        2,
        2,
        "daysBetween(from: Date, to: Date): Number",
        "Calendar days from one date to another.",
        days_between,
    )
    .example(r#"daysBetween(|2024-03-01|, |2024-03-15|)"#, r#"14"#);
    r.func(CORE, "read", 1, 3, "read(content: String | Binary, mime: String = \"application/lina\", properties: Object | Null = {}): Any", "Parses text or binary content in a data format. Null properties stand for `{}`.", read).example(r#"read("[19.99, 5.5]", "application/json")"#, r#"[19.99, 5.5]"#).effects(Effects::HOST);
    r.func(CORE, "write", 1, 3, "write(value: Any, mime: String = \"application/lina\", properties: Object | Null = {}): String | Binary", "Writes a value in a data format. Null properties stand for `{}`.", write).example(r#"write({sku: "A1", qty: 2}, "application/json", {indent: false})"#, r#""{\"sku\":\"A1\",\"qty\":2}" as String {mimeType: "application/json"}"#).effects(Effects::HOST);
    r.func(
        CORE,
        "readUrl",
        1,
        3,
        "readUrl(url: String, mime: String = \"application/lina\", properties: Object | Null = {}): Any",
        "Reads and parses a resource the host allows. Null properties stand for `{}`.",
        read_url,
    )
    .example_call(r#"readUrl("classpath://prices.json", "application/json")"#)
    .effects(Effects::HOST);
}

fn zip(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(left), Some(right)) = (arg_at(args, 0).items(), arg_at(args, 1).items()) else {
        return Err(no_overload("zip", args));
    };
    interp.check_len(left.len().min(right.len()))?;
    let mut out = Vec::with_capacity(left.len().min(right.len()));
    for (a, b) in left.iter().zip(right.iter()) {
        interp.tick(1)?;
        out.push(Value::array(vec![a, b]));
    }
    Ok(Value::array(out))
}

fn unzip(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(pairs) = arg_at(args, 0).items() else {
        return Err(no_overload("unzip", args));
    };
    let mut rows = Vec::new();
    for pair in pairs.iter() {
        interp.tick(1)?;
        match interp.items(&pair)? {
            Some(row) => rows.push(row),
            None => {
                return Err(RuntimeError::type_error(format!(
                    "every item of `unzip` must be an array, got {}",
                    crate::message::described(&pair)
                )));
            }
        }
    }
    // One column per index every row has: as many as the shortest row.
    let width = rows.iter().map(|row| row.len()).min().unwrap_or(0);
    Ok(Value::array(
        (0..width)
            .map(|column| {
                Value::array(
                    rows.iter()
                        .map(|row| row.get(column).cloned().unwrap_or(Value::Null))
                        .collect(),
                )
            })
            .collect(),
    ))
}

fn then(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    // The callback is checked also when the null value skips it.
    let callback = callback("then", args, 1, 1)?;
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    interp.call(callback, args.get(..1).unwrap_or_default(), span)
}

fn on_null(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    // The callback is checked also when a value that is not null skips
    // it.
    let callback = callback("onNull", args, 1, 0)?;
    if !arg_at(args, 0).is_null() {
        return Ok(arg_at(args, 0).clone());
    }
    interp.call(callback, &[], span)
}

fn uuid(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    let mut bytes = [0u8; 16];
    interp.random_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(Value::string(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )))
}

fn year_of(value: &Value) -> Option<i16> {
    Some(match value.plain() {
        Value::Date(date) => date.year(),
        Value::DateTime(value) => value.year(),
        Value::LocalDateTime(value) => value.year(),
        _ => return None,
    })
}

fn is_leap_year(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let year = year_of(arg_at(args, 0)).ok_or_else(|| no_overload("isLeapYear", args))?;
    let year = i32::from(year);
    Ok(Value::Bool(
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0,
    ))
}

fn date_of(value: &Value) -> Option<lina_value::Date> {
    match value.plain() {
        Value::Date(date) => Some(*date),
        // Text and date-times are not dates: `"2024-01-01" as Date` and
        // `now() as Date` are.
        _ => None,
    }
}

fn days_between(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(from), Some(to)) = (date_of(arg_at(args, 0)), date_of(arg_at(args, 1))) else {
        return Err(no_overload("daysBetween", args));
    };
    let days = from
        .until((jiff::Unit::Day, to))
        .map_err(|_| RuntimeError::arithmetic("the dates are out of range"))?
        .get_days();
    Ok(Value::from(i64::from(days)))
}

fn mime_and_properties(args: &[Value], name: &str) -> Result<(lina_value::Str, Object)> {
    let mime = match args.get(1) {
        None => "application/lina".into(),
        Some(value) => coerced_text(value).ok_or_else(|| no_overload(name, args))?,
    };
    let properties = match args.get(2).map(Value::plain) {
        None | Some(Value::Null) => Object::new(),
        Some(Value::Object(object)) => object.clone(),
        Some(_) => return Err(no_overload(name, args)),
    };
    Ok((mime, properties))
}

fn read(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Err(no_overload("read", args));
    }
    let (mime, properties) = mime_and_properties(args, "read")?;
    let host = interp.options().host.clone();
    host.read(
        arg_at(args, 0),
        &mime,
        &properties,
        &interp.options().limits,
        interp.watch(),
    )
}

fn write(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (mime, properties) = mime_and_properties(args, "write")?;
    let host = interp.options().host.clone();
    let written = host.write(
        arg_at(args, 0),
        &mime,
        &properties,
        &interp.options().limits,
        interp.watch(),
    )?;
    // Written text remembers its MIME type.
    Ok(match written {
        Value::String(_) => written.with_metadata(Object::from_entries(vec![(
            Key::new("mimeType"),
            Value::string(canonical_mime(&mime)),
        )])),
        other => other,
    })
}

/// The MIME type of a format named by its short id (`json`).
fn canonical_mime(mime: &str) -> &str {
    match mime {
        "json" => "application/json",
        "xml" => "application/xml",
        "csv" => "application/csv",
        "yaml" => "application/yaml",
        "lina" => "application/lina",
        "text" => "text/plain",
        "urlencoded" => "application/x-www-form-urlencoded",
        "multipart" => "multipart/form-data",
        "properties" => "text/x-java-properties",
        "binary" => "application/octet-stream",
        other => other,
    }
}

fn read_url(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let url = coerced_text(arg_at(args, 0)).ok_or_else(|| no_overload("readUrl", args))?;
    let mime = match args.get(1) {
        None => None,
        Some(value) => Some(coerced_text(value).ok_or_else(|| no_overload("readUrl", args))?),
    };
    let properties = match args.get(2).map(Value::plain) {
        None | Some(Value::Null) => Object::new(),
        Some(Value::Object(object)) => object.clone(),
        Some(_) => return Err(no_overload("readUrl", args)),
    };
    let host = interp.options().host.clone();
    host.check_privilege(crate::Privilege::Resource)?;
    host.read_url(
        &url,
        mime.as_deref(),
        &properties,
        &interp.options().limits,
        interp.watch(),
    )
}
