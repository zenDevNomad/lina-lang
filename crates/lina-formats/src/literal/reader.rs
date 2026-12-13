//! The `application/lina` reader: Lina literal syntax.
//!
//! The input is data, never a script: Lina reads the literal subset that `output application/lina` prints, so everything the writer
//! emits reads back to the same value:
//!
//! - an optional header (`%lina 0.1`, `ns prefix uri` lines, `---`);
//! - objects with bare or quoted keys, `prefix#name` keys, attributes
//!   `name @(a: 1): value` and repeated keys; arrays; `do { ns … --- … }`
//!   blocks that declare namespaces for the expression inside;
//! - strings in double or single quotes with Lina's escapes (an unknown
//!   escape such as `\q` keeps its backslash, an unescaped `$` starts an
//!   interpolation, which is not supported and therefore an error);
//! - numbers (kept exactly), `true`, `false`, `null`, integer ranges
//!   `1 to 5`, regexes `/…/`, type names such as `String`;
//! - temporal literals between bars: dates, times, date-times, periods,
//!   offsets, and also zone names such as `|Europe/Paris|`, which the
//!   writer prints;
//! - coercions `value as Type`, optionally with a schema
//!   `as Binary {base: "64"}` that becomes the value's metadata (replacing
//!   earlier metadata), and metadata `value <~ {…}`;
//! - `//` and `/* */` comments and parentheses.
//!
//! The parser is iterative: nesting is kept on an explicit stack bounded by
//! [`crate::MAX_DEPTH`], and every byte is looked at a bounded number of
//! times.

use std::sync::Arc;

use base64::Engine;
use lina_value::{
    Attributes, Key, Namespace, Number, Object, QName, Range, RegexValue, Type, Value, temporal,
};

use crate::error::{FormatError, Result};
use crate::scalar::scalar_text;
use crate::watch::Progress;

/// The bytes of a string searched between two calls of the watch.
const STRING_CHUNK: usize = 64 * 1024;

/// Parses a whole `application/lina` document, calling the host's watch
/// through `progress` as it goes.
pub(crate) fn read_str(text: &str, progress: Progress) -> Result<Value> {
    let mut parser = Parser {
        src: text,
        pos: 0,
        depths: Vec::new(),
        last: 0,
        scopes: Vec::new(),
        progress,
    };
    parser.header()?;
    let value = parser.expression()?;
    parser.skip_space()?;
    if parser.pos < parser.src.len() {
        return Err(parser.expected("the end of the input"));
    }
    Ok(value)
}

/// The reader counts nesting as levels of a syntax tree and fails once
/// that tree is 512 nodes deep: an array adds one level, an object
/// two (the object and the key-value pair, whose key is two levels deep
/// itself), parentheses none. So 510 nested arrays around a number read,
/// 511 do not; for objects the limit is 254.
const MAX_TREE_DEPTH: u32 = 511;

enum Frame {
    Array(Vec<Value>),
    /// An object; `key` is the key whose value is being read.
    Object {
        entries: Vec<(Key, Value)>,
        key: Option<Key>,
        /// The syntax-tree depth of the pending key.
        key_depth: u32,
    },
    /// The attributes of a key; `pending` is the attribute being read.
    Attributes {
        name: lina_value::Str,
        namespace: Option<Arc<Namespace>>,
        attributes: Vec<(QName, Value)>,
        pending: QName,
    },
    /// `value <~ {…}`: waiting for the metadata object.
    Metadata(Value),
    /// `value as Type {…}`: waiting for the schema object.
    Schema(Value, String),
    /// `do { ns … --- expr }`: the scope depth to restore.
    Do(usize),
    Paren,
}

enum State {
    Want,
    Have(Value),
}

enum Step {
    Next(State),
    Done(Value),
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    /// For each frame, the deepest syntax-tree depth of its finished
    /// children (see [`MAX_TREE_DEPTH`]).
    depths: Vec<u32>,
    /// The syntax-tree depth of the value finished last.
    last: u32,
    /// Namespace prefixes in scope, innermost last.
    scopes: Vec<(String, Arc<Namespace>)>,
    /// The host's watch, called as values are read.
    progress: Progress,
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn location(&self, offset: usize) -> (u64, u64) {
        let before = self.src.get(..offset).unwrap_or(self.src);
        let line = before.matches('\n').count() as u64 + 1;
        let line_start = before.rfind('\n').map_or(0, |index| index + 1);
        let column = before.get(line_start..).unwrap_or("").chars().count() as u64 + 1;
        (line, column)
    }

    fn error(&self, message: &str) -> FormatError {
        self.error_at(message, self.pos)
    }

    /// ``unexpected character `x`, expected …`` for the character at hand.
    fn expected(&self, what: &str) -> FormatError {
        self.error(&format!(
            "{}, expected {what}",
            crate::error::unexpected(self.peek())
        ))
    }

    fn error_at(&self, message: &str, offset: usize) -> FormatError {
        let (line, column) = self.location(offset);
        FormatError::at(message, line, column)
    }

    /// Skips whitespace and comments.
    fn skip_space(&mut self) -> Result<()> {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.pos += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                let end = trimmed.find('\n').unwrap_or(trimmed.len());
                self.pos += end;
            } else if trimmed.starts_with("/*") {
                match trimmed.get(2..).and_then(|body| body.find("*/")) {
                    Some(end) => self.pos += end + 4,
                    None => {
                        return Err(self
                            .error("unexpected end of the input inside a comment, expected `*/`"));
                    }
                }
            } else {
                return Ok(());
            }
        }
    }

    fn eat(&mut self, expected: char) -> Result<bool> {
        self.skip_space()?;
        if self.peek() == Some(expected) {
            self.pos += expected.len_utf8();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, expected: char) -> Result<()> {
        if self.eat(expected)? {
            Ok(())
        } else {
            Err(self.expected(&format!("`{expected}`")))
        }
    }

    /// The identifier at the current position, without consuming it.
    fn peek_ident(&self) -> Option<&'a str> {
        let rest = self.rest();
        let first = rest.chars().next()?;
        if !is_ident_start(first) {
            return None;
        }
        let end = rest
            .find(|ch: char| !is_ident_char(ch))
            .unwrap_or(rest.len());
        rest.get(..end)
    }

    /// Consumes `word` when it is the next identifier.
    fn eat_word(&mut self, word: &str) -> Result<bool> {
        self.skip_space()?;
        if self.peek_ident() == Some(word) {
            self.pos += word.len();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn header(&mut self) -> Result<()> {
        self.skip_space()?;
        let mut has_header = false;
        if self.rest().starts_with("%lina") {
            has_header = true;
            self.skip_line();
        }
        loop {
            self.skip_space()?;
            match self.peek_ident() {
                Some("ns") => {
                    has_header = true;
                    self.pos += 2;
                    self.namespace_declaration()?;
                }
                Some("output" | "input" | "import") if has_header => self.skip_line(),
                _ => break,
            }
        }
        if has_header {
            self.skip_space()?;
            if !self.rest().starts_with("---") {
                return Err(self.expected("`---`"));
            }
            self.pos += 3;
        }
        Ok(())
    }

    fn skip_line(&mut self) {
        let rest = self.rest();
        self.pos += rest.find('\n').unwrap_or(rest.len());
    }

    /// `ns prefix uri`, after the `ns` keyword.
    fn namespace_declaration(&mut self) -> Result<()> {
        self.skip_space()?;
        let Some(prefix) = self.peek_ident() else {
            return Err(self.expected("a namespace prefix"));
        };
        self.pos += prefix.len();
        self.skip_space()?;
        let rest = self.rest();
        let mut end = rest
            .find(|ch: char| ch.is_whitespace())
            .unwrap_or(rest.len());
        // Compact output runs the separator into the URI: `ns p urn:p---{…}`.
        if let Some(dashes) = rest.get(..end).and_then(|uri| uri.find("---")) {
            end = dashes;
        }
        let uri = rest.get(..end).unwrap_or("");
        if uri.is_empty() {
            return Err(self.expected("a namespace URI"));
        }
        self.pos += end;
        self.scopes
            .push((prefix.to_owned(), Arc::new(Namespace::new(prefix, uri))));
        Ok(())
    }

    fn lookup_namespace(&self, prefix: &str, offset: usize) -> Result<Arc<Namespace>> {
        self.scopes
            .iter()
            .rev()
            .find(|(name, _)| name == prefix)
            .map(|(_, namespace)| namespace.clone())
            .ok_or_else(|| {
                self.error_at(&format!("undeclared namespace prefix `{prefix}`"), offset)
            })
    }

    fn push(&mut self, stack: &mut Vec<Frame>, frame: Frame) -> Result<()> {
        self.push_with(stack, frame, 0)
    }

    /// Pushes a frame whose children so far reach `depth`.
    fn push_with(&mut self, stack: &mut Vec<Frame>, frame: Frame, depth: u32) -> Result<()> {
        if stack.len() >= crate::MAX_DEPTH {
            return Err(crate::depth_error());
        }
        stack.push(frame);
        self.depths.push(depth);
        Ok(())
    }

    /// Records the depth of a finished value, failing past
    /// [`MAX_TREE_DEPTH`].
    fn finished(&mut self, depth: u32, value: Value) -> Result<State> {
        if depth > MAX_TREE_DEPTH {
            return Err(FormatError::new(format!(
                "the value is nested more than {} levels deep",
                MAX_TREE_DEPTH + 1
            )));
        }
        self.last = depth;
        Ok(State::Have(value))
    }

    fn expression(&mut self) -> Result<Value> {
        let mut stack: Vec<Frame> = Vec::new();
        let mut state = State::Want;
        loop {
            self.progress.check(self.pos)?;
            state = match state {
                State::Want => self.start_value(&mut stack)?,
                State::Have(value) => match self.postfix(&mut stack, value)? {
                    Step::Next(next) => next,
                    Step::Done(value) => return Ok(value),
                },
            };
        }
    }

    /// Reads the start of a value. Scalars are complete at once; containers
    /// push a frame.
    fn start_value(&mut self, stack: &mut Vec<Frame>) -> Result<State> {
        self.skip_space()?;
        let start = self.pos;
        let Some(ch) = self.peek() else {
            return Err(self.error("unexpected end of the input, expected a value"));
        };
        match ch {
            '{' => {
                self.pos += 1;
                if self.eat('}')? {
                    return self.finished(1, Value::Object(Object::new()));
                }
                self.begin_entry(stack, Vec::new(), 0)
            }
            '[' => {
                self.pos += 1;
                if self.eat(']')? {
                    return self.finished(1, Value::array(Vec::new()));
                }
                self.push(stack, Frame::Array(Vec::new()))?;
                Ok(State::Want)
            }
            '(' => {
                self.pos += 1;
                self.push(stack, Frame::Paren)?;
                Ok(State::Want)
            }
            '"' | '\'' => {
                self.pos += 1;
                let text = self.string_body(ch)?;
                self.finished(1, Value::from(text))
            }
            '|' => {
                self.pos += 1;
                let value = self.temporal(start)?;
                self.finished(1, value)
            }
            '/' => {
                self.pos += 1;
                let value = self.regex(start)?;
                self.finished(1, value)
            }
            '-' | '0'..='9' => {
                let value = self.number()?;
                self.finished(1, value)
            }
            _ => {
                let Some(word) = self.peek_ident() else {
                    return Err(self.expected("a value"));
                };
                self.pos += word.len();
                match word {
                    "true" => self.finished(1, Value::Bool(true)),
                    "false" => self.finished(1, Value::Bool(false)),
                    "null" => self.finished(1, Value::Null),
                    "do" => {
                        self.expect('{')?;
                        let mark = self.scopes.len();
                        loop {
                            if self.eat_word("ns")? {
                                self.namespace_declaration()?;
                            } else {
                                break;
                            }
                        }
                        self.skip_space()?;
                        if !self.rest().starts_with("---") {
                            return Err(self.expected("`---`"));
                        }
                        self.pos += 3;
                        self.push(stack, Frame::Do(mark))?;
                        Ok(State::Want)
                    }
                    _ => match type_named(word) {
                        Some(ty) => self.finished(1, Value::ty(ty)),
                        None => Err(self.error_at(&format!("`{word}` is not defined"), start)),
                    },
                }
            }
        }
    }

    /// Reads an object key (with attributes) up to its `:`, pushing the
    /// object frame and, for attributes, an attribute frame.
    fn begin_entry(
        &mut self,
        stack: &mut Vec<Frame>,
        entries: Vec<(Key, Value)>,
        depth: u32,
    ) -> Result<State> {
        let (name, namespace) = self.qualified_name()?;
        self.skip_space()?;
        if self.rest().starts_with("@(") {
            self.pos += 2;
            if self.eat(')')? {
                self.expect(':')?;
                let key = Key::new(name).with_namespace(namespace);
                self.push_with(
                    stack,
                    Frame::Object {
                        entries,
                        key: Some(key),
                        key_depth: 2,
                    },
                    depth,
                )?;
                return Ok(State::Want);
            }
            self.push_with(
                stack,
                Frame::Object {
                    entries,
                    key: None,
                    key_depth: 2,
                },
                depth,
            )?;
            let (attr_name, attr_ns) = self.qualified_name()?;
            self.expect(':')?;
            self.push(
                stack,
                Frame::Attributes {
                    name: name.into(),
                    namespace,
                    attributes: Vec::new(),
                    pending: qname(attr_name, attr_ns),
                },
            )?;
            return Ok(State::Want);
        }
        self.expect(':')?;
        let key = Key::new(name).with_namespace(namespace);
        self.push_with(
            stack,
            Frame::Object {
                entries,
                key: Some(key),
                key_depth: 2,
            },
            depth,
        )?;
        Ok(State::Want)
    }

    /// `name`, `"quoted name"` or `prefix#name`.
    fn qualified_name(&mut self) -> Result<(String, Option<Arc<Namespace>>)> {
        self.skip_space()?;
        let start = self.pos;
        let first = self.simple_name()?;
        if self.peek() == Some('#') {
            let Some(prefix) = first.1 else {
                return Err(self.error("a quoted key cannot be a namespace prefix before `#`"));
            };
            self.pos += 1;
            let namespace = self.lookup_namespace(&prefix, start)?;
            let (name, _) = self.simple_name()?;
            return Ok((name, Some(namespace)));
        }
        Ok((first.0, None))
    }

    /// A bare or quoted name; the second item is the bare name, which may
    /// be a namespace prefix.
    fn simple_name(&mut self) -> Result<(String, Option<String>)> {
        match self.peek() {
            Some(quote @ ('"' | '\'')) => {
                self.pos += 1;
                Ok((self.string_body(quote)?, None))
            }
            _ => match self.peek_ident() {
                Some(word) => {
                    if super::writer::RESERVED.contains(&word) {
                        return Err(self.error(&format!(
                            "`{word}` is a reserved word and cannot be a key without quotes"
                        )));
                    }
                    self.pos += word.len();
                    Ok((word.to_owned(), Some(word.to_owned())))
                }
                None => Err(self.expected("a key")),
            },
        }
    }

    /// Applies `<~`, `as` and `to` after a value, or hands the value to the
    /// enclosing frame.
    fn postfix(&mut self, stack: &mut Vec<Frame>, value: Value) -> Result<Step> {
        self.skip_space()?;
        if self.rest().starts_with("<~") {
            self.pos += 2;
            let depth = self.last;
            self.push_with(stack, Frame::Metadata(value), depth)?;
            return Ok(Step::Next(State::Want));
        }
        let start = self.pos;
        if self.eat_word("as")? {
            self.skip_space()?;
            let Some(ty) = self.peek_ident() else {
                return Err(self.expected("a type name"));
            };
            self.pos += ty.len();
            if type_named(ty).is_none() {
                return Err(self.error_at(&format!("unknown type `{ty}`"), start));
            }
            self.skip_space()?;
            if self.peek() == Some('{') {
                let depth = self.last;
                self.push_with(stack, Frame::Schema(value, ty.to_owned()), depth)?;
                return Ok(Step::Next(State::Want));
            }
            let coerced =
                coerce(value, ty, None).map_err(|message| self.error_at(&message, start))?;
            let depth = self.last.max(1) + 1;
            return self.finished(depth, coerced).map(Step::Next);
        }
        if self.peek_ident() == Some("to")
            && let Some(range_start) = integer(&value)
        {
            self.pos += 2;
            self.skip_space()?;
            let end_value = self.number()?;
            let Some(end) = integer(&end_value) else {
                return Err(self.error_at("a range needs integer bounds", start));
            };
            let range = Value::Range(Range {
                start: range_start,
                end,
            });
            return self.finished(2, range).map(Step::Next);
        }
        match stack.pop() {
            None => Ok(Step::Done(value)),
            Some(frame) => {
                let depth = self.depths.pop().unwrap_or(0);
                self.deliver(stack, frame, depth, value).map(Step::Next)
            }
        }
    }

    /// Hands a finished value to the frame it belongs to.
    fn deliver(
        &mut self,
        stack: &mut Vec<Frame>,
        frame: Frame,
        depth: u32,
        value: Value,
    ) -> Result<State> {
        match frame {
            Frame::Array(mut items) => {
                items.push(value);
                let depth = depth.max(self.last);
                if self.eat(',')? {
                    if self.eat(']')? {
                        return self.finished(depth + 1, Value::array(items));
                    }
                    self.push_with(stack, Frame::Array(items), depth)?;
                    Ok(State::Want)
                } else if self.eat(']')? {
                    self.finished(depth + 1, Value::array(items))
                } else {
                    Err(self.expected("`,` or `]`"))
                }
            }
            Frame::Object {
                mut entries,
                key,
                key_depth,
            } => {
                let key = key.unwrap_or_else(|| Key::new(""));
                entries.push((key, value));
                let depth = depth.max(1 + key_depth.max(self.last));
                if self.eat(',')? {
                    if self.eat('}')? {
                        let object = Value::Object(Object::from_entries(entries));
                        return self.finished(depth + 1, object);
                    }
                    self.begin_entry(stack, entries, depth)
                } else if self.eat('}')? {
                    self.finished(depth + 1, Value::Object(Object::from_entries(entries)))
                } else {
                    Err(self.expected("`,` or `}`"))
                }
            }
            Frame::Attributes {
                name,
                namespace,
                mut attributes,
                pending,
            } => {
                attributes.push((pending, value));
                let depth = depth.max(1 + self.last.max(2));
                if self.eat(',')? {
                    let (attr_name, attr_ns) = self.qualified_name()?;
                    self.expect(':')?;
                    self.push_with(
                        stack,
                        Frame::Attributes {
                            name,
                            namespace,
                            attributes,
                            pending: qname(attr_name, attr_ns),
                        },
                        depth,
                    )?;
                    return Ok(State::Want);
                }
                if !self.eat(')')? {
                    return Err(self.expected("`,` or `)`"));
                }
                self.expect(':')?;
                let key = Key::new(name)
                    .with_namespace(namespace)
                    .with_attributes(Attributes::from_entries(attributes));
                match stack.last_mut() {
                    Some(Frame::Object {
                        key: slot,
                        key_depth,
                        ..
                    }) => {
                        *slot = Some(key);
                        *key_depth = 2 + depth;
                    }
                    _ => {
                        return Err(
                            self.error("attributes are allowed only on a key inside an object")
                        );
                    }
                }
                Ok(State::Want)
            }
            Frame::Metadata(target) => match value.plain() {
                Value::Object(metadata) => {
                    let depth = 1 + depth.max(self.last);
                    self.finished(depth, target.with_metadata(metadata.clone()))
                }
                other => Err(self.error(&format!(
                    "expected an Object after `<~`, found {}",
                    crate::error::a(other.type_name())
                ))),
            },
            Frame::Schema(target, ty) => match value.plain() {
                Value::Object(schema) => {
                    let coerced = coerce(target, &ty, Some(schema)).map_err(|m| self.error(&m))?;
                    let depth = 1 + depth.max(self.last);
                    self.finished(depth, coerced.with_metadata(schema.clone()))
                }
                other => Err(self.error(&format!(
                    "expected an Object as the schema of `as {ty}`, found {}",
                    crate::error::a(other.type_name())
                ))),
            },
            Frame::Do(mark) => {
                self.expect('}')?;
                self.scopes.truncate(mark);
                let depth = self.last + 1;
                self.finished(depth, value)
            }
            Frame::Paren => {
                self.expect(')')?;
                let depth = self.last;
                self.finished(depth, value)
            }
        }
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.pos;
        let bytes = self.rest().as_bytes();
        let mut end = 0;
        if bytes.first() == Some(&b'-') {
            end += 1;
        }
        let digits_start = end;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == digits_start {
            return Err(self.expected("a number"));
        }
        if end - digits_start > 1 && bytes.get(digits_start) == Some(&b'0') {
            return Err(self.error("a number cannot start with `0`"));
        }
        if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            end += 1;
            while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let mut exponent = end + 1;
            if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
                exponent += 1;
            }
            if bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
                end = exponent;
                while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
            }
        }
        let text = self.rest().get(..end).unwrap_or("");
        self.pos += end;
        if self.peek().is_some_and(is_ident_char) {
            return Err(self.expected("the end of the number"));
        }
        match Number::parse_bounded(text) {
            Some(Ok(number)) => Ok(Value::Number(number)),
            Some(Err(_)) => Err(self.error_at(&crate::error::number_out_of_range(text), start)),
            None => Err(self.error_at(&format!("`{text}` is not a valid number"), start)),
        }
    }

    /// A string body after its opening quote.
    fn string_body(&mut self, quote: char) -> Result<String> {
        let start = self.pos;
        let mut out = String::new();
        loop {
            // The quote, `\\` and `$` are ASCII: searched as bytes, 64 KiB
            // at a time, so that a long string calls the watch as it grows.
            let rest = self.rest();
            let window = crate::watch::char_floor(rest.as_bytes(), STRING_CHUNK);
            let found = memchr::memchr3(quote as u8, b'\\', b'$', &rest.as_bytes()[..window]);
            let Some(stop) = found else {
                if window == rest.len() {
                    return Err(self.error_at(
                        &format!("unexpected end of the input inside a string, expected `{quote}`"),
                        start.saturating_sub(1),
                    ));
                }
                out.push_str(rest.get(..window).unwrap_or(""));
                self.pos += window;
                self.progress.check(self.pos)?;
                continue;
            };
            out.push_str(rest.get(..stop).unwrap_or(""));
            self.pos += stop;
            match self.bump() {
                Some('\\') => self.escape(&mut out)?,
                Some('$') => {
                    return Err(self.error_at(
                        "string interpolation (`$`) is not allowed in `application/lina` input; escape it as `\\$`",
                        self.pos - 1,
                    ));
                }
                _ => return Ok(out),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<()> {
        let Some(ch) = self.bump() else {
            return Err(self.error("unexpected end of the input inside a string"));
        };
        match ch {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            '"' | '\'' | '\\' | '$' | '`' | '/' => out.push(ch),
            'u' => {
                let high = self.hex4()?;
                if let Some(ch) = char::from_u32(high) {
                    out.push(ch);
                } else {
                    if high >= 0xdc00 || !self.rest().starts_with("\\u") {
                        return Err(self.error("a Unicode escape contains an unpaired surrogate"));
                    }
                    self.pos += 2;
                    let low = self.hex4()?;
                    if !(0xdc00..0xe000).contains(&low) {
                        return Err(self.error("a Unicode escape contains an unpaired surrogate"));
                    }
                    let code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                    out.push(
                        char::from_u32(code).ok_or_else(|| self.error("invalid Unicode escape"))?,
                    );
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
        Ok(())
    }

    /// The digits of a `\u` escape: one to four hex digits, which must not
    /// run into other letters or digits.
    fn hex4(&mut self) -> Result<u32> {
        let rest = self.rest();
        let len = rest
            .bytes()
            .take(4)
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        let digits = rest.get(..len).unwrap_or("");
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error("a `\\u` escape needs one to four hexadecimal digits"));
        }
        self.pos += len;
        u32::from_str_radix(digits, 16)
            .map_err(|_| self.error("a `\\u` escape needs one to four hexadecimal digits"))
    }

    fn temporal(&mut self, start: usize) -> Result<Value> {
        let rest = self.rest();
        let Some(end) = rest
            .find(['|', '\n'])
            .filter(|&end| rest.as_bytes().get(end) == Some(&b'|'))
        else {
            return Err(self.error_at(
                "unexpected end of the line inside a date literal, expected `|`",
                start,
            ));
        };
        let body = rest.get(..end).unwrap_or("");
        self.pos += end + 1;
        temporal_literal(body)
            .ok_or_else(|| self.error_at(&format!("`|{body}|` is not a valid date literal"), start))
    }

    fn regex(&mut self, start: usize) -> Result<Value> {
        let rest = self.rest();
        let bytes = rest.as_bytes();
        let mut index = 0;
        loop {
            match bytes.get(index) {
                None | Some(b'\n') => {
                    return Err(self.error_at(
                        "unexpected end of the line inside a regular expression, expected `/`",
                        start,
                    ));
                }
                Some(b'\\') => index += 2,
                Some(b'/') => break,
                Some(_) => index += 1,
            }
        }
        // `\/` is an escaped `/`, as the writer prints it.
        let source = rest.get(..index).unwrap_or("").replace("\\/", "/");
        self.pos += index + 1;
        RegexValue::new(&source)
            .map(|regex| Value::Regex(Arc::new(regex)))
            .map_err(|error| self.error_at(&format!("invalid regular expression: {error}"), start))
    }
}

fn qname(name: String, namespace: Option<Arc<Namespace>>) -> QName {
    QName {
        name: name.into(),
        namespace,
    }
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) if number.is_integer() => number.to_i64(),
        _ => None,
    }
}

/// The type a name denotes in value or `as` position.
pub(crate) fn type_named(name: &str) -> Option<Type> {
    Some(match name {
        "Any" => Type::Any,
        "Nothing" => Type::Nothing,
        "Null" => Type::Null,
        "Boolean" => Type::Boolean,
        "Number" => Type::Number,
        "String" => Type::String,
        "Key" => Type::Key,
        "Object" => Type::Object(Default::default()),
        "Array" => Type::Array(Box::new(Type::Any)),
        "Date" => Type::Date,
        "Time" => Type::Time,
        "LocalTime" => Type::LocalTime,
        "DateTime" => Type::DateTime,
        "LocalDateTime" => Type::LocalDateTime,
        "TimeZone" => Type::TimeZone,
        "Period" => Type::Period,
        "Binary" => Type::Binary,
        "Regex" => Type::Regex,
        "Range" => Type::Range,
        "Namespace" => Type::Namespace,
        "Uri" => Type::Uri,
        "Type" => Type::Type(Box::new(Type::Any)),
        _ => return None,
    })
}

/// Classifies and parses the text between the bars of a temporal literal.
fn temporal_literal(body: &str) -> Option<Value> {
    if body.starts_with('P') || body.starts_with("-P") {
        return temporal::Period::parse(body).map(Value::Period);
    }
    let unsigned = body.strip_prefix(['+', '-']).unwrap_or(body);
    let year_digits = unsigned.bytes().take_while(u8::is_ascii_digit).count();
    if year_digits >= 4 && unsigned.as_bytes().get(year_digits) == Some(&b'-') {
        return match body.find('T') {
            Some(index) => {
                let time = body.get(index + 1..).unwrap_or("");
                if time.contains(['Z', 'z', '+', '-', '[']) {
                    temporal::parse_zoned(body).map(Value::datetime)
                } else {
                    temporal::parse_local_date_time(body).map(Value::LocalDateTime)
                }
            }
            None => temporal::parse_date(body).map(Value::Date),
        };
    }
    if body.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return if body.contains(['Z', 'z', '+', '-']) {
            temporal::parse_offset_time(body).map(Value::Time)
        } else {
            temporal::parse_local_time(body).map(Value::LocalTime)
        };
    }
    if body.is_empty() || body.contains(char::is_whitespace) {
        return None;
    }
    temporal::parse_time_zone(body).map(Value::TimeZone)
}

fn coercion_error(value: &Value, ty: &str) -> String {
    let shown = match scalar_text(value) {
        Some(text) => format!(" `{text}`"),
        None => String::new(),
    };
    format!("cannot convert {}{shown} to {ty}", value.type_name())
}

/// `value as ty`, with the schema properties of `as ty {…}` (only `base`
/// matters, for binaries).
fn coerce(value: Value, ty: &str, schema: Option<&Object>) -> std::result::Result<Value, String> {
    let kind = value.type_name();
    if kind == ty || ty == "Any" {
        return Ok(value);
    }
    let fail = |value: &Value| Err(coercion_error(value, ty));
    let plain = value.plain();
    match (ty, plain) {
        ("String", Value::Key(key)) => Ok(Value::from(&*key.name)),
        ("String", Value::Type(t)) => Ok(Value::from(t.name())),
        ("String", Value::Binary(bytes)) => {
            Ok(Value::from(String::from_utf8_lossy(bytes).into_owned()))
        }
        ("String", other) => match scalar_text(other) {
            Some(text) => Ok(Value::from(text.into_owned())),
            None => fail(other),
        },
        ("Number", Value::String(text)) => match Number::parse(text.trim()) {
            Some(number) => Ok(Value::Number(number)),
            None => fail(plain),
        },
        ("Boolean", Value::String(text)) => match text.trim() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => fail(plain),
        },
        ("Binary", Value::String(text)) => {
            let base = schema
                .and_then(|schema| schema.get("base"))
                .and_then(|base| scalar_text(base).map(|text| text.into_owned()));
            match base.as_deref() {
                None => Ok(Value::binary(text.as_bytes().to_vec())),
                Some("64") => base64::engine::general_purpose::STANDARD
                    .decode(text.as_bytes())
                    .map(Value::binary)
                    .or_else(|_| fail(plain)),
                Some("16") => decode_hex(text)
                    .map(Value::binary)
                    .ok_or_else(|| coercion_error(plain, ty)),
                Some(other) => Err(format!(
                    "`{other}` is not a valid binary base: expected `64` or `16`"
                )),
            }
        }
        ("Key", Value::String(text)) => Ok(Value::Key(Arc::new(Key::new(&**text)))),
        ("Namespace", Value::Object(object)) => {
            let uri = object
                .get("uri")
                .and_then(|uri| scalar_text(uri).map(|t| t.into_owned()));
            let prefix = object
                .get("prefix")
                .and_then(|prefix| scalar_text(prefix).map(|t| t.into_owned()));
            match (uri, prefix) {
                (Some(uri), Some(prefix)) => {
                    Ok(Value::Namespace(Arc::new(Namespace::new(prefix, uri))))
                }
                _ => fail(plain),
            }
        }
        ("Regex", Value::String(text)) => RegexValue::new(text)
            .map(|regex| Value::Regex(Arc::new(regex)))
            .map_err(|error| format!("invalid regular expression: {error}")),
        ("Date", Value::String(text)) => temporal::parse_date(text)
            .map(Value::Date)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("Time", Value::String(text)) => temporal::parse_offset_time(text)
            .map(Value::Time)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("LocalTime", Value::String(text)) => temporal::parse_local_time(text)
            .map(Value::LocalTime)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("DateTime", Value::String(text)) => temporal::parse_zoned(text)
            .map(Value::datetime)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("DateTime", Value::LocalDateTime(local)) => temporal::Offset::UTC
            .to_timestamp(*local)
            .map(|timestamp| Value::datetime(timestamp.to_zoned(temporal::TimeZone::UTC)))
            .map_err(|_| coercion_error(plain, ty)),
        ("LocalDateTime", Value::String(text)) => temporal::parse_local_date_time(text)
            .map(Value::LocalDateTime)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("TimeZone", Value::String(text)) => temporal::parse_time_zone(text)
            .map(Value::TimeZone)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("Period", Value::String(text)) => temporal::Period::parse(text)
            .map(Value::Period)
            .ok_or_else(|| coercion_error(plain, ty)),
        ("Array", Value::Range(_)) => Ok(value),
        _ => fail(plain),
    }
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    bytes
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(text, 16).ok()
        })
        .collect()
}
