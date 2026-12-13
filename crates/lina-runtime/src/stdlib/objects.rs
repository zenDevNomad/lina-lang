//! `lina::core::Objects`.
//!
//! Callbacks take `(value, key)` and are checked for that exact parameter
//! count. Unlike most Core functions, the set functions reject null.

use std::collections::HashMap;

use lina_tree::Span;
use lina_value::{Key, Object, Value};

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{
    attributes_value, callback, criterion, expecting, key_value, number_like, unable_to_call,
};

pub(crate) const MODULE: &str = "lina::core::Objects";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "divideBy",
        2,
        2,
        "divideBy(items: Object, amount: Number): Array<Object>",
        "Splits an object into consecutive objects of `amount` entries; the last may have fewer. `amount` must be a whole number of at least 1.",
        divide_by,
    )
    .example(
        r#"Objects::divideBy({a: 1, b: 2, c: 3}, 2)"#,
        r#"[{a: 1, b: 2}, {c: 3}]"#,
    );
    r.func(
        MODULE,
        "entrySet",
        1,
        1,
        "entrySet(obj: Object): Array<{ key: Key, value: Any, attributes: Object }>",
        "The entries of an object, each with its key, value and key attributes.",
        entry_set,
    )
    .example(
        r#"Objects::entrySet({sku: "A1", qty: 2})"#,
        r#"[{key: "sku", value: "A1", attributes: {}}, {key: "qty", value: 2, attributes: {}}]"#,
    );
    r.func(
        MODULE,
        "everyEntry",
        2,
        2,
        "everyEntry(object: Object, condition: (value: Any, key: Key) -> Boolean): Boolean\neveryEntry(object: Null, condition: (value: Nothing, key: Nothing) -> Boolean): Boolean",
        "True when the condition holds for every entry; true for an empty object or null.",
        every_entry,
    ).example(r#"Objects::everyEntry({net: 10, tax: 2}, (v, k) -> v > 0)"#, r#"true"#);
    r.func(
        MODULE,
        "keySet",
        1,
        1,
        "keySet(obj: { (K)?: V }): Array<Key>",
        "The keys of an object, with their namespaces and attributes.",
        key_set,
    )
    .example(
        r#"Objects::keySet({sku: "A1", qty: 2})"#,
        r#"["sku", "qty"]"#,
    );
    r.func(
        MODULE,
        "mergeWith",
        2,
        2,
        "mergeWith(source: Object, with: Object): Object\nmergeWith(source: Null, with: Object): Object\nmergeWith(source: Object, with: Null): Object",
        "The source entries whose keys `with` lacks, followed by all entries of `with`.",
        merge_with,
    ).example(r#"Objects::mergeWith({sku: "A1", qty: 1}, {qty: 3, gift: true})"#, r#"{sku: "A1", qty: 3, gift: true}"#);
    r.func(
        MODULE,
        "nameSet",
        1,
        1,
        "nameSet(obj: Object): Array<String>",
        "The key names of an object, without namespaces.",
        name_set,
    )
    .example(
        r#"Objects::nameSet({sku: "A1", qty: 2})"#,
        r#"["sku", "qty"]"#,
    );
    r.func(
        MODULE,
        "someEntry",
        2,
        2,
        "someEntry(obj: Object, condition: (value: Any, key: Key) -> Boolean): Boolean\nsomeEntry(obj: Null, condition: (value: Nothing, key: Nothing) -> Boolean): Boolean",
        "True when the condition holds for at least one entry; false for an empty object or null.",
        some_entry,
    ).example(r#"Objects::someEntry({net: 10, tax: 0}, (v, k) -> v == 0)"#, r#"true"#);
    r.func(
        MODULE,
        "takeWhile",
        2,
        2,
        "takeWhile(obj: Object, condition: (value: Any, key: Key) -> Boolean): Object",
        "The leading entries for which the condition holds.",
        take_while,
    )
    .example(
        r#"Objects::takeWhile({a: 1, b: 2, c: 9, d: 1}, (v, k) -> v < 5)"#,
        r#"{a: 1, b: 2}"#,
    );
    r.func(
        MODULE,
        "valueSet",
        1,
        1,
        "valueSet(obj: { (K)?: V }): Array<Any>",
        "The values of an object.",
        value_set,
    )
    .example(r#"Objects::valueSet({sku: "A1", qty: 2})"#, r#"["A1", 2]"#);
}

fn object<'v>(args: &'v [Value], expected: &str) -> Result<&'v Object> {
    arg_at(args, 0)
        .as_object()
        .ok_or_else(|| expecting(expected, arg_at(args, 0)))
}

/// The object argument of a function with a null overload: `None` for null.
fn nullable_object(args: &[Value]) -> Result<Option<&Object>> {
    if arg_at(args, 0).is_null() {
        return Ok(None);
    }
    object(args, "Object").map(Some)
}

/// Splits the object into objects of `amount` entries; the last may have
/// fewer. The size is a whole number of at least one, as for arrays.
fn divide_by(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let source = object(args, "Object")?;
    let amount = number_like(args, 1)?;
    let size = crate::stdlib::arrays::chunk_size(&amount)?;
    let mut chunks = Vec::new();
    for chunk in source.entries().chunks(size) {
        interp.tick(1)?;
        chunks.push(Value::Object(Object::from_entries(chunk.to_vec())));
    }
    Ok(Value::array(chunks))
}

fn entry_set(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let source = object(args, "Object")?;
    let mut entries = Vec::with_capacity(source.len());
    for (key, value) in source.iter() {
        interp.tick(1)?;
        entries.push(Value::Object(Object::from_entries(vec![
            (Key::new("key"), key_value(key)),
            (Key::new("value"), value.clone()),
            (Key::new("attributes"), attributes_value(key)),
        ])));
    }
    Ok(Value::array(entries))
}

fn key_set(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let source = object(args, "{K?: V}")?;
    Ok(Value::array(source.keys().map(key_value).collect()))
}

fn name_set(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let source = object(args, "Object")?;
    Ok(Value::array(
        source
            .keys()
            .map(|key| Value::String(key.name.clone()))
            .collect(),
    ))
}

fn value_set(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let source = object(args, "{K?: V}")?;
    Ok(Value::array(source.values().cloned().collect()))
}

/// Calls a `(value, key)` criteria on every entry until `stop` matches its
/// result, returning the index where it stopped.
fn scan(
    interp: &mut Interp<'_>,
    source: &Object,
    criteria: &Value,
    stop: bool,
    span: Span,
) -> Result<Option<usize>> {
    for (index, (key, value)) in source.iter().enumerate() {
        interp.tick(1)?;
        let result = interp.call(criteria, &[value.clone(), key_value(key)], span)?;
        if criterion(&result)? == stop {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

fn every_entry(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("everyEntry", args, 1, 2)?;
    let Some(source) = nullable_object(args)? else {
        return Ok(Value::Bool(true));
    };
    let failed = scan(interp, source, criteria, false, span)?;
    Ok(Value::Bool(failed.is_none()))
}

fn some_entry(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("someEntry", args, 1, 2)?;
    let Some(source) = nullable_object(args)? else {
        return Ok(Value::Bool(false));
    };
    let found = scan(interp, source, criteria, true, span)?;
    Ok(Value::Bool(found.is_some()))
}

fn take_while(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback("takeWhile", args, 1, 2)?;
    if arg_at(args, 0).is_null() {
        return Err(unable_to_call("takeWhile", args));
    }
    let source = object(args, "Object")?;
    let end = scan(interp, source, criteria, false, span)?.unwrap_or(source.len());
    Ok(Value::Object(Object::from_entries(
        source.entries().get(..end).unwrap_or_default().to_vec(),
    )))
}

/// A `with` key without a namespace replaces source keys of that name in
/// any namespace; a namespaced one only those in its namespace.
fn merge_with(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (source, with) = match (arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        (Value::Object(source), Value::Object(with)) => (source, with),
        (Value::Null, Value::Object(_)) => return Ok(arg_at(args, 1).clone()),
        (Value::Object(_), Value::Null) => return Ok(arg_at(args, 0).clone()),
        _ => {
            return Err(crate::stdlib::util::no_overload_in(
                MODULE,
                "mergeWith",
                args,
            ));
        }
    };
    // The namespaces each `with` name appears in; `None` matches any.
    let mut replacing: HashMap<&str, Vec<Option<&str>>> = HashMap::new();
    for key in with.keys() {
        replacing
            .entry(&key.name)
            .or_default()
            .push(key.namespace.as_ref().map(|namespace| &*namespace.uri));
    }
    let mut entries = Vec::with_capacity(source.len().saturating_add(with.len()));
    for (key, value) in source.iter() {
        interp.tick(1)?;
        let replaced = replacing.get(&*key.name).is_some_and(|namespaces| {
            namespaces
                .iter()
                .any(|namespace| key.matches(&key.name, *namespace))
        });
        if !replaced {
            entries.push((key.clone(), value.clone()));
        }
    }
    entries.extend(with.iter().cloned());
    interp.check_len(entries.len())?;
    Ok(Value::Object(Object::from_entries(entries)))
}
