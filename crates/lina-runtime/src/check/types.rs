//! Operations on static types: unions, assignability, type variables and
//! the names used in messages.
//!
//! Static types are the runtime's [`Type`] descriptors. `Any` stands for
//! "not known": it fits everywhere and everything fits it, so code the
//! checker cannot follow is never rejected.

// Allowed: recursion depth, which the checker bounds, and positions found in
// the same field list.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::Arc;

use lina_value::{FieldType, FunctionType, ObjectType, Type, TypeReference, Value};

use crate::typecheck;

/// Whether a value of one type can be passed where another is expected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Yes,
    /// Depends on the value, or on what the checker does not know.
    Maybe,
    No,
}

impl Fit {
    fn and(self, other: Fit) -> Fit {
        match (self, other) {
            (Fit::No, _) | (_, Fit::No) => Fit::No,
            (Fit::Maybe, _) | (_, Fit::Maybe) => Fit::Maybe,
            _ => Fit::Yes,
        }
    }

    fn or(self, other: Fit) -> Fit {
        match (self, other) {
            (Fit::Yes, _) | (_, Fit::Yes) => Fit::Yes,
            (Fit::Maybe, _) | (_, Fit::Maybe) => Fit::Maybe,
            _ => Fit::No,
        }
    }
}

/// How a value meets an expected type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Arguments of builtin functions: text stands for text and a Regex
    /// only (`"1"` is no Number), a value the checker cannot pin down
    /// passes, and array items are not checked.
    Coerce,
    /// Arguments of user functions: the argument itself is met as for a
    /// builtin, but the items and fields inside it are checked exactly
    /// (`f([1, 2])` does not fit `(x: Array<String>)`).
    Argument,
    /// Declared `var` and return types: checked exactly.
    Exact,
}

/// The type with aliases, metadata and references removed at the top.
pub fn resolve(ty: &Type) -> Type {
    ty.resolved().into_owned()
}

/// The members of a type, unions flattened and aliases resolved.
pub fn members(ty: &Type) -> Vec<Type> {
    let mut out = Vec::new();
    collect_members(ty, &mut out, 0);
    out
}

fn collect_members(ty: &Type, out: &mut Vec<Type>, depth: usize) {
    if depth > 16 {
        out.push(Type::Any);
        return;
    }
    match &*ty.resolved() {
        Type::Union(members) => {
            for member in members {
                collect_members(member, out, depth + 1);
            }
        }
        _ => out.push(ty.clone()),
    }
}

/// A union of `types`, flattened, without duplicates and `Nothing`; `Any`
/// absorbs the rest. Members keep their aliases for messages.
pub fn union(types: impl IntoIterator<Item = Type>) -> Type {
    let mut flat: Vec<Type> = Vec::new();
    let mut scratch = Vec::new();
    // Values in a large array can have thousands of distinct literal
    // or record types. Index structural equality without changing the
    // order of members or following the targets of named references.
    #[allow(clippy::mutable_key_type)]
    let mut seen = std::collections::HashSet::new();
    for ty in types {
        collect_members(&ty, &mut scratch, 0);
        for member in scratch.drain(..) {
            match &*member.resolved() {
                Type::Any => return Type::Any,
                Type::Nothing => continue,
                _ => {}
            }
            let new = if flat.len() < 12 {
                !flat.contains(&member)
            } else {
                if seen.is_empty() {
                    seen.extend(flat.iter().cloned());
                }
                seen.insert(member.clone())
            };
            if new {
                flat.push(member);
            }
        }
    }
    // A literal is part of its kind: `Number | 2` is `Number`.
    if flat.len() > 1 && flat.iter().any(|ty| !matches!(ty, Type::Literal(_))) {
        let kinds: Vec<_> = if seen.is_empty() {
            flat.iter()
                .filter(|ty| !matches!(ty, Type::Literal(_)))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        flat.retain(|member| match member {
            Type::Literal(value) if seen.is_empty() => !kinds.contains(&kind_of_value(value)),
            Type::Literal(value) => !seen.contains(&kind_of_value(value)),
            _ => true,
        });
    }
    match flat.len() {
        0 => Type::Nothing,
        1 => flat.pop().unwrap_or(Type::Any),
        _ => Type::Union(flat),
    }
}

/// True when the type is exactly known: no `Any` and no type variables
/// among its top-level members.
pub fn is_known(ty: &Type) -> bool {
    members(ty)
        .iter()
        .all(|member| !matches!(&*member.resolved(), Type::Any | Type::Parameter(_)))
}

pub fn is_null(ty: &Type) -> bool {
    matches!(&*ty.resolved(), Type::Null)
}

/// True when `null` fits the type.
pub fn accepts_null(ty: &Type) -> bool {
    members(ty).iter().any(|member| {
        matches!(
            &*member.resolved(),
            Type::Null | Type::Any | Type::Parameter(_)
        )
    })
}

/// The type without its `Null` members (`T | Null` is `T`).
pub fn non_null(ty: &Type) -> Type {
    let members = members(ty);
    if !members.iter().any(is_null) {
        return ty.clone();
    }
    union(members.into_iter().filter(|member| !is_null(member)))
}

/// A literal type becomes the type of its value: `"a"` is `String`.
pub fn widen(ty: &Type) -> Type {
    match ty {
        Type::Literal(value) => kind_of_value(value),
        Type::Union(members) => union(members.iter().map(widen)),
        other => other.clone(),
    }
}

/// The static type of a value, keeping scalars as literals.
pub fn of_value(value: &Value) -> Type {
    match value.plain() {
        Value::Null => Type::Null,
        Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            Type::Literal(value.plain().clone())
        }
        other => kind_of_value(other),
    }
}

fn kind_of_value(value: &Value) -> Type {
    match value.plain() {
        Value::Null => Type::Null,
        Value::Bool(_) => Type::Boolean,
        Value::Number(_) => Type::Number,
        Value::String(_) => Type::String,
        Value::Key(_) => Type::Key,
        Value::Array(items) => Type::Array(Box::new(union(items.iter().map(of_value)))),
        Value::Object(object) => Type::Object(ObjectType {
            fields: object
                .iter()
                .map(|(key, value)| field(&key.name, of_value(value), false))
                .collect(),
            closed: true,
            ordered: false,
        }),
        Value::Date(_) => Type::Date,
        Value::Time(_) => Type::Time,
        Value::LocalTime(_) => Type::LocalTime,
        Value::DateTime(_) => Type::DateTime,
        Value::LocalDateTime(_) => Type::LocalDateTime,
        Value::TimeZone(_) => Type::TimeZone,
        Value::Period(_) => Type::Period,
        Value::Binary(_) => Type::Binary,
        Value::Regex(_) => Type::Regex,
        Value::Range(_) => Type::Range,
        Value::Namespace(_) => Type::Namespace,
        Value::Uri(_) => Type::Uri,
        Value::Type(ty) => Type::Type(Box::new((**ty).clone())),
        Value::Function(_) => Type::Function(FunctionType {
            params: Vec::new(),
            result: None,
        }),
        _ => Type::Any,
    }
}

pub fn field(name: &str, value: Type, optional: bool) -> FieldType {
    FieldType {
        name: Some(name.into()),
        optional,
        repeated: false,
        value,
        namespace: None,
        attributes: Vec::new(),
    }
}

/// The kinds of values a type describes, for coercion rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Null,
    Scalar,
    Array,
    Range,
    Object,
    Function,
    Type,
}

fn kind(ty: &Type) -> Option<Kind> {
    Some(match ty {
        Type::Null => Kind::Null,
        Type::Array(_) => Kind::Array,
        Type::Range => Kind::Range,
        Type::Object(_) => Kind::Object,
        Type::Function(_) => Kind::Function,
        Type::Type(_) => Kind::Type,
        Type::Literal(value) => match value.plain() {
            Value::Null => Kind::Null,
            _ => Kind::Scalar,
        },
        Type::Boolean
        | Type::Number
        | Type::String
        | Type::Key
        | Type::Date
        | Type::Time
        | Type::LocalTime
        | Type::DateTime
        | Type::LocalDateTime
        | Type::TimeZone
        | Type::Period
        | Type::Binary
        | Type::Regex
        | Type::Namespace
        | Type::Uri => Kind::Scalar,
        _ => return None,
    })
}

/// Keep the current path of resolved type pairs. References with the
/// same name can denote different declarations, so compare addresses
/// while the reference guards in the caller keep both targets alive.
struct Comparison<'a> {
    sub: &'a Type,
    sup: &'a Type,
    mode: Mode,
    depth: usize,
    parent: Option<&'a Comparison<'a>>,
}

impl<'a> Comparison<'a> {
    fn enter(sub: &'a Type, sup: &'a Type, mode: Mode, parent: Option<&'a Self>) -> Option<Self> {
        let depth = parent.map_or(0, |p| p.depth + 1);
        if depth > 24 || crate::compile::compile_stops() {
            return None;
        }
        let mut ancestor = parent;
        while let Some(previous) = ancestor {
            if mode == previous.mode
                && std::ptr::eq(sub, previous.sub)
                && std::ptr::eq(sup, previous.sup)
            {
                return None;
            }
            ancestor = previous.parent;
        }
        Some(Self {
            sub,
            sup,
            mode,
            depth,
            parent,
        })
    }
}

/// A growing array of different literal values commonly flows straight
/// into a generic callback. Literal matching in every mode is Lina value
/// equality, so membership replaces a cross-product of comparisons.
#[allow(clippy::mutable_key_type)]
fn literal_targets<'a>(
    sub: &[Type],
    sup: &'a Type,
) -> Option<std::collections::HashSet<&'a Value>> {
    let Type::Union(expected) = sup else {
        return None;
    };
    if sub.len() < 12
        || expected.len() < 12
        || !sub.iter().all(|member| matches!(member, Type::Literal(_)))
    {
        return None;
    }
    expected
        .iter()
        .map(|member| match member {
            Type::Literal(value) => Some(value),
            _ => None,
        })
        .collect()
}

/// Whether `sub` fits `sup`.
pub fn fits(sub: &Type, sup: &Type, mode: Mode) -> Fit {
    fits_within(sub, sup, mode, None)
}

fn fits_within(sub: &Type, sup: &Type, mode: Mode, parent: Option<&Comparison<'_>>) -> Fit {
    // A range is an array of numbers, but not a tree path.
    if matches!(sup, Type::Named { name, .. } if &**name == "Path")
        && matches!(&*sub.resolved(), Type::Range)
    {
        return Fit::No;
    }
    let sub_resolved = sub.resolved();
    let sup_resolved = sup.resolved();
    let (sub, sup) = (&*sub_resolved, &*sup_resolved);
    let Some(pair) = Comparison::enter(sub, sup, mode, parent) else {
        return Fit::Maybe;
    };
    let coercing = matches!(mode, Mode::Coerce | Mode::Argument);
    match (sub, sup) {
        (_, Type::Any | Type::Parameter(_)) | (Type::Nothing, _) => return Fit::Yes,
        (Type::Any | Type::Parameter(_), _) => return Fit::Maybe,
        (Type::Union(members), _) => {
            if pair.depth <= 22
                && let Some(targets) = literal_targets(members, sup)
            {
                for member in members {
                    if crate::compile::compile_stops() {
                        return Fit::Maybe;
                    }
                    if let Type::Literal(value) = member
                        && !targets.contains(value)
                    {
                        return Fit::No;
                    }
                }
                return Fit::Yes;
            }
            let mut fit = Fit::Yes;
            for member in members {
                fit = fit.and(fits_within(member, sup, mode, Some(&pair)));
                if fit == Fit::No {
                    break;
                }
            }
            return fit;
        }
        (_, Type::Union(members)) => {
            let mut fit = Fit::No;
            for member in members {
                fit = fit.or(fits_within(sub, member, mode, Some(&pair)));
                if fit == Fit::Yes {
                    break;
                }
            }
            return fit;
        }
        (_, Type::Intersection(members)) => {
            let mut fit = Fit::Yes;
            for member in members {
                fit = fit.and(fits_within(sub, member, mode, Some(&pair)));
                if fit == Fit::No {
                    break;
                }
            }
            return fit;
        }
        (Type::Intersection(_), _) => return Fit::Maybe,
        // The checker lets text through where a type is expected
        // (`isStringType("a")`); the call fails when it runs.
        (Type::String | Type::Literal(Value::String(_)), Type::Type(_)) if coercing => {
            return Fit::Maybe;
        }
        (Type::Literal(value), _) => {
            if typecheck::conforms(value, sup) {
                return Fit::Yes;
            }
            // A literal stands for another scalar type only as text for
            // a Key or a Regex (or a scalar type the runtime takes as
            // given); never for null, a structure or another literal.
            return if coercing
                && matches!(kind(sup), Some(Kind::Scalar))
                && !matches!(sup, Type::Literal(_))
                && statically_coercible(&kind_of_value(value), sup)
            {
                Fit::Yes
            } else {
                Fit::No
            };
        }
        _ => {}
    }
    let (Some(sub_kind), Some(sup_kind)) = (kind(sub), kind(sup)) else {
        return Fit::Maybe;
    };
    match (sub_kind, sup_kind) {
        (Kind::Null, Kind::Null) => Fit::Yes,
        (Kind::Null, _) | (_, Kind::Null) => Fit::No,
        (Kind::Range, Kind::Range) => Fit::Yes,
        // Builtins receive ranges like arrays and check their own items.
        // A declared type must be able to hold every number in the range.
        (Kind::Range, Kind::Array) => match sup {
            Type::Array(item) if mode == Mode::Coerce && !is_bounded(item) => Fit::Yes,
            Type::Array(item) if typecheck::takes_numbers(item) => Fit::Yes,
            _ => Fit::No,
        },
        // Items are not checked for builtins, except against a bounded type
        // variable (`items: Array<T <: Object>`). The items of an
        // argument of a user function are checked exactly, as the call checks
        // them at run time; declared types check items with their own paths.
        (Kind::Array, Kind::Array) => match (sub, sup) {
            (Type::Array(item), Type::Array(expected)) if is_bounded(expected) => {
                match fits_within(item, expected, mode, Some(&pair)) {
                    Fit::No => Fit::No,
                    _ => Fit::Yes,
                }
            }
            (Type::Array(item), Type::Array(expected)) if mode != Mode::Coerce => {
                fits_within(item, expected, Mode::Exact, Some(&pair))
            }
            _ => Fit::Yes,
        },
        (Kind::Type, Kind::Type) => Fit::Yes,
        (Kind::Function, Kind::Function) => {
            let (Type::Function(given), Type::Function(wanted)) = (sub, sup) else {
                return Fit::Maybe;
            };
            let (Some(result), Some(expected)) = (&given.result, &wanted.result) else {
                return Fit::Maybe;
            };
            let required = |f: &FunctionType| f.params.iter().filter(|p| !p.optional).count();
            if required(given) > required(wanted) || given.params.len() < wanted.params.len() {
                return Fit::No;
            }
            // The caller supplies the wanted arguments and receives the
            // given result. Parameters therefore fit in the other direction.
            given.params.iter().zip(&wanted.params).fold(
                fits_within(result, expected, Mode::Exact, Some(&pair)),
                |fit, (accepts, sends)| {
                    fit.and(fits_within(
                        &sends.value,
                        &accepts.value,
                        Mode::Exact,
                        Some(&pair),
                    ))
                },
            )
        }
        (Kind::Object, Kind::Object) => {
            let (Type::Object(sub), Type::Object(sup)) = (sub, sup) else {
                return Fit::Maybe;
            };
            object_fits(sub, sup, &pair)
        }
        (Kind::Scalar, Kind::Scalar) => {
            if sub == sup || matches!((sub, sup), (Type::String, Type::Key)) {
                return Fit::Yes;
            }
            if coercing && !statically_coercible(sub, sup) {
                return Fit::No;
            }
            if let Type::Literal(expected) = sup {
                // A literal type is met by its value only.
                return match sub {
                    Type::Literal(value) if value.op_equals(expected) => Fit::Yes,
                    _ if same_scalar(sub, &kind_of_value(expected)) => Fit::Maybe,
                    _ if coercing => Fit::Maybe,
                    _ => Fit::No,
                };
            }
            if coercing { Fit::Maybe } else { Fit::No }
        }
        // Strings never become arrays or objects; arrays, objects, ranges
        // and functions never change type.
        _ => Fit::No,
    }
}

/// Whether the checker lets a value of one scalar type stand for another
/// in a call: only text stands for text (a String for a Key and back), for
/// a Regex, which builtins take as a literal pattern, and for a Binary, as
/// its UTF-8 bytes. Nothing becomes a Number, a Boolean or a date:
/// `abs("3")`, `isLeapYear(1)` and `toBase64(2)` fail. Recorded in the
/// matrix areas.
fn statically_coercible(sub: &Type, sup: &Type) -> bool {
    let sub = match sub {
        Type::Literal(value) => kind_of_value(value),
        other => other.clone(),
    };
    match sup {
        Type::String | Type::Key | Type::Regex => matches!(sub, Type::String | Type::Key),
        // Builtins take text as its UTF-8 bytes.
        Type::Binary => matches!(sub, Type::String),
        Type::Number
        | Type::Boolean
        | Type::Date
        | Type::DateTime
        | Type::LocalDateTime
        | Type::Time
        | Type::LocalTime
        | Type::TimeZone
        | Type::Period => false,
        _ => true,
    }
}

/// `T & Bound`, as the signature parser writes `T <: Bound`, also once `T`
/// is substituted.
fn is_bounded(ty: &Type) -> bool {
    matches!(ty, Type::Intersection(_))
}

fn same_scalar(a: &Type, b: &Type) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// Objects fit when every declared field of `sup` fits. A field that `sub`
/// does not declare is missing only when `sub` is exactly known (an
/// object literal); declared object types are open.
fn object_fits(sub: &ObjectType, sup: &ObjectType, pair: &Comparison<'_>) -> Fit {
    let mut fit = Fit::Yes;
    if !sub.closed && sub.fields.is_empty() && !sup.fields.is_empty() {
        return Fit::Maybe;
    }
    let distinct = sup.fields.uniquely_named();
    for (position, expected) in sup.fields.iter().enumerate() {
        let Some(name) = &expected.name else {
            let applies = crate::typecheck::wildcard(sup, expected);
            for field in sub.fields.iter() {
                if field.name.as_deref().is_some_and(|key| !applies(key)) {
                    continue;
                }
                fit = fit.and(fits_within(
                    &field.value,
                    &expected.value,
                    Mode::Exact,
                    Some(pair),
                ));
            }
            if !sub.closed {
                fit = fit.and(Fit::Maybe);
            }
            continue;
        };
        // A repeated key (`{b: 1, b: ""}`) meets the same occurrence.
        let actual = if distinct {
            sub.fields.named(name)
        } else {
            let occurrence = sup.fields[..position]
                .iter()
                .filter(|f| f.name == expected.name)
                .count();
            sub.fields
                .iter()
                .filter(|f| f.name == expected.name)
                .nth(occurrence)
                .or_else(|| sub.fields.named(name))
        };
        match actual {
            Some(field) => {
                fit = fit.and(fits_within(
                    &field.value,
                    &expected.value,
                    Mode::Exact,
                    Some(pair),
                ));
                if field.optional && !expected.optional {
                    fit = fit.and(Fit::Maybe);
                }
            }
            None if expected.optional => {}
            None if sub.closed => return Fit::No,
            None => fit = fit.and(Fit::Maybe),
        }
    }
    if sup.closed
        && !sup.fields.iter().any(|field| field.name.is_none())
        && sub.fields.iter().any(|field| {
            field
                .name
                .as_deref()
                .is_none_or(|name| sup.fields.named(name).is_none())
        })
    {
        return if sub.closed { Fit::No } else { Fit::Maybe };
    }
    fit
}

/// A place where a value of some type breaks a declared type.
#[derive(Clone, Debug, PartialEq)]
pub struct Misfit {
    /// Where, as messages write it: empty, `a`, `[*]`, `[*].a`.
    pub path: String,
    /// The declared type at that place.
    pub expected: Type,
    /// The type found there.
    pub got: Type,
    /// A required field of `expected` that a known object lacks.
    pub missing: Option<Arc<str>>,
}

/// Where values of type `sub` break the declared type `sup`, looking into
/// array items and object fields, as the checker tests a declared `var`
/// or result type. Parts whose type is unknown never break it.
pub fn declared_misfits(sub: &Type, sup: &Type) -> Vec<Misfit> {
    let mut out = Vec::new();
    misfits_at(sub, sup, &mut Vec::new(), &mut out, None);
    out
}

fn misfits_at(
    sub: &Type,
    sup: &Type,
    path: &mut Vec<String>,
    out: &mut Vec<Misfit>,
    parent: Option<&Comparison<'_>>,
) {
    let sub_resolved = sub.resolved();
    let sup_resolved = sup.resolved();
    let Some(pair) = Comparison::enter(&sub_resolved, &sup_resolved, Mode::Exact, parent) else {
        return;
    };
    match (&*sub_resolved, &*sup_resolved) {
        (_, Type::Any | Type::Parameter(_))
        | (Type::Any | Type::Parameter(_) | Type::Nothing, _) => {}
        (Type::Union(members), _) => {
            if pair.depth <= 22
                && let Some(targets) = literal_targets(members, &sup_resolved)
            {
                for member in members {
                    if let Type::Literal(value) = member
                        && !targets.contains(value)
                    {
                        out.push(Misfit {
                            path: path.join("."),
                            expected: sup.clone(),
                            got: member.clone(),
                            missing: None,
                        });
                    }
                }
                return;
            }
            for member in members {
                misfits_at(member, sup, path, out, Some(&pair));
            }
        }
        (_, Type::Union(expected)) => {
            let fits_one = expected.iter().any(|candidate| {
                let mut found = Vec::new();
                misfits_at(sub, candidate, path, &mut found, Some(&pair));
                found.is_empty()
            });
            if !fits_one {
                out.push(Misfit {
                    path: path.join("."),
                    expected: sup.clone(),
                    got: sub.clone(),
                    missing: None,
                });
            }
        }
        (Type::Array(item), Type::Array(expected)) => {
            path.push("[*]".to_owned());
            misfits_at(item, expected, path, out, Some(&pair));
            path.pop();
        }
        (Type::Object(object), Type::Object(expected)) => {
            for field in expected.fields.iter() {
                let Some(name) = &field.name else { continue };
                let found = object.fields.named(name);
                if let Some(found) = found.filter(|found| !found.optional) {
                    path.push(name.to_string());
                    misfits_at(&found.value, &field.value, path, out, Some(&pair));
                    path.pop();
                } else if !field.optional && found.is_none() && object.closed {
                    out.push(Misfit {
                        path: path.join("."),
                        expected: sup.clone(),
                        got: sub.clone(),
                        missing: Some(name.clone()),
                    });
                    break;
                }
            }
        }
        _ => {
            if fits(sub, sup, Mode::Exact) == Fit::No {
                out.push(Misfit {
                    path: path.join("."),
                    expected: sup.clone(),
                    got: sub.clone(),
                    missing: None,
                });
            }
        }
    }
}

/// The members of `sub` that do not fit `sup`.
pub fn misfits(sub: &Type, sup: &Type, mode: Mode) -> Vec<Type> {
    let items = members(sub);
    if let Some(targets) = literal_targets(&items, &sup.resolved()) {
        return items
            .into_iter()
            .filter(|item| matches!(item,Type::Literal(value) if !targets.contains(value)))
            .collect();
    }
    items
        .into_iter()
        .filter(|member| fits(member, sup, mode) == Fit::No)
        .collect()
}

// ---- type variables ----

pub type Bindings = HashMap<Arc<str>, Type>;

/// Binds the type variables of `param` from an argument of type `arg`.
pub fn bind(param: &Type, arg: &Type, bindings: &mut Bindings) {
    bind_within(param, arg, bindings, 0);
}

fn bind_within(param: &Type, arg: &Type, bindings: &mut Bindings, depth: usize) {
    if depth > 16 {
        return;
    }
    match param {
        Type::Parameter(name) => {
            let bound = match bindings.get(name) {
                Some(previous) => union([previous.clone(), arg.clone()]),
                None => arg.clone(),
            };
            bindings.insert(name.clone(), bound);
        }
        Type::Named { target, .. } => bind_within(target, arg, bindings, depth + 1),
        Type::Intersection(params) => {
            for param in params {
                bind_within(param, arg, bindings, depth + 1);
            }
        }
        Type::WithMetadata { ty, .. } => bind_within(ty, arg, bindings, depth + 1),
        Type::Union(params) => {
            // Bind through the members whose kind the argument has, as in
            // `Array<T> | Null`.
            for member in members(arg) {
                let member_kind = kind(&member.resolved());
                let mut matched = false;
                for candidate in params {
                    let candidate_resolved = candidate.resolved();
                    if matches!(&*candidate_resolved, Type::Parameter(_)) {
                        continue;
                    }
                    if member_kind.is_some() && kind(&candidate_resolved) == member_kind {
                        bind_within(candidate, &member, bindings, depth + 1);
                        matched = true;
                    }
                }
                if !matched {
                    for candidate in params {
                        if matches!(candidate, Type::Parameter(_)) && !is_null(&member) {
                            bind_within(candidate, &member, bindings, depth + 1);
                        }
                    }
                }
            }
        }
        _ => {
            for member in members(arg) {
                bind_member(param, &member, bindings, depth);
            }
        }
    }
}

fn bind_member(param: &Type, arg: &Type, bindings: &mut Bindings, depth: usize) {
    let resolved = arg.resolved();
    match (param, &*resolved) {
        (Type::Array(item), Type::Array(arg_item)) => {
            bind_within(item, arg_item, bindings, depth + 1)
        }
        (Type::Array(item), Type::Range) => bind_within(item, &Type::Number, bindings, depth + 1),
        (Type::Array(item), Type::Any) => bind_within(item, &Type::Any, bindings, depth + 1),
        (Type::Type(inner), Type::Type(arg_inner)) => {
            bind_within(inner, arg_inner, bindings, depth + 1)
        }
        (Type::Object(object), Type::Object(arg_object)) => {
            for field in object.fields.iter() {
                match &field.name {
                    None => {
                        let values = union(arg_object.fields.iter().map(|f| f.value.clone()));
                        let values = if arg_object.closed { values } else { Type::Any };
                        bind_within(&field.value, &values, bindings, depth + 1);
                    }
                    Some(name) => {
                        let value = arg_object
                            .fields
                            .named(name)
                            .map(|candidate| candidate.value.clone())
                            .unwrap_or(Type::Any);
                        bind_within(&field.value, &value, bindings, depth + 1);
                    }
                }
            }
        }
        (Type::Object(object), Type::Any) => {
            for field in object.fields.iter() {
                bind_within(&field.value, &Type::Any, bindings, depth + 1);
            }
        }
        (Type::Function(function), Type::Function(arg_function)) => {
            if let (Some(result), Some(arg_result)) = (&function.result, &arg_function.result) {
                bind_within(result, arg_result, bindings, depth + 1);
            }
        }
        _ => {}
    }
}

/// A declaration or an inferred type that doubles at each use must not
/// allocate an exponentially large tree. Charge each substituted argument
/// *before* copying it. References count once without following cycles.
pub(crate) const MAX_TYPE_PARTS: usize = 10_000;

pub(crate) fn within(ty: &Type, budget: &mut usize) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    match ty {
        Type::Object(object) => object
            .fields
            .iter()
            .all(|field| field_within(field, budget)),
        Type::Array(item) | Type::Type(item) => within(item, budget),
        Type::Named { target, .. } => within(target, budget),
        Type::WithMetadata { ty, .. } => within(ty, budget),
        Type::Union(members) | Type::Intersection(members) => {
            members.iter().all(|member| within(member, budget))
        }
        Type::Function(function) => {
            function
                .params
                .iter()
                .all(|param| within(&param.value, budget))
                && function
                    .result
                    .as_deref()
                    .is_none_or(|result| within(result, budget))
        }
        _ => true,
    }
}

fn field_within(field: &FieldType, budget: &mut usize) -> bool {
    within(&field.value, budget)
        && field
            .attributes
            .iter()
            .all(|attribute| field_within(attribute, budget))
}

/// Substitutes type parameters using `bindings`. If the result would exceed
/// the type size limit, inference falls back to [`Type::Any`]. The checker
/// reports an error for declared types that exceed the same limit.
pub fn substitute(ty: &Type, bindings: &Bindings) -> Type {
    let mut result = ty.clone();
    let mut budget = MAX_TYPE_PARTS;
    match replace_params(&mut result, bindings, None, &mut budget) {
        Some(()) => result,
        None => Type::Any,
    }
}

/// A type parameter in scope, with its optional upper bound.
#[derive(Clone)]
pub(crate) struct GenericParam {
    pub name: Arc<str>,
    pub bound: Option<Type>,
}

/// Keys identify declarations across imports and renames. The compiled
/// modules keep every target alive throughout compilation.
pub(crate) type Generics = HashMap<*const Type, Arc<[GenericParam]>>;

/// Recursive aliases form a graph. Allocate one reference per visited
/// declaration before descending, then link it to the specialized type.
/// A recursive edge passes its arguments in order, even when the target
/// uses different parameter names.
struct Expansion<'a> {
    generics: &'a Generics,
    args: Vec<&'a Type>,
    references: HashMap<*const Type, Arc<TypeReference>>,
    targets: Vec<Arc<Type>>,
}

pub(crate) fn substitute_alias(
    ty: &Arc<Type>,
    bindings: &Bindings,
    generics: &Generics,
) -> Option<(Type, Vec<Arc<Type>>)> {
    let identity = Arc::as_ptr(ty);
    let params = generics.get(&identity)?;
    let recursive = Arc::new(TypeReference::new(ty.name()));
    let mut graph = Expansion {
        generics,
        args: params.iter().map(|param| &bindings[&param.name]).collect(),
        references: HashMap::from([(identity, recursive.clone())]),
        targets: Vec::new(),
    };
    let mut instance = (**ty).clone();
    let mut budget = MAX_TYPE_PARTS;
    replace_params(&mut instance, bindings, Some(&mut graph), &mut budget)?;
    // Only a reference copied into the type graph needs an owner.
    drop(graph.references);
    if Arc::strong_count(&recursive) > 1 {
        let target = Arc::new(instance.clone());
        recursive.set(&target);
        graph.targets.push(target);
    }
    Some((instance, graph.targets))
}

fn replace_params(
    ty: &mut Type,
    bindings: &Bindings,
    mut graph: Option<&mut Expansion<'_>>,
    budget: &mut usize,
) -> Option<()> {
    if let Type::Parameter(name) = ty {
        let replacement = bindings.get(name).unwrap_or(&Type::Any);
        if !within(replacement, budget) {
            return None;
        }
        *ty = replacement.clone();
        return Some(());
    }
    *budget = budget.checked_sub(1)?;
    let declared = graph.is_some();
    let mut replace =
        |child: &mut Type| replace_params(child, bindings, graph.as_deref_mut(), budget);
    match ty {
        Type::Array(item)
        | Type::Type(item)
        | Type::Named { target: item, .. }
        | Type::WithMetadata { ty: item, .. } => replace(item)?,
        Type::Union(members) => {
            members.iter_mut().try_for_each(replace)?;
            // A recursive alias can contain a reference that is not linked
            // yet. Resolving it to flatten a union would turn it into Any.
            if !declared {
                *ty = union(std::mem::take(members));
            }
        }
        Type::Intersection(members) => {
            // A bounded parameter is represented as T & Bound. Once the
            // argument is known, use its more precise type for inference.
            let bound = !declared
                && matches!(members.as_slice(),
                    [Type::Parameter(name), _] if bindings.contains_key(name)
                );
            members.iter_mut().try_for_each(replace)?;
            if bound && fits(&members[0], &members[1], Mode::Exact) == Fit::Yes {
                *ty = members.remove(0);
            }
        }
        Type::Object(object) => {
            fn apply(
                field: &mut FieldType,
                replace: &mut impl FnMut(&mut Type) -> Option<()>,
            ) -> Option<()> {
                replace(&mut field.value)?;
                field
                    .attributes
                    .iter_mut()
                    .try_for_each(|attr| apply(attr, replace))
            }
            object
                .fields
                .make_mut()
                .iter_mut()
                .try_for_each(|field| apply(field, &mut replace))?;
        }
        Type::Function(function) => {
            for param in &mut function.params {
                replace(&mut param.value)?;
            }
            if let Some(result) = &mut function.result {
                replace(result)?;
            }
        }
        Type::Reference(reference) => {
            if let Some(graph) = graph
                && let Some(target) = reference.target()
            {
                let identity = Arc::as_ptr(&target);
                if let Some(existing) = graph.references.get(&identity) {
                    *reference = existing.clone();
                } else if let Some(params) = graph.generics.get(&identity) {
                    let linked = Arc::new(TypeReference::new(reference.name.clone()));
                    graph.references.insert(identity, linked.clone());
                    let inner = params
                        .iter()
                        .zip(&graph.args)
                        .map(|(param, arg)| (param.name.clone(), (**arg).clone()))
                        .collect();
                    let mut instance = (*target).clone();
                    crate::stdlib::util::with_stack(|| {
                        replace_params(&mut instance, &inner, Some(graph), budget)
                    })?;
                    let instance = Arc::new(instance);
                    linked.set(&instance);
                    graph.targets.push(instance);
                    *reference = linked;
                }
            }
        }
        _ => {}
    }
    Some(())
}

// ---- messages ----

/// A type as messages write it: `"x"` for a literal,
/// `Array<String>`, `MimeType | Null`.
pub fn display(ty: &Type) -> String {
    display_within(ty, 0)
}

fn display_within(ty: &Type, depth: usize) -> String {
    if depth > 4 {
        return ty.name();
    }
    match ty {
        Type::Literal(value) => crate::stdlib::util::shown(value),
        Type::Array(item) => match &**item {
            Type::Any => "Array".to_owned(),
            item => format!("Array<{}>", display_within(item, depth + 1)),
        },
        Type::Type(inner) => format!("Type<{}>", display_within(inner, depth + 1)),
        // `(value: T) -> Boolean`, as a declared function type is written;
        // unnamed parameters are `$`, `$$`, ...
        Type::Function(function) if !function.params.is_empty() || function.result.is_some() => {
            let params = function
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    format!(
                        "{}: {}",
                        param
                            .name
                            .as_deref()
                            .map_or_else(|| "$".repeat(index + 1), str::to_owned),
                        display_within(&param.value, depth + 1)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let result = function.result.as_deref().map_or_else(
                || "Any".to_owned(),
                |result| display_within(result, depth + 1),
            );
            format!("({params}) -> {result}")
        }
        Type::Union(members) => members
            .iter()
            .map(|member| display_within(member, depth + 1))
            .collect::<Vec<_>>()
            .join(" | "),
        Type::Object(object) if !object.fields.is_empty() && depth < 4 => {
            let fields = object
                .fields
                .iter()
                .map(|field| {
                    format!(
                        "{}{}: {}",
                        // A field of any key: `{K?: V}`.
                        field.name.as_deref().unwrap_or("K"),
                        if field.optional { "?" } else { "" },
                        display_within(&field.value, depth + 1)
                    )
                })
                .collect::<Vec<_>>();
            // Written without inner padding, like objects in Lina output:
            // `{a: Number}`, `{a: Number, b: String}`, `{|a: Number|}`.
            if object.closed {
                format!("{{|{}|}}", fields.join(", "))
            } else {
                format!("{{{}}}", fields.join(", "))
            }
        }
        // A bounded type variable shows as its name: `Array<L>` for
        // `Array<L <: Object>` in a signature.
        Type::Intersection(members)
            if members
                .iter()
                .any(|member| matches!(member, Type::Parameter(_))) =>
        {
            members
                .iter()
                .find_map(|member| match member {
                    Type::Parameter(name) => Some(name.to_string()),
                    _ => None,
                })
                .unwrap_or_default()
        }
        other => other.name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::Number;

    fn literal(text: &str) -> Type {
        Type::Literal(Value::string(text))
    }

    #[test]
    fn union_fits_agrees_with_exhaustive_member_checks() {
        let numbers = (0_i64..24)
            .map(|i| Type::Literal(Value::from(i)))
            .collect::<Vec<_>>();
        let mut reordered = numbers.clone();
        reordered.reverse();
        reordered[4] = Type::Literal(Value::Number(Number::parse("19.00").unwrap()));
        let mut partial = numbers.clone();
        partial[23] = literal("last");
        let mut variants = vec![
            numbers.clone(),
            reordered,
            partial,
            numbers[..11].to_vec(),
            vec![],
        ];
        for extra in [
            Type::Any,
            Type::Nothing,
            Type::Null,
            Type::String,
            Type::Number,
            Type::Named {
                name: "Alias".into(),
                target: Box::new(numbers[23].clone()),
            },
            Type::Parameter("T".into()),
            Type::Intersection(vec![Type::Number, Type::String]),
        ] {
            let mut list = numbers.clone();
            list[23] = extra;
            variants.push(list);
        }
        for left in &variants {
            for right in &variants {
                for mode in [Mode::Coerce, Mode::Argument, Mode::Exact] {
                    let expected = left
                        .iter()
                        .map(|member| {
                            // Only scalar literal pairs take the indexed branch.
                            // Ask the original single-member relation for mixed types.
                            if !matches!(member, Type::Literal(_)) {
                                return fits(member, &Type::Union(right.clone()), mode);
                            }
                            right
                                .iter()
                                .map(|target| fits(member, target, mode))
                                .fold(Fit::No, Fit::or)
                        })
                        .fold(Fit::Yes, Fit::and);
                    let sub = Type::Union(left.clone());
                    let sup = Type::Union(right.clone());
                    assert_eq!(
                        fits(&sub, &sup, mode),
                        expected,
                        "{left:?} vs {right:?} in {mode:?}"
                    );
                    let missed: Vec<_> = left
                        .iter()
                        .filter(|member| fits(member, &sup, mode) == Fit::No)
                        .cloned()
                        .collect();
                    assert_eq!(misfits(&sub, &sup, mode), missed);
                }
            }
        }
    }

    #[test]
    fn equal_reference_names_can_refer_to_incompatible_types() {
        let left = Arc::new(TypeReference::new("T"));
        let right = Arc::new(TypeReference::new("T"));
        let number = Arc::new(Type::Number);
        let string = Arc::new(Type::String);
        left.set(&number);
        right.set(&string);
        assert_eq!(
            fits(&Type::Reference(left), &Type::Reference(right), Mode::Exact),
            Fit::No
        );
    }

    #[test]
    fn null_members_do_not_fit_non_null_types() {
        let nullable = Type::Union(vec![Type::Number, Type::Null]);
        assert_eq!(fits(&nullable, &Type::Number, Mode::Coerce), Fit::No);
        assert_eq!(
            misfits(&nullable, &Type::Number, Mode::Coerce),
            vec![Type::Null]
        );
        assert_eq!(fits(&Type::Any, &Type::Number, Mode::Coerce), Fit::Maybe);
        assert_eq!(fits(&Type::Number, &Type::String, Mode::Coerce), Fit::No);
        assert_eq!(fits(&Type::Number, &Type::String, Mode::Exact), Fit::No);
    }

    #[test]
    fn literals_fit_by_value() {
        // Text never stands for a Number, numeric or not.
        assert_eq!(fits(&literal("12"), &Type::Number, Mode::Coerce), Fit::No);
        assert_eq!(fits(&literal("x"), &Type::Number, Mode::Coerce), Fit::No);
        assert_eq!(fits(&literal("a"), &Type::Regex, Mode::Coerce), Fit::Yes);
        assert_eq!(fits(&literal("a"), &Type::Binary, Mode::Coerce), Fit::Yes);
        assert_eq!(
            fits(
                &literal("a"),
                &Type::Literal(Value::string("b")),
                Mode::Coerce
            ),
            Fit::No
        );
        assert_eq!(
            fits(
                &Type::Literal(Value::Number(Number::from_i64(1))),
                &Type::String,
                Mode::Coerce
            ),
            Fit::No
        );
    }

    #[test]
    fn binds_type_variables() {
        let mut bindings = Bindings::new();
        let param = Type::Array(Box::new(Type::Parameter("T".into())));
        bind(&param, &Type::Array(Box::new(Type::Number)), &mut bindings);
        assert_eq!(
            substitute(
                &Type::Union(vec![Type::Parameter("T".into()), Type::Null]),
                &bindings
            ),
            Type::Union(vec![Type::Number, Type::Null])
        );
    }
}
