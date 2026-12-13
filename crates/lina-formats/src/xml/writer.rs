//! The XML writer.
//!
//! The value must be an object with exactly one key, the root element
//! (null entries are dropped first under `skipNullOn="everywhere"`). Each
//! entry of an object becomes an element named by the key, with the key's
//! namespace and attributes. Values become:
//!
//! - arrays: one element per item, each with the key's attributes; an
//!   empty array is one empty element; an array item that is itself an
//!   array is an error ("cannot write an Array as XML text");
//! - objects: child elements; an empty object is an empty element;
//! - null and `""`: an empty element (`<a/>`, or `<a></a>` with
//!   `inlineCloseOn="none"`); with `writeNilOnNull=true` null gets
//!   `xsi:nil="true"`;
//! - strings with the metadata `{cdata: true}`: a CDATA section;
//! - binaries: base64 text with `xsi:type="xsd:base64Binary"`;
//! - other scalars: their `as String` text (`1E+30`, `2020-01-02`, …).
//!
//! An entry named `__text` (without namespace) writes its value as content
//! of the enclosing element instead of as an element: text for scalars,
//! child elements for objects, each item for arrays. Empty values (null
//! without `writeNilOnNull`, `""`, `[]`, `{}`) are written as an element
//! named `__text`.
//!
//! Layout: the declaration `<?xml version='1.0' encoding='UTF-8'?>` and a
//! newline, also without `indent`, and, when the root value has `docType`
//! metadata, a `<!DOCTYPE …>` come first. With `indent` (the default) every element starts on a new line
//! indented by two spaces per level; an end tag goes on its own line only
//! when the element's last content was a child element. There is no
//! trailing newline.
//!
//! Escaping is the same in text and attribute values, whatever the
//! encoding: `&` and `<` always; `>` everywhere with `escapeGT=true`, and
//! otherwise in text at its start or after `]` (so `]]>` never appears);
//! U+007F to U+009F and every character the output encoding cannot
//! represent as character references. Attribute values also escape `"`,
//! tab, newline and `\r`, which a reader would turn into spaces; text
//! escapes `\r` too unless `escapeCR=false` (a reader turns a raw one into
//! a line feed). Characters XML does not allow (C0 controls other than tab,
//! newline and carriage return, U+FFFE, U+FFFF) are an error; with
//! `onInvalidChar="ignore"` they are dropped from text, and with
//! `onInvalidChar="base64"` text containing them is written as base64.
//!
//! Namespaces are declared on the first element that needs them: element
//! namespaces right after the element name, attribute namespaces just
//! before the attribute. Elements and attributes reuse the most recent
//! non-default prefix bound to their URI, else declare their own prefix;
//! a key in a default namespace (or without namespace under
//! `defaultNamespace`) may also reuse the default namespace, or declares
//! `xmlns`. Under `defaultNamespace` a root element in another default
//! namespace gets the prefix `oldDNS`, attributes without namespace take a
//! prefix bound to the default namespace (declaring it when the default
//! namespace is not bound), and `__text` is an ordinary element. An
//! element without namespace inside a default namespace gets `xmlns=""`,
//! which is not remembered for its descendants.
//!
//! A key without a namespace may hold a prefix (`soap:Envelope`) only when
//! that prefix is bound: by an enclosing namespace the writer declared, or
//! by an `xmlns:soap` attribute of the element or an ancestor, which is
//! written as given. Otherwise the output would not be namespace-correct,
//! and the key is an error.
//!
//! Lina never writes malformed XML: element and attribute names that are
//! not XML names, prefixes that are not bound, duplicate attributes
//! (possible in some namespace corner cases), U+FFFE and U+FFFF, and
//! characters XML does not allow, or the encoding lacks, inside CDATA
//! sections are errors.

use std::collections::{HashMap, HashSet};

use base64::Engine;
use lina_value::{Key, QName, Str, Value};

use super::chars::{XML_NS, XSD_NS, XSI_NS, is_name, is_ncname, is_xml_whitespace};
use crate::encoding::Charset;
use crate::error::{FormatError, Result};
use crate::scalar::scalar_text;
use crate::watch::Progress;

/// What `onInvalidChar` does with characters XML does not allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InvalidChar {
    Error,
    Ignore,
    Base64,
}

#[derive(Clone, Debug)]
pub(crate) struct WriterOptions {
    pub indent: bool,
    pub write_declaration: bool,
    pub double_quote_declaration: bool,
    pub charset: Charset,
    pub escape_gt: bool,
    pub escape_cr: bool,
    pub default_namespace: Option<String>,
    pub inline_close_empty: bool,
    pub invalid_char: InvalidChar,
    pub write_nil_on_null: bool,
    pub skip_null_attributes: bool,
    pub skip_null_elements: bool,
    pub growth: Progress,
}

impl Default for WriterOptions {
    fn default() -> WriterOptions {
        WriterOptions {
            indent: true,
            write_declaration: true,
            double_quote_declaration: false,
            charset: Charset::Utf8,
            escape_gt: false,
            escape_cr: true,
            default_namespace: None,
            inline_close_empty: true,
            invalid_char: InvalidChar::Error,
            write_nil_on_null: false,
            skip_null_attributes: false,
            skip_null_elements: false,
            growth: Progress::default(),
        }
    }
}

/// Where an element's value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// The value of an object entry.
    Value,
    /// An item of an array value.
    Item,
    /// An empty array value.
    EmptyArray,
}

/// Pending work of the writer's traversal.
enum Task<'v> {
    /// The remaining entries of an object.
    Entries(std::slice::Iter<'v, (Key, Value)>, usize),
    /// The remaining items of an array, each an element named by the key.
    Items(&'v Key, std::slice::Iter<'v, Value>, usize),
    /// The remaining items of an array written as content.
    Content(std::slice::Iter<'v, Value>, usize),
    /// Closes the innermost open element.
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    Start,
    Text,
    End,
}

pub(crate) struct XmlWriter {
    options: WriterOptions,
    pub out: String,
    /// Namespace bindings in scope, innermost last.
    scope: Vec<(Str, Str)>,
    /// The URIs bound to each prefix, innermost last.
    bound: HashMap<Str, Vec<Str>>,
    /// For each open element: its qualified name and the scope length
    /// before its declarations.
    open: Vec<(String, usize)>,
    /// The key names of the open elements, for the data path of errors.
    names: Vec<Str>,
    /// The nesting level of the outermost open element with mixed content
    /// (text next to child elements). Nothing inside it is indented, as
    /// indentation would add text to it.
    mixed: Option<usize>,
    /// Qualified names of the attributes of the open start tag.
    attributes: HashSet<String>,
    start_open: bool,
    last: Last,
    root_written: bool,
}

fn coerce_error(value: &Value) -> FormatError {
    let kind = match value.plain() {
        Value::Range(_) => "Array",
        other => other.type_name(),
    };
    FormatError::new(format!(
        "cannot write {} as XML text",
        crate::error::a(kind)
    ))
}

/// True for characters XML 1.0 does not allow, not even as character
/// references: C0 controls other than tab, newline and carriage return,
/// U+FFFE and U+FFFF.
fn is_forbidden(ch: char) -> bool {
    ((ch as u32) < 0x20 && !matches!(ch, '\t' | '\n' | '\r'))
        || matches!(ch, '\u{FFFE}' | '\u{FFFF}')
}

fn invalid_char_error(ch: char) -> FormatError {
    if ch == '\0' {
        FormatError::new("cannot write the character U+0000: it is not allowed in XML")
    } else if (ch as u32) >= 0x20 {
        FormatError::new(format!(
            "cannot write the character U+{:04X}: it is not allowed in XML",
            ch as u32
        ))
    } else {
        FormatError::new(format!(
            "cannot write the control character U+{:04X}: it is not allowed in XML 1.0",
            ch as u32
        ))
    }
}

fn is_cdata(value: &Value) -> bool {
    value
        .metadata()
        .and_then(|metadata| metadata.get("cdata"))
        .is_some_and(|flag| matches!(flag.plain(), Value::Bool(true)))
}

fn push_char_ref(out: &mut String, ch: char) {
    out.push_str(&format!("&#x{:x};", ch as u32));
}

impl XmlWriter {
    pub(crate) fn new(options: WriterOptions) -> XmlWriter {
        let mut writer = XmlWriter {
            options,
            out: String::new(),
            scope: Vec::new(),
            bound: HashMap::new(),
            open: Vec::new(),
            names: Vec::new(),
            mixed: None,
            attributes: HashSet::new(),
            start_open: false,
            last: Last::End,
            root_written: false,
        };
        writer.bind("xml", XML_NS);
        writer.bind("", "");
        writer
    }

    fn can_encode(&self, ch: char) -> bool {
        self.options.charset.can_encode(ch)
    }

    /// The XML declaration, always followed by a newline.
    pub(crate) fn declaration(&mut self) {
        if !self.options.write_declaration {
            return;
        }
        let quote = if self.options.double_quote_declaration {
            '"'
        } else {
            '\''
        };
        let name = self.options.charset.name();
        self.out.push_str(&format!(
            "<?xml version={quote}1.0{quote} encoding={quote}{name}{quote}?>\n"
        ));
    }

    fn doctype(&mut self, doctype: &Value) -> Result<()> {
        let Value::Object(fields) = doctype.plain() else {
            return Err(FormatError::new(format!(
                "cannot write {} as a DOCTYPE declaration: expected an Object",
                crate::error::a(doctype.type_name())
            )));
        };
        let field = |name: &str| -> Result<Option<String>> {
            match fields.get(name).map(Value::plain) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => scalar_text(value)
                    .map(|text| Some(text.into_owned()))
                    .ok_or_else(|| coerce_error(value)),
            }
        };
        let root = field("rootName")?.unwrap_or_default();
        self.out.push_str("<!DOCTYPE ");
        self.out.push_str(&root);
        match (field("publicId")?, field("systemId")?) {
            (Some(public), Some(system)) => {
                self.out
                    .push_str(&format!(" PUBLIC \"{public}\" \"{system}\""));
            }
            (None, Some(system)) => self.out.push_str(&format!(" SYSTEM \"{system}\"")),
            _ => {}
        }
        if let Some(subset) = field("internalSubset")?
            && !subset.is_empty()
        {
            self.out.push_str(" [");
            self.out.push_str(&subset);
            self.out.push(']');
        }
        self.out.push('>');
        if self.options.indent {
            self.out.push('\n');
        }
        Ok(())
    }

    /// Writes a whole document.
    pub(crate) fn document(&mut self, value: &Value) -> Result<()> {
        self.declaration();
        if let Some(doctype) = value
            .metadata()
            .and_then(|metadata| metadata.get("docType"))
            && !doctype.is_null()
        {
            self.doctype(doctype)?;
        }
        match value.plain() {
            Value::Object(object) => self.run(vec![Task::Entries(object.entries().iter(), 1)])?,
            Value::Null => {}
            Value::Array(_) | Value::Range(_) | Value::Function(_) | Value::Binary(_) => {
                return Err(coerce_error(value));
            }
            other => match scalar_text(other) {
                Some(text) => self.text(&text)?,
                None => return Err(coerce_error(other)),
            },
        }
        if !self.root_written {
            return Err(FormatError::new(
                "cannot write an XML document without a root element: expected an Object with one key",
            ));
        }
        Ok(())
    }

    /// Writes one object entry.
    pub(crate) fn entry(&mut self, key: &Key, value: &Value, depth: usize) -> Result<()> {
        let mut tasks = Vec::new();
        self.entry_task(key, value, depth, &mut tasks)?;
        self.run(tasks)
    }

    /// Works through `tasks` until none is left. The traversal keeps its
    /// own stack, so deep values cannot overflow the call stack.
    fn run(&mut self, mut tasks: Vec<Task<'_>>) -> Result<()> {
        while let Some(task) = tasks.pop() {
            self.options.growth.check(self.out.len())?;
            match task {
                Task::Entries(mut entries, depth) => {
                    if let Some((key, value)) = entries.next() {
                        tasks.push(Task::Entries(entries, depth));
                        self.entry_task(key, value, depth, &mut tasks)?;
                    }
                }
                Task::Items(key, mut items, depth) => {
                    if let Some(item) = items.next() {
                        tasks.push(Task::Items(key, items, depth));
                        if matches!(item.plain(), Value::Array(_) | Value::Range(_)) {
                            return Err(coerce_error(item));
                        }
                        // A null item is a null element, which `skipNullOn` drops.
                        if !self.skips_null(key, item) {
                            self.element_task(key, item, depth, Origin::Item, &mut tasks)?;
                        }
                    }
                }
                Task::Content(mut items, depth) => {
                    if let Some(item) = items.next() {
                        tasks.push(Task::Content(items, depth));
                        if matches!(item.plain(), Value::Array(_) | Value::Range(_)) {
                            return Err(coerce_error(item));
                        }
                        self.content_task(item, depth, &mut tasks)?;
                    }
                }
                Task::End => self.end_element(),
            }
        }
        Ok(())
    }

    /// `skipNullOn` drops a null element unless it keeps attributes to
    /// write (`<price tags=""/>`).
    fn skips_null(&self, key: &Key, value: &Value) -> bool {
        self.options.skip_null_elements
            && value.is_null()
            && key.attributes().is_none_or(|attributes| {
                attributes
                    .iter()
                    .all(|(_, value)| self.options.skip_null_attributes && value.is_null())
            })
    }

    fn entry_task<'v>(
        &mut self,
        key: &'v Key,
        value: &'v Value,
        depth: usize,
        tasks: &mut Vec<Task<'v>>,
    ) -> Result<()> {
        if depth > crate::MAX_DEPTH + 1 {
            return Err(crate::depth_error());
        }
        if self.skips_null(key, value) {
            return Ok(());
        }
        // Under `defaultNamespace` every key without namespace is in that
        // namespace, so `__text` is an ordinary element there.
        if &*key.name == "__text"
            && key.namespace_uri().is_empty()
            && self
                .options
                .default_namespace
                .as_deref()
                .is_none_or(str::is_empty)
        {
            let empty = match value.plain() {
                Value::Null => !self.options.write_nil_on_null,
                Value::String(text) => text.is_empty(),
                Value::Array(items) => items.is_empty(),
                Value::Object(object) => object.is_empty(),
                _ => false,
            };
            if !empty {
                return self.content_task(value, depth, tasks);
            }
            // An empty `__text` is an element named `__text` when empty
            // elements close inline, and empty text otherwise.
            if !self.options.inline_close_empty {
                return self.text("");
            }
        }
        if self.skips_null(key, value) {
            return Ok(());
        }
        match value.plain() {
            Value::Array(items) => {
                if items.is_empty() {
                    return self.element_task(
                        key,
                        &lina_value::NULL,
                        depth,
                        Origin::EmptyArray,
                        tasks,
                    );
                }
                tasks.push(Task::Items(key, items.iter(), depth + 1));
                Ok(())
            }
            Value::Range(_) => Err(coerce_error(value)),
            _ => self.element_task(key, value, depth, Origin::Value, tasks),
        }
    }

    /// Writes `value` as content of the open element.
    fn content_task<'v>(
        &mut self,
        value: &'v Value,
        depth: usize,
        tasks: &mut Vec<Task<'v>>,
    ) -> Result<()> {
        if depth > crate::MAX_DEPTH + 1 {
            return Err(crate::depth_error());
        }
        match value.plain() {
            Value::Null => {
                if self.options.write_nil_on_null {
                    self.nil_attribute()?;
                }
                Ok(())
            }
            Value::String(text) if is_cdata(value) => self.cdata(text),
            Value::String(text) => self.string(text),
            Value::Binary(bytes) => self.binary(bytes),
            Value::Object(object) => {
                tasks.push(Task::Entries(object.entries().iter(), depth + 1));
                Ok(())
            }
            Value::Array(items) => {
                tasks.push(Task::Content(items.iter(), depth + 1));
                Ok(())
            }
            Value::Range(_) | Value::Function(_) => Err(coerce_error(value)),
            other => match crate::scalar::formatted_scalar_text(value) {
                Some(text) => self.text(&text),
                None => Err(coerce_error(other)),
            },
        }
    }

    fn element_task<'v>(
        &mut self,
        key: &'v Key,
        value: &'v Value,
        depth: usize,
        origin: Origin,
        tasks: &mut Vec<Task<'v>>,
    ) -> Result<()> {
        if depth > crate::MAX_DEPTH + 1 {
            return Err(crate::depth_error());
        }
        if matches!(
            value.plain(),
            Value::Array(_) | Value::Range(_) | Value::Function(_)
        ) {
            return Err(coerce_error(value));
        }
        self.start_element(key)?;
        if self.mixed.is_none() && self.has_mixed_content(value) {
            self.mixed = Some(self.open.len());
        }
        match value.plain() {
            Value::Null => {
                if self.options.write_nil_on_null && origin != Origin::EmptyArray {
                    self.nil_attribute()?;
                }
            }
            // An empty string closes inline, except as an array item; so
            // does one whose characters `onInvalidChar="ignore"` all drops.
            Value::String(text)
                if origin != Origin::Item
                    && (text.is_empty()
                        || self.options.invalid_char == InvalidChar::Ignore
                            && text.chars().all(is_forbidden)) => {}
            Value::String(text) if is_cdata(value) => self.cdata(text)?,
            Value::String(text) => self.string(text)?,
            Value::Binary(bytes) => self.binary(bytes)?,
            Value::Object(object) if !object.is_empty() => {
                tasks.push(Task::End);
                tasks.push(Task::Entries(object.entries().iter(), depth + 1));
                return Ok(());
            }
            Value::Object(_) => {}
            other => match crate::scalar::formatted_scalar_text(value) {
                Some(text) => self.text(&text)?,
                None => return Err(coerce_error(other)),
            },
        }
        self.end_element();
        Ok(())
    }

    fn newline(&mut self, level: usize) {
        if self.options.indent && self.mixed.is_none() {
            self.out.push('\n');
            for _ in 0..level {
                self.out.push_str("  ");
            }
        }
    }

    fn close_start(&mut self) {
        if self.start_open {
            self.out.push('>');
            self.start_open = false;
            self.attributes.clear();
        }
    }

    fn bind(&mut self, prefix: &str, uri: &str) {
        let prefix = Str::from(prefix);
        let uri = Str::from(uri);
        self.bound
            .entry(prefix.clone())
            .or_default()
            .push(uri.clone());
        self.scope.push((prefix, uri));
    }

    fn unbind_to(&mut self, mark: usize) {
        while self.scope.len() > mark {
            if let Some((prefix, _)) = self.scope.pop()
                && let Some(stack) = self.bound.get_mut(&prefix)
            {
                stack.pop();
            }
        }
    }

    fn bound(&self, prefix: &str) -> Option<&str> {
        self.bound
            .get(prefix)
            .and_then(|stack| stack.last())
            .map(|uri| &**uri)
    }

    /// The most recent prefix bound to `uri` that is not shadowed.
    fn prefix_for(&self, uri: &str, allow_default: bool) -> Option<Str> {
        self.scope
            .iter()
            .rev()
            .filter(|(prefix, bound)| &**bound == uri && (allow_default || !prefix.is_empty()))
            .find(|(prefix, _)| self.bound(prefix) == Some(uri))
            .map(|(prefix, _)| prefix.clone())
    }

    fn add_attribute_name(&mut self, name: &str) -> Result<()> {
        if !self.attributes.insert(name.to_owned()) {
            return Err(FormatError::new(format!(
                "duplicate attribute `{name}` in the element `<{}>`",
                self.open
                    .last()
                    .map(|(open, _)| open.as_str())
                    .unwrap_or_default()
            )));
        }
        Ok(())
    }

    fn declare(&mut self, prefix: &str, uri: &str) -> Result<()> {
        let name = if prefix.is_empty() {
            "xmlns".to_owned()
        } else {
            format!("xmlns:{prefix}")
        };
        self.add_attribute_name(&name)?;
        self.out.push(' ');
        self.out.push_str(&name);
        self.out.push_str("=\"");
        let mut escaped = String::new();
        self.escape_attribute(uri, &mut escaped)?;
        self.out.push_str(&escaped);
        self.out.push('"');
        // An `xmlns=""` undeclaration is not remembered:
        // descendants without namespace repeat it, and descendants in the
        // outer default namespace do not redeclare it.
        if !uri.is_empty() {
            self.bind(prefix, uri);
        }
        Ok(())
    }

    /// Binds the prefixes that `xmlns:p` attributes of an element (without
    /// namespace, written as given) declare, so that names using them are
    /// namespace-correct.
    fn bind_explicit_declarations(&mut self, key: &Key) -> Result<()> {
        let Some(attributes) = key.attributes() else {
            return Ok(());
        };
        for (name, value) in attributes.iter() {
            if name.namespace.as_ref().is_some_and(|ns| !ns.uri.is_empty()) {
                continue;
            }
            let Some(prefix) = name.name.strip_prefix("xmlns:") else {
                continue;
            };
            let uri = match value.plain() {
                Value::String(uri) if !uri.is_empty() && is_ncname(prefix) => uri.clone(),
                _ => {
                    return Err(FormatError::at_path(
                        format!(
                            "cannot write the attribute `{}`: it must bind the prefix to a namespace URI",
                            name.name
                        ),
                        self.data_path(&format!(".@{}", &crate::key_segment(&name.name)[1..])),
                    ));
                }
            };
            self.bind(prefix, &uri);
        }
        Ok(())
    }

    /// The error for a name `prefix:local` without a namespace whose
    /// prefix is not bound: the output would not be namespace-correct.
    /// `path` builds the error's data path, only when there is an error.
    fn check_prefix_bound(
        &self,
        name: &str,
        what: &str,
        path: impl FnOnce() -> String,
    ) -> Result<()> {
        let Some((prefix, local)) = name.split_once(':') else {
            return Ok(());
        };
        if prefix == "xmlns" && what == "attribute" {
            return Ok(());
        }
        if !is_ncname(prefix) || !is_ncname(local) {
            return Err(FormatError::at_path(
                format!("cannot write `{name}` as an XML {what}: it is not a valid qualified name"),
                path(),
            ));
        }
        if self.bound(prefix).is_none_or(str::is_empty) {
            return Err(FormatError::at_path(
                format!(
                    "cannot write `{name}` as an XML {what}: the prefix `{prefix}` is not bound to a namespace; give the key a namespace, or declare the prefix with an `xmlns:{prefix}` attribute"
                ),
                path(),
            ));
        }
        Ok(())
    }

    /// Opens a start tag for `key` with its namespace and attributes.
    fn start_element(&mut self, key: &Key) -> Result<()> {
        let level = self.open.len();
        let mark = self.scope.len();
        if level == 0 {
            if self.root_written {
                return Err(FormatError::new(format!(
                    "cannot write a second root element `<{}>`: an XML document has one root",
                    key.name
                )));
            }
            self.root_written = true;
        }
        let namespace = key
            .namespace
            .as_ref()
            .filter(|namespace| !namespace.uri.is_empty());
        // A key that is not an XML name (`a b`, `1x`, `a<b`) would make
        // the output malformed. A key in a namespace is a local name and
        // takes no colon; a key without one may (`soap:Envelope`).
        let valid = if namespace.is_some() {
            is_ncname(&key.name)
        } else {
            is_name(&key.name)
        };
        if !valid {
            return Err(FormatError::at_path(
                format!(
                    "cannot write the key `{}` as an XML element: it is not a valid XML name",
                    key.name
                ),
                self.data_path(&crate::key_segment(&key.name)),
            ));
        }
        self.bind_explicit_declarations(key)?;
        if namespace.is_none() {
            self.check_prefix_bound(&key.name, "element", || {
                self.data_path(&crate::key_segment(&key.name))
            })?;
        }
        // Work out the prefix and the declaration the element needs.
        let mut declaration: Option<(Str, Str)> = None;
        let prefix: Str = match namespace {
            Some(namespace) if !namespace.prefix.is_empty() => {
                if !is_ncname(&namespace.prefix) {
                    return Err(FormatError::new(format!(
                        "`{}` is not a valid XML namespace prefix",
                        namespace.prefix
                    )));
                }
                // The most recent prefix bound to the URI wins over the
                // key's own; only the default namespace does not count.
                match self.prefix_for(&namespace.uri, false) {
                    Some(prefix) => prefix,
                    None => {
                        declaration = Some((namespace.prefix.clone(), namespace.uri.clone()));
                        namespace.prefix.clone()
                    }
                }
            }
            Some(namespace) => match self.options.default_namespace.as_deref() {
                // With `defaultNamespace`, a root element in another
                // default namespace gets the prefix `oldDNS`.
                Some(default)
                    if level == 0 && !default.is_empty() && default != &*namespace.uri =>
                {
                    match self.prefix_for(&namespace.uri, false) {
                        Some(prefix) => prefix,
                        None => {
                            declaration = Some((Str::from("oldDNS"), namespace.uri.clone()));
                            Str::from("oldDNS")
                        }
                    }
                }
                _ => self.prefix_or_default(&namespace.uri, &mut declaration),
            },
            None => match self.options.default_namespace.clone() {
                Some(uri) if !uri.is_empty() => self.prefix_or_default(&uri, &mut declaration),
                _ => {
                    // The `__text` element written for empty text
                    // never undeclares the default namespace.
                    if &*key.name != "__text" && self.bound("").is_some_and(|uri| !uri.is_empty()) {
                        declaration = Some((Str::from(""), Str::from("")));
                    }
                    Str::from("")
                }
            },
        };
        let qname = if prefix.is_empty() {
            key.name.to_string()
        } else {
            format!("{prefix}:{}", key.name)
        };
        self.close_start();
        if level > 0 {
            self.newline(level);
        }
        self.out.push('<');
        self.out.push_str(&qname);
        self.open.push((qname, mark));
        self.names.push(key.name.clone());
        self.start_open = true;
        self.attributes.clear();
        self.last = Last::Start;
        if let Some((prefix, uri)) = declaration {
            self.declare(&prefix, &uri)?;
        }
        if let Some(attributes) = key.attributes() {
            for (name, value) in attributes.iter() {
                if self.options.skip_null_attributes && value.is_null() {
                    continue;
                }
                self.attribute(name, value)?;
            }
        }
        Ok(())
    }

    fn prefix_or_default(&self, uri: &str, declaration: &mut Option<(Str, Str)>) -> Str {
        match self.prefix_for(uri, true) {
            Some(prefix) => prefix,
            None => {
                *declaration = Some((Str::from(""), Str::from(uri)));
                Str::from("")
            }
        }
    }

    fn attribute(&mut self, name: &QName, value: &Value) -> Result<()> {
        // A value that names a qualified type (`xsiType`) carries the
        // namespace of its prefix: `"acme:person" as String {nsPrefix:
        // "acme", nsUri: "…"}`. It is declared first.
        if let Some(metadata) = value.metadata()
            && let (Some(Value::String(prefix)), Some(Value::String(uri))) = (
                metadata.get("nsPrefix").map(Value::plain),
                metadata.get("nsUri").map(Value::plain),
            )
            && is_ncname(prefix)
            && self.bound(prefix) != Some(&**uri)
        {
            let (prefix, uri) = (prefix.to_string(), uri.to_string());
            self.declare(&prefix, &uri)?;
        }
        let namespace = name
            .namespace
            .as_ref()
            .filter(|namespace| !namespace.uri.is_empty());
        let qname = match namespace {
            Some(namespace) => {
                if !is_ncname(&name.name) {
                    return Err(self.attribute_name_error(&name.name));
                }
                // Attributes, unlike elements, reuse any prefix bound to
                // their URI before their own.
                let prefix = match self.prefix_for(&namespace.uri, false) {
                    Some(prefix) => Some(prefix),
                    None if namespace.prefix.is_empty() => None,
                    None => {
                        if !is_ncname(&namespace.prefix) {
                            return Err(FormatError::new(format!(
                                "`{}` is not a valid XML namespace prefix",
                                namespace.prefix
                            )));
                        }
                        self.declare(&namespace.prefix, &namespace.uri)?;
                        Some(namespace.prefix.clone())
                    }
                };
                match prefix {
                    Some(prefix) => format!("{prefix}:{}", name.name),
                    None => name.name.to_string(),
                }
            }
            None => {
                if !is_name(&name.name) {
                    return Err(self.attribute_name_error(&name.name));
                }
                self.check_prefix_bound(&name.name, "attribute", || {
                    self.data_path(&format!(".@{}", &crate::key_segment(&name.name)[1..]))
                })?;
                // Under `defaultNamespace`, attributes without namespace
                // take a prefix bound to it when there is one.
                // Without one, the writer declares the default namespace
                // (once) and writes the attribute unprefixed.
                let prefix = match self.options.default_namespace.clone() {
                    Some(uri) if !uri.is_empty() && is_ncname(&name.name) => {
                        let prefix = self.prefix_for(&uri, false);
                        if prefix.is_none() && self.bound("") != Some(uri.as_str()) {
                            self.declare("", &uri)?;
                        }
                        prefix
                    }
                    _ => None,
                };
                match prefix {
                    Some(prefix) => format!("{prefix}:{}", name.name),
                    None => name.name.to_string(),
                }
            }
        };
        let text = match value.plain() {
            Value::Null => std::borrow::Cow::Borrowed("null"),
            Value::Array(_) | Value::Range(_) | Value::Object(_) | Value::Function(_) => {
                return Err(coerce_error(value));
            }
            // An attribute holds bytes as Base64 text, as element content does.
            Value::Binary(bytes) => {
                std::borrow::Cow::Owned(crate::scalar::binary_text(value, bytes))
            }
            other => scalar_text(other).ok_or_else(|| coerce_error(other))?,
        };
        self.add_attribute_name(&qname)?;
        let mut escaped = String::with_capacity(text.len());
        self.escape_attribute(&text, &mut escaped)?;
        self.out.push(' ');
        self.out.push_str(&qname);
        self.out.push_str("=\"");
        self.out.push_str(&escaped);
        self.out.push('"');
        Ok(())
    }

    fn require_start(&self) -> Result<()> {
        if self.start_open {
            Ok(())
        } else {
            Err(FormatError::new(
                "cannot write a namespace declaration outside a start tag",
            ))
        }
    }

    /// The prefix for the XML Schema instance namespace, declaring `xsi`
    /// when no prefix is bound to it.
    fn xsi_prefix(&mut self) -> Result<Str> {
        match self.prefix_for(XSI_NS, false) {
            Some(prefix) => Ok(prefix),
            None => {
                self.declare("xsi", XSI_NS)?;
                Ok(Str::from("xsi"))
            }
        }
    }

    fn nil_attribute(&mut self) -> Result<()> {
        self.require_start()?;
        let prefix = self.xsi_prefix()?;
        let name = format!("{prefix}:nil");
        self.add_attribute_name(&name)?;
        self.out.push_str(&format!(" {name}=\"true\""));
        Ok(())
    }

    fn binary(&mut self, bytes: &[u8]) -> Result<()> {
        self.require_start()?;
        self.declare("xsd", XSD_NS)?;
        let prefix = self.xsi_prefix()?;
        let name = format!("{prefix}:type");
        self.add_attribute_name(&name)?;
        self.out.push_str(&format!(" {name}=\"xsd:base64Binary\""));
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        self.text(&encoded)
    }

    /// True for an element value whose entries include text (`__text`)
    /// next to child elements.
    fn has_mixed_content(&self, value: &Value) -> bool {
        let Value::Object(object) = value.plain() else {
            return false;
        };
        let is_text = |key: &Key| {
            &*key.name == "__text"
                && key.namespace_uri().is_empty()
                && self
                    .options
                    .default_namespace
                    .as_deref()
                    .is_none_or(str::is_empty)
        };
        // Empty text writes nothing, or an element named `__text`.
        let empty = |value: &Value| match value.plain() {
            Value::Null => !self.options.write_nil_on_null,
            Value::String(text) => text.is_empty(),
            Value::Array(items) => items.is_empty(),
            Value::Object(object) => object.is_empty(),
            _ => false,
        };
        let text = object
            .iter()
            .any(|(key, value)| is_text(key) && !empty(value));
        text && object.keys().any(|key| !is_text(key))
    }

    /// The data path of the open element, followed by `last`.
    fn data_path(&self, last: &str) -> String {
        let mut path: String = self
            .names
            .iter()
            .map(|name| crate::key_segment(name))
            .collect();
        path.push_str(last);
        path
    }

    /// The error for an attribute name that is not an XML name.
    fn attribute_name_error(&self, name: &str) -> FormatError {
        let segment = crate::key_segment(name);
        FormatError::at_path(
            format!("cannot write `{name}` as an XML attribute: it is not a valid XML name"),
            self.data_path(&format!(".@{}", &segment[1..])),
        )
    }

    fn end_element(&mut self) {
        let Some((name, mark)) = self.open.pop() else {
            return;
        };
        self.names.pop();
        if self.start_open {
            self.start_open = false;
            self.attributes.clear();
            if self.options.inline_close_empty {
                self.out.push_str("/>");
            } else {
                self.out.push_str("></");
                self.out.push_str(&name);
                self.out.push('>');
            }
        } else {
            if self.last == Last::End {
                self.newline(self.open.len());
            }
            self.out.push_str("</");
            self.out.push_str(&name);
            self.out.push('>');
        }
        self.unbind_to(mark);
        self.last = Last::End;
        if self.mixed.is_some_and(|level| self.open.len() < level) {
            self.mixed = None;
        }
    }

    /// Writes a string as text, as base64 under `onInvalidChar="base64"`
    /// when it holds characters XML does not allow.
    fn string(&mut self, text: &str) -> Result<()> {
        if self.options.invalid_char == InvalidChar::Base64
            && text.chars().any(is_forbidden)
            && self.start_open
        {
            return self.binary(text.as_bytes());
        }
        self.text(text)
    }

    /// Writes one piece of text.
    fn text(&mut self, text: &str) -> Result<()> {
        if self.open.is_empty() {
            if is_xml_whitespace(text) {
                self.out.push_str(text);
                return Ok(());
            }
            return Err(FormatError::new(
                "cannot write text outside the root element",
            ));
        }
        self.close_start();
        let escaped = self.escape_text(text)?;
        self.out.push_str(&escaped);
        self.last = Last::Text;
        Ok(())
    }

    /// Escapes text content; see [`Self::escape`].
    fn escape_text(&self, text: &str) -> Result<String> {
        let mut escaped = String::with_capacity(text.len());
        self.escape(text, false, &mut escaped)?;
        Ok(escaped)
    }

    /// The one escaping rule of text and attribute values, whatever the
    /// encoding:
    ///
    /// - `&` and `<` always; `>` with `escapeGT`, and otherwise in text at
    ///   its start or after `]`, so `]]>` never appears;
    /// - in attribute values also `"`, tab and newline, and `\r` always,
    ///   since a reader turns them into spaces; in text `\r` unless
    ///   `escapeCR=false`, since a reader turns a raw one into a line feed;
    /// - U+007F to U+009F, and every character the encoding lacks, as
    ///   character references;
    /// - characters XML does not allow are dropped from text with
    ///   `onInvalidChar="ignore"`, and otherwise an error.
    fn escape(&self, text: &str, attribute: bool, out: &mut String) -> Result<()> {
        let mut previous: Option<char> = None;
        for ch in text.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' if self.options.escape_gt
                    || (!attribute && matches!(previous, None | Some(']'))) =>
                {
                    out.push_str("&gt;");
                }
                '"' if attribute => out.push_str("&quot;"),
                '\n' if attribute => out.push_str("&#xa;"),
                '\t' if attribute => out.push_str("&#x9;"),
                '\r' if attribute || self.options.escape_cr => out.push_str("&#xd;"),
                // `onInvalidChar` applies to text; attribute values have
                // no way around such a character.
                _ if is_forbidden(ch) => match self.options.invalid_char {
                    InvalidChar::Ignore if !attribute => continue,
                    _ => return Err(invalid_char_error(ch)),
                },
                '\u{7F}'..='\u{9F}' => push_char_ref(out, ch),
                _ if !self.can_encode(ch) => push_char_ref(out, ch),
                _ => out.push(ch),
            }
            previous = Some(ch);
        }
        Ok(())
    }

    fn unencodable_error(&self, ch: char) -> FormatError {
        FormatError::new(format!(
            "cannot write the character U+{:04X} in {}: character references are not allowed here",
            ch as u32,
            self.options.charset.name()
        ))
    }

    fn cdata(&mut self, text: &str) -> Result<()> {
        if self.open.is_empty() {
            return Err(FormatError::new(
                "cannot write a CDATA section outside the root element",
            ));
        }
        self.close_start();
        let mut body = String::with_capacity(text.len());
        for ch in text.chars() {
            if is_forbidden(ch) {
                match self.options.invalid_char {
                    InvalidChar::Ignore => continue,
                    _ => return Err(invalid_char_error(ch)),
                }
            }
            if !self.can_encode(ch) {
                return Err(self.unencodable_error(ch));
            }
            body.push(ch);
        }
        self.out.push_str("<![CDATA[");
        self.out.push_str(&body.replace("]]>", "]]]]><![CDATA[>"));
        self.out.push_str("]]>");
        self.last = Last::Text;
        Ok(())
    }

    fn escape_attribute(&self, text: &str, out: &mut String) -> Result<()> {
        self.escape(text, true, out)
    }

    /// Opens a plain element (for record streaming).
    pub(crate) fn open_plain(&mut self, name: &str) -> Result<()> {
        self.start_element(&Key::new(name))
    }

    /// Closes the innermost open element.
    pub(crate) fn close(&mut self) {
        self.end_element();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lina_value::{Attributes, Namespace, Object};
    use std::sync::Arc;

    fn write(value: &Value, options: WriterOptions) -> String {
        let mut writer = XmlWriter::new(options);
        writer.document(value).unwrap();
        writer.out
    }

    fn obj(entries: Vec<(&str, Value)>) -> Value {
        Value::Object(Object::from_entries(
            entries
                .into_iter()
                .map(|(name, value)| (Key::new(name), value))
                .collect(),
        ))
    }

    #[test]
    fn escapes_text_and_attributes_by_one_rule() {
        let value = obj(vec![(
            "a",
            Value::Object(Object::from_entries(vec![(
                Key::new("b").with_attributes(Attributes::from_entries(vec![(
                    QName::local("x"),
                    Value::string("1>2\r\u{85}\"é"),
                )])),
                Value::string(">a\r\u{85}]]>b>c"),
            )])),
        )]);
        let ascii = |escape_gt: bool, escape_cr: bool| {
            write(
                &value,
                WriterOptions {
                    indent: false,
                    write_declaration: false,
                    escape_gt,
                    escape_cr,
                    charset: Charset::Ascii,
                    ..WriterOptions::default()
                },
            )
        };
        assert_eq!(
            ascii(false, false),
            "<a><b x=\"1>2&#xd;&#x85;&quot;&#xe9;\">&gt;a\r&#x85;]]&gt;b>c</b></a>"
        );
        assert_eq!(
            ascii(true, true),
            "<a><b x=\"1&gt;2&#xd;&#x85;&quot;&#xe9;\">&gt;a&#xd;&#x85;]]&gt;b&gt;c</b></a>"
        );
    }

    #[test]
    fn writes_nested_elements_and_text() {
        let value = obj(vec![(
            "a",
            obj(vec![
                ("b", Value::array(vec![Value::from(1i64), Value::Null])),
                ("__text", Value::from("t>")),
                ("c", Value::from("<&>")),
            ]),
        )]);
        assert_eq!(
            write(&value, WriterOptions::default()),
            "<?xml version='1.0' encoding='UTF-8'?>\n<a><b>1</b><b/>t><c>&lt;&amp;></c></a>"
        );
    }

    #[test]
    fn skips_null_items_and_closes_dropped_text_inline() {
        let value = obj(vec![(
            "a",
            obj(vec![
                ("b", Value::array(vec![Value::Null, Value::from(1i64)])),
                ("c", Value::from("\u{1}\u{2}")),
            ]),
        )]);
        let options = WriterOptions {
            write_declaration: false,
            indent: false,
            skip_null_elements: true,
            invalid_char: InvalidChar::Ignore,
            ..WriterOptions::default()
        };
        assert_eq!(write(&value, options), "<a><b>1</b><c/></a>");
    }

    #[test]
    fn declares_namespaces_where_needed() {
        let ns = Arc::new(Namespace::new("p", "http://p"));
        let key = Key::new("a").with_attributes(Attributes::from_entries(vec![(
            QName::namespaced("x", ns.clone()),
            Value::from("1"),
        )]));
        let child = Key::new("b").with_namespace(Some(ns));
        let value = Value::Object(Object::from_entries(vec![(
            key,
            Value::Object(Object::from_entries(vec![(child, Value::from("2"))])),
        )]));
        let options = WriterOptions {
            write_declaration: false,
            indent: false,
            ..WriterOptions::default()
        };
        assert_eq!(
            write(&value, options),
            "<a xmlns:p=\"http://p\" p:x=\"1\"><p:b>2</p:b></a>"
        );
    }

    #[test]
    fn rejects_bad_documents() {
        let mut writer = XmlWriter::new(WriterOptions::default());
        assert!(writer.document(&obj(vec![])).is_err());
        let mut writer = XmlWriter::new(WriterOptions::default());
        assert!(
            writer
                .document(&obj(vec![("a", Value::Null), ("b", Value::Null)]))
                .is_err()
        );
    }

    #[test]
    fn does_not_indent_mixed_content() {
        let p = obj(vec![
            ("__text", Value::from("a")),
            ("b", Value::from("x")),
            ("i", obj(vec![("u", Value::from("y"))])),
            ("__text", Value::from("z")),
        ]);
        let value = obj(vec![("doc", obj(vec![("p", p), ("q", Value::from("1"))]))]);
        assert_eq!(
            write(&value, WriterOptions::default()),
            "<?xml version='1.0' encoding='UTF-8'?>\n<doc>\n  <p>a<b>x</b><i><u>y</u></i>z</p>\n  <q>1</q>\n</doc>"
        );
    }

    #[test]
    fn rejects_keys_that_are_not_xml_names() {
        let error = |value: &Value| {
            let mut writer = XmlWriter::new(WriterOptions::default());
            writer.document(value).unwrap_err()
        };
        for bad in ["a b", "1bad", "", "a<b", "x><admin>true</admin><x"] {
            let value = obj(vec![("user", obj(vec![(bad, Value::from(1))]))]);
            let failure = error(&value);
            assert!(
                failure.message.contains("is not a valid XML name"),
                "{bad}: {}",
                failure.message
            );
            assert_eq!(
                failure.data_path.as_deref(),
                Some(format!(".user{}", crate::key_segment(bad)).as_str())
            );
        }
        // An attribute name is checked too, and its path names it.
        let attributes =
            Attributes::from_entries(vec![(QName::local("a\" admin=\"true"), Value::from("v"))]);
        let key = Key::new("r").with_attributes(attributes);
        let value = Value::Object(Object::from_entries(vec![(key, Value::from(1))]));
        let failure = error(&value);
        assert!(
            failure.message.contains("XML attribute"),
            "{}",
            failure.message
        );
        assert_eq!(
            failure.data_path.as_deref(),
            Some(".r.@\"a\\\" admin=\\\"true\"")
        );
        // A prefixed name without a namespace needs a bound prefix.
        let value = obj(vec![("soap:Envelope", Value::from(1))]);
        assert!(
            error(&value)
                .message
                .contains("the prefix `soap` is not bound")
        );
        let attributes = Attributes::from_entries(vec![(QName::local("p:x"), Value::from("v"))]);
        let key = Key::new("r").with_attributes(attributes);
        let value = Value::Object(Object::from_entries(vec![(key, Value::from(1))]));
        assert!(
            error(&value)
                .message
                .contains("the prefix `p` is not bound")
        );
        // An `xmlns:soap` attribute binds it, for descendants too.
        let attributes = Attributes::from_entries(vec![(
            QName::local("xmlns:soap"),
            Value::from("http://soap"),
        )]);
        let key = Key::new("soap:Envelope").with_attributes(attributes);
        let body = obj(vec![("soap:Body", Value::from(1))]);
        let value = Value::Object(Object::from_entries(vec![(key, body)]));
        assert!(write(&value, WriterOptions::default()).ends_with(
            "<soap:Envelope xmlns:soap=\"http://soap\">\n  <soap:Body>1</soap:Body>\n</soap:Envelope>"
        ));
        // `xml` is always bound.
        let value = obj(vec![("r", obj(vec![("xml:lang", Value::from("en"))]))]);
        assert!(write(&value, WriterOptions::default()).contains("<xml:lang>en</xml:lang>"));
        let value = obj(vec![("a:b:c", Value::from(1))]);
        assert!(error(&value).message.contains("not a valid qualified name"));
    }
}
