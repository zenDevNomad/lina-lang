//! The `application/lina` writer: values in Lina's literal syntax.
//!
//! Layout: objects and arrays open a new line per member, indented by the
//! `indent` text (two spaces by default, only spaces and tabs) per level, with a `,` ending each
//! member's line but the last. Empty objects and arrays print as `{}` and
//! `[]`. With `indent=""` nothing is broken over lines and members are
//! separated by `, ` (`{a: 1, b: [1, 2]}`).
//!
//! Keys print bare when they are ASCII identifiers that start with a letter
//! and are not reserved words; other keys are quoted. Strings escape `"`,
//! `\`, `$`, the usual control escapes, other control characters and a few
//! format characters as `\uXXXX`.
//!
//! Namespaced keys print as `prefix#name`. The namespaces an object's keys
//! and attributes use, and that no enclosing object declared yet, are
//! declared in a `do { ns prefix uri --- {…} }` block around that object;
//! namespaces are identified by URI, a prefix already taken in the same
//! block gets a number appended (`p0`), and an empty prefix becomes `ns0`.
//!
//! Metadata (the reader's schema, `<~` metadata) follows a value as
//! `as Type {key: value, …}` unless `ignoreSchema` is set; its keys print
//! verbatim. Binaries print as `"base64" as Binary {base: "64"}` (hexadecimal
//! with `base: "16"`) followed by their other metadata, ranges as `1 to 3`,
//! URIs as `"…" as Uri`, keys as strings, types by name (`Number`),
//! namespaces as an object followed by `as Namespace`. A function has no
//! literal form and is an error, and so is a type the reader does not know
//! by name (`Array<Number>`), so every output reads back; messages show a
//! function's signature and any type's name as a string instead.

use std::borrow::Borrow;
use std::fmt::Write as _;
use std::sync::Arc;

use base64::Engine;
use lina_value::{Attributes, Key, Namespace, Object, Type, Value, temporal};

use super::reader::type_named;
use crate::error::Result;
use crate::props::Properties;
use crate::watch::Progress;

pub(crate) struct Options {
    pub indent: String,
    pub ignore_schema: bool,
    pub max_collection_size: Option<usize>,
    /// Text for messages and logs: functions show as their signature with
    /// `???` as the body and ranges as arrays. The format writer fails on
    /// functions and writes ranges as `1 to 3`, so its output reads back.
    pub messages: bool,
    pub growth: Progress,
    /// The most bytes a message needs: the writer stops once its text is
    /// that long, having written a prefix of the whole text, so a message
    /// shows a huge value (a long range, parts shared exponentially often)
    /// at a cost bounded by the budget. `usize::MAX` for the format writer.
    pub budget: usize,
}

impl Options {
    pub(crate) fn from_props(props: &Properties) -> Result<Options> {
        let max_collection_size = match props.number("maxCollectionSize")? {
            Some(number) if !number.is_negative() => {
                Some(usize::try_from(number.trunc_i64_saturating()).unwrap_or(usize::MAX))
            }
            _ => None,
        };
        let indent = props.string("indent")?.unwrap_or("  ");
        // Other text would not read back as layout.
        if !indent.chars().all(|ch| ch == ' ' || ch == '\t') {
            return Err(crate::FormatError::new(format!(
                "`{indent}` is not a valid value for the writer property `indent`: expected spaces and tabs"
            )));
        }
        Ok(Options {
            indent: indent.to_owned(),
            ignore_schema: props.bool_or("ignoreSchema", false)?,
            max_collection_size,
            messages: false,
            growth: props.progress(),
            budget: usize::MAX,
        })
    }
}

/// Words that cannot be bare keys.
pub(crate) const RESERVED: &[&str] = &[
    "and", "as", "async", "case", "default", "do", "else", "enum", "false", "for", "fun", "if",
    "import", "input", "is", "ns", "null", "or", "output", "private", "throw", "true", "type",
    "unless", "using", "var", "yield",
];

pub(crate) struct Writer<'o> {
    options: &'o Options,
    pub out: String,
    /// Declared namespaces, innermost last: URI and printed prefix.
    scope: Vec<(Arc<str>, String)>,
    /// Metadata blocks open around the value being written. They do not
    /// indent, but count towards the nesting limit, so metadata inside
    /// metadata cannot nest without bound.
    metadata_depth: usize,
}

impl<'o> Writer<'o> {
    pub(crate) fn new(options: &'o Options) -> Writer<'o> {
        Writer {
            options,
            out: String::new(),
            scope: Vec::new(),
            metadata_depth: 0,
        }
    }

    /// Writes a `%lina 0.1` header declaring `namespaces` and puts them in
    /// scope; repeated declarations of the same prefix and URI are listed
    /// once. Nothing is written for no namespaces. The header is a valid
    /// Lina header, one directive per line, also with `indent=""`.
    pub(crate) fn header(&mut self, namespaces: &[(&str, &str)]) {
        if namespaces.is_empty() {
            return;
        }
        let line_end = "\n";
        self.out.push_str("%lina 0.1");
        self.out.push_str(line_end);
        for (prefix, uri) in namespaces {
            if self
                .scope
                .iter()
                .any(|(known, known_prefix)| **known == **uri && known_prefix == prefix)
            {
                continue;
            }
            self.out.push_str("ns ");
            self.out.push_str(prefix);
            self.out.push(' ');
            self.out.push_str(uri);
            self.out.push_str(line_end);
            self.scope.push((Arc::from(*uri), (*prefix).to_owned()));
        }
        self.out.push_str("---");
        self.out.push_str(line_end);
    }

    fn newline(&mut self, level: usize) {
        if !self.options.indent.is_empty() {
            self.out.push('\n');
            for _ in 0..level {
                self.out.push_str(&self.options.indent);
            }
        }
    }

    /// Between two members: `,` and a line break, or `, ` on one line.
    fn separator(&mut self, level: usize) {
        self.out.push(',');
        if self.options.indent.is_empty() {
            self.out.push(' ');
        } else {
            self.newline(level);
        }
    }

    /// A line break, or a space on one line.
    fn break_or_space(&mut self, level: usize) {
        if self.options.indent.is_empty() {
            self.out.push(' ');
        } else {
            self.newline(level);
        }
    }

    fn limit(&self, len: usize) -> usize {
        self.options
            .max_collection_size
            .map_or(len, |max| len.min(max))
    }

    /// Checks the level of a value the writer enters, metadata nesting
    /// included, and its output so far against the budget and the host's
    /// watch. Kept out of the recursive frames, so that they stay small.
    #[inline(never)]
    fn enter(&self, level: usize) -> Result<()> {
        if level.saturating_add(self.metadata_depth) > crate::MAX_DEPTH {
            return Err(crate::depth_error());
        }
        if self.out.len() >= self.options.budget {
            return Err(crate::FormatError::new("the message text is long enough"));
        }
        self.options.growth.check(self.out.len())
    }

    /// The bytes left in the budget.
    fn room(&self) -> usize {
        self.options.budget.saturating_sub(self.out.len())
    }

    /// A string, or as much of its start as the budget has room for: at
    /// least `room` characters, so the text reaches the budget.
    #[inline(never)]
    fn string(&mut self, text: &str) {
        let room = self.room();
        let end = if text.len() > room {
            text.char_indices()
                .nth(room)
                .map_or(text.len(), |(at, _)| at)
        } else {
            text.len()
        };
        write_string(&mut self.out, &text[..end]);
    }

    pub(crate) fn value(&mut self, value: &Value, level: usize) -> Result<()> {
        self.enter(level)?;
        let plain = value.plain();
        match plain {
            Value::Null => self.out.push_str("null"),
            Value::Bool(true) => self.out.push_str("true"),
            Value::Bool(false) => self.out.push_str("false"),
            Value::Number(number) => {
                let _ = write!(self.out, "{number}");
            }
            Value::String(text) => self.string(text),
            Value::Array(items) => {
                let count = self.limit(items.len());
                crate::with_stack(|| self.array(items.iter().take(count), level))?;
            }
            Value::Range(range) => self.range(value, range, level)?,
            Value::Object(object) => crate::with_stack(|| self.object(object, level))?,
            Value::Date(date) => self.temporal(&temporal::format_date(*date)),
            Value::Time(time) => self.temporal(&temporal::format_offset_time(*time)),
            Value::LocalTime(time) => self.temporal(&temporal::format_local_time(*time)),
            Value::DateTime(value) => self.temporal(&temporal::format_zoned(value)),
            Value::LocalDateTime(value) => {
                self.temporal(&temporal::format_local_date_time(*value));
            }
            Value::TimeZone(zone) => self.temporal(&time_zone_text(zone)),
            Value::Period(period) => self.temporal(&period.to_string()),
            Value::Binary(bytes) => return self.binary(value, bytes, level),
            Value::Regex(regex) => {
                // Every `/` of the pattern is written as `\/`.
                self.out.push('/');
                self.out.push_str(&regex.source.replace('/', "\\/"));
                self.out.push('/');
            }
            Value::Key(key) => write_string(&mut self.out, &key.name),
            Value::Type(ty) => self.ty(ty)?,
            Value::Namespace(namespace) => {
                self.out.push('{');
                self.newline(level + 1);
                self.out.push_str("uri: ");
                write_string(&mut self.out, &namespace.uri);
                self.separator(level + 1);
                self.out.push_str("prefix: ");
                write_string(&mut self.out, &namespace.prefix);
                self.newline(level);
                self.out.push('}');
                if self.schema(value).is_none() {
                    self.out.push_str(" as Namespace");
                }
            }
            Value::Uri(text) => {
                write_string(&mut self.out, text);
                if self.schema(value).is_none() {
                    self.out.push_str(" as Uri");
                }
            }
            Value::Function(function) => self.function(function)?,
            Value::Annotated(_) => {}
        }
        if let Some(metadata) = self.schema(value) {
            self.metadata(plain.type_name(), metadata, level)?;
        }
        Ok(())
    }

    /// The metadata printed after `value` as `as Type {…}`: none for keys
    /// and types, under `ignoreSchema`, or when it is empty.
    fn schema<'v>(&self, value: &'v Value) -> Option<&'v Object> {
        let metadata = value.metadata()?;
        let prints = !matches!(value.plain(), Value::Key(_) | Value::Type(_));
        (prints && !self.options.ignore_schema && !metadata.is_empty()).then_some(metadata)
    }

    /// A range as `1 to 3`, or the array of its first items when
    /// `maxCollectionSize` cuts it. Kept out of [`Writer::value`] so that
    /// the recursion's frames stay small.
    #[inline(never)]
    fn range(&mut self, value: &Value, range: &lina_value::Range, level: usize) -> Result<()> {
        // Each item takes a byte at least, so no more than the budget's
        // bytes of items are built.
        let count = self.limit(range.len()).min(self.options.budget);
        if count < range.len() || self.options.messages {
            self.array(range.iter().take(count).map(Value::from), level)?;
        } else {
            // A range reads back from its literal; with a schema it
            // needs parentheses before `as`.
            let schema = self.schema(value).is_some();
            if schema {
                self.out.push('(');
            }
            self.out
                .push_str(&format!("{} to {}", range.start, range.end));
            if schema {
                self.out.push(')');
            }
        }
        Ok(())
    }

    /// A binary with its `base` and other metadata in one schema object.
    #[inline(never)]
    fn binary(&mut self, value: &Value, bytes: &[u8], level: usize) -> Result<()> {
        // The text and its `base` come first in the schema, so the
        // value reads back with its other metadata.
        let hex = value
            .metadata()
            .and_then(|metadata| metadata.get("base"))
            .is_some_and(|base| base.as_str() == Some("16"));
        // Within the budget, a multiple of three bytes, whose Base64 text
        // starts the whole text's.
        let room = self.room();
        let bytes = if bytes.len() > room {
            &bytes[..room.saturating_add(3 - room % 3).min(bytes.len())]
        } else {
            bytes
        };
        self.out.push('"');
        if hex {
            for byte in bytes.iter() {
                self.out.push_str(&format!("{byte:02X}"));
            }
        } else {
            self.out
                .push_str(&base64::engine::general_purpose::STANDARD.encode(bytes));
        }
        self.out.push_str("\" as Binary {base: ");
        self.out.push_str(if hex { "\"16\"" } else { "\"64\"" });
        if let Some(metadata) = self.schema(value) {
            for (key, entry) in metadata.iter() {
                if &*key.name != "base" {
                    self.out.push_str(", ");
                    self.out.push_str(&key.name);
                    self.out.push_str(": ");
                    self.value(entry, level)?;
                }
            }
        }
        self.out.push('}');
        Ok(())
    }

    /// A function's signature, for messages; the format writer fails.
    #[inline(never)]
    fn function(&mut self, function: &lina_value::Function) -> Result<()> {
        if !self.options.messages {
            return Err(crate::FormatError::new(
                "cannot write a Function as Lina: a function has no literal form",
            ));
        }
        self.out.push('(');
        if let Some(params) = function.0.printed_params() {
            self.out.push_str(&params);
            self.out.push_str(") -> ???");
            return Ok(());
        }
        let names = function.0.param_names();
        let types = function.0.param_types();
        for index in 0..function.arity() {
            if index > 0 {
                self.out.push_str(", ");
            }
            match names.get(index) {
                Some(name) => self.out.push_str(name),
                None => self.out.push_str(&format!("arg{index}")),
            }
            self.out.push(':');
            match types.get(index).and_then(Option::as_deref) {
                Some(ty) => self.out.push_str(ty),
                None => self.out.push_str("Any"),
            }
        }
        self.out.push_str(") -> ???");
        Ok(())
    }

    /// A type by its name. Only the built-in types the reader knows by name
    /// (`Number`, `Array`, `Object`, …) read back as the same type, so any
    /// other is an error. Messages show any type's name as a string.
    fn ty(&mut self, ty: &Type) -> Result<()> {
        let name = ty.name();
        if self.options.messages {
            write_string(&mut self.out, &name);
            return Ok(());
        }
        if type_named(&name).as_ref() != Some(ty) {
            return Err(crate::FormatError::new(format!(
                "cannot write the type `{name}` as Lina: only built-in types written by name, such as `Number` or `Array`, have a literal form"
            )));
        }
        self.out.push_str(&name);
        Ok(())
    }

    fn temporal(&mut self, text: &str) {
        self.out.push('|');
        self.out.push_str(text);
        self.out.push('|');
    }

    fn metadata(&mut self, type_name: &str, metadata: &Object, level: usize) -> Result<()> {
        self.out.push_str(" as ");
        self.out.push_str(type_name);
        self.out.push_str(" {");
        for (index, (key, value)) in metadata.iter().enumerate() {
            if index > 0 {
                self.out.push_str(", ");
            }
            self.out.push_str(&key.name);
            self.out.push_str(": ");
            self.metadata_depth += 1;
            let written = crate::with_stack(|| self.value(value, level));
            self.metadata_depth -= 1;
            written?;
        }
        self.out.push('}');
        Ok(())
    }

    /// The items written, so an array `maxCollectionSize` cuts to no
    /// items is `[]`.
    fn array(
        &mut self,
        items: impl Iterator<Item = impl Borrow<Value>>,
        level: usize,
    ) -> Result<()> {
        let mut items = items.peekable();
        if items.peek().is_none() {
            self.out.push_str("[]");
            return Ok(());
        }
        self.out.push('[');
        self.newline(level + 1);
        for (index, item) in items.enumerate() {
            if index > 0 {
                self.separator(level + 1);
            }
            self.value(item.borrow(), level + 1)?;
        }
        self.newline(level);
        self.out.push(']');
        Ok(())
    }

    fn object(&mut self, object: &Object, level: usize) -> Result<()> {
        let entries = object
            .entries()
            .get(..self.limit(object.len()))
            .unwrap_or_default();
        if entries.is_empty() {
            self.out.push_str("{}");
            return Ok(());
        }
        let declarations = self.declarations(entries);
        if declarations.is_empty() {
            return self.object_body(entries, level);
        }
        if level + 1 > crate::MAX_DEPTH {
            return Err(crate::depth_error());
        }
        self.out.push_str("do {");
        for (uri, prefix) in &declarations {
            self.break_or_space(level + 1);
            self.out.push_str("ns ");
            self.out.push_str(prefix);
            self.out.push(' ');
            self.out.push_str(uri);
        }
        self.break_or_space(level + 1);
        self.out.push_str("---");
        self.break_or_space(level + 1);
        let mark = self.scope.len();
        self.scope.extend(declarations);
        let result = self.object_body(entries, level + 1);
        self.scope.truncate(mark);
        result?;
        self.newline(level);
        self.out.push('}');
        Ok(())
    }

    fn object_body(&mut self, entries: &[(Key, Value)], level: usize) -> Result<()> {
        self.out.push('{');
        self.newline(level + 1);
        for (index, (key, value)) in entries.iter().enumerate() {
            if index > 0 {
                self.separator(level + 1);
            }
            self.qualified_name(&key.name, key.namespace.as_deref());
            if let Some(attributes) = key.attributes()
                && !attributes.is_empty()
            {
                self.attributes(attributes, level + 1)?;
            }
            self.out.push_str(": ");
            self.value(value, level + 1)?;
        }
        self.newline(level);
        self.out.push('}');
        Ok(())
    }

    fn attributes(&mut self, attributes: &Attributes, level: usize) -> Result<()> {
        self.out.push_str(" @(");
        for (index, (name, value)) in attributes.iter().enumerate() {
            if index > 0 {
                self.out.push_str(", ");
            }
            self.qualified_name(&name.name, name.namespace.as_deref());
            self.out.push_str(": ");
            self.value(value, level)?;
        }
        self.out.push(')');
        Ok(())
    }

    fn qualified_name(&mut self, name: &str, namespace: Option<&Namespace>) {
        if let Some(namespace) = namespace.filter(|namespace| !namespace.uri.is_empty()) {
            let prefix = self
                .scope
                .iter()
                .rev()
                .find(|(uri, _)| **uri == *namespace.uri)
                .map(|(_, prefix)| prefix.clone());
            if let Some(prefix) = prefix {
                self.out.push_str(&prefix);
                self.out.push('#');
            }
        }
        write_key(&mut self.out, name);
    }

    /// The namespaces `entries` use that are not declared yet, with the
    /// prefixes to declare them under, in order of first use (a key's
    /// attributes before the key itself).
    fn declarations(&self, entries: &[(Key, Value)]) -> Vec<(Arc<str>, String)> {
        let mut declared: Vec<(Arc<str>, String)> = Vec::new();
        let mut consider = |namespace: &Namespace| {
            let uri = &namespace.uri;
            // The empty namespace of unqualified XML names prints bare.
            if uri.is_empty()
                || self.scope.iter().any(|(known, _)| known == uri)
                || declared.iter().any(|(known, _)| known == uri)
            {
                return;
            }
            let taken = |candidate: &str| declared.iter().any(|(_, prefix)| prefix == candidate);
            let base: &str = if namespace.prefix.is_empty() {
                "ns"
            } else {
                &namespace.prefix
            };
            let mut prefix = if namespace.prefix.is_empty() || taken(base) {
                None
            } else {
                Some(base.to_owned())
            };
            let mut counter = 0usize;
            while prefix.is_none() {
                let candidate = format!("{base}{counter}");
                if !taken(&candidate) {
                    prefix = Some(candidate);
                }
                counter += 1;
            }
            declared.push((uri.clone(), prefix.unwrap_or_default()));
        };
        for (key, _) in entries {
            if let Some(attributes) = key.attributes() {
                for (name, _) in attributes.iter() {
                    if let Some(namespace) = &name.namespace {
                        consider(namespace);
                    }
                }
            }
            if let Some(namespace) = &key.namespace {
                consider(namespace);
            }
        }
        declared
    }
}

/// A zone's name or offset; the UTC zone is the zero offset `Z`, which is
/// how zones read from offsets print.
fn time_zone_text(zone: &temporal::TimeZone) -> String {
    match zone.iana_name() {
        Some("UTC") | None => match zone.to_fixed_offset() {
            Ok(offset) => temporal::format_offset(offset),
            Err(_) => temporal::format_time_zone(zone),
        },
        Some(_) => temporal::format_time_zone(zone),
    }
}

fn is_bare_key(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !RESERVED.contains(&name)
}

fn write_key(out: &mut String, name: &str) {
    if is_bare_key(name) {
        out.push_str(name);
    } else {
        write_string(out, name);
    }
}

/// Characters written as `\uXXXX`: C0 and C1 controls and a fixed set of
/// format and special characters of the Basic Multilingual Plane.
fn needs_unicode_escape(ch: char) -> bool {
    let code = u32::from(ch);
    code < 0x20
        || (0x7f..=0x9f).contains(&code)
        || matches!(
            code,
            0xad | 0x600..=0x604
                | 0x70f
                | 0x17b4..=0x17b5
                | 0x200c..=0x200f
                | 0x2060..=0x206f
                | 0xfeff
                | 0xfff0..=0xffff
        )
}

/// A double-quoted Lina string.
pub(crate) fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ch if needs_unicode_escape(ch) => {
                out.push_str(&format!("\\u{:04x}", u32::from(ch)));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}
