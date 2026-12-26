//! `lina::core::Arrays`.
//!
//! Callbacks are checked for their exact parameter count, as function
//! types are: `firstWith` takes `(item, index)`, the other
//! criteria take `(item)`. Fractional counts: `take` and
//! `divideBy` round up, `drop` rounds down, and `splitAt` is `take` plus
//! `drop`, so a fractional index puts one item in both halves.

// Allowed: take and drop counts clamped to the array's length, and arguments
// after the registry checked the arity.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::Arc;

use lina_tree::{BinaryOp, Span};
use lina_value::{Items, Key, Number, Object, Value};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::lookup;
use crate::registry::RegistryBuilder;
use crate::registry::Streaming;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{callback, criterion, expecting, index_value, number_like};
use crate::stream::FoldKind;

pub(crate) const MODULE: &str = "lina::core::Arrays";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "countBy",
        2,
        2,
        "countBy(array: Array<T>, matchingFunction: (item: T) -> Boolean): Number\ncountBy(array: Null, matchingFunction: (item: Nothing) -> Any): Null",
        "Counts the items for which the function returns true.",
        count_by,
    ).example(r#"Arrays::countBy([5, 12, 30, 8], (price) -> price > 10)"#, r#"2"#).streams(Streaming::Fold(FoldKind::CountBy));
    r.func(
        MODULE,
        "divideBy",
        2,
        2,
        "divideBy(items: Array<T>, amount: Number): Array<Array<T>>\ndivideBy(items: Null, amount: Any): Null",
        "Splits an array into consecutive chunks of `amount` items; the last may be shorter. `amount` must be a whole number of at least 1.",
        divide_by,
    ).example(r#"Arrays::divideBy(["A1", "B2", "C3", "D4", "E5"], 2)"#, r#"[["A1", "B2"], ["C3", "D4"], ["E5"]]"#);
    r.func(
        MODULE,
        "drop",
        2,
        2,
        "drop(array: Array<T>, n: Number): Array<T>\ndrop(array: Null, n: Any): Null",
        "Removes the first `n` items; `n` must be a whole number.",
        drop,
    )
    .example(
        r#"Arrays::drop(["A1", "B2", "C3", "D4"], 2)"#,
        r#"["C3", "D4"]"#,
    );
    r.func(
        MODULE,
        "dropWhile",
        2,
        2,
        "dropWhile(array: Array<T>, condition: (item: T) -> Boolean): Array<T>\ndropWhile(array: Null, condition: (item: Nothing) -> Any): Null",
        "Removes leading items while the condition holds.",
        drop_while,
    ).example(r#"Arrays::dropWhile([1, 2, 7, 3], (n) -> n < 5)"#, r#"[7, 3]"#);
    r.func(
        MODULE,
        "every",
        2,
        2,
        "every(list: Array<T>, condition: (item: T) -> Boolean): Boolean\nevery(list: Null, condition: (item: Nothing) -> Any): Boolean",
        "True when the condition holds for every item; true for an empty array or null.",
        every,
    ).example(r#"Arrays::every([12, 30, 18], (qty) -> qty > 10)"#, r#"true"#).streams(Streaming::Fold(FoldKind::Every));
    r.func(
        MODULE,
        "firstWith",
        2,
        2,
        "firstWith(array: Array<T>, condition: (item: T, index: Number) -> Boolean): T | Null\nfirstWith(array: Null, condition: (item: Nothing, index: Nothing) -> Any): Null",
        "The first item for which the condition holds, or null.",
        first_with,
    ).example(r#"Arrays::firstWith([{id: 1, ok: false}, {id: 2, ok: true}], (o, i) -> o.ok)"#, r#"{id: 2, ok: true}"#).streams(Streaming::Fold(FoldKind::FirstWith));
    r.func(
        MODULE,
        "indexOf",
        2,
        2,
        "indexOf(array: Array<T>, toFind: T): Number",
        "The index of the first item equal to the value by `==`, or -1.",
        index_of,
    )
    .example(r#"Arrays::indexOf(["A1", "B2", "C3"], "C3")"#, r#"2"#);
    r.func(
        MODULE,
        "indexWhere",
        2,
        2,
        "indexWhere(array: Array<T>, condition: (item: T) -> Boolean): Number\nindexWhere(array: Null, condition: (item: Nothing) -> Any): Null",
        "The index of the first item for which the condition holds, or -1.",
        index_where,
    ).example(r#"Arrays::indexWhere([4, 9, 16], (n) -> n > 5)"#, r#"1"#);
    r.func(
        MODULE,
        "join",
        4,
        4,
        "join(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l: L, r: R }>",
        "Pairs every left item with every right item whose criteria value is equal by `==`, of the same type (DateTimes at the same instant are equal); a criteria value must be a String, Number, Boolean or date. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate=\"HH-1\"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.",
        join,
    ).example(r#"Arrays::join([{id: "1", n: "Ana"}], [{uid: "1", total: 9}], (u) -> u.id, (o) -> o.uid)"#, r#"[{l: {id: "1", n: "Ana"}, r: {uid: "1", total: 9}}]"#);
    r.func(
        MODULE,
        "leftJoin",
        4,
        4,
        "leftJoin(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l: L, r?: R }>",
        "Like `join`, but keeps left items without a match as `{ l }`. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate=\"HH-1\"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.",
        left_join,
    ).example(r#"Arrays::leftJoin([{id: "1"}, {id: "2"}], [{uid: "1", total: 9}], (u) -> u.id, (o) -> o.uid)"#, r#"[{l: {id: "1"}, r: {uid: "1", total: 9}}, {l: {id: "2"}}]"#);
    r.func(
        MODULE,
        "outerJoin",
        4,
        4,
        "outerJoin(left: Array<L>, right: Array<R>, leftCriteria: (leftValue: L) -> Any, rightCriteria: (rightValue: R) -> Any): Array<{ l?: L, r?: R }>",
        "Like `leftJoin`, followed by every unmatched right item as `{ r }`. Each item is an Object, or a value selected by a key with attributes, such as the XML element `<truck plate=\"HH-1\"/>`, which reads as `null` that carries the attribute; any other item fails with `TypeMismatch`.",
        outer_join,
    ).example(r#"Arrays::outerJoin([{id: "1"}], [{uid: "1"}, {uid: "3"}], (u) -> u.id, (o) -> o.uid)"#, r#"[{l: {id: "1"}, r: {uid: "1"}}, {r: {uid: "3"}}]"#);
    r.func(
        MODULE,
        "partition",
        2,
        2,
        "partition(array: Array<T>, condition: (item: T) -> Boolean): { success: Array<T>, failure: Array<T> }\npartition(array: Null, condition: (item: Nothing) -> Any): Null",
        "Separates the items for which the condition holds from the others.",
        partition,
    ).example(r#"Arrays::partition([3, 8, 1, 10], (n) -> isEven(n))"#, r#"{success: [8, 10], failure: [3, 1]}"#);
    r.func(
        MODULE,
        "slice",
        3,
        3,
        "slice(array: Array<T>, from: Number, until: Number): Array<T>\nslice(array: Null, from: Any, until: Any): Null",
        "The items from index `from` up to, but not including, index `until`; the bounds must be whole numbers and are limited to the array.",
        slice,
    ).example(r#"Arrays::slice(["A1", "B2", "C3", "D4"], 1, 3)"#, r#"["B2", "C3"]"#);
    r.func(
        MODULE,
        "some",
        2,
        2,
        "some(list: Array<T>, condition: (item: T) -> Boolean): Boolean\nsome(list: Null, condition: (item: Nothing) -> Any): Boolean",
        "True when the condition holds for at least one item; false for an empty array or null.",
        some,
    ).example(r#"Arrays::some([2, 4, 7], (n) -> isOdd(n))"#, r#"true"#).streams(Streaming::Fold(FoldKind::Some));
    r.func(
        MODULE,
        "splitAt",
        2,
        2,
        "splitAt(array: Array<T>, n: Number): { l: Array<T>, r: Array<T> }\nsplitAt(array: Null, n: Any): Null",
        "Splits an array into the items before index `n` and the rest; `n` must be a whole number.",
        split_at,
    ).example(r#"Arrays::splitAt(["A1", "B2", "C3"], 1)"#, r#"{l: ["A1"], r: ["B2", "C3"]}"#);
    r.func(
        MODULE,
        "splitWhere",
        2,
        2,
        "splitWhere(array: Array<T>, condition: (item: T) -> Boolean): { l: Array<T>, r: Array<T> }\nsplitWhere(array: Null, condition: (item: Nothing) -> Any): Null",
        "Splits an array before the first item for which the condition holds; without such an item, every item is in `l`.",
        split_where,
    ).example(r#"Arrays::splitWhere([1, 2, 9, 3], (n) -> n > 5)"#, r#"{l: [1, 2], r: [9, 3]}"#);
    r.func(
        MODULE,
        "sumBy",
        2,
        2,
        "sumBy(array: Array<T>, numberSelector: (item: T) -> Number): Number\nsumBy(array: Null, numberSelector: (item: Nothing) -> Any): Null",
        "Adds up the numbers the selector returns for the items.",
        sum_by,
    ).example(r#"Arrays::sumBy([{price: 19.99}, {price: 5.01}], (line) -> line.price)"#, r#"25"#).streams(Streaming::Fold(FoldKind::SumBy));
    r.func(
        MODULE,
        "take",
        2,
        2,
        "take(array: Array<T>, n: Number): Array<T>\ntake(array: Null, n: Any): Null",
        "The first `n` items; `n` must be a whole number.",
        take,
    )
    .example(r#"Arrays::take(["A1", "B2", "C3"], 2)"#, r#"["A1", "B2"]"#);
    r.func(
        MODULE,
        "takeWhile",
        2,
        2,
        "takeWhile(array: Array<T>, condition: (item: T) -> Boolean): Array<T>\ntakeWhile(array: Null, condition: (item: Nothing) -> Any): Null",
        "The leading items for which the condition holds.",
        take_while,
    ).example(r#"Arrays::takeWhile([1, 2, 7, 3], (n) -> n < 5)"#, r#"[1, 2]"#);
}

/// The array argument: `None` for null, an error for anything else that
/// is not an array or a range.
fn items(
    interp: &Interp<'_>,
    args: &[Value],
    index: usize,
    expected: &str,
) -> Result<Option<Arc<[Value]>>> {
    let value = &args[index];
    if value.is_null() {
        return Ok(None);
    }
    match interp.items(value)? {
        Some(items) => Ok(Some(items)),
        None => Err(expecting(expected, value)),
    }
}

/// The items of an array or range argument, a range without building it,
/// for a builtin that looks at each item once and may stop early.
fn lazy_items<'a>(args: &'a [Value], index: usize, expected: &str) -> Result<Option<Items<'a>>> {
    let value = &args[index];
    if value.is_null() {
        return Ok(None);
    }
    match value.items() {
        Some(items) => Ok(Some(items)),
        None => Err(expecting(expected, value)),
    }
}

fn required_items(
    interp: &Interp<'_>,
    args: &[Value],
    index: usize,
    expected: &str,
) -> Result<Arc<[Value]>> {
    match items(interp, args, index, expected)? {
        Some(items) => Ok(items),
        None => Err(expecting(expected, &args[index])),
    }
}

/// The first item for which `criteria`, called with `given` arguments,
/// returns true, and its index.
fn first_match(
    interp: &mut Interp<'_>,
    criteria: &Value,
    list: &Value,
    given: usize,
    span: Span,
) -> Result<Option<(usize, Value)>> {
    let mut first = None;
    lookup::matches(
        interp,
        criteria,
        list,
        given,
        span,
        criterion,
        |index, item| {
            first = Some((index, item));
            Ok(false)
        },
    )?;
    Ok(first)
}

/// The index of the first item for which a one-parameter criteria returns
/// false.
fn first_failure(
    interp: &mut Interp<'_>,
    items: Items<'_>,
    criteria: &Value,
    span: Span,
) -> Result<Option<usize>> {
    for (index, item) in items.iter().enumerate() {
        interp.tick(1)?;
        let result = interp.call(criteria, std::slice::from_ref(&item), span)?;
        if !criterion(&result)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

fn count_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("countBy", args, 1, 1)?;
    if lazy_items(args, 0, "Array<T>")?.is_none() {
        return Ok(Value::Null);
    }
    let mut count = 0usize;
    lookup::matches(interp, criteria, &args[0], 1, span, criterion, |_, _| {
        count = count.saturating_add(1);
        Ok(true)
    })?;
    Ok(index_value(count))
}

fn divide_by(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let amount = number_like(args, 1)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    let size = chunk_size(&amount)?;
    let mut chunks = Vec::with_capacity(items.len().div_ceil(size));
    for chunk in items.chunks(size) {
        interp.tick(1)?;
        chunks.push(Value::array(chunk.to_vec()));
    }
    Ok(Value::array(chunks))
}

/// The size of the chunks `divideBy` makes: a whole number of at least one.
pub(crate) fn chunk_size(amount: &Number) -> Result<usize> {
    let size = crate::stdlib::util::whole_number(amount, "size")?;
    if size < 1 {
        return Err(crate::message::invalid_argument(format!(
            "the size must be at least 1, got {size}"
        )));
    }
    Ok(usize::try_from(size).unwrap_or(usize::MAX))
}

/// A whole-number count of items, limited to `0..=len`.
fn item_count(n: &Number, len: usize) -> Result<usize> {
    Ok(clamp_count(
        crate::stdlib::util::whole_number(n, "count")?,
        len,
    ))
}

fn clamp_count(count: i64, len: usize) -> usize {
    usize::try_from(count.max(0)).map_or(len, |count| count.min(len))
}

/// Preserve the original range-size check before validating the bounds or
/// invoking a predicate, even if the selected result is empty.
fn slice_source<'a>(interp: &Interp<'_>, args: &'a [Value]) -> Result<Option<Items<'a>>> {
    let source = lazy_items(args, 0, "Array<T>")?;
    if let Some(Items::Range(range)) = source {
        interp.check_len(range.len())?;
    }
    Ok(source)
}

/// Both bounds are clamped to the source length. A range can start at
/// the first selected index without walking or allocating its prefix.
fn slice_result(interp: &Interp<'_>, items: Items<'_>, start: usize, end: usize) -> Result<Value> {
    if start >= end {
        return Ok(Value::array(Vec::new()));
    }
    match items {
        Items::Array(values) => Ok(Value::array(values[start..end].to_vec())),
        Items::Range(range) => {
            let mut out = Vec::with_capacity((end - start).min(1 << 16));
            let endpoint = |index| {
                range
                    .get(index)
                    .ok_or_else(|| RuntimeError::internal("missing range slice endpoint"))
            };
            let selected = lina_value::Range {
                start: endpoint(start)?,
                end: endpoint(end - 1)?,
            };
            interp.extend_checked(&mut out, Items::Range(selected))?;
            Ok(Value::array(out))
        }
    }
}

fn take(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let n = number_like(args, 1)?;
    let Some(items) = slice_source(interp, args)? else {
        return Ok(Value::Null);
    };
    slice_result(interp, items, 0, item_count(&n, items.len())?)
}

fn drop(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let n = number_like(args, 1)?;
    let Some(items) = slice_source(interp, args)? else {
        return Ok(Value::Null);
    };
    slice_result(interp, items, item_count(&n, items.len())?, items.len())
}

fn split_at(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let n = number_like(args, 1)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    let at = item_count(&n, items.len())?;
    let left = items[..at].to_vec();
    let right = items[at..].to_vec();
    Ok(pair("l", Value::array(left), "r", Value::array(right)))
}

fn pair(first: &str, left: Value, second: &str, right: Value) -> Value {
    Value::Object(Object::from_entries(vec![
        (Key::new(first), left),
        (Key::new(second), right),
    ]))
}

/// `slice` selects the items from index `from` up to, not including,
/// `until`, after limiting both to the array; the bounds are whole numbers.
fn slice(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let from = crate::stdlib::util::whole_number(&number_like(args, 1)?, "start index")?;
    let until = crate::stdlib::util::whole_number(&number_like(args, 2)?, "end index")?;
    let Some(items) = slice_source(interp, args)? else {
        return Ok(Value::Null);
    };
    let start = clamp_count(from, items.len());
    let end = clamp_count(until, items.len());
    slice_result(interp, items, start, end)
}

fn drop_while(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("dropWhile", args, 1, 1)?;
    let Some(items) = slice_source(interp, args)? else {
        return Ok(Value::Null);
    };
    let start = first_failure(interp, items, criteria, span)?.unwrap_or(items.len());
    slice_result(interp, items, start, items.len())
}

fn take_while(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("takeWhile", args, 1, 1)?;
    let Some(items) = slice_source(interp, args)? else {
        return Ok(Value::Null);
    };
    let end = first_failure(interp, items, criteria, span)?.unwrap_or(items.len());
    slice_result(interp, items, 0, end)
}

fn every(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("every", args, 1, 1)?;
    let Some(items) = lazy_items(args, 0, "Array<T>")? else {
        return Ok(Value::Bool(true));
    };
    let failed = first_failure(interp, items, criteria, span)?;
    Ok(Value::Bool(failed.is_none()))
}

fn some(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("some", args, 1, 1)?;
    if lazy_items(args, 0, "Array<T>")?.is_none() {
        return Ok(Value::Bool(false));
    }
    let found = first_match(interp, criteria, &args[0], 1, span)?;
    Ok(Value::Bool(found.is_some()))
}

fn index_where(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("indexWhere", args, 1, 1)?;
    if lazy_items(args, 0, "Array<T>")?.is_none() {
        return Ok(Value::Null);
    }
    Ok(match first_match(interp, criteria, &args[0], 1, span)? {
        Some((index, _)) => index_value(index),
        None => Value::Number(Number::from_i64(-1)),
    })
}

fn split_where(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("splitWhere", args, 1, 1)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    // Without a match there is nothing to split before: everything stays
    // on the left, as with `splitAt` past the end.
    let at = first_match(interp, criteria, &Value::Array(items.clone()), 1, span)?
        .map_or(items.len(), |(index, _)| index);
    Ok(pair(
        "l",
        Value::array(items[..at].to_vec()),
        "r",
        Value::array(items[at..].to_vec()),
    ))
}

fn first_with(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("firstWith", args, 1, 2)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    let first = first_match(interp, criteria, &Value::Array(items), 2, span)?;
    Ok(first.map_or(Value::Null, |(_, item)| item))
}

fn partition(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("partition", args, 1, 1)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    let mut success = Vec::new();
    let mut failure = Vec::new();
    for item in items.iter() {
        interp.tick(1)?;
        let result = interp.call(criteria, std::slice::from_ref(item), span)?;
        if criterion(&result)? {
            success.push(item.clone());
        } else {
            failure.push(item.clone());
        }
    }
    Ok(pair(
        "success",
        Value::array(success),
        "failure",
        Value::array(failure),
    ))
}

fn index_of(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let items = required_items(interp, args, 0, "Array<T>")?;
    for (index, item) in items.iter().enumerate() {
        interp.tick(1)?;
        if crate::ops::equals(item, arg_at(args, 1)) {
            return Ok(index_value(index));
        }
    }
    Ok(Value::Number(Number::from_i64(-1)))
}

/// Adds the selected numbers with `+`; text is not a number.
fn sum_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let selector = callback("sumBy", args, 1, 1)?;
    let Some(items) = items(interp, args, 0, "Array<T>")? else {
        return Ok(Value::Null);
    };
    let mut total = Value::Number(Number::from_i64(0));
    for item in items.iter() {
        interp.tick(1)?;
        let selected = interp.call(selector, std::slice::from_ref(item), span)?;
        if !matches!(selected.plain(), Value::Number(_)) {
            return Err(expecting("Number", &selected));
        }
        total = crate::ops::binary(interp, BinaryOp::Add, &total, &selected)?;
    }
    Ok(total)
}

// ---- joins ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinKind {
    Inner,
    Left,
    Outer,
}

fn join(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    join_with(interp, args, span, "join", JoinKind::Inner)
}

fn left_join(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    join_with(interp, args, span, "leftJoin", JoinKind::Left)
}

fn outer_join(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    join_with(interp, args, span, "outerJoin", JoinKind::Outer)
}

/// The criteria value of every item. Two items match when their keys are
/// equal as `==` compares them: of the same type and value, so the Number
/// `1` does not match the String `"1"` (write `id as String` on one side),
/// and two DateTimes match at the same instant whatever their offsets.
/// Items must be objects, but only the type checker checks that: XML
/// elements selected with `.*name` may be strings or null.
fn join_keys(
    interp: &mut Interp<'_>,
    items: &[Value],
    criteria: &Value,
    span: Span,
) -> Result<Vec<crate::ops::Equal>> {
    let mut keys = Vec::with_capacity(items.len().min(1 << 16));
    for item in items {
        interp.tick(1)?;
        let key = interp.call(criteria, std::slice::from_ref(item), span)?;
        check_join_key(&key)?;
        keys.push(crate::ops::Equal(key));
    }
    Ok(keys)
}

/// A join key is a scalar with a text form: not null, a collection or a
/// function.
fn check_join_key(key: &Value) -> Result<()> {
    const SCALAR: &str = "String, Number, Boolean or a date";
    match key.plain() {
        Value::Null | Value::Array(_) | Value::Range(_) | Value::Object(_) | Value::Function(_) => {
            Err(crate::message::mismatch(SCALAR, key))
        }
        Value::Number(_) | Value::Key(_) | Value::String(_) | Value::Bool(_) => Ok(()),
        other => coerce::to_string(other, None)
            .map(|_| ())
            .map_err(|_| crate::message::mismatch(SCALAR, key)),
    }
}

fn join_with(
    interp: &mut Interp<'_>,
    args: &[Value],
    span: Span,
    name: &str,
    kind: JoinKind,
) -> Result<Value> {
    let left_criteria = callback(name, args, 2, 1)?;
    let right_criteria = callback(name, args, 3, 1)?;
    let left = required_items(interp, args, 0, "Array<L>")?;
    let right = required_items(interp, args, 1, "Array<R>")?;
    // The items are objects, or values selected by a key with attributes,
    // such as the XML element `<truck plate="…"/>`, which reads as `null`
    // that carries the attributes. The signature cannot say so, so it
    // leaves the items' type open and the description states the rule.
    if let Some(item) = left
        .iter()
        .chain(right.iter())
        .find(|item| !matches!(item.plain(), Value::Object(_)) && item.attributes().is_none())
    {
        return Err(crate::message::mismatch(
            &format!("an Object as each item of `{name}`"),
            item,
        ));
    }
    let left_keys = join_keys(interp, &left, left_criteria, span)?;
    let right_keys = join_keys(interp, &right, right_criteria, span)?;

    // Build the index backwards, linking repeated keys in input order.
    // A single table of links replaces one allocation per distinct key.
    #[allow(clippy::mutable_key_type)]
    let mut first = HashMap::with_capacity(right.len().min(1 << 16));
    let mut next = vec![None; right.len()];
    for (index, key) in right_keys.iter().enumerate().rev() {
        next[index] = first.insert(key, index);
    }
    let mut matched = (kind == JoinKind::Outer).then(|| vec![false; right.len()]);
    let (l, r) = (Key::new("l"), Key::new("r"));
    let mut rows = Vec::new();
    for (item, key) in left.iter().zip(&left_keys) {
        let mut current = first.get(key).copied();
        if current.is_none() && kind != JoinKind::Inner {
            rows.push(single(&l, item));
        }
        while let Some(index) = current {
            if let Some(matched) = &mut matched {
                matched[index] = true;
            }
            interp.tick(1)?;
            interp.check_len(rows.len() + 1)?;
            rows.push(Value::Object(Object::from_exact(
                [(l.clone(), item.clone()), (r.clone(), right[index].clone())].into_iter(),
            )));
            current = next[index];
        }
    }
    if let Some(matched) = matched {
        for (item, found) in right.iter().zip(matched) {
            if !found {
                rows.push(single(&r, item));
            }
        }
    }
    interp.check_len(rows.len())?;
    Ok(Value::array(rows))
}

fn single(key: &Key, value: &Value) -> Value {
    Value::Object(Object::from_exact(std::iter::once((
        key.clone(),
        value.clone(),
    ))))
}
