//! `lina::Core` number functions.

use std::cmp::Ordering;

use lina_tree::Span;
use lina_value::{Items, Number, RoundingMode, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::Streaming;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{function, index_value, no_overload, whole_number};
use crate::stream::FoldKind;

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        CORE,
        "abs",
        1,
        1,
        "abs(number: Number): Number",
        "The absolute value.",
        abs,
    )
    .example(r#"abs(-42.5)"#, r#"42.5"#);
    r.func(
        CORE,
        "ceil",
        1,
        1,
        "ceil(number: Number): Number",
        "Rounds up to an integer.",
        ceil,
    )
    .example(r#"ceil(19.01)"#, r#"20"#);
    r.func(
        CORE,
        "floor",
        1,
        1,
        "floor(number: Number): Number",
        "Rounds down to an integer.",
        floor,
    )
    .example(r#"floor(19.99)"#, r#"19"#);
    r.func(
        CORE,
        "round",
        1,
        1,
        "round(number: Number): Number",
        "Rounds to the nearest integer; halves round away from zero.",
        round,
    )
    .example(r#"round(2.5)"#, r#"3"#);
    r.func(
        CORE,
        "sqrt",
        1,
        1,
        "sqrt(number: Number): Number",
        "The square root, computed in binary floating point; a value outside the range of a double fails with numeric overflow.",
        sqrt,
    )
    .example(r#"sqrt(144)"#, r#"12"#);
    r.func(
        CORE,
        "pow",
        2,
        2,
        "pow(base: Number, power: Number): Number",
        "Raises a number to a power: exactly for a non-negative integer power, in binary floating point for a fractional one (which may be negative); a negative integer power fails.",
        pow,
    )
    .example(r#"pow(2, 10)"#, r#"1024"#);
    r.func(
        CORE,
        "mod",
        2,
        2,
        "mod(dividend: Number, divisor: Number): Number",
        "The remainder, with the sign of the dividend.",
        modulo,
    )
    .example(r#"-17 mod 5"#, r#"-2"#);
    r.func(
        CORE,
        "sum",
        1,
        1,
        "sum(values: Array<Number>): Number",
        "The sum of the numbers, added left to right from the first; a sum has no source text, even of one number.",
        sum,
    )
    .example(r#"sum([19.99, 5.01, 10])"#, r#"35"#)
    .streams(Streaming::Fold(FoldKind::Sum));
    r.func(
        CORE,
        "avg",
        1,
        1,
        "avg(values: Array<Number>): Number",
        "The average of the numbers: `0` plus each number in turn, divided by the count with `/`, so the result has the scale `/` gives.",
        avg,
    )
    .example(r#"avg([10, 20, 45])"#, r#"25"#)
    .streams(Streaming::Fold(FoldKind::Avg));
    r.func(
        CORE,
        "max",
        1,
        1,
        "max(values: Array<T <: Comparable>): T | Null",
        "The largest item, compared as `<` does. Every item must have an order, also a single one: `max([null])` fails.",
        max,
    )
    .example(r#"max([19.99, 5.5, 42])"#, r#"42"#);
    r.func(
        CORE,
        "min",
        1,
        1,
        "min(values: Array<T <: Comparable>): T | Null",
        "The smallest item, compared as `<` does. Every item must have an order, also a single one: `min([null])` fails.",
        min,
    )
    .example(r#"min([19.99, 5.5, 42])"#, r#"5.5"#);
    r.func(
        CORE,
        "maxBy",
        2,
        2,
        "maxBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): T | Null",
        "The item with the largest criteria result, compared as `<` does; the criteria gets the item and its index, as `orderBy`'s does. Every criteria result must have an order, also that of a single item.",
        max_by,
    )
    .example(
        r#"[{sku: "A1", qty: 2}, {sku: "B2", qty: 9}] maxBy $.qty"#,
        r#"{sku: "B2", qty: 9}"#,
    )
    .streams(Streaming::Fold(FoldKind::MaxBy));
    r.func(
        CORE,
        "minBy",
        2,
        2,
        "minBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): T | Null",
        "The item with the smallest criteria result, compared as `<` does; the criteria gets the item and its index, as `orderBy`'s does. Every criteria result must have an order, also that of a single item.",
        min_by,
    )
    .example(
        r#"[{sku: "A1", qty: 2}, {sku: "B2", qty: 9}] minBy $.qty"#,
        r#"{sku: "A1", qty: 2}"#,
    )
    .streams(Streaming::Fold(FoldKind::MinBy));
    r.func(
        CORE,
        "isDecimal",
        1,
        1,
        "isDecimal(number: Number): Boolean",
        "True when the number has a fractional part.",
        is_decimal,
    )
    .example(r#"isDecimal(19.99)"#, r#"true"#);
    r.func(
        CORE,
        "isInteger",
        1,
        1,
        "isInteger(number: Number): Boolean",
        "True when the number has no fractional part.",
        is_integer,
    )
    .example(r#"isInteger(42.0)"#, r#"true"#);
    r.func(
        CORE,
        "isEven",
        1,
        1,
        "isEven(number: Number): Boolean",
        "True for even integers.",
        is_even,
    )
    .example(r#"isEven(42)"#, r#"true"#);
    r.func(
        CORE,
        "isOdd",
        1,
        1,
        "isOdd(number: Number): Boolean",
        "True for numbers that are not even.",
        is_odd,
    )
    .example(r#"isOdd(7)"#, r#"true"#);
    r.func(
        CORE,
        "random",
        0,
        0,
        "random(): Number",
        "A pseudo-random number between 0 and 1.",
        random,
    )
    .example_call(r#"random() < 1"#)
    .effects(Effects::RANDOM);
    r.func(
        CORE,
        "randomInt",
        1,
        1,
        "randomInt(upperBound: Number): Number",
        "A pseudo-random integer from 0 below the bound, a whole number of at least 1; every integer below it is equally likely, whatever its size.",
        random_int,
    )
    .example_call(r#"randomInt(6) < 6"#)
    .effects(Effects::RANDOM);
}

/// A Number argument; text is not one (`"3" as Number` is).
fn number(value: &Value) -> Option<Number> {
    match value.plain() {
        Value::Number(number) => Some(number.clone()),
        _ => None,
    }
}

fn number_arg(args: &[Value], name: &str) -> Result<Number> {
    number(arg_at(args, 0)).ok_or_else(|| no_overload(name, args))
}

fn abs(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(number_arg(args, "abs")?.abs()))
}

fn integral(number: &Number, mode: RoundingMode) -> Number {
    if number.is_float() {
        let value = number.to_f64();
        let rounded = match mode {
            RoundingMode::Ceiling => value.ceil(),
            RoundingMode::Floor => value.floor(),
            _ => value.round(),
        };
        return Number::from_f64(rounded)
            .unwrap_or(Number::ZERO)
            .round_to_scale(0, RoundingMode::Down);
    }
    number.round_to_scale(0, mode)
}

fn ceil(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(integral(
        &number_arg(args, "ceil")?,
        RoundingMode::Ceiling,
    )))
}

fn floor(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(integral(
        &number_arg(args, "floor")?,
        RoundingMode::Floor,
    )))
}

fn round(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Number(integral(
        &number_arg(args, "round")?,
        RoundingMode::HalfUp,
    )))
}

fn sqrt(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let value = number_arg(args, "sqrt")?;
    if value.is_negative() {
        return Err(RuntimeError::arithmetic(format!(
            "cannot take the square root of the negative number {}",
            value.to_canonical_string()
        )));
    }
    // Computed in binary floating point: a value outside the range of a
    // double is a numeric overflow.
    let root = value.to_f64_in_range()?.sqrt();
    // Exact squares print as integers (sqrt(9) is 3).
    Number::from_f64(root)
        .map(|number| {
            if root.fract() == 0.0 {
                number.round_to_scale(0, RoundingMode::Down)
            } else {
                number
            }
        })
        .map(Value::Number)
        .ok_or_else(|| RuntimeError::arithmetic("the square root is not a finite number"))
}

fn pow(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(base), Some(power)) = (number(arg_at(args, 0)), number(arg_at(args, 1))) else {
        return Err(no_overload("pow", args));
    };
    if power.is_integer() && !power.is_float() && power.is_negative() {
        return Err(RuntimeError::arithmetic(format!(
            "cannot raise {} to the negative integer power {power}",
            base.to_canonical_string()
        ))
        .with_help(format!("write `1 / pow(x, {})` instead", power.neg())));
    }
    let result = base.pow(&power)?;
    // Fractional powers go through floating point; integral results print as integers.
    if result.is_float() && result.is_integer() {
        return Ok(Value::Number(result.round_to_scale(0, RoundingMode::Down)));
    }
    Ok(Value::Number(result))
}

fn modulo(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(dividend), Some(divisor)) = (number(arg_at(args, 0)), number(arg_at(args, 1))) else {
        return Err(no_overload("mod", args));
    };
    Ok(Value::Number(dividend.rem(&divisor)?))
}

/// Sum starts with the first value, avg with zero. Keep that distinction
/// for decimals whose scale affects the result of division.
fn total(
    interp: &mut Interp<'_>,
    args: &[Value],
    name: &str,
    initial: Option<Number>,
) -> Result<(Number, usize)> {
    let items = arg_at(args, 0)
        .items()
        .ok_or_else(|| no_overload(name, args))?;
    let count = items.len();
    interp.check_len(count)?;
    match items {
        Items::Range(range) => {
            interp.tick_range(count)?;
            Ok((range.sum(), count))
        }
        Items::Array(values) => {
            // Validate first so a bad item or a limit takes precedence
            // over expensive arithmetic. A checked integer sum can be
            // accumulated during this pass. If any operand needs
            // decimals or a wider sum, retain the original addition order.
            let mut integer = initial.as_ref().map_or(Some(0i64), Number::small_integer);
            for item in values {
                interp.tick(1)?;
                let Some(number) = item.as_number() else {
                    return Err(crate::message::mismatch("Number", item));
                };
                if let Some(sum) = integer {
                    integer = number.small_integer().and_then(|n| sum.checked_add(n));
                }
            }
            if let Some(sum) = integer {
                return Ok((Number::from_i64(sum), count));
            }
            let mut numbers = values.iter().filter_map(Value::as_number);
            let mut sum =
                initial.unwrap_or_else(|| numbers.next().map_or(Number::ZERO, Number::canonical));
            for value in numbers {
                let work = sum.heap_bytes().saturating_add(value.heap_bytes());
                if work != 0 {
                    interp.work(work)?;
                }
                sum = sum.add(value)?;
            }
            Ok((sum, count))
        }
    }
}

fn sum(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (sum, _) = total(interp, args, "sum", None)?;
    Ok(Value::Number(sum))
}

fn avg(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (sum, count) = total(interp, args, "avg", Some(Number::ZERO))?;
    if count == 0 {
        return Err(
            RuntimeError::arithmetic("cannot take the average of an empty array")
                .with_kind_label(crate::error::kind::DIVISION_BY_ZERO),
        );
    }
    Ok(Value::Number(sum.div(&Number::from_usize(count))?))
}

/// Whether the item measured by `key` replaces the best so far, for
/// `max`/`min` and their `By` forms. They compare as `<` does, so Null,
/// Arrays and Objects fail as they do there.
pub(crate) fn extreme_replaces(key: &Value, best: Option<&Value>, want: Ordering) -> Result<bool> {
    match best {
        None => Ok(true),
        Some(current) => Ok(crate::ops::compare(key, current)? == want),
    }
}

fn extreme(interp: &mut Interp<'_>, args: &[Value], name: &str, want: Ordering) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Err(crate::message::mismatch("Array", &lina_value::NULL));
    }
    let items = arg_at(args, 0)
        .items()
        .ok_or_else(|| no_overload(name, args))?;
    if let Items::Range(range) = items {
        interp.tick_range(range.len())?;
        // Ranges are inclusive and nonempty. Use the iterator's last
        // representable index even when its count exceeds usize.
        let index = if range.start.cmp(&range.end) == want {
            0
        } else {
            range.len().saturating_sub(1)
        };
        return items
            .get(index)
            .ok_or_else(|| RuntimeError::internal("missing range endpoint"));
    }
    let mut best: Option<Value> = None;
    for item in items.iter() {
        interp.tick(1)?;
        if extreme_replaces(&item, best.as_ref(), want)? {
            best = Some(item);
        }
    }
    if let (1, Some(item)) = (items.len(), &best) {
        crate::ops::check_ordered(item, "compare")?;
    }
    Ok(best.unwrap_or(Value::Null))
}

fn max(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    extreme(interp, args, "max", Ordering::Greater)
}

fn min(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    extreme(interp, args, "min", Ordering::Less)
}

fn extreme_by(
    interp: &mut Interp<'_>,
    args: &[Value],
    span: Span,
    name: &str,
    want: Ordering,
) -> Result<Value> {
    let criteria = function(args, 1, name)?;
    let Some(items) = arg_at(args, 0).items() else {
        return Err(crate::message::mismatch("Array", arg_at(args, 0)));
    };
    // Each item is compared with the best so far, the item first; the
    // second one is measured before the first.
    let mut best: Option<(Value, Value)> = None;
    let mut keys: Vec<Option<Value>> = vec![None; items.len().min(2)];
    if items.len() >= 2 {
        let second = items.get(1).unwrap_or(Value::Null);
        interp.tick(1)?;
        let key = interp.call(criteria, &[second, index_value(1)], span)?;
        if let Some(slot) = keys.get_mut(1) {
            *slot = Some(key);
        }
    }
    for (index, item) in items.iter().enumerate() {
        interp.tick(1)?;
        let key = match keys.get_mut(index).and_then(Option::take) {
            Some(key) => key,
            None => interp.call(criteria, &[item.clone(), index_value(index)], span)?,
        };
        if extreme_replaces(&key, best.as_ref().map(|(current, _)| current), want)? {
            best = Some((key, item));
        }
    }
    if let (1, Some((key, _))) = (items.len(), &best) {
        crate::ops::check_ordered(key, "compare")?;
    }
    Ok(best.map(|(_, item)| item).unwrap_or(Value::Null))
}

fn max_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    extreme_by(interp, args, span, "maxBy", Ordering::Greater)
}

fn min_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    extreme_by(interp, args, span, "minBy", Ordering::Less)
}

fn is_decimal(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Bool(!number_arg(args, "isDecimal")?.is_integer()))
}

fn is_integer(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Bool(number_arg(args, "isInteger")?.is_integer()))
}

fn even(number: &Number) -> bool {
    number.is_integer()
        && number
            .rem(&Number::from_i64(2))
            .is_ok_and(|rem| rem.is_zero())
}

fn is_even(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Bool(even(&number_arg(args, "isEven")?)))
}

fn is_odd(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Bool(!even(&number_arg(args, "isOdd")?)))
}

fn random(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Number::from_f64(interp.random())
        .map(Value::Number)
        .ok_or_else(|| RuntimeError::internal("random produced a non-finite number"))
}

fn random_int(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // No integer lies from 0 below a bound under 1, so such a bound fails,
    // as a fractional one does.
    let bound = number_arg(args, "randomInt")?;
    if whole_number(&bound, "bound")? < 1 {
        return Err(crate::message::invalid_argument(format!(
            "the bound must be at least 1, got {bound}"
        )));
    }
    let bound = bound
        .to_bigint()
        .and_then(|bound| bound.to_biguint())
        .ok_or_else(|| RuntimeError::internal("a whole bound of at least 1 is a BigUint"))?;
    // Every integer below the bound is as likely: draw as many bits as the
    // bound has, and draw again when they come to the bound or above it.
    let bits = bound.bits();
    let mut bytes = vec![0u8; bits.div_ceil(8) as usize];
    loop {
        interp.random_bytes(&mut bytes);
        if let Some(last) = bytes.last_mut() {
            // The high bits of the last byte beyond the bound's.
            let spare = (bits.wrapping_neg() % 8) as u32;
            *last &= 0xffu8.checked_shr(spare).unwrap_or(0);
        }
        let value = num_bigint::BigUint::from_bytes_le(&bytes);
        if value < bound {
            return Ok(Value::Number(Number::from_bigint(value.into())));
        }
    }
}
