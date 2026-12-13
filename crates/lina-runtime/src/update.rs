//! The `update` operator and Lina's `with`.
//!
//! The cases of an `update` apply in order, each to the result of the
//! cases before it: `{a: 1} update { .a -> 2, .a -> $ + 10 }` is `{a: 12}`,
//! and a case on `.a` after one on `.a.b` sees the changed `.b`. [`apply`]
//! runs one case at a time; with several routes at one node the first that
//! applies (its condition holds) replaces it. Field steps select the first
//! matching key of an object and change nothing in an array; `.items[5]!`
//! appends to an array; attribute steps change the key of the field before.

// Allowed: update paths and match flags, indexed after their lengths were
// checked.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;

use lina_value::{Attributes, Items, Key, Number, Object, QName, Str, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::node::{NameSel, Node};

pub(crate) enum PathStep<'n> {
    Field(&'n NameSel),
    Attribute(&'n NameSel),
    Index(Value),
    All,
    Filter(u32, &'n Node),
    MultiField(&'n NameSel),
}

/// The remaining path of one case.
#[derive(Clone, Copy)]
pub(crate) struct Route<'p, 'n> {
    pub case: usize,
    pub path: &'p [PathStep<'n>],
    pub create: bool,
}

/// Evaluates the cases' parts on behalf of [`apply`].
pub(crate) trait Env {
    /// The new value for `current` from case `case`, or `None` when the
    /// case's condition rejects it.
    fn replace(
        &mut self,
        interp: &mut Interp<'_>,
        case: usize,
        current: Value,
        index: Option<Value>,
    ) -> Result<Option<Value>>;
    /// Whether a `[?(…)]` path step keeps `item`.
    fn keep(
        &mut self,
        interp: &mut Interp<'_>,
        slot: u32,
        condition: &Node,
        item: &Value,
        key: Value,
    ) -> Result<bool>;
}

/// Applies the routes to `value`; `index` is its position in its parent.
pub(crate) fn apply(
    interp: &mut Interp<'_>,
    value: Value,
    index: Option<Value>,
    routes: &[Route<'_, '_>],
    env: &mut dyn Env,
) -> Result<Value> {
    interp.tick(1)?;
    for route in routes.iter().filter(|route| route.path.is_empty()) {
        if let Some(replaced) = env.replace(interp, route.case, value.clone(), index.clone())? {
            return Ok(replaced);
        }
    }
    let deeper: Vec<Route<'_, '_>> = routes
        .iter()
        .filter(|route| !route.path.is_empty())
        .copied()
        .collect();
    if deeper.is_empty() {
        return Ok(value);
    }
    match value.plain() {
        Value::Object(object) => update_object(interp, object, &deeper, env),
        Value::Array(items) => update_array(interp, Items::Array(items), &deeper, env),
        Value::Range(range) => update_array(interp, Items::Range(*range), &deeper, env),
        // A `null` that is there is kept: `case .a!` creates fields only
        // below missing values.
        _ => Ok(value),
    }
}

/// Builds the value at a missing path for the creating (`!`) cases among
/// `routes`, whose paths are not empty.
fn create(interp: &mut Interp<'_>, routes: &[Route<'_, '_>], env: &mut dyn Env) -> Result<Value> {
    interp.tick(1)?;
    let creating: Vec<Route<'_, '_>> = routes
        .iter()
        .filter(|route| route.create && !route.path.is_empty())
        .copied()
        .collect();
    match creating.first().map(|route| &route.path[0]) {
        None => Ok(Value::Null),
        Some(PathStep::Index(index)) if index.as_number().is_some() => {
            update_array(interp, Items::Array(&[]), &creating, env)
        }
        Some(_) => update_object(interp, &Object::new(), &creating, env),
    }
}

/// The field name a step selects in an object, and whether it selects every
/// key with that name.
fn field_step<'s>(step: &'s PathStep<'_>) -> Option<(NameRef<'s>, bool)> {
    match step {
        PathStep::Field(name) => Some((NameRef::Sel(name), false)),
        PathStep::MultiField(name) => Some((NameRef::Sel(name), true)),
        PathStep::Index(value) => value.as_str().map(|name| (NameRef::Text(name), false)),
        _ => None,
    }
}

enum NameRef<'s> {
    Sel(&'s NameSel),
    Text(&'s str),
}

impl NameRef<'_> {
    fn matches(&self, key: &Key) -> bool {
        match self {
            NameRef::Sel(name) => key.matches(&name.name, name.namespace_uri.as_deref()),
            NameRef::Text(name) => key.matches(name, None),
        }
    }

    fn name(&self) -> Str {
        match self {
            NameRef::Sel(name) => name.name.clone(),
            NameRef::Text(name) => Str::from(*name),
        }
    }
}

fn update_object(
    interp: &mut Interp<'_>,
    object: &Object,
    routes: &[Route<'_, '_>],
    env: &mut dyn Env,
) -> Result<Value> {
    let mut entries = object.to_entries();
    let len = entries.len();
    let mut matched = vec![false; routes.len()];
    for (position, (key, child)) in entries.iter_mut().enumerate() {
        let mut inner = Vec::new();
        let mut on_attributes = Vec::new();
        for (number, route) in routes.iter().enumerate() {
            let step = &route.path[0];
            let hit = match step {
                PathStep::All => true,
                PathStep::Filter(slot, condition) => env.keep(
                    interp,
                    *slot,
                    condition,
                    child,
                    Value::Key(Arc::new(key.clone())),
                )?,
                // `[n]` is the n-th member, as `o[n]` selects it.
                PathStep::Index(index) if index.as_number().is_some() => {
                    array_position(index, len) == Some(position)
                }
                step => match field_step(step) {
                    Some((name, all)) => (all || !matched[number]) && name.matches(key),
                    None => false,
                },
            };
            if !hit {
                continue;
            }
            matched[number] = true;
            let rest = &route.path[1..];
            match rest.first() {
                Some(PathStep::Attribute(attribute)) => on_attributes.push((
                    *attribute,
                    Route {
                        path: &rest[1..],
                        ..*route
                    },
                )),
                _ => inner.push(Route {
                    path: rest,
                    ..*route
                }),
            }
        }
        if !inner.is_empty() {
            let current = std::mem::replace(child, Value::Null);
            *child = apply(interp, current, Some(Value::from(position)), &inner, env)?;
        }
        if !on_attributes.is_empty() {
            *key = update_attributes(interp, key, &on_attributes, env)?;
        }
    }
    for (number, route) in routes.iter().enumerate() {
        if matched[number] || !route.create {
            continue;
        }
        if let PathStep::Index(index) = &route.path[0]
            && index.as_number().is_some()
        {
            return Err(uncreatable(
                index,
                "an Object has no member at that position, and a new member needs a key: write `.name!`",
            ));
        }
        let Some((name, _)) = field_step(&route.path[0]) else {
            continue;
        };
        // An earlier case may have created the field already.
        if entries.iter().any(|(key, _)| name.matches(key)) {
            continue;
        }
        let rest = &route.path[1..];
        let key = Key::new(name.name());
        if let Some(PathStep::Attribute(attribute)) = rest.first() {
            let attribute_route = Route {
                path: &rest[1..],
                ..*route
            };
            let key = update_attributes(interp, &key, &[(*attribute, attribute_route)], env)?;
            entries.push((key, Value::Null));
            continue;
        }
        let created = if rest.is_empty() {
            env.replace(interp, route.case, Value::Null, None)?
        } else {
            let inner = Route {
                path: rest,
                ..*route
            };
            Some(create(interp, &[inner], env)?)
        };
        if let Some(created) = created {
            entries.push((key, created));
        }
    }
    interp.check_len(entries.len())?;
    Ok(Value::Object(Object::from_entries(entries)))
}

fn update_array(
    interp: &mut Interp<'_>,
    items: Items<'_>,
    routes: &[Route<'_, '_>],
    env: &mut dyn Env,
) -> Result<Value> {
    let len = items.len();
    interp.check_len(len)?;
    let mut updated = Vec::with_capacity(len.min(1 << 16));
    let mut matched = vec![false; routes.len()];
    for (position, item) in items.iter().enumerate() {
        if position.is_multiple_of(4096) {
            interp.check_interrupt()?;
        }
        let mut inner = Vec::new();
        for (number, route) in routes.iter().enumerate() {
            let hit = match &route.path[0] {
                PathStep::All => true,
                PathStep::Filter(slot, condition) => {
                    env.keep(interp, *slot, condition, &item, Value::from(position))?
                }
                PathStep::Index(index) => array_position(index, len) == Some(position),
                // Field steps do not reach into arrays.
                _ => false,
            };
            if hit {
                matched[number] = true;
                inner.push(Route {
                    path: &route.path[1..],
                    ..*route
                });
            }
        }
        updated.push(if inner.is_empty() {
            item
        } else {
            apply(interp, item, Some(Value::from(position)), &inner, env)?
        });
    }
    // `[n]!` past the end appends; before the start there is no place for
    // the item, and putting it at either end would be a guess.
    if let Some((route, index)) = routes
        .iter()
        .enumerate()
        .find_map(|(number, route)| match &route.path[0] {
            PathStep::Index(index)
                if !matched[number] && route.create && index.as_number().is_some() =>
            {
                Some((route, index))
            }
            _ => None,
        })
    {
        if index.as_number().is_some_and(Number::is_negative) {
            return Err(uncreatable(
                index,
                "the index is before the start of the array, and `!` appends only past the end",
            ));
        }
        let inner = Route {
            path: &route.path[1..],
            ..*route
        };
        let created = if inner.path.is_empty() {
            env.replace(interp, route.case, Value::Null, Some(Value::from(len)))?
        } else {
            Some(create(interp, &[inner], env)?)
        };
        if let Some(created) = created {
            updated.push(created);
        }
    }
    interp.check_len(updated.len())?;
    Ok(Value::array(updated))
}

/// The error of a `[n]!` step that cannot create the value at `index`.
fn uncreatable(index: &Value, reason: &str) -> RuntimeError {
    RuntimeError::type_error(format!("`update` cannot create `[{index:?}]!`: {reason}"))
        .with_kind_label(crate::error::kind::INVALID_ARGUMENT)
}

fn array_position(index: &Value, len: usize) -> Option<usize> {
    let index = index.as_number().and_then(Number::to_i64)?;
    let len = len as i64;
    let position = if index < 0 { len + index } else { index };
    (0..len).contains(&position).then_some(position as usize)
}

/// Applies attribute steps (`.a.@x`) to the key of the field `a`.
fn update_attributes(
    interp: &mut Interp<'_>,
    key: &Key,
    routes: &[(&NameSel, Route<'_, '_>)],
    env: &mut dyn Env,
) -> Result<Key> {
    let mut attributes: Vec<(QName, Value)> = key
        .attributes()
        .map(|attributes| attributes.iter().cloned().collect())
        .unwrap_or_default();
    let matches = |qname: &QName, name: &NameSel| {
        *qname.name == *name.name
            && name.namespace_uri.as_deref().is_none_or(|uri| {
                qname
                    .namespace
                    .as_ref()
                    .is_some_and(|namespace| &*namespace.uri == uri)
            })
    };
    let mut changed = false;
    for (name, route) in routes {
        match attributes
            .iter_mut()
            .find(|(qname, _)| matches(qname, name))
        {
            Some((_, value)) => {
                let current = std::mem::replace(value, Value::Null);
                *value = apply(interp, current, None, std::slice::from_ref(route), env)?;
                changed = true;
            }
            None if route.create => {
                let created = if route.path.is_empty() {
                    env.replace(interp, route.case, Value::Null, None)?
                } else {
                    Some(create(interp, std::slice::from_ref(route), env)?)
                };
                if let Some(created) = created {
                    attributes.push((QName::local(name.name.clone()), created));
                    changed = true;
                }
            }
            None => {}
        }
    }
    if !changed {
        return Ok(key.clone());
    }
    let mut result = Attributes::new();
    for (qname, value) in attributes {
        result.push(qname, value);
    }
    Ok(key.clone().with_attributes(result))
}

/// Lina's `value with { a.b: replacement }`: sets the value at a path,
/// creating objects along the way and replacing a null on it. Only Objects
/// have fields to set: on an Array the path would be a guess, so it fails
/// as on any other value (`xs map ($ with {…})` sets it in every item).
pub(crate) fn with_path(value: Value, path: &[Str], replacement: Value) -> Result<Value> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(replacement);
    };
    match value.plain() {
        Value::Object(object) => {
            let mut entries = object.to_entries();
            match entries.iter_mut().find(|(key, _)| key.name == *first) {
                Some((_, child)) => {
                    let current = std::mem::replace(child, Value::Null);
                    *child = with_path(current, rest, replacement)?;
                }
                None => entries.push((
                    Key::new(first.clone()),
                    with_path(Value::Object(Object::new()), rest, replacement)?,
                )),
            }
            Ok(Value::Object(Object::from_entries(entries)))
        }
        Value::Null => with_path(Value::Object(Object::new()), path, replacement),
        other => Err(RuntimeError::type_error(format!(
            "`with` cannot set `{first}` on {}",
            other.type_name()
        ))),
    }
}
