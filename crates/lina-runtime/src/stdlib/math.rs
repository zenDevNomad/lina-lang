//! `lina::util::Math`: trigonometry, logarithms and angle conversion.
//!
//! The trigonometric functions and logarithms compute in binary floating
//! point with the fdlibm algorithms, so results are the same to the last
//! digit on every platform. An argument outside the range of a double is a
//! numeric overflow; `null` is only for the arguments outside a function's
//! domain (`asin(2)`, `log10(0)`). The angle conversions compute in decimal
//! arithmetic with π to 50 digits and round to 34 significant digits, as
//! `/` does, so every digit they print is right.

use std::str::FromStr;

use lina_tree::Span;
use lina_value::{BigDecimal, Number, Value};

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::numbers::expecting;
use crate::stdlib::util::arg_at;

pub(crate) const MODULE: &str = "lina::util::Math";

/// π to 34 significant digits, the precision of `/`: the value of `PI`.
const PI_TEXT: &str = "3.141592653589793238462643383279503";
/// π to 50 fractional digits, for the angle conversions: their results have
/// 34 significant digits, all of them right.
const PI_PRECISE_TEXT: &str = "3.14159265358979323846264338327950288419716939937510";
/// e to 34 significant digits, the precision of `/`: the value of `E`.
const E_TEXT: &str = "2.718281828459045235360287471352662";

/// The value of the constant `PI`.
pub(crate) fn pi() -> Number {
    constant(PI_TEXT)
}

/// The value of the constant `E`.
pub(crate) fn e() -> Number {
    constant(E_TEXT)
}

fn constant(text: &str) -> Number {
    BigDecimal::from_str(text)
        .map(Number::from_decimal)
        .unwrap_or(Number::ZERO)
}

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.constant(
        MODULE,
        "PI",
        "Number",
        "π, the ratio of a circle's circumference to its diameter, to 34 significant digits, the precision of `/`.",
        || Value::Number(pi()),
    )
    .example("Math::PI", "3.141592653589793238462643383279503");
    r.constant(
        MODULE,
        "E",
        "Number",
        "Euler's number e, the base of the natural logarithm, to 34 significant digits, the precision of `/`.",
        || Value::Number(e()),
    )
    .example("Math::E", "2.718281828459045235360287471352662");
    let unary: [(
        &'static str,
        &'static str,
        &'static str,
        crate::registry::BuiltinFn,
    ); 10] = [
        (
            "acos",
            "acos(angle: Number): Number | NaN",
            "The arc cosine, in radians; null outside -1..1.",
            acos,
        ),
        (
            "asin",
            "asin(angle: Number): Number | NaN",
            "The arc sine, in radians; null outside -1..1.",
            asin,
        ),
        (
            "atan",
            "atan(angle: Number): Number",
            "The arc tangent, in radians.",
            atan,
        ),
        (
            "cos",
            "cos(angle: Number): Number",
            "The cosine of an angle in radians.",
            cos,
        ),
        (
            "sin",
            "sin(angle: Number): Number",
            "The sine of an angle in radians.",
            sin,
        ),
        (
            "tan",
            "tan(angle: Number): Number",
            "The tangent of an angle in radians.",
            tan,
        ),
        (
            "log10",
            "log10(a: Number): Number | NaN",
            "The base-10 logarithm; null for zero and negatives.",
            log10,
        ),
        (
            "logn",
            "logn(a: Number): Number | NaN",
            "The natural logarithm; null for zero and negatives.",
            logn,
        ),
        (
            "toDegrees",
            "toDegrees(angrad: Number): Number",
            "Converts radians to degrees, in decimal arithmetic: `angrad × 180 / π`, rounded to 34 significant digits as `/` rounds.",
            to_degrees,
        ),
        (
            "toRadians",
            "toRadians(angdeg: Number): Number",
            "Converts degrees to radians, in decimal arithmetic: `angdeg × π / 180`, rounded to 34 significant digits as `/` rounds.",
            to_radians,
        ),
    ];
    for (name, signature, doc, imp) in unary {
        r.func(MODULE, name, 1, 1, signature, doc, imp);
    }
    // Examples of the builtins registered in the loops above.
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"acos"#) {
        builtin.example(r#"Math::acos(1)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"asin"#) {
        builtin.example(r#"Math::asin(0)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"atan"#) {
        builtin.example(r#"Math::atan(0)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"cos"#) {
        builtin.example(r#"Math::cos(0)"#, r#"1"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"log10"#) {
        builtin.example(r#"Math::log10(1000)"#, r#"3"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"logn"#) {
        builtin.example(r#"Math::logn(1)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"sin"#) {
        builtin.example(r#"Math::sin(0)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"tan"#) {
        builtin.example(r#"Math::tan(0)"#, r#"0"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"toDegrees"#) {
        builtin.example(
            r#"Math::toDegrees(1)"#,
            r#"57.29577951308232087679815481410517"#,
        );
    }
    if let Some(builtin) = r.get_mut(r#"lina::util::Math"#, r#"toRadians"#) {
        builtin.example(
            r#"Math::toRadians(180)"#,
            r#"3.141592653589793238462643383279503"#,
        );
    }
}

/// A Number argument; text is not one (`"3" as Number` is).
fn number(value: &Value) -> Result<Number> {
    match value.plain() {
        Value::Number(number) => Ok(number.clone()),
        _ => Err(expecting("Number", value).for_argument()),
    }
}

/// Applies a floating point function to an argument in the range of a
/// double. NaN and infinite results, which only arguments outside the
/// function's domain give, are null marked (`null as Null {NaN: true, inf:
/// "negative"}`), which the YAML writer prints as `.NaN` and `-.inf`.
fn float(args: &[Value], apply: fn(f64) -> f64) -> Result<Value> {
    let value = apply(number(arg_at(args, 0))?.to_f64_in_range()?);
    if let Some(number) = Number::from_f64(value) {
        return Ok(Value::Number(number));
    }
    let mut metadata = vec![(lina_value::Key::new("NaN"), Value::Bool(true))];
    if value.is_infinite() {
        let side = if value < 0.0 { "negative" } else { "positive" };
        metadata.push((lina_value::Key::new("inf"), Value::string(side)));
    }
    Ok(Value::Null.with_metadata(lina_value::Object::from_entries(metadata)))
}

fn acos(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::acos)
}

fn asin(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::asin)
}

fn atan(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::atan)
}

fn cos(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::cos)
}

fn sin(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::sin)
}

fn tan(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::tan)
}

fn log10(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::log10)
}

fn logn(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    float(args, libm::log)
}

/// `angle * 180 / π`, the division rounding once to 34 digits.
fn to_degrees(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(degrees(&number(arg_at(args, 0))?)?))
}

/// `angle * π / 180`, the division rounding once to 34 digits.
fn to_radians(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(radians(&number(arg_at(args, 0))?)?))
}

fn degrees(angle: &Number) -> Result<Number> {
    let scaled = angle.mul(&Number::from_i64(180))?;
    Ok(scaled.div(&constant(PI_PRECISE_TEXT))?)
}

fn radians(angle: &Number) -> Result<Number> {
    let scaled = angle.mul(&constant(PI_PRECISE_TEXT))?;
    Ok(scaled.div(&Number::from_i64(180))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Number {
        Number::parse(text).unwrap()
    }

    #[test]
    fn angle_conversions_round_to_34_correct_digits() {
        let degrees = |text| degrees(&n(text)).unwrap().to_canonical_string();
        let radians = |text| radians(&n(text)).unwrap().to_canonical_string();
        assert_eq!(degrees("1"), "57.29577951308232087679815481410517");
        // PI has the precision of the conversions, so they undo each other.
        let pi_text = pi().to_canonical_string();
        // Exactly 180, in the canonical form of a quotient (dyn.numbers).
        assert_eq!(degrees(pi_text.as_str()), "1.8E+2");
        assert_eq!(radians("180"), pi_text);
        assert_eq!(degrees("0"), "0");
        assert_eq!(radians("1"), "0.01745329251994329576923690768488613");
        assert_eq!(radians("180"), "3.141592653589793238462643383279503");
        assert_eq!(radians("-90"), "-1.570796326794896619231321691639751");
        assert_eq!(
            e().to_canonical_string(),
            "2.718281828459045235360287471352662"
        );
    }

    #[test]
    fn floating_point_arguments_stay_in_the_range_of_a_double() {
        let call = |apply: fn(f64) -> f64, text: &str| {
            float(&[Value::Number(n(text))], apply).map_err(|error| error.code())
        };
        for text in ["1E+400", "1E-400", "-1E+309", "1E-310"] {
            assert_eq!(call(libm::log10, text), Err("LR003"), "{text}");
            assert_eq!(call(libm::sin, text), Err("LR003"), "{text}");
        }
        assert_eq!(call(libm::log10, "1E+300"), Ok(Value::Number(n("300"))));
        // Outside the domain: null.
        assert!(call(libm::log10, "0").unwrap().is_null());
        assert!(call(libm::log, "-1E+400").is_err());
        assert!(call(libm::asin, "2").unwrap().is_null());
    }
}
