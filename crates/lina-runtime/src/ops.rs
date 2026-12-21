//! Operators: arithmetic, comparison and equality, with their
//! overloads (dates plus periods, array and object subtraction).
//!
//! Each arithmetic operator has a list of overloads, and its operands must
//! fit one of them as they are: nothing is converted, so `"1" + 1` fails
//! and `"1" as Number + 1` is `2`. The error for a String that spells a
//! number, a Boolean or a date shows the `as` that converts it.

use std::cmp::Ordering;

use lina_tree::BinaryOp;
use lina_value::{Key, Kind, Number, Object, TimeZone, Type, Value};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::message::described;

pub(crate) fn binary(
    interp: &mut Interp<'_>,
    op: BinaryOp,
    left: &Value,
    right: &Value,
) -> Result<Value> {
    // `range + item` and `range - item` build the range within the run's
    // limits.
    if matches!(op, BinaryOp::Add | BinaryOp::Sub)
        && let Value::Range(_) = left.plain()
        && let Some(items) = interp.items(left)?
    {
        return evaluate(op, &Value::Array(items), right);
    }
    evaluate(op, left, right)
}

/// A binary operator on two values. Needs no run state, so the compiler
/// folds constant operands with it.
pub(crate) fn evaluate(op: BinaryOp, left: &Value, right: &Value) -> Result<Value> {
    match op {
        BinaryOp::Add => dispatch(op, ADD, left, right, add_exact),
        BinaryOp::Sub => dispatch(op, SUB, left, right, subtract_exact),
        BinaryOp::Mul => dispatch(op, MUL, left, right, |a, b| match (a.plain(), b.plain()) {
            (Value::Period(period), Value::Number(factor))
            | (Value::Number(factor), Value::Period(period)) => {
                Some(coerce::scale_period(*period, factor))
            }
            _ => number_pair(a, b).map(|(a, b)| Ok(Value::Number(a.mul(b)?))),
        }),
        BinaryOp::Div => dispatch(op, NUMERIC, left, right, |a, b| {
            number_pair(a, b).map(|(a, b)| Ok(Value::Number(a.div(b)?)))
        }),
        BinaryOp::Eq => Ok(Value::Bool(equals(left, right))),
        BinaryOp::NotEq => Ok(Value::Bool(!equals(left, right))),
        BinaryOp::Similar => Ok(Value::Bool(similar(left, right))),
        BinaryOp::Lt | BinaryOp::LtEq | BinaryOp::Gt | BinaryOp::GtEq => {
            let ordering = compare(left, right)?;
            Ok(Value::Bool(match op {
                BinaryOp::Lt => ordering == Ordering::Less,
                BinaryOp::LtEq => ordering != Ordering::Greater,
                BinaryOp::Gt => ordering == Ordering::Greater,
                _ => ordering != Ordering::Less,
            }))
        }
        BinaryOp::And | BinaryOp::Or | BinaryOp::Default => Err(RuntimeError::internal(
            "logical operators are evaluated lazily",
        )),
    }
}

/// Unary `-`: numbers and periods (`-|P1D|` is `|P-1D|`). Text is not
/// read as a number: `-"3"` fails, `-("3" as Number)` is `-3`.
pub(crate) fn negate(value: &Value) -> Result<Value> {
    match value.plain() {
        Value::Number(number) => Ok(Value::Number(number.neg())),
        Value::Period(period) => Ok(Value::Period(coerce::negate_period(*period))),
        _ => {
            let error = crate::stdlib::util::no_overload("-", std::slice::from_ref(value));
            Err(
                match crate::stdlib::util::as_type_help(value, &Type::Number) {
                    Some(help) => error.with_help(help),
                    None => error,
                },
            )
        }
    }
}

/// A parameter type of an operator overload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Param {
    Any,
    Array,
    Number,
    String,
    Key,
    Object,
    Period,
    Date,
    DateTime,
    LocalDateTime,
    LocalTime,
    Time,
}

impl Param {
    fn name(self) -> &'static str {
        match self {
            Param::Any => "Any",
            Param::Array => "Array",
            Param::Number => "Number",
            Param::String => "String",
            Param::Key => "Name",
            Param::Object => "Object",
            Param::Period => "Period",
            Param::Date => "Date",
            Param::DateTime => "DateTime",
            Param::LocalDateTime => "LocalDateTime",
            Param::LocalTime => "LocalTime",
            Param::Time => "Time",
        }
    }
}

use Param as P;

const ADD: &[(Param, Param)] = &[
    (P::Array, P::Any),
    (P::Date, P::Period),
    (P::DateTime, P::Period),
    (P::LocalDateTime, P::Period),
    (P::LocalTime, P::Period),
    (P::Number, P::Number),
    (P::Period, P::DateTime),
    (P::Period, P::LocalDateTime),
    (P::Period, P::Time),
    (P::Period, P::Date),
    (P::Period, P::LocalTime),
    (P::Period, P::Period),
    (P::Time, P::Period),
];

const SUB: &[(Param, Param)] = &[
    (P::Array, P::Any),
    (P::Date, P::Period),
    (P::Date, P::Date),
    (P::DateTime, P::DateTime),
    (P::DateTime, P::Period),
    (P::LocalDateTime, P::LocalDateTime),
    (P::LocalDateTime, P::Period),
    (P::LocalTime, P::Period),
    (P::LocalTime, P::LocalTime),
    (P::Number, P::Number),
    (P::Object, P::Key),
    (P::Object, P::String),
    (P::Period, P::DateTime),
    (P::Period, P::LocalDateTime),
    (P::Period, P::Time),
    (P::Period, P::Date),
    (P::Period, P::LocalTime),
    (P::Period, P::Period),
    (P::Time, P::Time),
    (P::Time, P::Period),
];

const NUMERIC: &[(Param, Param)] = &[(P::Number, P::Number)];

const MUL: &[(Param, Param)] = &[
    (P::Number, P::Number),
    (P::Period, P::Number),
    (P::Number, P::Period),
];

type Exact = fn(&Value, &Value) -> Option<Result<Value>>;

fn dispatch(
    op: BinaryOp,
    overloads: &[(Param, Param)],
    left: &Value,
    right: &Value,
    exact: Exact,
) -> Result<Value> {
    if let Some(result) = exact(left, right) {
        return result;
    }
    Err(no_combination(op.symbol(), overloads, left, right))
}

/// The message for operands no overload accepts.
fn no_combination(
    symbol: &str,
    overloads: &[(Param, Param)],
    left: &Value,
    right: &Value,
) -> RuntimeError {
    let takes: Vec<String> = overloads
        .iter()
        .map(|(a, b)| format!("({}, {})", a.name(), b.name()))
        .collect();
    let error = crate::stdlib::util::no_overload_expecting(
        symbol,
        &[describe_argument(left), describe_argument(right)],
        Some(&takes.join("\n")),
    );
    match conversion_help(left, right) {
        Some(help) => error.with_help(help),
        None => error,
    }
}

/// The help for an operand that is a String spelling the value the
/// operator needs: `"3" + 1` shows `"3" as Number`, `"2024-01-01" + |P1D|`
/// shows `"2024-01-01" as Date`.
fn conversion_help(left: &Value, right: &Value) -> Option<String> {
    let help = |text: &Value, other: &Value| match other.plain() {
        Value::Number(_) => crate::stdlib::util::as_type_help(text, &Type::Number),
        Value::Bool(_) => crate::stdlib::util::as_type_help(text, &Type::Boolean),
        Value::String(_) | Value::Key(_) => None,
        _ => crate::stdlib::util::as_spelled_type_help(text),
    };
    match (left.plain(), right.plain()) {
        (Value::String(_), Value::String(_)) => crate::stdlib::util::as_spelled_type_help(left)
            .or_else(|| crate::stdlib::util::as_spelled_type_help(right)),
        (Value::String(_), _) => help(left, right),
        (_, Value::String(_)) => help(right, left),
        _ => None,
    }
}

fn describe_argument(value: &Value) -> String {
    crate::stdlib::util::argument_text(value)
}

fn number_pair<'v>(a: &'v Value, b: &'v Value) -> Option<(&'v Number, &'v Number)> {
    match (a.plain(), b.plain()) {
        (Value::Number(a), Value::Number(b)) => Some((a, b)),
        _ => None,
    }
}

fn add_exact(left: &Value, right: &Value) -> Option<Result<Value>> {
    Some(match (left.plain(), right.plain()) {
        (Value::Number(a), Value::Number(b)) => a.add(b).map(Value::Number).map_err(Into::into),
        // The appended value keeps its metadata.
        (Value::Array(items), _) => {
            let mut items = items.to_vec();
            items.push(right.clone());
            Ok(Value::array(items))
        }
        (temporal, Value::Period(period)) | (Value::Period(period), temporal)
            if coerce::is_temporal(temporal) =>
        {
            coerce::add_period(temporal, *period, false)
        }
        (Value::Period(a), Value::Period(b)) => coerce::sum_periods(*a, *b, false),
        _ => return None,
    })
}

fn subtract_exact(left: &Value, right: &Value) -> Option<Result<Value>> {
    Some(match (left.plain(), right.plain()) {
        (Value::Number(a), Value::Number(b)) => a.sub(b).map(Value::Number).map_err(Into::into),
        (Value::Array(items), item) => {
            let kept: Vec<Value> = items
                .iter()
                .filter(|existing| !equals(existing, item))
                .cloned()
                .collect();
            Ok(Value::array(kept))
        }
        (temporal, Value::Period(period)) | (Value::Period(period), temporal)
            if coerce::is_temporal(temporal) =>
        {
            coerce::add_period(temporal, *period, true)
        }
        (Value::Period(a), Value::Period(b)) => coerce::sum_periods(*a, *b, true),
        (a, b) if coerce::is_temporal(a) && a.kind() == b.kind() => coerce::between(a, b),
        (Value::Object(object), Value::String(name)) => Ok(without_key(object, name)),
        (Value::Object(object), Value::Key(key)) => Ok(without_key(object, &key.name)),
        _ => return None,
    })
}

fn without_key(object: &Object, name: &str) -> Value {
    Value::Object(
        object
            .iter()
            .filter(|(key, _)| *key.name != *name)
            .cloned()
            .collect(),
    )
}

/// `==`: same type and value. Numbers compare by value (`1 == 1.0`); a
/// plain Key equals a String of its name (`keysOf({a: 1})[0] == "a"`).
/// A Key with a namespace or attributes never equals text; a Range never equals an Array; object keys compare with
/// their namespaces and attributes, in order. Values of any depth compare
/// without recursion; at the run's deadline the walk stops
/// ([`lina_value::WalkBudget`]).
pub(crate) fn equals(left: &Value, right: &Value) -> bool {
    let mut pending: Vec<Pairs<'_>> = Vec::new();
    let mut pair = Some((left, right));
    let mut budget = lina_value::WalkBudget::new();
    loop {
        if let Some((left, right)) = pair.take() {
            if budget.stops() {
                return false;
            }
            match equals_shallow(left, right) {
                Shallow::Done(false) => return false,
                Shallow::Done(true) => {}
                Shallow::Children(pairs) => pending.push(pairs),
            }
        }
        let Some(pairs) = pending.last_mut() else {
            return true;
        };
        // Both sides have the same length.
        match pairs {
            Pairs::Items(a, b) => match (a.next(), b.next()) {
                (Some(a), Some(b)) => pair = Some((a, b)),
                _ => {
                    pending.pop();
                }
            },
            Pairs::Entries(a, b) => match (a.next(), b.next()) {
                (Some((ka, va)), Some((kb, vb))) => {
                    if !key_names_equal(ka, kb) {
                        return false;
                    }
                    pair = Some((va, vb));
                    if let (Some(a), Some(b)) = (ka.attributes(), kb.attributes()) {
                        pending.push(Pairs::Attributes(a.entries().iter(), b.entries().iter()));
                    }
                }
                _ => {
                    pending.pop();
                }
            },
            Pairs::Attributes(a, b) => match (a.next(), b.next()) {
                (Some((na, va)), Some((nb, vb))) => {
                    if na.name != nb.name
                        || na.namespace.as_ref().map(|ns| &ns.uri)
                            != nb.namespace.as_ref().map(|ns| &ns.uri)
                    {
                        return false;
                    }
                    pair = Some((va, vb));
                }
                _ => {
                    pending.pop();
                }
            },
        }
    }
}

/// The children of two values `equals` and `similar` compare pair by pair.
enum Pairs<'a> {
    Items(std::slice::Iter<'a, Value>, std::slice::Iter<'a, Value>),
    Entries(
        std::slice::Iter<'a, (Key, Value)>,
        std::slice::Iter<'a, (Key, Value)>,
    ),
    Attributes(
        std::slice::Iter<'a, (lina_value::QName, Value)>,
        std::slice::Iter<'a, (lina_value::QName, Value)>,
    ),
}

/// Two values compared one level deep: the outcome, or the children that
/// decide it.
enum Shallow<'a> {
    Done(bool),
    Children(Pairs<'a>),
}

fn equals_shallow<'a>(left: &'a Value, right: &'a Value) -> Shallow<'a> {
    match (left.plain(), right.plain()) {
        (Value::Key(key), Value::String(text)) | (Value::String(text), Value::Key(key)) => {
            // Otherwise two different qualified keys would both be
            // equal to the same String, breaking transitivity in sets.
            Shallow::Done(
                *key.name == **text
                    && key.namespace_uri().is_empty()
                    && key
                        .attributes()
                        .is_none_or(|attributes| attributes.is_empty()),
            )
        }
        (Value::Key(a), Value::Key(b)) => {
            if !key_names_equal(a, b) {
                return Shallow::Done(false);
            }
            match (a.attributes(), b.attributes()) {
                (Some(a), Some(b)) => {
                    Shallow::Children(Pairs::Attributes(a.entries().iter(), b.entries().iter()))
                }
                _ => Shallow::Done(true),
            }
        }
        // A regex equals only itself: `/a+/ == /a+/` is false.
        (Value::Regex(a), Value::Regex(b)) => Shallow::Done(std::sync::Arc::ptr_eq(a, b)),
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                Shallow::Done(false)
            } else if std::sync::Arc::ptr_eq(a, b) {
                Shallow::Done(true)
            } else {
                Shallow::Children(Pairs::Items(a.iter(), b.iter()))
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            if a.len() != b.len() {
                Shallow::Done(false)
            } else if a.ptr_eq(b) {
                Shallow::Done(true)
            } else {
                Shallow::Children(Pairs::Entries(a.entries().iter(), b.entries().iter()))
            }
        }
        (a, b) => Shallow::Done(a.op_equals(b)),
    }
}

/// A value that compares with `==` ([`equals`]) and includes XML
/// qualifiers when hashing, so that a hash set keeps exactly the items `==`
/// tells apart: `distinct`, `distinctBy` and the joins use it. Values that
/// `==` calls equal hash alike (a Key like a String of its name, a number
/// by value, a DateTime by instant).
pub(crate) struct Equal(pub Value);

impl PartialEq for Equal {
    fn eq(&self, other: &Equal) -> bool {
        equals(&self.0, &other.0)
    }
}

impl Eq for Equal {}

impl std::hash::Hash for Equal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state);
        // Structural hashing ignores XML attributes. Runtime equality includes
        // them, but plain keys must still hash exactly like strings.
        fn hash_qualifiers<H: std::hash::Hasher>(key: &Key, state: &mut H) {
            if !key.namespace_uri().is_empty() {
                key.namespace_uri().hash(state);
            }
            if let Some(attrs) = key.attributes() {
                for (name, value) in attrs.entries() {
                    name.name.hash(state);
                    name.namespace.as_ref().map(|ns| &ns.uri).hash(state);
                    value.hash(state);
                }
            }
        }
        match self.0.plain() {
            Value::Key(key) => hash_qualifiers(key, state),
            Value::Object(object) => {
                for (key, _) in object.iter() {
                    hash_qualifiers(key, state);
                }
            }
            _ => {}
        }
    }
}

/// Two keys with their attributes, as `==` compares keys.
pub(crate) fn keys_equal(a: &Key, b: &Key) -> bool {
    let entries = |key: &Key| Object::from_entries(vec![(key.clone(), Value::Null)]);
    key_names_equal(a, b)
        && (a.attributes().is_none_or(|attrs| attrs.is_empty())
            || equals(&Value::Object(entries(a)), &Value::Object(entries(b))))
}

/// The names of two keys, and the names of their attributes, are equal:
/// what remains is to compare the attribute values.
fn key_names_equal(a: &Key, b: &Key) -> bool {
    let attributes = |key: &Key| key.attributes().map_or(0, |attributes| attributes.len());
    a.same_name(b) && attributes(a) == attributes(b)
}

/// `~=`: equal, or equal once a String operand is coerced to the other
/// operand's type (`"1.0" ~= 1`); arrays and objects compare item by item,
/// object keys as `==` compares them (name, namespace and attributes).
pub(crate) fn similar(left: &Value, right: &Value) -> bool {
    let mut pending: Vec<Pairs<'_>> = Vec::new();
    let mut pair = Some((left, right));
    let mut budget = lina_value::WalkBudget::new();
    loop {
        if let Some((left, right)) = pair.take() {
            if budget.stops() {
                return false;
            }
            match similar_shallow(left, right) {
                Shallow::Done(false) => return false,
                Shallow::Done(true) => {}
                Shallow::Children(pairs) => pending.push(pairs),
            }
        }
        let Some(pairs) = pending.last_mut() else {
            return true;
        };
        // Both sides have the same length.
        match pairs {
            Pairs::Items(a, b) => match (a.next(), b.next()) {
                (Some(a), Some(b)) => pair = Some((a, b)),
                _ => {
                    pending.pop();
                }
            },
            Pairs::Entries(a, b) => match (a.next(), b.next()) {
                (Some((ka, va)), Some((kb, vb))) => {
                    if !keys_equal(ka, kb) {
                        return false;
                    }
                    pair = Some((va, vb));
                }
                _ => {
                    pending.pop();
                }
            },
            Pairs::Attributes(..) => {
                pending.pop();
            }
        }
    }
}

/// `~=` one level deep: arrays and objects compare item by item (equal
/// ones are similar item by item too), other values directly.
fn similar_shallow<'a>(left: &'a Value, right: &'a Value) -> Shallow<'a> {
    match (left.plain(), right.plain()) {
        (Value::Array(a), Value::Array(b)) => {
            return if a.len() != b.len() {
                Shallow::Done(false)
            } else {
                Shallow::Children(Pairs::Items(a.iter(), b.iter()))
            };
        }
        (Value::Object(a), Value::Object(b)) => {
            return if a.len() != b.len() {
                Shallow::Done(false)
            } else {
                Shallow::Children(Pairs::Entries(a.entries().iter(), b.entries().iter()))
            };
        }
        _ => {}
    }
    if equals(left, right) {
        return Shallow::Done(true);
    }
    Shallow::Done(match (left.plain(), right.plain()) {
        (Value::Key(key), Value::String(text)) | (Value::String(text), Value::Key(key)) => {
            *key.name == **text
        }
        // Dates and times compare once one is coerced to the other's type
        // (`|2024-02-29| ~= |2024-02-29T10:20:30Z|`).
        (a, b) if coerce::is_temporal(a) && coerce::is_temporal(b) => {
            let as_type = |value: &Value, like: &Value| {
                let target = match like.kind() {
                    Kind::Date => Type::Date,
                    Kind::DateTime => Type::DateTime,
                    Kind::LocalDateTime => Type::LocalDateTime,
                    Kind::LocalTime => Type::LocalTime,
                    Kind::Time => Type::Time,
                    _ => return None,
                };
                coerce::convert(value, &target).ok()
            };
            as_type(b, a).is_some_and(|b| equals(a, &b))
                || as_type(a, b).is_some_and(|a| equals(&a, b))
        }
        (Value::String(_), Value::Null) | (Value::Null, Value::String(_)) => false,
        (text @ Value::String(_), other) | (other, text @ Value::String(_)) => {
            match coerce_like(text, other) {
                Some(coerced) => equals(&coerced, other),
                None => {
                    coerce::to_string(other, None).is_ok_and(|other| text.as_str() == Some(&other))
                }
            }
        }
        _ => false,
    })
}

/// `text` converted to the type of `like`, as `as` would, for `~=`.
fn coerce_like(text: &Value, like: &Value) -> Option<Value> {
    let target = match like.plain() {
        Value::Number(_) => Type::Number,
        Value::Period(_) => Type::Period,
        Value::Date(_) => Type::Date,
        Value::DateTime(_) => Type::DateTime,
        Value::LocalDateTime(_) => Type::LocalDateTime,
        Value::LocalTime(_) => Type::LocalTime,
        Value::Time(_) => Type::Time,
        Value::Bool(_) => Type::Boolean,
        _ => return None,
    };
    coerce::convert(text, &target).ok()
}

/// Ordering for `<`, `>` and friends, and for `max` and `min`. Values of
/// one kind compare when the kind is ordered (numbers, text, Booleans,
/// dates and times, zones); Dates, LocalDateTimes and DateTimes compare
/// with each other (local values as UTC), and so do Times and LocalTimes;
/// a Key compares as its name. Any other pair of types is an error, so
/// `"10" > 9` fails, as `"10" == 9` is false: write `"10" as Number > 9`.
pub(crate) fn compare(left: &Value, right: &Value) -> Result<Ordering> {
    let (a, b) = (left.plain(), right.plain());
    if let (Value::Function(_), Value::Function(_)) = (a, b) {
        return Err(RuntimeError::type_error("cannot compare two functions"));
    }
    // Zones compare by their offsets.
    if let (Value::TimeZone(x), Value::TimeZone(y)) = (a, b) {
        if x == y {
            return Ok(Ordering::Equal);
        }
        if let (Ok(x), Ok(y)) = (x.to_fixed_offset(), y.to_fixed_offset()) {
            return Ok(x.seconds().cmp(&y.seconds()));
        }
    }
    if a.kind() == b.kind() {
        if matches!(
            a.kind(),
            Kind::Null | Kind::Array | Kind::Object | Kind::Period
        ) {
            return Err(unordered(left, right, a.type_name()));
        }
        return a
            .op_compare(b)
            .ok_or_else(|| unordered(left, right, a.type_name()));
    }
    if let (Some(x), Some(y)) = (instant(a), instant(b)) {
        return Ok(x.cmp(&y));
    }
    if let (Some(x), Some(y)) = (time_of_day(a), time_of_day(b)) {
        return Ok(x.cmp(&y));
    }
    match (a, b) {
        (Value::Key(key), Value::String(text)) => {
            return Ok((*key.name).cmp(&**text));
        }
        (Value::String(text), Value::Key(key)) => {
            return Ok((**text).cmp(&*key.name));
        }
        _ => {}
    }
    // Null has no type to differ in: "cannot compare null with Number `1`".
    let why = if a.is_null() || b.is_null() {
        ""
    } else {
        ": they have different types"
    };
    let error = RuntimeError::type_error(format!(
        "cannot compare {} with {}{why}",
        described(left),
        described(right)
    ))
    .with_kind_label(crate::error::kind::TYPE_MISMATCH);
    Err(match conversion_help(left, right) {
        Some(help) => error.with_help(help),
        None => error,
    })
}

/// The error for values of a type that has no order.
fn unordered(left: &Value, right: &Value, type_name: &str) -> RuntimeError {
    RuntimeError::type_error(format!(
        "cannot compare {} with {}: {}",
        described(left),
        described(right),
        no_order(type_name)
    ))
}

/// Why values of a type cannot be compared: "null has no order".
pub(crate) fn no_order(type_name: &str) -> String {
    if type_name == "Null" {
        "null has no order".to_owned()
    } else {
        format!("{type_name} values have no order")
    }
}

/// Checks that a value, compared with no other, has an order, so that one
/// item fails as two do: `max([null])` fails as `max([null, null])` does.
/// `verb` names the operation: "compare", "order by".
pub(crate) fn check_ordered(value: &Value, verb: &str) -> Result<()> {
    compare(value, value).map(|_| ()).map_err(|_| {
        RuntimeError::type_error(format!(
            "cannot {verb} {}: {}",
            described(value),
            no_order(value.type_name())
        ))
    })
}

/// A Date, LocalDateTime or DateTime as the date and time it is in UTC,
/// local values as UTC. Every Date has one, also `|9999-12-31|`, which
/// is past the last instant a DateTime can hold.
fn instant(value: &Value) -> Option<jiff::civil::DateTime> {
    Some(match value {
        Value::DateTime(zoned) => zoned.timestamp().to_zoned(TimeZone::UTC).datetime(),
        Value::Date(date) => date.to_datetime(jiff::civil::Time::midnight()),
        Value::LocalDateTime(datetime) => *datetime,
        _ => return None,
    })
}

/// A Time or LocalTime as nanoseconds since midnight UTC.
fn time_of_day(value: &Value) -> Option<i128> {
    match value {
        Value::Time(time) => Some(time.utc_nanos()),
        Value::LocalTime(time) => Some(
            time.duration_since(jiff::civil::Time::midnight())
                .as_nanos(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashing_xml_keys_agrees_with_runtime_equality() {
        use lina_value::{Attributes, Namespace, QName};
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        use std::sync::Arc;
        let hash = |value: &Value| {
            let mut hasher = DefaultHasher::new();
            Equal(value.clone()).hash(&mut hasher);
            hasher.finish()
        };
        let key = |prefix: &str, id: &str| {
            let ns = Arc::new(Namespace::new(prefix, "urn:test"));
            Key::new("item")
                .with_namespace(Some(ns.clone()))
                .with_attributes(Attributes::from_entries(vec![(
                    QName::namespaced("id", ns),
                    Value::string(id),
                )]))
        };
        let a = key("one", "1");
        let b = key("two", "1");
        let c = key("two", "2");
        for wrap in [
            |k| Value::Key(Arc::new(k)),
            |k| Value::Object(Object::from_entries(vec![(k, Value::Null)])),
        ] {
            let (a, b, c) = (wrap(a.clone()), wrap(b.clone()), wrap(c.clone()));
            assert!(equals(&a, &b));
            assert_eq!(hash(&a), hash(&b));
            assert!(!equals(&a, &c));
            assert_ne!(hash(&a), hash(&c));
        }
        let plain = Value::Key(Arc::new(Key::new("x").with_attributes(Attributes::new())));
        assert_eq!(hash(&plain), hash(&Value::string("x")));
    }

    #[test]
    fn keys_equal_strings_of_their_name() {
        let key = Value::Key(std::sync::Arc::new(Key::new("a")));
        assert!(equals(&key, &Value::string("a")));
        assert!(equals(&Value::string("a"), &key));
        assert!(!equals(&key, &Value::string("b")));
        assert!(equals(
            &key,
            &Value::Key(std::sync::Arc::new(Key::new("a")))
        ));
    }

    #[test]
    fn similar_objects_compare_keys_as_equality_does() {
        let object = |entries: Vec<(Key, Value)>| Value::object(Object::from_entries(entries));
        let numbers = object(vec![(Key::new("a"), Value::from(1i64))]);
        let text = object(vec![(Key::new("a"), Value::string("1"))]);
        assert!(similar(&numbers, &text));
        let namespaced = Key::new("a").with_namespace(Some(std::sync::Arc::new(
            lina_value::Namespace::new("n", "urn:n"),
        )));
        let other = object(vec![(namespaced, Value::string("1"))]);
        assert!(!similar(&numbers, &other));
        assert!(!similar(&other, &numbers));
    }

    #[test]
    fn ranges_and_arrays_are_never_equal() {
        let range = Value::Range(lina_value::Range { start: 1, end: 2 });
        let array = Value::array(vec![Value::from(1i64), Value::from(2i64)]);
        assert!(!equals(&range, &array));
        assert!(equals(&array, &array.clone()));
    }
}
