//! `lina::Core` object functions.

use std::collections::HashSet;
use std::sync::Arc;

use lina_tree::Span;
use lina_value::{Items, Key, Object, Value};

use crate::error::Result;
use crate::eval::Interp;
use crate::registry::{CORE, RegistryBuilder};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{key_value, no_overload};

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        CORE,
        "entriesOf",
        1,
        1,
        "entriesOf(object: Object): Array<{ key: Key, value: Any, attributes: Object }>\nentriesOf(object: Null): Null",
        "The entries of an object, with their keys and attributes.",
        entries_of,
    ).example(r#"entriesOf({sku: "A1", qty: 2})"#, r#"[{key: "sku", value: "A1", attributes: {}}, {key: "qty", value: 2, attributes: {}}]"#);
    r.func(
        CORE,
        "namesOf",
        1,
        1,
        "namesOf(object: Object): Array<String>\nnamesOf(object: Null): Null",
        "The key names of an object, without namespaces.",
        names_of,
    )
    .example(r#"namesOf({sku: "A1", qty: 2})"#, r#"["sku", "qty"]"#);
    r.func(CORE, "--", 2, 2, "--(left: Array, right: Array): Array\n--(left: Object, right: Object | Array<String | Key> | String | Key): Object\n--(left: Null, right: Any): Null", "Removes items or entries. From an array, the items equal to an item of the right one, as `==` compares; from an object, the members named by a String, a Key or an array of them (any other item fails), or the members equal to those of another object.", remove).example(r#"{sku: "A1", qty: 2, note: "gift"} -- ["note"]"#, r#"{sku: "A1", qty: 2}"#);
}

fn attributes_object(key: &Key) -> Value {
    let entries = key
        .attributes()
        .map(|attributes| {
            attributes
                .iter()
                .map(|(name, value)| {
                    (
                        Key::new(name.name.clone()).with_namespace(name.namespace.clone()),
                        value.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Value::Object(Object::from_entries(entries))
}

fn entries_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => Ok(Value::array(
            object
                .iter()
                .map(|(key, value)| {
                    Value::Object(Object::from_entries(vec![
                        (Key::new("key"), key_value(key)),
                        (Key::new("value"), value.clone()),
                        (Key::new("attributes"), attributes_object(key)),
                    ]))
                })
                .collect(),
        )),
        _ => Err(no_overload("entriesOf", args)),
    }
}

fn names_of(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match arg_at(args, 0).plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => Ok(Value::array(
            object
                .keys()
                .map(|key| Value::String(key.name.clone()))
                .collect(),
        )),
        _ => Err(no_overload("namesOf", args)),
    }
}

fn key_name(value: &Value) -> Option<Arc<str>> {
    match value.plain() {
        Value::String(text) => Some(text.clone()),
        Value::Key(key) => Some(key.name.clone()),
        _ => None,
    }
}

fn remove(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    match (arg_at(args, 0).plain(), arg_at(args, 1).plain()) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Object(object), Value::Object(other)) => {
            // A member is identified by its full key and value, including
            // the key's namespace and attributes.
            #[allow(clippy::mutable_key_type)]
            let mut excluded = HashSet::new();
            let entry = |key: &Key, value: &Value| {
                (
                    crate::ops::Equal(Value::Key(Arc::new(key.clone()))),
                    crate::ops::Equal(value.clone()),
                )
            };
            for (index, (key, value)) in other.iter().enumerate() {
                if index.is_multiple_of(4096) {
                    interp.check_interrupt()?;
                }
                excluded.insert(entry(key, value));
            }
            let mut kept = crate::grow::Items::new(interp);
            for (index, (key, value)) in object.iter().enumerate() {
                if index.is_multiple_of(4096) {
                    interp.check_interrupt()?;
                }
                if !excluded.contains(&entry(key, value)) {
                    kept.push((key.clone(), value.clone()))?;
                }
            }
            Ok(Value::Object(Object::from_entries(kept.into_vec())))
        }
        (Value::Object(object), names) => {
            let names: HashSet<Arc<str>> = match names.items() {
                // Every item must be a name: `{a: 1} -- [1]` fails.
                Some(items) => items
                    .iter()
                    .map(|item| {
                        key_name(&item).ok_or_else(|| {
                            crate::message::mismatch(
                                "a String or a Key to remove from an Object",
                                &item,
                            )
                        })
                    })
                    .collect::<Result<_>>()?,
                None => match key_name(names) {
                    Some(name) => HashSet::from([name]),
                    None => return Err(no_overload("--", args)),
                },
            };
            Ok(Value::Object(
                object
                    .iter()
                    .filter(|(key, _)| !names.contains(&key.name))
                    .cloned()
                    .collect(),
            ))
        }
        (left, right) => match (left.items(), right.items()) {
            (Some(left), Some(right)) => {
                // Index the right side once. A range already supports
                // constant-time lookup and need not be materialized.
                #[allow(clippy::mutable_key_type)]
                let mut excluded = HashSet::new();
                if let Items::Array(items) = right {
                    for (index, item) in items.iter().enumerate() {
                        if index.is_multiple_of(4096) {
                            interp.check_interrupt()?;
                        }
                        excluded.insert(crate::ops::Equal(item.clone()));
                    }
                }
                let mut kept = crate::grow::Items::new(interp);
                for item in left.iter() {
                    interp.tick(1)?;
                    let remove = match right {
                        Items::Range(range) => range.position(&item).is_some(),
                        Items::Array(_) => excluded.contains(&crate::ops::Equal(item.clone())),
                    };
                    if !remove {
                        kept.push(item)?;
                    }
                }
                Ok(Value::array(kept.into_vec()))
            }
            _ => Err(no_overload("--", args)),
        },
    }
}
