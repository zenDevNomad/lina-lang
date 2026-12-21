//! The JSON writer.
//!
//! Pretty output indents by two spaces and writes `"key": value`; empty
//! arrays and objects are `[]` and `{}`. Compact output (`indent=false`)
//! has no spaces between tokens: `{"a":1,"b":[1,2]}`. There is never a
//! trailing newline.

use std::borrow::Cow;
use std::fmt::Write as _;

use lina_value::{Key, Object, Value};

use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::scalar::{scalar_text, with_temporal_format};
use crate::watch::Progress;

/// Which nulls `skipNullOn` drops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkipNull {
    pub arrays: bool,
    pub objects: bool,
}

impl SkipNull {
    pub(crate) fn parse(value: Option<&str>) -> SkipNull {
        match value {
            Some("arrays") => SkipNull {
                arrays: true,
                objects: false,
            },
            Some("objects") => SkipNull {
                arrays: false,
                objects: true,
            },
            Some("everywhere") => SkipNull {
                arrays: true,
                objects: true,
            },
            _ => SkipNull::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub indent: bool,
    pub skip_null: SkipNull,
    pub write_attributes: bool,
    pub duplicate_key_as_array: bool,
    pub growth: Progress,
}

impl Options {
    pub(crate) fn from_props(props: &Properties) -> Result<Options> {
        // `deferred` tells the runner to stream the output; it does not change
        // the bytes.
        props.bool("deferred")?;
        Ok(Options {
            indent: props.bool_or("indent", true)?,
            skip_null: SkipNull::parse(props.choice("skipNullOn", super::SKIP_NULL_ON)?),
            write_attributes: props.bool_or("writeAttributes", false)?,
            duplicate_key_as_array: props.bool_or("duplicateKeyAsArray", false)?,
            growth: props.progress(),
        })
    }

    /// Options for one-line output, as NDJSON uses.
    pub(crate) fn compact() -> Options {
        Options {
            indent: false,
            skip_null: SkipNull::default(),
            write_attributes: false,
            duplicate_key_as_array: false,
            growth: Progress::default(),
        }
    }
}

pub(crate) struct Writer<'o> {
    pub options: &'o Options,
    pub out: String,
    /// Where full chunks of `out` go, when the text is streamed.
    sink: Option<&'o mut dyn std::io::Write>,
    /// The bytes passed on to the sink.
    passed: usize,
}

/// How much text a streaming writer collects before passing it on.
const CHUNK: usize = 64 * 1024;

/// The same compact object as `Writer::value`, directly from plain keys
/// and projected JSON scalars. Keep the same per-member watch points.
pub(super) fn append_fields(
    options: &Options,
    out: &mut String,
    comma: bool,
    fields: &[(&Key, lina_value::FieldRef<'_>)],
) -> Result<()> {
    use lina_value::FieldRef;
    let start = out.len();
    let result = (|| {
        if comma {
            out.push(',');
        }
        out.push('{');
        for (i, (key, field)) in fields.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_string(out, &key.name);
            out.push(':');
            match field {
                FieldRef::Null => out.push_str("null"),
                FieldRef::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                FieldRef::Text(text) => write_string(out, text),
                FieldRef::Decimal { unscaled, scale } => {
                    if *scale == 0 {
                        out.push_str(itoa::Buffer::new().format(*unscaled));
                    } else {
                        let number = lina_value::Number::from_scaled_i64(*unscaled, *scale);
                        let _ = write!(out, "{number}");
                    }
                }
                FieldRef::Count(n) => {
                    out.push_str(itoa::Buffer::new().format(*n));
                }
            }
            options.growth.check(out.len())?;
        }
        out.push('}');
        options.growth.check(out.len())
    })();
    if result.is_err() {
        out.truncate(start);
    }
    result
}

impl<'o> Writer<'o> {
    pub(crate) fn new(options: &'o Options) -> Writer<'o> {
        Writer {
            options,
            out: String::new(),
            sink: None,
            passed: 0,
        }
    }

    /// A writer that passes its text to `sink` in chunks instead of
    /// collecting all of it; call [`Writer::finish`] at the end.
    pub(crate) fn streaming(
        options: &'o Options,
        sink: &'o mut dyn std::io::Write,
        value: &Value,
    ) -> Writer<'o> {
        // A fold or a filter can leave just a scalar or an empty container.
        // Reserve a full chunk only when there are members to traverse.
        let capacity = match value.plain() {
            Value::Array(a) if !a.is_empty() => CHUNK + 1024,
            Value::Object(o) if !o.is_empty() => CHUNK + 1024,
            Value::Range(_) => CHUNK + 1024,
            _ => 32,
        };
        Writer {
            options,
            out: String::with_capacity(capacity),
            sink: Some(sink),
            passed: 0,
        }
    }

    fn flush_full(&mut self) -> Result<()> {
        if self.out.len() >= CHUNK {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if let Some(sink) = self.sink.as_mut() {
            sink.write_all(self.out.as_bytes())
                .map_err(|error| FormatError::new(format!("cannot write the output: {error}")))?;
            self.passed += self.out.len();
            self.out.clear();
        }
        Ok(())
    }

    /// Passes the rest of the text to the sink.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.flush()
    }

    fn newline(&mut self, level: usize) {
        if self.options.indent {
            self.out.push('\n');
            for _ in 0..level {
                self.out.push_str("  ");
            }
        }
    }

    /// Append directly to a record encoder's reusable buffer. If writing
    /// fails, leave the previous records (including separators) intact.
    pub(crate) fn append(
        options: &Options,
        out: &mut String,
        prefix: &str,
        value: &Value,
        level: usize,
    ) -> Result<()> {
        let start = out.len();
        let mut writer = Writer::new(options);
        writer.out = std::mem::take(out);
        writer.out.push_str(prefix);
        let result = writer.value(value, level);
        *out = writer.out;
        if result.is_err() {
            out.truncate(start);
        }
        result
    }

    /// Writes `value` with its first line at the current position and
    /// later lines indented for nesting level `level`. The walk is
    /// iterative, so nesting depth costs heap, not stack.
    pub(crate) fn value(&mut self, value: &Value, level: usize) -> Result<()> {
        // A flat record never needs to allocate a stack.
        let Some(mut frame) = self.open(Item::Plain(value), level)? else {
            return self.options.growth.check(self.passed + self.out.len());
        };
        let mut parents = smallvec::SmallVec::<[Frame; 1]>::new();
        loop {
            let Some(member) = frame.members.next() else {
                // An empty array or object closes on its own line: `[]`.
                if frame.written > 0 {
                    self.newline(frame.item_level - 1);
                }
                self.out.push(frame.close);
                let Some(parent) = parents.pop() else { break };
                frame = parent;
                continue;
            };
            if frame.written > 0 {
                self.out.push(',');
            }
            frame.written += 1;
            let item_level = frame.item_level;
            self.newline(item_level);
            if let Some(label) = &member.label {
                write_string(&mut self.out, label);
                self.out
                    .push_str(if self.options.indent { ": " } else { ":" });
            }
            frame.label = member.label;
            match self.open(member.item, item_level) {
                Ok(Some(child)) => parents.push(std::mem::replace(&mut frame, child)),
                Ok(None) => {}
                Err(error) => {
                    return Err(error.with_data_path(|| frame_path(parents.iter().chain([&frame]))));
                }
            }
            self.options.growth.check(self.passed + self.out.len())?;
            self.flush_full()?;
        }
        self.options.growth.check(self.passed + self.out.len())
    }

    /// Writes a scalar item, or writes the opening bracket of a container
    /// item and returns the frame of its members.
    fn open<'a>(&mut self, item: Item<'a>, level: usize) -> Result<Option<Frame<'a>>> {
        if level > crate::MAX_DEPTH {
            return Err(crate::depth_error());
        }
        if let Item::Plain(value) = &item
            && let Cow::Owned(formatted) = with_temporal_format(value)?
        {
            self.scalar(&formatted)?;
            return Ok(None);
        }
        let skip = self.options.skip_null;
        let (open, close, members): (char, char, Members) = match item {
            Item::Integer(n) => {
                self.out.push_str(itoa::Buffer::new().format(n));
                return Ok(None);
            }
            // Each value keeps its own key's attributes.
            Item::Grouped(entries) => ('[', ']', Members::Grouped(entries.into_iter())),
            Item::Keyed(key, value) => {
                let attributes = key.attributes().filter(|attributes| !attributes.is_empty());
                match attributes {
                    Some(attributes) if self.options.write_attributes => {
                        let mut members = Vec::new();
                        for (name, attribute) in attributes.iter() {
                            if skip.objects && attribute.is_null() {
                                continue;
                            }
                            members.push(Member {
                                label: Some(Cow::Owned(format!("@{}", name.name))),
                                item: Item::Plain(attribute),
                            });
                        }
                        let members = match value.plain() {
                            Value::Object(object) => {
                                let fields = self.object_members(object);
                                Members::WithAttributes {
                                    attributes: members.into_iter(),
                                    fields: Box::new(fields),
                                }
                            }
                            other => {
                                if !(skip.objects && other.is_null()) {
                                    members.push(Member {
                                        label: Some(Cow::Borrowed("__text")),
                                        item: Item::Plain(other),
                                    });
                                }
                                Members::Listed(members.into_iter())
                            }
                        };
                        ('{', '}', members)
                    }
                    _ => return self.open(Item::Plain(value), level),
                }
            }
            Item::Plain(value) => match value.plain() {
                Value::Null => return self.text("null"),
                Value::Bool(true) => return self.text("true"),
                Value::Bool(false) => return self.text("false"),
                Value::Number(number) => {
                    match number.source_text() {
                        Some(text) => self.out.push_str(text),
                        None => match number.small_integer() {
                            Some(n) => self.out.push_str(itoa::Buffer::new().format(n)),
                            None => {
                                let _ = write!(self.out, "{number}");
                            }
                        },
                    }
                    return Ok(None);
                }
                Value::Array(items) => (
                    '[',
                    ']',
                    Members::Items {
                        items: items.iter(),
                        skip_nulls: skip.arrays,
                    },
                ),
                Value::Range(range) => (
                    '[',
                    ']',
                    Members::Range {
                        range: *range,
                        next: 0,
                    },
                ),
                Value::Object(object) => ('{', '}', self.object_members(object)),
                Value::Function(_) => {
                    return Err(FormatError::new("cannot write a Function as JSON"));
                }
                Value::Binary(_) => {
                    self.scalar(value)?;
                    return Ok(None);
                }
                other => {
                    self.scalar(other)?;
                    return Ok(None);
                }
            },
        };
        self.out.push(open);
        Ok(Some(Frame {
            members,
            written: 0,
            label: None,
            item_level: level + 1,
            close,
        }))
    }

    fn text<'a>(&mut self, text: &str) -> Result<Option<Frame<'a>>> {
        self.out.push_str(text);
        Ok(None)
    }

    fn scalar(&mut self, value: &Value) -> Result<()> {
        // JSON has no bytes: a Binary is written as Base64 text, or as
        // hexadecimal when it carries `base: "16"`.
        if let Value::Binary(bytes) = value.plain() {
            write_string(&mut self.out, &crate::scalar::binary_text(value, bytes));
            return Ok(());
        }
        match scalar_text(value) {
            Some(text) => {
                write_string(&mut self.out, &text);
                Ok(())
            }
            None => Err(FormatError::new(format!(
                "cannot write {} as JSON",
                crate::error::a(value.type_name())
            ))),
        }
    }

    /// The members of an object: its entries, without null values under
    /// `skipNullOn`, and with repeated names grouped into one array under
    /// `duplicateKeyAsArray` (at the position of the first).
    fn object_members<'a>(&self, object: &'a Object) -> Members<'a> {
        let skip_nulls = self.options.skip_null.objects;
        if !self.options.duplicate_key_as_array {
            return Members::Entries {
                entries: object.entries().iter(),
                skip_nulls,
            };
        }
        let kept = object
            .entries()
            .iter()
            .filter(|(_, value)| !(skip_nulls && value.is_null()));
        let mut groups: Vec<Vec<(&Key, &Value)>> = Vec::new();
        // Keys in different namespaces (`a` and `ns0#a`) are different keys.
        let mut index: std::collections::HashMap<(Option<&str>, &str), usize> =
            std::collections::HashMap::new();
        for (key, value) in kept {
            let name = (
                key.namespace.as_deref().map(|namespace| &*namespace.uri),
                &*key.name,
            );
            match index
                .get(&name)
                .and_then(|position| groups.get_mut(*position))
            {
                Some(group) => group.push((key, value)),
                None => {
                    index.insert(name, groups.len());
                    groups.push(vec![(key, value)]);
                }
            }
        }
        let members = groups
            .into_iter()
            .filter_map(|group| match group.as_slice() {
                [] => None,
                [(key, value)] => Some(Member::keyed(key, value)),
                [(key, _), ..] => Some(Member {
                    label: Some(Cow::Borrowed(&key.name)),
                    item: Item::Grouped(group),
                }),
            })
            .collect::<Vec<_>>();
        Members::Listed(members.into_iter())
    }
}

/// Something to write: a value, an entry value whose key may carry
/// attributes, or the entries of a repeated key under `duplicateKeyAsArray`.
enum Item<'a> {
    Plain(&'a Value),
    Keyed(&'a Key, &'a Value),
    Grouped(Vec<(&'a Key, &'a Value)>),
    /// A range produces integers by value, without materializing an array.
    Integer(i64),
}

struct Member<'a> {
    label: Option<Cow<'a, str>>,
    item: Item<'a>,
}

impl<'a> Member<'a> {
    fn plain(value: &'a Value) -> Self {
        Member {
            label: None,
            item: Item::Plain(value),
        }
    }

    fn keyed(key: &'a Key, value: &'a Value) -> Self {
        Member {
            label: Some(Cow::Borrowed(&key.name)),
            item: if key.attributes().is_some() {
                Item::Keyed(key, value)
            } else {
                Item::Plain(value)
            },
        }
    }
}

/// Visit one member at a time so the output limit and the watch can
/// stop a large object, array or range before copying all its members.
/// Only `duplicateKeyAsArray` needs to group fields before writing.
enum Members<'a> {
    Listed(std::vec::IntoIter<Member<'a>>),
    Grouped(std::vec::IntoIter<(&'a Key, &'a Value)>),
    WithAttributes {
        attributes: std::vec::IntoIter<Member<'a>>,
        fields: Box<Members<'a>>,
    },
    Entries {
        entries: std::slice::Iter<'a, (Key, Value)>,
        skip_nulls: bool,
    },
    Items {
        items: std::slice::Iter<'a, Value>,
        skip_nulls: bool,
    },
    Range {
        range: lina_value::Range,
        next: usize,
    },
}

impl<'a> Iterator for Members<'a> {
    type Item = Member<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Members::Listed(members) => members.next(),
            Members::Grouped(entries) => entries.next().map(|(key, value)| Member {
                label: None,
                item: Item::Keyed(key, value),
            }),
            Members::WithAttributes { attributes, fields } => {
                attributes.next().or_else(|| fields.next())
            }
            Members::Entries {
                entries,
                skip_nulls,
            } => entries
                .find(|(_, value)| !(*skip_nulls && value.is_null()))
                .map(|(key, value)| Member::keyed(key, value)),
            Members::Items { items, skip_nulls } => items
                .find(|item| !(*skip_nulls && item.is_null()))
                .map(Member::plain),
            Members::Range { range, next } => {
                let number = range.get(*next)?;
                *next += 1;
                Some(Member {
                    label: None,
                    item: Item::Integer(number),
                })
            }
        }
    }
}

/// An open array or object.
struct Frame<'a> {
    members: Members<'a>,
    written: usize,
    /// The key of the member being written, for an object's members.
    label: Option<Cow<'a, str>>,
    /// The level of the members' lines.
    item_level: usize,
    close: char,
}

/// The data path of the member being written inside the open frames.
fn frame_path<'a, 'v: 'a>(stack: impl Iterator<Item = &'a Frame<'v>>) -> String {
    let mut path = String::new();
    for frame in stack {
        match &frame.label {
            Some(label) => path.push_str(&crate::key_segment(label)),
            None => path.push_str(&crate::index_segment(frame.written.saturating_sub(1))),
        }
    }
    path
}

/// Appends `text` as a JSON string literal, escaping
/// `"` and `\`, the short escapes `\b \t \n \f \r`, and `\uXXXX` for other
/// control characters, U+007F–U+009F, U+00AD, U+0600–U+0604, U+070F,
/// U+17B4, U+17B5, U+200C–U+200F, U+2060–U+206F, U+FEFF and
/// U+FFF0–U+FFFF. Everything else, including `/`, is written as is.
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    if text
        .bytes()
        .all(|byte| matches!(byte, b' '..=b'~') && !matches!(byte, b'"' | b'\\'))
    {
        out.push_str(text);
        out.push('"');
        return;
    }
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        let escape: Option<&str> = match ch {
            '"' => Some("\\\""),
            '\\' => Some("\\\\"),
            '\u{8}' => Some("\\b"),
            '\t' => Some("\\t"),
            '\n' => Some("\\n"),
            '\u{c}' => Some("\\f"),
            '\r' => Some("\\r"),
            _ => None,
        };
        if let Some(escape) = escape {
            out.push_str(&text[start..index]);
            out.push_str(escape);
            start = index + ch.len_utf8();
        } else if needs_unicode_escape(ch) {
            out.push_str(&text[start..index]);
            push_unicode_escape(out, ch);
            start = index + ch.len_utf8();
        }
    }
    out.push_str(&text[start..]);
    out.push('"');
}

fn needs_unicode_escape(ch: char) -> bool {
    matches!(
        ch,
        '\u{0}'..='\u{1f}'
            | '\u{7f}'..='\u{9f}'
            | '\u{ad}'
            | '\u{600}'..='\u{604}'
            | '\u{70f}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{200c}'..='\u{200f}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff0}'..='\u{ffff}'
    )
}

fn push_unicode_escape(out: &mut String, ch: char) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let code = u32::from(ch);
    out.push_str("\\u");
    for shift in [12, 8, 4, 0] {
        out.push(char::from(HEX[((code >> shift) & 0xF) as usize]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_writes_the_same_text() {
        let records: Vec<Value> = (0..20_000)
            .map(|index| {
                Value::Object(lina_value::Object::from_entries(vec![
                    (Key::new("id"), Value::from(index as i64)),
                    (Key::new("name"), Value::from(format!("item {index}"))),
                    (Key::new("tags"), Value::array(vec![Value::from("a")])),
                ]))
            })
            .collect();
        let value = Value::array(records);
        for indent in [true, false] {
            let options = Options {
                indent,
                ..Options::compact()
            };
            let mut whole = Writer::new(&options);
            whole.value(&value, 0).unwrap();
            let mut streamed = Vec::new();
            let mut writer = Writer::streaming(&options, &mut streamed, &value);
            writer.value(&value, 0).unwrap();
            writer.finish().unwrap();
            assert!(streamed.len() > 4 * CHUNK);
            assert_eq!(String::from_utf8(streamed).unwrap(), whole.out);
        }
    }

    #[test]
    fn grouped_values_keep_their_attributes() {
        let attributed = |value: &str| {
            Key::new("a").with_attributes(lina_value::Attributes::from_entries(vec![(
                lina_value::QName::local("id"),
                Value::from(value),
            )]))
        };
        let value = Value::Object(lina_value::Object::from_entries(vec![
            (attributed("1"), Value::from(1i64)),
            (Key::new("a"), Value::from(2i64)),
            (attributed("3"), Value::Null),
        ]));
        let options = Options {
            write_attributes: true,
            duplicate_key_as_array: true,
            ..Options::compact()
        };
        let mut writer = Writer::new(&options);
        writer.value(&value, 0).unwrap();
        assert_eq!(
            writer.out,
            r#"{"a":[{"@id":"1","__text":1},2,{"@id":"3","__text":null}]}"#
        );
    }

    #[test]
    fn attributes_precede_object_fields_with_or_without_grouping() {
        let key = Key::new("order").with_attributes(lina_value::Attributes::from_entries(vec![
            (lina_value::QName::local("id"), Value::from("a")),
            (lina_value::QName::local("empty"), Value::Null),
        ]));
        let fields = Value::Object(Object::from_entries(vec![
            (Key::new("first"), Value::from(1)),
            (Key::new("empty"), Value::Null),
            (Key::new("second"), Value::from(2)),
            (Key::new("first"), Value::from(3)),
        ]));
        let value = Value::Object(Object::from_entries(vec![(key, fields)]));
        for (group, expected) in [
            (
                false,
                r#"{"order":{"@id":"a","first":1,"second":2,"first":3}}"#,
            ),
            (true, r#"{"order":{"@id":"a","first":[1,3],"second":2}}"#),
        ] {
            let options = Options {
                write_attributes: true,
                duplicate_key_as_array: group,
                skip_null: SkipNull::parse(Some("objects")),
                ..Options::compact()
            };
            let mut writer = Writer::new(&options);
            writer.value(&value, 0).unwrap();
            assert_eq!(writer.out, expected);
        }
    }

    #[test]
    fn escapes_control_characters() {
        let mut out = String::new();
        write_string(
            &mut out,
            "a\"\\/\u{1}\u{7f}\u{a0}\u{ad}\u{2028}\u{feff}é😀\t",
        );
        assert_eq!(
            out,
            "\"a\\\"\\\\/\\u0001\\u007f\u{a0}\\u00ad\u{2028}\\ufeffé😀\\t\""
        );
    }
}
