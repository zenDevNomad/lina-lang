//! `lina::util::Values`: `update` and `mask` with `with`, and the path element
//! constructors `field`, `index` and `attr`.
//!
//! `value update path with newValue` replaces what one path selects;
//! `value mask selector with newValue` replaces every leaf, at any depth,
//! whose last path element matches the selector. Both take the new value
//! either as a value or as a function of the old value and, for `update`,
//! the position of the entry, or for `mask`, its path.

use lina_tree::Span;
use lina_value::{Attributes, Key, Number, Object, QName, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::NullPolicy;
use crate::registry::{NativeClosure, RegistryBuilder};
use crate::stdlib::tree::{self, ARRAY, ATTRIBUTE, OBJECT, Path, enter, rebuild};
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{coerced_text, index_value, with_stack};

pub(crate) const MODULE: &str = "lina::util::Values";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "update",
        2,
        2,
        "update(value: Object | Array | Null, path: String | Number | PathElement | Array<String | Number | PathElement>): (newValue: Any | (oldValue: Any, index: Number) -> Any) -> Any",
        "Replaces the value at a path: `value update path with newValue`. A negative index counts from the end; a field step replaces every entry of that name and applies to each item of an array; a field or index that is not there leaves the value unchanged. A Key selects the field of its name; an index that is no whole number, and any other selector, fail.",
        update,
    ).example(r#"Values::update({sku: "A1", qty: 1}, "qty") with 3"#, r#"{sku: "A1", qty: 3}"#);
    r.func(
        MODULE,
        "mask",
        2,
        2,
        "mask(value: Any, selector: String | Number | PathElement): (newValue: Any | (oldValue: Any, path: Path) -> Any) -> Any",
        "Replaces every leaf whose last path element matches the selector: `value mask selector with newValue`. A Key selects the field of its name; an index that is no whole number, and any other selector, fail.",
        mask,
    ).example(r#"Values::mask({card: "4111 1111", name: "Ana"}, "card") with "****""#, r#"{card: "****", name: "Ana"}"#);
    r.func(
        MODULE,
        "field",
        1,
        2,
        "field(name: String): PathElement\nfield(namespace: Namespace | Null, name: String): PathElement",
        "A path element selecting an object entry.",
        field,
    ).example(r#"Values::field("price")"#, r#"{kind: "Object", namespace: null, selector: "price"}"#).nulls(NullPolicy::Fails);
    r.func(
        MODULE,
        "index",
        1,
        1,
        "index(index: Number): PathElement",
        "A path element selecting an array item; the index is a whole number, negative counting from the end.",
        index,
    )
    .example(
        r#"Values::index(2)"#,
        r#"{kind: "Array", namespace: null, selector: 2}"#,
    );
    r.func(
        MODULE,
        "attr",
        1,
        2,
        "attr(name: String): PathElement\nattr(namespace: Namespace | Null, name: String): PathElement",
        "A path element selecting an attribute.",
        attr,
    ).example(r#"Values::attr("currency")"#, r#"{kind: "Attribute", namespace: null, selector: "currency"}"#).nulls(NullPolicy::Fails);
    r.func(
        MODULE,
        "maskFirst",
        2,
        3,
        "maskFirst(text: String, keep: Number, maskChar: String = \"*\"): String\nmaskFirst(text: Null, keep: Number, maskChar: String = \"*\"): Null",
        "Keeps the first `keep` characters of `text` and masks every remaining character with `maskChar`.",
        mask_first,
    )
    .example(r#"Values::maskFirst("secret123", 2)"#, r#""se*******""#);
    r.func(
        MODULE,
        "maskLast",
        2,
        3,
        "maskLast(text: String, keep: Number, maskChar: String = \"*\"): String\nmaskLast(text: Null, keep: Number, maskChar: String = \"*\"): Null",
        "Keeps the last `keep` characters of `text` and masks every preceding character with `maskChar`.",
        mask_last,
    )
    .example(
        r#"Values::maskLast("4111111111114242", 4)"#,
        r#""************4242""#,
    );
    r.func(
        MODULE,
        "maskMiddle",
        3,
        4,
        "maskMiddle(text: String, keepStart: Number, keepEnd: Number, maskChar: String = \"*\"): String\nmaskMiddle(text: Null, keepStart: Number, keepEnd: Number, maskChar: String = \"*\"): Null",
        "Keeps `keepStart` leading and `keepEnd` trailing characters of `text` and masks everything between them with `maskChar`.",
        mask_middle,
    )
    .example(
        r#"Values::maskMiddle("ada@example.com", 2, 4)"#,
        r#""ad*********.com""#,
    );
    r.func(
        MODULE,
        "maskFields",
        2,
        3,
        "maskFields(value: Any, fields: Array<String>, replacement: Any = \"***\"): Any",
        "Recursively masks every object entry at any depth whose key name is listed in `fields`. `replacement` may be a literal value (default `\"***\"`) or a function `(oldValue) -> newValue`.",
        mask_fields,
    )
    .example(
        r#"Values::maskFields({user: "Ada", auth: {password: "s3cr3t", token: "abc"}}, ["password", "token"])"#,
        r#"{user: "Ada", auth: {password: "***", token: "***"}}"#,
    );
}

// ---- path element constructors ----

/// `{kind, namespace, selector}`, in the order these constructors write it.
fn constructed(kind: &str, namespace: Value, selector: Value) -> Value {
    Value::Object(Object::from_entries(vec![
        ("kind".into(), Value::string(kind)),
        ("namespace".into(), namespace),
        ("selector".into(), selector),
    ]))
}

fn named_element(kind: &str, name: &str, args: &[Value]) -> Result<Value> {
    let (namespace, selector) = match args {
        [selector] => (Value::Null, selector),
        [namespace, selector] => (namespace.clone(), selector),
        _ => return Err(unable(name, args)),
    };
    if !matches!(namespace.plain(), Value::Null | Value::Namespace(_)) {
        return Err(unable(name, args));
    }
    // Numbers and other simple values become the name as text.
    let selector = coerced_text(selector).ok_or_else(|| unable(name, args))?;
    Ok(constructed(kind, namespace, Value::string(selector)))
}

fn field(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    named_element(OBJECT, "field", args)
}

fn attr(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    named_element(ATTRIBUTE, "attr", args)
}

fn index(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let selector = match arg_at(args, 0).plain() {
        Value::Number(number) => {
            crate::stdlib::util::whole_number(number, "index")?;
            arg_at(args, 0).clone()
        }
        _ => return Err(unable("index", args)),
    };
    Ok(constructed(ARRAY, Value::Null, selector))
}

/// The error for arguments no overload accepts.
fn unable(function: &str, args: &[Value]) -> RuntimeError {
    crate::stdlib::util::unable_to_call(function, args)
}

// ---- selectors ----

/// One step of an `update` path or a `mask` selector.
#[derive(Clone, Debug)]
enum Step {
    /// An object entry; without a namespace it matches any namespace.
    Field {
        name: String,
        uri: Option<String>,
    },
    Index(Number),
    Attribute {
        name: String,
        uri: Option<String>,
    },
}

impl Step {
    fn from_value(value: &Value) -> Option<Step> {
        match value.plain() {
            Value::String(name) => Some(Step::Field {
                name: name.to_string(),
                uri: None,
            }),
            // A Key stands for its name, as everywhere text is expected.
            Value::Key(key) => Some(Step::Field {
                name: key.name.to_string(),
                uri: None,
            }),
            Value::Number(number) => Some(Step::Index(number.clone())),
            Value::Object(_) => {
                let element = tree::element(value).ok()?;
                let uri = element.namespace.map(|namespace| namespace.uri.to_string());
                match (element.kind, element.selector.plain()) {
                    (OBJECT, Value::String(name)) => Some(Step::Field {
                        name: name.to_string(),
                        uri,
                    }),
                    (ATTRIBUTE, Value::String(name)) => Some(Step::Attribute {
                        name: name.to_string(),
                        uri,
                    }),
                    (ARRAY, Value::Number(number)) => Some(Step::Index(number.clone())),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn matches_key(&self, key: &Key) -> bool {
        match self {
            Step::Field { name, uri } => key.matches(name, uri.as_deref()),
            _ => false,
        }
    }

    fn matches_attribute(&self, attribute: &QName) -> bool {
        match self {
            Step::Attribute { name, uri } => {
                *attribute.name == **name
                    && uri.as_deref().is_none_or(|uri| {
                        attribute
                            .namespace
                            .as_ref()
                            .is_some_and(|namespace| &*namespace.uri == uri)
                    })
            }
            _ => false,
        }
    }

    /// Whether the step selects the item at `index` of `len` items; a
    /// negative index counts from the end, as `[-1]` does in `update`.
    fn matches_index(&self, index: usize, len: usize) -> bool {
        match self {
            Step::Index(number) if number.is_integer() => match number.to_i64() {
                Some(n) if n < 0 => (len as i64).checked_add(n) == Some(index as i64),
                Some(n) => n == index as i64,
                None => false,
            },
            _ => false,
        }
    }
}

/// The new value for `old`: the `with` argument itself, or what it returns.
fn provide(
    interp: &mut Interp<'_>,
    provider: &Value,
    old: &Value,
    context: Value,
    span: Span,
) -> Result<Value> {
    match provider.plain() {
        Value::Function(_) => interp.call(provider, &[old.clone(), context], span),
        _ => Ok(provider.clone()),
    }
}

// ---- update ----

fn update(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // Every element of a path array must be a selector.
    let path_ok = match arg_at(args, 1).plain() {
        Value::Array(items) => items.iter().all(|item| Step::from_value(item).is_some()),
        _ => selector_ok(arg_at(args, 1)),
    };
    let accepted = path_ok
        && matches!(
            arg_at(args, 0).plain(),
            Value::Null | Value::Object(_) | Value::Array(_)
        );
    if !accepted {
        return Err(unable("update", args));
    }
    match arg_at(args, 1).plain() {
        Value::Array(items) => items.iter().try_for_each(whole_index)?,
        _ => whole_index(arg_at(args, 1))?,
    }
    Ok(NativeClosure::value(
        "update",
        1,
        args.to_vec(),
        apply_update,
    ))
}

fn apply_update(
    interp: &mut Interp<'_>,
    captured: &[Value],
    args: &[Value],
    span: Span,
) -> Result<Value> {
    let provider = args.first().cloned().unwrap_or(Value::Null);
    let path: Vec<Step> = match arg_at(captured, 1).plain() {
        Value::Array(items) => items.iter().filter_map(Step::from_value).collect(),
        _ => Step::from_value(arg_at(captured, 1)).into_iter().collect(),
    };
    if path.is_empty() {
        return Ok(arg_at(captured, 0).clone());
    }
    update_at(interp, arg_at(captured, 0), &path, &provider, span, 0)
}

fn update_at(
    interp: &mut Interp<'_>,
    value: &Value,
    path: &[Step],
    provider: &Value,
    span: Span,
    depth: usize,
) -> Result<Value> {
    enter(interp, depth)?;
    let Some((step, rest)) = path.split_first() else {
        return Ok(value.clone());
    };
    match value.plain() {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => {
            if !matches!(step, Step::Field { .. }) {
                return Ok(value.clone());
            }
            let mut changed = false;
            let mut entries = Vec::with_capacity(object.len());
            for (position, (key, child)) in object.iter().enumerate() {
                if !step.matches_key(key) {
                    entries.push((key.clone(), child.clone()));
                    continue;
                }
                changed = true;
                match rest {
                    [] => {
                        let new = provide(interp, provider, child, index_value(position), span)?;
                        entries.push((key.clone(), new));
                    }
                    [attribute @ Step::Attribute { .. }] => {
                        let key = update_attribute(interp, key, attribute, provider, span)?;
                        entries.push((key, child.clone()));
                    }
                    _ => {
                        let new = with_stack(|| {
                            update_at(interp, child, rest, provider, span, depth.saturating_add(1))
                        })?;
                        entries.push((key.clone(), new));
                    }
                }
            }
            if !changed {
                return Ok(value.clone());
            }
            Ok(rebuild(value, Value::Object(Object::from_entries(entries))))
        }
        Value::Array(items) => {
            let mut updated = Vec::with_capacity(items.len().min(1 << 16));
            if let Step::Index(_) = step {
                for (position, item) in items.iter().enumerate() {
                    if !step.matches_index(position, items.len()) {
                        updated.push(item.clone());
                    } else if rest.is_empty() {
                        updated.push(provide(
                            interp,
                            provider,
                            item,
                            index_value(position),
                            span,
                        )?);
                    } else {
                        updated.push(with_stack(|| {
                            update_at(interp, item, rest, provider, span, depth.saturating_add(1))
                        })?);
                    }
                }
            } else {
                // A field or attribute step applies to every item.
                for item in items.iter() {
                    if !matches!(item.plain(), Value::Object(_) | Value::Null) {
                        return Err(unable_update(item, step));
                    }
                    updated.push(with_stack(|| {
                        update_at(interp, item, path, provider, span, depth.saturating_add(1))
                    })?);
                }
            }
            Ok(rebuild(value, Value::array(updated)))
        }
        _ => Err(unable_update(value, step)),
    }
}

fn unable_update(value: &Value, step: &Step) -> RuntimeError {
    let selector = match step {
        Step::Field { name, .. } | Step::Attribute { name, .. } => Value::string(name.as_str()),
        Step::Index(number) => Value::Number(number.clone()),
    };
    unable("update", &[value.clone(), selector])
}

fn update_attribute(
    interp: &mut Interp<'_>,
    key: &Key,
    step: &Step,
    provider: &Value,
    span: Span,
) -> Result<Key> {
    let Some(attributes) = key.attributes() else {
        return Ok(key.clone());
    };
    let mut updated = Attributes::new();
    for (position, (name, value)) in attributes.iter().enumerate() {
        let value = if step.matches_attribute(name) {
            provide(interp, provider, value, index_value(position), span)?
        } else {
            value.clone()
        };
        updated.push(name.clone(), value);
    }
    Ok(key.clone().with_attributes(updated))
}

// ---- mask ----

fn mask(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    // There is no overload for a path array; other selectors that select
    // nothing fail below.
    if matches!(arg_at(args, 1).plain(), Value::Array(_)) {
        return Err(crate::stdlib::util::no_overload_expecting(
            "mask",
            &[
                crate::message::described(arg_at(args, 0)),
                crate::message::described(arg_at(args, 1)),
            ],
            Some("(Any, String)\n(Any, Number)\n(Any, PathElement)"),
        ));
    }
    if !selector_ok(arg_at(args, 1)) {
        return Err(unable("mask", args));
    }
    whole_index(arg_at(args, 1))?;
    Ok(NativeClosure::value("mask", 1, args.to_vec(), apply_mask))
}

/// Whether a value can select a field, attribute or index: a String, a
/// Key (standing for its name), a Number or a PathElement object. Any
/// other value selects nothing, so it is rejected rather than leaving the
/// value unchanged.
fn selector_ok(value: &Value) -> bool {
    Step::from_value(value).is_some()
}

/// Fails on an index step that is no whole number, which could select no
/// item, as `Values::index` does.
fn whole_index(selector: &Value) -> Result<()> {
    if let Some(Step::Index(number)) = Step::from_value(selector) {
        crate::stdlib::util::whole_number(&number, "index")?;
    }
    Ok(())
}

fn apply_mask(
    interp: &mut Interp<'_>,
    captured: &[Value],
    args: &[Value],
    span: Span,
) -> Result<Value> {
    let provider = args.first().cloned().unwrap_or(Value::Null);
    let Some(step) = Step::from_value(arg_at(captured, 1)) else {
        return Ok(arg_at(captured, 0).clone());
    };
    mask_leaves(
        interp,
        arg_at(captured, 0),
        &Path::default(),
        &step,
        &provider,
        span,
        0,
    )
}

/// True when the last element of a path is the one the selector names.
fn selects(step: &Step, path: &Path) -> bool {
    let Some(element) = path.last().and_then(|last| tree::element(last).ok()) else {
        return false;
    };
    let uri = element.namespace.map(|namespace| &*namespace.uri);
    let namespace_matches = |wanted: &Option<String>| {
        wanted
            .as_deref()
            .is_none_or(|wanted| uri.is_some_and(|uri| uri == wanted))
    };
    match (step, element.kind, element.selector.plain()) {
        (Step::Field { name, uri: wanted }, OBJECT, Value::String(selector)) => {
            **selector == **name && namespace_matches(wanted)
        }
        (Step::Attribute { name, uri: wanted }, ATTRIBUTE, Value::String(selector)) => {
            **selector == **name && namespace_matches(wanted)
        }
        (Step::Index(number), ARRAY, Value::Number(selector)) => number == selector,
        _ => false,
    }
}

fn mask_leaves(
    interp: &mut Interp<'_>,
    value: &Value,
    path: &Path,
    step: &Step,
    provider: &Value,
    span: Span,
    depth: usize,
) -> Result<Value> {
    enter(interp, depth)?;
    match value.plain() {
        Value::Object(object) => {
            let mut entries = Vec::with_capacity(object.len());
            for (key, child) in object.iter() {
                let key = match key.attributes() {
                    Some(attributes) if matches!(step, Step::Attribute { .. }) => {
                        let mut masked = Attributes::new();
                        for (name, attribute) in attributes.iter() {
                            let attribute_path = path.attribute(name);
                            let attribute = if selects(step, &attribute_path) {
                                provide(interp, provider, attribute, attribute_path.value(), span)?
                            } else {
                                attribute.clone()
                            };
                            masked.push(name.clone(), attribute);
                        }
                        key.clone().with_attributes(masked)
                    }
                    _ => key.clone(),
                };
                let child_path = path.entry(&key);
                let child = with_stack(|| {
                    mask_leaves(
                        interp,
                        child,
                        &child_path,
                        step,
                        provider,
                        span,
                        depth.saturating_add(1),
                    )
                })?;
                entries.push((key, child));
            }
            Ok(rebuild(value, Value::Object(Object::from_entries(entries))))
        }
        Value::Array(items) => {
            let mut masked = Vec::with_capacity(items.len().min(1 << 16));
            for (position, item) in items.iter().enumerate() {
                let item_path = path.item(position);
                masked.push(with_stack(|| {
                    mask_leaves(
                        interp,
                        item,
                        &item_path,
                        step,
                        provider,
                        span,
                        depth.saturating_add(1),
                    )
                })?);
            }
            Ok(rebuild(value, Value::array(masked)))
        }
        _ if selects(step, path) => provide(interp, provider, value, path.value(), span),
        _ => Ok(value.clone()),
    }
}

fn strict_text(value: &Value) -> Result<&str> {
    match value.plain() {
        Value::String(s) => Ok(s),
        Value::Key(k) => Ok(&k.name),
        other => Err(crate::stdlib::util::expecting("String", other)),
    }
}

fn mask_char_arg(args: &[Value], index: usize) -> Result<String> {
    if let Some(v) = args.get(index) {
        let plain = v.plain();
        if !plain.is_null() {
            return Ok(strict_text(plain)?.to_owned());
        }
    }
    Ok("*".to_owned())
}

fn non_neg_count(value: &Value, name: &str) -> Result<usize> {
    let Some(n) = value.plain().as_number() else {
        return Err(crate::stdlib::util::expecting("Number", value.plain()));
    };
    let Some(i) = n.to_i64() else {
        return Err(RuntimeError::arithmetic(format!(
            "`{name}` expects a whole number, got {}",
            n.to_canonical_string()
        )));
    };
    Ok(if i <= 0 { 0 } else { i as usize })
}

fn mask_first(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let s = strict_text(first)?;
    let keep = non_neg_count(arg_at(args, 1), "maskFirst")?;
    let ch = mask_char_arg(args, 2)?;
    let chars: Vec<char> = s.chars().collect();
    let kept = keep.min(chars.len());
    let masked_count = chars.len().saturating_sub(kept);
    let mut out = String::new();
    for &c in chars.iter().take(kept) {
        out.push(c);
    }
    for _ in 0..masked_count {
        out.push_str(&ch);
    }
    let val = Value::string(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn mask_last(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let s = strict_text(first)?;
    let keep = non_neg_count(arg_at(args, 1), "maskLast")?;
    let ch = mask_char_arg(args, 2)?;
    let chars: Vec<char> = s.chars().collect();
    let kept = keep.min(chars.len());
    let masked_count = chars.len().saturating_sub(kept);
    let mut out = String::new();
    for _ in 0..masked_count {
        out.push_str(&ch);
    }
    for &c in chars.iter().skip(masked_count) {
        out.push(c);
    }
    let val = Value::string(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn mask_middle(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let first = arg_at(args, 0).plain();
    if first.is_null() {
        return Ok(Value::Null);
    }
    let s = strict_text(first)?;
    let keep_start = non_neg_count(arg_at(args, 1), "maskMiddle")?;
    let keep_end = non_neg_count(arg_at(args, 2), "maskMiddle")?;
    let ch = mask_char_arg(args, 3)?;
    let chars: Vec<char> = s.chars().collect();
    if keep_start.saturating_add(keep_end) >= chars.len() {
        return Ok(Value::string(s.to_owned()));
    }
    let tail_start = chars.len().saturating_sub(keep_end);
    let masked_count = tail_start.saturating_sub(keep_start);
    let mut out = String::new();
    for &c in chars.iter().take(keep_start) {
        out.push(c);
    }
    for _ in 0..masked_count {
        out.push_str(&ch);
    }
    for &c in chars.iter().skip(tail_start) {
        out.push(c);
    }
    let val = Value::string(out);
    interp.check_size(&val)?;
    Ok(val)
}

fn mask_fields(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let fields_val = arg_at(args, 1).plain();
    let Some(field_arr) = fields_val.as_array() else {
        return Err(crate::stdlib::util::expecting("Array", fields_val));
    };
    let mut targets = std::collections::HashSet::with_capacity(field_arr.len());
    for item in field_arr {
        targets.insert(strict_text(item)?.to_owned());
    }
    let replacement = args.get(2).cloned().unwrap_or_else(|| Value::string("***"));
    mask_fields_rec(interp, arg_at(args, 0), &targets, &replacement, span, 0)
}

fn mask_fields_rec(
    interp: &mut Interp<'_>,
    value: &Value,
    targets: &std::collections::HashSet<String>,
    replacement: &Value,
    span: Span,
    depth: usize,
) -> Result<Value> {
    enter(interp, depth)?;
    match value.plain() {
        Value::Object(obj) => {
            let mut entries = Vec::with_capacity(obj.len());
            for (k, v) in obj.entries() {
                let next = if targets.contains(&*k.name) {
                    if let Value::Function(func) = replacement.plain() {
                        interp.call_function(func, std::slice::from_ref(v), true, span)?
                    } else {
                        replacement.clone()
                    }
                } else {
                    with_stack(|| {
                        mask_fields_rec(
                            interp,
                            v,
                            targets,
                            replacement,
                            span,
                            depth.saturating_add(1),
                        )
                    })?
                };
                entries.push((k.clone(), next));
            }
            Ok(rebuild(value, Value::Object(Object::from_entries(entries))))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(with_stack(|| {
                    mask_fields_rec(
                        interp,
                        item,
                        targets,
                        replacement,
                        span,
                        depth.saturating_add(1),
                    )
                })?);
            }
            Ok(rebuild(value, Value::array(out)))
        }
        _ => Ok(value.clone()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::{CompileOptions, NoModules, RunOptions, compile, run};

    fn eval(body: &str) -> Result<String, String> {
        let parsed = lina_lower::parse(&format!(
            "%lina 0.1\nimport lina::util::Values\n---\n{body}"
        ));
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
            .map_err(|errors| errors[0].message.clone())?;
        run(&program, &HashMap::new(), &RunOptions::default())
            .map(|value| format!("{value:?}"))
            .map_err(|error| error.message)
    }

    #[test]
    fn a_key_selects_by_its_name() {
        let keys = r#"keysOf({sku: "A1"})[0]"#;
        assert_eq!(
            eval(&format!(
                r#"Values::update({{sku: "A1"}}, {keys}) with "B2""#
            )),
            Ok(r#"{"sku": "B2"}"#.to_owned())
        );
        assert_eq!(
            eval(&format!(r#"Values::mask({{sku: "A1"}}, {keys}) with "*""#)),
            Ok(r#"{"sku": "*"}"#.to_owned())
        );
    }

    #[test]
    fn selectors_that_select_nothing_fail() {
        for call in [
            r#"Values::update({a: 1}, true) with 2"#,
            r#"Values::update([1, 2], 0 to 1) with 2"#,
            r#"Values::update([1, 2], |2024-01-01|) with 2"#,
            r#"Values::mask({a: 1}, false) with 2"#,
        ] {
            let error = eval(call).unwrap_err();
            assert!(error.contains("cannot take"), "{call}: {error}");
        }
        for call in [
            r#"Values::update([1, 2], 1.5) with 2"#,
            r#"Values::update([[1]], [0, 0.5]) with 2"#,
            r#"Values::mask([1, 2], 1.5) with 2"#,
        ] {
            let error = eval(call).unwrap_err();
            assert!(error.contains("whole number"), "{call}: {error}");
        }
    }
}
