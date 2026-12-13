//! Type descriptors. Types are values (`typeOf(x)` returns one,
//! `x is String` tests against one), so they live next to the values.

use std::borrow::Cow;
use std::fmt;
use std::sync::{Arc, OnceLock, Weak};

use crate::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Any,
    Nothing,
    Null,
    Boolean,
    Number,
    String,
    Key,
    Object(ObjectType),
    Array(Box<Type>),
    Date,
    Time,
    LocalTime,
    DateTime,
    LocalDateTime,
    TimeZone,
    Period,
    Binary,
    Regex,
    Range,
    Namespace,
    Uri,
    Function(FunctionType),
    /// The type of types, `Type<T>`.
    Type(Box<Type>),
    Union(Vec<Type>),
    Intersection(Vec<Type>),
    Literal(Value),
    /// A named alias, such as `type Customer = { … }`, kept for `nameOf`.
    Named {
        name: Arc<str>,
        target: Box<Type>,
    },
    /// A type parameter inside a generic declaration.
    Parameter(Arc<str>),
    /// A type with metadata, `Number { format: "#.00" }`. The metadata are
    /// the options of `as` with this type and show in `metadataOf`.
    WithMetadata {
        ty: Box<Type>,
        metadata: crate::Object,
    },
    /// A declared type named inside another type expression
    /// (`Array<Category>`), resolved lazily so types can be recursive.
    Reference(Arc<TypeReference>),
}

/// The target of a [`Type::Reference`]: set once the referenced declaration
/// is compiled; until then, and once the program that declared it is gone,
/// the reference stands for `Any`. The reference holds its target weakly:
/// a recursive declaration refers to itself through it, and the program
/// that compiled the declaration owns it.
pub struct TypeReference {
    pub name: Arc<str>,
    target: OnceLock<Weak<Type>>,
}

impl TypeReference {
    pub fn new(name: impl Into<Arc<str>>) -> TypeReference {
        TypeReference {
            name: name.into(),
            target: OnceLock::new(),
        }
    }

    /// Points the reference at its declaration, which the caller keeps
    /// alive; later calls change nothing.
    pub fn set(&self, target: &Arc<Type>) {
        let _ = self.target.set(Arc::downgrade(target));
    }

    pub fn target(&self) -> Option<Arc<Type>> {
        self.target.get()?.upgrade()
    }
}

impl fmt::Debug for TypeReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "&{}", self.name)
    }
}

impl PartialEq for TypeReference {
    fn eq(&self, other: &TypeReference) -> bool {
        self.name == other.name
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ObjectType {
    pub fields: Vec<FieldType>,
    /// `{| … |}` objects reject fields that are not declared.
    pub closed: bool,
    /// `{- … -}` objects require the declared field order.
    pub ordered: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldType {
    /// `None` matches any key name, as in `{ _: String }`.
    pub name: Option<Arc<str>>,
    pub optional: bool,
    /// `key*: T` allows the key to repeat.
    pub repeated: bool,
    pub value: Type,
    /// `ns#key: T`: the namespace of the key.
    pub namespace: Option<Arc<crate::Namespace>>,
    /// `key @(a: T, b?: U): V`: the declared attributes, as fields.
    pub attributes: Vec<FieldType>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionType {
    pub params: Vec<ParamType>,
    /// The declared result type; `None` for a function written without one
    /// (`typeOf((x) -> x)`).
    pub result: Option<Box<Type>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamType {
    pub name: Option<Arc<str>>,
    pub value: Type,
    pub optional: bool,
}

impl Type {
    /// The name of the type, as printed by `typeOf` and in errors.
    pub fn name(&self) -> String {
        match self {
            Type::Any => "Any".into(),
            Type::Nothing => "Nothing".into(),
            Type::Null => "Null".into(),
            Type::Boolean => "Boolean".into(),
            Type::Number => "Number".into(),
            Type::String => "String".into(),
            Type::Key => "Key".into(),
            Type::Object(_) => "Object".into(),
            Type::Array(_) => "Array".into(),
            Type::Date => "Date".into(),
            Type::Time => "Time".into(),
            Type::LocalTime => "LocalTime".into(),
            Type::DateTime => "DateTime".into(),
            Type::LocalDateTime => "LocalDateTime".into(),
            Type::TimeZone => "TimeZone".into(),
            Type::Period => "Period".into(),
            Type::Binary => "Binary".into(),
            Type::Regex => "Regex".into(),
            Type::Range => "Range".into(),
            Type::Namespace => "Namespace".into(),
            Type::Uri => "Uri".into(),
            Type::Function(_) => "Function".into(),
            Type::Type(_) => "Type".into(),
            Type::Union(members) => members
                .iter()
                .map(Type::name)
                .collect::<Vec<_>>()
                .join(" | "),
            Type::Intersection(members) => members
                .iter()
                .map(Type::name)
                .collect::<Vec<_>>()
                .join(" & "),
            // A literal type is written as the type of its value.
            Type::Literal(value) => value.type_name().into(),
            Type::Named { name, .. } => name.to_string(),
            Type::Parameter(name) => name.to_string(),
            Type::WithMetadata { ty, .. } => ty.name(),
            Type::Reference(reference) => reference.name.to_string(),
        }
    }

    /// The metadata of the type and the aliases it is built from, the
    /// outermost keys first: `type Big = Amount { precision: 12 }` over
    /// `type Amount = Number { unit: "EUR" }` has `{precision: 12, unit:
    /// "EUR"}`.
    pub fn metadata(&self) -> crate::Object {
        let mut entries: Vec<(crate::Key, Value)> = Vec::new();
        self.collect_metadata(&mut entries, 0);
        crate::Object::from_entries(entries)
    }

    fn collect_metadata(&self, entries: &mut Vec<(crate::Key, Value)>, depth: usize) {
        // A reference cycle without metadata in between has nothing to add.
        if depth > MAX_REFERENCE_DEPTH {
            return;
        }
        match self {
            Type::Named { target, .. } => target.collect_metadata(entries, depth),
            Type::WithMetadata { ty, metadata } => {
                for (key, value) in metadata.iter() {
                    if !entries.iter().any(|(known, _)| known.name == key.name) {
                        entries.push((key.clone(), value.clone()));
                    }
                }
                ty.collect_metadata(entries, depth);
            }
            Type::Reference(reference) => {
                if let Some(target) = reference.target() {
                    target.collect_metadata(entries, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// Follows named aliases and references to the underlying type. Only
    /// a reference makes a copy; a reference that is not set (or whose
    /// program is gone) is `Any`.
    pub fn resolved(&self) -> Cow<'_, Type> {
        self.resolved_within(0)
    }

    fn resolved_within(&self, depth: usize) -> Cow<'_, Type> {
        match self {
            Type::Named { target, .. } => target.resolved_within(depth),
            Type::WithMetadata { ty, .. } => ty.resolved_within(depth),
            Type::Reference(reference) => match reference.target() {
                // `type A = B` and `type B = A` refer to nothing.
                Some(target) if depth < MAX_REFERENCE_DEPTH => {
                    Cow::Owned(target.resolved_within(depth + 1).into_owned())
                }
                _ => Cow::Owned(Type::Any),
            },
            other => Cow::Borrowed(other),
        }
    }
}

/// How many references [`Type::resolved`] follows in a row before it gives
/// up on a cycle of aliases.
const MAX_REFERENCE_DEPTH: usize = 64;

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}
