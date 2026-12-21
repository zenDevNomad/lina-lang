//! Selectors: `.a`, `.*a`, `..a`, `.@a`, `.&a`, `.#`, `.^a`, `[n]`, `[a to b]`.
//!
//! A selection remembers the keys it was found under, so attribute and
//! namespace selectors (`payload.order.@id`) can read them. Selecting from
//! `null` gives `null`; selecting a name from an array selects it from each
//! object in the array.

// Allowed: indexes and ranges are normalised against the selected value's
// length before they are used.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use lina_tree::{SelectorModifier, Span};
use lina_value::{Key, Object, Value};

use crate::error::{ErrorKind, Result, RuntimeError};
use crate::eval::Interp;
use crate::node::{NameSel, SelectorNode};

pub(crate) enum Selection {
    Value(Value),
    /// Keep a single result inline. Its key is needed for `.@` and `.#`
    /// and a present null still answers `true` to the existence test.
    Entry((Key, Value)),
    Entries(Vec<(Key, Value)>),
    Missing,
}

impl Selection {
    pub(crate) fn into_value(self) -> Value {
        match self {
            Selection::Value(value) => value,
            Selection::Entry((key, value)) => carry_attributes(&key, value),
            Selection::Entries(entries) => Value::array(
                entries
                    .into_iter()
                    .map(|(key, value)| carry_key(&key, value))
                    .collect(),
            ),
            Selection::Missing => Value::Null,
        }
    }

    fn entries(&self) -> &[(Key, Value)] {
        match self {
            Selection::Entry(entry) => std::slice::from_ref(entry),
            Selection::Entries(entries) => entries,
            _ => &[],
        }
    }

    fn exists(&self) -> bool {
        match self {
            Selection::Value(value) => !value.is_null(),
            Selection::Entry(_) => true,
            Selection::Entries(entries) => !entries.is_empty(),
            Selection::Missing => false,
        }
    }
}

fn entries(entries: Vec<(Key, Value)>) -> Selection {
    if entries.is_empty() {
        Selection::Missing
    } else {
        Selection::Entries(entries)
    }
}

pub(crate) fn apply_modifier(
    result: Result<Selection>,
    modifier: SelectorModifier,
    span: Span,
) -> Result<Value> {
    match modifier {
        SelectorModifier::None => result.map(Selection::into_value),
        SelectorModifier::Exists => match result {
            Ok(selection) => Ok(Value::Bool(selection.exists())),
            Err(error) if error.is_catchable() => Ok(Value::Bool(false)),
            Err(error) => Err(error),
        },
        // A required selection must find a value that is not null.
        SelectorModifier::Required => {
            let selection = result?;
            let message = if selection.exists() {
                let value = selection.into_value();
                if !value.is_null() {
                    return Ok(value);
                }
                "the required selection is null"
            } else {
                "the required selection is missing"
            };
            Err(RuntimeError::new(ErrorKind::MissingValue, message).at(span))
        }
    }
}

fn name_matches(key: &Key, selector: &NameSel) -> bool {
    key.matches(&selector.name, selector.namespace_uri.as_deref())
}

/// The error for a selector that does not apply to the value:
/// ``cannot select `.name` from Number `5` ``.
pub(crate) fn selector_error(selector: &str, value: &Value, name: Option<&str>) -> RuntimeError {
    let prefix = match selector {
        "Descendants Selector .." => "..",
        "MultiValue Selector (.*)" => ".*",
        "Object Key Filter (.&)" => ".&",
        _ => ".",
    };
    let shown = match name {
        Some(name) => format!("`{prefix}{name}`"),
        None => format!("`{prefix}`"),
    };
    let call = crate::stdlib::util::no_overload_shown(selector, &[]);
    RuntimeError {
        message: format!(
            "cannot select {shown} from {}",
            crate::message::described(value)
        ),
        ..call
    }
}

fn select_error(what: &str, value: &Value) -> RuntimeError {
    RuntimeError::type_error(format!(
        "cannot select {what} from {}",
        crate::message::described(value)
    ))
}

/// [`select_error`] with the help to write a scalar as text first
/// (`(42 as String)[0]`).
fn text_select_error(what: &str, value: &Value) -> RuntimeError {
    let error = select_error(what, value);
    match crate::stdlib::util::as_text_help(value) {
        Some(help) => error.with_help(help),
        None => error,
    }
}

pub(crate) fn select(
    interp: &mut Interp<'_>,
    target: Selection,
    selector: &SelectorNode,
    argument: Option<&Value>,
) -> Result<Selection> {
    match selector {
        SelectorNode::Attribute(name) => return attributes(&target, name.as_ref(), true),
        // `.*@name` reads attributes of a multi-valued selection only; on a
        // single element it is null.
        SelectorNode::MultiAttribute(name) => {
            if matches!(target, Selection::Entry(_)) {
                return Ok(Selection::Missing);
            }
            return attributes(&target, name.as_ref(), false);
        }
        SelectorNode::Namespace => return namespace(&target),
        SelectorNode::AttributeIndex(_) => {
            let name = argument_name(argument)?;
            let selector = NameSel {
                name: name.into(),
                namespace_uri: None,
            };
            return attributes(&target, Some(&selector), true);
        }
        _ => {}
    }
    // The metadata of a selection that found nothing is null, unlike that
    // of a null value (`{a: 1}.x.^`, `null.^`).
    if matches!(selector, SelectorNode::Metadata(_)) && matches!(target, Selection::Missing) {
        return Ok(Selection::Missing);
    }
    let missing = matches!(target, Selection::Missing);
    let value = target.into_value();
    // A range of a null that is a value of its own (`null[0 to 1]`)
    // fails; the evaluator makes that of a selection's null result null.
    if let (SelectorNode::Index(_), Some(argument)) = (selector, argument)
        && matches!(argument.plain(), Value::Range(_))
        && value.is_null()
        && !missing
    {
        return Err(dynamic_selector_error(&value, argument));
    }
    match selector {
        SelectorNode::Field(name) => field(&value, name, true),
        SelectorNode::MultiField(name) => field(&value, name, false),
        // `..name` takes the first field of each object with the name,
        // `..*name` every one.
        SelectorNode::Descendants(name) => {
            let mut found = Vec::new();
            descendants(interp, &value, Some((name, true)), &mut found)?;
            Ok(entries(found))
        }
        SelectorNode::DescendantsMulti(name) => {
            let mut found = Vec::new();
            descendants(interp, &value, Some((name, false)), &mut found)?;
            Ok(entries(found))
        }
        SelectorNode::AllValues => all_values(&value),
        // `..` alone lists every value below, in pre-order, the items of
        // arrays too; like every selection, one that finds nothing is null.
        // The keys keep their attributes for `..@id`.
        SelectorNode::AllDescendants => {
            let mut found = Vec::new();
            descendants(interp, &value, None, &mut found)?;
            Ok(entries(found))
        }
        SelectorNode::KeyValue(name) => key_value(&value, name.as_ref()),
        SelectorNode::Metadata(name) => Ok(match (value.visible_metadata(), name) {
            (Some(metadata), Some(name)) => match metadata.get(name) {
                Some(value) => Selection::Value(value.clone()),
                None => Selection::Missing,
            },
            (Some(metadata), None) => Selection::Value(Value::Object(metadata.into_owned())),
            // Every value has metadata, possibly none: `5.^` is `{}`.
            (None, None) => Selection::Value(Value::Object(Object::default())),
            (None, Some(_)) => Selection::Missing,
        }),
        SelectorNode::Index(_) => index(interp, &value, argument.unwrap_or(&lina_value::NULL)),
        SelectorNode::MultiIndex(_) => {
            let name = NameSel {
                name: argument_name(argument)?.into(),
                namespace_uri: None,
            };
            field(&value, &name, false)
        }
        SelectorNode::KeyValueIndex(_) => {
            let name = NameSel {
                name: argument_name(argument)?.into(),
                namespace_uri: None,
            };
            key_value(&value, Some(&name))
        }
        SelectorNode::Filter { .. }
        | SelectorNode::Attribute(_)
        | SelectorNode::MultiAttribute(_)
        | SelectorNode::Namespace
        | SelectorNode::AttributeIndex(_) => {
            Err(RuntimeError::internal("selector handled elsewhere"))
        }
    }
}

fn argument_name(argument: Option<&Value>) -> Result<String> {
    match argument.map(Value::plain) {
        Some(Value::String(name)) => Ok(name.to_string()),
        Some(Value::Key(key)) => Ok(key.name.to_string()),
        Some(other) => Err(RuntimeError::type_error(format!(
            "a selector name must be a String, got {}",
            crate::message::described(other)
        ))),
        None => Err(RuntimeError::internal("selector argument missing")),
    }
}

pub(crate) fn field(value: &Value, name: &NameSel, single: bool) -> Result<Selection> {
    match value.plain() {
        Value::Null => Ok(Selection::Missing),
        Value::Object(object) => {
            let uri = name.namespace_uri.as_deref();
            if single {
                return Ok(object
                    .get_entry(&name.name, uri)
                    .cloned()
                    .map_or(Selection::Missing, Selection::Entry));
            }
            Ok(entries(
                object
                    .get_all(&name.name, uri)
                    .into_iter()
                    .cloned()
                    .collect(),
            ))
        }
        Value::Array(items) => {
            let mut found = Vec::new();
            for item in items.iter() {
                collect_field(item, name, single, &mut found);
            }
            Ok(entries(found))
        }
        // A range selects from its numbers, which have no fields.
        Value::Range(_) if single => Ok(Selection::Missing),
        _ if !single => Err(selector_error(
            "MultiValue Selector (.*)",
            value,
            Some(&name.name),
        )),
        // A number is not an epoch date-time and text is not a date: they
        // have no fields (`d as Date`.year selects from a date).
        // A namespace selects like the object it shows as,
        // `{uri: …, prefix: …}`.
        Value::Namespace(namespace) => Ok(match &*name.name {
            "uri" => Selection::Value(Value::string(namespace.uri.as_ref())),
            "prefix" => Selection::Value(Value::string(namespace.prefix.as_ref())),
            _ => Selection::Missing,
        }),
        other => match temporal_field(other, &name.name) {
            Some(Some(value)) => Ok(Selection::Value(value)),
            Some(None) => Ok(Selection::Missing),
            None => Err(selector_error("Value Selector", value, Some(&name.name))),
        },
    }
}

/// A component of a date, time or period (`d.year`, `t.timezone`,
/// `|PT5H|.hours`): `None` when the value has no components, `Some(None)`
/// for a name it lacks.
fn temporal_field(value: &Value, name: &str) -> Option<Option<Value>> {
    use jiff::civil::{Date, Time};
    let number = |value: i64| Some(Value::from(value));
    let date_field = |date: Date| match name {
        "year" => number(i64::from(date.year())),
        "month" => number(i64::from(date.month())),
        "day" => number(i64::from(date.day())),
        "dayOfWeek" => number(i64::from(date.weekday().to_monday_one_offset())),
        "dayOfYear" => number(i64::from(date.day_of_year())),
        "quarter" => number(i64::from((date.month() - 1) / 3 + 1)),
        _ => None,
    };
    let time_field = |time: Time| match name {
        "hour" => number(i64::from(time.hour())),
        "minutes" => number(i64::from(time.minute())),
        "seconds" => number(i64::from(time.second())),
        "milliseconds" => number(i64::from(time.subsec_nanosecond() / 1_000_000)),
        "nanoseconds" => number(i64::from(time.subsec_nanosecond())),
        _ => None,
    };
    let offset_field = |offset: jiff::tz::Offset| match name {
        "timezone" => Some(Value::TimeZone(jiff::tz::TimeZone::fixed(offset))),
        "offsetSeconds" => number(i64::from(offset.seconds())),
        _ => None,
    };
    Some(match value {
        Value::Date(date) => date_field(*date),
        Value::LocalTime(time) => time_field(*time),
        Value::LocalDateTime(datetime) => {
            date_field(datetime.date()).or_else(|| time_field(datetime.time()))
        }
        Value::Time(time) => time_field(time.time).or_else(|| offset_field(time.offset)),
        // A date-time in a region zone reports the region (`Europe/Berlin`),
        // which it keeps through `>>` and arithmetic.
        Value::DateTime(zoned) if name == "timezone" => {
            Some(Value::TimeZone(zoned.time_zone().clone()))
        }
        Value::DateTime(zoned) => date_field(zoned.date())
            .or_else(|| time_field(zoned.time()))
            .or_else(|| offset_field(zoned.offset())),
        Value::Period(lina_value::Period::Date {
            years,
            months,
            days,
        }) => match name {
            "years" => number(i64::from(*years)),
            "months" => number(i64::from(*months)),
            "days" => number(i64::from(*days)),
            _ => None,
        },
        // A duration's fields: the day count, the hour and minute parts,
        // and the total seconds.
        Value::Period(lina_value::Period::Duration { seconds, .. }) => match name {
            "days" => number(seconds / 86_400),
            "hours" => number(seconds / 3_600 % 24),
            "minutes" => number(seconds / 60 % 60),
            "seconds" => number(*seconds),
            _ => None,
        },
        // The date part's fields, and the time part's as for a duration.
        Value::Period(lina_value::Period::Combined {
            years,
            months,
            days,
            nanos,
        }) => {
            let seconds = nanos.div_euclid(1_000_000_000);
            match name {
                "years" => number(i64::from(*years)),
                "months" => number(i64::from(*months)),
                "days" => number(i64::from(*days)),
                "hours" => number(seconds / 3_600),
                "minutes" => number(seconds / 60 % 60),
                "seconds" => number(seconds),
                _ => None,
            }
        }
        _ => return None,
    })
}

/// Collects a field from an item of an array. Only objects count, one level
/// deep: `[[{a: 1}]].a` is null.
fn collect_field(item: &Value, name: &NameSel, single: bool, found: &mut Vec<(Key, Value)>) {
    let Value::Object(object) = item.plain() else {
        return;
    };
    if single {
        if let Some(entry) = object.get_entry(&name.name, name.namespace_uri.as_deref()) {
            found.push(entry.clone());
        }
    } else {
        found.extend(
            object
                .get_all(&name.name, name.namespace_uri.as_deref())
                .into_iter()
                .cloned(),
        );
    }
}

fn all_values(value: &Value) -> Result<Selection> {
    match value.plain() {
        Value::Null => Ok(Selection::Missing),
        Value::Object(object) => Ok(entries(object.to_entries())),
        Value::Array(items) => {
            let mut found = Vec::new();
            for item in items.iter() {
                if let Some(object) = item.as_object() {
                    found.extend(object.iter().cloned());
                }
            }
            Ok(entries(found))
        }
        other => Err(select_error("all values", other)),
    }
}

/// Matches at any depth, each object's own fields before the matches in
/// its fields, without recursion because input can be deeply nested.
/// The values below `value`: those of the fields with a name (only the
/// first of each object when the flag is set), or all of them.
fn descendants(
    interp: &mut Interp<'_>,
    value: &Value,
    name: Option<(&NameSel, bool)>,
    found: &mut Vec<(Key, Value)>,
) -> Result<()> {
    // Only objects and arrays have descendants; a missing value has none,
    // other values fail.
    if value.is_null() {
        return Ok(());
    }
    if !matches!(value.plain(), Value::Object(_) | Value::Array(_)) {
        return Err(selector_error("Descendants Selector ..", value, None).null_cause(&[value]));
    }
    // A named selection lists an object's own matching
    // fields before the matches inside its fields; `..` alone lists every
    // value in pre-order.
    let own = |container: &Value, found: &mut Vec<(Key, Value)>| {
        if let Some((name, first_only)) = name
            && let Value::Object(object) = container.plain()
        {
            for (key, child) in object.entries() {
                if name_matches(key, name) {
                    found.push((key.clone(), child.clone()));
                    if first_only {
                        break;
                    }
                }
            }
        }
    };
    own(value, found);
    // Each stack entry is a container and the index of its next child.
    let mut stack: Vec<(Value, usize)> = vec![(value.clone(), 0)];
    while let Some((container, next)) = stack.last_mut() {
        let index = *next;
        *next = (*next).saturating_add(1);
        let child = match container.plain() {
            Value::Object(object) => object.entries().get(index).map(|(key, child)| {
                if name.is_none() {
                    found.push((key.clone(), child.clone()));
                }
                child.clone()
            }),
            Value::Array(items) => items.get(index).map(|child| {
                if name.is_none() {
                    found.push((Key::new(""), child.clone()));
                }
                child.clone()
            }),
            _ => None,
        };
        match child {
            Some(child) => {
                interp.tick(1)?;
                // A value of shared parts can have exponentially many
                // descendants: the selection stops at the collection limit.
                interp.check_len(found.len())?;
                if matches!(child.plain(), Value::Object(_) | Value::Array(_)) {
                    own(&child, found);
                    stack.push((child, 0));
                }
            }
            None => {
                stack.pop();
            }
        }
    }
    Ok(())
}

fn key_value(value: &Value, name: Option<&NameSel>) -> Result<Selection> {
    match value.plain() {
        Value::Null => Ok(Selection::Missing),
        Value::Object(object) => {
            let kept: Vec<_> = match name {
                Some(name) => object
                    .matching(&name.name, name.namespace_uri.as_deref())
                    .map(|(_, pair)| pair.clone())
                    .collect(),
                None => object.entries().to_vec(),
            };
            if kept.is_empty() {
                Ok(Selection::Missing)
            } else {
                Ok(Selection::Value(Value::Object(Object::from_entries(kept))))
            }
        }
        Value::Array(items) => {
            let mut results = Vec::new();
            // Only object items hold pairs: `[{b: 1}, 2, [{b: 3}]].&b` is
            // `[{b: 1}]`.
            for item in items.iter() {
                if !matches!(item.plain(), Value::Object(_)) {
                    continue;
                }
                if let Selection::Value(found) = key_value(item, name)? {
                    results.push(found);
                }
            }
            Ok(if results.is_empty() {
                Selection::Missing
            } else {
                Selection::Value(Value::array(results))
            })
        }
        _ => Err(selector_error(
            "Object Key Filter (.&)",
            value,
            name.map(|n| &*n.name),
        )),
    }
}

/// A selected value keeps the attributes of the key it was found under.
pub(crate) fn carry_attributes(key: &Key, value: Value) -> Value {
    match &key.attributes {
        Some(attributes) if !attributes.is_empty() => value.with_attributes(attributes.clone()),
        _ => value,
    }
}

/// An item of a multi-value selection, or a value an object function
/// (`mapObject`, `filterObject`, `pluck`) passes on, keeps the attributes
/// and the namespace of its key: `x.a.*item map $.#` is
/// the namespace of each `item`. A single selected value keeps only the
/// attributes: `((v) -> v.#)(x.a.item)` is null.
pub(crate) fn carry_key(key: &Key, value: Value) -> Value {
    let value = carry_attributes(key, value);
    match &key.namespace {
        Some(namespace) => value.with_key_namespace(namespace.clone()),
        None => value,
    }
}

fn attributes(target: &Selection, name: Option<&NameSel>, single: bool) -> Result<Selection> {
    // A value selected earlier (a lambda's `$`) carries its key's attributes.
    if let Selection::Value(value) = target
        && let Some(carried) = value.attributes()
    {
        let selection =
            Selection::Entry((Key::new("").with_attributes(carried.clone()), Value::Null));
        return attributes(&selection, name, single);
    }
    // A Key value (`$$` of `pluck`, an item of `keysOf`) carries its own
    // attributes; without any, `.@` is null.
    if let Selection::Value(Value::Key(key)) = target {
        if key
            .attributes()
            .is_none_or(|attributes| attributes.is_empty())
        {
            return Ok(Selection::Missing);
        }
        let selection = Selection::Entry(((**key).clone(), Value::Null));
        return attributes(&selection, name, single);
    }
    // Items selected earlier keep their attributes: `groups.ontime.@no`.
    if let Selection::Value(Value::Array(items)) = target
        && items.iter().any(|item| item.attributes().is_some())
    {
        let selection = Selection::Entries(
            items
                .iter()
                .map(|item| (Key::new(""), item.clone()))
                .collect(),
        );
        return attributes(&selection, name, single);
    }
    // `.@` of an array without attributes is an empty array.
    if name.is_none() {
        let array_without_attributes = match target {
            Selection::Value(Value::Array(_)) => true,
            Selection::Entry((_, value)) => matches!(value.plain(), Value::Array(_)),
            _ => false,
        };
        if array_without_attributes {
            return Ok(Selection::Value(Value::array(Vec::new())));
        }
    }
    let is_multi = matches!(target, Selection::Entries(_));
    let mut results = Vec::new();
    for (key, value) in target.entries() {
        // An earlier selection may already have supplied the attributes.
        let attributes = key
            .attributes()
            .filter(|attrs| !attrs.is_empty())
            .or_else(|| value.attributes());
        match name {
            Some(name) => {
                if let Some(attributes) = attributes
                    && let Some((_, value)) = attributes.iter().find(|(qname, _)| {
                        *qname.name == *name.name
                            && name.namespace_uri.as_deref().is_none_or(|uri| {
                                qname.namespace.as_ref().is_some_and(|ns| &*ns.uri == uri)
                            })
                    })
                {
                    results.push(value.clone());
                }
            }
            // An element without attributes has none: `.@` is null, and a
            // multi-valued selection leaves it out.
            None if attributes.is_none_or(|attributes| attributes.is_empty()) => {}
            None => {
                let entries = attributes
                    .map(|attributes| {
                        attributes
                            .iter()
                            .map(|(qname, value)| {
                                (
                                    Key::new(qname.name.clone())
                                        .with_namespace(qname.namespace.clone()),
                                    value.clone(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                results.push(Value::Object(Object::from_entries(entries)));
            }
        }
    }
    Ok(if results.is_empty() && !(is_multi && name.is_none()) {
        Selection::Missing
    } else if single && !is_multi {
        Selection::Value(results.swap_remove(0))
    } else {
        Selection::Value(Value::array(results))
    })
}

fn namespace(target: &Selection) -> Result<Selection> {
    if let Selection::Value(Value::Key(key)) = target {
        return Ok(match &key.namespace {
            Some(namespace) => Selection::Value(Value::Namespace(namespace.clone())),
            None => Selection::Missing,
        });
    }
    // A selected Key value answers with its own namespace
    // (`entrySet(x)[0].key.#`), not the one of the key it was selected by.
    if let Some((_, value)) = target.entries().first()
        && let Value::Key(_) = value.plain()
    {
        return namespace(&Selection::Value(value.plain().clone()));
    }
    // An item of a multi-value selection keeps its key's namespace
    // (`x.a.*item map $.#`, `(x..)[0].#`).
    if let Selection::Value(value) = target {
        return Ok(match value.key_namespace() {
            Some(namespace) => Selection::Value(Value::Namespace(namespace.clone())),
            None => Selection::Missing,
        });
    }
    // A selection of several values has no one namespace: `x.a.*item.#`
    // and `x..#` are null.
    if matches!(target, Selection::Entries(_)) {
        return Ok(Selection::Missing);
    }
    match target
        .entries()
        .first()
        .and_then(|(key, _)| key.namespace.clone())
    {
        Some(namespace) => Ok(Selection::Value(Value::Namespace(namespace))),
        None => Ok(Selection::Missing),
    }
}

/// Normalizes an index against a length; negative indexes count from the end.
fn position(index: i64, len: usize) -> Option<usize> {
    let len = len as i64;
    let index = if index < 0 { len + index } else { index };
    (0..len).contains(&index).then_some(index as usize)
}

fn index(interp: &Interp<'_>, value: &Value, argument: &Value) -> Result<Selection> {
    match argument.plain() {
        Value::String(name) => {
            let selector = NameSel {
                name: name.clone(),
                namespace_uri: None,
            };
            return field(value, &selector, true);
        }
        Value::Key(key) => {
            let selector = NameSel {
                name: key.name.clone(),
                namespace_uri: key.namespace.as_ref().map(|ns| ns.uri.clone()),
            };
            return field(value, &selector, true);
        }
        Value::Range(range) => return slice(interp, value, range.start, range.end),
        Value::Number(_) => {}
        // A null index selects nothing, as a null subject does.
        Value::Null => return Ok(Selection::Missing),
        // A Boolean or a date is no index or name: `"abc"[true]` fails.
        other => return Err(dynamic_selector_error(value, other)),
    }
    // An index is a whole number: `"abc"[1.5]` fails rather than rounding.
    let at = match argument.as_number() {
        Some(number) => crate::stdlib::util::whole_number(number, "index")?,
        None => 0,
    };
    Ok(match value.plain() {
        Value::Null => Selection::Missing,
        Value::Array(items) => match position(at, items.len()) {
            Some(position) => Selection::Value(items[position].clone()),
            None => Selection::Missing,
        },
        // Counted exactly: a range can hold more integers than a `usize`
        // on a 32-bit target counts.
        Value::Range(range) => match range.at(i128::from(at)) {
            Some(item) => Selection::Value(Value::from(item)),
            None => Selection::Missing,
        },
        // Strings index characters (Unicode scalar values).
        Value::String(text) => match crate::stdlib::util::character_at(text, at) {
            Some((start, ch)) => {
                Selection::Value(Value::string(&text[start..start + ch.len_utf8()]))
            }
            None => Selection::Missing,
        },
        Value::Object(object) => match position(at, object.len()) {
            Some(position) => Selection::Entry(object.entries()[position].clone()),
            None => Selection::Missing,
        },
        // A one-byte Binary.
        Value::Binary(bytes) => match position(at, bytes.len()) {
            Some(position) => Selection::Value(Value::binary(vec![bytes[position]])),
            None => Selection::Missing,
        },
        // Numbers, Booleans and dates are not text: `42[0]` fails.
        other => {
            return Err(text_select_error("an index", other));
        }
    })
}

/// The positions `start` and `end` select in `range`, lowest first, and
/// whether they select it backwards; negative positions count from the
/// end.
fn range_bounds(range: &lina_value::Range, start: i64, end: i64) -> Option<(i128, i128, bool)> {
    let count = i128::from(range.count());
    let position = |index: i64| {
        let index = i128::from(index);
        let index = if index < 0 { count + index } else { index };
        (0..count).contains(&index).then_some(index)
    };
    let (start, end) = (position(start)?, position(end)?);
    Some(if start <= end {
        (start, end, false)
    } else {
        (end, start, true)
    })
}

pub(crate) fn dynamic_selector_error(value: &Value, argument: &Value) -> RuntimeError {
    let call = crate::stdlib::util::no_overload_shown("Dynamic Selector", &[]);
    RuntimeError {
        message: format!(
            "cannot select `[{}]` from {}",
            crate::message::preview(argument),
            crate::message::described(value)
        ),
        ..call
    }
    .null_cause(&[value, argument])
}

fn slice(interp: &Interp<'_>, value: &Value, start: i64, end: i64) -> Result<Selection> {
    let bounds = |len: usize| -> Option<(usize, usize, bool)> {
        let start = position(start, len)?;
        let end = position(end, len)?;
        Some(if start <= end {
            (start, end, false)
        } else {
            (end, start, true)
        })
    };
    Ok(match value.plain() {
        Value::Null => Selection::Missing,
        Value::Array(items) => match bounds(items.len()) {
            Some((low, high, reversed)) => {
                let mut slice = items[low..=high].to_vec();
                if reversed {
                    slice.reverse();
                }
                Selection::Value(Value::array(slice))
            }
            None => Selection::Missing,
        },
        // Characters (Unicode scalar values).
        Value::String(text) => {
            use crate::stdlib::util::character_at;
            match (character_at(text, start), character_at(text, end)) {
                (Some((a, first)), Some((b, _))) if a > b => {
                    let reversed: String = text[b..a + first.len_utf8()].chars().rev().collect();
                    Selection::Value(Value::string(reversed))
                }
                (Some((a, _)), Some((b, last))) => {
                    Selection::Value(Value::string(&text[a..b + last.len_utf8()]))
                }
                _ => Selection::Missing,
            }
        }
        Value::Binary(bytes) => match bounds(bytes.len()) {
            Some((low, high, reversed)) => {
                let mut slice = bytes[low..=high].to_vec();
                if reversed {
                    slice.reverse();
                }
                Selection::Value(Value::binary(slice))
            }
            None => Selection::Missing,
        },
        // Only the selected part of a range is built, with its positions
        // counted exactly, as for an index.
        Value::Range(range) => match range_bounds(range, start, end) {
            Some((low, high, reversed)) => {
                let len = usize::try_from(high - low + 1).unwrap_or(usize::MAX);
                interp.check_len(len)?;
                let mut slice = Vec::with_capacity(len);
                for index in low..=high {
                    if index % 4096 == 4095 {
                        interp.check_interrupt()?;
                    }
                    slice.extend(range.at(index).map(Value::from));
                }
                if reversed {
                    slice.reverse();
                }
                Selection::Value(Value::array(slice))
            }
            None => Selection::Missing,
        },
        // A Key is sliced as its name; other scalars are not text
        // (`123[0 to 1]` fails).
        other => match crate::stdlib::util::coerced_text(other) {
            Some(text) => return slice(interp, &Value::string(text), start, end),
            None => return Err(text_select_error("a range", other)),
        },
    })
}
