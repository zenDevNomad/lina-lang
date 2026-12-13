//! `lina::core::Numbers`: integers in binary, hexadecimal and other radixes.

use lina_tree::Span;
use lina_value::{Number, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{coerced_text, no_overload};

pub(crate) const MODULE: &str = "lina::core::Numbers";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "fromBinary",
        1,
        1,
        "fromBinary(binaryText: String): Number\nfromBinary(binaryText: Null): Null",
        "Reads a binary integer such as `\"101\"`.",
        from_binary,
    )
    .example(r#"Numbers::fromBinary("1011")"#, r#"11"#);
    r.func(
        MODULE,
        "fromHex",
        1,
        1,
        "fromHex(hexText: String): Number\nfromHex(hexText: Null): Null",
        "Reads a hexadecimal integer such as `\"ff\"`, in either case.",
        from_hex,
    )
    .example(r#"Numbers::fromHex("FF")"#, r#"255"#);
    r.func(
        MODULE,
        "fromRadixNumber",
        2,
        2,
        "fromRadixNumber(numberText: String, radix: Number): Number",
        "Reads an integer written in the given radix (2 to 36).",
        from_radix_number,
    )
    .example(r#"Numbers::fromRadixNumber("zz", 36)"#, r#"1295"#);
    r.func(
        MODULE,
        "toBinary",
        1,
        1,
        "toBinary(number: Number): String\ntoBinary(number: Null): Null",
        "Writes an integer in binary.",
        to_binary,
    )
    .example(r#"Numbers::toBinary(10)"#, r#""1010""#);
    r.func(
        MODULE,
        "toHex",
        1,
        1,
        "toHex(number: Number): String\ntoHex(number: Null): Null",
        "Writes an integer in lowercase hexadecimal.",
        to_hex,
    )
    .example(r#"Numbers::toHex(255)"#, r#""ff""#);
    r.func(
        MODULE,
        "toRadixNumber",
        2,
        2,
        "toRadixNumber(number: Number, radix: Number): String",
        "Writes an integer in the given radix (2 to 36).",
        to_radix_number,
    )
    .example(r#"Numbers::toRadixNumber(255, 8)"#, r#""377""#);
}

/// The message for a value that is not of the expected type.
pub(crate) fn expecting(ty: &str, value: &Value) -> RuntimeError {
    crate::message::mismatch(ty, value)
}

/// A Number argument; text is not one (`"3" as Number` is).
fn number_param(value: &Value) -> Result<Number> {
    match value.plain() {
        Value::Number(number) => Ok(number.clone()),
        _ => Err(expecting("Number", value).for_argument()),
    }
}

/// A String argument; Numbers and other simple values are written as text.
fn text_param(value: &Value) -> Result<String> {
    coerced_text(value).ok_or_else(|| expecting("String", value).for_argument())
}

/// How a message names numbers written in a radix.
fn radix_name(radix: u32) -> String {
    match radix {
        2 => "binary".to_owned(),
        8 => "octal".to_owned(),
        10 => "decimal".to_owned(),
        16 => "hexadecimal".to_owned(),
        other => format!("base-{other}"),
    }
}

/// Parses an integer written in `radix` (2 to 36), with an optional sign.
/// A radix argument: a whole number from 2 to 36, or an error.
fn radix_arg(value: &Value) -> Result<u32> {
    let radix = number_param(value)?;
    let whole = crate::stdlib::util::whole_number(&radix, "radix")?;
    u32::try_from(whole)
        .ok()
        .filter(|radix| (2..=36).contains(radix))
        .ok_or_else(|| {
            crate::message::invalid_argument(format!("the radix {radix} is out of range"))
                .with_help("a radix is a whole number from 2 to 36")
        })
}

fn parse_radix(text: &str, radix: u32) -> Result<Number> {
    let digits = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('+'))
        .unwrap_or(text);
    let not_a_number = |why: String| {
        let shown = if text.is_empty() {
            "the empty string".to_owned()
        } else {
            format!("`{}`", crate::message::cut(text))
        };
        crate::message::invalid_argument(format!(
            "{shown} is not a {} number{why}",
            radix_name(radix)
        ))
    };
    if digits.is_empty() {
        return Err(not_a_number(": it has no digits".to_owned()));
    }
    match Number::parse_radix(text, radix) {
        // Text is read exactly, so a number beyond the bounds of a result
        // is an overflow, as one computed is.
        Some(number) => Ok(number.bounded()?),
        None => match digits.chars().find(|ch| !ch.is_digit(radix)) {
            Some(ch) => Err(not_a_number(format!(
                ": `{ch}` is not a {} digit",
                radix_name(radix)
            ))),
            // Only a number with too many digits fails otherwise.
            None => Err(lina_value::ArithmeticError::Overflow.into()),
        },
    }
}

fn from_radix_text(args: &[Value], radix: u32) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let text = text_param(arg_at(args, 0))?;
    parse_radix(&text, radix).map(Value::Number)
}

fn from_binary(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    from_radix_text(args, 2)
}

fn from_hex(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    from_radix_text(args, 16)
}

fn from_radix_number(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let text = text_param(arg_at(args, 0))?;
    let radix = radix_arg(arg_at(args, 1))?;
    parse_radix(&text, radix).map(Value::Number)
}

fn to_radix(value: &Value, radix: u32) -> Result<Value> {
    let number = number_param(value)?;
    number
        .to_radix_string(radix)
        .map(Value::string)
        .ok_or_else(|| {
            RuntimeError::arithmetic(format!(
                "cannot write {} as a {} number: it is not a whole number",
                number.to_canonical_string(),
                radix_name(radix)
            ))
        })
}

fn to_binary(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    to_radix(arg_at(args, 0), 2)
}

fn to_hex(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    to_radix(arg_at(args, 0), 16)
}

fn to_radix_number(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if args.len() < 2 {
        return Err(no_overload("toRadixNumber", args));
    }
    // A radix out of range is an error, as for `fromRadixNumber`.
    let radix = radix_arg(arg_at(args, 1))?;
    to_radix(arg_at(args, 0), radix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_errors_name_the_problem() {
        let message = |text: &str, radix: u32| parse_radix(text, radix).unwrap_err().message;
        assert_eq!(
            message("", 16),
            "the empty string is not a hexadecimal number: it has no digits"
        );
        assert_eq!(
            message("0x1F", 16),
            "`0x1F` is not a hexadecimal number: `x` is not a hexadecimal digit"
        );
        assert_eq!(
            message("12g4", 16),
            "`12g4` is not a hexadecimal number: `g` is not a hexadecimal digit"
        );
        let radix = |value: i64| radix_arg(&Value::from(value)).map_err(|error| error.message);
        assert_eq!(radix(37).unwrap_err(), "the radix 37 is out of range");
        assert_eq!(radix(1).unwrap_err(), "the radix 1 is out of range");
        assert_eq!(radix(36), Ok(36));
        assert_eq!(
            radix_arg(&Value::Number(Number::parse("2.5").unwrap()))
                .unwrap_err()
                .message,
            "the radix must be a whole number, got 2.5"
        );
        assert_eq!(parse_radix("-17", 8).unwrap().to_canonical_string(), "-15");
        // Past 100,000 decimal digits the text is an overflow, refused
        // before it is parsed; leading zeros do not count.
        let long = "1".repeat(1_000_000);
        assert_eq!(
            parse_radix(&long, 10).unwrap_err().message,
            "numeric overflow"
        );
        assert_eq!(
            parse_radix(&long, 2).unwrap_err().message,
            "numeric overflow"
        );
        let padded = format!("{}1", "0".repeat(1_000_000));
        assert_eq!(parse_radix(&padded, 16).unwrap().to_canonical_string(), "1");
    }
}
