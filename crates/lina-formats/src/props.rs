//! Reader and writer properties, as written after the MIME type in
//! `input` and `output` directives (`output application/json indent=false`).

use std::sync::Arc;

use lina_value::{Number, Value};

use crate::error::{FormatError, Result};
use crate::watch::{Progress, ProgressWatch};

/// The type a property value must have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    Boolean,
    String,
    Number,
    /// Any value; the format checks it itself.
    Any,
}

impl PropertyKind {
    fn name(self) -> &'static str {
        match self {
            PropertyKind::Boolean => "Boolean",
            PropertyKind::String => "String",
            PropertyKind::Number => "Number",
            PropertyKind::Any => "Any",
        }
    }

    fn accepts(self, value: &Value) -> bool {
        match self {
            PropertyKind::Boolean => matches!(value.plain(), Value::Bool(_)),
            PropertyKind::String => matches!(value.plain(), Value::String(_)),
            PropertyKind::Number => matches!(value.plain(), Value::Number(_)),
            PropertyKind::Any => true,
        }
    }
}

/// A property a reader or writer accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertySpec {
    pub name: &'static str,
    pub kind: PropertyKind,
    /// For a String property with a fixed set of values, the values,
    /// matched ignoring ASCII case; empty for any string.
    pub values: &'static [&'static str],
}

impl PropertySpec {
    pub const fn new(name: &'static str, kind: PropertyKind) -> PropertySpec {
        PropertySpec {
            name,
            kind,
            values: &[],
        }
    }

    /// A String property that must be one of `values`.
    pub const fn choice(name: &'static str, values: &'static [&'static str]) -> PropertySpec {
        PropertySpec {
            name,
            kind: PropertyKind::String,
            values,
        }
    }

    pub const fn boolean(name: &'static str) -> PropertySpec {
        PropertySpec::new(name, PropertyKind::Boolean)
    }

    pub const fn string(name: &'static str) -> PropertySpec {
        PropertySpec::new(name, PropertyKind::String)
    }

    pub const fn number(name: &'static str) -> PropertySpec {
        PropertySpec::new(name, PropertyKind::Number)
    }

    pub const fn any(name: &'static str) -> PropertySpec {
        PropertySpec::new(name, PropertyKind::Any)
    }
}

/// Loads the external resources some formats name in a property, such as
/// a flat file schema (`schemaPath`), an Avro schema (`schemaUrl`) or a
/// Protobuf descriptor set (`descriptorUrl`). The host decides where a name
/// may resolve; `lina-formats` itself never touches the file system.
pub trait ResourceLoader: Send + Sync {
    /// The bytes of the resource `name`, exactly as written in the
    /// property (`classpath://schemas/order.ffd`, `schemas/order.ffd`).
    fn load(&self, name: &str) -> Result<Vec<u8>>;
}

/// The largest resource a format loads: 16 MiB.
pub const MAX_RESOURCE_SIZE: usize = 16 * 1024 * 1024;

/// Ordered `(name, value)` pairs from an `input` or `output` directive,
/// and the [`ResourceLoader`] for the resources they name.
#[derive(Clone, Default)]
pub struct Properties {
    entries: Vec<(String, Value)>,
    loader: Option<Arc<dyn ResourceLoader>>,
    /// The deepest nesting the JSON reader accepts, when the host sets
    /// one (see [`Properties::set_max_depth`]).
    max_depth: Option<usize>,
    pub(crate) projection: Option<Arc<[(String, bool)]>>,
    /// An input contract will distinguish empty text from an explicit nil.
    pub(crate) preserve_empty_xml: bool,
    /// What stops a reader or writer as it works, when the host sets it
    /// (see [`Properties::set_watch`]).
    watch: Option<Arc<dyn ProgressWatch>>,
}

impl std::fmt::Debug for Properties {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Properties")
            .field("entries", &self.entries)
            .field("loader", &self.loader.is_some())
            .finish()
    }
}

/// Properties are equal when their entries are; the loader is not
/// compared.
impl PartialEq for Properties {
    fn eq(&self, other: &Properties) -> bool {
        self.entries == other.entries
    }
}

impl Properties {
    pub fn new() -> Properties {
        Properties::default()
    }

    /// Sorted record fields the stream plan observes. True marks an array
    /// used only for its length. Kept private to calls from the runtime.
    #[doc(hidden)]
    pub fn project_json_fields(&mut self, fields: Arc<[(String, bool)]>) {
        debug_assert!(fields.is_sorted());
        self.projection = Some(fields);
    }

    /// Sets the loader for the resources the properties name.
    pub fn set_loader(&mut self, loader: Arc<dyn ResourceLoader>) {
        self.loader = Some(loader);
    }

    /// Sets the deepest nesting of arrays and objects the JSON reader
    /// accepts, instead of [`crate::MAX_DEPTH`]. A host setting, from the
    /// run's limits; scripts cannot set it.
    pub fn set_max_depth(&mut self, depth: usize) {
        self.max_depth = Some(depth);
    }

    /// The JSON reader's depth limit: the host's, or [`crate::MAX_DEPTH`].
    pub fn max_depth(&self) -> usize {
        self.max_depth.unwrap_or(crate::MAX_DEPTH)
    }

    /// Sets the watch every reader calls as it reads and every writer as
    /// its output grows, to stop at a size limit, a deadline or on
    /// cancellation. A host setting; scripts cannot set it.
    pub fn set_watch(&mut self, watch: Arc<dyn ProgressWatch>) {
        self.watch = Some(watch);
    }

    /// Sets the watch of `outer` on these properties, for a part read or
    /// written inside a larger document.
    pub(crate) fn inherit_watch(&mut self, outer: &Properties) {
        self.watch = outer.watch.clone();
    }

    /// A reader's or writer's view of the watch.
    pub(crate) fn progress(&self) -> Progress {
        Progress::new(self.watch.clone())
    }

    /// Leave empty XML elements as empty text for a declared type to
    /// interpret. An explicit `nullValueOn` still decides, and `xsi:nil`
    /// still yields null.
    pub fn preserve_empty_xml(&mut self) {
        self.preserve_empty_xml = true;
    }

    /// Builder form of [`Properties::set_loader`].
    pub fn with_loader(mut self, loader: Arc<dyn ResourceLoader>) -> Properties {
        self.set_loader(loader);
        self
    }

    /// The loader, if one is set.
    pub fn loader(&self) -> Option<&Arc<dyn ResourceLoader>> {
        self.loader.as_ref()
    }

    /// Loads the resource the string property `property` names. Fails when
    /// the property is missing, when no loader is set, or when the
    /// resource is larger than [`MAX_RESOURCE_SIZE`].
    pub fn load_resource(&self, property: &str) -> Result<Vec<u8>> {
        let Some(name) = self.string(property)? else {
            return Err(FormatError::new(format!(
                "the property `{property}` is required"
            )));
        };
        let Some(loader) = &self.loader else {
            return Err(FormatError::new(format!(
                "cannot load `{name}` (the property `{property}`): the host gives no access to resources"
            )));
        };
        let bytes = loader.load(name)?;
        if bytes.len() > MAX_RESOURCE_SIZE {
            return Err(FormatError::new(format!(
                "the resource `{name}` is larger than {MAX_RESOURCE_SIZE} bytes"
            )));
        }
        Ok(bytes)
    }

    /// Adds a property; a later value for the same name wins.
    pub fn push(&mut self, name: impl Into<String>, value: impl Into<Value>) {
        self.entries.push((name.into(), value.into()));
    }

    /// Builder form of [`Properties::push`].
    pub fn with(mut self, name: impl Into<String>, value: impl Into<Value>) -> Properties {
        self.push(name, value);
        self
    }

    /// The value of `name`, the last one if it was given more than once.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.entries
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.plain())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Checks every property against `specs`: unknown names and values of
    /// the wrong type are errors. `role` (`reader` or `writer`) and the
    /// MIME type `mime` name the properties in messages.
    pub fn validate(&self, specs: &[PropertySpec], role: &str, mime: &str) -> Result<()> {
        for (name, value) in &self.entries {
            let Some(spec) = specs.iter().find(|spec| spec.name == name) else {
                let valid: Vec<String> = specs
                    .iter()
                    .map(|spec| format!("`{}`", spec.name))
                    .collect();
                let format = crate::format_name(mime);
                return Err(FormatError::new(if valid.is_empty() {
                    format!("unknown {role} property `{name}` for {format}; it takes no properties")
                } else {
                    format!(
                        "unknown {role} property `{name}` for {format}; known properties are {}",
                        valid.join(", ")
                    )
                }));
            };
            if !spec.kind.accepts(value) {
                return Err(FormatError::new(format!(
                    "{} is not a valid value for the {role} property `{name}`: expected {}",
                    describe_value(value),
                    crate::error::a(spec.kind.name())
                )));
            }
            if let (false, Value::String(text)) = (spec.values.is_empty(), value.plain())
                && !spec
                    .values
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(text))
            {
                let valid: Vec<String> = spec
                    .values
                    .iter()
                    .map(|allowed| format!("`{allowed}`"))
                    .collect();
                return Err(FormatError::new(format!(
                    "`{text}` is not a valid value for the {role} property `{name}`: expected one of {}",
                    valid.join(", ")
                )));
            }
        }
        Ok(())
    }

    /// A [`PropertySpec::choice`] property as the allowed value it matches
    /// (in the spelling of `values`), or `None` when it is absent.
    pub fn choice(&self, name: &str, values: &[&'static str]) -> Result<Option<&'static str>> {
        let Some(text) = self.string(name)? else {
            return Ok(None);
        };
        values
            .iter()
            .find(|allowed| allowed.eq_ignore_ascii_case(text))
            .copied()
            .map(Some)
            .ok_or_else(|| {
                let valid: Vec<String> = values
                    .iter()
                    .map(|allowed| format!("`{allowed}`"))
                    .collect();
                FormatError::new(format!(
                    "`{text}` is not a valid value for the property `{name}`: expected one of {}",
                    valid.join(", ")
                ))
            })
    }

    /// A boolean property, or `None` when it is absent.
    pub fn bool(&self, name: &str) -> Result<Option<bool>> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(other) => Err(type_error(name, "Boolean", other)),
        }
    }

    /// A boolean property with a default.
    pub fn bool_or(&self, name: &str, default: bool) -> Result<bool> {
        Ok(self.bool(name)?.unwrap_or(default))
    }

    /// A string property, or `None` when it is absent.
    pub fn string(&self, name: &str) -> Result<Option<&str>> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(other) => Err(type_error(name, "String", other)),
        }
    }

    /// A number property, or `None` when it is absent.
    pub fn number(&self, name: &str) -> Result<Option<&Number>> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Number(value)) => Ok(Some(value)),
            Some(other) => Err(type_error(name, "Number", other)),
        }
    }

    /// A number property that must be an integer in `i64`, truncating any
    /// fraction.
    pub fn int(&self, name: &str) -> Result<Option<i64>> {
        match self.number(name)? {
            None => Ok(None),
            Some(number) => match number.to_i64() {
                Some(value) => Ok(Some(value)),
                None if number.is_integer() => Err(FormatError::new(format!(
                    "`{}` is out of range for the property `{name}`",
                    number.to_canonical_string()
                ))),
                None => Ok(Some(number.trunc_i64_saturating())),
            },
        }
    }

    /// Parses the property list of a directive, the `k=v, …` text after the
    /// MIME type: `indent=false, skipNullOn="everywhere"`. Values are
    /// `true`, `false`, `null`, numbers and single- or double-quoted
    /// strings with JSON-style escapes.
    pub fn parse(text: &str) -> Result<Properties> {
        let mut parser = DirectiveParser {
            chars: text.char_indices().peekable(),
            text,
        };
        let mut properties = Properties::new();
        parser.skip_space();
        if parser.at_end() {
            return Ok(properties);
        }
        loop {
            parser.skip_space();
            let name = parser.name()?;
            parser.skip_space();
            parser.expect('=')?;
            parser.skip_space();
            let value = parser.value()?;
            properties.push(name, value);
            parser.skip_space();
            if parser.at_end() {
                return Ok(properties);
            }
            parser.expect(',')?;
        }
    }
}

fn type_error(name: &str, expected: &str, value: &Value) -> FormatError {
    FormatError::new(format!(
        "{} is not a valid value for the property `{name}`: expected {}",
        describe_value(value),
        crate::error::a(expected)
    ))
}

/// A property value as messages show it: `` `text` ``, `` `2` ``, `` `true` ``,
/// or its type (`an Array`) for a structured value.
fn describe_value(value: &Value) -> String {
    match value.plain() {
        Value::String(text) => format!("`{text}`"),
        Value::Number(number) => format!("`{}`", number.to_canonical_string()),
        Value::Bool(value) => format!("`{value}`"),
        Value::Null => "`null`".to_owned(),
        other => crate::error::a(other.type_name()),
    }
}

struct DirectiveParser<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    text: &'a str,
}

impl DirectiveParser<'_> {
    fn at_end(&mut self) -> bool {
        self.chars.peek().is_none()
    }

    fn skip_space(&mut self) {
        while self.chars.next_if(|(_, ch)| ch.is_whitespace()).is_some() {}
    }

    fn error(&mut self, what: &str) -> FormatError {
        let found = self.chars.peek().map(|(_, ch)| *ch);
        self.invalid(format!(
            "{}, expected {what}",
            crate::error::unexpected(found)
        ))
    }

    /// An error at the current position with the message `message`.
    fn invalid(&mut self, message: String) -> FormatError {
        let offset = self
            .chars
            .peek()
            .map_or(self.text.len(), |(index, _)| *index);
        FormatError::new(format!("invalid directive properties: {message}"))
            .with_location(crate::Location::Offset(offset as u64))
    }

    fn expect(&mut self, expected: char) -> Result<()> {
        match self.chars.next_if(|(_, ch)| *ch == expected) {
            Some(_) => Ok(()),
            None => Err(self.error(&format!("`{expected}`"))),
        }
    }

    fn name(&mut self) -> Result<String> {
        let mut name = String::new();
        while let Some((_, ch)) = self
            .chars
            .next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_' || *ch == '-' || *ch == '.')
        {
            name.push(ch);
        }
        if name.is_empty() {
            return Err(self.error("a property name"));
        }
        Ok(name)
    }

    fn value(&mut self) -> Result<Value> {
        match self.chars.peek().map(|(_, ch)| *ch) {
            Some(quote @ ('"' | '\'')) => {
                self.chars.next();
                self.string(quote).map(Value::from)
            }
            Some(ch) if ch == '-' || ch.is_ascii_digit() => {
                let mut text = String::new();
                while let Some((_, ch)) = self
                    .chars
                    .next_if(|(_, ch)| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+' | '.'))
                {
                    text.push(ch);
                }
                Number::parse(&text)
                    .map(Value::Number)
                    .ok_or_else(|| self.invalid(format!("`{text}` is not a valid number")))
            }
            Some(ch) if ch.is_alphanumeric() || ch == '_' || ch == '.' => {
                let word = self.name()?;
                match word.as_str() {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    "null" => Ok(Value::Null),
                    _ => Err(self.invalid(format!(
                        "`{word}` is not a valid value; expected `true`, `false`, `null`, a number or a quoted string"
                    ))),
                }
            }
            Some(_) => Err(self.error("a value")),
            None => Err(self.error("a value")),
        }
    }

    fn string(&mut self, quote: char) -> Result<String> {
        let mut out = String::new();
        loop {
            let Some((_, ch)) = self.chars.next() else {
                return Err(self.error("a closing quote"));
            };
            match ch {
                '\\' => {
                    let Some((_, escaped)) = self.chars.next() else {
                        return Err(self.error("an escape"));
                    };
                    match escaped {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' => {
                            let ch = crate::encoding::unicode_escape(|| {
                                self.chars.next().map(|(_, ch)| ch)
                            })
                            .map_err(|error| self.invalid(error.message))?;
                            out.push(ch);
                        }
                        other => out.push(other),
                    }
                }
                ch if ch == quote => return Ok(out),
                ch => out.push(ch),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_directive_properties() {
        let props =
            Properties::parse(r#"indent=false, skipNullOn="everywhere", n = -1.5, s='a\tb'"#)
                .unwrap();
        assert_eq!(props.bool("indent").unwrap(), Some(false));
        assert_eq!(props.string("skipNullOn").unwrap(), Some("everywhere"));
        assert_eq!(
            props.number("n").unwrap().unwrap().to_canonical_string(),
            "-1.5"
        );
        assert_eq!(props.string("s").unwrap(), Some("a\tb"));
        assert!(Properties::parse("").unwrap().is_empty());
        assert!(Properties::parse("indent=false skipNullOn=\"x\"").is_err());
        assert!(Properties::parse("indent=").is_err());
    }

    #[test]
    fn directive_unicode_escapes_must_form_characters() {
        let props = Properties::parse(r#"separator="\uD83C\uDF3F""#).unwrap();
        assert_eq!(props.string("separator").unwrap(), Some("🌿"));
        for value in [
            r"\uD800",
            r"\uD800\u0061",
            r"\uDC00",
            r"\uD800\uDBFF",
            r"\u12zz",
        ] {
            let error = Properties::parse(&format!(r#"separator="{value}""#)).unwrap_err();
            assert!(error.message.contains("escape"), "{error}");
        }
    }

    #[test]
    fn validates_names_and_types() {
        let specs = [PropertySpec::boolean("indent")];
        assert!(
            Properties::new()
                .with("indent", false)
                .validate(&specs, "writer", "application/json")
                .is_ok()
        );
        assert_eq!(
            Properties::new()
                .with("indent", "x")
                .validate(&specs, "writer", "application/json")
                .unwrap_err()
                .message,
            "`x` is not a valid value for the writer property `indent`: expected a Boolean"
        );
        assert_eq!(
            Properties::new()
                .with("indnt", 1i64)
                .validate(&specs, "writer", "application/json")
                .unwrap_err()
                .message,
            "unknown writer property `indnt` for JSON; known properties are `indent`"
        );
    }
}
