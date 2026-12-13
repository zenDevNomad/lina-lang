//! The YAML reader: `granit-parser` events folded into values with an
//! explicit stack, so nesting never recurses.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use granit_parser::{Event, Parser, ScalarStyle, ScanError, Span, StructureStyle, Tag};
use lina_value::{Key, Object, Str, Value};

use super::foreign;
use super::input::Watched;
use super::resolve::{self, Converted};
use crate::error::{FormatError, Result};

/// The nesting limit, in its own units (see [`collection_cost`]).
const MAX_DEPTH: usize = 1000;

/// The prefix `!!` stands for unless a `%TAG !!` directive redefines it.
const YAML_NAMESPACE: &str = "tag:yaml.org,2002:";

/// The explicit tags the reader interprets; any other tag leaves the scalar
/// to implicit resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagKind {
    None,
    Str,
    Int,
    Float,
    Bool,
    Null,
    Timestamp,
    /// The non-specific tag `!`: always a string.
    NonSpecific,
}

impl TagKind {
    fn of(tag: Option<&Tag>) -> TagKind {
        let Some(tag) = tag else {
            return TagKind::None;
        };
        // Only the `!!` shorthand counts, and only while `!!` names the
        // YAML namespace (a `%TAG !!` directive can point it elsewhere);
        // the verbatim form `!<tag:yaml.org,2002:int>` is treated like a
        // custom tag.
        if tag.original_handle() == "!!" && tag.handle() != YAML_NAMESPACE {
            return TagKind::None;
        }
        match (tag.original_handle(), tag.suffix()) {
            ("!!", "str") => TagKind::Str,
            ("!!", "int") => TagKind::Int,
            ("!!", "float") => TagKind::Float,
            ("!!", "bool") => TagKind::Bool,
            ("!!", "null") => TagKind::Null,
            ("!!", "timestamp") => TagKind::Timestamp,
            ("", "!") | ("!", "") => TagKind::NonSpecific,
            _ => TagKind::None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            TagKind::Str => "!!str",
            TagKind::Int => "!!int",
            TagKind::Float => "!!float",
            TagKind::Bool => "!!bool",
            TagKind::Null => "!!null",
            TagKind::Timestamp => "!!timestamp",
            TagKind::None | TagKind::NonSpecific => "!",
        }
    }
}

/// A scalar as written: its text (after escape processing, but with
/// the quirk of keeping doubled single quotes), whether it was
/// plain, and its tag. It is typed only when used as a value; keys use the
/// text.
#[derive(Clone, Debug)]
struct Scalar {
    text: Str,
    plain: bool,
    tag: TagKind,
    line: u64,
    column: u64,
}

impl Scalar {
    fn to_value(&self) -> Result<Value> {
        let text = &*self.text;
        let not_a_number = || {
            FormatError::at(
                if matches!(
                    resolve::classify(text),
                    resolve::Class::Infinity | resolve::Class::NaN
                ) {
                    format!(
                        "`{text}` is not a number Lina can represent: Lina numbers are exact decimals, without infinities or NaN; quote it to read it as text"
                    )
                } else {
                    crate::error::number_out_of_range(text)
                },
                self.line,
                self.column,
            )
        };
        let cannot_parse = || {
            FormatError::at(
                format!(
                    "`{text}` is not a valid value for the tag `{}`",
                    self.tag.name()
                ),
                self.line,
                self.column,
            )
        };
        match self.tag {
            TagKind::Str | TagKind::NonSpecific => Ok(Value::String(self.text.clone())),
            TagKind::Null => Ok(Value::Null),
            TagKind::Int | TagKind::Float => match resolve::classify(text) {
                resolve::Class::Infinity | resolve::Class::NaN => Err(not_a_number()),
                class => resolve::number(text).map(Value::Number).ok_or_else(|| {
                    // A number lexeme fails only beyond the bounds of a number.
                    match class {
                        resolve::Class::Decimal
                        | resolve::Class::Hex
                        | resolve::Class::Octal
                        | resolve::Class::Float => not_a_number(),
                        _ => cannot_parse(),
                    }
                }),
            },
            TagKind::Bool => {
                if text.eq_ignore_ascii_case("true") {
                    Ok(Value::Bool(true))
                } else if text.eq_ignore_ascii_case("false") {
                    Ok(Value::Bool(false))
                } else {
                    Err(cannot_parse())
                }
            }
            TagKind::Timestamp => {
                if resolve::is_timestamp(text) {
                    Ok(Value::String(self.text.clone()))
                } else {
                    Err(cannot_parse())
                }
            }
            TagKind::None if self.plain => match resolve::resolve_plain(text) {
                Converted::Value(value) => Ok(value),
                Converted::NotANumber => Err(not_a_number()),
            },
            TagKind::None => Ok(Value::String(self.text.clone())),
        }
    }
}

/// A finished node.
#[derive(Clone, Debug)]
enum Node {
    Scalar(Arc<Scalar>),
    Value(Value),
}

impl Node {
    fn into_value(self) -> Result<Value> {
        match self {
            Node::Scalar(scalar) => scalar.to_value(),
            Node::Value(value) => Ok(value),
        }
    }
}

/// An anchored node and its size: the nodes it holds once its own
/// aliases are expanded, itself included.
struct Anchor {
    node: Node,
    weight: u64,
}

enum Content {
    Seq(Vec<Value>),
    Map {
        entries: Vec<(Key, Value)>,
        names: HashSet<Str>,
        key: Option<Str>,
        /// The values of merge keys (`<<`), with the number of entries
        /// before each and its position.
        merges: Vec<(usize, Value, u64, u64)>,
    },
}

/// The key of a merge: a plain, untagged `<<`.
const MERGE_KEY: &str = "<<";

struct Frame {
    content: Content,
    anchor: usize,
    block: bool,
    /// Where the collection starts: for a block collection its column (the
    /// indentation of its entries), for a flow collection its byte offset.
    start: usize,
    depth: usize,
    /// The nodes in this collection so far, itself included, with the
    /// aliases inside it expanded.
    weight: u64,
}

/// What a collection adds to the nesting depth. Block collections count
/// once, flow sequences twice, and flow mappings twice when
/// they are entries of a block sequence (once elsewhere).
fn collection_cost(seq: bool, block: bool, parent: Option<&Frame>) -> usize {
    match (seq, block) {
        (_, true) => 1,
        (true, false) => 2,
        (false, false) => match parent {
            Some(Frame {
                content: Content::Seq(_),
                block: true,
                ..
            }) => 2,
            _ => 1,
        },
    }
}

pub(crate) struct Reader {
    /// `maxEntityCount`: how many nodes alias expansions may add to the
    /// document in all; `None` means no limit.
    pub max_entity_count: Option<u64>,
    /// The host's watch, called as events are read.
    pub progress: crate::watch::Progress,
}

impl Reader {
    pub(crate) fn read(&self, text: &str) -> Result<Value> {
        let options = granit_parser::options! {
            emit_comments: false,
            // The reader enforces its own depth limit and accepts implicit
            // keys of any length.
            flow_nesting_limit: MAX_DEPTH + 100,
            block_nesting_limit: MAX_DEPTH + 100,
            simple_key_max_lookahead: usize::MAX / 4,
        };
        // The parser reads the text from its start again, with a watch of
        // its own.
        let watched = self.progress.clone();
        let (text, substitution) = foreign::prepare(text, &self.progress)?;
        let text = &*text;
        let stop = Rc::new(RefCell::new(None));
        let mut parser = Parser::with_options(Watched::new(text, watched, stop.clone()), options);
        let mut state = State {
            stack: Vec::new(),
            anchors: HashMap::new(),
            expansions: 0,
            max_entity_count: self.max_entity_count,
            root: None,
        };
        let mut documents = Vec::new();
        while let Some(next) = parser.next_event() {
            self.progress.check(0)?;
            let (event, span) = next.map_err(|error| match stop.borrow_mut().take() {
                // The watch stopped the parser.
                Some(stopped) => stopped,
                None => scan_error(&error),
            })?;
            match event {
                Event::DocumentStart(_, version) => {
                    // YAML 1.2.2 section 6.8.1: process 1.1 and later minor
                    // versions with the 1.2 rules.
                    if let Some(version) = version
                        && (version.major != 1 || version.minor == 0)
                    {
                        let (line, column) = position(&span);
                        return Err(FormatError::at(
                            format!(
                                "the document declares YAML {}.{} but Lina reads YAML 1.2",
                                version.major, version.minor
                            ),
                            line,
                            column,
                        ));
                    }
                    // Anchors belong to their document.
                    state.root = None;
                    state.anchors.clear();
                }
                Event::DocumentEnd => {
                    let root = match state.root.take() {
                        Some(node) => node.into_value()?,
                        None => Value::Null,
                    };
                    documents.push(root);
                }
                Event::Alias(id) => state.alias(id, &span)?,
                Event::Scalar(value, style, anchor, tag) => {
                    if state.expects_block_key() {
                        check_indentation(text, &span)?;
                    }
                    let (line, column) = position(&span);
                    let value = match &substitution {
                        Some(substitution) => substitution.restore(&value),
                        None => Cow::Borrowed(&*value),
                    };
                    if style == ScalarStyle::Plain
                        && substitution.is_some()
                        && foreign::rejected_in_plain(&value)
                    {
                        return Err(FormatError::at(
                            "invalid YAML: unexpected character in a plain scalar",
                            line,
                            column,
                        ));
                    }
                    let text: Str = match style {
                        // An empty plain scalar (`a:`) comes as `~`; its
                        // text is empty.
                        ScalarStyle::Plain if span.start.index() == span.end.index() => {
                            Str::from("")
                        }
                        _ => Str::from(&*value),
                    };
                    let scalar = Arc::new(Scalar {
                        text,
                        plain: style == ScalarStyle::Plain,
                        tag: TagKind::of(tag.as_deref()),
                        line,
                        column,
                    });
                    if anchor != 0 {
                        state.anchors.insert(
                            anchor,
                            Anchor {
                                node: Node::Scalar(scalar.clone()),
                                weight: 1,
                            },
                        );
                    }
                    if let Some(parent) = state.stack.last_mut() {
                        parent.weight = parent.weight.saturating_add(1);
                    }
                    state.deliver(Node::Scalar(scalar), false, &span)?;
                }
                Event::SequenceStart(style, anchor, _) => {
                    if style == StructureStyle::Block {
                        check_indentation(text, &span)?;
                    }
                    state.open(Content::Seq(Vec::new()), style, anchor, &span)?;
                }
                Event::MappingStart(style, anchor, _) => {
                    let content = Content::Map {
                        entries: Vec::new(),
                        names: HashSet::new(),
                        key: None,
                        merges: Vec::new(),
                    };
                    if style == StructureStyle::Block {
                        check_indentation(text, &span)?;
                    }
                    state.open(content, style, anchor, &span)?;
                }
                Event::SequenceEnd | Event::MappingEnd => state.close(text, &span)?,
                _ => {}
            }
        }
        Ok(match documents.len() {
            0 => Value::Null,
            1 => documents.pop().unwrap_or(Value::Null),
            _ => Value::array(documents).with_metadata(Object::from_entries(vec![(
                Key::new("documents"),
                Value::Bool(true),
            )])),
        })
    }
}

struct State {
    stack: Vec<Frame>,
    anchors: HashMap<usize, Anchor>,
    expansions: u64,
    max_entity_count: Option<u64>,
    root: Option<Node>,
}

impl State {
    /// Whether the next node is a key of a block mapping.
    fn expects_block_key(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Frame {
                content: Content::Map { key: None, .. },
                block: true,
                ..
            })
        )
    }

    fn open(
        &mut self,
        content: Content,
        style: StructureStyle,
        anchor: usize,
        span: &Span,
    ) -> Result<()> {
        let block = style == StructureStyle::Block;
        let seq = matches!(content, Content::Seq(_));
        let parent = self.stack.last();
        let depth = parent.map_or(0, |frame| frame.depth) + collection_cost(seq, block, parent);
        if depth > MAX_DEPTH {
            let (line, column) = position(span);
            return Err(FormatError::at(
                format!("the data is nested more than {MAX_DEPTH} levels deep"),
                line,
                column,
            ));
        }
        let start = if block {
            span.start.col()
        } else {
            span.start.byte_offset().unwrap_or(0)
        };
        self.stack.push(Frame {
            content,
            anchor,
            block,
            start,
            depth,
            weight: 1,
        });
        Ok(())
    }

    fn close(&mut self, text: &str, span: &Span) -> Result<()> {
        let Some(frame) = self.stack.pop() else {
            return Ok(());
        };
        if !frame.block
            && let Some(parent) = self.stack.last()
            && parent.block
        {
            check_flow_lines(text, frame.start, span, parent.start)?;
        }
        let value = match frame.content {
            Content::Seq(items) => Value::array(items),
            Content::Map {
                entries,
                names,
                merges,
                ..
            } => Value::Object(Object::from_entries(merge(entries, &names, merges)?)),
        };
        if let Some(parent) = self.stack.last_mut() {
            parent.weight = parent.weight.saturating_add(frame.weight);
        }
        if frame.anchor != 0 {
            self.anchors.insert(
                frame.anchor,
                Anchor {
                    node: Node::Value(value.clone()),
                    weight: frame.weight,
                },
            );
        }
        self.deliver(Node::Value(value), false, span)
    }

    /// Expands an alias. Every expansion adds the size of the anchored
    /// node (its own aliases expanded) to the count `maxEntityCount`
    /// limits, so ordinary reuse of anchors is cheap and nested "billion
    /// laughs" aliases exceed the limit after a few levels.
    fn alias(&mut self, id: usize, span: &Span) -> Result<()> {
        let (line, column) = position(span);
        let Some(anchor) = self.anchors.get(&id) else {
            return Err(FormatError::at(
                "the alias refers to an anchor that is not defined",
                line,
                column,
            ));
        };
        let cost = anchor.weight;
        let node = anchor.node.clone();
        self.expansions = self.expansions.saturating_add(cost);
        if let Some(limit) = self.max_entity_count
            && self.expansions > limit
        {
            return Err(FormatError::at(
                format!(
                    "aliases expand to more than {}, the limit set by `maxEntityCount`",
                    crate::error::counted(i128::from(limit), "node")
                ),
                line,
                column,
            ));
        }
        if let Some(parent) = self.stack.last_mut() {
            parent.weight = parent.weight.saturating_add(cost);
        }
        self.deliver(node, true, span)
    }

    /// Hands a finished node to the enclosing collection.
    fn deliver(&mut self, node: Node, alias: bool, span: &Span) -> Result<()> {
        let Some(frame) = self.stack.last_mut() else {
            self.root = Some(node);
            return Ok(());
        };
        match &mut frame.content {
            Content::Seq(items) => items.push(node.into_value()?),
            Content::Map {
                entries,
                names,
                key,
                merges,
            } => match key.take() {
                Some(name) if is_merge_key(&name) => {
                    let (line, column) = position(span);
                    merges.push((entries.len(), node.into_value()?, line, column));
                }
                Some(name) => entries.push((Key::new(name), node.into_value()?)),
                None => {
                    let (line, column) = position(span);
                    let merge = matches!(&node, Node::Scalar(scalar)
                        if scalar.plain && scalar.tag == TagKind::None && &*scalar.text == MERGE_KEY);
                    let name = key_name(node).ok_or_else(|| {
                        FormatError::at(
                            if alias {
                                "a mapping key must be a scalar, and this alias names a collection"
                            } else {
                                "a mapping key must be a scalar, not a collection"
                            },
                            line,
                            column,
                        )
                    })?;
                    if !names.insert(name.clone()) {
                        return Err(FormatError::at(
                            format!("duplicate key `{name}`"),
                            line,
                            column,
                        ));
                    }
                    // A merge key is told apart from a quoted `"<<"` by a
                    // name no scalar text can have.
                    *key = Some(if merge { Str::from(MERGE_MARK) } else { name });
                }
            },
        }
        Ok(())
    }
}

/// The name a pending merge key has while its value is read: text with a
/// NUL, which no YAML scalar holds.
const MERGE_MARK: &str = "\0<<";

fn is_merge_key(name: &str) -> bool {
    name == MERGE_MARK
}

/// The entries of a mapping with its merge keys applied: the entries of
/// each merged mapping (a `<<` value that is a mapping, or a sequence of
/// mappings, the earlier ones winning) take the place of the `<<` entry,
/// except the keys the mapping has itself or that an earlier merge gave.
fn merge(
    entries: Vec<(Key, Value)>,
    names: &HashSet<Str>,
    merges: Vec<(usize, Value, u64, u64)>,
) -> Result<Vec<(Key, Value)>> {
    if merges.is_empty() {
        return Ok(entries);
    }
    let mut taken: HashSet<Str> = names
        .iter()
        .filter(|name| &***name != MERGE_KEY)
        .cloned()
        .collect();
    let mut out = Vec::with_capacity(entries.len());
    let mut entries = entries.into_iter();
    let mut written = 0;
    for (before, value, line, column) in merges {
        out.extend(entries.by_ref().take(before - written));
        written = before;
        let sources: Vec<&Value> = match value.plain() {
            Value::Object(_) => vec![&value],
            Value::Array(items)
                if items
                    .iter()
                    .all(|item| matches!(item.plain(), Value::Object(_))) =>
            {
                items.iter().collect()
            }
            _ => {
                return Err(FormatError::at(
                    "the merge key `<<` needs a mapping or a sequence of mappings",
                    line,
                    column,
                ));
            }
        };
        for source in sources {
            if let Value::Object(object) = source.plain() {
                for (key, item) in object.iter() {
                    if taken.insert(key.name.clone()) {
                        out.push((key.clone(), item.clone()));
                    }
                }
            }
        }
    }
    out.extend(entries);
    Ok(out)
}

/// The name a node gives as a mapping key: a scalar's text, also when an
/// alias names the scalar. Collections cannot be keys.
fn key_name(node: Node) -> Option<Str> {
    match node {
        Node::Scalar(scalar) => Some(scalar.text.clone()),
        Node::Value(_) => None,
    }
}

/// A flow collection inside a block collection must indent each of its
/// lines after the first more than the block collection's entries
/// (`indent`, a column). The lines run from `start`, the byte offset of
/// the opening bracket, to the line of the closing one (`end`). Blank and
/// comment-only lines may have any indentation.
fn check_flow_lines(text: &str, start: usize, end: &Span, indent: usize) -> Result<()> {
    let Some(stop) = end.start.byte_offset() else {
        return Ok(());
    };
    let Some(inside) = text.get(start..stop) else {
        return Ok(());
    };
    let mut line = end.start.line() - inside.matches('\n').count();
    for row in inside.split('\n').skip(1) {
        line += 1;
        let content = row.trim_start_matches(' ');
        let rest = content.trim_start_matches(['\t', '\r']);
        if rest.is_empty() || rest.starts_with('#') {
            continue;
        }
        let spaces = row.len() - content.len();
        if spaces <= indent {
            return Err(FormatError::at(
                "invalid YAML: a flow collection's lines must be indented more than the block collection holding it",
                line as u64,
                spaces as u64 + 1,
            ));
        }
    }
    Ok(())
}

/// Tabs are rejected in the indentation of a line that starts a block
/// collection or a block mapping key.
fn check_indentation(text: &str, span: &Span) -> Result<()> {
    let Some(offset) = span.start.byte_offset() else {
        return Ok(());
    };
    let Some(before) = text.get(..offset) else {
        return Ok(());
    };
    // Only blanks may precede the node on its line; scanning stops at the
    // first other character, so each check costs at most the indentation.
    let mut tab = false;
    for byte in before.bytes().rev() {
        match byte {
            b'\n' | b'\r' => break,
            b'\t' => tab = true,
            b' ' => {}
            _ => return Ok(()),
        }
    }
    if tab {
        let (line, column) = position(span);
        return Err(FormatError::at(
            "invalid YAML: tabs are not allowed as indentation",
            line,
            column,
        ));
    }
    Ok(())
}

fn position(span: &Span) -> (u64, u64) {
    (span.start.line() as u64, span.start.col() as u64 + 1)
}

fn scan_error(error: &ScanError) -> FormatError {
    let marker = error.marker();
    // The parser's nesting limits lie above `MAX_DEPTH`, and every level
    // counts at least 1, so its limit means the data is nested too deep. The
    // scanner can reach it ahead of the events that would reach ours.
    if matches!(
        error.kind(),
        granit_parser::ErrorKind::RecursionLimitExceeded
    ) {
        return FormatError::at(
            format!("the data is nested more than {MAX_DEPTH} levels deep"),
            marker.line() as u64,
            marker.col() as u64 + 1,
        );
    }
    FormatError::at(
        format!("invalid YAML: {}", error.info()),
        marker.line() as u64,
        marker.col() as u64 + 1,
    )
}
