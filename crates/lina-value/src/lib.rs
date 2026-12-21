//! Runtime values for Lina.
//!
//! Values are immutable and cheap to clone: strings, arrays, objects and
//! binaries are reference counted, so reading a variable never copies data.
//! Every type here is `Send + Sync`, so a host can share values and compiled
//! programs across threads.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod clock;
mod number;
mod object;
pub mod pattern;
pub mod temporal;
mod types;
mod walk;

use std::any::Any;
use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

pub use number::{ArithmeticError, DIVISION_PRECISION, MAX_DIGITS, Number};
pub use object::{Attributes, Interner, Key, KeyData, Namespace, Object, ObjectBuilder, QName};
pub use pattern::{Captures, MatchLimit, Pattern, PatternError};
pub use temporal::{Date, LocalDateTime, LocalTime, Offset, OffsetTime, Period, TimeZone, Zoned};
pub use types::{
    FieldType, Fields, FunctionType, ObjectType, ParamType, ResolvedType, Type, TypeReference,
};
pub use walk::{Cancellation, DropScope, WalkBudget, drop_later, stopping, take_stopped_walk};

pub use bigdecimal::{BigDecimal, RoundingMode};

/// A field borrowed from one input record. A projected array can only
/// be observed through its length. The reader owns all borrowed text.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum FieldRef<'a> {
    Null,
    Bool(bool),
    Text(&'a str),
    Decimal { unscaled: i64, scale: u8 },
    Count(usize),
}

impl FieldRef<'_> {
    pub fn to_value(self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(b),
            Self::Text(text) => Value::from(text),
            Self::Decimal { unscaled, scale } => {
                Value::Number(Number::from_scaled_i64(unscaled, scale))
            }
            Self::Count(n) => Value::from(n),
        }
    }

    pub fn object(fields: &[(&Key, FieldRef<'_>)]) -> Value {
        Value::Object(Object::from_exact(
            fields
                .iter()
                .map(|(key, value)| ((*key).clone(), value.to_value())),
        ))
    }
}

/// Shared, immutable string.
pub type Str = Arc<str>;

/// `null`, for a reference that must outlive a temporary: `&lina_value::NULL`
/// is no constant, as values have a destructor.
pub static NULL: Value = Value::Null;

#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Number),
    String(Str),
    /// The items in one allocation.
    Array(Arc<[Value]>),
    Object(Object),
    Date(Date),
    /// A time of day with an offset.
    Time(OffsetTime),
    LocalTime(LocalTime),
    /// A date-time with an offset or a named zone.
    DateTime(Arc<Zoned>),
    LocalDateTime(LocalDateTime),
    TimeZone(TimeZone),
    Period(Period),
    Binary(Arc<[u8]>),
    Regex(Arc<RegexValue>),
    /// An inclusive integer range, such as `1 to 5` or `5 to 1`.
    Range(Range),
    Key(Arc<Key>),
    Namespace(Arc<Namespace>),
    /// A URI, as `"urn:x" as Uri` gives: text of its own type, which `is
    /// String` rejects but string functions accept.
    Uri(Str),
    Type(Arc<Type>),
    Function(Function),
    /// A value with metadata attached (`value <~ { class: "…" }`).
    Annotated(Arc<Annotated>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotated {
    pub value: Value,
    pub metadata: Object,
    /// The attributes of the key a value was selected by. They
    /// travel with the value: `(x.a.*item map $.@id)` reads them, and
    /// `{b: x.a.item}` gives `b` the same attributes.
    pub attributes: Option<Arc<Attributes>>,
    /// The namespace of the key a value was selected by. It travels with
    /// the value as the attributes do: `x.a.*item map $.#` reads it.
    pub namespace: Option<Arc<Namespace>>,
    /// The bytes an input was read from. The `.^` selector lists them first,
    /// as `raw`, but writers do not print them with the metadata.
    pub raw: Option<Arc<[u8]>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub start: i64,
    pub end: i64,
}

impl Range {
    /// How many integers the range holds, the same on every target. The
    /// range of every `i64`, one more than a `u64` counts, is `u64::MAX`.
    pub fn count(&self) -> u64 {
        self.start.abs_diff(self.end).saturating_add(1)
    }

    /// [`Range::count`] as a `usize`, at most `usize::MAX`: on a 32-bit
    /// target a range can hold more integers than a list can.
    pub fn len(&self) -> usize {
        usize::try_from(self.count()).unwrap_or(usize::MAX)
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// The sum of the same integers as ItemsIter yields. The last item
    /// can precede end on targets where the full count exceeds usize.
    /// Even the sum of all positive i64s fits in i128.
    pub fn sum(&self) -> Number {
        let n = self.len() as i128;
        let first = i128::from(self.start);
        let last = if self.start <= self.end {
            first + (n - 1)
        } else {
            first - (n - 1)
        };
        let sum = (first + last) * n / 2;
        match i64::try_from(sum) {
            Ok(value) => Number::from_i64(value),
            Err(_) => Number::from_bigint(sum.into()),
        }
    }

    pub fn get(&self, index: usize) -> Option<i64> {
        self.at(i128::try_from(index).ok()?)
    }

    /// The integer at `index`, counting from the end when it is negative
    /// (`-1` is the last), computed exactly whatever the target's `usize`.
    pub fn at(&self, index: i128) -> Option<i64> {
        let count = i128::from(self.count());
        let index = if index < 0 { count + index } else { index };
        if !(0..count).contains(&index) {
            return None;
        }
        let start = i128::from(self.start);
        let value = if self.start <= self.end {
            start + index
        } else {
            start - index
        };
        i64::try_from(value).ok()
    }

    /// The position of a number, including in a descending range.
    /// No item needs to be built, even for ranges larger than usize.
    pub fn position(&self, value: &Value) -> Option<u64> {
        let n = value.as_number()?.to_i64()?;
        (self.start.min(self.end)..=self.start.max(self.end))
            .contains(&n)
            .then(|| self.start.abs_diff(n))
    }

    pub fn iter(&self) -> impl Iterator<Item = i64> + '_ {
        (0..self.len()).filter_map(|index| self.get(index))
    }
}

/// The items of an array or a range, without materializing the range.
#[derive(Clone, Copy, Debug)]
pub enum Items<'a> {
    Array(&'a [Value]),
    Range(Range),
}

impl<'a> Items<'a> {
    pub fn len(&self) -> usize {
        match self {
            Items::Array(items) => items.len(),
            Items::Range(range) => range.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<Value> {
        match self {
            Items::Array(items) => items.get(index).cloned(),
            Items::Range(range) => range.get(index).map(range_item),
        }
    }

    pub fn iter(&self) -> ItemsIter<'a> {
        match *self {
            Items::Array(items) => ItemsIter::Array(items.iter()),
            Items::Range(range) => ItemsIter::Range {
                range,
                front: 0,
                back: range.len(),
            },
        }
    }
}

impl<'a> IntoIterator for Items<'a> {
    type Item = Value;
    type IntoIter = ItemsIter<'a>;

    fn into_iter(self) -> ItemsIter<'a> {
        self.iter()
    }
}

fn range_item(value: i64) -> Value {
    Value::Number(Number::from_i64(value))
}

/// Iterates [`Items`], producing owned values.
#[derive(Clone, Debug)]
pub enum ItemsIter<'a> {
    Array(std::slice::Iter<'a, Value>),
    Range {
        range: Range,
        front: usize,
        back: usize,
    },
}

impl Iterator for ItemsIter<'_> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        match self {
            ItemsIter::Array(iter) => iter.next().cloned(),
            ItemsIter::Range { range, front, back } => {
                if front >= back {
                    return None;
                }
                let value = range.get(*front)?;
                *front += 1;
                Some(range_item(value))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = match self {
            ItemsIter::Array(iter) => iter.len(),
            ItemsIter::Range { front, back, .. } => back.saturating_sub(*front),
        };
        (len, Some(len))
    }
}

impl DoubleEndedIterator for ItemsIter<'_> {
    fn next_back(&mut self) -> Option<Value> {
        match self {
            ItemsIter::Array(iter) => iter.next_back().cloned(),
            ItemsIter::Range { range, front, back } => {
                if front >= back {
                    return None;
                }
                *back -= 1;
                range.get(*back).map(range_item)
            }
        }
    }
}

impl ExactSizeIterator for ItemsIter<'_> {}

pub struct RegexValue {
    pub source: Str,
    pub regex: Pattern,
}

impl RegexValue {
    pub fn new(source: &str) -> Result<RegexValue, PatternError> {
        Ok(RegexValue {
            source: source.into(),
            regex: Pattern::new(source)?,
        })
    }
}

impl fmt::Debug for RegexValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/{}/", self.source)
    }
}

/// A function value. The runtime that created it downcasts through
/// [`Callable::as_any`] to call it.
pub trait Callable: Send + Sync + fmt::Debug {
    fn name(&self) -> Option<&str>;
    /// Number of declared parameters, counting optional ones.
    fn arity(&self) -> usize;
    /// Number of parameters a call must pass: those without a default.
    fn min_arity(&self) -> usize {
        self.arity()
    }
    fn as_any(&self) -> &dyn Any;
    /// The declared parameter names, when known (writers print them).
    fn param_names(&self) -> Vec<Str> {
        Vec::new()
    }
    /// The declared parameter types by name (`Number`), `None` for an
    /// untyped parameter; writers print them.
    fn param_types(&self) -> Vec<Option<String>> {
        Vec::new()
    }
    /// The parameter list as the function prints, when it is not
    /// made of [`Callable::param_names`] and [`Callable::param_types`]
    /// (builtins print their own definitions).
    fn printed_params(&self) -> Option<String> {
        None
    }
    /// Calls `f` with each value the function holds, such as a closure's
    /// captured variables, when it holds the last reference to them.
    /// Dropping a function drops them through this without recursion, so
    /// a chain of closures that capture closures can be of any length.
    fn for_each_value_mut(&mut self, _f: &mut dyn FnMut(&mut Value)) {}
    /// Whether `other` is this same function reached again. A named
    /// function, such as a builtin or a `do`-block function, gives a new
    /// value each time its name is read, and those values are one function.
    fn same(&self, _other: &dyn Callable) -> bool {
        false
    }

    /// The identity used by sets and joins. Implementations overriding
    /// `same` must hash the same identity even across separate reads.
    fn hash_identity(&self, state: &mut dyn std::hash::Hasher) {
        state.write_usize(std::ptr::from_ref(self).cast::<()>() as usize);
    }
}

#[derive(Clone)]
pub struct Function(pub Arc<dyn Callable>);

impl Function {
    pub fn new(callable: impl Callable + 'static) -> Function {
        Function(Arc::new(callable))
    }

    /// Function equality: a function equals only itself, however often its
    /// name was read.
    pub fn same(&self, other: &Function) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.same(&*other.0)
    }

    pub fn name(&self) -> Option<&str> {
        self.0.name()
    }

    pub fn arity(&self) -> usize {
        self.0.arity()
    }

    pub fn min_arity(&self) -> usize {
        self.0.min_arity()
    }

    pub fn downcast<T: 'static>(&self) -> Option<&T> {
        self.0.as_any().downcast_ref::<T>()
    }
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => write!(f, "<function {name}>"),
            None => f.write_str("<function>"),
        }
    }
}

/// The kinds of values, for dispatch and error messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Null,
    Boolean,
    Number,
    String,
    Array,
    Object,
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
    Key,
    Namespace,
    Uri,
    Type,
    Function,
}

impl Kind {
    /// The type name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Null => "Null",
            Kind::Boolean => "Boolean",
            Kind::Number => "Number",
            Kind::String => "String",
            Kind::Array => "Array",
            Kind::Object => "Object",
            Kind::Date => "Date",
            Kind::Time => "Time",
            Kind::LocalTime => "LocalTime",
            Kind::DateTime => "DateTime",
            Kind::LocalDateTime => "LocalDateTime",
            Kind::TimeZone => "TimeZone",
            Kind::Period => "Period",
            Kind::Binary => "Binary",
            Kind::Regex => "Regex",
            Kind::Range => "Range",
            Kind::Key => "Key",
            Kind::Namespace => "Namespace",
            Kind::Uri => "Uri",
            Kind::Type => "Type",
            Kind::Function => "Function",
        }
    }
}

impl Value {
    pub fn string(text: impl Into<Str>) -> Value {
        Value::String(text.into())
    }

    pub fn array(items: Vec<Value>) -> Value {
        Value::Array(items.into())
    }

    pub fn object(object: Object) -> Value {
        Value::Object(object)
    }

    pub fn number(number: impl Into<Number>) -> Value {
        Value::Number(number.into())
    }

    pub fn datetime(value: Zoned) -> Value {
        Value::DateTime(Arc::new(value))
    }

    pub fn binary(bytes: impl Into<Arc<[u8]>>) -> Value {
        Value::Binary(bytes.into())
    }

    pub fn ty(ty: Type) -> Value {
        Value::Type(Arc::new(ty))
    }

    /// The value without its metadata.
    #[inline]
    pub fn plain(&self) -> &Value {
        let mut value = self;
        while let Value::Annotated(annotated) = value {
            value = &annotated.value;
        }
        value
    }

    pub fn into_plain(self) -> Value {
        if let Value::Annotated(annotated) = &self {
            return annotated.value.plain().clone();
        }
        self
    }

    /// Metadata attached with `<~`, if any.
    pub fn metadata(&self) -> Option<&Object> {
        match self {
            Value::Annotated(annotated) if !annotated.metadata.is_empty() => {
                Some(&annotated.metadata)
            }
            _ => None,
        }
    }

    /// Replaces the metadata, an empty Object removing it; attributes and
    /// raw bytes the value carries are kept.
    pub fn with_metadata(self, metadata: Object) -> Value {
        let attributes = self.attributes_arc();
        let namespace = self.key_namespace().cloned();
        let raw = self.raw().cloned();
        let value = self.into_plain();
        if metadata.is_empty() && attributes.is_none() && namespace.is_none() && raw.is_none() {
            return value;
        }
        Value::Annotated(Arc::new(Annotated {
            value,
            metadata,
            attributes,
            namespace,
            raw,
        }))
    }

    /// The bytes the value was read from, for an input (see
    /// [`Annotated::raw`]).
    pub fn raw(&self) -> Option<&Arc<[u8]>> {
        match self {
            Value::Annotated(annotated) => annotated.raw.as_ref(),
            _ => None,
        }
    }

    /// Attaches the bytes an input was read from; metadata and attributes
    /// are kept.
    pub fn with_raw(self, raw: Arc<[u8]>) -> Value {
        let metadata = self.metadata().cloned().unwrap_or_default();
        let attributes = self.attributes_arc();
        let namespace = self.key_namespace().cloned();
        let value = self.into_plain();
        Value::Annotated(Arc::new(Annotated {
            value,
            metadata,
            attributes,
            namespace,
            raw: Some(raw),
        }))
    }

    /// The metadata as `.^` shows it: the raw bytes of an input first (as
    /// `raw`), then the metadata.
    pub fn visible_metadata(&self) -> Option<std::borrow::Cow<'_, Object>> {
        match self.raw() {
            None => self.metadata().map(std::borrow::Cow::Borrowed),
            Some(raw) => {
                let mut entries = vec![(Key::new("raw"), Value::Binary(raw.clone()))];
                if let Some(metadata) = self.metadata() {
                    entries.extend(metadata.iter().cloned());
                }
                Some(std::borrow::Cow::Owned(Object::from_entries(entries)))
            }
        }
    }

    /// The attributes of the key this value was selected by, if any.
    pub fn attributes(&self) -> Option<&Attributes> {
        match self {
            Value::Annotated(annotated) => annotated.attributes.as_deref(),
            _ => None,
        }
    }

    fn attributes_arc(&self) -> Option<Arc<Attributes>> {
        match self {
            Value::Annotated(annotated) => annotated.attributes.clone(),
            _ => None,
        }
    }

    /// Attaches key attributes to the value (see [`Annotated::attributes`]);
    /// its metadata is kept.
    pub fn with_attributes(self, attributes: Arc<Attributes>) -> Value {
        if attributes.is_empty() {
            return self;
        }
        let metadata = self.metadata().cloned().unwrap_or_default();
        let namespace = self.key_namespace().cloned();
        let raw = self.raw().cloned();
        let value = self.into_plain();
        Value::Annotated(Arc::new(Annotated {
            value,
            metadata,
            attributes: Some(attributes),
            namespace,
            raw,
        }))
    }

    /// The namespace of the key this value was selected by, if any (see
    /// [`Annotated::namespace`]).
    pub fn key_namespace(&self) -> Option<&Arc<Namespace>> {
        match self {
            Value::Annotated(annotated) => annotated.namespace.as_ref(),
            _ => None,
        }
    }

    /// Attaches the namespace of the key the value was selected by; its
    /// metadata and attributes are kept.
    pub fn with_key_namespace(self, namespace: Arc<Namespace>) -> Value {
        let metadata = self.metadata().cloned().unwrap_or_default();
        let attributes = self.attributes_arc();
        let raw = self.raw().cloned();
        let value = self.into_plain();
        Value::Annotated(Arc::new(Annotated {
            value,
            metadata,
            attributes,
            namespace: Some(namespace),
            raw,
        }))
    }

    pub fn kind(&self) -> Kind {
        match self.plain() {
            Value::Null => Kind::Null,
            Value::Bool(_) => Kind::Boolean,
            Value::Number(_) => Kind::Number,
            Value::String(_) => Kind::String,
            Value::Array(_) => Kind::Array,
            Value::Range(_) => Kind::Range,
            Value::Object(_) => Kind::Object,
            Value::Date(_) => Kind::Date,
            Value::Time(_) => Kind::Time,
            Value::LocalTime(_) => Kind::LocalTime,
            Value::DateTime(_) => Kind::DateTime,
            Value::LocalDateTime(_) => Kind::LocalDateTime,
            Value::TimeZone(_) => Kind::TimeZone,
            Value::Period(_) => Kind::Period,
            Value::Binary(_) => Kind::Binary,
            Value::Regex(_) => Kind::Regex,
            Value::Key(_) => Kind::Key,
            Value::Namespace(_) => Kind::Namespace,
            Value::Uri(_) => Kind::Uri,
            Value::Type(_) => Kind::Type,
            Value::Function(_) => Kind::Function,
            // `plain` never returns an annotated value.
            Value::Annotated(_) => Kind::Null,
        }
    }

    pub fn type_name(&self) -> &'static str {
        self.kind().name()
    }

    pub fn is_null(&self) -> bool {
        matches!(self.plain(), Value::Null)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self.plain() {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<&Number> {
        match self.plain() {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.plain() {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self.plain() {
            Value::Object(object) => Some(object),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self.plain() {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// Arrays and ranges as a lazy view of their items.
    pub fn items(&self) -> Option<Items<'_>> {
        match self.plain() {
            Value::Array(items) => Some(Items::Array(items)),
            Value::Range(range) => Some(Items::Range(*range)),
            _ => None,
        }
    }

    /// Structural equality, the basis of `==`: numbers compare by value,
    /// objects and arrays structurally and in order, date-times by instant,
    /// and values of different types are never equal. The `==` operator adds
    /// that an unqualified Key without attributes equals its name as a
    /// String. Structural equality keeps them apart, as do `Eq`, `Hash`
    /// and `Ord`.
    pub fn op_equals(&self, other: &Value) -> bool {
        walk::equals(self, other)
    }

    /// [`Value::op_equals`] for plain values other than arrays
    /// and objects, which [`walk::equals`] compares.
    fn scalar_equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Key(a), Value::Key(b)) => a.same_name(b),
            (Value::Range(a), Value::Range(b)) => a == b,
            (Value::Date(a), Value::Date(b)) => a == b,
            (Value::Time(a), Value::Time(b)) => a.utc_nanos() == b.utc_nanos(),
            (Value::LocalTime(a), Value::LocalTime(b)) => a == b,
            (Value::DateTime(a), Value::DateTime(b)) => a.timestamp() == b.timestamp(),
            (Value::LocalDateTime(a), Value::LocalDateTime(b)) => a == b,
            (Value::TimeZone(a), Value::TimeZone(b)) => a == b,
            (Value::Period(a), Value::Period(b)) => a == b,
            (Value::Binary(a), Value::Binary(b)) => a == b,
            (Value::Regex(a), Value::Regex(b)) => a.source == b.source,
            (Value::Namespace(a), Value::Namespace(b)) => a.uri == b.uri,
            (Value::Uri(a), Value::Uri(b)) => a == b,
            (Value::Type(a), Value::Type(b)) => a == b,
            (Value::Function(a), Value::Function(b)) => a.same(b),
            _ => false,
        }
    }

    /// Ordering for `<`, `>`, `orderBy`, `max` and similar:
    /// defined between values of the same kind, `None` otherwise. Strings
    /// compare character by character, by code point.
    pub fn op_compare(&self, other: &Value) -> Option<Ordering> {
        match (self.plain(), other.plain()) {
            (Value::Null, Value::Null) => Some(Ordering::Equal),
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            (Value::Number(a), Value::Number(b)) => Some(a.cmp(b)),
            (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
            (Value::Key(a), Value::Key(b)) => Some(a.name.cmp(&b.name)),
            (Value::Date(a), Value::Date(b)) => Some(a.cmp(b)),
            (Value::Time(a), Value::Time(b)) => Some(a.utc_nanos().cmp(&b.utc_nanos())),
            (Value::LocalTime(a), Value::LocalTime(b)) => Some(a.cmp(b)),
            (Value::DateTime(a), Value::DateTime(b)) => Some(a.timestamp().cmp(&b.timestamp())),
            (Value::LocalDateTime(a), Value::LocalDateTime(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}

impl Value {
    /// The rank of a value's type in the canonical order: types order by
    /// rank first.
    fn canonical_rank(&self) -> u8 {
        match self.plain() {
            Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Number(_) => 2,
            Value::String(_) => 3,
            Value::Key(_) => 4,
            Value::Uri(_) => 5,
            Value::Binary(_) => 6,
            Value::Array(_) => 7,
            Value::Range(_) => 8,
            Value::Object(_) => 9,
            Value::Date(_) => 10,
            Value::Time(_) => 11,
            Value::LocalTime(_) => 12,
            Value::DateTime(_) => 13,
            Value::LocalDateTime(_) => 14,
            Value::TimeZone(_) => 15,
            Value::Period(_) => 16,
            Value::Regex(_) => 17,
            Value::Namespace(_) => 18,
            Value::Type(_) => 19,
            Value::Function(_) => 20,
            // `plain` never returns an annotated value.
            Value::Annotated(_) => 21,
        }
    }

    /// A total order over all values, consistent with `==`
    /// ([`Value::op_equals`]) and with `Hash`: two values compare `Equal`
    /// exactly when they are equal. Values of different types order by
    /// type (null, booleans, numbers, strings, keys, URIs, binaries, arrays
    /// and ranges, objects, dates, times, local times, date-times, local
    /// date-times, time zones, periods, regexes, namespaces, types,
    /// functions); within a type, by value. Strings order by code point,
    /// arrays and objects element by element (an object's entries by key
    /// name, key namespace and value) and then by length, times and
    /// date-times by instant. Time zones and types order by their printed
    /// form, functions by identity.
    ///
    /// This is the order for sets, maps and deterministic output. It is
    /// not the order of `<` ([`Value::op_compare`]), which leaves values of
    /// different types unordered.
    pub fn canonical_cmp(&self, other: &Value) -> Ordering {
        walk::canonical_cmp(self, other)
    }

    /// [`Value::canonical_cmp`] for plain values of one rank, other than
    /// arrays and objects, which [`walk::canonical_cmp`] compares.
    fn scalar_cmp(&self, other: &Value) -> Ordering {
        match (self, other) {
            (Value::Null, Value::Null) => Ordering::Equal,
            (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
            (Value::Number(x), Value::Number(y)) => x.cmp(y),
            (Value::String(x), Value::String(y)) | (Value::Uri(x), Value::Uri(y)) => x.cmp(y),
            (Value::Key(x), Value::Key(y)) => x
                .name
                .cmp(&y.name)
                .then_with(|| x.namespace_uri().cmp(y.namespace_uri())),
            (Value::Range(x), Value::Range(y)) => (x.start, x.end).cmp(&(y.start, y.end)),
            (Value::Binary(x), Value::Binary(y)) => x.cmp(y),
            (Value::Date(x), Value::Date(y)) => x.cmp(y),
            (Value::Time(x), Value::Time(y)) => x.utc_nanos().cmp(&y.utc_nanos()),
            (Value::LocalTime(x), Value::LocalTime(y)) => x.cmp(y),
            (Value::DateTime(x), Value::DateTime(y)) => x.timestamp().cmp(&y.timestamp()),
            (Value::LocalDateTime(x), Value::LocalDateTime(y)) => x.cmp(y),
            (Value::TimeZone(x), Value::TimeZone(y)) => {
                if x == y {
                    Ordering::Equal
                } else {
                    temporal::format_time_zone(x)
                        .cmp(&temporal::format_time_zone(y))
                        // Distinct zones with one printed form.
                        .then_with(|| format!("{x:?}").cmp(&format!("{y:?}")))
                }
            }
            (Value::Period(x), Value::Period(y)) => x.cmp(y),
            (Value::Regex(x), Value::Regex(y)) => x.source.cmp(&y.source),
            (Value::Namespace(x), Value::Namespace(y)) => x.uri.cmp(&y.uri),
            (Value::Type(x), Value::Type(y)) => {
                if x == y {
                    Ordering::Equal
                } else {
                    x.to_string()
                        .cmp(&y.to_string())
                        .then_with(|| Arc::as_ptr(x).cmp(&Arc::as_ptr(y)))
                }
            }
            (Value::Function(x), Value::Function(y)) if x.same(y) => Ordering::Equal,
            (Value::Function(x), Value::Function(y)) => {
                let (px, py) = (
                    Arc::as_ptr(&x.0) as *const () as usize,
                    Arc::as_ptr(&y.0) as *const () as usize,
                );
                px.cmp(&py)
            }
            _ => Ordering::Equal,
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        self.op_equals(other)
    }
}

impl Eq for Value {}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Value) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The canonical order ([`Value::canonical_cmp`]). The order of `<`
/// is [`Value::op_compare`].
impl Ord for Value {
    fn cmp(&self, other: &Value) -> Ordering {
        self.canonical_cmp(other)
    }
}

impl std::hash::Hash for Value {
    /// Consistent with [`Value::op_equals`]: equal values hash equally.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        walk::hash(self, state);
    }
}

impl Value {
    /// Hashes a plain value other than an array or object, which
    /// [`walk::hash`] hashes.
    fn hash_scalar<H: std::hash::Hasher>(&self, state: &mut H) {
        use std::hash::Hash;
        match self {
            Value::Null => 0u8.hash(state),
            Value::Bool(value) => (1u8, value).hash(state),
            Value::Number(number) => (2u8, number).hash(state),
            // Keys hash like strings with the same name; `~=` compares them.
            Value::String(text) => (3u8, &**text).hash(state),
            Value::Key(key) => (3u8, &*key.name).hash(state),
            // A range has a distinct type and is completely described
            // by its endpoints. Never walk its items to hash it.
            Value::Range(range) => (20u8, range).hash(state),
            Value::Date(date) => (6u8, date).hash(state),
            Value::Time(time) => (7u8, time.utc_nanos()).hash(state),
            Value::LocalTime(time) => (8u8, time).hash(state),
            Value::DateTime(value) => (9u8, value.timestamp()).hash(state),
            Value::LocalDateTime(value) => (10u8, value).hash(state),
            Value::TimeZone(_) => 11u8.hash(state),
            Value::Period(period) => (12u8, period).hash(state),
            Value::Binary(bytes) => (13u8, &**bytes).hash(state),
            Value::Regex(regex) => (14u8, &*regex.source).hash(state),
            Value::Namespace(namespace) => (15u8, &*namespace.uri).hash(state),
            Value::Uri(text) => (19u8, &**text).hash(state),
            Value::Type(_) => 16u8.hash(state),
            Value::Function(function) => {
                17u8.hash(state);
                function.0.hash_identity(state);
            }
            // Arrays and objects are hashed by the walk.
            Value::Array(_) | Value::Object(_) | Value::Annotated(_) => 18u8.hash(state),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => f.write_str("null"),
            Value::Bool(value) => write!(f, "{value}"),
            Value::Number(number) => write!(f, "{number}"),
            Value::String(text) => write!(f, "{text:?}"),
            Value::Array(items) => {
                walk::debug_nested(f, |f| f.debug_list().entries(items.iter()).finish())
            }
            Value::Object(object) => walk::debug_nested(f, |f| write!(f, "{object:?}")),
            Value::Date(date) => write!(f, "|{}|", temporal::format_date(*date)),
            Value::Time(time) => write!(f, "|{}|", temporal::format_offset_time(*time)),
            Value::LocalTime(time) => write!(f, "|{}|", temporal::format_local_time(*time)),
            Value::DateTime(value) => write!(f, "|{}|", temporal::format_zoned(value)),
            Value::LocalDateTime(value) => {
                write!(f, "|{}|", temporal::format_local_date_time(*value))
            }
            Value::TimeZone(zone) => write!(f, "|{}|", temporal::format_time_zone(zone)),
            Value::Period(period) => write!(f, "|{period}|"),
            Value::Binary(bytes) => write!(f, "<binary {} bytes>", bytes.len()),
            Value::Regex(regex) => write!(f, "{regex:?}"),
            Value::Range(range) => write!(f, "{} to {}", range.start, range.end),
            Value::Key(key) => write!(f, "{key:?}"),
            Value::Namespace(ns) => write!(f, "{}#{}", ns.prefix, ns.uri),
            Value::Uri(text) => write!(f, "{text:?} as Uri"),
            Value::Type(ty) => write!(f, "{ty}"),
            Value::Function(function) => write!(f, "{function:?}"),
            Value::Annotated(annotated) => walk::debug_nested(f, |f| {
                write!(f, "{:?} <~ {:?}", annotated.value, annotated.metadata)
            }),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Value {
        Value::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Value {
        Value::String(value.into())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Value {
        Value::String(value.into())
    }
}

impl From<Str> for Value {
    fn from(value: Str) -> Value {
        Value::String(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Value {
        Value::Number(Number::from_i64(value))
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Value {
        Value::Number(Number::from_i64(i64::from(value)))
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Value {
        Value::Number(Number::from_usize(value))
    }
}

impl From<Number> for Value {
    fn from(value: Number) -> Value {
        Value::Number(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(items: Vec<Value>) -> Value {
        Value::array(items)
    }
}

impl From<Object> for Value {
    fn from(object: Object) -> Value {
        Value::Object(object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ranges are counted and indexed in 64 bits whatever the target's
    /// `usize`, so a range beyond 32 bits gives the same items everywhere.
    #[test]
    fn ranges_count_beyond_32_bits() {
        let long = Range {
            start: 1,
            end: 5_000_000_000,
        };
        assert_eq!(long.count(), 5_000_000_000);
        assert_eq!(long.at(-1), Some(5_000_000_000));
        assert_eq!(long.at(4_999_999_999), Some(5_000_000_000));
        assert_eq!(long.at(5_000_000_000), None);
        assert_eq!(long.at(-5_000_000_001), None);
        let down = Range { start: 3, end: 1 };
        assert_eq!(
            (down.count(), down.at(0), down.at(-1)),
            (3, Some(3), Some(1))
        );
        assert_eq!(down.iter().collect::<Vec<_>>(), [3, 2, 1]);
        let every = Range {
            start: i64::MIN,
            end: i64::MAX,
        };
        assert_eq!(every.count(), u64::MAX);
        assert_eq!(every.at(-1), Some(i64::MAX - 1));
        assert_eq!(every.get(0), Some(i64::MIN));
    }

    /// `with_metadata` replaces the metadata, so empty metadata removes it,
    /// while the raw bytes stay.
    #[test]
    fn empty_metadata_replaces_the_old() {
        let tagged = Value::from(5i64).with_metadata(Object::from_entries(vec![(
            Key::new("x"),
            Value::from(1i64),
        )]));
        let cleared = tagged.with_metadata(Object::default());
        assert!(matches!(cleared, Value::Number(_)), "{cleared:?}");
        let raw: Arc<[u8]> = Arc::from(&b"5"[..]);
        let read = Value::from(5i64)
            .with_raw(raw.clone())
            .with_metadata(Object::from_entries(vec![(Key::new("x"), Value::Null)]))
            .with_metadata(Object::default());
        assert_eq!(read.metadata(), None);
        assert_eq!(read.raw(), Some(&raw));
    }

    #[test]
    fn values_are_small_and_thread_safe() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Value>();
        assert!(
            std::mem::size_of::<Value>() <= 24,
            "{}",
            std::mem::size_of::<Value>()
        );
    }

    #[test]
    fn equality_rules() {
        let a = temporal::parse_zoned("2020-01-01T10:00:00+02:00").unwrap();
        let b = temporal::parse_zoned("2020-01-01T08:00:00Z").unwrap();
        assert_eq!(Value::datetime(a), Value::datetime(b));
        assert_ne!(Value::from("1"), Value::from(1i64));
        let ab: Object = [
            (Key::new("a"), Value::from(1i64)),
            (Key::new("b"), Value::from(2i64)),
        ]
        .into_iter()
        .collect();
        let ba: Object = [
            (Key::new("b"), Value::from(2i64)),
            (Key::new("a"), Value::from(1i64)),
        ]
        .into_iter()
        .collect();
        assert_ne!(Value::Object(ab), Value::Object(ba));
    }

    #[test]
    fn strings_order_by_code_point() {
        // U+FF5E sorts before U+1F600.
        let wide = Value::from("\u{ff5e}");
        let astral = Value::from("\u{1f600}");
        assert_eq!(wide.op_compare(&astral), Some(Ordering::Less));
    }

    fn sample_values() -> Vec<Value> {
        use std::str::FromStr;
        let object = |pairs: &[(&str, Value)]| {
            Value::object(Object::from_entries(
                pairs
                    .iter()
                    .map(|(key, value)| (Key::new(*key), value.clone()))
                    .collect(),
            ))
        };
        let date = Date::constant(2024, 2, 29);
        let zoned = |text: &str| Value::DateTime(Arc::new(Zoned::from_str(text).unwrap()));
        vec![
            Value::Null,
            Value::Bool(false),
            Value::Bool(true),
            Value::Number(Number::from_i64(-1)),
            Value::Number(Number::from_i64(1)),
            // 1.0 equals 1.
            Value::Number(Number::parse("1.0").unwrap()),
            Value::Number(Number::parse("1.5").unwrap()),
            Value::from(""),
            Value::from("a"),
            Value::from("b"),
            Value::from("\u{ff5e}"),
            Value::from("\u{1f600}"),
            Value::Key(Arc::new(Key::new("a"))),
            Value::Uri("urn:a".into()),
            Value::binary(vec![1u8, 2]),
            Value::array(vec![]),
            Value::array(vec![Value::Number(Number::from_i64(1))]),
            Value::array(vec![
                Value::Number(Number::from_i64(1)),
                Value::Number(Number::from_i64(2)),
            ]),
            // Equals the array `[1, 2]`.
            Value::Range(Range { start: 1, end: 2 }),
            Value::Range(Range { start: 2, end: 1 }),
            object(&[]),
            object(&[("a", Value::Null)]),
            object(&[("a", Value::Bool(true))]),
            object(&[("a", Value::Null), ("b", Value::Null)]),
            object(&[("b", Value::Null)]),
            Value::Date(date),
            Value::Date(Date::constant(2024, 3, 1)),
            // The same instant in two zones: equal.
            zoned("2024-01-01T10:00:00+01:00[+01:00]"),
            zoned("2024-01-01T09:00:00+00:00[UTC]"),
            zoned("2024-01-01T09:00:01+00:00[UTC]"),
            Value::TimeZone(TimeZone::UTC),
            Value::TimeZone(TimeZone::fixed(Offset::constant(2))),
            Value::Period(Period::Date {
                years: 0,
                months: 0,
                days: 1,
            }),
            Value::Period(Period::Duration {
                seconds: 1,
                nanos: 0,
            }),
            Value::Annotated(Arc::new(Annotated {
                value: Value::from("a"),
                metadata: Object::default(),
                attributes: None,
                namespace: None,
                raw: None,
            })),
        ]
    }

    #[test]
    fn the_canonical_order_is_total_and_agrees_with_equality_and_hash() {
        use std::hash::{BuildHasher, RandomState};
        let hasher = RandomState::new();
        let values = sample_values();
        for a in &values {
            for b in &values {
                let order = a.cmp(b);
                assert_eq!(order, b.cmp(a).reverse(), "{a:?} vs {b:?}");
                assert_eq!(order == Ordering::Equal, a == b, "{a:?} vs {b:?}");
                if a == b {
                    assert_eq!(hasher.hash_one(a), hasher.hash_one(b), "{a:?} vs {b:?}");
                }
                for c in &values {
                    if a <= b && b <= c {
                        assert!(a <= c, "{a:?} <= {b:?} <= {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_canonical_order_ranks_types_then_values() {
        let mut values = vec![
            Value::from("b"),
            Value::Number(Number::from_i64(2)),
            Value::Null,
            Value::array(vec![]),
            Value::from("a"),
            Value::Bool(true),
            Value::Number(Number::from_i64(-3)),
        ];
        values.sort();
        assert_eq!(
            format!("{values:?}"),
            r#"[null, true, -3, 2, "a", "b", []]"#
        );
        let mut numbers = vec![
            Value::Number(Number::parse("1.00").unwrap()),
            Value::Number(Number::from_i64(2)),
            Value::Number(Number::from_i64(1)),
        ];
        numbers.sort();
        numbers.dedup();
        assert_eq!(format!("{numbers:?}"), "[1, 2]");
    }
}
