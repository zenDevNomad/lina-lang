//! An iterative, linear-time, strict JSON reader (RFC 8259): commas are
//! required, a trailing comma, an unclosed container and any text after
//! the value are errors, the same for every input, streamed or not.
//!
//! Numbers keep their exact decimal value and scale (`1e30` is `1E+30`).
//! An unpaired surrogate escape is an error.

use std::io::Read;

use lina_value::{Interner, Key, Number, Object, Value};

use crate::error::{FormatError, Result};
use crate::watch::{LongText, Progress};

/// The deepest nesting the JSON reader accepts.
pub const JSON_MAX_DEPTH: usize = crate::MAX_DEPTH;

/// A source of UTF-8 bytes.
pub(crate) trait Source {
    fn peek(&mut self) -> Result<Option<u8>>;
    /// The current window, without refilling. A token entirely inside
    /// it can be read in place. A partial token takes the buffered path.
    fn buffered(&self) -> &[u8];
    fn advance(&mut self, count: usize);

    #[inline]
    fn bump(&mut self) {
        self.advance(1);
    }
}

/// A byte slice source.
pub(crate) struct SliceSource<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> SliceSource<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> SliceSource<'a> {
        SliceSource { bytes, position: 0 }
    }
}

impl Source for SliceSource<'_> {
    #[inline]
    fn peek(&mut self) -> Result<Option<u8>> {
        Ok(self.bytes.get(self.position).copied())
    }

    #[inline]
    fn buffered(&self) -> &[u8] {
        // Keep the same bound between watch calls as for a reader.
        let rest = &self.bytes[self.position..];
        &rest[..rest.len().min(STRING_CHUNK)]
    }

    #[inline]
    fn advance(&mut self, count: usize) {
        self.position += count;
    }
}

/// The bytes of a string read between two calls of the watch.
const STRING_CHUNK: usize = 64 * 1024;

/// A buffered `Read` source.
pub(crate) struct ReadSource<R: Read> {
    reader: R,
    buffer: Vec<u8>,
    position: usize,
    filled: usize,
    eof: bool,
}

impl<R: Read> ReadSource<R> {
    pub(crate) fn new(reader: R) -> ReadSource<R> {
        ReadSource {
            reader,
            buffer: vec![0; 64 * 1024],
            position: 0,
            filled: 0,
            eof: false,
        }
    }
}

impl<R: Read> ReadSource<R> {
    /// Reads the next part of the input once the buffer is used up.
    #[cold]
    #[inline(never)]
    fn refill(&mut self) -> Result<Option<u8>> {
        if self.eof {
            return Ok(None);
        }
        loop {
            match self.reader.read(&mut self.buffer) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(None);
                }
                Ok(read) => {
                    self.position = 0;
                    self.filled = read;
                    return Ok(Some(self.buffer[0]));
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(FormatError::io(&error)),
            }
        }
    }
}

impl<R: Read> Source for ReadSource<R> {
    #[inline]
    fn peek(&mut self) -> Result<Option<u8>> {
        match self.buffer.get(self.position) {
            Some(byte) if self.position < self.filled => Ok(Some(*byte)),
            _ => self.refill(),
        }
    }

    #[inline]
    fn buffered(&self) -> &[u8] {
        &self.buffer[self.position..self.filled]
    }

    #[inline]
    fn advance(&mut self, count: usize) {
        self.position += count;
    }
}

struct Frame {
    kind: Kind,
}

enum Kind {
    Array(Vec<Value>),
    Object {
        entries: Vec<(Key, Value)>,
        key: Option<Key>,
    },
}

/// The data path of the value being read inside the open containers.
fn stack_path(stack: &[Frame]) -> String {
    let mut path = String::new();
    for frame in stack {
        match &frame.kind {
            Kind::Array(items) => path.push_str(&crate::index_segment(items.len())),
            Kind::Object { key: Some(key), .. } => path.push_str(&crate::key_segment(&key.name)),
            Kind::Object { .. } => {}
        }
    }
    path
}

/// What the parser expects next inside the innermost container.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Just after `[` or `{`.
    Open,
    /// After an item or an entry value.
    AfterValue,
    /// After a comma.
    AfterComma,
}

/// String values up to this many bytes are shared between records.
const SHARED_VALUE_LEN: usize = 16;

pub(crate) struct Parser<S: Source> {
    source: S,
    line: u64,
    column: u64,
    /// Remember the text of numbers whose text is not their canonical form.
    keep_number_text: bool,
    /// Object keys and short values repeat across records. The interner
    /// bounds the two tables separately.
    strings: Interner,
    /// Emptied buffers of finished containers, reused for the next ones;
    /// a container's value gets a copy of exactly its size.
    pools: Pools,
    /// Reused for the text of each string and number.
    scratch: Vec<u8>,
    /// The deepest nesting accepted.
    pub(crate) max_depth: usize,
    /// The host's watch, called as values are read and as long strings
    /// grow.
    progress: Progress,
    /// The bytes of the strings read so far, which the watch is given.
    text_read: usize,
}

impl<S: Source> Parser<S> {
    pub(crate) fn new(source: S) -> Parser<S> {
        Parser {
            source,
            line: 1,
            column: 1,
            keep_number_text: false,
            strings: Interner::new(),
            pools: Pools::default(),
            scratch: Vec::new(),
            max_depth: JSON_MAX_DEPTH,
            progress: Progress::default(),
            text_read: 0,
        }
    }

    /// The parser, remembering the text of numbers as inputs do.
    pub(crate) fn keeping_number_text(mut self) -> Parser<S> {
        self.keep_number_text = true;
        self
    }

    /// The parser with the depth limit and the watch `props` set.
    pub(crate) fn limited(mut self, props: &crate::Properties) -> Parser<S> {
        self.max_depth = props.max_depth();
        self.progress = props.progress();
        self
    }

    fn error(&self, message: impl Into<String>) -> FormatError {
        FormatError::at(message, self.line, self.column)
    }

    /// ``unexpected character `x`, expected …`` for the character at hand.
    fn unexpected(&mut self, expected: &str) -> FormatError {
        let found = self.peek().ok().flatten();
        self.error(format!(
            "{}, expected {expected}",
            crate::error::unexpected_byte(found)
        ))
    }

    #[inline]
    fn peek(&mut self) -> Result<Option<u8>> {
        self.source.peek()
    }

    #[inline]
    fn bump(&mut self, byte: u8) {
        self.source.bump();
        if byte == b'\n' {
            self.line += 1;
            self.column = 1;
        } else if byte & 0xC0 != 0x80 {
            self.column += 1;
        }
    }

    fn skip_whitespace(&mut self) -> Result<Option<u8>> {
        loop {
            match self.peek()? {
                Some(byte @ (b' ' | b'\t' | b'\n' | b'\r')) => self.bump(byte),
                other => return Ok(other),
            }
        }
    }

    /// Skips a UTF-8 byte order mark at the start of the input.
    pub(crate) fn skip_bom(&mut self) -> Result<()> {
        if self.peek()? == Some(0xEF) {
            self.source.bump();
            for expected in [0xBB, 0xBF] {
                if self.peek()? == Some(expected) {
                    self.source.bump();
                } else {
                    return Err(self.unexpected("a value"));
                }
            }
        }
        Ok(())
    }

    /// Reads the document's value; anything but whitespace after it is
    /// an error (`read("[1] x", "json")` fails).
    pub(crate) fn document(&mut self) -> Result<Value> {
        self.skip_bom()?;
        let value = self.value()?;
        self.end_of_input()?;
        Ok(value)
    }

    /// Fails unless only whitespace is left.
    pub(crate) fn end_of_input(&mut self) -> Result<()> {
        match self.skip_whitespace()? {
            None => Ok(()),
            Some(byte) => Err(self.error(format!(
                "{}, expected the end of the input",
                crate::error::unexpected_byte(Some(byte))
            ))),
        }
    }

    /// Reads one complete value at the current position.
    pub(crate) fn value(&mut self) -> Result<Value> {
        let mut stack: Vec<Frame> = Vec::new();
        let value = self
            .value_in(&mut stack)
            .map_err(|error| error.with_data_path(|| stack_path(&stack)));
        // A run stopped while reading holds the containers read so far,
        // millions of values in a large input: they go to the dropping
        // thread at once, not item by item.
        lina_value::drop_later(stack);
        value
    }

    /// [`Parser::value`] with the stack of open containers kept by the
    /// caller, so that an error can name the path it happened at.
    fn value_in(&mut self, stack: &mut Vec<Frame>) -> Result<Value> {
        let mut state = State::Open;
        loop {
            // Consume a separator and the following member in the same pass.
            // A closing delimiter is only legal before a comma or in an empty
            // container. Keep the key on its frame until its value is complete
            // so that a nested error can report the full path.
            let mut next = self.skip_whitespace()?;
            if state == State::AfterValue && next == Some(b',') {
                self.bump(b',');
                state = State::AfterComma;
                next = self.skip_whitespace()?;
            }
            let completed = match stack.last_mut().map(|frame| &mut frame.kind) {
                None => self.start_value(stack, next)?,
                Some(Kind::Array(_)) => match next {
                    None => return Err(self.end_error(stack)),
                    Some(b']') if state != State::AfterComma => {
                        self.bump(b']');
                        Some(pop(stack, &mut self.pools))
                    }
                    Some(_) if state == State::AfterValue => {
                        return Err(self.unexpected("`,` or `]`"));
                    }
                    _ => self.start_value(stack, next)?,
                },
                Some(Kind::Object { key, .. }) => match next {
                    None => return Err(self.end_error(stack)),
                    Some(b'}') if state != State::AfterComma => {
                        self.bump(b'}');
                        Some(pop(stack, &mut self.pools))
                    }
                    Some(_) if state == State::AfterValue => {
                        return Err(self.unexpected("`,` or `}`"));
                    }
                    Some(b'"') => {
                        self.bump(b'"');
                        let name = self.string_body(Interner::key)?;
                        if self.skip_whitespace()? != Some(b':') {
                            return Err(self.unexpected("`:`"));
                        }
                        self.bump(b':');
                        *key = Some(name);
                        let first = self.skip_whitespace()?;
                        self.start_value(stack, first)?
                    }
                    _ => return Err(self.unexpected("a key")),
                },
            };
            let Some(value) = completed else {
                // A container was opened.
                state = State::Open;
                continue;
            };
            self.progress.check(self.text_read)?;
            // Attach the completed value to its parent.
            match stack.last_mut() {
                None => return Ok(value),
                Some(Frame {
                    kind: Kind::Array(items),
                    ..
                }) => items.push(value),
                Some(Frame {
                    kind: Kind::Object { entries, key },
                    ..
                }) => {
                    let name = key.take().unwrap_or_else(|| Key::new(""));
                    entries.push((name, value));
                }
            }
            state = State::AfterValue;
        }
    }

    /// The error for the end of the input inside the innermost container.
    fn end_error(&self, stack: &[Frame]) -> FormatError {
        let close = match stack.last() {
            Some(Frame {
                kind: Kind::Array(_),
            }) => ']',
            _ => '}',
        };
        self.error(format!("unexpected end of the input, expected `{close}`"))
    }

    /// Reads a scalar, or opens a container by pushing a frame and
    /// returning `None`.
    fn start_value(&mut self, stack: &mut Vec<Frame>, first: Option<u8>) -> Result<Option<Value>> {
        let Some(byte) = first else {
            return Err(self.error("unexpected end of the input, expected a value"));
        };
        match byte {
            b'{' | b'[' => {
                if stack.len() >= self.max_depth {
                    return Err(crate::depth_error_at(self.max_depth).with_location(
                        crate::Location::Text {
                            line: self.line,
                            column: self.column,
                        },
                    ));
                }
                self.bump(byte);
                let kind = if byte == b'{' {
                    Kind::Object {
                        entries: self.pools.entries.pop().unwrap_or_default(),
                        key: None,
                    }
                } else {
                    Kind::Array(self.pools.items.pop().unwrap_or_default())
                };
                stack.push(Frame { kind });
                Ok(None)
            }
            b'"' => {
                self.bump(b'"');
                Ok(Some(self.string_body(|strings, text| {
                    if text.len() <= SHARED_VALUE_LEN {
                        Value::String(strings.intern(text))
                    } else {
                        Value::from(text)
                    }
                })?))
            }
            b't' => self.literal(b"true", Value::Bool(true)).map(Some),
            b'f' => self.literal(b"false", Value::Bool(false)).map(Some),
            b'n' => self.literal(b"null", Value::Null).map(Some),
            b'-' | b'0'..=b'9' => self.number().map(Some),
            _ => Err(self.error(format!(
                "{}, expected a value",
                crate::error::unexpected_byte(Some(byte))
            ))),
        }
    }

    fn literal(&mut self, word: &[u8], value: Value) -> Result<Value> {
        if self.source.buffered().starts_with(word) {
            self.source.advance(word.len());
            self.column += word.len() as u64;
            return Ok(value);
        }
        // At a read boundary or on malformed input, locate the first bad byte.
        for expected in word {
            match self.peek()? {
                Some(byte) if byte == *expected => self.bump(byte),
                found => {
                    return Err(self.error(format!(
                        "{}, expected `{}`",
                        crate::error::unexpected_byte(found),
                        String::from_utf8_lossy(word)
                    )));
                }
            }
        }
        Ok(value)
    }

    fn digits(&mut self, text: &mut String) -> Result<()> {
        match self.peek()? {
            Some(byte @ b'0'..=b'9') => {
                self.bump(byte);
                text.push(char::from(byte));
            }
            _ => return Err(self.unexpected("a digit")),
        }
        while let Some(byte @ b'0'..=b'9') = self.peek()? {
            self.bump(byte);
            text.push(char::from(byte));
            if text.len().is_multiple_of(STRING_CHUNK) {
                self.progress
                    .check(self.text_read.saturating_add(text.len()))?;
            }
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Value> {
        if let Some((number, len)) = short_integer(self.source.buffered()) {
            self.source.advance(len);
            self.column += len as u64;
            return Ok(Value::Number(Number::from_i64(number)));
        }
        let mut buffer = std::mem::take(&mut self.scratch);
        buffer.clear();
        let mut text = String::from_utf8(buffer).unwrap_or_default();
        if self.peek()? == Some(b'-') {
            self.bump(b'-');
            text.push('-');
        }
        match self.peek()? {
            Some(b'0') => {
                self.bump(b'0');
                text.push('0');
                if let Some(byte @ b'0'..=b'9') = self.peek()? {
                    return Err(self.error(format!(
                        "a JSON number cannot have a leading zero: `{text}{}`",
                        char::from(byte)
                    )));
                }
            }
            _ => self.digits(&mut text)?,
        }
        if self.peek()? == Some(b'.') {
            self.bump(b'.');
            text.push('.');
            self.digits(&mut text)?;
        }
        if let Some(byte @ (b'e' | b'E')) = self.peek()? {
            self.bump(byte);
            text.push(char::from(byte));
            if let Some(sign @ (b'+' | b'-')) = self.peek()? {
                self.bump(sign);
                text.push(char::from(sign));
            }
            self.digits(&mut text)?;
        }
        // The text follows JSON's grammar, so only its size can fail: the
        // bounds of a result (dynamic.md 4.6.3), checked before parsing.
        let number = match Number::parse_bounded(&text) {
            Some(Ok(number)) => number,
            _ => return Err(self.error(crate::error::number_out_of_range(&text))),
        };
        let number = if self.keep_number_text
            && needs_source_text(&text)
            && number.to_canonical_string() != text
        {
            Number::with_source_text(number, &text)
        } else {
            number
        };
        self.scratch = text.into_bytes();
        Ok(Value::Number(number))
    }

    /// Reads a string after its opening quote and passes its text to `finish`.
    #[inline]
    fn string_body<T>(&mut self, finish: impl FnOnce(&mut Interner, &str) -> T) -> Result<T> {
        let window = self.source.buffered();
        if let Some(len) = window.iter().position(|byte| !plain_string_byte(*byte))
            && window[len] == b'"'
            && let Ok(text) = std::str::from_utf8(&window[..len])
        {
            let width = if text.is_ascii() {
                len
            } else {
                text.chars().count()
            };
            self.column += width as u64 + 1;
            self.text_read = self.text_read.saturating_add(len);
            let result = finish(&mut self.strings, text);
            self.source.advance(len + 1);
            return Ok(result);
        }
        self.buffered_string(finish)
    }

    /// Escapes and strings crossing read boundaries need an owned buffer.
    fn buffered_string<T>(&mut self, finish: impl FnOnce(&mut Interner, &str) -> T) -> Result<T> {
        let mut bytes = std::mem::take(&mut self.scratch);
        bytes.clear();
        // A long string calls the watch as it grows, and moves its text
        // here a chunk at a time, checked as UTF-8.
        let mut long = LongText::default();
        loop {
            if bytes.len() >= STRING_CHUNK {
                self.progress
                    .check(self.text_read.saturating_add(long.len() + bytes.len()))?;
                if long.take(&mut bytes).is_none() {
                    return Err(self.error("the string ending here is not valid UTF-8"));
                }
            }
            // Runs of bytes that need no attention, at once.
            let window = self.source.buffered();
            let count = window
                .iter()
                .position(|byte| !plain_string_byte(*byte))
                .unwrap_or(window.len());
            let plain = &window[..count];
            self.column += plain.iter().filter(|byte| **byte & 0xC0 != 0x80).count() as u64;
            bytes.extend_from_slice(plain);
            self.source.advance(count);
            let Some(byte) = self.peek()? else {
                return Err(
                    self.error("unexpected end of the input inside a string, expected `\"`")
                );
            };
            match byte {
                b'"' => {
                    self.bump(byte);
                    break;
                }
                b'\\' => {
                    self.bump(byte);
                    self.escape(&mut bytes)?;
                }
                0x00..=0x1F => {
                    return Err(self.error(format!(
                        "unexpected control character U+{byte:04X} inside a string"
                    )));
                }
                _ => {
                    self.bump(byte);
                    bytes.push(byte);
                }
            }
        }
        self.text_read = self.text_read.saturating_add(long.len() + bytes.len());
        if !long.is_empty() {
            let Some(text) = long.finish(&bytes) else {
                return Err(self.error("the string ending here is not valid UTF-8"));
            };
            self.scratch = bytes;
            return Ok(finish(&mut self.strings, &text));
        }
        let result = match std::str::from_utf8(&bytes) {
            Ok(text) => finish(&mut self.strings, text),
            Err(_) => {
                return Err(self.error("the string ending here is not valid UTF-8"));
            }
        };
        self.scratch = bytes;
        Ok(result)
    }

    fn hex4(&mut self) -> Result<u32> {
        let mut code = 0u32;
        for _ in 0..4 {
            let digit = match self.peek()? {
                Some(byte) => {
                    let digit = char::from(byte).to_digit(16);
                    self.bump(byte);
                    digit
                }
                None => None,
            };
            match digit {
                Some(digit) => code = code * 16 + digit,
                None => {
                    return Err(self.error("a `\\u` escape needs four hexadecimal digits"));
                }
            }
        }
        Ok(code)
    }

    fn escape(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let Some(byte) = self.peek()? else {
            return Err(self.error("unexpected end of the input inside an escape"));
        };
        self.bump(byte);
        let simple = match byte {
            b'"' => Some('"'),
            b'\\' => Some('\\'),
            b'/' => Some('/'),
            b'b' => Some('\u{8}'),
            b'f' => Some('\u{c}'),
            b'n' => Some('\n'),
            b'r' => Some('\r'),
            b't' => Some('\t'),
            b'u' => None,
            other => {
                return Err(self.error(format!(
                    "{} after `\\`, expected an escape such as `\\n` or `\\u0041`",
                    crate::error::unexpected_byte(Some(other))
                )));
            }
        };
        let ch = match simple {
            Some(ch) => ch,
            None => {
                let code = self.hex4()?;
                let lone = |code: u32| {
                    format!(
                        "the escape `\\u{code:04X}` is half of a surrogate pair, without its other half"
                    )
                };
                if (0xD800..0xDC00).contains(&code) {
                    // A high surrogate; it must be followed by an escaped
                    // low one.
                    if self.peek()? != Some(b'\\') {
                        return Err(self.error(lone(code)));
                    }
                    self.bump(b'\\');
                    if self.peek()? != Some(b'u') {
                        return Err(self.error(lone(code)));
                    }
                    self.bump(b'u');
                    let low = self.hex4()?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.error(lone(code)));
                    }
                    let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                    char::from_u32(combined).ok_or_else(|| self.error(lone(code)))?
                } else {
                    char::from_u32(code).ok_or_else(|| self.error(lone(code)))?
                }
            }
        };
        let mut buffer = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
        Ok(())
    }
}

/// An integer with at most 18 digits always fits an i64. Only consume
/// it when a delimiter is already visible. The full parser checks
/// fractions, exponents, leading zeroes, `-0` and incomplete tokens.
#[inline]
fn short_integer(window: &[u8]) -> Option<(i64, usize)> {
    let negative = window.first() == Some(&b'-');
    let digits = &window[usize::from(negative)..];
    if digits.first() == Some(&b'0') && (negative || digits.get(1).is_some_and(u8::is_ascii_digit))
    {
        return None;
    }
    let mut value = 0i64;
    for (i, &byte) in digits.iter().take(19).enumerate() {
        match byte {
            b'0'..=b'9' if i < 18 => value = value * 10 + i64::from(byte - b'0'),
            b',' | b']' | b'}' | b' ' | b'\r' | b'\n' | b'\t' if i != 0 => {
                return Some((
                    if negative { -value } else { value },
                    i + usize::from(negative),
                ));
            }
            _ => return None,
        }
    }
    None
}

/// False for number text that is surely canonical: digits without a
/// leading zero, optionally negative, as most numbers are written. Others
/// (`1.50`, `1e2`, `-0`) are compared with their canonical form.
fn needs_source_text(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.bytes().all(|byte| byte.is_ascii_digit()) || digits.starts_with('0')
}

/// A byte `string_body` copies without looking at it: not a quote, a
/// backslash or a control character.
fn plain_string_byte(byte: u8) -> bool {
    !matches!(byte, b'"' | b'\\' | 0x00..=0x1F)
}

/// Buffers for the items and entries of containers being read.
#[derive(Default)]
struct Pools {
    items: Vec<Vec<Value>>,
    entries: Vec<Vec<(Key, Value)>>,
}

impl Pools {
    /// Buffers are kept for this many open containers; deeper ones
    /// allocate their own.
    const DEPTH: usize = 64;
}

/// Container buffers of at least this many bytes are shrunk in place
/// instead of copied.
const LARGE_BUFFER: usize = 256 * 1024;

fn pop(stack: &mut Vec<Frame>, pools: &mut Pools) -> Value {
    // A finished container never grows again: its value is one allocation
    // of exactly its size, and the growing buffer is kept for the next.
    // Shrinking in place would leave allocators holding the grown block.
    match stack.pop().map(|frame| frame.kind) {
        // A large buffer is a block of its own pages, which shrinking
        // returns before the items are copied.
        Some(Kind::Array(mut items))
            if items.capacity() * std::mem::size_of::<Value>() >= LARGE_BUFFER =>
        {
            items.shrink_to_fit();
            Value::array(items)
        }
        Some(Kind::Array(mut items)) => {
            let array = Value::Array(items.drain(..).collect());
            if pools.items.len() < Pools::DEPTH {
                pools.items.push(items);
            }
            array
        }
        // An object is one allocation of exactly its entries.
        Some(Kind::Object { mut entries, .. }) => {
            let object = Object::from_exact(entries.drain(..));
            if pools.entries.len() < Pools::DEPTH
                && entries.capacity() * std::mem::size_of::<(Key, Value)>() < LARGE_BUFFER
            {
                pools.entries.push(entries);
            }
            Value::Object(object)
        }
        None => Value::Null,
    }
}

/// The items of a top-level array, read one by one. The document is read
/// as strictly as a whole one: the rest of it after the array is checked.
pub(crate) struct RecordIter<S: Source> {
    parser: Parser<S>,
    state: RecordState,
    /// With a path, the items of the array at that path of nested objects
    /// (the first entry with each name), and nothing when there is none.
    path: Option<Vec<String>>,
    /// The objects entered on the way to the path's array, still open.
    open: usize,
    /// Just after a comma between items, where `]` may not follow.
    after_comma: bool,
}

enum RecordState {
    Start,
    InArray { after_value: bool },
    Done,
}

impl<S: Source> RecordIter<S> {
    pub(crate) fn new(parser: Parser<S>) -> RecordIter<S> {
        RecordIter {
            parser,
            state: RecordState::Start,
            path: None,
            open: 0,
            after_comma: false,
        }
    }

    /// The items of the array at `path`, as the selectors `payload.a.b`
    /// select it. Nothing when the document has no array there.
    pub(crate) fn at_path(parser: Parser<S>, path: Vec<String>) -> RecordIter<S> {
        RecordIter {
            parser,
            state: RecordState::Start,
            path: Some(path),
            open: 0,
            after_comma: false,
        }
    }

    /// Moves to the value at `path`: past the key of the first entry with
    /// each name. False when an enclosing value is not an object or has no
    /// such entry; the reader is then just after a complete value (or
    /// before the value that is not an object, with `at_value`).
    fn descend(&mut self, path: &[String]) -> Result<Descent> {
        for segment in path {
            if self.parser.skip_whitespace()? != Some(b'{') {
                return Ok(Descent::AtValue);
            }
            self.parser.bump(b'{');
            self.open += 1;
            let mut first = true;
            loop {
                match self.parser.skip_whitespace()? {
                    Some(b'}') if first => {
                        self.parser.bump(b'}');
                        self.open -= 1;
                        return Ok(Descent::AfterValue);
                    }
                    Some(b'"') => self.parser.bump(b'"'),
                    _ => return Err(self.parser.unexpected("a key")),
                }
                first = false;
                let matches = self
                    .parser
                    .string_body(|_, name| name == segment.as_str())?;
                if self.parser.skip_whitespace()? != Some(b':') {
                    return Err(self.parser.unexpected("`:`"));
                }
                self.parser.bump(b':');
                self.parser.skip_whitespace()?;
                if matches {
                    break;
                }
                self.parser.value()?;
                match self.parser.skip_whitespace()? {
                    Some(b',') => self.parser.bump(b','),
                    Some(b'}') => {
                        self.parser.bump(b'}');
                        self.open -= 1;
                        return Ok(Descent::AfterValue);
                    }
                    _ => return Err(self.parser.unexpected("`,` or `}`")),
                }
            }
        }
        Ok(Descent::Found)
    }

    /// Reads the rest of the objects [`RecordIter::descend`] entered, each
    /// after one of its values, and checks that the input ends there.
    fn finish(&mut self) -> Result<()> {
        while self.open > 0 {
            match self.parser.skip_whitespace()? {
                Some(b',') => {
                    self.parser.bump(b',');
                    match self.parser.skip_whitespace()? {
                        Some(b'"') => self.parser.bump(b'"'),
                        _ => return Err(self.parser.unexpected("a key")),
                    }
                    self.parser.string_body(|_, _| ())?;
                    if self.parser.skip_whitespace()? != Some(b':') {
                        return Err(self.parser.unexpected("`:`"));
                    }
                    self.parser.bump(b':');
                    self.parser.skip_whitespace()?;
                    self.parser.value()?;
                }
                Some(b'}') => {
                    self.parser.bump(b'}');
                    self.open -= 1;
                }
                None => {
                    return Err(self
                        .parser
                        .error("unexpected end of the input, expected `}`"));
                }
                Some(_) => return Err(self.parser.unexpected("`,` or `}`")),
            }
        }
        self.parser.end_of_input()
    }

    fn step(&mut self) -> Result<Option<Value>> {
        loop {
            match self.state {
                RecordState::Done => return Ok(None),
                RecordState::Start => {
                    self.parser.skip_bom()?;
                    self.state = RecordState::Done;
                    if let Some(path) = self.path.take() {
                        let descent = self.descend(&path)?;
                        self.path = Some(path);
                        let at_array = match descent {
                            Descent::Found => self.parser.skip_whitespace()? == Some(b'['),
                            Descent::AtValue | Descent::AfterValue => false,
                        };
                        if !at_array {
                            // No array at the path: no records, but the
                            // document must still be well-formed.
                            if !matches!(descent, Descent::AfterValue) {
                                self.parser.skip_whitespace()?;
                                self.parser.value()?;
                            }
                            self.finish()?;
                            return Ok(None);
                        }
                    }
                    match self.parser.skip_whitespace()? {
                        Some(b'[') => {
                            self.parser.bump(b'[');
                            self.state = RecordState::InArray { after_value: false };
                        }
                        _ => {
                            let value = self.parser.value()?;
                            self.parser.end_of_input()?;
                            return Ok(Some(value));
                        }
                    }
                }
                RecordState::InArray { after_value } => match self.parser.skip_whitespace()? {
                    None => {
                        self.state = RecordState::Done;
                        return Err(self
                            .parser
                            .error("unexpected end of the input, expected `]`"));
                    }
                    Some(b']') if after_value || !self.after_comma => {
                        self.parser.bump(b']');
                        self.state = RecordState::Done;
                        self.finish()?;
                        return Ok(None);
                    }
                    Some(b',') if after_value => {
                        self.parser.bump(b',');
                        self.state = RecordState::InArray { after_value: false };
                        self.after_comma = true;
                    }
                    Some(byte) if after_value => {
                        return Err(self.parser.error(format!(
                            "{}, expected `,` or `]`",
                            crate::error::unexpected_byte(Some(byte))
                        )));
                    }
                    Some(byte @ (b',' | b']')) => {
                        return Err(self.parser.error(format!(
                            "{}, expected a value",
                            crate::error::unexpected_byte(Some(byte))
                        )));
                    }
                    Some(_) => {
                        let value = self.parser.value()?;
                        self.state = RecordState::InArray { after_value: true };
                        self.after_comma = false;
                        return Ok(Some(value));
                    }
                },
            }
        }
    }
}

/// Where [`RecordIter::descend`] stopped.
enum Descent {
    /// At the value of the path.
    Found,
    /// Before a value on the way that is not an object.
    AtValue,
    /// After an object on the way that has no entry of the name.
    AfterValue,
}

impl<S: Source> Iterator for RecordIter<S> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        match self.step() {
            Ok(Some(value)) => Some(Ok(value)),
            Ok(None) => None,
            Err(error) => {
                self.state = RecordState::Done;
                Some(Err(error))
            }
        }
    }
}

/// How a document is read: inputs of a script keep number text, `read`
/// does not. Both are strict.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReadMode {
    pub keep_number_text: bool,
    /// The deepest nesting accepted; `None` is [`JSON_MAX_DEPTH`].
    pub max_depth: Option<usize>,
}

/// Parses one JSON text after another (the lines of NDJSON), sharing key
/// names and short strings between them as one document's records do.
#[derive(Default)]
pub(crate) struct Documents {
    strings: Interner,
    /// The host's watch, called as the documents are read.
    progress: Progress,
}

impl Documents {
    /// Documents read with the host's watch.
    pub(crate) fn watched(progress: Progress) -> Documents {
        Documents {
            progress,
            ..Documents::default()
        }
    }

    /// Parses `text` as one strict JSON document: text after the value is
    /// an error.
    pub(crate) fn parse(&mut self, text: &[u8]) -> Result<Value> {
        let mut parser = Parser::new(SliceSource::new(text));
        parser.progress = self.progress.clone();
        std::mem::swap(&mut parser.strings, &mut self.strings);
        let result = parser.document();
        std::mem::swap(&mut parser.strings, &mut self.strings);
        result
    }
}

/// Reads a document from `reader` as [`read_bytes`] reads its bytes,
/// without holding them.
pub(crate) fn read_reader(
    reader: &mut dyn Read,
    mode: ReadMode,
    progress: Progress,
) -> Result<Value> {
    let mut parser = Parser::new(ReadSource::new(reader));
    parser.keep_number_text = mode.keep_number_text;
    parser.max_depth = mode.max_depth.unwrap_or(JSON_MAX_DEPTH);
    parser.progress = progress;
    parser.document()
}

/// Reads a document, calling the host's watch through `progress` as it
/// goes.
pub(crate) fn read_bytes(bytes: &[u8], mode: ReadMode, progress: Progress) -> Result<Value> {
    let mut parser = Parser::new(SliceSource::new(bytes));
    parser.keep_number_text = mode.keep_number_text;
    parser.max_depth = mode.max_depth.unwrap_or(JSON_MAX_DEPTH);
    parser.progress = progress;
    parser.document()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Value> {
        read_bytes(text.as_bytes(), ReadMode::default(), Progress::default())
    }

    /// The records of `text`, as a streamed input reads them, until the
    /// first error.
    fn records(text: &str, path: &[&str]) -> Result<Vec<Value>> {
        let parser = Parser::new(SliceSource::new(text.as_bytes()));
        let iter = if path.is_empty() {
            RecordIter::new(parser)
        } else {
            RecordIter::at_path(parser, path.iter().map(|s| s.to_string()).collect())
        };
        iter.collect()
    }

    #[test]
    fn reads_values() {
        let value = read(r#"{"a": [1, 1.50, 1e30, "x\u00e9\ud83d\ude00"], "a": null}"#).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 2);
        let items = object.get("a").unwrap().as_array().unwrap();
        assert_eq!(items[2].as_number().unwrap().to_canonical_string(), "1E+30");
        assert_eq!(items[3].as_str().unwrap(), "xé😀");
    }

    #[test]
    fn reading_from_a_stream_matches_reading_the_bytes() {
        let documents: [&[u8]; 25] = [
            br#" [{"x":true, "y":false,"z":null},[],{},{"empty":""}]"#,
            br#"{"outer":[{"inner":falsE}]}"#,
            br#"{"outer":[{"inner":tru"#,
            br#"{"empty": }"#,
            br#"{"a":1 "b":2}"#,
            br#"[true,,null]"#,
            br#"{"x":true,}"#,
            br#"[1 {"x":0}]"#,
            br#"[0,1,-1,999999999999999999,-999999999999999999,1000000000000000000]"#,
            br#"[0.0, -0, 1.0, -1.0, 0e2, -1.25E+7, -9223372036854775808]"#,
            br#"[01]"#,
            br#"[-00]"#,
            br#"[1e]"#,
            br#"[-]"#,
            "[\"🍇\", \"é\", \"abc\", 1, ]".as_bytes(),
            r#"{"é🍇": [{"x":"{\uD83C\uDF47}"}]}"#.as_bytes(),
            b"[{\"a\": 1.50, \"b\": \"x\\u00e9 \xC3\xA9\"}, null, true]",
            b"\xEF\xBB\xBF{\"bom\": 1}",
            b"\xFE\xFF\x00{",
            b"{\"bad\": \"a\xFFb\xC3\"}",
            b"{\"cut\": \"\xE2\x82\"}",
            b"[1, \xFF]",
            b"{\"a\": [1, 2,]}",
            b"{\"a\": \"\xEF\xBF\xBF\"}",
            b"[1, 2",
        ];
        for mode in [
            ReadMode::default(),
            ReadMode {
                keep_number_text: true,
                ..ReadMode::default()
            },
        ] {
            for document in documents {
                // A reader that hands out one byte at a time splits every
                // character and token.
                struct Trickle<'a>(&'a [u8]);
                impl Read for Trickle<'_> {
                    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                        let Some((first, rest)) = self.0.split_first() else {
                            return Ok(0);
                        };
                        out[0] = *first;
                        self.0 = rest;
                        Ok(1)
                    }
                }
                let expected = read_bytes(document, mode, Progress::default());
                assert_eq!(
                    read_reader(&mut Trickle(document), mode, Progress::default()),
                    expected,
                    "{document:?}"
                );
                assert_eq!(
                    read_reader(&mut &document[..], mode, Progress::default()),
                    expected
                );
            }
        }
    }

    #[test]
    fn input_numbers_keep_their_text() {
        let mode = ReadMode {
            keep_number_text: true,
            max_depth: None,
        };
        let value = read_bytes(br#"[1.50, 2, 1.0E-12, 1e2]"#, mode, Progress::default()).unwrap();
        let items = value.as_array().unwrap();
        let texts: Vec<Option<&str>> = items
            .iter()
            .map(|item| item.as_number().unwrap().source_text())
            .collect();
        assert_eq!(texts, [Some("1.50"), None, Some("1.0E-12"), Some("1e2")]);
        let written = crate::write(
            &value,
            "json",
            &crate::Properties::new().with("indent", false),
        );
        assert_eq!(written.unwrap(), b"[1.50,2,1.0E-12,1e2]");
        // The text never changes the value, and results carry none.
        let number = items[0].as_number().unwrap();
        assert_eq!(number.to_canonical_string(), "1.5");
        assert!(number.add(&Number::ZERO).unwrap().source_text().is_none());
        assert!(
            read("[1.50]").unwrap().as_array().unwrap()[0]
                .as_number()
                .unwrap()
                .source_text()
                .is_none()
        );
    }

    #[test]
    fn is_strict() {
        for bad in [
            "[1 2]",
            "[01]",
            "[1,]",
            "{\"a\":1",
            "{\"a\": 1,",
            "[1,,2]",
            "[[1",
            "[1",
            "[12",
            "",
            "{\"a\":1} x",
            "[1] [2]",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(read("\"\\ud83d\"").is_err());
    }

    #[test]
    fn messages_name_the_problem() {
        let message = |text: &str| read(text).unwrap_err().to_string();
        assert_eq!(
            message("{\"a\":01}"),
            "a JSON number cannot have a leading zero: `01` (line 1, column 7)"
        );
        assert_eq!(
            message("[1e999999999]"),
            "the number `1e999999999` is out of range: its exponent is too large (line 1, column 13)"
        );
        assert_eq!(
            message("[1e100000]"),
            "the number `1e100000` is out of range: its exponent is too large (line 1, column 10)"
        );
        let long = "9".repeat(100_001);
        assert_eq!(
            message(&long),
            format!(
                "the number `{}…` has more than 100000 digits, the most a Lina number has (line 1, column 100002)",
                "9".repeat(40)
            )
        );
        assert!(read(&"9".repeat(100_000)).is_ok());
        assert!(read(&format!("0.{}1", "0".repeat(200_000))).is_ok());
        assert_eq!(
            message("[1 2"),
            "unexpected character `2`, expected `,` or `]` (line 1, column 4)"
        );
    }

    #[test]
    fn reads_u_ffff_inside_strings() {
        let value = read("[\"x\u{FFFF}y\"]").unwrap();
        assert_eq!(value.as_array().unwrap()[0].as_str(), Some("x\u{FFFF}y"));
    }

    #[test]
    fn rejects_lone_surrogate_escapes() {
        assert_eq!(
            read(r#"["\ud83d\ude00"]"#).unwrap().as_array().unwrap()[0].as_str(),
            Some("\u{1F600}")
        );
        for bad in [
            r#"["\ud83d"]"#,
            r#"["\ud83dx"]"#,
            r#"["\ud83d\n"]"#,
            r#"["\ud83d\u0041"]"#,
            r#"["\ude00"]"#,
        ] {
            let error = read(bad).unwrap_err();
            assert!(error.message.contains("surrogate"), "{bad}: {error}");
        }
    }

    #[test]
    fn rejects_malformed_utf8() {
        for bytes in [&b"[\"a\xff\"]"[..], b"{\"caf\xe9\": 1}", b"[\"\xe2\x82\"]"] {
            let error = read_bytes(bytes, ReadMode::default(), Progress::default()).unwrap_err();
            assert!(error.message.contains("not valid UTF-8"), "{error}");
            let mut reader = bytes;
            let error =
                read_reader(&mut reader, ReadMode::default(), Progress::default()).unwrap_err();
            assert!(error.message.contains("not valid UTF-8"), "{error}");
            let parser = Parser::new(SliceSource::new(bytes));
            assert!(RecordIter::new(parser).any(|record| record.is_err()));
        }
    }

    #[test]
    fn records_are_read_strictly() {
        assert_eq!(records("[1, 2]", &[]).unwrap().len(), 2);
        assert_eq!(records("{\"a\": 1}", &[]).unwrap().len(), 1);
        assert_eq!(records("[]", &[]).unwrap().len(), 0);
        for bad in [
            "[1 2]",
            "[1,]",
            "[1, 2",
            "[1] x",
            "{\"a\": 1} x",
            "[1,,2]",
            "[,1]",
        ] {
            assert!(records(bad, &[]).is_err(), "{bad}");
        }
        // At a path, the rest of the document is checked too.
        let path = ["a", "b"];
        assert_eq!(
            records(
                "{\"x\": 0, \"a\": {\"b\": [1, 2], \"c\": 3}, \"d\": 4}",
                &path
            )
            .unwrap()
            .len(),
            2
        );
        assert!(records("{\"a\": {\"c\": 3}}", &path).unwrap().is_empty());
        assert!(records("{\"a\": {}}", &path).unwrap().is_empty());
        assert!(records("{\"a\": 5}", &path).unwrap().is_empty());
        assert!(records("[1]", &path).unwrap().is_empty());
        for bad in [
            "{\"a\": {\"b\": [1, 2]}",
            "{\"a\": {\"b\": [1, 2]}} x",
            "{\"a\": {\"b\": [1, 2], }}",
            "{\"a\": {\"c\": 3}",
            "{\"a\": {\"c\": 3 \"b\": [1]}}",
            "{\"a\": 5",
            "[1",
        ] {
            assert!(records(bad, &path).is_err(), "{bad}");
        }
    }

    #[test]
    fn limits_depth_without_overflowing() {
        let deep = "[".repeat(200_000);
        assert!(read(&deep).is_err());
        let ok = format!(
            "{}{}",
            "[".repeat(JSON_MAX_DEPTH),
            "]".repeat(JSON_MAX_DEPTH)
        );
        assert!(read(&ok).is_ok());
    }
}
