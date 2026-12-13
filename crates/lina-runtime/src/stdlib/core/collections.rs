//! `lina::Core` collection functions, plus the few others the runtime needs early.

// Allowed: positions of groups and keys this module just pushed, and small
// overload costs.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::Arc;

use lina_tree::Span;
use lina_value::{Items, Key, Number, Object, Range, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::{Interp, expected};
use crate::grow;
use crate::registry::Effects;
use crate::registry::Streaming;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{char_len, coerced_text, function, index_value, key_value, no_overload};
use crate::stream::FoldKind;
use crate::stream::StageKind;

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(CORE, "map", 2, 2, "map(items: Array<T>, mapper: (item: T, index: Number) -> R): Array<R>\nmap(value: Null, mapper: (item: Nothing, index: Nothing) -> Any): Null", "Transforms every item of an array.", map).example(r#"[1, 2, 3] map (n, i) -> n * 10 + i"#, r#"[10, 21, 32]"#).streams(Streaming::Stage(StageKind::Map));
    r.func(CORE, "filter", 2, 2, "filter(items: Array<T>, criteria: (item: T, index: Number) -> Boolean): Array<T>\nfilter(text: String, criteria: (character: String, index: Number) -> Boolean): String\nfilter(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null", "Keeps the items for which the criteria returns true.", filter).example(r#"[5, 12, 30, 8] filter ($ > 10)"#, r#"[12, 30]"#).streams(Streaming::Stage(StageKind::Filter));
    r.func(
        CORE,
        "flatMap",
        2,
        2,
        "flatMap(items: Array<T>, mapper: (item: T, index: Number) -> Array<R>): Array<R>\nflatMap(value: Null, mapper: (item: Nothing, index: Nothing) -> Any): Null",
        "Maps every item to an array and concatenates the results.",
        flat_map,
    ).example(r#"[[1, 2], [3]] flatMap (batch) -> batch map ($ * 10)"#, r#"[10, 20, 30]"#).streams(Streaming::Stage(StageKind::FlatMap));
    r.func(CORE, "mapObject", 2, 2, "mapObject(object: { (K)?: V }, mapper: (value: V, key: K, index: Number) -> Object): Object\nmapObject(value: Null, mapper: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null", "Maps every entry of an object to an object and merges the results. The function must give an Object: `null` or an array fails.", map_object).example(r#"{net: 10, tax: 2} mapObject (v, k) -> {(upper(k)): v}"#, r#"{NET: 10, TAX: 2}"#);
    r.func(CORE, "filterObject", 2, 2, "filterObject(object: { (K)?: V }, criteria: (value: V, key: K, index: Number) -> Boolean): { (K)?: V }\nfilterObject(value: Null, criteria: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null", "Keeps the entries for which the criteria returns true.", filter_object).example(r#"{net: 100, tax: 0, fee: 3} filterObject ($ > 0)"#, r#"{net: 100, fee: 3}"#);
    r.func(
        CORE,
        "pluck",
        2,
        2,
        "pluck(object: { (K)?: V }, mapper: (value: V, key: K, index: Number) -> R): Array<R>\npluck(value: Null, mapper: (value: Nothing, key: Nothing, index: Nothing) -> Any): Null",
        "Maps every entry of an object to an array item.",
        pluck,
    ).example(r#"{net: 10, tax: 2} pluck (v, k) -> "$(k)=$(v)""#, r#"["net=10", "tax=2"]"#);
    r.func(
        CORE,
        "reduce",
        2,
        2,
        "reduce(items: Array<T>, reducer: (item: T, accumulator: A) -> A): A\nreduce(text: String, reducer: (item: String, accumulator: A) -> A): A\nreduce(value: Null, reducer: (item: Nothing, accumulator: Nothing) -> Any): Null",
        "Combines the items into one value.",
        reduce,
    ).example(r#"[19.99, 5.01, 10] reduce (price, total = 0) -> total + price"#, r#"35"#).streams(Streaming::Fold(FoldKind::Reduce));
    r.func(
        CORE,
        "groupBy",
        2,
        2,
        "groupBy(items: Array<T>, criteria: (item: T, index: Number) -> Key): { (Key)?: Array<T> }\ngroupBy(text: String, criteria: (character: String, index: Number) -> Key): { (Key)?: String }\ngroupBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Key): { (Key)?: { (K)?: V } }\ngroupBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null",
        "Groups items by the criteria's result.",
        group_by,
    ).example(r#"["apple", "avocado", "banana"] groupBy $[0]"#, r#"{a: ["apple", "avocado"], b: ["banana"]}"#);
    r.func(
        CORE,
        "orderBy",
        2,
        2,
        "orderBy(items: Array<T>, criteria: (item: T, index: Number) -> Comparable): Array<T>\norderBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Comparable): { (K)?: V }\norderBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null",
        "Sorts items by the criteria's result, in a stable order, comparing as `<` does. Every criteria result must have an order, also that of a single item: `[null] orderBy $` fails.",
        order_by,
    ).example(r#"[{n: "Cy", age: 41}, {n: "Al", age: 29}] orderBy $.age"#, r#"[{n: "Al", age: 29}, {n: "Cy", age: 41}]"#);
    r.func(
        CORE,
        "distinctBy",
        2,
        2,
        "distinctBy(items: Array<T>, criteria: (item: T, index: Number) -> Any): Array<T>\ndistinctBy(object: { (K)?: V }, criteria: (value: V, key: K) -> Any): { (K)?: V }\ndistinctBy(value: Null, criteria: (item: Nothing, index: Nothing) -> Any): Null",
        "Removes items whose criteria result repeats, compared with `==`.",
        distinct_by,
    ).example(r#"[{id: 1}, {id: 2}, {id: 1}] distinctBy $.id"#, r#"[{id: 1}, {id: 2}]"#);
    r.func(
        CORE,
        "flatten",
        1,
        1,
        "flatten(items: Array<Array<T> | Q>): Array<T | Q>\nflatten(items: Null): Null",
        "Removes one level of nesting.",
        flatten,
    )
    .example(
        r#"flatten([["A1", "B2"], ["C3"], []])"#,
        r#"["A1", "B2", "C3"]"#,
    );
    r.func(
        CORE,
        "sizeOf",
        1,
        1,
        "sizeOf(value: Array | Object | String | Binary): Number\nsizeOf(value: Null): Null",
        "The number of items, entries or characters.",
        size_of,
    )
    .example(r#"sizeOf("Lina")"#, r#"4"#)
    .streams(Streaming::Fold(FoldKind::Size));
    r.func(
        CORE,
        "isEmpty",
        1,
        1,
        "isEmpty(value: Any): Boolean",
        "True for an empty array, object or string, and for null.",
        is_empty,
    )
    .example(r#"isEmpty([])"#, r#"true"#)
    .streams(Streaming::Fold(FoldKind::IsEmpty));
    r.func(CORE, "++", 2, 2, "++(left: Array<S>, right: Array<T>): Array<S | T>\n++(left: Object, right: Object): Object\n++(left: String, right: String): String\n++(left: Date, right: Time): DateTime\n++(left: Date, right: LocalTime): LocalDateTime\n++(left: Date, right: TimeZone): DateTime\n++(left: LocalDateTime, right: TimeZone): DateTime\n++(left: LocalTime, right: Date): LocalDateTime\n++(left: LocalTime, right: TimeZone): Time\n++(left: Time, right: Date): DateTime\n++(left: TimeZone, right: LocalDateTime): DateTime\n++(left: TimeZone, right: Date): DateTime\n++(left: TimeZone, right: LocalTime): Time\n++(left: Date | DateTime | LocalDateTime | Time | LocalTime | TimeZone, right: Date | DateTime | LocalDateTime | Time | LocalTime | TimeZone): DateTime | LocalDateTime | Time", "Concatenates arrays, objects or strings.", concat).example(r#"[19.99, 5.5] ++ [12]"#, r#"[19.99, 5.5, 12]"#);
    r.func(
        CORE,
        "to",
        2,
        2,
        "to(from: Number, to: Number): Range",
        "The numbers from `from` to `to` in steps of 1, inclusive, counting down when `to` is smaller; a fractional start keeps its fraction (`to(1.5, 3)` is `[1.5, 2.5]`).",
        to,
    )
    .example(r#"to(1, 5)"#, r#"1 to 5"#);
    r.func(
        CORE,
        "typeOf",
        1,
        1,
        "typeOf(value: Any): Type",
        "The type of a value.",
        type_of,
    )
    .example(r#"typeOf(|2024-03-15|)"#, r#"Date"#);
    r.func(
        CORE,
        "joinBy",
        2,
        2,
        "joinBy(items: Array<Text>, separator: String): String\njoinBy(items: Null, separator: Any): Null",
        "Joins items with a separator.",
        join_by,
    ).example(r#"["red", "green", "blue"] joinBy ", ""#, r#""red, green, blue""#).streams(Streaming::Fold(FoldKind::JoinBy));
    r.func(
        CORE,
        "upper",
        1,
        1,
        "upper(text: String): String\nupper(text: Null): Null",
        "Uppercase text.",
        upper,
    )
    .example(r#"upper("order shipped")"#, r#""ORDER SHIPPED""#);
    r.func(
        CORE,
        "lower",
        1,
        1,
        "lower(text: String): String\nlower(text: Null): Null",
        "Lowercase text.",
        lower,
    )
    .example(r#"lower("Hello LINA")"#, r#""hello lina""#);
    r.func(
        CORE,
        "trim",
        1,
        1,
        "trim(text: String): String\ntrim(text: Null): Null",
        "Removes leading and trailing whitespace: the characters `Strings::isWhitespace` accepts.",
        trim,
    )
    .example(r#"trim("  Ana Berg  ")"#, r#""Ana Berg""#);
    r.func(
        CORE,
        "keysOf",
        1,
        1,
        "keysOf(object: { (K)?: V }): Array<Key>\nkeysOf(object: Null): Null",
        "The keys of an object.",
        keys_of,
    )
    .example(r#"keysOf({sku: "A1", qty: 2})"#, r#"["sku", "qty"]"#);
    r.func(
        CORE,
        "valuesOf",
        1,
        1,
        "valuesOf(object: { (K)?: V }): Array\nvaluesOf(object: Null): Null",
        "The values of an object.",
        values_of,
    )
    .example(r#"valuesOf({sku: "A1", qty: 2})"#, r#"["A1", 2]"#);
    r.func(
        CORE,
        "log",
        1,
        2,
        "log(value: T): T\nlog(prefix: String, value: T): T",
        "Logs a value and returns it.",
        log,
    )
    .example_call(r#"log("order total", 42.5)"#)
    .effects(Effects::LOG);
    for (name, doc) in [
        (
            "logDebug",
            "Logs a value at the debug level and returns it.",
        ),
        ("logInfo", "Logs a value at the info level and returns it."),
        (
            "logWarn",
            "Logs a value at the warning level and returns it.",
        ),
        (
            "logError",
            "Logs a value at the error level and returns it.",
        ),
    ] {
        r.func(
            CORE,
            name,
            1,
            2,
            match name {
                "logDebug" => "logDebug(value: T): T\nlogDebug(prefix: String, value: T): T",
                "logInfo" => "logInfo(value: T): T\nlogInfo(prefix: String, value: T): T",
                "logWarn" => "logWarn(value: T): T\nlogWarn(prefix: String, value: T): T",
                _ => "logError(value: T): T\nlogError(prefix: String, value: T): T",
            },
            doc,
            match name {
                "logDebug" => log_debug,
                "logInfo" => log_info,
                "logWarn" => log_warn,
                _ => log_error,
            },
        )
        .effects(Effects::LOG);
    }
    r.func(
        CORE,
        "logWith",
        3,
        3,
        "logWith(level: \"Debug\" | \"Info\" | \"Warn\" | \"Error\", prefix: String, value: T): T",
        "Logs a value at the given level and returns it.",
        log_with,
    )
    .example_call(r#"logWith("Info", "order", 1042)"#)
    .effects(Effects::LOG);
    r.func(
        CORE,
        "xsiType",
        2,
        2,
        "xsiType(name: String, namespace: Namespace): Object",
        "The `xsi:type` attribute naming a type in a namespace, for the XML writer.",
        xsi_type,
    ).example(
        "do {\n  ns inv http://shop.example/invoice\n  ---\n  xsiType(\"Invoice\", inv)\n}",
        r#"%lina 0.1
ns inv http://shop.example/invoice
---
do { ns xsi http://www.w3.org/2001/XMLSchema-instance --- {xsi#"type": "inv:Invoice" as String {nsPrefix: "inv", nsUri: "http://shop.example/invoice"}}}"#,
    );
    r.func(
        CORE,
        "now",
        0,
        0,
        "now(): DateTime",
        "The time the run started.",
        now,
    )
    .example_call(r#"now() > |2024-01-01T00:00:00Z|"#)
    .effects(Effects::CLOCK);
    // Examples of the builtins registered in the loops above.
    if let Some(builtin) = r.get_mut(r#"lina::Core"#, r#"logDebug"#) {
        builtin.example_call(r#"logDebug("cart size", 3)"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Core"#, r#"logError"#) {
        builtin.example_call(r#"logError("failed order", "ORD-17")"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Core"#, r#"logInfo"#) {
        builtin.example_call(r#"logInfo("shipped", "ORD-18")"#);
    }
    if let Some(builtin) = r.get_mut(r#"lina::Core"#, r#"logWarn"#) {
        builtin.example_call(r#"logWarn("low stock", 2)"#);
    }
}

fn map(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = function(args, 1, "map")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        other => {
            let Some(items) = other.items() else {
                return Err(no_overload("map", args));
            };
            interp.check_len(items.len())?;
            let mut out = grow::Items::with_capacity(interp, items.len().min(1 << 16));
            for (index, item) in items.iter().enumerate() {
                interp.tick(1)?;
                out.push(interp.call(mapper, &[item, index_value(index)], span)?)?;
            }
            Ok(Value::array(out.into_vec()))
        }
    }
}

fn filter(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = function(args, 1, "filter")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::String(text) => {
            let mut out = String::new();
            for (index, ch) in text.chars().enumerate() {
                interp.tick(1)?;
                let keep = interp.call(
                    criteria,
                    &[Value::string(ch.to_string()), index_value(index)],
                    span,
                )?;
                if truthy(&keep, "filter")? {
                    out.push(ch);
                }
            }
            Ok(Value::string(out))
        }
        other => {
            let Some(items) = other.items() else {
                return Err(no_overload("filter", args));
            };
            let mut out = grow::Items::new(interp);
            for (index, item) in items.iter().enumerate() {
                interp.tick(1)?;
                let keep = interp.call(criteria, &[item.clone(), index_value(index)], span)?;
                if truthy(&keep, "filter")? {
                    out.push(item)?;
                }
            }
            Ok(Value::array(out.into_vec()))
        }
    }
}

fn truthy(value: &Value, function: &str) -> Result<bool> {
    match value.plain() {
        Value::Bool(value) => Ok(*value),
        other => Err(crate::stdlib::util::boolean_expected(
            format!(
                "the criteria of `{function}` must return a Boolean, got {}",
                crate::message::described(other)
            ),
            other,
        )),
    }
}

fn flat_map(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = function(args, 1, "flatMap")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        other => {
            let Some(items) = other.items() else {
                return Err(no_overload("flatMap", args));
            };
            let mut out = grow::Items::new(interp);
            for (index, item) in items.iter().enumerate() {
                interp.tick(1)?;
                let mapped = interp.call(mapper, &[item, index_value(index)], span)?;
                match mapped.items() {
                    Some(mapped) => out.extend(mapped.iter())?,
                    // The function must give an array, as when the stage
                    // streams: `[1] flatMap (x) -> 2` fails.
                    None => {
                        return Err(crate::message::mismatch(
                            "an Array from the function of `flatMap`",
                            &mapped,
                        ));
                    }
                }
            }
            Ok(Value::array(out.into_vec()))
        }
    }
}

fn map_object(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = function(args, 1, "mapObject")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            let mut entries = grow::Items::new(interp);
            for (index, (key, value)) in object.iter().enumerate() {
                interp.tick(1)?;
                let mapped = interp.call(
                    mapper,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?;
                // The function must give an object: `null` and arrays of
                // objects fail, as other values do.
                let Value::Object(mapped) = mapped.plain() else {
                    return Err(crate::message::mismatch(
                        "an Object from the function of `mapObject`",
                        &mapped,
                    ));
                };
                entries.extend(mapped.iter().cloned())?;
            }
            Ok(Value::Object(Object::from_entries(entries.into_vec())))
        }
        _ => Err(no_overload("mapObject", args)),
    }
}

fn filter_object(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = function(args, 1, "filterObject")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            let mut entries = Vec::new();
            for (index, (key, value)) in object.iter().enumerate() {
                interp.tick(1)?;
                let keep = interp.call(
                    criteria,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?;
                if truthy(&keep, "filterObject")? {
                    entries.push((key.clone(), value.clone()));
                }
            }
            Ok(Value::Object(Object::from_entries(entries)))
        }
        _ => Err(no_overload("filterObject", args)),
    }
}

fn pluck(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = function(args, 1, "pluck")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            let mut out = Vec::with_capacity(object.len());
            for (index, (key, value)) in object.iter().enumerate() {
                interp.tick(1)?;
                out.push(interp.call(
                    mapper,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?);
            }
            Ok(Value::array(out))
        }
        _ => Err(no_overload("pluck", args)),
    }
}

/// `reduce((item, acc = init) -> …)`: without a default for the
/// accumulator, the first item is the initial accumulator.
fn reduce(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let reducer = function(args, 1, "reduce")?;
    let characters: Vec<Value>;
    let mut iter = match arg_at(args, 0).plain() {
        Value::Null => return Ok(Value::Null),
        Value::String(text) => {
            characters = text
                .chars()
                .map(|ch| Value::string(ch.to_string()))
                .collect();
            Items::Array(&characters).iter()
        }
        // Ranges are iterated, not built.
        other => other
            .items()
            .ok_or_else(|| no_overload("reduce", args))?
            .iter(),
    };
    let has_default = reducer_has_default(reducer);
    let mut accumulator = if has_default {
        None
    } else {
        match iter.next() {
            Some(first) => Some(first),
            None => return Ok(Value::Null),
        }
    };
    // An optimized reducer evaluates parts of the body directly in
    // this interpreter. A callback from another script needs a full call.
    if let Some((closure, plan)) = crate::accumulate::plan(reducer)
        && Arc::ptr_eq(&interp.origin, &closure.origin)
    {
        let initial = match accumulator {
            Some(accumulator) => accumulator,
            // The first call binds the accumulator's default.
            None => match iter.next() {
                Some(first) => {
                    interp.tick(1)?;
                    interp.call(reducer, std::slice::from_ref(&first), span)?
                }
                None => {
                    return interp
                        .param_default(reducer, 1, span)
                        .map(|value| value.unwrap_or(Value::Null));
                }
            },
        };
        return crate::accumulate::reduce(interp, closure, &plan, initial, iter, span);
    }
    for item in iter {
        interp.tick(1)?;
        accumulator = Some(match accumulator {
            Some(accumulator) => interp.call(reducer, &[item, accumulator], span)?,
            None => interp.call(reducer, std::slice::from_ref(&item), span)?,
        });
    }
    match accumulator {
        Some(value) => Ok(value),
        // An empty array with a default accumulator gives the default.
        None => interp
            .param_default(reducer, 1, span)
            .map(|value| value.unwrap_or(Value::Null)),
    }
}

fn reducer_has_default(function: &Value) -> bool {
    crate::eval::param_has_default(function, 1)
}

/// A grouping key: the criterion's result, which must be text, as every
/// key is (`groupBy ($.year as String)`).
fn group_key(value: &Value) -> Result<Key> {
    match value.plain() {
        Value::Key(key) => Ok((**key).clone()),
        other => match coerced_text(other) {
            Some(text) => Ok(Key::new(text)),
            None => {
                let error = RuntimeError::type_error(format!(
                    "cannot group by {}: a group key must be a String",
                    crate::message::described(other)
                ));
                let help = if crate::stdlib::util::as_text_help(other).is_some() {
                    "return text from the criterion, such as `xs groupBy ($.year as String)` or `xs groupBy \"$($.year)\"`"
                } else {
                    "return a String from the criterion, such as `xs groupBy $.name`"
                };
                // A null key fails as an operation on null, which
                // `default` catches.
                Err(error.with_help(help).null_cause(&[value]))
            }
        },
    }
}

/// The error for an item of `joinBy` that is not text.
pub(crate) fn join_item_error(item: &Value) -> RuntimeError {
    let error = RuntimeError::type_error(format!(
        "cannot join {}: `joinBy` joins Strings",
        crate::message::described(item)
    ));
    if crate::stdlib::util::as_text_help(item).is_some() {
        error.with_help("write the items as text first: `xs map ($ as String) joinBy \", \"`")
    } else {
        error
    }
}

fn group_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = function(args, 1, "groupBy")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            let mut groups: Vec<(Key, Vec<(Key, Value)>)> = Vec::new();
            let mut index_of: HashMap<Arc<str>, usize> = HashMap::new();
            for (index, (key, value)) in object.iter().enumerate() {
                interp.tick(1)?;
                let group = group_key(&interp.call(
                    criteria,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?)?;
                let position = *index_of.entry(group.name.clone()).or_insert_with(|| {
                    groups.push((group.clone(), Vec::new()));
                    groups.len() - 1
                });
                groups[position].1.push((key.clone(), value.clone()));
            }
            Ok(Value::Object(Object::from_entries(
                groups
                    .into_iter()
                    .map(|(key, entries)| (key, Value::Object(Object::from_entries(entries))))
                    .collect(),
            )))
        }
        // A string groups its characters and joins each
        // group: `"banana" groupBy $` is `{b: "b", a: "aaa", n: "nn"}`.
        Value::String(text) => {
            let text = text.clone();
            let mut groups: Vec<(Key, Vec<char>)> = Vec::new();
            let mut index_of: HashMap<Arc<str>, usize> = HashMap::new();
            for (index, unit) in text.chars().enumerate() {
                interp.tick(1)?;
                let character = Value::string(unit.to_string());
                let group =
                    group_key(&interp.call(criteria, &[character, index_value(index)], span)?)?;
                let position = *index_of.entry(group.name.clone()).or_insert_with(|| {
                    groups.push((group.clone(), Vec::new()));
                    groups.len() - 1
                });
                groups[position].1.push(unit);
            }
            Ok(Value::Object(Object::from_entries(
                groups
                    .into_iter()
                    .map(|(key, units)| {
                        (key, Value::string(crate::stdlib::util::from_chars(&units)))
                    })
                    .collect(),
            )))
        }
        other => {
            let items = other.items().ok_or_else(|| no_overload("groupBy", args))?;
            // The groups and each group's items count against the
            // collection limit as they grow.
            let mut groups: grow::Items<(Key, grow::Items<Value>)> = grow::Items::new(interp);
            let mut index_of: HashMap<Arc<str>, usize> = HashMap::new();
            for (index, item) in items.iter().enumerate() {
                interp.tick(1)?;
                let group = group_key(&interp.call(
                    criteria,
                    &[item.clone(), index_value(index)],
                    span,
                )?)?;
                let position = match index_of.get(&group.name) {
                    Some(position) => *position,
                    None => {
                        index_of.insert(group.name.clone(), groups.len());
                        groups.push((group, grow::Items::new(interp)))?;
                        groups.len() - 1
                    }
                };
                match groups.get_mut(position) {
                    Some((_, group)) => group.push(item)?,
                    None => return Err(RuntimeError::internal("a group has no items")),
                }
            }
            Ok(Value::Object(Object::from_entries(
                groups
                    .into_vec()
                    .into_iter()
                    .map(|(key, items)| (key, Value::array(items.into_vec())))
                    .collect(),
            )))
        }
    }
}

fn order_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = function(args, 1, "orderBy")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            let entries: Vec<_> = object.iter().collect();
            let mut keys = vec![Value::Null; entries.len()];
            for index in measure_order(entries.len()) {
                interp.tick(1)?;
                let (key, value) = entries[index];
                keys[index] = interp.call(
                    criteria,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?;
            }
            let keyed: Vec<_> = keys
                .into_iter()
                .zip(entries)
                .map(|(sort_key, (key, value))| (sort_key, (key.clone(), value.clone())))
                .collect();
            let keyed = sort_keyed(interp, keyed)?;
            Ok(Value::Object(Object::from_entries(
                keyed.into_iter().map(|(_, entry)| entry).collect(),
            )))
        }
        other => {
            let items = other.items().ok_or_else(|| no_overload("orderBy", args))?;
            interp.check_len(items.len())?;
            let items: Vec<Value> = items.iter().collect();
            let mut keys = vec![Value::Null; items.len()];
            for index in measure_order(items.len()) {
                interp.tick(1)?;
                keys[index] =
                    interp.call(criteria, &[items[index].clone(), index_value(index)], span)?;
            }
            let keyed: Vec<_> = keys.into_iter().zip(items).collect();
            let keyed = sort_keyed(interp, keyed)?;
            Ok(Value::array(
                keyed.into_iter().map(|(_, item)| item).collect(),
            ))
        }
    }
}

/// The order in which the sort measures the items of a collection: the
/// second before the first, then the rest.
pub(crate) fn measure_order(len: usize) -> impl Iterator<Item = usize> {
    let first = if len >= 2 { vec![1, 0] } else { vec![0; len] };
    first.into_iter().chain(2..len)
}

/// The items sorted at once, between two checks of the deadline.
const SORT_RUN: usize = 1 << 16;

/// Sorts by key, stably, comparing as `<` does. Every key must have an
/// order, also the key of a single item: `[null] orderBy $` fails as
/// `[null, null] orderBy $` does. A long list is sorted in runs of 65,536
/// items, merged in turn, with the deadline and cancellation checked
/// between runs and every 65,536 items merged.
fn sort_keyed<T: Send + 'static>(
    interp: &Interp<'_>,
    keyed: Vec<(Value, T)>,
) -> Result<Vec<(Value, T)>> {
    if let [(key, _)] = keyed.as_slice() {
        crate::ops::check_ordered(key, "order by")?;
        return Ok(keyed);
    }
    if keyed.len() <= SORT_RUN {
        let mut keyed = keyed;
        sort_run(&mut keyed)?;
        return Ok(keyed);
    }
    let mut runs = Vec::new();
    let mut rest = keyed.into_iter();
    loop {
        let mut run: Vec<_> = rest.by_ref().take(SORT_RUN).collect();
        if run.is_empty() {
            break;
        }
        let sorted = sort_run(&mut run).and_then(|()| interp.check_interrupt());
        runs.push(run);
        if let Err(error) = sorted {
            // A stopped run leaves the items at once.
            lina_value::drop_later((runs, rest));
            return Err(error);
        }
    }
    while runs.len() > 1 {
        let mut merged = Vec::with_capacity(runs.len().div_ceil(2));
        let mut pairs = runs.into_iter();
        while let Some(left) = pairs.next() {
            let Some(right) = pairs.next() else {
                merged.push(left);
                break;
            };
            match merge_runs(interp, left, right) {
                Ok(run) => merged.push(run),
                Err(error) => {
                    lina_value::drop_later((merged, pairs));
                    return Err(error);
                }
            }
        }
        runs = merged;
    }
    Ok(runs.pop().unwrap_or_default())
}

/// Sorts one run, stably.
fn sort_run<T>(run: &mut [(Value, T)]) -> Result<()> {
    let mut failure = None;
    run.sort_by(|(a, _), (b, _)| {
        if failure.is_some() {
            return std::cmp::Ordering::Equal;
        }
        order_keys(a, b).unwrap_or_else(|error| {
            failure = Some(error);
            std::cmp::Ordering::Equal
        })
    });
    failure.map_or(Ok(()), Err)
}

/// Merges two sorted runs, stably: of equal keys, those of `left` first.
fn merge_runs<T: Send + 'static>(
    interp: &Interp<'_>,
    left: Vec<(Value, T)>,
    right: Vec<(Value, T)>,
) -> Result<Vec<(Value, T)>> {
    let mut out = Vec::with_capacity(left.len() + right.len());
    let mut left = left.into_iter().peekable();
    let mut right = right.into_iter().peekable();
    loop {
        let next = match (left.peek(), right.peek()) {
            (Some((a, _)), Some((b, _))) => match order_keys(b, a) {
                Ok(std::cmp::Ordering::Less) => right.next(),
                Ok(_) => left.next(),
                Err(error) => {
                    lina_value::drop_later((out, left, right));
                    return Err(error);
                }
            },
            (Some(_), None) => {
                out.extend(left);
                return Ok(out);
            }
            (None, _) => {
                out.extend(right);
                return Ok(out);
            }
        };
        out.extend(next);
        if out.len().is_multiple_of(SORT_RUN)
            && let Err(error) = interp.check_interrupt()
        {
            lina_value::drop_later((out, left, right));
            return Err(error);
        }
    }
}

/// Compares two sort keys with the comparison of `<`, naming `orderBy` in
/// the error.
fn order_keys(a: &Value, b: &Value) -> Result<std::cmp::Ordering> {
    crate::ops::compare(a, b).map_err(|_| {
        let cannot = format!(
            "cannot order by {} and {}",
            crate::message::described(a),
            crate::message::described(b)
        );
        if a.kind() == b.kind() {
            RuntimeError::type_error(format!("{cannot}: {}", crate::ops::no_order(a.type_name())))
        } else {
            RuntimeError::type_error(format!("{cannot}: they have different types"))
                .null_cause(&[a, b])
        }
    })
}

fn distinct_by(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = function(args, 1, "distinctBy")?;
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            #[allow(clippy::mutable_key_type)]
            let mut seen = std::collections::HashSet::new();
            let mut entries = Vec::new();
            for (index, (key, value)) in object.iter().enumerate() {
                interp.tick(1)?;
                let identity = interp.call(
                    criteria,
                    &[
                        crate::select::carry_key(key, value.clone()),
                        key_value(key),
                        index_value(index),
                    ],
                    span,
                )?;
                if seen.insert(crate::ops::Equal(identity)) {
                    entries.push((key.clone(), value.clone()));
                }
            }
            Ok(Value::Object(Object::from_entries(entries)))
        }
        other => {
            let items = other
                .items()
                .ok_or_else(|| no_overload("distinctBy", args))?;
            // Values hash by content; the lazy object index does not affect it.
            // They compare with `==`.
            #[allow(clippy::mutable_key_type)]
            let mut seen = std::collections::HashSet::new();
            let mut out = grow::Items::new(interp);
            for (index, item) in items.iter().enumerate() {
                interp.tick(1)?;
                let identity = interp.call(criteria, &[item.clone(), index_value(index)], span)?;
                if seen.insert(crate::ops::Equal(identity)) {
                    out.push(item)?;
                }
            }
            Ok(Value::array(out.into_vec()))
        }
    }
}

fn flatten(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        other => {
            let items = other.items().ok_or_else(|| no_overload("flatten", args))?;
            let mut out = grow::Items::new(interp);
            for item in items.iter() {
                interp.tick(1)?;
                match item.items() {
                    Some(inner) => {
                        interp.check_len(out.len().saturating_add(inner.len()))?;
                        interp.extend_checked(out.vec_mut(), inner)?;
                    }
                    None => out.push(item)?,
                }
            }
            Ok(Value::array(out.into_vec()))
        }
    }
}

fn size_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::from(match arg_at(args, 0).plain() {
        Value::Null => return Ok(Value::Null),
        Value::Array(items) => items.len(),
        // Counted exactly on every target.
        Value::Range(range) => {
            return Ok(Value::Number(lina_value::Number::from_u64(range.count())));
        }
        Value::Object(object) => object.len(),
        Value::String(text) => char_len(text),
        Value::Binary(bytes) => bytes.len(),
        other => match coerced_text(other) {
            Some(text) => char_len(&text),
            None => return Err(no_overload("sizeOf", args)),
        },
    }))
}

fn is_empty(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::Bool(match arg_at(args, 0).plain() {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(object) => object.is_empty(),
        Value::String(text) => text.is_empty(),
        Value::Binary(bytes) => bytes.is_empty(),
        _ => false,
    }))
}

fn concat(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if let Some(result) = temporal_concat(arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        return result;
    }
    match (arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        (Value::Object(a), Value::Object(b)) => {
            interp.check_len(a.len().saturating_add(b.len()))?;
            let mut entries = a.to_entries();
            entries.extend(b.iter().cloned());
            Ok(Value::Object(Object::from_entries(entries)))
        }
        (a, b) => match (a.items(), b.items()) {
            (Some(a), Some(b)) => {
                interp.check_len(a.len().saturating_add(b.len()))?;
                let mut items = grow::Items::with_capacity(interp, a.len().saturating_add(b.len()));
                interp.extend_checked(items.vec_mut(), a)?;
                interp.extend_checked(items.vec_mut(), b)?;
                Ok(Value::array(items.into_vec()))
            }
            (Some(_), None) | (None, Some(_)) => Err(no_overload("++", args)),
            _ => match (coerced_text(a), coerced_text(b)) {
                (Some(a), Some(b)) => {
                    // Checked before the text is copied.
                    interp.check_string_len(a.len().saturating_add(b.len()))?;
                    Ok(Value::string(a + &b))
                }
                _ => Err(no_overload("++", args)),
            },
        },
    }
}

/// The temporal kinds `++` combines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Date,
    DateTime,
    LocalDateTime,
    Time,
    LocalTime,
    Zone,
}

fn part_of(value: &Value) -> Option<Part> {
    Some(match value {
        Value::Date(_) => Part::Date,
        Value::DateTime(_) => Part::DateTime,
        Value::LocalDateTime(_) => Part::LocalDateTime,
        Value::Time(_) => Part::Time,
        Value::LocalTime(_) => Part::LocalTime,
        Value::TimeZone(_) => Part::Zone,
        _ => return None,
    })
}

/// `++` of dates, times and zones, as declared: `Date ++ Time`,
/// `LocalTime ++ TimeZone` and the like. Other temporal operands are
/// coerced to the overload that keeps the most of them (`DateTime ++
/// TimeZone` keeps the local date-time), an overload one operand fits as
/// it is first; with none, they are joined as text.
fn temporal_concat(a: &Value, b: &Value) -> Option<Result<Value>> {
    use Part as P;
    const OVERLOADS: [(Part, Part); 10] = [
        (P::Date, P::Time),
        (P::Date, P::LocalTime),
        (P::Date, P::Zone),
        (P::LocalDateTime, P::Zone),
        (P::LocalTime, P::Date),
        (P::LocalTime, P::Zone),
        (P::Time, P::Date),
        (P::Zone, P::LocalDateTime),
        (P::Zone, P::Date),
        (P::Zone, P::LocalTime),
    ];
    part_of(a)?;
    part_of(b)?;
    let mut best: Option<((u8, u8), Value, Value)> = None;
    for (first, second) in OVERLOADS {
        let (Some((cost_a, left)), Some((cost_b, right))) = (as_part(a, first), as_part(b, second))
        else {
            continue;
        };
        let rank = (u8::from(cost_a > 0) + u8::from(cost_b > 0), cost_a + cost_b);
        if best.as_ref().is_none_or(|(known, _, _)| rank < *known) {
            best = Some((rank, left, right));
        }
    }
    let (_, left, right) = best?;
    combine_parts(&left, &right)
}

/// A temporal value as another part, with the cost of what it loses (0
/// for the part it is).
fn as_part(value: &Value, part: Part) -> Option<(u8, Value)> {
    use Part as P;
    let utc = lina_value::Offset::UTC;
    Some(match (value, part) {
        _ if part_of(value) == Some(part) => (0, value.clone()),
        (Value::DateTime(zoned), P::LocalDateTime) => (1, Value::LocalDateTime(zoned.datetime())),
        (Value::DateTime(zoned), P::Time) => (
            1,
            Value::Time(lina_value::OffsetTime {
                time: zoned.time(),
                offset: zoned.offset(),
            }),
        ),
        (Value::DateTime(zoned), P::Date) => (2, Value::Date(zoned.date())),
        (Value::DateTime(zoned), P::LocalTime) => (2, Value::LocalTime(zoned.time())),
        (Value::DateTime(zoned), P::Zone) => (3, Value::TimeZone(zoned.time_zone().clone())),
        (Value::LocalDateTime(local), P::Time) => (
            1,
            Value::Time(lina_value::OffsetTime {
                time: local.time(),
                offset: utc,
            }),
        ),
        (Value::LocalDateTime(local), P::Date) => (1, Value::Date(local.date())),
        (Value::LocalDateTime(local), P::LocalTime) => (2, Value::LocalTime(local.time())),
        (Value::Time(time), P::LocalTime) => (1, Value::LocalTime(time.time)),
        (Value::Time(time), P::Zone) => {
            (1, Value::TimeZone(lina_value::TimeZone::fixed(time.offset)))
        }
        _ => return None,
    })
}

fn combine_parts(a: &Value, b: &Value) -> Option<Result<Value>> {
    let out_of_range = || RuntimeError::arithmetic("the date-time is out of range");
    let at_offset = |date: &lina_value::Date, time: &lina_value::OffsetTime| -> Result<Value> {
        let local = date.to_datetime(time.time);
        let zoned = time
            .offset
            .to_timestamp(local)
            .map_err(|_| out_of_range())?
            .to_zoned(lina_value::TimeZone::fixed(time.offset));
        Ok(Value::datetime(zoned))
    };
    let in_zone =
        |local: lina_value::LocalDateTime, zone: &lina_value::TimeZone| -> Result<Value> {
            Ok(Value::datetime(
                local.to_zoned(zone.clone()).map_err(|_| out_of_range())?,
            ))
        };
    let time_in =
        |time: &lina_value::LocalTime, zone: &lina_value::TimeZone| -> Option<Result<Value>> {
            let offset = zone.to_fixed_offset().ok()?;
            Some(Ok(Value::Time(lina_value::OffsetTime {
                time: *time,
                offset,
            })))
        };
    Some(match (a, b) {
        (Value::Date(date), Value::LocalTime(time))
        | (Value::LocalTime(time), Value::Date(date)) => {
            Ok(Value::LocalDateTime(date.to_datetime(*time)))
        }
        (Value::Date(date), Value::Time(time)) | (Value::Time(time), Value::Date(date)) => {
            at_offset(date, time)
        }
        (Value::Date(date), Value::TimeZone(zone)) | (Value::TimeZone(zone), Value::Date(date)) => {
            in_zone(date.to_datetime(lina_value::LocalTime::midnight()), zone)
        }
        (Value::LocalDateTime(local), Value::TimeZone(zone))
        | (Value::TimeZone(zone), Value::LocalDateTime(local)) => in_zone(*local, zone),
        (Value::LocalTime(time), Value::TimeZone(zone))
        | (Value::TimeZone(zone), Value::LocalTime(time)) => return time_in(time, zone),
        _ => return None,
    })
}

fn to(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (Some(from), Some(to)) = (
        crate::stdlib::util::auto_number(arg_at(args, 0)),
        crate::stdlib::util::auto_number(arg_at(args, 1)),
    ) else {
        return Err(no_overload("to", args));
    };
    if let (Some(start), Some(end)) = (from.to_i64(), to.to_i64())
        && from.is_integer()
        && to.is_integer()
    {
        return Ok(Value::Range(Range { start, end }));
    }
    // Fractional bounds step by one from the start while within the end:
    // `1.5 to 3` is `[1.5, 2.5]`.
    let count = (to.to_f64() - from.to_f64()).abs().floor() + 1.0;
    if !count.is_finite() || count > interp.options().limits.max_collection_len as f64 {
        return Err(RuntimeError::limit(
            "a range would exceed the collection size limit",
        ));
    }
    let step = if to < from {
        Number::from_i64(-1)
    } else {
        Number::ONE
    };
    let mut items = Vec::with_capacity(count as usize);
    // Each item is computed, the first too: `1e3 to 0.5` starts at `1000`.
    let mut current = from.add(&Number::from_i64(0))?;
    for _ in 0..count as usize {
        interp.tick(1)?;
        let next = current.add(&step)?;
        items.push(Value::Number(current));
        current = next;
    }
    Ok(Value::array(items))
}

fn type_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // Functions report their parameters; metadata stays on the type.
    Ok(crate::stdlib::types::type_of_value(arg_at(args, 0)))
}

fn join_by(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    if arg_at(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let items = arg_at(args, 0)
        .items()
        .ok_or_else(|| no_overload("joinBy", args))?;
    let separator = coerced_text(arg_at(args, 1))
        .ok_or_else(|| expected("joinBy", 1, "String", args.get(1)))?;
    // The text is checked against the string limit as it grows.
    let mut joined = grow::Text::new(interp);
    for (index, item) in items.iter().enumerate() {
        interp.tick(1)?;
        // Only text is joined: `[1, 2] joinBy "-"` fails.
        let part = match item.plain() {
            Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
                return Err(no_overload("joinBy", args));
            }
            _ => coerced_text(&item).ok_or_else(|| join_item_error(&item))?,
        };
        if index > 0 {
            joined.push_str(&separator)?;
        }
        joined.push_str(&part)?;
    }
    Ok(Value::string(joined.into_string()))
}

/// `apply` on the text argument, a piece at a time for long text (see
/// [`crate::stdlib::util::transform_text`]).
fn text_fn(
    interp: &Interp<'_>,
    args: &[Value],
    name: &str,
    cut_after: impl Fn(char) -> bool,
    apply: impl Fn(&str) -> String,
) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        other => match coerced_text(other) {
            Some(text) => Ok(Value::string(crate::stdlib::util::transform_text(
                interp,
                &text,
                cut_after,
                |piece, _| apply(piece),
            )?)),
            None => Err(no_overload(name, args)),
        },
    }
}

fn upper(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // Each character has its capitals whatever is around it.
    text_fn(interp, args, "upper", |_| true, str::to_uppercase)
}

fn lower(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // A `Σ` is final by the letters around it, past case-ignorable marks;
    // whitespace and digits are neither.
    text_fn(
        interp,
        args,
        "lower",
        |ch| crate::stdlib::strings::unicode::is_whitespace(ch) || ch.is_ascii_digit(),
        str::to_lowercase,
    )
}

/// Removes whitespace (spec 4.8) from both ends.
fn trim(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        other => match coerced_text(other) {
            Some(text) => Ok(Value::string(
                text.trim_matches(crate::stdlib::strings::unicode::is_whitespace),
            )),
            None => Err(no_overload("trim", args)),
        },
    }
}

fn keys_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => Ok(Value::array(object.keys().map(key_value).collect())),
        _ => Err(no_overload("keysOf", args)),
    }
}

fn values_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => Ok(Value::array(object.values().cloned().collect())),
        _ => Err(no_overload("valuesOf", args)),
    }
}

fn log(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    log_at(interp, args, crate::ctx::LogLevel::Info, "log")
}

fn log_at(
    interp: &mut Interp<'_>,
    args: &[Value],
    level: crate::ctx::LogLevel,
    name: &str,
) -> Result<Value> {
    let (prefix, value) = match args {
        [value] => (String::new(), value.clone()),
        [prefix, value] => (log_prefix(prefix)?, value.clone()),
        _ => return Err(no_overload(name, args)),
    };
    let options = interp.options();
    options
        .host
        .log(level, &prefix, &value, &options.limits, interp.watch())?;
    Ok(value)
}

/// The prefix of a log call as text. A prefix that does not convert to
/// text (`null`, an Array) fails.
fn log_prefix(prefix: &Value) -> Result<String> {
    if let Some(text) = coerced_text(prefix) {
        return Ok(text);
    }
    let error = RuntimeError::type_error(format!(
        "the log prefix must be a String, got {}",
        crate::message::described(prefix)
    ));
    Err(match crate::stdlib::util::as_text_help(prefix) {
        Some(help) => error.with_help(help),
        None => error,
    })
}

fn log_debug(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    log_at(interp, args, crate::ctx::LogLevel::Debug, "logDebug")
}

fn log_info(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    log_at(interp, args, crate::ctx::LogLevel::Info, "logInfo")
}

fn log_warn(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    log_at(interp, args, crate::ctx::LogLevel::Warn, "logWarn")
}

fn log_error(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    log_at(interp, args, crate::ctx::LogLevel::Error, "logError")
}

fn log_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let level = match arg_at(args, 0).as_str() {
        Some("Debug") => crate::ctx::LogLevel::Debug,
        Some("Info") => crate::ctx::LogLevel::Info,
        Some("Warn") => crate::ctx::LogLevel::Warn,
        Some("Error") => crate::ctx::LogLevel::Error,
        _ => {
            return Err(crate::stdlib::util::expecting(
                "\"Debug\" | \"Info\" | \"Warn\" | \"Error\"",
                arg_at(args, 0),
            ));
        }
    };
    log_at(interp, &args[1..], level, "logWith")
}

/// `{xsi#type: "prefix:name" as String {nsPrefix, nsUri}}`.
fn xsi_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let name = crate::stdlib::util::text_arg(args, 0)?;
    let Value::Namespace(namespace) = arg_at(args, 1).plain() else {
        return Err(crate::stdlib::util::expecting("Namespace", arg_at(args, 1)));
    };
    let text = format!("{}:{name}", namespace.prefix);
    let value = Value::string(text).with_metadata(lina_value::Object::from_entries(vec![
        (
            lina_value::Key::new("nsPrefix"),
            Value::string(&*namespace.prefix),
        ),
        (
            lina_value::Key::new("nsUri"),
            Value::string(&*namespace.uri),
        ),
    ]));
    let key = lina_value::Key::new("type").with_namespace(Some(std::sync::Arc::new(
        lina_value::Namespace::new("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    )));
    Ok(Value::Object(lina_value::Object::from_entries(vec![(
        key, value,
    )])))
}

fn now(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::datetime(interp.now()?.clone()))
}
