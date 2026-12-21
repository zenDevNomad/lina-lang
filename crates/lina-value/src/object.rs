//! Objects as Lina models them: an ordered list of entries in which
//! keys may repeat, and where each key may carry a namespace and attributes.
//! This is what lets XML keep document order, repeated elements and
//! attributes without encoding them into key names.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Deref;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

use triomphe::ThinArc;

use crate::{Str, Value};

/// An XML-style namespace: a prefix bound to a URI.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Namespace {
    pub prefix: Str,
    pub uri: Str,
}

impl Namespace {
    pub fn new(prefix: impl Into<Str>, uri: impl Into<Str>) -> Namespace {
        Namespace {
            prefix: prefix.into(),
            uri: uri.into(),
        }
    }
}

/// A local name with an optional namespace.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QName {
    pub name: Str,
    pub namespace: Option<Arc<Namespace>>,
}

impl QName {
    pub fn local(name: impl Into<Str>) -> QName {
        QName {
            name: name.into(),
            namespace: None,
        }
    }

    pub fn namespaced(name: impl Into<Str>, namespace: Arc<Namespace>) -> QName {
        QName {
            name: name.into(),
            namespace: Some(namespace),
        }
    }
}

/// Attributes of a key, in their original order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes {
    entries: Vec<(QName, Value)>,
}

impl Attributes {
    pub fn new() -> Attributes {
        Attributes::default()
    }

    pub fn from_entries(entries: Vec<(QName, Value)>) -> Attributes {
        Attributes { entries }
    }

    pub fn push(&mut self, name: QName, value: Value) {
        self.entries.push((name, value));
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|(key, _)| &*key.name == name)
            .map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = &(QName, Value)> {
        self.entries.iter()
    }

    pub fn entries(&self) -> &[(QName, Value)] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// An object key: a qualified name plus optional attributes.
///
/// A key is one pointer to shared [`KeyData`], whose fields it derefs to
/// (`key.name`, `key.namespace`, `key.attributes`). An object entry is
/// then 32 bytes, and the keys that repeat in every record of a document
/// share one allocation (see [`Interner::key`]).
#[derive(Clone)]
pub struct Key(Arc<KeyData>);

/// The parts of a [`Key`].
#[derive(Clone, PartialEq)]
pub struct KeyData {
    pub name: Str,
    pub namespace: Option<Arc<Namespace>>,
    pub attributes: Option<Arc<Attributes>>,
}

impl Deref for Key {
    type Target = KeyData;

    #[inline]
    fn deref(&self) -> &KeyData {
        &self.0
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl From<KeyData> for Key {
    fn from(data: KeyData) -> Key {
        Key(Arc::new(data))
    }
}

impl Key {
    pub fn new(name: impl Into<Str>) -> Key {
        Key::from_parts(name.into(), None, None)
    }

    pub fn from_parts(
        name: Str,
        namespace: Option<Arc<Namespace>>,
        attributes: Option<Arc<Attributes>>,
    ) -> Key {
        Key(Arc::new(KeyData {
            name,
            namespace,
            attributes,
        }))
    }

    pub fn with_namespace(mut self, namespace: Option<Arc<Namespace>>) -> Key {
        if self.namespace != namespace {
            Arc::make_mut(&mut self.0).namespace = namespace;
        }
        self
    }

    pub fn with_attributes(mut self, attributes: Attributes) -> Key {
        let attributes = if attributes.is_empty() {
            None
        } else {
            Some(Arc::new(attributes))
        };
        if self.attributes.is_some() || attributes.is_some() {
            Arc::make_mut(&mut self.0).attributes = attributes;
        }
        self
    }

    /// The same key without attributes.
    pub fn without_attributes(self) -> Key {
        if self.attributes.is_none() {
            return self;
        }
        Key::from_parts(self.name.clone(), self.namespace.clone(), None)
    }

    /// True when both keys are the same allocation.
    pub fn ptr_eq(&self, other: &Key) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Calls `f` with each attribute value, when this is the last
    /// reference to them (for dropping).
    fn for_each_value_mut(&mut self, f: &mut dyn FnMut(&mut Value)) {
        // Most keys are shared; checking the count first spares them the
        // atomic exchange of `get_mut`.
        if Arc::strong_count(&self.0) != 1 || self.0.attributes.is_none() {
            return;
        }
        if let Some(data) = Arc::get_mut(&mut self.0)
            && let Some(attributes) = &mut data.attributes
        {
            attribute_values_mut(attributes, f);
        }
    }

    pub fn qname(&self) -> QName {
        QName {
            name: self.name.clone(),
            namespace: self.namespace.clone(),
        }
    }

    pub fn attributes(&self) -> Option<&Attributes> {
        self.attributes.as_deref()
    }

    /// The namespace URI, with the empty URI for a key without namespace.
    /// XML readers put unqualified names in the empty namespace; for
    /// comparisons that is the same as having none.
    pub fn namespace_uri(&self) -> &str {
        self.namespace
            .as_deref()
            .map_or("", |namespace| &namespace.uri)
    }

    /// Same local name and namespace URI (prefixes and attributes aside).
    pub fn same_name(&self, other: &Key) -> bool {
        self.name == other.name && self.namespace_uri() == other.namespace_uri()
    }

    /// True when this key is selected by `name`, optionally restricted to a
    /// namespace URI. Without a namespace in the selector, any namespace matches.
    pub fn matches(&self, name: &str, namespace_uri: Option<&str>) -> bool {
        &*self.name == name && self.in_namespace(namespace_uri)
    }

    fn in_namespace(&self, namespace_uri: Option<&str>) -> bool {
        namespace_uri.is_none_or(|uri| self.namespace.as_ref().is_some_and(|ns| &*ns.uri == uri))
    }
}

/// Calls `f` with each value of `attributes`, when this is the last
/// reference to them (for dropping).
pub(crate) fn attribute_values_mut(
    attributes: &mut Arc<Attributes>,
    f: &mut dyn FnMut(&mut Value),
) {
    if let Some(attributes) = Arc::get_mut(attributes) {
        for (_, value) in &mut attributes.entries {
            f(value);
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(namespace) = &self.namespace {
            write!(f, "{}#", namespace.prefix)?;
        }
        write!(f, "{:?}", &*self.name)?;
        if let Some(attributes) = &self.attributes {
            write!(f, " @{:?}", attributes.entries)?;
        }
        Ok(())
    }
}

impl From<&str> for Key {
    fn from(name: &str) -> Key {
        Key::new(name)
    }
}

impl From<String> for Key {
    fn from(name: String) -> Key {
        Key::new(name)
    }
}

/// Shares the text of names that repeat while a document is read, such as
/// the keys of every record in an array, so each distinct name is
/// allocated once. Bounded: long names and names beyond the first few
/// thousand are allocated as usual. Readers look up every short value, so
/// the sets hash with `foldhash`, seeded per process, which is much faster
/// than SipHash on short names; the bound caps what colliding input costs.
#[derive(Default)]
pub struct Interner {
    names: HashSet<Str, foldhash::fast::RandomState>,
    keys: HashMap<Str, Key, foldhash::fast::RandomState>,
}

impl Interner {
    const MAX_NAMES: usize = 4096;
    const MAX_LEN: usize = 64;

    pub fn new() -> Interner {
        Interner::default()
    }

    pub fn intern(&mut self, name: &str) -> Str {
        if name.len() > Self::MAX_LEN {
            return name.into();
        }
        if let Some(shared) = self.names.get(name) {
            return shared.clone();
        }
        let shared: Str = name.into();
        if self.names.len() < Self::MAX_NAMES {
            self.names.insert(shared.clone());
        }
        shared
    }

    /// A plain key named `name`, shared with every earlier key of that
    /// name (within the same bounds as [`Interner::intern`]).
    pub fn key(&mut self, name: &str) -> Key {
        if let Some(key) = self.keys.get(name) {
            return key.clone();
        }
        let key = Key::new(name);
        if name.len() <= Self::MAX_LEN && self.keys.len() < Self::MAX_NAMES {
            self.keys.insert(key.name.clone(), key.clone());
        }
        key
    }
}

/// A short record is cheaper to scan. Even for a wide record, a filter
/// or projection often reads only a few keys before dropping the row.
const INDEX_THRESHOLD: usize = 16;
const SCANS_BEFORE_INDEX: u8 = 8;

/// An immutable, cheaply cloned object. Its entries follow a small header
/// in a single allocation.
#[derive(Clone)]
pub struct Object(ThinArc<ObjectHeader, (Key, Value)>);

struct ObjectHeader {
    lookup: OnceLock<Box<Lookup>>,
}

#[derive(Default)]
struct Lookup {
    scans: AtomicU8,
    names: OnceLock<HashMap<Str, Positions, foldhash::fast::RandomState>>,
}

/// Only a repeated key needs its own allocation.
enum Positions {
    One(usize),
    Many(Vec<usize>),
}

impl Positions {
    fn push(&mut self, next: usize) {
        match self {
            Self::One(first) => *self = Self::Many(vec![*first, next]),
            Self::Many(positions) => positions.push(next),
        }
    }

    fn as_slice(&self) -> &[usize] {
        match self {
            Self::One(first) => std::slice::from_ref(first),
            Self::Many(positions) => positions,
        }
    }
}

impl Default for Object {
    /// The empty object, shared.
    fn default() -> Object {
        Object::empty().clone()
    }
}

impl Object {
    pub(crate) fn empty() -> &'static Object {
        static EMPTY: OnceLock<Object> = OnceLock::new();
        EMPTY.get_or_init(|| Object::from_exact(std::iter::empty()))
    }

    pub fn new() -> Object {
        Object::default()
    }

    pub fn from_entries(entries: Vec<(Key, Value)>) -> Object {
        if entries.is_empty() {
            return Object::default();
        }
        Object::from_exact(entries.into_iter())
    }

    /// An object of the entries `iter` yields, in one allocation of
    /// exactly their size.
    pub fn from_exact(iter: impl ExactSizeIterator<Item = (Key, Value)>) -> Object {
        let header = ObjectHeader {
            lookup: OnceLock::new(),
        };
        Object(ThinArc::from_header_and_iter(header, iter))
    }

    pub fn len(&self) -> usize {
        self.0.slice.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.slice.is_empty()
    }

    pub fn entries(&self) -> &[(Key, Value)] {
        &self.0.slice
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &(Key, Value)> {
        self.0.slice.iter()
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.0.slice.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.0.slice.iter().map(|(_, value)| value)
    }

    /// Matching entries and their original positions in document order.
    /// Validation and selectors can walk duplicates without collecting them.
    pub fn matching<'o, 'n>(
        &'o self,
        name: &'n str,
        namespace: Option<&'n str>,
    ) -> impl Iterator<Item = (usize, &'o (Key, Value))> + use<'o, 'n> {
        let entries = &self.0.slice;
        let (scan, indexed) = match self.positions(name) {
            Some(positions) => (None, Some(positions.iter())),
            None => (Some(entries.iter().enumerate()), None),
        };
        scan.into_iter()
            .flatten()
            .filter(move |(_, (key, _))| &*key.name == name)
            .chain(
                indexed
                    .into_iter()
                    .flatten()
                    .map(move |&i| (i, &entries[i])),
            )
            .filter(move |(_, (key, _))| key.in_namespace(namespace))
    }

    /// None means scan the entries. An empty slice means an indexed miss.
    fn positions(&self, name: &str) -> Option<&[usize]> {
        if self.len() <= INDEX_THRESHOLD {
            return None;
        }
        let lookup = self.0.header.header.lookup.get_or_init(Box::default);
        let names = match lookup.names.get() {
            Some(names) => names,
            None => {
                // A race can at most cause an extra scan. OnceLock publishes
                // the complete index, including all duplicates in order.
                if lookup.scans.fetch_add(1, Ordering::Relaxed) < SCANS_BEFORE_INDEX {
                    return None;
                }
                lookup.names.get_or_init(|| {
                    let mut names = HashMap::with_capacity_and_hasher(
                        self.len().min(1024),
                        foldhash::fast::RandomState::default(),
                    );
                    for (i, (key, _)) in self.iter().enumerate() {
                        names
                            .entry(key.name.clone())
                            .and_modify(|p: &mut Positions| p.push(i))
                            .or_insert(Positions::One(i));
                    }
                    names
                })
            }
        };
        Some(names.get(name).map(Positions::as_slice).unwrap_or_default())
    }

    /// The value of the first entry named `name`, in any namespace.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.get_entry(name, None).map(|(_, value)| value)
    }

    /// The first entry named `name`, optionally in the namespace `uri`.
    pub fn get_entry(&self, name: &str, namespace_uri: Option<&str>) -> Option<&(Key, Value)> {
        if let Some(positions) = self.positions(name) {
            return positions
                .iter()
                .map(|pos| &self.0.slice[*pos])
                .find(|(key, _)| key.in_namespace(namespace_uri));
        }
        self.iter()
            .find(|(key, _)| key.matches(name, namespace_uri))
    }

    /// All entries named `name`, optionally in the namespace `uri`.
    pub fn get_all(&self, name: &str, namespace_uri: Option<&str>) -> Vec<&(Key, Value)> {
        self.matching(name, namespace_uri)
            .map(|(_, entry)| entry)
            .collect()
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// The entries, for building a modified copy.
    pub fn to_entries(&self) -> Vec<(Key, Value)> {
        self.0.slice.to_vec()
    }

    /// The entries, for building a modified copy. They are cloned (keys
    /// and values are reference counted, so this copies no data).
    pub fn into_entries(self) -> Vec<(Key, Value)> {
        self.to_entries()
    }

    /// True when both objects are the same allocation.
    pub fn ptr_eq(&self, other: &Object) -> bool {
        std::ptr::eq(self.0.ptr(), other.0.ptr())
    }

    /// True when this is the only reference to the object.
    pub(crate) fn is_unique(&self) -> bool {
        ThinArc::strong_count(&self.0) == 1
    }

    /// Calls `f` with each value of the object, its keys' attribute values
    /// included, when this is the last reference to them (for dropping).
    pub(crate) fn for_each_value_mut(&mut self, f: &mut dyn FnMut(&mut Value)) {
        if self.is_empty() || !self.is_unique() {
            return;
        }
        self.0.with_arc_mut(|arc| {
            if let Some(inner) = triomphe::Arc::get_mut(arc) {
                for (key, value) in inner.slice_mut() {
                    key.for_each_value_mut(f);
                    f(value);
                }
            }
        });
    }
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(self.0.slice.iter().map(|(key, value)| (key, value)))
            .finish()
    }
}

impl PartialEq for Object {
    /// Structural equality in entry order, including key namespaces.
    fn eq(&self, other: &Object) -> bool {
        self.ptr_eq(other)
            || (self.len() == other.len()
                && self
                    .iter()
                    .zip(other.iter())
                    .all(|((a_key, a_value), (b_key, b_value))| {
                        a_key.same_name(b_key) && a_value == b_value
                    }))
    }
}

impl Eq for Object {}

impl std::hash::Hash for Object {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.len().hash(state);
        for (key, value) in self.iter() {
            (&key.name, key.namespace_uri(), value).hash(state);
        }
    }
}

impl FromIterator<(Key, Value)> for Object {
    fn from_iter<I: IntoIterator<Item = (Key, Value)>>(iter: I) -> Object {
        Object::from_entries(iter.into_iter().collect())
    }
}

/// Builds objects entry by entry.
#[derive(Default)]
pub struct ObjectBuilder {
    entries: Vec<(Key, Value)>,
}

impl ObjectBuilder {
    pub fn new() -> ObjectBuilder {
        ObjectBuilder::default()
    }

    pub fn with_capacity(capacity: usize) -> ObjectBuilder {
        ObjectBuilder {
            entries: Vec::with_capacity(capacity),
        }
    }

    pub fn push(&mut self, key: impl Into<Key>, value: Value) -> &mut ObjectBuilder {
        self.entries.push((key.into(), value));
        self
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn build(self) -> Object {
        Object::from_entries(self.entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_and_duplicates() {
        let mut builder = ObjectBuilder::new();
        builder.push("a", Value::from("first"));
        builder.push("b", Value::from("middle"));
        builder.push("a", Value::from("second"));
        let object = builder.build();
        assert_eq!(object.get("a"), Some(&Value::from("first")));
        assert_eq!(object.get_all("a", None).len(), 2);
        let names: Vec<_> = object.keys().map(|key| key.name.to_string()).collect();
        assert_eq!(names, ["a", "b", "a"]);
    }

    #[test]
    fn indexes_large_objects() {
        let object: Object = (0..100)
            .map(|index| (Key::new(format!("k{index}")), Value::from(index as i64)))
            .collect();
        assert_eq!(object.get("k42"), Some(&Value::from(42i64)));
        assert_eq!(object.get("missing"), None);
    }

    #[test]
    fn indexed_and_scanned_lookups_agree_on_duplicates_and_namespaces() {
        let ns = Arc::new(Namespace::new("x", "urn:one"));
        let mut builder = ObjectBuilder::new();
        builder.push("tag", Value::from(1i64));
        for n in 0..32 {
            builder.push(Key::new(format!("field{n}")), Value::from(n as i64));
        }
        let named = Key::new("tag").with_namespace(Some(ns));
        builder.push(named.clone(), Value::from(2i64));
        builder.push(named, Value::from(3i64));
        let object = builder.build();
        for _ in 0..=SCANS_BEFORE_INDEX {
            assert!(object.contains_key("field31"));
            assert!(!object.contains_key("missing"));
            assert_eq!(object.get("tag"), Some(&Value::from(1i64)));
            assert_eq!(
                object.get_entry("tag", Some("urn:one")).unwrap().1,
                Value::from(2i64)
            );
            assert!(object.get_entry("tag", Some("urn:two")).is_none());
            assert_eq!(object.get_all("tag", None).len(), 3);
            assert_eq!(
                object.get_all("tag", Some("urn:one")),
                [&object.entries()[33], &object.entries()[34]]
            );
        }
    }

    #[test]
    fn namespace_restricted_lookup() {
        let soap = Arc::new(Namespace::new(
            "soap",
            "http://schemas.xmlsoap.org/soap/envelope/",
        ));
        let object = Object::from_entries(vec![
            (
                Key::new("Body").with_namespace(Some(soap.clone())),
                Value::from(1i64),
            ),
            (Key::new("Body"), Value::from(2i64)),
        ]);
        assert_eq!(object.get("Body"), Some(&Value::from(1i64)));
        let other = object.get_entry("Body", Some("urn:other"));
        assert!(other.is_none());
        assert_eq!(
            object
                .get_entry("Body", Some(&soap.uri))
                .map(|(_, value)| value),
            Some(&Value::from(1i64))
        );
    }
}
