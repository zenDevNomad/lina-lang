//! Runtime type tests, as `is`, `case x is T` and declared parameter types
//! use them.

use lina_value::{FieldType, Key, Type, Value, WalkBudget};

use crate::stdlib::util::with_stack;

/// A Lina wildcard checks every key. An imported schema can constrain
/// only the keys it did not declare, using `additionalProperties`.
pub(crate) fn wildcard<'a>(
    object: &'a lina_value::ObjectType,
    field: &FieldType,
) -> impl Fn(&str) -> bool + 'a {
    let extra = matches!(
        field.value.metadata().get("additionalProperties"),
        Some(Value::Bool(true))
    );
    move |key| !extra || !object.fields.iter().any(|f| f.name.as_deref() == Some(key))
}

/// True when the attributes of `key` meet those a field declares with
/// `key @(id: T, lang?: U)`: each is there and has its type, or is optional
/// or takes `null`.
fn attributes_conform<const DECLARED: bool>(
    key: &Key,
    declared: &[FieldType],
    budget: &mut WalkBudget,
) -> bool {
    declared.iter().all(|attribute| {
        let Some(name) = attribute.name.as_deref() else {
            return true;
        };
        match key.attributes().and_then(|attributes| attributes.get(name)) {
            Some(value) => conforms_within::<DECLARED>(value, &attribute.value, budget),
            None => {
                attribute.optional
                    || conforms_within::<DECLARED>(&Value::Null, &attribute.value, budget)
            }
        }
    })
}

/// A range satisfies an array declaration only if every Number is a
/// valid item. Do not iterate a possibly enormous range to decide this.
pub(crate) fn takes_numbers(ty: &Type) -> bool {
    match &*ty.resolved() {
        Type::Any | Type::Number | Type::Parameter(_) => true,
        Type::Union(members) => members.iter().any(takes_numbers),
        Type::Intersection(members) => members.iter().all(takes_numbers),
        _ => false,
    }
}

/// True when `value` belongs to `ty`. Inside a run, the test stops at the
/// run's deadline ([`WalkBudget`]): a value whose parts are shared can hold
/// exponentially many values.
pub fn conforms(value: &Value, ty: &Type) -> bool {
    conforms_within::<false>(value, ty, &mut WalkBudget::new())
}

/// A declaration accepts ranges wherever it expects an array of numbers,
/// including inside an object or another array. An `is` test is strict.
pub(crate) fn fits_declared(value: &Value, ty: &Type) -> bool {
    conforms_within::<true>(value, ty, &mut WalkBudget::new())
}

fn conforms_within<const DECLARED: bool>(
    value: &Value,
    ty: &Type,
    budget: &mut WalkBudget,
) -> bool {
    if budget.stops() {
        return false;
    }
    let value = value.plain();
    match ty {
        Type::Any => true,
        Type::Nothing => false,
        Type::Null => matches!(value, Value::Null),
        Type::Boolean => matches!(value, Value::Bool(_)),
        Type::Number => matches!(value, Value::Number(_)),
        Type::String => matches!(value, Value::String(_)),
        Type::Key => matches!(value, Value::Key(_)),
        Type::Date => matches!(value, Value::Date(_)),
        Type::Time => matches!(value, Value::Time(_)),
        Type::LocalTime => matches!(value, Value::LocalTime(_)),
        Type::DateTime => matches!(value, Value::DateTime(_)),
        Type::LocalDateTime => matches!(value, Value::LocalDateTime(_)),
        Type::TimeZone => matches!(value, Value::TimeZone(_)),
        Type::Period => matches!(value, Value::Period(_)),
        Type::Binary => matches!(value, Value::Binary(_)),
        Type::Regex => matches!(value, Value::Regex(_)),
        Type::Range => matches!(value, Value::Range(_)),
        Type::Namespace => matches!(value, Value::Namespace(_)),
        Type::Uri => matches!(value, Value::Uri(_)),
        // A declared function type tests the arity only:
        // `((a, b) -> a) is (Number) -> String` is false, and parameter
        // types are not compared.
        Type::Function(function) => match value {
            Value::Function(callable) => {
                function.result.is_none() || {
                    let count = function.params.len();
                    callable.min_arity() <= count && count <= callable.arity()
                }
            }
            _ => false,
        },
        // `Type<T>` holds the type values that describe `T`:
        // `String is Type<String>`, not `Number is Type<String>`.
        Type::Type(described) => match value {
            Value::Type(ty) => match &*described.resolved() {
                Type::Any | Type::Parameter(_) => true,
                described => *ty.resolved() == *described,
            },
            _ => false,
        },
        // Every item must have the item type (`[1, "a"] is Array<Number>`
        // is false), and a Range is not an Array.
        Type::Array(item) => match value {
            Value::Range(_) if DECLARED => takes_numbers(item),
            // A recursive type follows the value as deep as it goes.
            Value::Array(items) => with_stack(|| {
                items
                    .iter()
                    .all(|value| conforms_within::<DECLARED>(value, item, budget))
            }),
            _ => false,
        },
        Type::Object(object_type) => match value {
            Value::Object(object) => with_stack(|| {
                if object_type.fields.is_empty() {
                    return !object_type.closed || object.is_empty();
                }
                for field in &object_type.fields {
                    match &field.name {
                        Some(name) => {
                            // `ns#a: T` takes only a key in that namespace.
                            let namespace = field.namespace.as_ref().map(|ns| &*ns.uri);
                            let found = object.get_all(name, namespace);
                            if found.is_empty() {
                                if !field.optional {
                                    return false;
                                }
                            } else if (!field.repeated && found.len() > 1)
                                || !found.iter().all(|(key, value)| {
                                    conforms_within::<DECLARED>(value, &field.value, budget)
                                        && attributes_conform::<DECLARED>(
                                            key,
                                            &field.attributes,
                                            budget,
                                        )
                                })
                            {
                                return false;
                            }
                        }
                        None => {
                            let applies = wildcard(object_type, field);
                            if !object.iter().all(|(key, value)| {
                                !applies(&key.name)
                                    || conforms_within::<DECLARED>(value, &field.value, budget)
                            }) {
                                return false;
                            }
                        }
                    }
                }
                if object_type.closed {
                    let declared = |key: &str| {
                        object_type
                            .fields
                            .iter()
                            .any(|field| field.name.as_deref().is_none_or(|name| name == key))
                    };
                    if !object.keys().all(|key| declared(&key.name)) {
                        return false;
                    }
                }
                true
            }),
            _ => false,
        },
        Type::Union(members) => members
            .iter()
            .any(|member| conforms_within::<DECLARED>(value, member, budget)),
        Type::Intersection(members) => members
            .iter()
            .all(|member| conforms_within::<DECLARED>(value, member, budget)),
        Type::Literal(literal) => literal.op_equals(value),
        Type::Named { target, .. } => conforms_within::<DECLARED>(value, target, budget),
        Type::WithMetadata { ty, .. } => conforms_within::<DECLARED>(value, ty, budget),
        Type::Reference(reference) => reference
            .target()
            .is_none_or(|target| conforms_within::<DECLARED>(value, &target, budget)),
        Type::Parameter(_) => true,
    }
}
