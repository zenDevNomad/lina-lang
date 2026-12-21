//! Input contracts: whether a value read from an input matches the type the
//! script declares for it (`input payload: Order application/json`, or a
//! Lina `schema`), and the conversion of text inputs to their declared
//! types. Hosts check inputs before running a script.
//!
//! How a value meets its type depends on where it comes from
//! ([`Source`]):
//!
//! - Formats that have only text (CSV, XML, Java properties, URL-encoded
//!   forms, plain text, the text fields of flat files) give Strings for
//!   every scalar. [`conform`] reads such text as the declared scalar type,
//!   as `as` reads it: `"7"` becomes the Number `7` where a Number is
//!   declared, `"true"` the Boolean, `"2024-05-01"` the Date, and the
//!   type's format metadata (`type Day = Date {format: "dd.MM.yyyy"}`) is
//!   honoured. Empty text is `null` where the type takes null (`Number |
//!   Null`) or the field is optional (`qty?: Number`). Text that does not
//!   read as the type is a violation.
//! - Formats with typed values (JSON, YAML, Excel, Avro, Protobuf, the Lina
//!   format) and values a host passes must already have the declared types:
//!   the text `"7"` where a Number is declared is a violation.
//!
//! A field that is not declared `name*: T` appears once. In a format that
//! has only text, a field declared as an array is also met by repeated keys
//! (`<tag>a</tag><tag>b</tag>`) and by a single one; a format with typed
//! values holds it as an array. Fields named `@name`,
//! and the attributes declared with `key @(name: T)`, are the attributes of
//! the element, and `#text` is its text. Constraints kept as type metadata
//! by external schemas (`minLength`, `maximum`, `minItems`, `pattern`,
//! `integer`) are checked too.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use lina_value::{Attributes, FieldType, Key, Number, Object, ObjectType, Type, Value};

use crate::coerce;

/// Why a value does not meet its contract.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// Where in the value: `.items[2].name`, or empty for the value itself.
    pub path: String,
    pub message: String,
    /// How to fix it, when there is an obvious way.
    pub help: Option<String>,
}

impl Violation {
    /// Build a path only on the way out of a failed check.
    fn under(mut self, prefix: &str) -> Self {
        self.path.insert_str(0, prefix);
        self
    }

    fn with_help(mut self, help: impl Into<String>) -> Violation {
        self.help = Some(help.into());
        self
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "at `{}`: {}", self.path, self.message)
        }
    }
}

/// Where the values of an input come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A format that has only text: text scalars are read as the declared
    /// scalar types.
    Text,
    /// A format with typed values, or a value from the host: values must
    /// have the declared types.
    Typed,
}

/// The [`Source`] of a multipart part's content, from its media type.
pub type PartSource = fn(&str) -> Source;

/// Checks `value` against the declared type `ty`; values must have the
/// declared types ([`Source::Typed`]).
pub fn validate(value: &Value, ty: &Type) -> Result<(), Violation> {
    conform(value, ty, Source::Typed, None).map(drop)
}

/// Checks `value` against the declared type `ty` and returns it with the
/// text a [`Source::Text`] input holds read as the declared types. The
/// content of a multipart part (a value whose metadata has a `mimeType`)
/// has the source `parts` gives for its media type.
pub fn conform(
    value: &Value,
    ty: &Type,
    source: Source,
    parts: Option<PartSource>,
) -> Result<Value, Violation> {
    Checker::new(parts).conform(value, ty, source)
}

/// As [`conform`], for an object entry: the value under `key`, whose
/// attributes are checked and read as the type declares them. `path` is
/// where the entry is, for messages.
pub fn conform_entry(
    key: &Key,
    value: &Value,
    ty: &Type,
    source: Source,
    path: &str,
) -> Result<(Key, Value), Violation> {
    let fix = Checker::default()
        .check(value, ty, Some(key), 0, source)
        .map_err(|error| error.under(path))?;
    Ok((
        fix.key.unwrap_or_else(|| key.clone()),
        fix.value.unwrap_or_else(|| value.clone()),
    ))
}

/// What the reader of a format that has only text gives, for the static
/// check of declared input types ([`shape_problem`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// CSV: an array of rows, each an object of text fields.
    Table,
    /// XML: an object of elements, each text or an object of elements.
    Markup,
    /// Java properties and URL-encoded forms: an object of text values,
    /// a repeated key giving several.
    Pairs,
    /// Plain text: one String.
    Text,
}

/// XML and form readers leave repeated elements under their original
/// keys, so a field declared as an array is seen by a selector as a
/// repeated field of the item type. Keep the contract itself intact for
/// validation (including minItems and maxItems) and streaming.
pub(crate) fn repeated_key_type(ty: &Type, arena: &mut Vec<Arc<Type>>) -> Arc<Type> {
    use lina_value::TypeReference;
    fn project(
        ty: &mut Type,
        seen: &mut HashMap<*const Type, Arc<TypeReference>>,
        arena: &mut Vec<Arc<Type>>,
    ) {
        match ty {
            Type::Named { target, .. } | Type::WithMetadata { ty: target, .. } => {
                project(target, seen, arena)
            }
            Type::Object(object) => {
                for field in object.fields.make_mut() {
                    let item = match &*field.value.resolved() {
                        Type::Array(item) => Some((**item).clone()),
                        _ => None,
                    };
                    if let Some(item) = item {
                        field.value = item;
                        field.repeated = true;
                    }
                    project(&mut field.value, seen, arena);
                }
            }
            Type::Union(members) | Type::Intersection(members) => {
                for member in members {
                    project(member, seen, arena);
                }
            }
            Type::Reference(reference) => {
                let Some(target) = reference.target() else {
                    return;
                };
                let id = Arc::as_ptr(&target);
                if let Some(known) = seen.get(&id) {
                    *reference = known.clone();
                } else {
                    *reference = Arc::new(TypeReference::new(reference.name.clone()));
                    seen.insert(id, reference.clone());
                    let mut view = (*target).clone();
                    crate::stdlib::util::with_stack(|| project(&mut view, seen, arena));
                    let view = Arc::new(view);
                    reference.set(&view);
                    arena.push(view);
                }
            }
            _ => {}
        }
    }
    let mut view = ty.clone();
    project(&mut view, &mut HashMap::new(), arena);
    Arc::new(view)
}

/// Why a value read as `shape` can never have the declared type `ty`, such
/// as an object type for a CSV field, which is always text; `None` when
/// it can. `format` names the format in the message.
pub fn shape_problem(ty: &Type, shape: Shape, format: &str) -> Option<String> {
    match shape {
        Shape::Table => {
            let Some(row) = array_item(ty) else {
                return Some(format!(
                    "{format} is read as an array of rows, but the declared type is {}",
                    ty.name()
                ));
            };
            object_problem(&row, format, false)
        }
        Shape::Pairs => object_problem(ty, format, true),
        Shape::Markup => (!can_be_object(ty)).then(|| {
            format!(
                "{format} is read as an object of elements, but the declared type is {}",
                ty.name()
            )
        }),
        Shape::Text => (!reads_text(ty)).then(|| {
            format!(
                "{format} is read as text, which cannot be read as {}",
                ty.name()
            )
        }),
    }
}

/// The fields of an object type that a text value cannot be read as.
fn object_problem(ty: &Type, format: &str, repeats: bool) -> Option<String> {
    let resolved = ty.resolved();
    let fields = match &*resolved {
        Type::Object(object) => object.fields.as_ref(),
        Type::Any | Type::Parameter(_) => return None,
        _ if can_be_object(&resolved) => return None,
        _ => {
            return Some(format!(
                "{format} is read as an object of text values, but the declared type is {}",
                ty.name()
            ));
        }
    };
    for field in fields {
        let readable = reads_text(&field.value)
            || (repeats && array_item(&field.value).is_some_and(|item| reads_text(&item)));
        if !readable {
            let name = field.name.as_deref().unwrap_or("_");
            return Some(format!(
                "the field `{name}` is declared as {ty}, but {format} values are text and cannot be read as {ty}",
                ty = field.value.name()
            ));
        }
    }
    None
}

/// The item type of an array type, or of the array member of a union.
fn array_item(ty: &Type) -> Option<Type> {
    match &*ty.resolved() {
        Type::Array(item) => Some((**item).clone()),
        Type::Any | Type::Parameter(_) => Some(Type::Any),
        Type::Union(members) => members.iter().find_map(array_item),
        _ => None,
    }
}

fn can_be_object(ty: &Type) -> bool {
    match &*ty.resolved() {
        Type::Object(_) | Type::Any | Type::Parameter(_) => true,
        Type::Union(members) => members.iter().any(can_be_object),
        Type::Intersection(members) => members.iter().all(can_be_object),
        _ => false,
    }
}

/// Whether text can be read as the type: a scalar type, a literal, or a
/// union with one.
fn reads_text(ty: &Type) -> bool {
    match &*ty.resolved() {
        Type::Object(_)
        | Type::Array(_)
        | Type::Function(_)
        | Type::Type(_)
        | Type::Nothing
        | Type::Range
        | Type::Namespace => false,
        Type::Literal(value) => !matches!(value.plain(), Value::Array(_) | Value::Object(_)),
        Type::Union(members) => members.iter().any(reads_text),
        Type::Intersection(members) => members.iter().all(reads_text),
        _ => true,
    }
}

/// A numeric facet: its name, when the comparison of the value with the
/// bound violates it, and how the message says so.
type Bound = (&'static str, fn(std::cmp::Ordering) -> bool, &'static str);

/// What checking changed: the value read as its type, and the key it sits
/// under with its attributes read as their types. `None` keeps the
/// original.
#[derive(Default)]
struct Fix {
    value: Option<Value>,
    key: Option<Key>,
}

impl Fix {
    fn value(value: Value) -> Fix {
        Fix {
            value: Some(value),
            key: None,
        }
    }

    fn save(self, index: usize, fixes: &mut Vec<(usize, Fix)>) {
        if self.value.is_some() || self.key.is_some() {
            fixes.push((index, self));
        }
    }

    /// `next`, found on the value this fix gives, on top of this fix.
    fn then(&mut self, next: Fix) {
        if next.value.is_some() {
            self.value = next.value;
        }
        if next.key.is_some() {
            self.key = next.key;
        }
    }
}

/// Checks one input, including a stream of records. A checker's pattern
/// cache lasts only for this input and is never shared between runs.
#[derive(Default)]
pub struct Checker {
    parts: Option<PartSource>,
    /// Each pattern is compiled once for all entries of this input.
    patterns: HashMap<Arc<str>, lina_value::Pattern>,
}

impl Checker {
    pub fn new(parts: Option<PartSource>) -> Self {
        Checker {
            parts,
            ..Checker::default()
        }
    }

    /// As [`conform`], reusing patterns for subsequent records.
    pub fn conform(
        &mut self,
        value: &Value,
        ty: &Type,
        source: Source,
    ) -> Result<Value, Violation> {
        match self.check(value, ty, None, 0, source) {
            Ok(fix) => Ok(fix.value.unwrap_or_else(|| value.clone())),
            Err(violation) => {
                // A whole text input, such as a plain text file, usually ends
                // with a line break: `42\n` reads as the Number `42`. Only one
                // trailing line break is dropped, and only when the text does
                // not read as the type with it.
                if source == Source::Text
                    && let Value::String(text) = value.plain()
                    && let Some(stripped) = text
                        .strip_suffix("\r\n")
                        .or_else(|| text.strip_suffix('\n'))
                {
                    let mut trimmed = Value::from(stripped);
                    if let Some(metadata) = value.metadata() {
                        trimmed = trimmed.with_metadata(metadata.clone());
                    }
                    if let Ok(fix) = self.check(&trimmed, ty, None, 0, source) {
                        return Ok(fix.value.unwrap_or(trimmed));
                    }
                }
                Err(violation)
            }
        }
    }

    fn fail(&self, message: impl Into<String>) -> Violation {
        Violation {
            path: String::new(),
            message: message.into(),
            help: None,
        }
    }

    /// A field that is not declared `name*: T` but appears `count` times.
    fn repeated(&self, name: &str, count: usize) -> Violation {
        self.fail(format!("the field `{name}` appears {count} times"))
            .with_help(format!(
                "a declared field appears once; declare it `{name}*: T` when the key may repeat"
            ))
    }

    fn mismatch(&self, ty: &Type, value: &Value) -> Violation {
        self.fail(format!("expected {}, got {}", ty.name(), describe(value)))
    }

    /// `key` is the key the value sits under, which holds its attributes.
    fn check(
        &mut self,
        value: &Value,
        ty: &Type,
        key: Option<&Key>,
        type_depth: usize,
        source: Source,
    ) -> Result<Fix, Violation> {
        // Count only consecutive type steps at the same value. An
        // array item or field starts again at zero. A recursive #text
        // declaration, for instance, need not descend into the input.
        if type_depth > 512 {
            return Err(self.fail("the declared type does not reach a value within 512 levels"));
        }
        crate::stdlib::util::with_stack(|| self.check_value(value, ty, key, type_depth, source))
    }

    fn check_value(
        &mut self,
        value: &Value,
        ty: &Type,
        key: Option<&Key>,
        type_depth: usize,
        source: Source,
    ) -> Result<Fix, Violation> {
        // The content of a multipart part has the source of its format.
        let source = match (source, self.parts, value.metadata()) {
            (Source::Text, Some(parts), Some(metadata)) => match metadata.get("mimeType") {
                Some(Value::String(mime)) => parts(mime),
                _ => source,
            },
            _ => source,
        };
        let facets = ty.metadata_view();
        let resolved = ty.resolved();
        let plain = value.plain();
        let fix = match &*resolved {
            Type::Any | Type::Parameter(_) => Fix::default(),
            Type::Nothing => return Err(self.fail("no value is allowed here")),
            Type::Union(members) => {
                return self.union(value, ty, members, key, type_depth, source, &facets);
            }
            Type::Intersection(members) => {
                let mut fix = Fix::default();
                for member in members {
                    let current = fix.value.clone().unwrap_or_else(|| value.clone());
                    let current_key = fix.key.clone().or_else(|| key.cloned());
                    let next = self.check(
                        &current,
                        member,
                        current_key.as_ref(),
                        type_depth.saturating_add(1),
                        source,
                    )?;
                    fix.then(next);
                }
                fix
            }
            Type::Literal(expected) => {
                if expected.op_equals(plain) {
                    Fix::default()
                } else if source == Source::Text
                    && matches!(plain, Value::String(_))
                    && coerce::convert(plain, &kind_of(expected))
                        .is_ok_and(|converted| converted.op_equals(expected))
                {
                    Fix::value(expected.clone())
                } else {
                    return Err(self.fail(format!(
                        "expected {}, got {}",
                        describe(expected),
                        describe(value)
                    )));
                }
            }
            Type::Null => {
                if plain.is_null() {
                    Fix::default()
                } else if source == Source::Text && is_empty_text(plain) {
                    Fix::value(Value::Null)
                } else {
                    return Err(self.mismatch(&resolved, value));
                }
            }
            Type::Array(item) => match plain {
                Value::Array(items) => {
                    let mut fixed: Option<Vec<Value>> = None;
                    for (index, element) in items.iter().enumerate() {
                        let fix = self
                            .check(element, item, None, 0, source)
                            .map_err(|error| error.under(&format!("[{index}]")))?;
                        if let Some(new) = fix.value {
                            let all = fixed.get_or_insert_with(|| items.to_vec());
                            if let Some(slot) = all.get_mut(index) {
                                *slot = new;
                            }
                        }
                    }
                    Fix {
                        value: fixed.map(|items| rewrap(value, Value::array(items))),
                        key: None,
                    }
                }
                Value::Range(_) if crate::typecheck::takes_numbers(item) => Fix::default(),
                _ => return Err(self.mismatch(&resolved, value)),
            },
            Type::Object(object) => self.object(value, object, key, type_depth, source)?,
            Type::String | Type::Key => {
                if !matches!(plain, Value::String(_) | Value::Key(_)) {
                    return Err(self.mismatch(&resolved, value));
                }
                Fix::default()
            }
            other => self.scalar(value, ty, other, source)?,
        };
        self.facets(fix.value.as_ref().unwrap_or(value), &facets)?;
        Ok(fix)
    }

    /// Numbers, Booleans, dates, periods and the other scalars: the value,
    /// or for a text source, text that reads as one.
    fn scalar(
        &self,
        value: &Value,
        declared: &Type,
        resolved: &Type,
        source: Source,
    ) -> Result<Fix, Violation> {
        let plain = value.plain();
        if crate::typecheck::conforms(plain, resolved) {
            return Ok(Fix::default());
        }
        let name = resolved.name();
        let empty = |checker: &Checker| {
            checker
                .fail(format!("the value is empty, and {name} does not take null"))
                .with_help(format!(
                    "declare the type as `{name} | Null` to read empty values as null"
                ))
        };
        // An empty XML element reads as null.
        if source == Source::Text && plain.is_null() {
            return Err(empty(self));
        }
        let Value::String(text) = plain else {
            return Err(self.mismatch(resolved, value));
        };
        if source == Source::Typed {
            return Err(self.mismatch(resolved, value).with_help(format!(
                "the input's format has typed values, so its text is not read as {name}; the data must hold a {name} here"
            )));
        }
        if text.is_empty() {
            return Err(empty(self));
        }
        match coerce::convert_declared(value, declared) {
            Ok(converted) => Ok(Fix::value(rewrap(value, converted))),
            Err(error) => {
                let shown = match declared {
                    Type::Named { name, .. } => name.to_string(),
                    _ => name.clone(),
                };
                let how = match resolved {
                    Type::Number => {
                        "numbers are read as in Lina, such as `12`, `-3.5` or `1.2e3`; give the type a `format` for others, as in `Number {format: \"#,##0.00\"}`"
                    }
                    Type::Boolean => "a Boolean is the text `true` or `false`",
                    Type::Date
                    | Type::DateTime
                    | Type::LocalDateTime
                    | Type::Time
                    | Type::LocalTime => {
                        "dates and times are read in ISO 8601, such as `2024-05-01`; give the type a `format` for others, as in `Date {format: \"dd.MM.yyyy\"}`"
                    }
                    Type::Period => "a Period is written as `P1Y2M3D` or `PT4H5M6S`",
                    _ => "",
                };
                let help = if how.is_empty() {
                    format!("the text is read as `as {shown}` reads it")
                } else {
                    format!("the text is read as `as {shown}` reads it: {how}")
                };
                Err(self.fail(error.message).with_help(help))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn union(
        &mut self,
        value: &Value,
        ty: &Type,
        members: &[Type],
        key: Option<&Key>,
        type_depth: usize,
        source: Source,
        facets: &Object,
    ) -> Result<Fix, Violation> {
        // The first member the value already has, as for `as`; else, for
        // a text source, the first member its text reads as.
        let passes: &[Source] = match source {
            Source::Text => &[Source::Typed, Source::Text],
            Source::Typed => &[Source::Typed],
        };
        let exclusive = matches!(facets.get("oneOf"), Some(Value::Bool(true)));
        let mut first = None;
        for pass in passes {
            let mut matched = None;
            for member in members {
                // A failed literal test is cheap. Avoid constructing a
                // diagnostic that the union would immediately discard.
                if let Type::Literal(expected) = member
                    && (*pass == Source::Typed || !matches!(value.plain(), Value::String(_)))
                    && (*pass != source || first.is_some())
                    && !expected.op_equals(value.plain())
                {
                    continue;
                }
                match self.check(value, member, key, type_depth.saturating_add(1), *pass) {
                    Ok(fix) => {
                        if matched.is_some() {
                            return Err(
                                self.fail("the value matches more than one schema in `oneOf`")
                            );
                        }
                        matched = Some(fix);
                        if !exclusive {
                            break;
                        }
                    }
                    Err(violation) => {
                        if *pass == source {
                            first.get_or_insert(violation);
                        }
                    }
                }
            }
            if let Some(fix) = matched {
                self.facets(fix.value.as_ref().unwrap_or(value), facets)?;
                return Ok(fix);
            }
        }
        // A single structured member explains more than the union.
        let structured = members
            .iter()
            .filter(|member| !matches!(&*member.resolved(), Type::Null))
            .count()
            == 1;
        Err(match first {
            Some(violation) if structured && !value.is_null() => violation,
            _ => self.mismatch(ty, value),
        })
    }

    fn object(
        &mut self,
        value: &Value,
        object: &ObjectType,
        key: Option<&Key>,
        type_depth: usize,
        source: Source,
    ) -> Result<Fix, Violation> {
        let plain = value.plain();
        // Attributes of `key` read as their types.
        let mut attributes = Vec::new();
        let Value::Object(entries) = plain else {
            // An XML element with attributes and text, such as
            // `<note lang="en">hello</note>` for `{ "@lang": String, "#text": String }`.
            let markup = !object.fields.is_empty()
                && object.fields.iter().all(|field| {
                    field
                        .name
                        .as_deref()
                        .is_some_and(|name| name.starts_with('@') || name == "#text")
                });
            if !markup {
                return Err(self.fail(format!("expected an object, got {}", describe(value))));
            }
            let mut fix = Fix::default();
            for field in object.fields.iter() {
                let name = field.name.as_deref().unwrap_or_default();
                if name == "#text" {
                    let result = self.check(
                        value,
                        &field.value,
                        None,
                        type_depth.saturating_add(1),
                        source,
                    );
                    fix.then(result.map_err(|error| error.under(".#text"))?);
                } else {
                    let attribute = name.trim_start_matches('@');
                    if let Some(read) = self.attribute(key, attribute, field, source)? {
                        attributes.push((attribute.to_owned(), read));
                    }
                }
            }
            fix.key = with_attributes(key, attributes);
            return Ok(fix);
        };
        let mut fixes: Vec<(usize, Fix)> = Vec::new();
        let aligned = crate::typecheck::aligned(entries, object);
        for (index, field) in object.fields.iter().enumerate() {
            let Some(name) = field.name.as_deref() else {
                let applies = crate::typecheck::wildcard(object, field);
                for (index, (entry_key, entry)) in entries.iter().enumerate() {
                    if !applies(&entry_key.name) {
                        continue;
                    }
                    let fix = self
                        .check(entry, &field.value, Some(entry_key), 0, source)
                        .map_err(|error| error.under(&format!(".{}", entry_key.name)))?;
                    fix.save(index, &mut fixes);
                }
                continue;
            };
            if let Some(attribute) = name.strip_prefix('@') {
                if let Some(read) = self.attribute(key, attribute, field, source)? {
                    attributes.push((attribute.to_owned(), read));
                }
                continue;
            }
            let mut repeated = Vec::new();
            let first;
            let indexes = if aligned {
                std::slice::from_ref(&index)
            } else {
                let mut found = entries.matching(name, None).map(|(index, _)| index);
                let Some(i) = found.next() else {
                    if field.optional {
                        continue;
                    }
                    return Err(self.fail(format!("the required field `{name}` is missing")));
                };
                first = i;
                if let Some(second) = found.next() {
                    repeated.extend([first, second]);
                    repeated.extend(found);
                    repeated.as_slice()
                } else {
                    std::slice::from_ref(&first)
                }
            };
            self.field(entries, indexes, field, name, source, &mut fixes)
                .map_err(|error| error.under(&format!(".{name}")))?;
        }
        if !aligned && let Some(entry_key) = crate::typecheck::unexpected_key(entries, object) {
            return Err(self.fail(format!("the field `{}` is not allowed", entry_key.name)));
        }
        let value = if fixes.is_empty() {
            None
        } else {
            let mut all = entries.to_entries();
            for (index, fix) in fixes {
                if let Some(entry) = all.get_mut(index) {
                    if let Some(new_key) = fix.key {
                        entry.0 = new_key;
                    }
                    if let Some(new_value) = fix.value {
                        entry.1 = new_value;
                    }
                }
            }
            Some(rewrap(value, Value::Object(Object::from_entries(all))))
        };
        Ok(Fix {
            value,
            key: with_attributes(key, attributes),
        })
    }

    /// The entries of `object` at the positions `found`, all named `name`,
    /// against the declared field.
    fn field(
        &mut self,
        object: &Object,
        found: &[usize],
        field: &FieldType,
        name: &str,
        source: Source,
        fixes: &mut Vec<(usize, Fix)>,
    ) -> Result<(), Violation> {
        let entries = object.entries();
        let resolved = field.value.resolved();
        // Repeated XML elements can supply an array. Typed formats
        // require one array value in a single entry.
        if let Type::Array(item) = &*resolved
            && !matches!(found, [i] if entries.get(*i).is_some_and(|(_, v)| v.items().is_some()))
        {
            if source == Source::Typed {
                return Err(match found {
                    [i] => match entries.get(*i) {
                        Some((_, value)) => self.mismatch(&field.value, value),
                        None => self.fail(format!("expected {}", field.value.name())),
                    },
                    _ => self.repeated(name, found.len()),
                });
            }
            let facets = field.value.metadata_view();
            let mut items = (!facets.is_empty()).then(|| Vec::with_capacity(found.len()));
            for (position, &index) in found.iter().enumerate() {
                let Some((entry_key, value)) = entries.get(index) else {
                    continue;
                };
                let fix = self
                    .entry(entry_key, value, field, item, source)
                    .map_err(|error| error.under(&format!("[{position}]")))?;
                if let Some(items) = &mut items {
                    items.push(fix.value.clone().unwrap_or_else(|| value.clone()));
                }
                fix.save(index, fixes);
            }
            if let Some(items) = items {
                self.facets(&Value::array(items), &facets)?;
            }
            return Ok(());
        }
        if !field.repeated && found.len() > 1 {
            return Err(self.repeated(name, found.len()));
        }
        for (position, &index) in found.iter().enumerate() {
            let Some((entry_key, value)) = entries.get(index) else {
                continue;
            };
            let fix = self
                .entry(entry_key, value, field, &field.value, source)
                .map_err(|error| {
                    if field.repeated {
                        error.under(&format!("[{position}]"))
                    } else {
                        error
                    }
                })?;
            fix.save(index, fixes);
        }
        Ok(())
    }

    /// One entry of a declared field, with the value type `ty`: the
    /// value, and the attributes the field declares with `key @(…)`.
    fn entry(
        &mut self,
        key: &Key,
        value: &Value,
        field: &FieldType,
        ty: &Type,
        source: Source,
    ) -> Result<Fix, Violation> {
        let mut fix = self.optional(value, ty, field.optional, source, |checker| {
            checker.check(value, ty, Some(key), 0, source)
        })?;
        let mut attributes = Vec::new();
        for attribute in &field.attributes {
            let Some(name) = attribute.name.as_deref() else {
                continue;
            };
            let current = fix.key.clone().unwrap_or_else(|| key.clone());
            if let Some(read) = self.attribute(Some(&current), name, attribute, source)? {
                attributes.push((name.to_owned(), read));
            }
        }
        if !attributes.is_empty() {
            let current = fix.key.clone().unwrap_or_else(|| key.clone());
            fix.key = with_attributes(Some(&current), attributes);
        }
        Ok(fix)
    }

    /// Empty text (or the null of an empty XML element) in an optional
    /// field of a text source is `null`, unless the type takes the text
    /// itself; else `check`.
    fn optional(
        &mut self,
        value: &Value,
        ty: &Type,
        optional: bool,
        source: Source,
        check: impl FnOnce(&mut Checker) -> Result<Fix, Violation>,
    ) -> Result<Fix, Violation> {
        let plain = value.plain();
        if optional && source == Source::Text && (is_empty_text(plain) || plain.is_null()) {
            let mut strict = Checker::default();
            if strict.check(value, ty, None, 0, Source::Typed).is_err() {
                return Ok(if plain.is_null() {
                    Fix::default()
                } else {
                    Fix::value(Value::Null)
                });
            }
        }
        check(self)
    }

    /// The attribute `name` of `key`, declared by `field`: its value read
    /// as the declared type, when that changed it.
    fn attribute(
        &mut self,
        key: Option<&Key>,
        name: &str,
        field: &FieldType,
        source: Source,
    ) -> Result<Option<Value>, Violation> {
        let value = key
            .and_then(|key| key.attributes.as_ref())
            .and_then(|attributes| attributes.get(name))
            .cloned();
        let result = match value {
            Some(value) => self
                .optional(&value, &field.value, field.optional, source, |checker| {
                    checker.check(&value, &field.value, None, 0, source)
                })
                .map(|fix| fix.value),
            None if field.optional || accepts_null(&field.value) => Ok(None),
            None => Err(self.fail(format!("the required attribute `{name}` is missing"))),
        };
        result.map_err(|error| error.under(&format!(".@{name}")))
    }

    /// Constraints from external schemas, kept as type metadata.
    fn facets(&mut self, value: &Value, facets: &Object) -> Result<(), Violation> {
        if facets.is_empty() {
            return Ok(());
        }
        let number = |name: &str| match facets.get(name) {
            Some(Value::Number(number)) => Some(number.clone()),
            _ => None,
        };
        let plain = value.plain();
        let text = match plain {
            Value::String(text) => Some(&**text),
            Value::Key(key) => Some(&*key.name),
            _ => None,
        };
        if let Some(text) = text {
            let length = std::cell::LazyCell::new(|| Number::from_i64(text.chars().count() as i64));
            if let Some(min) = number("minLength")
                && length.cmp_value(&min).is_lt()
            {
                return Err(self.fail(format!(
                    "{} is shorter than {} characters",
                    describe(value),
                    min.to_canonical_string()
                )));
            }
            if let Some(max) = number("maxLength")
                && length.cmp_value(&max).is_gt()
            {
                return Err(self.fail(format!(
                    "{} is longer than {} characters",
                    describe(value),
                    max.to_canonical_string()
                )));
            }
            if let Some(Value::String(pattern)) = facets.get("pattern") {
                if !self.patterns.contains_key(pattern) {
                    let regex = lina_value::Pattern::new(pattern).map_err(|error| {
                        self.fail(format!("invalid schema pattern /{pattern}/: {error}"))
                    })?;
                    self.patterns.insert(pattern.clone(), regex);
                }
                if let Some(regex) = self.patterns.get(pattern)
                    && !regex
                        .is_match(text)
                        .map_err(|_| self.fail("the schema pattern exceeded its match limit"))?
                {
                    return Err(
                        self.fail(format!("{} does not match /{pattern}/", describe(value)))
                    );
                }
            }
        }
        if let Value::Number(actual) = plain {
            let bounds: [Bound; 4] = [
                ("minimum", |ordering| ordering.is_lt(), "less than"),
                ("maximum", |ordering| ordering.is_gt(), "greater than"),
                (
                    "exclusiveMinimum",
                    |ordering| ordering.is_le(),
                    "not greater than",
                ),
                (
                    "exclusiveMaximum",
                    |ordering| ordering.is_ge(),
                    "not less than",
                ),
            ];
            for (name, violates, wording) in bounds {
                if let Some(bound) = number(name)
                    && violates(actual.cmp_value(&bound))
                {
                    return Err(self.fail(format!(
                        "{} is {wording} {}",
                        actual.to_canonical_string(),
                        bound.to_canonical_string()
                    )));
                }
            }
            if matches!(facets.get("integer"), Some(Value::Bool(true))) && !actual.is_integer() {
                return Err(self.fail(format!(
                    "{} is not an integer",
                    actual.to_canonical_string()
                )));
            }
            if let Some(step) = number("multipleOf")
                && !actual.rem(&step).is_ok_and(|rem| rem.is_zero())
            {
                return Err(self.fail(format!(
                    "{} is not a multiple of {}",
                    actual.to_canonical_string(),
                    step.to_canonical_string()
                )));
            }
        }
        if let Value::Object(object) = plain {
            let count = Number::from_usize(object.len());
            if let Some(min) = number("minProperties")
                && count.cmp_value(&min).is_lt()
            {
                return Err(self.fail(format!(
                    "expected at least {} properties, got {}",
                    min.to_canonical_string(),
                    object.len()
                )));
            }
            if let Some(max) = number("maxProperties")
                && count.cmp_value(&max).is_gt()
            {
                return Err(self.fail(format!(
                    "expected at most {} properties, got {}",
                    max.to_canonical_string(),
                    object.len()
                )));
            }
        }
        if let Value::Array(items) = plain {
            if matches!(facets.get("uniqueItems"), Some(Value::Bool(true))) {
                // Cached regex state cannot affect value equality or hashing.
                #[allow(clippy::mutable_key_type)]
                let mut seen = std::collections::HashSet::new();
                for (index, item) in items.iter().enumerate() {
                    if !seen.insert(crate::ops::Equal(item.clone())) {
                        return Err(self.fail(format!("the item at index {index} is not unique")));
                    }
                }
            }
            let count = Number::from_i64(items.len() as i64);
            if let Some(min) = number("minItems")
                && count.cmp_value(&min).is_lt()
            {
                return Err(self.fail(format!(
                    "expected at least {} items, got {}",
                    min.to_canonical_string(),
                    items.len()
                )));
            }
            if let Some(max) = number("maxItems")
                && count.cmp_value(&max).is_gt()
            {
                return Err(self.fail(format!(
                    "expected at most {} items, got {}",
                    max.to_canonical_string(),
                    items.len()
                )));
            }
        }
        Ok(())
    }
}

fn accepts_null(ty: &Type) -> bool {
    match &*ty.resolved() {
        Type::Null | Type::Any => true,
        Type::Union(members) => members.iter().any(accepts_null),
        _ => false,
    }
}

fn is_empty_text(value: &Value) -> bool {
    matches!(value, Value::String(text) if text.is_empty())
}

fn kind_of(value: &Value) -> Type {
    match value.plain() {
        Value::Number(_) => Type::Number,
        Value::Bool(_) => Type::Boolean,
        Value::String(_) => Type::String,
        _ => Type::Any,
    }
}

/// `new` with the metadata of `original` (the encoding and media type of
/// an input or a part, the marks of the XML reader) and the bytes it was
/// read from; metadata of `new` win.
fn rewrap(original: &Value, new: Value) -> Value {
    let new = match original.raw() {
        Some(raw) if new.raw().is_none() => new.with_raw(raw.clone()),
        _ => new,
    };
    let Some(own) = original.metadata() else {
        return new;
    };
    let mut entries = own.to_entries();
    if let Some(added) = new.metadata() {
        for (key, value) in added.iter() {
            entries.retain(|(existing, _)| existing.name != key.name);
            entries.push((key.clone(), value.clone()));
        }
    }
    new.with_metadata(Object::from_entries(entries))
}

/// `key` with the attributes in `read` replaced.
fn with_attributes(key: Option<&Key>, read: Vec<(String, Value)>) -> Option<Key> {
    if read.is_empty() {
        return None;
    }
    let key = key?;
    let entries = key
        .attributes()?
        .iter()
        .map(|(name, value)| {
            let value = read
                .iter()
                .find(|(read_name, _)| *read_name == *name.name)
                .map_or_else(|| value.clone(), |(_, read)| read.clone());
            (name.clone(), value)
        })
        .collect();
    Some(
        key.clone()
            .with_attributes(Attributes::from_entries(entries)),
    )
}

/// A value in a message: scalars as written, structures by type.
fn describe(value: &Value) -> String {
    match value.plain() {
        Value::Null => "null".to_owned(),
        other => crate::stdlib::util::shown(other),
    }
}

#[cfg(test)]
mod tests {
    use lina_value::{Attributes, FieldType, Key, Object, ObjectType, QName, Type, Value};

    use super::{Source, conform, conform_entry, validate};

    fn field(name: &str, value: Type) -> FieldType {
        FieldType {
            name: Some(name.into()),
            optional: false,
            repeated: false,
            value,
            namespace: None,
            attributes: Vec::new(),
        }
    }

    fn object(fields: Vec<FieldType>) -> Type {
        Type::Object(ObjectType {
            fields: fields.into(),
            closed: false,
            ordered: false,
        })
    }

    fn record(entries: &[(&str, Value)]) -> Value {
        Value::Object(Object::from_entries(
            entries
                .iter()
                .map(|(name, value)| (Key::new(*name), value.clone()))
                .collect(),
        ))
    }

    fn text(value: &str) -> Value {
        Value::string(value)
    }

    fn shown(value: &Value) -> String {
        crate::stdlib::util::shown(value)
    }

    #[test]
    fn small_records_agree_with_the_field_rules_for_every_key_order() {
        // Enumerate all records of up to four entries over this alphabet.
        // Derive the answer directly from counts and values, independently
        // of both the declaration index and the runtime lookup algorithm.
        let alphabet = [
            ("a", Value::from(1)),
            ("a", text("one")),
            ("b", text("ok")),
            ("b", Value::from(0)),
            ("other", Value::Null),
        ];
        for flags in 0..8 {
            let (optional, repeated, closed) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
            let mut a = field("a", Type::Number);
            a.optional = optional;
            a.repeated = repeated;
            let ty = Type::Object(ObjectType {
                fields: vec![a, field("b", Type::String)].into(),
                closed,
                ordered: false,
            });
            for len in 0..=4 {
                for mut code in 0..alphabet.len().pow(len) {
                    let entries: Vec<_> = (0..len)
                        .map(|_| {
                            let pair = alphabet[code % alphabet.len()].clone();
                            code /= alphabet.len();
                            pair
                        })
                        .collect();
                    let a = entries.iter().filter(|(k, _)| *k == "a").count();
                    let b = entries.iter().filter(|(k, _)| *k == "b").count();
                    let accepts = (optional || a > 0)
                        && (repeated || a <= 1)
                        && b == 1
                        && entries.iter().all(|(name, val)| match *name {
                            "a" => matches!(val, Value::Number(_)),
                            "b" => matches!(val, Value::String(_)),
                            _ => !closed,
                        });
                    let row = record(&entries);
                    assert_eq!(
                        crate::typecheck::conforms(&row, &ty),
                        accepts,
                        "{row:?} {ty:?}"
                    );
                    assert_eq!(validate(&row, &ty).is_ok(), accepts, "{row:?} {ty:?}");
                }
            }
        }
    }

    #[test]
    fn matching_names_need_the_right_namespace_and_multiplicity() {
        let ns = std::sync::Arc::new(lina_value::Namespace::new("x", "urn:x"));
        let mut x = field("qty", Type::Number);
        x.namespace = Some(ns.clone());
        let ty = object(vec![x]);
        assert!(!crate::typecheck::conforms(
            &record(&[("qty", 1.into())]),
            &ty
        ));
        let name = Key::new("qty").with_namespace(Some(ns));
        let row = Value::Object(Object::from_entries(vec![(name, Value::from(1))]));
        assert!(crate::typecheck::conforms(&row, &ty));
        let double = object(vec![field("qty", Type::Number), field("qty", Type::Number)]);
        let row = record(&[("qty", 1.into()), ("qty", 2.into())]);
        assert!(!crate::typecheck::conforms(&row, &double));
        let error = validate(&row, &double).unwrap_err();
        assert_eq!(error.path, ".qty");
        assert!(error.message.contains("appears 2 times"));
    }

    #[test]
    fn wide_records_keep_the_first_unexpected_key_and_nested_error_path() {
        let fields = (0..48)
            .map(|i| field(&format!("field{i}"), Type::Number))
            .collect();
        let row = Type::Object(ObjectType {
            fields,
            closed: true,
            ordered: false,
        });
        let ty = object(vec![field("rows", Type::Array(Box::new(row)))]);
        let mut entries: Vec<_> = (0..48)
            .rev()
            .map(|i| (Key::new(format!("field{i}")), Value::from(i)))
            .collect();
        let validate_row = |entries: &[(Key, Value)]| {
            let row = Value::Object(Object::from_entries(entries.to_vec()));
            validate(&record(&[("rows", Value::array(vec![row]))]), &ty)
        };
        validate_row(&entries).unwrap();
        entries.extend([(Key::new("z"), Value::Null), (Key::new("a"), Value::Null)]);
        let error = validate_row(&entries).unwrap_err();
        assert_eq!(error.path, ".rows[0]");
        assert_eq!(error.message, "the field `z` is not allowed");
        entries[0].1 = Value::Null;
        let error = validate_row(&entries).unwrap_err();
        assert_eq!(error.path, ".rows[0].field47");
        entries.remove(0);
        let error = validate_row(&entries).unwrap_err();
        assert_eq!(error.path, ".rows[0]");
        assert!(error.message.contains("field47"));
    }

    #[test]
    fn streamed_patterns_are_reused_without_reusing_results_or_errors() {
        let ty = object(vec![field(
            "id",
            Type::WithMetadata {
                ty: Box::new(Type::String),
                metadata: Object::from_entries(vec![(Key::new("pattern"), text("^ORD-[0-9]{6}$"))]),
            },
        )]);
        let mut checker = super::Checker::new(None);
        for id in ["ORD-123456", "X", "ORD-000004", "12"] {
            let value = record(&[("id", text(id))]);
            let checked = checker.conform(&value, &ty, Source::Typed);
            assert_eq!(checked, conform(&value, &ty, Source::Typed, None));
            assert_eq!(checked.is_ok(), id.starts_with("ORD-"));
            if let Err(violation) = checked {
                assert_eq!(violation.path, ".id");
            }
        }
        assert_eq!(checker.patterns.len(), 1);
        assert!(super::Checker::default().patterns.is_empty());
    }

    #[test]
    fn text_is_read_as_the_declared_scalars() {
        let ty = Type::Array(Box::new(object(vec![
            field("qty", Type::Number),
            field("active", Type::Boolean),
            field("day", Type::Date),
            field("zip", Type::String),
        ])));
        let value = Value::array(vec![record(&[
            ("qty", text("3.50")),
            ("active", text("true")),
            ("day", text("2024-05-01")),
            ("zip", text("01234")),
        ])]);
        let read = conform(&value, &ty, Source::Text, None).unwrap();
        let row = read.as_array().unwrap()[0].clone();
        let row = row.as_object().unwrap();
        assert!(matches!(row.get("qty"), Some(Value::Number(_))));
        assert_eq!(row.get("active"), Some(&Value::Bool(true)));
        assert!(matches!(row.get("day"), Some(Value::Date(_))));
        assert_eq!(row.get("zip"), Some(&text("01234")));
        // Already read: reading again changes nothing.
        let again = conform(&read, &ty, Source::Text, None).unwrap();
        assert_eq!(shown(&again), shown(&read));
    }

    #[test]
    fn whole_text_drops_one_trailing_line_break() {
        let read = conform(&text("42\n"), &Type::Number, Source::Text, None).unwrap();
        assert_eq!(shown(&read), "42");
        let read = conform(&text("true\r\n"), &Type::Boolean, Source::Text, None).unwrap();
        assert_eq!(read, Value::Bool(true));
        // A String keeps its text, and only one line break goes.
        let read = conform(&text("42\n"), &Type::String, Source::Text, None).unwrap();
        assert_eq!(read, text("42\n"));
        assert!(conform(&text("42\n\n"), &Type::Number, Source::Text, None).is_err());
        assert!(conform(&text("42\n"), &Type::Number, Source::Typed, None).is_err());
    }

    #[test]
    fn typed_sources_keep_text_a_violation() {
        let ty = object(vec![field("qty", Type::Number)]);
        let value = record(&[("qty", text("3"))]);
        let violation = conform(&value, &ty, Source::Typed, None).unwrap_err();
        assert_eq!(violation.path, ".qty");
        assert!(violation.message.contains("expected Number"));
        assert!(violation.help.unwrap().contains("typed values"));
        assert!(validate(&value, &ty).is_err());
        assert!(validate(&record(&[("qty", Value::from(3))]), &ty).is_ok());
    }

    #[test]
    fn empty_text_is_null_only_where_null_is_allowed() {
        let nullable = object(vec![field(
            "qty",
            Type::Union(vec![Type::Number, Type::Null]),
        )]);
        let read = conform(&record(&[("qty", text(""))]), &nullable, Source::Text, None).unwrap();
        assert_eq!(
            read.as_object().unwrap().get("qty"),
            Some(&lina_value::NULL)
        );

        let mut optional = field("qty", Type::Number);
        optional.optional = true;
        let read = conform(
            &record(&[("qty", text(""))]),
            &object(vec![optional]),
            Source::Text,
            None,
        )
        .unwrap();
        assert_eq!(
            read.as_object().unwrap().get("qty"),
            Some(&lina_value::NULL)
        );

        // A String keeps its empty text.
        let mut optional = field("note", Type::String);
        optional.optional = true;
        let read = conform(
            &record(&[("note", text(""))]),
            &object(vec![optional]),
            Source::Text,
            None,
        )
        .unwrap();
        assert_eq!(read.as_object().unwrap().get("note"), Some(&text("")));

        let required = object(vec![field("qty", Type::Number)]);
        let violation =
            conform(&record(&[("qty", text(""))]), &required, Source::Text, None).unwrap_err();
        assert_eq!(violation.path, ".qty");
        assert!(violation.message.contains("empty"), "{}", violation.message);
        assert!(violation.help.unwrap().contains("Number | Null"));
    }

    #[test]
    fn text_that_does_not_read_names_path_and_value() {
        let ty = Type::Array(Box::new(object(vec![field("qty", Type::Number)])));
        let value = Value::array(vec![
            record(&[("qty", text("1"))]),
            record(&[("qty", text("two"))]),
        ]);
        let violation = conform(&value, &ty, Source::Text, None).unwrap_err();
        assert_eq!(violation.path, "[1].qty");
        assert!(
            violation.message.contains("\"two\""),
            "{}",
            violation.message
        );
        assert!(violation.help.unwrap().contains("as Number"));
    }

    #[test]
    fn type_metadata_is_the_format() {
        let day = Type::Named {
            name: "DeDate".into(),
            target: Box::new(Type::WithMetadata {
                ty: Box::new(Type::Date),
                metadata: Object::from_entries(vec![(Key::new("format"), text("dd.MM.yyyy"))]),
            }),
        };
        let read = conform(&text("24.12.2024"), &day, Source::Text, None).unwrap();
        assert!(matches!(read.plain(), Value::Date(_)));
        assert_eq!(
            read.metadata().and_then(|metadata| metadata.get("format")),
            Some(&text("dd.MM.yyyy"))
        );
        let violation = conform(&text("2024-12-24"), &day, Source::Text, None).unwrap_err();
        assert!(violation.help.unwrap().contains("as DeDate"));

        let amount = Type::WithMetadata {
            ty: Box::new(Type::Number),
            metadata: Object::from_entries(vec![(Key::new("format"), text("#,##0.00"))]),
        };
        let read = conform(&text("1,250.50"), &amount, Source::Text, None).unwrap();
        assert_eq!(shown(read.plain()), "1250.5");
    }

    #[test]
    fn unions_prefer_the_member_the_text_already_is() {
        // As with `as`: the text is a String, so a union with String keeps it.
        let either = Type::Union(vec![Type::Number, Type::String]);
        let read = conform(&text("7"), &either, Source::Text, None).unwrap();
        assert_eq!(read, text("7"));
        let either = Type::Union(vec![Type::Boolean, Type::Number]);
        let read = conform(&text("7"), &either, Source::Text, None).unwrap();
        assert_eq!(read, Value::from(7));
        let either = Type::Union(vec![Type::String, Type::Number]);
        let read = conform(&text("7"), &either, Source::Text, None).unwrap();
        assert_eq!(read, text("7"));
        let literal = Type::Union(vec![
            Type::Literal(Value::from(1)),
            Type::Literal(Value::from(2)),
        ]);
        let read = conform(&text("2"), &literal, Source::Text, None).unwrap();
        assert_eq!(read, Value::from(2));
        assert!(conform(&text("3"), &literal, Source::Text, None).is_err());
    }

    #[test]
    fn xml_attributes_and_repeated_elements_are_read() {
        let mut attributes = Attributes::new();
        attributes.push(QName::local("id"), text("7"));
        let line = |qty: &str| record(&[("qty", text(qty))]);
        let order = Value::Object(Object::from_entries(vec![
            (Key::new("line"), line("1")),
            (Key::new("line"), line("2")),
        ]));
        let doc = Value::Object(Object::from_entries(vec![(
            Key::new("order").with_attributes(attributes),
            order,
        )]));
        let mut order_field = field(
            "order",
            object(vec![field(
                "line",
                Type::Array(Box::new(object(vec![field("qty", Type::Number)]))),
            )]),
        );
        order_field.attributes = vec![field("id", Type::Number)];
        let ty = object(vec![order_field]);
        let read = conform(&doc, &ty, Source::Text, None).unwrap();
        let (key, order) = read.as_object().unwrap().entries()[0].clone();
        assert_eq!(key.attributes().unwrap().get("id"), Some(&Value::from(7)));
        let lines = order.as_object().unwrap().get_all("line", None);
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[1].1.as_object().unwrap().get("qty"),
            Some(&Value::from(2))
        );

        // `@name` fields and `#text` of an element with text.
        let mut attributes = Attributes::new();
        attributes.push(QName::local("vip"), text("yes"));
        let key = Key::new("customer").with_attributes(attributes);
        let ty = object(vec![
            field("@vip", Type::Boolean),
            field("#text", Type::String),
        ]);
        let violation =
            conform_entry(&key, &text("Ada"), &ty, Source::Text, ".customer").unwrap_err();
        assert_eq!(violation.path, ".customer.@vip");
    }

    #[test]
    fn multipart_parts_have_the_source_of_their_format() {
        let part = |content: Value, mime: &str| {
            content.with_metadata(Object::from_entries(vec![(
                Key::new("mimeType"),
                text(mime),
            )]))
        };
        let parts = |source: &str, mime: &str| {
            record(&[(
                "parts",
                record(&[("n", record(&[("content", part(text(source), mime))]))]),
            )])
        };
        let ty = object(vec![field(
            "parts",
            object(vec![field(
                "n",
                object(vec![field("content", Type::Number)]),
            )]),
        )]);
        let classify = |mime: &str| match mime {
            "application/json" => Source::Typed,
            _ => Source::Text,
        };
        let read = conform(&parts("5", "text/plain"), &ty, Source::Text, Some(classify)).unwrap();
        let content = read.as_object().unwrap().get("parts").unwrap();
        let content = content.as_object().unwrap().get("n").unwrap();
        let content = content.as_object().unwrap().get("content").unwrap();
        assert!(matches!(content.plain(), Value::Number(_)));
        // Its metadata stay.
        assert!(content.metadata().unwrap().get("mimeType").is_some());
        assert!(
            conform(
                &parts("5", "application/json"),
                &ty,
                Source::Text,
                Some(classify),
            )
            .is_err()
        );
    }
}
