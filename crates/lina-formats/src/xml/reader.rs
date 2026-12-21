//! An iterative, linear-time XML 1.0 reader with namespaces.
//!
//! The document becomes an object whose only key is the root element.
//! Each element becomes a key that carries the element's namespace and its
//! attributes (in document order, as strings); namespace declarations are
//! not attributes. The value of an element is:
//!
//! - an object of its child elements, in document order and with repeated
//!   names kept, when it has child elements; text between them becomes
//!   `__text` entries;
//! - otherwise its text, always a string, or null (see `nullValueOn`).
//!
//! Text is the character data of the element with entities expanded and
//! line ends normalized. With the default `nullValueOn="blank"`, white
//! space only matters next to other text: a white-space-only stretch of
//! character data (between comments, processing instructions, CDATA
//! sections or tags) is kept only when it follows non-blank character data
//! or is followed by it; elsewhere, notably next to CDATA sections, it is
//! dropped. Blank text is null. Text with a CDATA section carries the
//! metadata `{cdata: true}`. With `nullValueOn="empty"` all text is kept
//! and only empty text is null; with any other value nothing is null and
//! empty elements are `""`.
//!
//! An `xsi:nil` attribute (in the XML Schema instance namespace) is
//! removed; when its value is `true` (in any case), the element is null,
//! and text or a comment before its first child element is an error.
//!
//! Limits: 1000 nested elements, 1000 attributes per element, attribute
//! values of `maxAttributeSize` UTF-16 units (524288 by default, unlimited
//! when negative), `maxEntityCount` general entity expansions
//! (1,000,000 by default) and `maxEntitySize` bytes of replacement text
//! that the expansions add in all (64 MiB by default, unlimited when
//! negative).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lina_value::{Attributes, Interner, Key, Namespace, Object, QName, Value};

use super::chars::{XML_NS, XMLNS_NS, XSI_NS, is_blank, is_name_char, is_name_start, is_ncname};
use super::dtd::{self, DocType, Dtd, Entity, MAX_ENTITY_DEPTH};
use crate::error::{FormatError, Result};

/// When text becomes null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NullValueOn {
    Blank,
    /// As `Blank` for indentation, but let the contract interpret empty
    /// text. Explicit `xsi:nil` is handled separately.
    Declared,
    Empty,
    Never,
}

impl NullValueOn {
    fn preserve_space(self) -> Self {
        match self {
            Self::Blank | Self::Empty => Self::Empty,
            Self::Declared | Self::Never => Self::Never,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ReaderOptions {
    pub support_dtd: bool,
    pub max_entity_count: i64,
    pub max_entity_size: i64,
    pub max_attribute_size: i64,
    pub null_value_on: NullValueOn,
}

impl Default for ReaderOptions {
    fn default() -> ReaderOptions {
        ReaderOptions {
            support_dtd: false,
            max_entity_count: 1_000_000,
            max_entity_size: MAX_ENTITY_SIZE,
            max_attribute_size: 524_288,
            null_value_on: NullValueOn::Blank,
        }
    }
}

/// The default of `maxEntitySize`: 64 MiB.
pub(crate) const MAX_ENTITY_SIZE: i64 = 64 * 1024 * 1024;

/// Text and attribute values up to this many bytes are shared between
/// the elements that repeat them.
const SHARED_VALUE_LEN: usize = 16;

/// The most attributes an element may have.
const MAX_ATTRIBUTES: usize = 1000;

pub(crate) struct StartTag {
    pub key: Key,
    pub nil: bool,
    mode: NullValueOn,
}

pub(crate) enum Event {
    Start(StartTag),
    End,
    /// Character data between two pieces of markup: [`Lexer::chunk`]
    /// until the next event.
    Chars,
    CData(String),
    Comment,
    Pi,
    Eof,
    /// The rest of the input is needed before the next event: only from a
    /// lexer reading a stream (see [`Lexer::feed_text`]).
    NeedInput,
}

struct Frame {
    text: Arc<String>,
    pos: usize,
    /// The entity this frame expands; `None` for the document.
    entity: Option<Arc<str>>,
    /// The number of open elements when the expansion started.
    depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Prolog,
    Content,
    Epilog,
}

struct Binding {
    prefix: Arc<str>,
    namespace: Option<Arc<Namespace>>,
}

/// A map looked up for every element, keyed by names from the input.
type NameMap<V> = HashMap<Arc<str>, V, foldhash::fast::RandomState>;

/// The namespace bindings in scope: a stack per prefix, so that lookups
/// take constant time however many declarations are open.
struct Scope {
    by_prefix: NameMap<Vec<Binding>>,
    /// Prefixes in declaration order, for unwinding.
    order: Vec<Arc<str>>,
}

impl Scope {
    fn new(bindings: Vec<Binding>) -> Scope {
        let mut scope = Scope {
            by_prefix: NameMap::default(),
            order: Vec::new(),
        };
        for binding in bindings {
            scope.push(binding);
        }
        scope
    }

    fn push(&mut self, binding: Binding) {
        self.order.push(binding.prefix.clone());
        self.by_prefix
            .entry(binding.prefix.clone())
            .or_default()
            .push(binding);
    }

    fn len(&self) -> usize {
        self.order.len()
    }

    fn truncate(&mut self, mark: usize) {
        while self.order.len() > mark {
            if let Some(prefix) = self.order.pop()
                && let Some(stack) = self.by_prefix.get_mut(&prefix)
            {
                stack.pop();
            }
        }
    }

    fn lookup(&self, prefix: &str) -> Option<&Binding> {
        self.by_prefix.get(prefix).and_then(|stack| stack.last())
    }
}

/// Splits markup into events.
pub(crate) struct Lexer {
    frames: Vec<Frame>,
    options: ReaderOptions,
    dtd: Dtd,
    bindings: Scope,
    /// Raw names, binding counts and inherited `xml:space` policy. Keep
    /// the policy here so streamed records see their unbuilt ancestors.
    open: Vec<(Arc<str>, usize, NullValueOn)>,
    state: State,
    chunk: String,
    chunk_open: bool,
    expansions: dtd::Expansions,
    pending_end: bool,
    /// An xsi:nil element before its first child cannot contain text.
    nil_before_child: bool,
    doctype: Option<DocType>,
    /// Whether the document text arrives in pieces, and whether the last
    /// piece has arrived.
    boundary: Boundary,
    input_done: bool,
    /// The line and column where the current text of the document begins:
    /// text before it was dropped once read.
    base_line: u64,
    base_column: u64,
    /// Element keys without attributes, shared between the elements of
    /// the same name: by namespace (the address of its `Arc`, which the
    /// cached keys keep alive) and local name.
    keys: Vec<(usize, NameMap<Key>)>,
    /// Element and attribute names, shared between the tags that repeat
    /// them, and short attribute values.
    names: Interner,
    values: Interner,
    /// Bytes received from a stream. In a whole document the current
    /// position is already relative to the beginning of the input.
    received: usize,
    /// The host's watch, called during long texts and between events.
    pub(crate) progress: crate::watch::Progress,
}

/// Byte offsets are relative to the unfinished unit. After a refill we
/// inspect only new bytes and the possible prefix of a closing delimiter.
/// Parsing and validation still belong to the lexer and the DTD parser.
#[derive(Default)]
struct Boundary {
    scanned: usize,
    quote: Option<u8>,
    subset: bool,
    until: Option<&'static [u8]>,
}

impl Boundary {
    fn find(&mut self, rest: &[u8], from: usize, end: &[u8]) -> bool {
        let start = self.scanned.max(from);
        if let Some(i) = memchr::memmem::find(&rest[start..], end) {
            self.scanned = start + i + end.len();
            return true;
        }
        self.scanned = start.max(rest.len().saturating_sub(end.len() - 1));
        false
    }

    fn complete(&mut self, rest: &[u8]) -> bool {
        match rest.first() {
            None => false,
            // A complete short tag can end the current record. Wait
            // only while more bytes could change the kind of markup.
            Some(b'<')
                if rest.len() < 9
                    && (rest == b"<"
                        || b"<!--".starts_with(rest)
                        || b"<![CDATA[".starts_with(rest)
                        || b"<!DOCTYPE".starts_with(rest)) =>
            {
                false
            }
            Some(b'<') if rest.starts_with(b"<?") => self.find(rest, 2, b"?>"),
            Some(b'<') if rest.starts_with(b"<!--") => self.find(rest, 4, b"-->"),
            Some(b'<') if rest.starts_with(b"<![CDATA[") => self.find(rest, 9, b"]]>"),
            Some(b'<') if rest.starts_with(b"<!DOCTYPE") => self.doctype(rest),
            Some(b'<') => self.tag(rest),
            Some(b'&') => self.find(rest, 1, b";"),
            Some(_) => memchr::memchr2(b'<', b'&', rest).is_some(),
        }
    }

    fn tag(&mut self, rest: &[u8]) -> bool {
        loop {
            let tail = &rest[self.scanned..];
            if let Some(quote) = self.quote {
                let Some(i) = memchr::memchr(quote, tail) else {
                    self.scanned = rest.len();
                    return false;
                };
                self.quote = None;
                self.scanned += i + 1;
            } else {
                let Some(i) = memchr::memchr3(b'>', b'"', b'\'', tail) else {
                    self.scanned = rest.len();
                    return false;
                };
                if tail[i] == b'>' {
                    return true;
                }
                self.quote = Some(tail[i]);
                self.scanned += i + 1;
            }
        }
    }

    /// The closing '>' must be outside the internal subset. Quoted
    /// literals, comments and processing instructions can contain both
    /// ']' and '>' without closing anything.
    fn doctype(&mut self, rest: &[u8]) -> bool {
        self.scanned = self.scanned.max(b"<!DOCTYPE".len());
        while self.scanned < rest.len() {
            if let Some(end) = self.until {
                if !self.find(rest, self.scanned, end) {
                    return false;
                }
                self.until = None;
                continue;
            }
            let tail = &rest[self.scanned..];
            match tail[0] {
                b'"' => self.until = Some(b"\""),
                b'\'' => self.until = Some(b"'"),
                b'[' => self.subset = true,
                b']' => self.subset = false,
                b'>' if !self.subset => return true,
                b'<' if tail.starts_with(b"<!--") => {
                    self.until = Some(b"-->");
                    self.scanned += 4;
                    continue;
                }
                b'<' if tail.starts_with(b"<?") => {
                    self.until = Some(b"?>");
                    self.scanned += 2;
                    continue;
                }
                b'<' if b"<!--".starts_with(tail) => return false,
                _ => {}
            }
            self.scanned += 1;
        }
        false
    }
}

/// The bytes of a text read between two calls of the watch.
const TEXT_CHUNK: usize = 64 * 1024;

fn slice(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or_default()
}

/// The character at `pos`, or `None` at the end of the text.
fn next_char(text: &str, pos: usize) -> Option<char> {
    text.get(pos..).and_then(|rest| rest.chars().next())
}

fn char_at(text: &str, pos: usize) -> char {
    text.get(pos..)
        .and_then(|rest| rest.chars().next())
        .unwrap_or('\u{fffd}')
}

/// Scans a `Name` at `pos`, returning its end.
fn scan_name(text: &str, pos: usize) -> usize {
    let rest = text.get(pos..).unwrap_or_default();
    // ASCII names, the usual ones, byte by byte.
    let mut end = 0;
    for &byte in rest.as_bytes() {
        let ok = match byte {
            b':' | b'A'..=b'Z' | b'_' | b'a'..=b'z' => true,
            b'-' | b'.' | b'0'..=b'9' => end > 0,
            _ => break,
        };
        if !ok {
            return pos + end;
        }
        end += 1;
    }
    if !rest
        .as_bytes()
        .get(end)
        .is_some_and(|byte| !byte.is_ascii())
    {
        return pos + end;
    }
    let ascii = end;
    for (index, ch) in rest.char_indices().skip_while(|(index, _)| *index < ascii) {
        let ok = if index == 0 {
            is_name_start(ch)
        } else {
            is_name_char(ch)
        };
        if !ok {
            break;
        }
        end = index + ch.len_utf8();
    }
    pos + end
}

fn scan_space(bytes: &[u8], mut pos: usize) -> usize {
    while matches!(bytes.get(pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        pos += 1;
    }
    pos
}

/// Splits a qualified name into prefix and local name.
fn split_qname(name: &str) -> Option<(Option<&str>, &str)> {
    match name.split_once(':') {
        None => Some((None, name)),
        Some((prefix, local)) if is_ncname(prefix) && is_ncname(local) => {
            Some((Some(prefix), local))
        }
        Some(_) => None,
    }
}

impl Lexer {
    pub(crate) fn new(text: Arc<String>, options: ReaderOptions) -> Result<Lexer> {
        let expansions = dtd::Expansions::new(options.max_entity_count, options.max_entity_size);
        let mut lexer = Lexer {
            frames: vec![Frame {
                text,
                pos: 0,
                entity: None,
                depth: 0,
            }],
            options,
            dtd: Dtd::default(),
            bindings: Scope::new(vec![
                Binding {
                    prefix: Arc::from("xml"),
                    namespace: Some(Arc::new(Namespace::new("xml", XML_NS))),
                },
                Binding {
                    prefix: Arc::from(""),
                    namespace: Some(Arc::new(Namespace::new("", ""))),
                },
            ]),
            open: Vec::new(),
            keys: Vec::new(),
            names: Interner::new(),
            values: Interner::new(),
            state: State::Prolog,
            chunk: String::new(),
            chunk_open: false,
            expansions,
            pending_end: false,
            nil_before_child: false,
            doctype: None,
            boundary: Boundary::default(),
            input_done: true,
            received: 0,
            base_line: 1,
            base_column: 1,
            progress: crate::watch::Progress::default(),
        };
        lexer.declaration()?;
        Ok(lexer)
    }

    /// A lexer for a document whose text arrives in pieces: `text` is the
    /// first piece, which must hold the whole XML declaration if there is
    /// one. [`Lexer::next_event`] returns [`Event::NeedInput`] until the
    /// next piece is given to [`Lexer::feed_text`].
    pub(crate) fn streaming(text: String, options: ReaderOptions, done: bool) -> Result<Lexer> {
        let received = text.len();
        let mut lexer = Lexer::new(Arc::new(text), options)?;
        lexer.received = received;
        lexer.input_done = done;
        Ok(lexer)
    }

    /// Appends the next piece of the document's text; `done` when it is
    /// the last. The text already read is dropped.
    pub(crate) fn feed_text(&mut self, more: &str, done: bool) {
        self.input_done = done;
        self.received += more.len();
        let Some(frame) = self.frames.first_mut() else {
            return;
        };
        let text = Arc::make_mut(&mut frame.text);
        let consumed = &text[..frame.pos];
        if let Some(last) = memchr::memrchr(b'\n', consumed.as_bytes()) {
            self.base_line += memchr::memchr_iter(b'\n', consumed.as_bytes()).count() as u64;
            self.base_column = 1 + consumed[last + 1..].chars().count() as u64;
        } else {
            self.base_column += consumed.chars().count() as u64;
        }
        // Keep the incomplete suffix and grow geometrically, even when
        // an opening tag or a CDATA section spans many input pieces.
        if frame.pos > 0 {
            text.drain(..frame.pos);
        }
        text.push_str(more);
        frame.pos = 0;
    }

    pub(crate) fn doctype(&self) -> Option<&DocType> {
        self.doctype.as_ref()
    }

    fn main_text(&self) -> Arc<String> {
        self.frames
            .first()
            .map(|frame| frame.text.clone())
            .unwrap_or_default()
    }

    /// An error at byte `offset` of the document.
    fn error_at(&self, message: impl Into<String>, offset: usize) -> FormatError {
        let text = self.main_text();
        let bytes = text.as_bytes();
        let before = bytes.get(..offset.min(bytes.len())).unwrap_or_default();
        let line = self.base_line + before.iter().filter(|byte| **byte == b'\n').count() as u64;
        let line_start = before.iter().rposition(|byte| *byte == b'\n');
        let first_column = match line_start {
            Some(_) => 1,
            None => self.base_column,
        };
        let column = first_column
            + before
                .get(line_start.map_or(0, |index| index + 1)..)
                .unwrap_or_default()
                .iter()
                .filter(|byte| (**byte & 0xC0) != 0x80)
                .count() as u64;
        FormatError::at(message, line, column)
    }

    /// An error at the current position (the reference that started the
    /// current entity expansion, inside entities).
    fn error(&self, message: impl Into<String>) -> FormatError {
        let offset = match self.frames.len() {
            1 => self.frames.first().map_or(0, |frame| frame.pos),
            _ => self
                .frames
                .first()
                .map_or(0, |frame| frame.pos.saturating_sub(1)),
        };
        self.error_at(message, offset)
    }

    /// An error at `pos` of the current frame.
    fn error_here(&self, message: impl Into<String>, pos: usize) -> FormatError {
        if self.frames.len() == 1 {
            self.error_at(message, pos)
        } else {
            self.error(message)
        }
    }

    fn set_pos(&mut self, pos: usize) {
        if let Some(frame) = self.frames.last_mut() {
            frame.pos = pos;
        }
    }

    fn lookup(&self, prefix: &str) -> Option<&Binding> {
        self.bindings.lookup(prefix)
    }

    /// Reads the XML declaration at the start of the document, if any.
    fn declaration(&mut self) -> Result<()> {
        let text = self.main_text();
        let bytes = text.as_bytes();
        if !bytes.starts_with(b"<?xml")
            || !matches!(bytes.get(5), Some(b' ' | b'\t' | b'\n' | b'\r'))
        {
            return Ok(());
        }
        let mut pos = 5;
        let mut seen = Vec::new();
        loop {
            let spaced = scan_space(bytes, pos);
            let had_space = spaced > pos;
            pos = spaced;
            if bytes.get(pos..pos + 2) == Some(b"?>") {
                pos += 2;
                break;
            }
            if !had_space {
                return Err(self.error_at(
                    format!(
                        "{} in the XML declaration, expected a space",
                        crate::error::unexpected(next_char(&text, pos))
                    ),
                    pos,
                ));
            }
            let end = scan_name(&text, pos);
            let name = slice(&text, pos, end);
            let expected = match seen.len() {
                0 => &["version"][..],
                1 => &["encoding", "standalone"][..],
                _ if seen.last() == Some(&"encoding") => &["standalone"][..],
                _ => &[][..],
            };
            if !expected.contains(&name) {
                let what = expected.first().copied().unwrap_or("?>");
                let found = if name.is_empty() {
                    crate::error::unexpected(Some(char_at(&text, pos)))
                } else {
                    format!("unexpected `{name}`")
                };
                return Err(self.error_at(
                    format!("{found} in the XML declaration, expected `{what}`"),
                    pos,
                ));
            }
            pos = scan_space(bytes, end);
            if bytes.get(pos) != Some(&b'=') {
                return Err(self.error_at(
                    format!(
                        "{} in the XML declaration, expected `=`",
                        crate::error::unexpected(next_char(&text, pos))
                    ),
                    pos,
                ));
            }
            pos = scan_space(bytes, pos + 1);
            let quote = match bytes.get(pos) {
                Some(quote @ (b'"' | b'\'')) => *quote,
                _ => {
                    return Err(self.error_at(
                        format!(
                            "{} in the XML declaration, expected a quote",
                            crate::error::unexpected(next_char(&text, pos))
                        ),
                        pos,
                    ));
                }
            };
            let start = pos + 1;
            let Some(length) = bytes
                .get(start..)
                .and_then(|rest| rest.iter().position(|byte| *byte == quote))
            else {
                return Err(self.error_at(
                    "unexpected end of the input inside the XML declaration",
                    pos,
                ));
            };
            let value = slice(&text, start, start + length);
            match name {
                // Any 1.x reads as XML 1.0 (XML 1.0 §2.8).
                "version"
                    if !value.strip_prefix("1.").is_some_and(|minor| {
                        !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit())
                    }) =>
                {
                    return Err(self.error_at(
                        format!("`{value}` is not a valid XML version: expected `1.0`"),
                        start,
                    ));
                }
                "encoding"
                    if !value.bytes().enumerate().all(|(index, byte)| {
                        byte.is_ascii_alphabetic()
                            || (index > 0 && (byte.is_ascii_digit() || b"._-".contains(&byte)))
                    }) || value.is_empty() =>
                {
                    return Err(
                        self.error_at(format!("`{value}` is not a valid encoding name"), start)
                    );
                }
                "standalone" if value != "yes" && value != "no" => {
                    return Err(self.error_at(
                        format!(
                            "`{value}` is not a valid value for `standalone`: expected `yes` or `no`"
                        ),
                        start,
                    ));
                }
                _ => {}
            }
            seen.push(name);
            pos = start + length + 1;
        }
        if seen.is_empty() {
            return Err(self.error_at("the XML declaration has no `version`", pos));
        }
        self.set_pos(pos);
        Ok(())
    }

    fn take_chunk(&mut self) -> Option<Event> {
        if self.chunk_open {
            self.chunk_open = false;
            Some(Event::Chars)
        } else {
            None
        }
    }

    /// The text of the last [`Event::Chars`], taken when it is long, so
    /// that it is not copied once more.
    fn chunk_text(&mut self) -> Cow<'_, str> {
        if self.chunk.len() >= TEXT_CHUNK {
            Cow::Owned(std::mem::take(&mut self.chunk))
        } else {
            Cow::Borrowed(&self.chunk)
        }
    }

    /// Starts the text of the next [`Event::Chars`] unless it is open.
    fn open_chunk(&mut self) {
        if !self.chunk_open {
            self.chunk.clear();
            self.chunk_open = true;
        }
    }

    fn pop_element(&mut self) {
        if let Some((_, mark, _)) = self.open.pop() {
            self.bindings.truncate(mark);
        }
        if self.open.is_empty() {
            self.state = State::Epilog;
        }
    }

    /// Bytes of input, including discarded pieces. An entity's own
    /// position is relative to its replacement text, not the document.
    fn check_progress(&self, pos: usize) -> Result<()> {
        let at = if self.frames.len() == 1 {
            pos
        } else {
            self.frames.first().map_or(0, |frame| frame.pos)
        };
        self.progress.check(self.received.max(at))
    }

    /// Check content before a streaming selector can skip the element.
    /// On closing a child the parent is no longer before its first child.
    fn next_event(&mut self) -> Result<Event> {
        let event = self.read_event()?;
        match &event {
            Event::Start(tag) => self.nil_before_child = tag.nil,
            Event::End => self.nil_before_child = false,
            Event::Chars | Event::CData(_) | Event::Comment if self.nil_before_child => {
                return Err(self.error(
                    "an element with `xsi:nil=\"true\"` cannot have text before its first child element",
                ));
            }
            _ => {}
        }
        Ok(event)
    }

    fn read_event(&mut self) -> Result<Event> {
        if self.pending_end {
            self.pending_end = false;
            self.pop_element();
            return Ok(Event::End);
        }
        loop {
            let Some(frame) = self.frames.last() else {
                return Ok(Event::Eof);
            };
            let text = frame.text.clone();
            let pos = frame.pos;
            self.check_progress(pos)?;
            if !self.input_done && self.frames.len() == 1 {
                let rest = &text.as_bytes()[pos..];
                if !self.boundary.complete(rest) {
                    if !matches!(rest.first(), None | Some(b'<' | b'&')) {
                        // Text can be consumed in pieces. Keep just enough
                        // for CRLF normalization and a split forbidden ]]>
                        // sequence. A character is never split by feed_text.
                        let keep = if rest.ends_with(b"]]") {
                            2
                        } else {
                            usize::from(rest.ends_with(b"]") || rest.ends_with(b"\r"))
                        };
                        if rest.len() > keep {
                            self.text(&text[..text.len() - keep], pos)?;
                        }
                    }
                    return Ok(Event::NeedInput);
                }
                self.boundary = Boundary::default();
            }
            let Some(&byte) = text.as_bytes().get(pos) else {
                if self.frames.len() == 1 {
                    if let Some(event) = self.take_chunk() {
                        return Ok(event);
                    }
                    return match self.state {
                        State::Epilog => Ok(Event::Eof),
                        State::Prolog => {
                            Err(self
                                .error("unexpected end of the input, expected the root element"))
                        }
                        State::Content => {
                            let name = self
                                .open
                                .last()
                                .map(|(name, ..)| name.clone())
                                .unwrap_or_default();
                            Err(self.error(format!(
                                "unexpected end of the input inside the element `{name}`"
                            )))
                        }
                    };
                }
                let depth = frame.depth;
                let entity = frame.entity.clone().unwrap_or_default();
                if self.open.len() != depth {
                    let name = self
                        .open
                        .last()
                        .map(|(name, ..)| name.clone())
                        .unwrap_or_default();
                    return Err(self.error(format!(
                        "the entity `&{entity};` ends inside the element `{name}` it opened"
                    )));
                }
                self.frames.pop();
                continue;
            };
            match byte {
                b'<' => {
                    if let Some(event) = self.take_chunk() {
                        return Ok(event);
                    }
                    if let Some(event) = self.markup(&text, pos)? {
                        return Ok(event);
                    }
                }
                b'&' => {
                    if self.state != State::Content {
                        return Err(self.error_here(
                            format!("unexpected character `&` {}, expected `<`", self.outside()),
                            pos,
                        ));
                    }
                    self.reference(&text, pos)?;
                }
                _ => self.text(&text, pos)?,
            }
        }
    }

    fn outside(&self) -> &'static str {
        if self.state == State::Prolog {
            "before the root element"
        } else {
            "after the root element"
        }
    }

    fn invalid_char(&self, text: &str, pos: usize) -> FormatError {
        let ch = char_at(text, pos);
        self.error_here(
            format!(
                "the control character U+{:04X} is not allowed in XML",
                u32::from(ch)
            ),
            pos,
        )
    }

    fn text(&mut self, text: &str, pos: usize) -> Result<()> {
        let bytes = text.as_bytes();
        let mut index = pos;
        if self.state != State::Content {
            while let Some(&byte) = bytes.get(index) {
                match byte {
                    b' ' | b'\t' | b'\n' | b'\r' => index += 1,
                    b'<' | b'&' => break,
                    _ => {
                        let ch = char_at(text, index);
                        return Err(self.error_here(
                            format!(
                                "{} {}, expected `<`",
                                crate::error::unexpected(Some(ch)),
                                self.outside()
                            ),
                            index,
                        ));
                    }
                }
            }
            self.set_pos(index);
            return Ok(());
        }
        // A carriage return in an entity's replacement text comes from a
        // character reference and is not a line end (XML 1.0 §2.11).
        let line_ends = self.frames.len() == 1;
        self.open_chunk();
        let mut start = pos;
        let mut watched = pos;
        while let Some(&byte) = bytes.get(index) {
            // A long text calls the watch as it is read.
            if index - watched >= TEXT_CHUNK {
                watched = index;
                self.check_progress(index)?;
            }
            match byte {
                b'<' | b'&' => break,
                b'\r' if line_ends => {
                    self.chunk.push_str(slice(text, start, index));
                    self.chunk.push('\n');
                    index += 1;
                    if bytes.get(index) == Some(&b'\n') {
                        index += 1;
                    }
                    start = index;
                    continue;
                }
                b']' if bytes.get(index + 1) == Some(&b']')
                    && bytes.get(index + 2) == Some(&b'>') =>
                {
                    return Err(self.error_here(
                        "`]]>` is not allowed in text outside a CDATA section",
                        index,
                    ));
                }
                b'\t' | b'\n' | b'\r' => {}
                0..=0x1F => return Err(self.invalid_char(text, index)),
                0xEF if bytes.get(index + 1) == Some(&0xBF)
                    && matches!(bytes.get(index + 2), Some(0xBE | 0xBF)) =>
                {
                    return Err(self.error_here(
                        format!(
                            "the character U+{:04X} is not allowed in XML",
                            u32::from(char_at(text, index))
                        ),
                        index,
                    ));
                }
                _ => {}
            }
            index += 1;
        }
        self.chunk.push_str(slice(text, start, index));
        self.set_pos(index);
        Ok(())
    }

    /// Parses `&...;` at `pos` and returns what it stands for: a character
    /// or a general entity name, and the position after it.
    fn parse_reference<'t>(&self, text: &'t str, pos: usize) -> Result<(Reference<'t>, usize)> {
        let bytes = text.as_bytes();
        if bytes.get(pos + 1) == Some(&b'#') {
            let hex = bytes.get(pos + 2) == Some(&b'x');
            let start = pos + if hex { 3 } else { 2 };
            let mut end = start;
            while bytes.get(end).is_some_and(|byte| byte.is_ascii_hexdigit()) {
                end += 1;
            }
            if bytes.get(end) != Some(&b';') {
                return Err(self.error_here(
                    format!(
                        "{} in a character reference, expected `;`",
                        crate::error::unexpected(next_char(text, end))
                    ),
                    end,
                ));
            }
            let ch = dtd::parse_char_reference(slice(text, start, end), hex)
                .map_err(|message| self.error_here(message, pos))?;
            return Ok((Reference::Char(ch), end + 1));
        }
        let end = scan_name(text, pos + 1);
        if end == pos + 1 {
            let found = next_char(text, end);
            return Err(self.error_here(
                format!(
                    "{} after `&`, expected an entity name",
                    crate::error::unexpected(found)
                ),
                end,
            ));
        }
        if bytes.get(end) != Some(&b';') {
            let found = next_char(text, end);
            return Err(self.error_here(
                format!(
                    "{} in an entity reference, expected `;`",
                    crate::error::unexpected(found)
                ),
                end,
            ));
        }
        let name = slice(text, pos + 1, end);
        Ok(match dtd::predefined(name) {
            Some(ch) => (Reference::Char(ch), end + 1),
            None => (Reference::Entity(name), end + 1),
        })
    }

    fn reference(&mut self, text: &str, pos: usize) -> Result<()> {
        let (reference, end) = self.parse_reference(text, pos)?;
        match reference {
            Reference::Char(ch) => {
                self.open_chunk();
                self.chunk.push(ch);
                self.set_pos(end);
            }
            Reference::Entity(name) => {
                let replacement = match self.dtd.entities.get(name) {
                    None => {
                        return Err(self.error_here(dtd::undeclared(&self.dtd, name), pos));
                    }
                    Some(Entity::External) => {
                        return Err(self.error_here(
                            format!(
                                "the entity `&{name};` is external, and external entities are not supported"
                            ),
                            pos,
                        ));
                    }
                    Some(Entity::Unparsed) => {
                        return Err(self.error_here(
                            format!("the entity `&{name};` is unparsed and cannot be referenced in content"),
                            pos,
                        ));
                    }
                    Some(Entity::Internal(replacement)) => replacement.clone(),
                };
                if self
                    .frames
                    .iter()
                    .any(|frame| frame.entity.as_deref() == Some(name))
                {
                    return Err(
                        self.error_here(format!("the entity `&{name};` refers to itself"), pos)
                    );
                }
                if self.frames.len() > MAX_ENTITY_DEPTH {
                    return Err(self.error_here(
                        format!("entities are nested more than {MAX_ENTITY_DEPTH} levels deep"),
                        pos,
                    ));
                }
                if let Err(message) = self.expansions.add(&replacement) {
                    return Err(self.error_here(message, pos));
                }
                // Each expansion counts as a value for the watch: the
                // texts of many short expansions grow without a long text
                // between two checks.
                self.check_progress(pos)?;
                let name: Arc<str> = Arc::from(name);
                self.set_pos(end);
                self.frames.push(Frame {
                    text: replacement,
                    pos: 0,
                    entity: Some(name),
                    depth: self.open.len(),
                });
            }
        }
        Ok(())
    }

    fn markup(&mut self, text: &str, pos: usize) -> Result<Option<Event>> {
        let rest = text.get(pos..).unwrap_or_default();
        if rest.starts_with("<?") {
            self.pi(text, pos)
        } else if rest.starts_with("<!--") {
            self.comment(text, pos)
        } else if rest.starts_with("<![CDATA[") {
            if self.state != State::Content {
                return Err(self.error_here(
                    format!("a CDATA section is not allowed {}", self.outside()),
                    pos,
                ));
            }
            self.cdata(text, pos).map(Some)
        } else if rest.starts_with("<!DOCTYPE") {
            self.doctype_declaration(text, pos)?;
            Ok(None)
        } else if rest.starts_with("<!") {
            Err(self.error_here(
                format!(
                    "{} after `<!`, expected a comment, a CDATA section or a DOCTYPE declaration",
                    crate::error::unexpected(next_char(text, pos + 2))
                ),
                pos + 2,
            ))
        } else if rest.starts_with("</") {
            self.end_tag(text, pos).map(Some)
        } else {
            self.start_tag(text, pos).map(Some)
        }
    }

    fn check_chars(&self, text: &str, start: usize, end: usize) -> Result<()> {
        let bytes = text.as_bytes();
        let mut index = start;
        while index < end {
            match bytes.get(index) {
                Some(b'\t' | b'\n' | b'\r') => {}
                Some(0..=0x1F) => return Err(self.invalid_char(text, index)),
                Some(0xEF)
                    if bytes.get(index + 1) == Some(&0xBF)
                        && matches!(bytes.get(index + 2), Some(0xBE | 0xBF)) =>
                {
                    return Err(self.error_here(
                        format!(
                            "the character U+{:04X} is not allowed in XML",
                            u32::from(char_at(text, index))
                        ),
                        index,
                    ));
                }
                _ => {}
            }
            index += 1;
        }
        Ok(())
    }

    fn pi(&mut self, text: &str, pos: usize) -> Result<Option<Event>> {
        let start = pos + 2;
        let end = scan_name(text, start);
        if end == start {
            return Err(self.error_here(
                format!(
                    "{} after `<?`, expected a processing instruction target",
                    crate::error::unexpected(next_char(text, start))
                ),
                start,
            ));
        }
        let target = slice(text, start, end);
        if target.contains(':') {
            return Err(self.error_here(
                format!("the processing instruction target `{target}` cannot contain a colon"),
                start,
            ));
        }
        if target.eq_ignore_ascii_case("xml") {
            return Err(self.error_here(
                format!("`{target}` is reserved and cannot be a processing instruction target"),
                start,
            ));
        }
        let bytes = text.as_bytes();
        let close = if bytes.get(end..end + 2) == Some(b"?>") {
            end
        } else {
            if !matches!(bytes.get(end), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                return Err(self.error_here(
                    format!(
                        "{} after the processing instruction target, expected a space or `?>`",
                        crate::error::unexpected(next_char(text, end))
                    ),
                    end,
                ));
            }
            match text.get(end..).and_then(|rest| rest.find("?>")) {
                Some(offset) => end + offset,
                None => {
                    return Err(self.error_here(
                        "unexpected end of the input inside a processing instruction",
                        pos,
                    ));
                }
            }
        };
        self.check_chars(text, end, close)?;
        self.set_pos(close + 2);
        Ok((self.state == State::Content).then_some(Event::Pi))
    }

    fn comment(&mut self, text: &str, pos: usize) -> Result<Option<Event>> {
        let start = pos + 4;
        let Some(offset) = text.get(start..).and_then(|rest| rest.find("--")) else {
            return Err(self.error_here("unexpected end of the input inside a comment", pos));
        };
        let dashes = start + offset;
        if text.as_bytes().get(dashes + 2) != Some(&b'>') {
            return Err(self.error_here("`--` is not allowed inside a comment", dashes));
        }
        self.check_chars(text, start, dashes)?;
        self.set_pos(dashes + 3);
        Ok((self.state == State::Content).then_some(Event::Comment))
    }

    fn cdata(&mut self, text: &str, pos: usize) -> Result<Event> {
        let start = pos + 9;
        let Some(offset) = text.get(start..).and_then(|rest| rest.find("]]>")) else {
            return Err(self.error_here("unexpected end of the input inside a CDATA section", pos));
        };
        let end = start + offset;
        self.check_chars(text, start, end)?;
        let raw = slice(text, start, end);
        let content = if self.frames.len() == 1 && raw.contains('\r') {
            raw.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            raw.to_owned()
        };
        self.set_pos(end + 3);
        Ok(Event::CData(content))
    }

    fn doctype_declaration(&mut self, text: &str, pos: usize) -> Result<()> {
        if self.state == State::Epilog {
            return Err(self.error_here(
                "a DOCTYPE declaration is not allowed after the root element",
                pos,
            ));
        }
        if self.state == State::Content || self.frames.len() > 1 {
            return Err(self.error_here(
                "a DOCTYPE declaration is not allowed inside the root element",
                pos,
            ));
        }
        if self.doctype.is_some() {
            return Err(self.error_here("the document has a second DOCTYPE declaration", pos));
        }
        let (doctype, dtd, end) =
            dtd::parse_doctype(text, pos, self.options.support_dtd, &mut self.expansions)
                .map_err(|(message, offset)| self.error_at(message, offset))?;
        self.doctype = Some(doctype);
        self.dtd = dtd;
        self.set_pos(end);
        Ok(())
    }

    fn end_tag(&mut self, text: &str, pos: usize) -> Result<Event> {
        let start = pos + 2;
        let end = scan_name(text, start);
        let name = slice(text, start, end);
        let bytes = text.as_bytes();
        let close = scan_space(bytes, end);
        if end == start || bytes.get(close) != Some(&b'>') {
            if self.state != State::Content {
                return Err(self.error_here(format!("unexpected end tag {}", self.outside()), pos));
            }
            return Err(self.error_here(
                format!(
                    "{} in an end tag, expected `>`",
                    crate::error::unexpected(next_char(text, close))
                ),
                close,
            ));
        }
        let Some((expected, _, _)) = self.open.last() else {
            return Err(self.error_here(
                format!("unexpected end tag `</{name}>` {}", self.outside()),
                pos,
            ));
        };
        if &**expected != name {
            return Err(self.error_here(
                format!("the end tag `</{name}>` does not match the start tag `<{expected}>`"),
                pos,
            ));
        }
        if let Some(frame) = self.frames.last()
            && frame.entity.is_some()
            && self.open.len() <= frame.depth
        {
            return Err(self.error_here(
                format!("the end tag `</{name}>` closes an element opened outside the entity"),
                pos,
            ));
        }
        self.set_pos(close + 1);
        self.pop_element();
        Ok(Event::End)
    }

    /// Reads a quoted attribute value starting at the quote at `pos`. A
    /// value without references or white space to normalize is borrowed.
    fn attribute_value<'t>(&mut self, text: &'t str, pos: usize) -> Result<(Cow<'t, str>, usize)> {
        let bytes = text.as_bytes();
        let quote = bytes.get(pos).copied().unwrap_or(b'"');
        let mut out = String::new();
        let mut index = pos + 1;
        let mut start = index;
        let value = loop {
            let Some(&byte) = bytes.get(index) else {
                return Err(
                    self.error_here("unexpected end of the input inside an attribute value", pos)
                );
            };
            match byte {
                _ if byte == quote => {
                    let rest = slice(text, start, index);
                    index += 1;
                    if start == pos + 1 {
                        break Cow::Borrowed(rest);
                    }
                    out.push_str(rest);
                    break Cow::Owned(out);
                }
                b'<' => {
                    return Err(self
                        .error_here("unexpected character `<` inside an attribute value", index));
                }
                b'&' => {
                    out.push_str(slice(text, start, index));
                    let (reference, end) = self.parse_reference(text, index)?;
                    match reference {
                        Reference::Char(ch) => out.push(ch),
                        Reference::Entity(name) => {
                            dtd::expand_in_attribute(
                                &self.dtd,
                                name,
                                &mut out,
                                &mut self.expansions,
                            )
                            .map_err(|message| self.error_here(message, index))?;
                        }
                    }
                    index = end;
                    start = index;
                    continue;
                }
                b'\t' | b'\n' => {
                    out.push_str(slice(text, start, index));
                    out.push(' ');
                    index += 1;
                    start = index;
                    continue;
                }
                b'\r' => {
                    out.push_str(slice(text, start, index));
                    out.push(' ');
                    index += 1;
                    if bytes.get(index) == Some(&b'\n') {
                        index += 1;
                    }
                    start = index;
                    continue;
                }
                0..=0x1F => return Err(self.invalid_char(text, index)),
                0xEF if bytes.get(index + 1) == Some(&0xBF)
                    && matches!(bytes.get(index + 2), Some(0xBE | 0xBF)) =>
                {
                    return Err(self.error_here(
                        format!(
                            "the character U+{:04X} is not allowed in XML",
                            u32::from(char_at(text, index))
                        ),
                        index,
                    ));
                }
                _ => {}
            }
            index += 1;
        };
        // No character has more UTF-16 units than UTF-8 bytes.
        let limit = self.options.max_attribute_size;
        if limit >= 0
            && value.len() as u64 > limit as u64
            && value.encode_utf16().count() as u64 > limit as u64
        {
            return Err(self.error_here(
                format!(
                    "the attribute value is longer than {limit} characters, the limit set by `maxAttributeSize`"
                ),
                pos,
            ));
        }
        Ok((value, index))
    }

    fn start_tag(&mut self, text: &str, pos: usize) -> Result<Event> {
        let bytes = text.as_bytes();
        let name_start = pos + 1;
        let name_end = scan_name(text, name_start);
        if name_end == name_start {
            return Err(self.error_here(
                format!(
                    "{} after `<`, expected an element name",
                    crate::error::unexpected(next_char(text, name_start))
                ),
                name_start,
            ));
        }
        let name = slice(text, name_start, name_end);
        let mut raw: Vec<(Cow<'_, str>, Cow<'_, str>)> = Vec::new();
        let mut index = name_end;
        let empty;
        loop {
            let spaced = scan_space(bytes, index);
            let had_space = spaced > index;
            index = spaced;
            match bytes.get(index) {
                None => {
                    return Err(self.error_here(
                        format!("unexpected end of the input inside the start tag `<{name}>`"),
                        index,
                    ));
                }
                Some(b'>') => {
                    index += 1;
                    empty = false;
                    break;
                }
                Some(b'/') if bytes.get(index + 1) == Some(&b'>') => {
                    index += 2;
                    empty = true;
                    break;
                }
                Some(_) => {
                    let ch = char_at(text, index);
                    if !had_space || ch == '/' {
                        return Err(self.error_here(
                            format!(
                                "{} in a start tag, expected a space, `>` or `/>`",
                                crate::error::unexpected(Some(ch))
                            ),
                            index,
                        ));
                    }
                    let attr_end = scan_name(text, index);
                    if attr_end == index {
                        return Err(self.error_here(
                            format!(
                                "{} in a start tag, expected an attribute name",
                                crate::error::unexpected(Some(ch))
                            ),
                            index,
                        ));
                    }
                    let attr = slice(text, index, attr_end);
                    index = scan_space(bytes, attr_end);
                    if bytes.get(index) != Some(&b'=') {
                        return Err(self.error_here(
                            format!(
                                "{} after the attribute `{attr}`, expected `=`",
                                crate::error::unexpected(next_char(text, index))
                            ),
                            index,
                        ));
                    }
                    index = scan_space(bytes, index + 1);
                    if !matches!(bytes.get(index), Some(b'"' | b'\'')) {
                        return Err(self.error_here(
                            format!(
                                "{} in the value of the attribute `{attr}`, expected a quote",
                                crate::error::unexpected(next_char(text, index))
                            ),
                            index,
                        ));
                    }
                    let (value, end) = self.attribute_value(text, index)?;
                    index = end;
                    raw.push((Cow::Borrowed(attr), value));
                }
            }
        }
        if self.state == State::Epilog {
            return Err(self.error_here(
                format!(
                    "unexpected element `<{name}>` after the root element; a document has one root"
                ),
                pos,
            ));
        }
        if self.open.len() >= crate::MAX_DEPTH {
            return Err(self.error_here(
                format!(
                    "elements are nested more than {} levels deep",
                    crate::MAX_DEPTH
                ),
                pos,
            ));
        }
        self.state = State::Content;
        self.set_pos(index);
        let tag = self.resolve(name, raw, pos)?;
        self.pending_end = empty;
        Ok(Event::Start(tag))
    }

    /// Applies DTD defaults and namespaces to a start tag.
    fn resolve(
        &mut self,
        name: &str,
        mut raw: Vec<(Cow<'_, str>, Cow<'_, str>)>,
        pos: usize,
    ) -> Result<StartTag> {
        if raw.len() > MAX_ATTRIBUTES {
            return Err(self.error_here(
                format!("the element has more than {MAX_ATTRIBUTES} attributes"),
                pos,
            ));
        }
        // The first attribute that repeats an earlier one; a set only
        // pays off for many.
        let duplicate = if raw.len() > 16 {
            let mut seen = HashSet::with_capacity(raw.len());
            raw.iter().find(|(attr, _)| !seen.insert(attr.as_ref()))
        } else {
            raw.iter()
                .enumerate()
                .find(|(index, (attr, _))| raw[..*index].iter().any(|(other, _)| other == attr))
                .map(|(_, entry)| entry)
        };
        if let Some((attr, _)) = duplicate {
            return Err(self.error_here(format!("duplicate attribute `{attr}`"), pos));
        }
        if let Some(defs) = self.dtd.attlists.get(name) {
            for def in defs {
                match raw.iter_mut().find(|(attr, _)| *attr == def.name.as_str()) {
                    Some((_, value)) => {
                        if def.tokenized {
                            *value = Cow::Owned(dtd::normalize_tokens(value));
                        }
                    }
                    None => {
                        if let Some(default) = &def.default {
                            raw.push((Cow::Owned(def.name.clone()), Cow::Owned(default.clone())));
                        }
                    }
                }
            }
        }
        let mark = self.bindings.len();
        for (attr, value) in &raw {
            if attr == "xmlns" {
                if value == XML_NS || value == XMLNS_NS {
                    self.bindings.truncate(mark);
                    return Err(
                        self.error_here(format!("the default namespace cannot be `{value}`"), pos)
                    );
                }
                self.bindings.push(Binding {
                    prefix: Arc::from(""),
                    namespace: Some(Arc::new(Namespace::new("", &**value))),
                });
            } else if let Some(prefix) = attr.strip_prefix("xmlns:") {
                if prefix == "xmlns" {
                    self.bindings.truncate(mark);
                    return Err(self.error_here("the prefix `xmlns` cannot be declared", pos));
                }
                if value == XMLNS_NS {
                    self.bindings.truncate(mark);
                    return Err(self.error_here(
                        format!("the prefix `{prefix}` cannot be bound to the namespace `{value}`, which is reserved for `xmlns`"),
                        pos,
                    ));
                }
                if (prefix == "xml") != (value == XML_NS) {
                    self.bindings.truncate(mark);
                    return Err(self.error_here(
                        if prefix == "xml" {
                            format!("the prefix `xml` cannot be bound to `{value}`")
                        } else {
                            format!("the prefix `{prefix}` cannot be bound to the XML namespace `{value}`")
                        },
                        pos,
                    ));
                }
                if value.is_empty() {
                    self.bindings.truncate(mark);
                    return Err(self.error_here(
                        format!("the prefix `{prefix}` cannot be bound to an empty namespace URI"),
                        pos,
                    ));
                }
                if !is_ncname(prefix) {
                    self.bindings.truncate(mark);
                    return Err(
                        self.error_here(format!("`{prefix}` is not a valid namespace prefix"), pos)
                    );
                }
                self.bindings.push(Binding {
                    prefix: Arc::from(prefix),
                    namespace: Some(Arc::new(Namespace::new(prefix, &**value))),
                });
            }
        }
        let result = self.resolve_names(name, raw, pos);
        match result {
            Ok(tag) => {
                let name = self.names.intern(name);
                self.open.push((name, mark, tag.mode));
                Ok(tag)
            }
            Err(error) => {
                self.bindings.truncate(mark);
                Err(error)
            }
        }
    }

    /// The key of an element without attributes, shared with the earlier
    /// elements of the same name (bounded like [`lina_value::Interner`]).
    fn element_key(&mut self, local: &str, namespace: Option<Arc<Namespace>>) -> Key {
        const MAX_NAMESPACES: usize = 64;
        const MAX_NAMES: usize = 4096;
        let address = namespace.as_ref().map_or(0, |ns| Arc::as_ptr(ns) as usize);
        let slot = match self.keys.iter().position(|(other, _)| *other == address) {
            Some(slot) => slot,
            None if self.keys.len() < MAX_NAMESPACES => {
                self.keys.push((address, NameMap::default()));
                self.keys.len() - 1
            }
            None => return Key::new(local).with_namespace(namespace),
        };
        let names = &mut self.keys[slot].1;
        if let Some(key) = names.get(local) {
            return key.clone();
        }
        let key = Key::new(local).with_namespace(namespace);
        if names.len() < MAX_NAMES {
            names.insert(key.name.clone(), key.clone());
        }
        key
    }

    fn resolve_names(
        &mut self,
        name: &str,
        raw: Vec<(Cow<'_, str>, Cow<'_, str>)>,
        pos: usize,
    ) -> Result<StartTag> {
        let Some((prefix, local)) = split_qname(name) else {
            return Err(self.error_here(format!("`{name}` is not a valid element name"), pos));
        };
        let namespace = match prefix {
            Some("xmlns") => {
                return Err(self.error_here(
                    format!("the element `{name}` cannot use the prefix `xmlns`"),
                    pos,
                ));
            }
            Some(prefix) => match self.lookup(prefix) {
                Some(Binding {
                    namespace: Some(namespace),
                    ..
                }) => Some(namespace.clone()),
                _ => {
                    return Err(
                        self.error_here(format!("undeclared namespace prefix `{prefix}`"), pos)
                    );
                }
            },
            // Unqualified names are in the default namespace, which is the
            // empty one unless declared (so `k.#` is `""`).
            None => self
                .lookup("")
                .and_then(|binding| binding.namespace.clone()),
        };
        let mut nil = false;
        let mut mode = self
            .open
            .last()
            .map_or(self.options.null_value_on, |entry| entry.2);
        let mut attributes: Vec<(QName, Value)> = Vec::with_capacity(raw.len());
        let mut expanded: HashSet<(Option<Arc<str>>, Arc<str>)> = HashSet::new();
        for (attr, value) in raw {
            if attr == "xmlns" || attr.starts_with("xmlns:") {
                continue;
            }
            let Some((prefix, local)) = split_qname(&attr) else {
                return Err(self.error_here(format!("`{attr}` is not a valid attribute name"), pos));
            };
            let namespace = match prefix {
                None => None,
                Some(prefix) => match self.lookup(prefix) {
                    Some(Binding {
                        namespace: Some(namespace),
                        ..
                    }) => Some(namespace.clone()),
                    _ => {
                        return Err(self.error_here(
                            format!(
                                "undeclared namespace prefix `{prefix}` in the attribute `{prefix}:{local}`"
                            ),
                            pos,
                        ));
                    }
                },
            };
            let local = self.names.intern(local);
            if prefix.is_some() {
                let uri = namespace.as_ref().map(|ns| ns.uri.clone());
                if !expanded.insert((uri.clone(), local.clone())) {
                    return Err(self.error_here(
                        format!(
                            "duplicate attribute `{local}` in the namespace `{}`",
                            uri.unwrap_or_default()
                        ),
                        pos,
                    ));
                }
            }
            if &*local == "nil" && namespace.as_ref().is_some_and(|ns| &*ns.uri == XSI_NS) {
                nil = value.eq_ignore_ascii_case("true");
                continue;
            }
            if &*local == "space" && prefix == Some("xml") {
                mode = match value.as_ref() {
                    "preserve" => self.options.null_value_on.preserve_space(),
                    "default" => self.options.null_value_on,
                    _ => {
                        return Err(
                            self.error_here("`xml:space` must be `preserve` or `default`", pos)
                        );
                    }
                };
            }
            let value = if value.len() <= SHARED_VALUE_LEN {
                Value::String(self.values.intern(&value))
            } else {
                Value::string(value)
            };
            attributes.push((
                QName {
                    name: local,
                    namespace,
                },
                value,
            ));
        }
        let key = if attributes.is_empty() {
            self.element_key(local, namespace)
        } else {
            Key::new(local)
                .with_namespace(namespace)
                .with_attributes(Attributes::from_entries(attributes))
        };
        Ok(StartTag { key, nil, mode })
    }
}

enum Reference<'t> {
    Char(char),
    Entity(&'t str),
}

/// The text between two child elements, or all text of an element.
#[derive(Default)]
struct Run {
    text: String,
    pending: String,
    after_chars: bool,
    cdata: bool,
    any: bool,
}

fn cdata_string(text: &str) -> Value {
    Value::string(text).with_metadata(Object::from_entries(vec![(
        Key::new("cdata"),
        Value::Bool(true),
    )]))
}

impl Run {
    fn chars(&mut self, chunk: Cow<'_, str>, mode: NullValueOn) {
        self.any = true;
        if !matches!(mode, NullValueOn::Blank | NullValueOn::Declared) {
            self.append(chunk);
        } else if is_blank(&chunk) {
            if self.after_chars {
                self.append(chunk);
            } else {
                self.pending.push_str(&chunk);
            }
        } else {
            self.text.push_str(&self.pending);
            self.pending.clear();
            self.append(chunk);
            self.after_chars = true;
        }
    }

    /// Adds `chunk` to the text; a long one the text does not have yet
    /// becomes the text.
    fn append(&mut self, chunk: Cow<'_, str>) {
        match chunk {
            Cow::Owned(chunk) if self.text.is_empty() => self.text = chunk,
            chunk => self.text.push_str(&chunk),
        }
    }

    fn cdata(&mut self, chunk: &str) {
        self.any = true;
        self.cdata = true;
        self.pending.clear();
        self.text.push_str(chunk);
        self.after_chars = false;
    }

    fn string(text: &str, cdata: bool, values: &mut Interner) -> Value {
        if cdata {
            cdata_string(text)
        } else if text.len() <= SHARED_VALUE_LEN {
            Value::String(values.intern(text))
        } else {
            Value::string(text)
        }
    }

    /// The `__text` entry for text between child elements, if any.
    fn take_entry(&mut self, mode: NullValueOn, values: &mut Interner) -> Option<Value> {
        let entry = match mode {
            // Only non-blank text is an entry, also when a CDATA section
            // holds it: `<![CDATA[]]>` between children adds nothing.
            NullValueOn::Blank | NullValueOn::Declared if is_blank(&self.text) => None,
            NullValueOn::Blank | NullValueOn::Declared => {
                Some(Run::string(&self.text, self.cdata, values))
            }
            NullValueOn::Empty if !self.any => None,
            NullValueOn::Empty if self.text.is_empty() => Some(Value::Null),
            NullValueOn::Never if !self.any => None,
            _ => Some(Run::string(&self.text, self.cdata, values)),
        };
        self.clear();
        entry
    }

    /// The value of an element without child elements.
    fn take_value(&mut self, mode: NullValueOn, values: &mut Interner) -> Value {
        let null = match mode {
            NullValueOn::Blank => is_blank(&self.text),
            NullValueOn::Declared => {
                self.any
                    && (!self.text.is_empty() || !self.pending.is_empty())
                    && is_blank(&self.text)
            }
            NullValueOn::Empty => self.text.is_empty(),
            NullValueOn::Never => false,
        };
        let value = if null {
            Value::Null
        } else {
            Run::string(&self.text, self.cdata, values)
        };
        self.clear();
        value
    }

    /// Empties the run, keeping its buffers.
    fn clear(&mut self) {
        self.text.clear();
        self.pending.clear();
        self.after_chars = false;
        self.cdata = false;
        self.any = false;
    }
}

/// The buffers of a finished element, kept for the next one.
#[derive(Default)]
struct Buffers {
    entries: Vec<(Key, Value)>,
    run: Run,
}

impl Buffers {
    /// Buffers above this capacity are dropped rather than kept, so a
    /// streamed document does not hold on to the memory of its largest
    /// element.
    const MAX_KEPT: usize = 64 * 1024;

    fn worth_keeping(&self) -> bool {
        self.entries.capacity() * std::mem::size_of::<(Key, Value)>() <= Buffers::MAX_KEPT
            && self.run.text.capacity() <= Buffers::MAX_KEPT
            && self.run.pending.capacity() <= Buffers::MAX_KEPT
    }
}

struct OpenElement {
    key: Key,
    entries: Vec<(Key, Value)>,
    children: bool,
    run: Run,
    nil: bool,
    mode: NullValueOn,
}

impl OpenElement {
    fn new(tag: StartTag, buffers: Buffers) -> OpenElement {
        OpenElement {
            key: tag.key,
            entries: buffers.entries,
            children: false,
            run: buffers.run,
            nil: tag.nil,
            mode: tag.mode,
        }
    }

    /// The element's entry; its buffers go to `spare`.
    fn finish(mut self, values: &mut Interner, spare: &mut Vec<Buffers>) -> (Key, Value) {
        let value = if self.nil {
            Value::Null
        } else if self.children {
            if let Some(text) = self.run.take_entry(self.mode, values) {
                self.entries.push((Key::new("__text"), text));
            }
            Value::Object(match self.entries.is_empty() {
                true => Object::default(),
                false => Object::from_exact(self.entries.drain(..)),
            })
        } else {
            self.run.take_value(self.mode, values)
        };
        self.entries.clear();
        self.run.clear();
        let buffers = Buffers {
            entries: self.entries,
            run: self.run,
        };
        if buffers.worth_keeping() {
            spare.push(buffers);
        }
        (self.key, value)
    }
}

/// Builds element values from events.
struct Builder {
    stack: Vec<OpenElement>,
    /// The buffers of finished elements, for the next ones.
    spare: Vec<Buffers>,
    /// Short text values, shared between the elements that repeat them.
    values: Interner,
}

impl Builder {
    fn new() -> Builder {
        Builder {
            stack: Vec::new(),
            spare: Vec::new(),
            values: Interner::new(),
        }
    }

    /// Feeds one event; returns the finished element when an element of
    /// the outermost level ends.
    fn feed(&mut self, event: Event, lexer: &mut Lexer) -> Option<(Key, Value)> {
        match event {
            Event::Start(tag) => {
                if let Some(parent) = self.stack.last_mut() {
                    parent.nil = false;
                    if let Some(text) = parent.run.take_entry(parent.mode, &mut self.values) {
                        parent.entries.push((Key::new("__text"), text));
                    }
                    parent.children = true;
                }
                let buffers = self.spare.pop().unwrap_or_default();
                self.stack.push(OpenElement::new(tag, buffers));
            }
            Event::Chars => {
                if let Some(top) = self.stack.last_mut() {
                    top.run.chars(lexer.chunk_text(), top.mode);
                }
            }
            Event::CData(chunk) => {
                if let Some(top) = self.stack.last_mut() {
                    top.run.cdata(&chunk);
                }
            }
            Event::Comment | Event::Pi | Event::Eof | Event::NeedInput => {}
            Event::End => {
                if let Some(open) = self.stack.pop() {
                    let (key, value) = open.finish(&mut self.values, &mut self.spare);
                    match self.stack.last_mut() {
                        Some(parent) => parent.entries.push((key, value)),
                        None => return Some((key, value)),
                    }
                }
            }
        }
        None
    }
}

/// The `docType` metadata of a document.
fn doctype_metadata(doctype: &DocType) -> Object {
    let mut entries = vec![(
        Key::new("rootName"),
        Value::string(doctype.root_name.as_str()),
    )];
    if let Some(public_id) = &doctype.public_id {
        entries.push((Key::new("publicId"), Value::string(public_id.as_str())));
    }
    if let Some(system_id) = &doctype.system_id {
        entries.push((Key::new("systemId"), Value::string(system_id.as_str())));
    }
    if let Some(subset) = &doctype.internal_subset {
        entries.push((Key::new("internalSubset"), Value::string(subset.as_str())));
    }
    Object::from_entries(vec![(
        Key::new("docType"),
        Value::Object(Object::from_entries(entries)),
    )])
}

/// Reads a document, calling the host's watch through `progress` as it
/// goes.
pub(crate) fn read_document(
    text: Arc<String>,
    options: ReaderOptions,
    progress: &crate::watch::Progress,
) -> Result<Value> {
    let mut lexer = Lexer::new(text, options)?;
    lexer.progress = progress.clone();
    let mut builder = Builder::new();
    let mut root = None;
    loop {
        let event = lexer.next_event()?;
        if matches!(event, Event::Eof) {
            break;
        }
        if let Some(entry) = builder.feed(event, &mut lexer) {
            root = Some(entry);
        }
    }
    let Some(root) = root else {
        return Err(lexer.error("unexpected end of the input, expected the root element"));
    };
    let document = Value::Object(Object::from_entries(vec![root]));
    Ok(match lexer.doctype() {
        Some(doctype) => document.with_metadata(doctype_metadata(doctype)),
        None => document,
    })
}

enum Pulled {
    Item(Value),
    NeedInput,
    End,
}

/// The size of the pieces a streamed document is read in.
const PIECE: usize = 64 * 1024;

/// A [`CollectionReader`] over a UTF-8 document that is read in pieces, so
/// only the current element and a piece of text are in memory.
pub(crate) struct StreamingCollection<'a> {
    reader: CollectionReader,
    input: Box<dyn std::io::Read + 'a>,
    /// One reusable read buffer, with up to three bytes of an unfinished
    /// UTF-8 character at the start.
    bytes: Vec<u8>,
    pending: usize,
    done: bool,
}

fn read_piece(input: &mut dyn std::io::Read, bytes: &mut [u8]) -> Result<usize> {
    loop {
        match input.read(bytes) {
            Ok(read) => return Ok(read),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FormatError::io(&error)),
        }
    }
}

/// The longest valid UTF-8 prefix. Only an incomplete last character
/// before the end of the stream may be left for the next piece.
fn utf8_prefix(bytes: &[u8], offset: usize, done: bool) -> Result<&str> {
    match crate::encoding::utf8(bytes) {
        Ok(text) => return Ok(text),
        Err(error) if error.error_len().is_none() && !done => {
            std::str::from_utf8(&bytes[..error.valid_up_to()])
        }
        Err(error) => Err(error),
    }
    .map_err(|error| {
        FormatError::new(format!(
            "the input is not valid UTF-8 at byte offset {}",
            offset + error.valid_up_to()
        ))
    })
}

/// Read just enough to recognize the encoding and finish a leading XML
/// declaration. A short read can already contain a complete record.
pub(super) fn initial_piece(
    input: &mut dyn std::io::Read,
    progress: &crate::watch::Progress,
) -> Result<(Vec<u8>, bool)> {
    let mut first = vec![0; PIECE];
    let mut len = 0;
    let done = loop {
        if len == first.len() {
            first.resize(len + PIECE, 0);
        }
        let count = read_piece(input, &mut first[len..])?;
        if count == 0 {
            break true;
        }
        let start = len.saturating_sub(1);
        len += count;
        progress.check(len)?;
        // A byte order mark can have up to four bytes.
        if len < 4 {
            continue;
        }
        let doc = first[..len]
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&first[..len]);
        if !b"<?xml".starts_with(doc)
            && (!doc.starts_with(b"<?xml")
                || memchr::memmem::find(&first[start..len], b"?>").is_some())
        {
            break false;
        }
    };
    first.truncate(len);
    Ok((first, done))
}

impl<'a> StreamingCollection<'a> {
    /// Starts reading; `first` holds the first bytes of the input (without
    /// a UTF-8 byte order mark) through the end of any declaration.
    /// `done` tells whether that is all.
    pub(crate) fn new(
        input: Box<dyn std::io::Read + 'a>,
        mut first: Vec<u8>,
        done: bool,
        options: ReaderOptions,
        path: Vec<String>,
        progress: crate::watch::Progress,
    ) -> Result<StreamingCollection<'a>> {
        let text = utf8_prefix(&first, 0, done)?.to_owned();
        let offset = text.len();
        let pending = first.len() - offset;
        if done {
            first = Vec::new();
        } else {
            first.copy_within(offset.., 0);
            first.resize(PIECE, 0);
        }
        let levels = path.len();
        let mut lexer = Lexer::streaming(text, options, done)?;
        // A long text calls the watch as it is read.
        lexer.progress = progress;
        let reader = CollectionReader {
            lexer,
            builder: Builder::new(),
            path,
            on_path: Vec::new(),
            first_match: true,
            entered: vec![false; levels],
            entries: true,
            done: false,
        };
        Ok(StreamingCollection {
            reader,
            input,
            bytes: first,
            pending,
            done: false,
        })
    }

    fn step(&mut self) -> Result<Option<Value>> {
        loop {
            match self.reader.pull()? {
                Pulled::Item(value) => return Ok(Some(value)),
                Pulled::End => return Ok(None),
                Pulled::NeedInput => {
                    let count = read_piece(self.input.as_mut(), &mut self.bytes[self.pending..])?;
                    let length = self.pending + count;
                    let done = count == 0;
                    let text =
                        utf8_prefix(&self.bytes[..length], self.reader.lexer.received, done)?;
                    let valid = text.len();
                    self.reader.lexer.feed_text(text, done);
                    self.pending = length - valid;
                    self.bytes.copy_within(valid..length, 0);
                }
            }
        }
    }
}

impl Iterator for StreamingCollection<'_> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        if self.done {
            return None;
        }
        match self.step() {
            Ok(Some(value)) => Some(Ok(value)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(error) => {
                self.done = true;
                Some(Err(error))
            }
        }
    }
}

/// Reads the elements at `path` (local names from the root down) one at a
/// time.
pub(crate) struct CollectionReader {
    lexer: Lexer,
    builder: Builder,
    path: Vec<String>,
    /// For each open element outside the collected ones: whether it lies
    /// on the path.
    on_path: Vec<bool>,
    /// Follow only the first element with each name above the last level,
    /// as single-value selectors (`payload.a.b.*c`) do.
    first_match: bool,
    /// For each level above the last: whether its first match was entered.
    entered: Vec<bool>,
    /// Yield each element as a one-entry object holding its key, so the
    /// key's attributes are kept.
    entries: bool,
    done: bool,
}

impl CollectionReader {
    pub(crate) fn new(
        text: Arc<String>,
        options: ReaderOptions,
        path: Vec<String>,
        progress: crate::watch::Progress,
    ) -> Result<CollectionReader> {
        let levels = path.len();
        let mut lexer = Lexer::new(text, options)?;
        lexer.progress = progress;
        Ok(CollectionReader {
            lexer,
            builder: Builder::new(),
            path,
            on_path: Vec::new(),
            first_match: false,
            entered: vec![false; levels],
            entries: false,
            done: false,
        })
    }

    /// Selector semantics: the first match on each level above the last,
    /// and elements as one-entry objects.
    pub(crate) fn selecting(mut self) -> CollectionReader {
        self.first_match = true;
        self.entries = true;
        self
    }

    fn step(&mut self) -> Result<Option<Value>> {
        match self.pull()? {
            Pulled::Item(value) => Ok(Some(value)),
            Pulled::End | Pulled::NeedInput => Ok(None),
        }
    }

    fn pull(&mut self) -> Result<Pulled> {
        loop {
            let event = self.lexer.next_event()?;
            if matches!(event, Event::NeedInput) {
                return Ok(Pulled::NeedInput);
            }
            if !self.builder.stack.is_empty() {
                if let Some((key, value)) = self.builder.feed(event, &mut self.lexer) {
                    if self.entries {
                        return Ok(Pulled::Item(Value::Object(Object::from_exact(
                            std::iter::once((key, value)),
                        ))));
                    }
                    return Ok(Pulled::Item(value));
                }
                continue;
            }
            match event {
                Event::Eof => return Ok(Pulled::End),
                Event::Start(tag) => {
                    let depth = self.on_path.len();
                    let parent_on = self.on_path.last().copied().unwrap_or(true);
                    let mut on = parent_on
                        && self
                            .path
                            .get(depth)
                            .is_some_and(|segment| **segment == *tag.key.name);
                    let last = depth + 1 == self.path.len();
                    if on && !last && self.first_match {
                        // Later elements with the same name are not selected.
                        on = !self.entered[depth];
                        self.entered[depth] = true;
                    }
                    if on && last {
                        self.builder.feed(Event::Start(tag), &mut self.lexer);
                    } else {
                        self.on_path.push(on);
                    }
                }
                Event::End => {
                    self.on_path.pop();
                }
                _ => {}
            }
        }
    }
}

impl Iterator for CollectionReader {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        if self.done {
            return None;
        }
        match self.step() {
            Ok(Some(value)) => Some(Ok(value)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(error) => {
                self.done = true;
                Some(Err(error))
            }
        }
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::io::{self, Read};

    struct Short<'a>(&'a [u8], usize);

    impl Read for Short<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let count = self.1.min(out.len());
            self.0.read(&mut out[..count])
        }
    }

    fn path() -> Vec<String> {
        vec!["r".to_owned(), "p".to_owned()]
    }

    #[test]
    fn split_markup_and_text_match_the_whole_document() {
        let options = ReaderOptions {
            support_dtd: true,
            ..ReaderOptions::default()
        };
        for doc in [
            "<?xml version='1.0'?><r><p>ok</p></r>",
            "<!DOCTYPE r [<!-- ]> --><?pi ]> ?><!ENTITY x 'a]>b'>]><r><p>&x;</p></r>",
            "<r><p a='x>y' b=\"q𐐷\">ä]𐐷]]\r\nhi\r &amp; !</p><p><![CDATA[<a>]]></p></r>",
            "<r><!-- 𝕒 --><?pi text?><p/> <p>𝕒\nxyz</p></r>",
            "<r>\n<p>𝕒]]>x</p></r>",
            "<r>\n<p>𝕒\n\r\nend</q></r>",
            "<r><p>ç &bad;</p></r>",
            "<r><p><![CDATA[not closed</p></r>",
            "<!DOCTYPE r [<!ENTITY x 'abc'> <!]><r/>",
        ] {
            let expected = CollectionReader::new(
                Arc::new(doc.to_owned()),
                options.clone(),
                path(),
                Default::default(),
            )
            .unwrap()
            .selecting()
            .collect::<Result<Vec<_>>>();
            for size in 1..=12 {
                let mut input = Short(doc.as_bytes(), size);
                let (first, done) = initial_piece(&mut input, &Default::default()).unwrap();
                let actual = StreamingCollection::new(
                    Box::new(input),
                    first,
                    done,
                    options.clone(),
                    path(),
                    Default::default(),
                )
                .unwrap()
                .collect::<Result<Vec<_>>>();
                assert_eq!(actual, expected, "piece size {size} in {doc}");
            }
        }
    }

    #[test]
    fn split_invalid_utf8_reports_the_original_byte_offset() {
        for bytes in [b"<r><p>\xf0\x9f".as_slice(), b"<r><p>\xf0\x9f!</p></r>"] {
            let rows = StreamingCollection::new(
                Box::new(Short(&bytes[7..], 1)),
                bytes[..7].to_vec(),
                false,
                ReaderOptions::default(),
                path(),
                Default::default(),
            )
            .unwrap();
            let error = rows.collect::<Result<Vec<_>>>().unwrap_err();
            assert!(error.message.ends_with("byte offset 6"), "{error}");
        }
    }
}
