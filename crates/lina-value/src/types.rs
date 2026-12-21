//! Type descriptors. Types are values (`typeOf(x)` returns one,
//! `x is String` tests against one), so they live next to the values.

use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock, Weak};

use crate::Value;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

impl Eq for TypeReference {}

// A reference's identity for structural type equality is its declared
// name. Following its weak target could also walk a recursive type.
impl Hash for TypeReference {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

/// A declaration's fields in source order. The first occurrence of
/// each name is indexed lazily and shared by every use of the type.
#[derive(Clone, Default)]
pub struct Fields(Arc<FieldList>);

type FieldIndex = std::collections::HashMap<Arc<str>, usize, foldhash::fast::RandomState>;

#[derive(Default)]
struct FieldList {
    entries: Vec<FieldType>,
    names: OnceLock<FieldIndex>,
}

impl Clone for FieldList {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            names: OnceLock::new(),
        }
    }
}

impl From<Vec<FieldType>> for Fields {
    fn from(entries: Vec<FieldType>) -> Self {
        Self(Arc::new(FieldList {
            entries,
            names: OnceLock::new(),
        }))
    }
}

impl FromIterator<FieldType> for Fields {
    fn from_iter<I: IntoIterator<Item = FieldType>>(iter: I) -> Self {
        Self::from(iter.into_iter().collect::<Vec<_>>())
    }
}

impl std::ops::Deref for Fields {
    type Target = [FieldType];
    fn deref(&self) -> &[FieldType] {
        &self.0.entries
    }
}

impl fmt::Debug for Fields {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.entries.fmt(out)
    }
}

impl PartialEq for Fields {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.entries == other.0.entries
    }
}

impl Eq for Fields {}

impl Hash for Fields {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.entries.hash(state);
    }
}

impl Fields {
    fn index(&self) -> &FieldIndex {
        self.0.names.get_or_init(|| {
            let mut first = FieldIndex::with_capacity_and_hasher(self.len(), Default::default());
            for (i, field) in self.iter().enumerate() {
                if let Some(name) = &field.name {
                    first.entry(name.clone()).or_insert(i);
                }
            }
            first
        })
    }

    /// The first field of this name, independent of namespace.
    pub fn named(&self, name: &str) -> Option<&FieldType> {
        if self.len() <= 16 {
            return self
                .iter()
                .find(|field| field.name.as_deref() == Some(name));
        }
        self.get(*self.index().get(name)?)
    }

    /// True if every position has a different name, with no wildcards.
    pub fn uniquely_named(&self) -> bool {
        match &**self {
            [] => true,
            [field] => field.name.is_some(),
            _ => self.index().len() == self.len(),
        }
    }

    /// Type substitution can change a declaration. Never leave an index
    /// describing the original list attached to the modified copy.
    pub fn make_mut(&mut self) -> &mut [FieldType] {
        let data = Arc::make_mut(&mut self.0);
        data.names.take();
        &mut data.entries
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ObjectType {
    pub fields: Fields,
    /// `{| … |}` objects reject fields that are not declared.
    pub closed: bool,
    /// `{- … -}` objects require the declared field order.
    pub ordered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionType {
    pub params: Vec<ParamType>,
    /// The declared result type; `None` for a function written without one
    /// (`typeOf((x) -> x)`).
    pub result: Option<Box<Type>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
        self.metadata_view().into_owned()
    }

    /// Borrow the common single layer of unique keys. Inherited or
    /// duplicate metadata need merging in outermost-first order.
    pub fn metadata_view(&self) -> Cow<'_, crate::Object> {
        self.metadata_within(0)
    }

    fn metadata_within(&self, depth: usize) -> Cow<'_, crate::Object> {
        match self {
            Type::Named { target, .. } => return target.metadata_within(depth),
            Type::WithMetadata { ty, metadata } => {
                if !matches!(
                    **ty,
                    Type::WithMetadata { .. } | Type::Named { .. } | Type::Reference(_)
                ) && metadata
                    .keys()
                    .enumerate()
                    .all(|(i, key)| !metadata.keys().take(i).any(|other| other.name == key.name))
                {
                    return Cow::Borrowed(metadata);
                }
            }
            Type::Reference(reference) => {
                if depth < MAX_REFERENCE_DEPTH
                    && let Some(target) = reference.target()
                {
                    return Cow::Owned(target.metadata_within(depth + 1).into_owned());
                }
                return Cow::Borrowed(crate::Object::empty());
            }
            _ => return Cow::Borrowed(crate::Object::empty()),
        }
        let mut entries = Vec::new();
        self.collect_metadata(&mut entries, depth);
        Cow::Owned(crate::Object::from_entries(entries))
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

    /// Follows aliases and references without copying their targets.
    /// A missing target or a cycle of aliases stands for `Any`.
    pub fn resolved(&self) -> ResolvedType<'_> {
        let mut result = ResolvedType::Borrowed(self);
        for depth in 0..=MAX_REFERENCE_DEPTH {
            let Type::Reference(reference) = &*result else {
                return result;
            };
            if depth == MAX_REFERENCE_DEPTH {
                break;
            }
            let Some(target) = reference.target() else {
                break;
            };
            result = ResolvedType::Shared(target);
        }
        ResolvedType::Borrowed(&Type::Any)
    }
}

/// A view of a type with the leading wrappers removed. A weak reference
/// needs a strong owner for as long as its target is in use.
pub enum ResolvedType<'a> {
    Borrowed(&'a Type),
    Shared(Arc<Type>),
}

impl std::ops::Deref for ResolvedType<'_> {
    type Target = Type;

    fn deref(&self) -> &Type {
        let mut current = match self {
            Self::Borrowed(ty) => *ty,
            Self::Shared(ty) => ty.as_ref(),
        };
        while let Type::Named { target, .. } | Type::WithMetadata { ty: target, .. } = current {
            current = target;
        }
        current
    }
}

impl ResolvedType<'_> {
    pub fn into_owned(self) -> Type {
        (*self).clone()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, Object};

    #[test]
    fn mutating_fields_rebuilds_the_name_index_only_on_the_modified_copy() {
        let mut fields: Fields = (0..24)
            .map(|i| FieldType {
                name: Some(format!("f{i}").into()),
                optional: i > 0,
                repeated: false,
                namespace: None,
                attributes: vec![],
                value: Type::String,
            })
            .collect();
        assert!(fields.uniquely_named());
        let original = fields.clone();
        fields.make_mut()[0].name = Some("f7".into());
        assert!(!fields.uniquely_named());
        assert!(!fields.named("f7").unwrap().optional);
        assert!(fields.named("f0").is_none());
        assert!(original.uniquely_named());
        assert!(original.named("f7").unwrap().optional);
        assert!(original.named("f0").is_some());

        // The modified copy now owns its entries outright.
        fields.make_mut()[0].name = None;
        assert!(!fields.uniquely_named());
        assert!(fields.named("f7").unwrap().optional);
        fields.make_mut()[0].name = Some("fresh".into());
        assert!(fields.uniquely_named());
        assert!(fields.named("fresh").is_some());
        assert!(original.named("fresh").is_none());
    }

    #[test]
    fn resolved_reference_keeps_its_target_alive_only_for_the_view() {
        let reference = Arc::new(TypeReference::new("Rows"));
        let ty = Type::Reference(reference.clone());
        assert_eq!(*ty.resolved(), Type::Any);
        let target = Arc::new(Type::Named {
            name: "Rows".into(),
            target: Box::new(Type::Array(Box::new(Type::String))),
        });
        reference.set(&target);
        let resolved = ty.resolved();
        drop(target);
        assert!(reference.target().is_some());
        assert_eq!(*resolved, Type::Array(Box::new(Type::String)));
        drop(resolved);
        assert_eq!(*ty.resolved(), Type::Any);
    }

    #[test]
    fn metadata_keeps_the_first_value_of_each_name_outermost_first() {
        let reference = Arc::new(TypeReference::new("Price"));
        let target = Arc::new(Type::WithMetadata {
            ty: Box::new(Type::Number),
            metadata: Object::from_entries(vec![
                (Key::new("unit"), Value::from("EUR")),
                (Key::new("max"), Value::from(2)),
            ]),
        });
        reference.set(&target);
        let ty = Type::WithMetadata {
            ty: Box::new(Type::Reference(reference)),
            metadata: Object::from_entries(vec![
                (Key::new("max"), Value::from(1)),
                (Key::new("max"), Value::from(3)),
            ]),
        };
        assert_eq!(
            ty.metadata().entries(),
            &[
                (Key::new("max"), Value::from(1)),
                (Key::new("unit"), Value::from("EUR"))
            ]
        );
        assert_eq!(*ty.resolved(), Type::Number);
        let cyclic = Arc::new(TypeReference::new("Loop"));
        let ty = Arc::new(Type::Reference(cyclic.clone()));
        cyclic.set(&ty);
        assert_eq!(*ty.resolved(), Type::Any);
        assert!(ty.metadata_view().is_empty());
    }
}
