//! The CSV reader: a single-pass character state machine, so it runs in
//! linear time and streams records from any [`Read`].
//!
//! Fields, as the reader reads them:
//!
//! - A record ends at `\n`, `\r` or `\r\n` outside quotes, or at the end of
//!   the input. The end of the input right after a line break starts no
//!   further record; right after a separator it ends one more, empty field.
//! - Characters up to U+0020 and escaped characters at the start of a
//!   field are kept, unless a quote follows them: then they are dropped and
//!   the field is quoted.
//! - Unquoted fields: a quote is literal. There is no escape character by
//!   default (RFC 4180): a backslash is an ordinary character. With an
//!   `escape` character, it makes the next character literal when that is
//!   the separator, the quote, the escape itself, `\n` or `\r`; before
//!   anything else it stays as written.
//! - Quoted fields run to the closing quote and keep separators and line
//!   breaks. A doubled quote inside them is one quote; with an `escape`
//!   character, the escape before the quote or before itself also stands
//!   for that character. Text after the closing quote, up to the next
//!   separator or line break, is kept after the quoted text. The end of the
//!   input inside a quoted field is an error.
//! - With `ignoreEmptyLine` (the default), a line of nothing but
//!   characters up to U+0020 is skipped, before the header as well as in
//!   the body. A quoted or escaped character makes the line a record, so
//!   `""` is a record of one empty field.
//!
//! Keys come from the header record; duplicate and empty names are kept.
//! Every record has a key for every column of the header (without a
//! header, of the first record): a shorter record gets the missing fields
//! as empty strings, since CSV cannot tell a missing field from an empty
//! one. Fields beyond the header are named `column_<index>` (0-based), as
//! all fields are without a header. The empty fields added to short
//! records may be at most 1,000,000 or 4 per byte of the text read so far,
//! whichever is more, so that a wide header over many short records cannot
//! make reading quadratic; `maxFilledFields` sets another limit instead.
//!
//! Line numbers count physical lines from 1, ended by `\n`, `\r` or
//! `\r\n`, before any CSV parsing, so a quoted line break counts.
//! `headerLineNumber=n` skips `n - 1` lines before looking for the header;
//! records then start on line `bodyStartLineNumber`, or right after the
//! header when that line has been read already. Values below 1 change
//! nothing; fractions are truncated.

use std::io::Read;

use lina_value::{Interner, Key, Object, Value};

use super::{Dialect, line_number};
use crate::encoding::Charset;
use crate::error::{FormatError, Result};
use crate::props::Properties;
use crate::watch::Progress;

/// The text of a record read between two calls of the watch, so that a
/// long field or line is watched as it is read.
const WATCH_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub dialect: Dialect,
    pub header: bool,
    pub header_line: i64,
    pub body_start: i64,
    pub ignore_empty: bool,
    /// `rejectDuplicateHeaders`: a header naming a column twice is an
    /// error instead of giving objects with repeated keys.
    pub reject_duplicates: bool,
    /// The input's `encoding` (default UTF-8); a byte order mark wins.
    pub charset: Charset,
    /// `maxFilledFields`: how many empty fields short records may get in
    /// all.
    pub max_filled: FillLimit,
}

/// How many empty fields short records may get in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FillLimit {
    /// Without `maxFilledFields`: [`MIN_FILLED`], or [`FILLED_PER_BYTE`]
    /// per byte of the text read so far, whichever is more.
    Input,
    /// `maxFilledFields=n`.
    At(u64),
    /// `maxFilledFields=-1`.
    None,
}

/// The empty fields short records may always get without `maxFilledFields`.
const MIN_FILLED: u64 = 1_000_000;

/// The empty fields short records may get per byte read without
/// `maxFilledFields`: real files fill far fewer, while a wide header over
/// one-field rows fills hundreds.
const FILLED_PER_BYTE: u64 = 4;

fn max_filled(props: &Properties) -> Result<FillLimit> {
    let Some(number) = props.number("maxFilledFields")? else {
        return Ok(FillLimit::Input);
    };
    match number.to_i64() {
        Some(-1) => Ok(FillLimit::None),
        Some(limit) if limit >= 0 => Ok(FillLimit::At(limit.unsigned_abs())),
        _ => Err(FormatError::new(format!(
            "`{}` is not a valid value for the reader property `maxFilledFields`: expected a whole number of at least 0, or -1 for no limit",
            number.to_canonical_string()
        ))),
    }
}

impl Options {
    pub(crate) fn from_props(props: &Properties) -> Result<Options> {
        props.bool("streaming")?;
        Ok(Options {
            dialect: Dialect::from_props(props)?,
            header: props.bool_or("header", true)?,
            header_line: line_number(props, "headerLineNumber")?,
            body_start: line_number(props, "bodyStartLineNumber")?,
            ignore_empty: props.bool_or("ignoreEmptyLine", true)?,
            reject_duplicates: props.bool_or("rejectDuplicateHeaders", false)?,
            charset: match props.string("encoding")? {
                Some(name) => Charset::require(name)?,
                None => Charset::Utf8,
            },
            max_filled: max_filled(props)?,
        })
    }
}

/// Fails for a header that names a column twice, naming the columns
/// (counted from 1).
fn reject_duplicate_headers(fields: &[String]) -> Result<()> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (index, name) in fields.iter().enumerate() {
        if let Some(first) = seen.insert(name.as_str(), index) {
            return Err(FormatError::new(format!(
                "the header `{name}` appears in both column {} and column {}, and `rejectDuplicateHeaders` is true",
                first.saturating_add(1),
                index.saturating_add(1)
            ))
            .with_data_path(|| format!("[0].{name}")));
        }
    }
    Ok(())
}

/// Bytes that end a run of ordinary text: the first bytes of the
/// characters a state of the reader handles one by one. A first byte of
/// UTF-8 never occurs inside another character, so a run ends at a
/// character boundary.
pub(crate) struct Stops([bool; 256]);

impl Stops {
    fn new(chars: &[Option<char>]) -> Stops {
        let mut stops = [false; 256];
        for ch in chars.iter().flatten() {
            let mut bytes = [0; 4];
            stops[usize::from(ch.encode_utf8(&mut bytes).as_bytes()[0])] = true;
        }
        Stops(stops)
    }

    /// The length of the run at the start of `text`.
    fn run(&self, text: &str) -> usize {
        text.bytes()
            .position(|byte| self.0[usize::from(byte)])
            .unwrap_or(text.len())
    }
}

/// A stream of characters with one character of lookahead.
pub(crate) trait Source {
    fn peek(&mut self) -> Result<Option<char>>;
    /// Moves past the character [`Source::peek`] returned.
    fn bump(&mut self);
    /// Appends the text up to the next byte that `stops` holds, or up to
    /// the end of the text at hand (the input, a buffer, at most 64 KiB),
    /// to `out` and moves past it.
    fn take_run(&mut self, stops: &Stops, out: &mut String) -> Result<()>;
    /// The bytes of text, in UTF-8, moved past so far.
    fn consumed(&self) -> u64;
}

/// Characters of an in-memory string.
pub(crate) struct StrSource<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> StrSource<'a> {
    pub(crate) fn new(text: &'a str) -> StrSource<'a> {
        StrSource { text, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }
}

impl Source for StrSource<'_> {
    fn peek(&mut self) -> Result<Option<char>> {
        Ok(self.rest().chars().next())
    }

    fn bump(&mut self) {
        if let Some(ch) = self.rest().chars().next() {
            self.pos += ch.len_utf8();
        }
    }

    fn take_run(&mut self, stops: &Stops, out: &mut String) -> Result<()> {
        // At most a buffer's worth, as from a reader, so that the watch is
        // called within a long field.
        let rest = self.rest();
        let mut limit = rest.len().min(WATCH_BYTES);
        while !rest.is_char_boundary(limit) {
            limit -= 1;
        }
        let len = stops.run(&rest[..limit]);
        out.push_str(rest.get(..len).unwrap_or_default());
        self.pos += len;
        Ok(())
    }

    fn consumed(&self) -> u64 {
        self.pos as u64
    }
}

/// Characters decoded incrementally from a reader in the input's
/// `encoding`. A byte order mark is detected and dropped, and malformed
/// input is an error (see [`crate::encoding::Utf8Reader::strict`]).
pub(crate) struct ReadSource<'a> {
    reader: crate::encoding::Utf8Reader<Box<dyn Read + 'a>>,
    raw: Vec<u8>,
    pending: Vec<u8>,
    text: String,
    pos: usize,
    /// The bytes of the buffers of text before `text`.
    before: u64,
    done: bool,
}

impl<'a> ReadSource<'a> {
    pub(crate) fn new(reader: Box<dyn Read + 'a>, charset: Charset) -> ReadSource<'a> {
        ReadSource {
            reader: crate::encoding::Utf8Reader::strict(reader, charset),
            raw: vec![0; 16 * 1024],
            pending: Vec::new(),
            text: String::new(),
            pos: 0,
            before: 0,
            done: false,
        }
    }

    fn fill(&mut self) -> Result<()> {
        while self.pos >= self.text.len() && !self.done {
            self.before += self.text.len() as u64;
            self.text.clear();
            self.pos = 0;
            let read = loop {
                match self.reader.read(&mut self.raw) {
                    Ok(read) => break read,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(FormatError::io(&error)),
                }
            };
            self.done = read == 0;
            self.pending
                .extend_from_slice(self.raw.get(..read).unwrap_or(&[]));
            // The decoder writes valid UTF-8, but a read may end inside a
            // character.
            let valid = match std::str::from_utf8(&self.pending) {
                Ok(_) => self.pending.len(),
                Err(error) => error.valid_up_to(),
            };
            self.text
                .push_str(std::str::from_utf8(&self.pending[..valid]).unwrap_or_default());
            self.pending.drain(..valid);
        }
        Ok(())
    }

    fn rest(&self) -> &str {
        self.text.get(self.pos..).unwrap_or_default()
    }
}

impl Source for ReadSource<'_> {
    fn peek(&mut self) -> Result<Option<char>> {
        if self.pos >= self.text.len() {
            self.fill()?;
        }
        Ok(self.rest().chars().next())
    }

    fn bump(&mut self) {
        if let Some(ch) = self.rest().chars().next() {
            self.pos += ch.len_utf8();
        }
    }

    fn take_run(&mut self, stops: &Stops, out: &mut String) -> Result<()> {
        if self.pos >= self.text.len() {
            self.fill()?;
        }
        let rest = self.rest();
        let len = stops.run(rest);
        out.push_str(rest.get(..len).unwrap_or_default());
        self.pos += len;
        Ok(())
    }

    fn consumed(&self) -> u64 {
        self.before + self.pos as u64
    }
}

/// How a field ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Separator,
    Record,
}

/// Reads records one at a time.
pub(crate) struct RecordReader<S> {
    source: S,
    options: Options,
    header: Vec<Key>,
    /// The number of columns: the header's, or without a header the first
    /// record's. Shorter records get the missing columns as empty fields.
    width: Option<usize>,
    started: bool,
    /// Short values repeat from row to row (`"true"`, `"eu"`); their text
    /// is shared, as the JSON reader shares it.
    values: Interner,
    /// The physical line the reader is on, from 1.
    line: u64,
    /// The line the current record starts on.
    record_line: u64,
    /// The text of the current record's fields, one after the other, and
    /// where each field ends in it.
    text: String,
    ends: Vec<usize>,
    /// Where runs of ordinary text end outside quotes, inside quotes and
    /// after a closing quote.
    unquoted_stops: Stops,
    quoted_stops: Stops,
    after_quote_stops: Stops,
    /// The host's watch, called as a record's text grows.
    progress: Progress,
    /// The length of `text` at which the watch is called next.
    watched: usize,
    /// The text of the records read before the current one.
    text_read: usize,
    /// The empty fields short records got so far.
    filled: u64,
    /// Whether the current record has a quoted or an escaped character, so
    /// that it is a record even when its text is blank (`""`).
    literal: bool,
}

/// Values up to this many bytes are shared between rows.
const SHARED_VALUE_LEN: usize = 16;

/// Blank means only characters up to U+0020.
fn is_blank(ch: char) -> bool {
    ch <= ' '
}

/// Field `index` of a record whose fields are `text`, ending at `ends`.
fn field_text<'t>(text: &'t str, ends: &[usize], index: usize) -> &'t str {
    let start = match index {
        0 => 0,
        _ => ends.get(index - 1).copied().unwrap_or(0),
    };
    let end = ends.get(index).copied().unwrap_or(start);
    text.get(start..end).unwrap_or_default()
}

impl<S: Source> RecordReader<S> {
    pub(crate) fn new(source: S, options: Options) -> RecordReader<S> {
        let dialect = options.dialect;
        let breaks = [Some('\n'), Some('\r')];
        let separator = Some(dialect.separator);
        RecordReader {
            source,
            unquoted_stops: Stops::new(&[separator, dialect.escape, breaks[0], breaks[1]]),
            quoted_stops: Stops::new(&[dialect.quote, dialect.escape, breaks[0], breaks[1]]),
            after_quote_stops: Stops::new(&[separator, breaks[0], breaks[1]]),
            options,
            header: Vec::new(),
            width: None,
            started: false,
            values: Interner::new(),
            line: 1,
            record_line: 1,
            text: String::new(),
            ends: Vec::new(),
            progress: Progress::default(),
            watched: WATCH_BYTES,
            text_read: 0,
            filled: 0,
            literal: false,
        }
    }

    /// The reader, calling `progress` as a long record is read.
    pub(crate) fn watched(mut self, progress: Progress) -> RecordReader<S> {
        self.progress = progress;
        self
    }

    /// Calls the watch once the record's text has grown by 64 KiB.
    fn watch(&mut self) -> Result<()> {
        if self.text.len() >= self.watched {
            self.watched = self.text.len() + WATCH_BYTES;
            self.progress
                .check(self.text_read.saturating_add(self.text.len()))?;
        }
        Ok(())
    }

    /// The next record as an object, or `None` at the end of the input.
    pub(crate) fn next_record(&mut self) -> Result<Option<Value>> {
        if !self.started {
            self.started = true;
            self.start()?;
        }
        while self.record()? {
            if self.options.ignore_empty && self.is_empty_record() {
                continue;
            }
            return self.object().map(Some);
        }
        Ok(None)
    }

    fn start(&mut self) -> Result<()> {
        let before = self.options.header_line.saturating_sub(1).max(0);
        self.skip_lines(before)?;
        if self.options.header {
            while self.record()? {
                if self.options.ignore_empty && self.is_empty_record() {
                    continue;
                }
                let fields: Vec<String> = (0..self.ends.len())
                    .map(|index| field_text(&self.text, &self.ends, index).to_owned())
                    .collect();
                if self.options.reject_duplicates {
                    reject_duplicate_headers(&fields)?;
                }
                self.header = fields.into_iter().map(Key::new).collect();
                self.width = Some(self.header.len());
                break;
            }
        }
        // Records start on the physical line `bodyStartLineNumber`, counting
        // blank lines before the header and quoted line breaks in it.
        let line = i64::try_from(self.line).unwrap_or(i64::MAX);
        self.skip_lines(self.options.body_start.saturating_sub(line).max(0))
    }

    /// The current record as an object.
    fn object(&mut self) -> Result<Value> {
        let count = self.ends.len();
        // Every record has every column: a short one gets empty fields, as
        // a CSV file cannot tell a missing field from an empty one.
        let width = *self.width.get_or_insert(count);
        let missing = width.saturating_sub(count) as u64;
        self.filled = self.filled.saturating_add(missing);
        if missing > 0 {
            self.check_filled()?;
        }
        let RecordReader {
            header,
            values,
            text,
            ends,
            ..
        } = self;
        let entries = (0..count.max(width)).map(|index| {
            let key = header
                .get(index)
                .cloned()
                .unwrap_or_else(|| Key::new(format!("column_{index}")));
            let field = field_text(text, ends, index);
            let value = if field.len() <= SHARED_VALUE_LEN {
                Value::String(values.intern(field))
            } else {
                Value::string(field)
            };
            (key, value)
        });
        Ok(Value::object(Object::from_exact(entries)))
    }

    /// Fails once short records got more empty fields than the limit.
    fn check_filled(&self) -> Result<()> {
        let message = match self.options.max_filled {
            FillLimit::None => return Ok(()),
            FillLimit::At(limit) if self.filled <= limit => return Ok(()),
            FillLimit::At(limit) => format!(
                "short records are filled with more than {limit} empty fields, the limit set by `maxFilledFields`; set it higher, or to -1 for no limit"
            ),
            FillLimit::Input => {
                let read = self.source.consumed();
                let limit = MIN_FILLED.max(read.saturating_mul(FILLED_PER_BYTE));
                if self.filled <= limit {
                    return Ok(());
                }
                format!(
                    "short records are filled with more than {limit} empty fields, the most {read} bytes of input allow ({MIN_FILLED}, or {FILLED_PER_BYTE} per byte); set `maxFilledFields` to a higher limit, or to -1 for no limit"
                )
            }
        };
        Err(FormatError::at(message, self.record_line, 1))
    }

    /// A line of nothing but blank characters outside quotes: a record of
    /// a single blank field without a quoted or escaped character.
    fn is_empty_record(&self) -> bool {
        self.ends.len() == 1 && !self.literal && self.text.chars().all(is_blank)
    }

    /// Skips `count` physical lines. A line ends at `\n`, `\r` or `\r\n`.
    fn skip_lines(&mut self, count: i64) -> Result<()> {
        let mut left = count;
        while left > 0 {
            loop {
                match self.source.peek()? {
                    None => return Ok(()),
                    Some('\n') => {
                        self.source.bump();
                        self.line += 1;
                        break;
                    }
                    Some('\r') => {
                        self.source.bump();
                        self.line += 1;
                        if self.source.peek()? == Some('\n') {
                            self.source.bump();
                        }
                        break;
                    }
                    Some(_) => self.source.bump(),
                }
            }
            left -= 1;
        }
        Ok(())
    }

    /// Consumes a line break: `\n`, `\r` or `\r\n`.
    fn end_line(&mut self) -> Result<()> {
        let first = self.source.peek()?;
        self.source.bump();
        self.line += 1;
        if first == Some('\r') && self.source.peek()? == Some('\n') {
            self.source.bump();
        }
        Ok(())
    }

    /// Reads the fields of the next record into `text` and `ends`; false
    /// at the end of the input.
    fn record(&mut self) -> Result<bool> {
        if self.source.peek()?.is_none() {
            return Ok(false);
        }
        self.text_read = self.text_read.saturating_add(self.text.len());
        self.record_line = self.line;
        self.text.clear();
        self.ends.clear();
        self.literal = false;
        self.watched = WATCH_BYTES;
        loop {
            self.watch()?;
            let end = self.field()?;
            self.ends.push(self.text.len());
            if end == End::Record {
                return Ok(true);
            }
        }
    }

    /// Reads a field onto the end of `text`.
    fn field(&mut self) -> Result<End> {
        let dialect = self.options.dialect;
        let start = self.text.len();
        loop {
            match self.source.peek()? {
                None => return Ok(End::Record),
                Some(ch) if ch == dialect.separator => {
                    self.source.bump();
                    return Ok(End::Separator);
                }
                Some('\n' | '\r') => {
                    self.end_line()?;
                    return Ok(End::Record);
                }
                Some(ch) if dialect.is_quote(ch) => {
                    self.source.bump();
                    self.text.truncate(start);
                    self.literal = true;
                    return self.quoted();
                }
                // An escaped character does not start the field either: a
                // quote after it still opens a quoted field.
                Some(ch) if dialect.is_escape(ch) => {
                    self.source.bump();
                    match self.escaped()? {
                        Some(next) => {
                            self.literal = true;
                            self.text.push(next);
                        }
                        None => {
                            self.text.push(ch);
                            return self.unquoted();
                        }
                    }
                }
                Some(ch) if is_blank(ch) => {
                    self.text.push(ch);
                    self.source.bump();
                }
                Some(_) => return self.unquoted(),
            }
        }
    }

    fn unquoted(&mut self) -> Result<End> {
        let dialect = self.options.dialect;
        loop {
            self.watch()?;
            self.source.take_run(&self.unquoted_stops, &mut self.text)?;
            match self.source.peek()? {
                None => return Ok(End::Record),
                Some(ch) if ch == dialect.separator => {
                    self.source.bump();
                    return Ok(End::Separator);
                }
                Some('\n' | '\r') => {
                    self.end_line()?;
                    return Ok(End::Record);
                }
                // A quote is literal here, also when it is the escape too.
                Some(ch) if dialect.is_quote(ch) => {
                    self.text.push(ch);
                    self.source.bump();
                }
                Some(ch) if dialect.is_escape(ch) => {
                    self.source.bump();
                    let escaped = self.escaped()?;
                    self.literal |= escaped.is_some();
                    self.text.push(escaped.unwrap_or(ch));
                }
                Some(ch) => {
                    self.text.push(ch);
                    self.source.bump();
                }
            }
        }
    }

    /// After an escape character outside quotes: consumes and returns the
    /// next character when the escape applies to it (the separator, the
    /// quote, the escape, `\n` or `\r`).
    fn escaped(&mut self) -> Result<Option<char>> {
        let dialect = self.options.dialect;
        match self.source.peek()? {
            Some(next)
                if next == dialect.separator
                    || next == '\n'
                    || next == '\r'
                    || dialect.is_quote(next)
                    || dialect.is_escape(next) =>
            {
                self.source.bump();
                Ok(Some(next))
            }
            _ => Ok(None),
        }
    }

    fn quoted(&mut self) -> Result<End> {
        let dialect = self.options.dialect;
        let start = self.line;
        loop {
            self.watch()?;
            self.source.take_run(&self.quoted_stops, &mut self.text)?;
            match self.source.peek()? {
                None => {
                    return Err(FormatError::new(format!(
                        "the quoted field that starts on line {start} is not closed: the input ends inside it"
                    )));
                }
                Some(ch) if dialect.is_quote(ch) => {
                    self.source.bump();
                    // A doubled quote is one quote.
                    if self.source.peek()? == Some(ch) {
                        self.text.push(ch);
                        self.source.bump();
                        continue;
                    }
                    return self.after_quote();
                }
                Some(ch) if dialect.is_escape(ch) => {
                    self.source.bump();
                    match self.source.peek()? {
                        Some(next) if dialect.is_quote(next) || dialect.is_escape(next) => {
                            self.text.push(next);
                            self.source.bump();
                        }
                        _ => self.text.push(ch),
                    }
                }
                Some(ch) => {
                    self.text.push(ch);
                    self.source.bump();
                    if ch == '\n' || (ch == '\r' && self.source.peek()? != Some('\n')) {
                        self.line += 1;
                    }
                }
            }
        }
    }

    /// Keeps the text after a closing quote, up to the end of the field,
    /// after the quoted text: `"a"b` is `ab`.
    fn after_quote(&mut self) -> Result<End> {
        loop {
            self.source
                .take_run(&self.after_quote_stops, &mut self.text)?;
            match self.source.peek()? {
                None => return Ok(End::Record),
                Some(ch) if ch == self.options.dialect.separator => {
                    self.source.bump();
                    return Ok(End::Separator);
                }
                Some('\n' | '\r') => {
                    self.end_line()?;
                    return Ok(End::Record);
                }
                Some(ch) => {
                    self.text.push(ch);
                    self.source.bump();
                }
            }
        }
    }
}

impl<S: Source> Iterator for RecordReader<S> {
    type Item = Result<Value>;

    fn next(&mut self) -> Option<Result<Value>> {
        self.next_record().transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, props: &Properties) -> Vec<Vec<(String, String)>> {
        let value = crate::csv::read(text.as_bytes(), props).unwrap();
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                row.as_object()
                    .unwrap()
                    .iter()
                    .map(|(key, value)| (key.name.to_string(), value.as_str().unwrap().to_owned()))
                    .collect()
            })
            .collect()
    }

    fn row(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn duplicate_headers_are_kept_or_rejected() {
        let text = "id,name,id\n1,a,2\n";
        // Both columns are kept.
        assert_eq!(
            read(text, &Properties::new()),
            vec![row(&[("id", "1"), ("name", "a"), ("id", "2")])]
        );
        let strict = Properties::new().with("rejectDuplicateHeaders", true);
        let error = crate::csv::read(text.as_bytes(), &strict).unwrap_err();
        assert!(error.message.contains("column 1 and column 3"), "{error}");
        assert_eq!(error.data_path.as_deref(), Some("[0].id"));
        assert_eq!(
            read("a,b\n1,2\n", &strict),
            vec![row(&[("a", "1"), ("b", "2")])]
        );
        // Listed among the known properties like every other.
        let unknown = Properties::new().with("nope", true);
        let error = crate::read("application/csv", text.as_bytes(), &unknown).unwrap_err();
        assert!(
            error.message.contains("`rejectDuplicateHeaders`"),
            "{error}"
        );
    }

    #[test]
    fn reads_quotes_escapes_and_ragged_rows() {
        let props = Properties::new();
        // RFC 4180 by default: a backslash is an ordinary character, a
        // doubled quote is one quote, and text after a closing quote is kept.
        assert_eq!(
            read("a,b\n \"x,y\",q\\,r\n1\n1,2,3\n", &props),
            vec![
                row(&[("a", "x,y"), ("b", "q\\"), ("column_2", "r")]),
                // A short row gets the missing columns as empty fields.
                row(&[("a", "1"), ("b", "")]),
                row(&[("a", "1"), ("b", "2"), ("column_2", "3")]),
            ]
        );
        assert_eq!(
            read("a\n\"q\"\"r\"x\n \n\"\"\n", &props),
            // A line of spaces is skipped, a quoted empty field is not.
            vec![row(&[("a", "q\"rx")]), row(&[("a", "")])]
        );
        assert_eq!(
            read(
                "id,note\n1,\"Labelled \"\"express\"\" now\",5\n2,\"C:\\path\\\",6\n3,x,7\n",
                &props
            ),
            vec![
                row(&[
                    ("id", "1"),
                    ("note", "Labelled \"express\" now"),
                    ("column_2", "5")
                ]),
                row(&[("id", "2"), ("note", "C:\\path\\"), ("column_2", "6")]),
                row(&[("id", "3"), ("note", "x"), ("column_2", "7")]),
            ]
        );
        // An explicit escape character escapes, inside quotes and out.
        let escaped = Properties::new().with("escape", "\\");
        assert_eq!(
            read("a,b\n\"x\\\"y\",q\\,r\n", &escaped),
            vec![row(&[("a", "x\"y"), ("b", "q,r")])]
        );
        // The end of the input inside a quoted field is an error.
        let error = crate::csv::read(b"a\n1\n\"open\nmore", &props).unwrap_err();
        assert_eq!(
            error.message,
            "the quoted field that starts on line 3 is not closed: the input ends inside it"
        );
    }

    /// Found by the `formats` fuzzer: a 316 KB input of a 594-column
    /// header over 20,000 one-field rows read as 11.9 million fields.
    #[test]
    fn limits_the_fields_short_rows_get() {
        let limit = |n: i64| Properties::new().with("maxFilledFields", n);
        let text = "a,b,c\n1\n2,3\n4,5,6\n";
        // Two fields for the first row, one for the second.
        assert_eq!(read(text, &limit(3)).len(), 3);
        let error = crate::csv::read(text.as_bytes(), &limit(2)).unwrap_err();
        assert_eq!(
            error.message,
            "short records are filled with more than 2 empty fields, the limit set by `maxFilledFields`; set it higher, or to -1 for no limit"
        );
        assert_eq!(
            error.location,
            Some(crate::Location::Text { line: 3, column: 1 })
        );
        assert_eq!(read(text, &limit(-1)).len(), 3);
        assert!(crate::csv::read(text.as_bytes(), &limit(-2)).is_err());
        // By default the limit grows with the input: a file whose rows
        // all lack their last field reads, also past 1,000,000 rows.
        let rows = format!("a,b,c\n{}", "1,2\n".repeat(1_200_000));
        assert_eq!(read(&rows, &Properties::new()).len(), 1_200_000);
        // A wide header over one-field rows fills hundreds of fields per
        // byte, and fails early, from a reader too.
        let header: Vec<String> = (0..2_000).map(|index| format!("c{index}")).collect();
        let wide = format!("{}\n{}", header.join(","), "x\n".repeat(1_000));
        let error = crate::csv::read(wide.as_bytes(), &Properties::new()).unwrap_err();
        assert!(
            error.message.starts_with(
                "short records are filled with more than 1000000 empty fields, the most "
            ),
            "{error}"
        );
        assert!(
            error
                .message
                .contains("set `maxFilledFields` to a higher limit"),
            "{error}"
        );
        let streamed = |text: &str| {
            crate::csv::records(Box::new(text.as_bytes()), &Properties::new())
                .unwrap()
                .collect::<Result<Vec<_>>>()
        };
        assert!(streamed(&wide).is_err());
        assert_eq!(streamed(&rows).unwrap().len(), 1_200_000);
        let error = crate::csv::read(
            wide.as_bytes(),
            &Properties::new().with("maxFilledFields", 3_000_000),
        );
        assert!(error.is_ok());
        // Without a header, the first row's width counts.
        let bare = Properties::new()
            .with("header", false)
            .with("maxFilledFields", 1);
        assert!(crate::csv::read(b"a,b\nc\nd\n", &bare).is_err());
    }

    #[test]
    fn counts_physical_lines_for_the_body_start() {
        // A blank line before the header, a quoted break in the header and
        // an empty `\r\n` line each count as one line.
        let props = Properties::new().with("bodyStartLineNumber", 6i64);
        assert_eq!(
            read(" \r\n\"x\ny\",z\r\n\r\na,b\r\n1,2\r\n", &props),
            vec![row(&[("x\ny", "1"), ("z", "2")])]
        );
        // Without a header, records start on the body start line.
        let props = Properties::new()
            .with("header", false)
            .with("headerLineNumber", 2i64)
            .with("bodyStartLineNumber", 3i64);
        assert_eq!(read("a\nb\nc\n", &props), vec![row(&[("column_0", "c")])]);
    }

    #[test]
    fn honours_line_numbers() {
        let props = Properties::new()
            .with("headerLineNumber", 2i64)
            .with("bodyStartLineNumber", 4i64);
        assert_eq!(
            read("x,y\nz,w\na,b\n1,2\n", &props),
            vec![row(&[("z", "1"), ("w", "2")])]
        );
    }

    #[test]
    fn decodes_the_encoding_and_rejects_malformed_input() {
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("a,b\n\u{e9},2\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let row = |value: &str| {
            let mut object = lina_value::ObjectBuilder::new();
            object.push("a", Value::from(value));
            object.push("b", Value::from("2"));
            Value::object(object.build())
        };
        let expected = vec![row("\u{e9}")];
        let whole = crate::csv::read(&utf16, &Properties::new()).unwrap();
        assert_eq!(whole, Value::array(expected.clone()));
        let streamed: Vec<Value> =
            crate::csv::records(Box::new(Trickle(&utf16)), &Properties::new())
                .unwrap()
                .collect::<Result<_>>()
                .unwrap();
        assert_eq!(streamed, expected);
        let latin1 = Properties::new().with("encoding", "ISO-8859-1");
        assert_eq!(
            crate::csv::read(b"a,b\n\xe9,2\n", &latin1).unwrap(),
            Value::array(expected)
        );
        let error = crate::csv::read(b"a,b\n\xe9,2\n", &Properties::new()).unwrap_err();
        assert!(error.message.contains("not valid UTF-8"), "{error}");
        assert_eq!(error.location, Some(crate::Location::Offset(4)));
        let streamed: Result<Vec<Value>> =
            crate::csv::records(Box::new(Trickle(b"a,b\n\xe9,2\n")), &Properties::new())
                .unwrap()
                .collect();
        assert_eq!(
            streamed.unwrap_err().location,
            Some(crate::Location::Offset(4))
        );
    }

    /// A reader that hands out one byte per call.
    struct Trickle<'a>(&'a [u8]);

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match (self.0.split_first(), buf.first_mut()) {
                (Some((byte, rest)), Some(slot)) => {
                    *slot = *byte;
                    self.0 = rest;
                    Ok(1)
                }
                _ => Ok(0),
            }
        }
    }

    #[test]
    fn streaming_matches_reading_whole_input() {
        let input: &[u8] =
            b"\xef\xbb\xbf k,\"v\"\r\n\xc3\xa9\xe2\x82\xac,\"a\r\nb\"x\r\n\r\n1,2,3\n\xf0\x9f\x98\x80";
        let whole = crate::csv::read(input, &Properties::new()).unwrap();
        let streamed: Vec<Value> =
            crate::csv::records(Box::new(Trickle(input)), &Properties::new())
                .unwrap()
                .collect::<Result<_>>()
                .unwrap();
        assert_eq!(whole, Value::array(streamed));
    }

    #[test]
    fn streams_records_from_a_reader() {
        let input: &[u8] = b"\xEF\xBB\xBFa,b\r\n1,\"2\r\n3\"\r\n";
        let records: Vec<Value> = crate::csv::records(Box::new(input), &Properties::new())
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(records.len(), 1);
        let object = records[0].as_object().unwrap();
        assert_eq!(object.get("a").unwrap().as_str(), Some("1"));
        assert_eq!(object.get("b").unwrap().as_str(), Some("2\r\n3"));
    }

    #[test]
    fn a_quoted_blank_line_is_a_record() {
        let read = |text: &[u8]| crate::csv::read(text, &Properties::new()).unwrap();
        let rows = read(b"a\n1\n\"\"\n \n\" \"\n2\n");
        let texts: Vec<&str> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_object().unwrap().get("a").unwrap().as_str().unwrap())
            .collect();
        assert_eq!(texts, ["1", "", " ", "2"]);
        let escaped =
            crate::csv::read(b"a\n\\\n\n", &Properties::new().with("escape", "\\")).unwrap();
        assert_eq!(escaped.as_array().unwrap().len(), 1);
    }
}
