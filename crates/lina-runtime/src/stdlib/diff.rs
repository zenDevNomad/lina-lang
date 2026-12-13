//! `lina::util::Diff`: structural comparison of an actual and an expected
//! value.
//!
//! `diff(actual, expected, {unordered}, path)` returns
//! `{matches, diffs: [{expected, actual, path}]}`. Objects compare entry by
//! entry in order (or sorted by key with `unordered: true`), arrays item by
//! item; a size mismatch is reported instead of the entries. Within a
//! container the differences are listed from the last child to the first.
//! Values in messages are written in the Lina format.

use std::cmp::Ordering;

use lina_tree::Span;
use lina_value::{Key, Object, QName, Value};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::RegistryBuilder;
use crate::stdlib::tree::enter;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::with_stack;

pub(crate) const MODULE: &str = "lina::util::Diff";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "diff",
        2,
        4,
        "diff(actual: Any, expected: Any, diffConfig: { unordered?: Boolean } | Null = {unordered: false}, path: String = \"(root)\"): Diff",
        "Compares two values and lists where they differ. Objects must have their entries in the same order unless `unordered` is true; array items always compare by position. A null `diffConfig` stands for the default; a field other than `unordered` fails.",
        diff,
    ).example(r#"Diff::diff({sku: "A1", qty: 2}, {sku: "A1", qty: 3})"#, r#"{matches: false, diffs: [{expected: "3", actual: "2", path: "(root).qty"}]}"#);
}

struct Difference {
    expected: String,
    actual: String,
    path: String,
}

struct Differ<'i, 'p> {
    interp: &'i mut Interp<'p>,
    unordered: bool,
}

fn diff(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let unordered = match args.get(2).map(Value::plain) {
        None | Some(Value::Null) => false,
        Some(Value::Object(config)) => {
            // A misspelt option would silently compare in order.
            crate::stdlib::util::only_known_fields(
                config,
                &["unordered"],
                "a diff configuration",
                "field",
            )?;
            match config.get("unordered").map(Value::plain) {
                None | Some(Value::Null) => false,
                Some(Value::Bool(unordered)) => *unordered,
                Some(other) => {
                    return Err(RuntimeError::type_error(format!(
                        "the `unordered` option must be a Boolean, got {}",
                        crate::message::described(other)
                    )));
                }
            }
        }
        Some(other) => {
            return Err(crate::message::mismatch(
                "an options Object `{unordered?: Boolean}`",
                other,
            ));
        }
    };
    let path = match args.get(3).map(Value::plain) {
        None => "(root)".to_owned(),
        Some(Value::String(path)) => path.to_string(),
        // A Key stands for its name, as everywhere text is expected.
        Some(Value::Key(key)) => key.name.to_string(),
        Some(other) => {
            return Err(crate::message::mismatch("String", other));
        }
    };
    let mut differ = Differ { interp, unordered };
    let differences = differ.compare(arg_at(args, 0), arg_at(args, 1), &path, 0)?;
    let diffs = differences
        .into_iter()
        .map(|difference| {
            Value::Object(Object::from_entries(vec![
                ("expected".into(), Value::string(difference.expected)),
                ("actual".into(), Value::string(difference.actual)),
                ("path".into(), Value::string(difference.path)),
            ]))
        })
        .collect::<Vec<_>>();
    Ok(Value::Object(Object::from_entries(vec![
        ("matches".into(), Value::Bool(diffs.is_empty())),
        ("diffs".into(), Value::array(diffs)),
    ])))
}

impl Differ<'_, '_> {
    fn compare(
        &mut self,
        actual: &Value,
        expected: &Value,
        path: &str,
        depth: usize,
    ) -> Result<Vec<Difference>> {
        enter(self.interp, depth)?;
        match expected.plain() {
            Value::Object(expected_object) => {
                let Value::Object(actual_object) = actual.plain() else {
                    return Ok(vec![kind_mismatch("Object", actual, path)]);
                };
                self.compare_objects(actual_object, expected_object, path, depth)
            }
            Value::Array(expected_items) => {
                let Value::Array(actual_items) = actual.plain() else {
                    return Ok(vec![kind_mismatch("Array", actual, path)]);
                };
                if actual_items.len() != expected_items.len() {
                    return Ok(vec![Difference {
                        expected: count(expected_items.len(), "item", "array"),
                        actual: count(actual_items.len(), "item", "array"),
                        path: path.to_owned(),
                    }]);
                }
                let mut children = Vec::with_capacity(expected_items.len());
                for (index, (actual_item, expected_item)) in
                    actual_items.iter().zip(expected_items.iter()).enumerate()
                {
                    let item_path = format!("{path}[{index}]");
                    children.push(with_stack(|| {
                        self.compare(
                            actual_item,
                            expected_item,
                            &item_path,
                            depth.saturating_add(1),
                        )
                    })?);
                }
                Ok(last_first(children))
            }
            _ => {
                if actual.kind() == expected.kind() && actual.op_equals(expected) {
                    return Ok(Vec::new());
                }
                Ok(vec![Difference {
                    expected: self.write(expected)?,
                    actual: self.write(actual)?,
                    path: path.to_owned(),
                }])
            }
        }
    }

    fn compare_objects(
        &mut self,
        actual: &Object,
        expected: &Object,
        path: &str,
        depth: usize,
    ) -> Result<Vec<Difference>> {
        if actual.len() != expected.len() {
            return Ok(vec![Difference {
                expected: count(expected.len(), "entry", "object"),
                actual: count(actual.len(), "entry", "object"),
                path: path.to_owned(),
            }]);
        }
        let mut actual_entries: Vec<&(Key, Value)> = actual.iter().collect();
        let mut expected_entries: Vec<&(Key, Value)> = expected.iter().collect();
        if self.unordered {
            actual_entries.sort_by(|a, b| by_name(&a.0.name, &b.0.name));
            expected_entries.sort_by(|a, b| by_name(&a.0.name, &b.0.name));
        }
        let mut children = Vec::with_capacity(expected_entries.len());
        for ((actual_key, actual_value), (expected_key, expected_value)) in
            actual_entries.into_iter().zip(expected_entries)
        {
            let entry_path = format!(
                "{path}.{}",
                qualified(&expected_key.name, expected_key.namespace.as_deref())
            );
            if !same_name(
                &actual_key.name,
                actual_key.namespace.as_deref(),
                &expected_key.name,
                expected_key.namespace.as_deref(),
            ) {
                // In order, a key that is there but elsewhere is out of
                // place, not missing.
                let elsewhere = !self.unordered
                    && actual.iter().any(|(key, _)| {
                        same_name(
                            &key.name,
                            key.namespace.as_deref(),
                            &expected_key.name,
                            expected_key.namespace.as_deref(),
                        )
                    });
                let mut difference = not_present(&entry_path, expected_value);
                let found = qualified(&actual_key.name, actual_key.namespace.as_deref());
                difference.actual = if elsewhere {
                    format!(
                        "the entry `{found}` in its place, and `{}` at another position (with `unordered: true` the order does not count)",
                        qualified(&expected_key.name, expected_key.namespace.as_deref())
                    )
                } else if self.unordered {
                    "no such entry".to_owned()
                } else {
                    format!("no such entry, but the entry `{found}` in its place")
                };
                children.push(vec![difference]);
                continue;
            }
            let mut entry =
                self.compare_attributes(actual_key, expected_key, &entry_path, depth)?;
            entry.extend(with_stack(|| {
                self.compare(
                    actual_value,
                    expected_value,
                    &entry_path,
                    depth.saturating_add(1),
                )
            })?);
            children.push(entry);
        }
        Ok(last_first(children))
    }

    fn compare_attributes(
        &mut self,
        actual: &Key,
        expected: &Key,
        entry_path: &str,
        depth: usize,
    ) -> Result<Vec<Difference>> {
        let path = format!("{entry_path}.@");
        let actual = actual
            .attributes()
            .filter(|attributes| !attributes.is_empty());
        let expected = expected
            .attributes()
            .filter(|attributes| !attributes.is_empty());
        match (actual, expected) {
            (None, None) => Ok(Vec::new()),
            (Some(actual), None) => {
                let actual = attributes_object(actual.iter());
                Ok(vec![Difference {
                    expected: "no attributes".to_owned(),
                    actual: format!("the attributes {}", self.write(&actual)?),
                    path,
                }])
            }
            (None, Some(expected)) => {
                let expected = attributes_object(expected.iter());
                Ok(vec![Difference {
                    expected: format!("the attributes {}", self.write(&expected)?),
                    actual: "no attributes".to_owned(),
                    path,
                }])
            }
            (Some(actual), Some(expected)) => {
                if actual.len() != expected.len() {
                    return Ok(vec![Difference {
                        expected: count(expected.len(), "attribute", ""),
                        actual: count(actual.len(), "attribute", ""),
                        path,
                    }]);
                }
                let mut actual_entries: Vec<&(QName, Value)> = actual.iter().collect();
                let mut expected_entries: Vec<&(QName, Value)> = expected.iter().collect();
                if self.unordered {
                    actual_entries.sort_by(|a, b| by_name(&a.0.name, &b.0.name));
                    expected_entries.sort_by(|a, b| by_name(&a.0.name, &b.0.name));
                }
                let mut children = Vec::with_capacity(expected_entries.len());
                for ((actual_name, actual_value), (expected_name, expected_value)) in
                    actual_entries.into_iter().zip(expected_entries)
                {
                    let attribute_path = format!(
                        "{path}.{}",
                        qualified(&expected_name.name, expected_name.namespace.as_deref())
                    );
                    if !same_name(
                        &actual_name.name,
                        actual_name.namespace.as_deref(),
                        &expected_name.name,
                        expected_name.namespace.as_deref(),
                    ) {
                        children.push(vec![not_present(&attribute_path, expected_value)]);
                        continue;
                    }
                    children.push(self.compare(
                        actual_value,
                        expected_value,
                        &attribute_path,
                        depth.saturating_add(1),
                    )?);
                }
                Ok(last_first(children))
            }
        }
    }

    /// Use the normal value printer when a value has no literal form.
    /// A host limit or cancellation must still stop the comparison.
    fn write(&self, value: &Value) -> Result<String> {
        let options = self.interp.options();
        let text = match options.host.write(
            value,
            "application/lina",
            &Object::new(),
            &options.limits,
            self.interp.watch(),
        ) {
            Ok(written) => match written.plain() {
                Value::String(text) => text.to_string(),
                Value::Binary(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                other => coerce::describe(other),
            },
            Err(error) if error.is_catchable() => coerce::inline_text(value, 1000),
            Err(error) => return Err(error),
        };
        self.interp.check_string_len(text.len())?;
        Ok(text)
    }
}

/// The children's differences, last child first.
fn last_first(children: Vec<Vec<Difference>>) -> Vec<Difference> {
    children.into_iter().rev().flatten().collect()
}

/// `an array of 3 items`, `an object of 1 entry`, `2 attributes`.
fn count(amount: usize, unit: &str, container: &str) -> String {
    let unit = match (amount, unit) {
        (1, _) => unit.to_owned(),
        (_, "entry") => "entries".to_owned(),
        _ => format!("{unit}s"),
    };
    let article = if container.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    if container.is_empty() {
        format!("{amount} {unit}")
    } else {
        format!("{article} {container} of {amount} {unit}")
    }
}

fn kind_mismatch(expected: &str, actual: &Value, path: &str) -> Difference {
    Difference {
        expected: format!("a value of type {expected}"),
        actual: format!("a value of type {}", actual.type_name()),
        path: path.to_owned(),
    }
}

fn not_present(path: &str, expected: &Value) -> Difference {
    Difference {
        expected: format!("an entry of type {}", expected.type_name()),
        actual: "no such entry".to_owned(),
        path: path.to_owned(),
    }
}

fn by_name(a: &str, b: &str) -> Ordering {
    a.cmp(b)
}

/// A name with its namespace prefix, as in `ns#name`.
fn qualified(name: &str, namespace: Option<&lina_value::Namespace>) -> String {
    match namespace {
        Some(namespace) => format!("{}#{name}", namespace.prefix),
        None => name.to_owned(),
    }
}

/// Names match when the local names and the namespace URIs do; no
/// namespace and the empty namespace are the same.
fn same_name(
    a: &str,
    a_namespace: Option<&lina_value::Namespace>,
    b: &str,
    b_namespace: Option<&lina_value::Namespace>,
) -> bool {
    let uri = |namespace: Option<&lina_value::Namespace>| {
        namespace.map_or(String::new(), |namespace| namespace.uri.to_string())
    };
    a == b && uri(a_namespace) == uri(b_namespace)
}

fn attributes_object<'a>(attributes: impl Iterator<Item = &'a (QName, Value)>) -> Value {
    Value::Object(Object::from_entries(
        attributes
            .map(|(name, value)| {
                (
                    Key::new(name.name.clone()).with_namespace(name.namespace.clone()),
                    value.clone(),
                )
            })
            .collect(),
    ))
}
