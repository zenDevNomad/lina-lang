//! `lina::util::Tree`: walks over nested values with the path to each node.
//!
//! A path is an array of path elements `{kind, selector, namespace}`, where
//! `kind` is `"Object"`, `"Array"` or `"Attribute"`. An attribute's path is
//! the path of the object holding the attributed key, plus the attribute.
//! The constants `OBJECT_TYPE`, `ARRAY_TYPE` and `ATTRIBUTE_TYPE` are
//! declared in the bundled Lina part of the module (`Tree.lina`).

use std::sync::Arc;

use lina_tree::Span;
use lina_value::{Attributes, Key, Namespace, Object, Value};

use crate::error::{Result, RuntimeError};
use crate::eval::{Closure, Interp};
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{coerced_text, function, index_value, with_stack};

pub(crate) const MODULE: &str = "lina::util::Tree";

pub(crate) const OBJECT: &str = "Object";
pub(crate) const ARRAY: &str = "Array";
pub(crate) const ATTRIBUTE: &str = "Attribute";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "mapLeafValues",
        2,
        2,
        "mapLeafValues(value: Any, callback: (value: Any, path: Path) -> Any): Any",
        "Maps every leaf value, including attribute values, keeping the structure.",
        map_leaf_values,
    )
    .example(
        r#"Tree::mapLeafValues({sku: "a1", tags: ["new"]}, (v, p) -> upper(v))"#,
        r#"{sku: "A1", tags: ["NEW"]}"#,
    );
    r.func(
        MODULE,
        "filterTree",
        2,
        2,
        "filterTree(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any",
        "Removes every node, container or leaf, for which the criteria is false. The root always stays.",
        filter_tree,
    ).example(r#"Tree::filterTree({sku: "A1", qty: 0, tags: ["new"]}, (v, p) -> v != 0)"#, r#"{sku: "A1", tags: ["new"]}"#);
    r.func(
        MODULE,
        "filterObjectLeafs",
        2,
        2,
        "filterObjectLeafs(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any",
        "Removes object entries and attributes whose leaf value fails the criteria.",
        filter_object_leafs,
    )
    .example(
        r#"Tree::filterObjectLeafs({sku: "A1", note: ""}, (v, p) -> v != "")"#,
        r#"{sku: "A1"}"#,
    );
    r.func(
        MODULE,
        "filterArrayLeafs",
        2,
        2,
        "filterArrayLeafs(value: Any, criteria: (value: Any, path: Path) -> Boolean): Any",
        "Removes array items whose leaf value fails the criteria.",
        filter_array_leafs,
    )
    .example(
        r#"Tree::filterArrayLeafs({prices: [5, 0, 12]}, (v, p) -> v != 0)"#,
        r#"{prices: [5, 12]}"#,
    );
    r.func(
        MODULE,
        "nodeExists",
        2,
        2,
        "nodeExists(value: Any, criteria: (value: Any, path: Path) -> Boolean): Boolean",
        "True when the criteria holds for some node below the root, or for a scalar root.",
        node_exists,
    )
    .example(
        r#"Tree::nodeExists({order: {status: "paid"}}, (v, p) -> v == "paid")"#,
        r#"true"#,
    );
    r.func(
        MODULE,
        "asExpressionString",
        1,
        1,
        "asExpressionString(path: Path): String",
        "The selector expression for a path, such as `.order.lines[0].@sku`; a key that is no identifier is quoted, as in `.\"unit price\"`, and a namespace is written as its prefix, as in `.inv#total`.",
        as_expression_string,
    ).example(r#"Tree::asExpressionString([{kind: "Object", selector: "order", namespace: null}, {kind: "Array", selector: 1, namespace: null}])"#, r#"".order[1]""#);
    r.func(
        MODULE,
        "isObjectType",
        1,
        1,
        "isObjectType(path: Path): Boolean",
        "True when the path ends at an object entry.",
        is_object_type,
    )
    .example(
        r#"Tree::isObjectType([{kind: "Object", selector: "sku", namespace: null}])"#,
        r#"true"#,
    );
    r.func(
        MODULE,
        "isArrayType",
        1,
        1,
        "isArrayType(path: Path): Boolean",
        "True when the path ends at an array item.",
        is_array_type,
    ).example(r#"Tree::isArrayType([{kind: "Object", selector: "lines", namespace: null}, {kind: "Array", selector: 0, namespace: null}])"#, r#"true"#);
    r.func(
        MODULE,
        "isAttributeType",
        1,
        1,
        "isAttributeType(path: Path): Boolean",
        "True when the path ends at an attribute.",
        is_attribute_type,
    ).example(r#"Tree::isAttributeType([{kind: "Object", selector: "price", namespace: null}, {kind: "Attribute", selector: "currency", namespace: null}])"#, r#"true"#);
}

// ---- paths ----

/// A path element `{kind, selector, namespace}`.
pub(crate) fn path_element(
    kind: &str,
    selector: Value,
    namespace: Option<&Arc<Namespace>>,
) -> Value {
    Value::Object(Object::from_entries(vec![
        ("kind".into(), Value::string(kind)),
        ("selector".into(), selector),
        ("namespace".into(), namespace_value(namespace)),
    ]))
}

pub(crate) fn namespace_value(namespace: Option<&Arc<Namespace>>) -> Value {
    namespace.map_or(Value::Null, |namespace| Value::Namespace(namespace.clone()))
}

/// The path to a node, shared between siblings and extended per child.
#[derive(Clone, Default)]
pub(crate) struct Path(Vec<Value>);

impl Path {
    pub(crate) fn child(&self, element: Value) -> Path {
        let mut elements = Vec::with_capacity(self.0.len().saturating_add(1));
        elements.extend(self.0.iter().cloned());
        elements.push(element);
        Path(elements)
    }

    pub(crate) fn entry(&self, key: &Key) -> Path {
        self.child(path_element(
            OBJECT,
            Value::string(key.name.clone()),
            key.namespace.as_ref(),
        ))
    }

    pub(crate) fn attribute(&self, name: &lina_value::QName) -> Path {
        self.child(path_element(
            ATTRIBUTE,
            Value::string(name.name.clone()),
            name.namespace.as_ref(),
        ))
    }

    pub(crate) fn item(&self, index: usize) -> Path {
        self.child(path_element(ARRAY, index_value(index), None))
    }

    pub(crate) fn last(&self) -> Option<&Value> {
        self.0.last()
    }

    pub(crate) fn value(&self) -> Value {
        Value::array(self.0.clone())
    }
}

/// The walk's recursion guard: nesting deeper than the call depth limit is
/// an error rather than a stack overflow. Each value the walk visits
/// counts as work, so a walk over a value whose parts are shared stops at
/// the run's deadline and memory limit.
pub(crate) fn enter(interp: &mut Interp<'_>, depth: usize) -> Result<()> {
    if depth > interp.options().limits.max_call_depth {
        return Err(RuntimeError::limit(format!(
            "the value is nested deeper than the limit of {}",
            interp.options().limits.max_call_depth
        )));
    }
    interp.work(1u64)
}

/// The callback argument, which must take both the value and the path.
fn callback(interp: &Interp<'_>, args: &[Value], name: &str) -> Result<Value> {
    let callback = function(args, 1, name)?;
    let arity = interp.arity(callback);
    // Implicit lambdas (`$ + 1`) stand for the full callback type.
    let implicit = match callback.plain() {
        Value::Function(function) => function
            .downcast::<Closure>()
            .and_then(|closure| closure.template.params.first())
            .is_some_and(|param| param.name.starts_with('$')),
        _ => false,
    };
    if arity < 2 && !implicit {
        return Err(RuntimeError::type_error(format!(
            "the function passed to `{name}` must take 2 parameters, the value and its path, but takes {arity}"
        ))
        .with_kind_label(crate::error::kind::WRONG_ARGUMENT_COUNT));
    }
    Ok(callback.clone())
}

/// Calls a criteria and requires a Boolean result; the String `"true"`
/// is not one.
fn test(
    interp: &mut Interp<'_>,
    criteria: &Value,
    value: &Value,
    path: &Path,
    span: Span,
) -> Result<bool> {
    let result = interp.call(criteria, &[value.clone(), path.value()], span)?;
    match result.plain() {
        Value::Bool(result) => Ok(*result),
        other => Err(crate::stdlib::util::boolean_expected(
            format!(
                "the criteria must return a Boolean, got {}",
                crate::message::described(other)
            ),
            other,
        )),
    }
}

fn is_leaf(value: &Value) -> bool {
    !matches!(value.plain(), Value::Object(_) | Value::Array(_))
}

/// Rebuilds `original` with new contents, keeping its metadata.
pub(crate) fn rebuild(original: &Value, value: Value) -> Value {
    match original.metadata() {
        Some(metadata) => value.with_metadata(metadata.clone()),
        None => value,
    }
}

/// A key with each attribute passed through `keep_or_map`, which returns
/// the new attribute value or `None` to drop it.
fn map_attributes(
    key: &Key,
    mut keep_or_map: impl FnMut(&lina_value::QName, &Value) -> Result<Option<Value>>,
) -> Result<Key> {
    let Some(attributes) = key.attributes() else {
        return Ok(key.clone());
    };
    let mut mapped = Attributes::new();
    for (name, value) in attributes.iter() {
        if let Some(value) = keep_or_map(name, value)? {
            mapped.push(name.clone(), value);
        }
    }
    Ok(key.clone().with_attributes(mapped))
}

// ---- mapLeafValues ----

fn map_leaf_values(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let mapper = callback(interp, args, "mapLeafValues")?;
    map_leaves(interp, arg_at(args, 0), &Path::default(), &mapper, span, 0)
}

fn map_leaves(
    interp: &mut Interp<'_>,
    value: &Value,
    path: &Path,
    callback: &Value,
    span: Span,
    depth: usize,
) -> Result<Value> {
    enter(interp, depth)?;
    match value.plain() {
        Value::Object(object) => {
            let mut entries = Vec::with_capacity(object.len());
            for (key, child) in object.iter() {
                let key = map_attributes(key, |name, attribute| {
                    interp
                        .call(
                            callback,
                            &[attribute.clone(), path.attribute(name).value()],
                            span,
                        )
                        .map(Some)
                })?;
                let child = with_stack(|| {
                    map_leaves(
                        interp,
                        child,
                        &path.entry(&key),
                        callback,
                        span,
                        depth.saturating_add(1),
                    )
                })?;
                entries.push((key, child));
            }
            Ok(rebuild(value, Value::Object(Object::from_entries(entries))))
        }
        Value::Array(items) => {
            let mut mapped = Vec::with_capacity(items.len().min(1 << 16));
            for (index, item) in items.iter().enumerate() {
                mapped.push(with_stack(|| {
                    map_leaves(
                        interp,
                        item,
                        &path.item(index),
                        callback,
                        span,
                        depth.saturating_add(1),
                    )
                })?);
            }
            Ok(rebuild(value, Value::array(mapped)))
        }
        _ => interp.call(callback, &[value.clone(), path.value()], span),
    }
}

// ---- filters ----

/// Which nodes a filter tests.
#[derive(Clone, Copy, PartialEq)]
enum Filter {
    /// Every node below the root, containers included.
    Tree,
    /// Leaf values of object entries and attributes.
    ObjectLeafs,
    /// Leaf items of arrays.
    ArrayLeafs,
}

fn filter_tree(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback(interp, args, "filterTree")?;
    filter(
        interp,
        arg_at(args, 0),
        &Path::default(),
        &criteria,
        Filter::Tree,
        span,
        0,
    )
}

fn filter_object_leafs(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback(interp, args, "filterObjectLeafs")?;
    filter(
        interp,
        arg_at(args, 0),
        &Path::default(),
        &criteria,
        Filter::ObjectLeafs,
        span,
        0,
    )
}

fn filter_array_leafs(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback(interp, args, "filterArrayLeafs")?;
    filter(
        interp,
        arg_at(args, 0),
        &Path::default(),
        &criteria,
        Filter::ArrayLeafs,
        span,
        0,
    )
}

fn filter(
    interp: &mut Interp<'_>,
    value: &Value,
    path: &Path,
    criteria: &Value,
    mode: Filter,
    span: Span,
    depth: usize,
) -> Result<Value> {
    enter(interp, depth)?;
    match value.plain() {
        Value::Object(object) => {
            let mut entries = Vec::with_capacity(object.len());
            for (key, child) in object.iter() {
                let child_path = path.entry(key);
                let tested = match mode {
                    Filter::Tree => true,
                    Filter::ObjectLeafs => is_leaf(child),
                    Filter::ArrayLeafs => false,
                };
                if tested && !test(interp, criteria, child, &child_path, span)? {
                    continue;
                }
                let key = if mode == Filter::ArrayLeafs {
                    key.clone()
                } else {
                    map_attributes(key, |name, attribute| {
                        let keep = test(interp, criteria, attribute, &path.attribute(name), span)?;
                        Ok(keep.then(|| attribute.clone()))
                    })?
                };
                let child = with_stack(|| {
                    filter(
                        interp,
                        child,
                        &child_path,
                        criteria,
                        mode,
                        span,
                        depth.saturating_add(1),
                    )
                })?;
                entries.push((key, child));
            }
            Ok(rebuild(value, Value::Object(Object::from_entries(entries))))
        }
        Value::Array(items) => {
            let mut kept = Vec::with_capacity(items.len().min(1 << 16));
            for (index, item) in items.iter().enumerate() {
                let item_path = path.item(index);
                let tested = match mode {
                    Filter::Tree => true,
                    Filter::ObjectLeafs => false,
                    Filter::ArrayLeafs => is_leaf(item),
                };
                if tested && !test(interp, criteria, item, &item_path, span)? {
                    continue;
                }
                kept.push(with_stack(|| {
                    filter(
                        interp,
                        item,
                        &item_path,
                        criteria,
                        mode,
                        span,
                        depth.saturating_add(1),
                    )
                })?);
            }
            Ok(rebuild(value, Value::array(kept)))
        }
        _ => Ok(value.clone()),
    }
}

// ---- nodeExists ----

fn node_exists(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let criteria = callback(interp, args, "nodeExists")?;
    exists(
        interp,
        arg_at(args, 0),
        &Path::default(),
        &criteria,
        span,
        0,
    )
    .map(Value::Bool)
}

/// True when the criteria holds for a node below `value`, in this order:
/// each entry's value, then the nodes below it (a leaf is tested a second
/// time there), then its attributes. The first attribute is tested with an
/// `Attribute` path and walks the others like the entries of an object,
/// with `Object` path elements.
fn exists(
    interp: &mut Interp<'_>,
    value: &Value,
    path: &Path,
    criteria: &Value,
    span: Span,
    depth: usize,
) -> Result<bool> {
    enter(interp, depth)?;
    let below = |interp: &mut Interp<'_>, child: &Value, child_path: &Path| {
        Ok::<bool, RuntimeError>(
            test(interp, criteria, child, child_path, span)?
                || with_stack(|| {
                    exists(
                        interp,
                        child,
                        child_path,
                        criteria,
                        span,
                        depth.saturating_add(1),
                    )
                })?,
        )
    };
    match value.plain() {
        Value::Object(object) => {
            for (key, child) in object.iter() {
                let child_path = path.entry(key);
                if below(interp, child, &child_path)? {
                    return Ok(true);
                }
                let Some(attributes) = key.attributes() else {
                    continue;
                };
                let mut attributes = attributes.iter();
                if let Some((name, attribute)) = attributes.next()
                    && test(
                        interp,
                        criteria,
                        attribute,
                        &child_path.attribute(name),
                        span,
                    )?
                {
                    return Ok(true);
                }
                for (name, attribute) in attributes {
                    let attribute_path = child_path.child(path_element(
                        OBJECT,
                        Value::string(name.name.clone()),
                        name.namespace.as_ref(),
                    ));
                    if below(interp, attribute, &attribute_path)? {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                if below(interp, item, &path.item(index))? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        _ => test(interp, criteria, value, path, span),
    }
}

// ---- path functions ----

/// A validated path element.
pub(crate) struct Element<'v> {
    pub kind: &'v str,
    pub selector: &'v Value,
    pub namespace: Option<&'v Namespace>,
}

/// Reads a path element, with an error for a malformed one.
pub(crate) fn element(value: &Value) -> Result<Element<'_>> {
    let Some(object) = value.as_object() else {
        return Err(not_a_path(value));
    };
    let kind = match object.get("kind").map(Value::plain) {
        Some(Value::String(kind)) if matches!(&**kind, OBJECT | ARRAY | ATTRIBUTE) => kind,
        _ => return Err(not_a_path(value)),
    };
    let selector = match object.get("selector") {
        Some(selector) if matches!(selector.plain(), Value::String(_) | Value::Number(_)) => {
            selector
        }
        _ => return Err(not_a_path(value)),
    };
    let namespace = match object.get("namespace").map(Value::plain) {
        None | Some(Value::Null) => None,
        Some(Value::Namespace(namespace)) => Some(&**namespace),
        Some(other) => {
            return Err(RuntimeError::type_error(format!(
                "the `namespace` of a path element must be a Namespace or null, got {}",
                crate::message::described(other)
            )));
        }
    };
    Ok(Element {
        kind,
        selector,
        namespace,
    })
}

fn not_a_path(value: &Value) -> RuntimeError {
    crate::message::mismatch("a Path", value).for_argument()
}

/// The elements of a path argument.
fn path_arg(value: &Value) -> Result<Vec<Element<'_>>> {
    let Some(items) = value.as_array() else {
        return Err(not_a_path(value));
    };
    items.iter().map(element).collect()
}

fn as_expression_string(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let mut text = String::new();
    for element in path_arg(arg_at(args, 0))? {
        // An array index is a Number, written in its canonical form.
        let selector = match element.selector.plain() {
            number @ Value::Number(_) => crate::coerce::to_string(number, None)?.into(),
            other => coerced_text(other).unwrap_or_default(),
        };
        // A namespace is written as its prefix, `ns#name`, so the
        // expression names the key the element does; the empty namespace
        // is no namespace.
        let prefix = element
            .namespace
            .filter(|namespace| !namespace.uri.is_empty())
            .map(|namespace| format!("{}#", namespace.prefix))
            .unwrap_or_default();
        match element.kind {
            OBJECT => {
                text.push('.');
                text.push_str(&prefix);
                push_selector_name(&mut text, &selector);
            }
            ATTRIBUTE => {
                text.push_str(".@");
                text.push_str(&prefix);
                push_selector_name(&mut text, &selector);
            }
            _ => {
                text.push('[');
                text.push_str(&selector);
                text.push(']');
            }
        }
    }
    Ok(Value::string(text))
}

/// A key name as a selector writes it: bare when it is an identifier,
/// else as a double-quoted string (`."unit price"`).
fn push_selector_name(text: &mut String, name: &str) {
    let mut chars = name.chars();
    let identifier = chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric());
    if identifier {
        text.push_str(name);
        return;
    }
    text.push('"');
    for ch in name.chars() {
        match ch {
            '"' => text.push_str("\\\""),
            '\\' => text.push_str("\\\\"),
            '$' => text.push_str("\\$"),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            ch if ch.is_control() => text.push_str(&format!("\\u{:04x}", u32::from(ch))),
            ch => text.push(ch),
        }
    }
    text.push('"');
}

/// Whether the last element of a path has the kind. Every item must be a
/// path element: an array of other values is no path.
fn last_kind_is(args: &[Value], kind: &str) -> Result<Value> {
    let path = path_arg(arg_at(args, 0))?;
    Ok(Value::Bool(
        path.last().is_some_and(|last| last.kind == kind),
    ))
}

fn is_object_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    last_kind_is(args, OBJECT)
}

fn is_array_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    last_kind_is(args, ARRAY)
}

fn is_attribute_type(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    last_kind_is(args, ATTRIBUTE)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::{CompileOptions, NoModules, RunOptions, compile, run};

    #[test]
    fn expression_strings_keep_namespaces() {
        let parsed = lina_lower::parse(
            "%lina 0.1\nimport lina::util::Tree\nns inv urn:inv\n---\n\
             Tree::asExpressionString([{kind: \"Object\", selector: \"total\", namespace: inv}, \
             {kind: \"Attribute\", selector: \"unit price\", namespace: inv}])",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default()).unwrap();
        let value = run(&program, &HashMap::new(), &RunOptions::default()).unwrap();
        assert_eq!(value.as_str(), Some(".inv#total.@inv#\"unit price\""));
    }
}
