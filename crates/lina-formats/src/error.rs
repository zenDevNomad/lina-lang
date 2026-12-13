//! The error type shared by every reader and writer.

use std::fmt;

/// Where in the input or in the written value an error happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// A position in the input text. Lines and columns start at 1; columns
    /// count characters, not bytes.
    Text { line: u64, column: u64 },
    /// A byte offset into input that has no meaningful lines.
    Offset(u64),
    /// A path into a value, such as `root.items[2].name`.
    Path(String),
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Location::Text { line, column } => write!(f, "line {line}, column {column}"),
            Location::Offset(offset) => write!(f, "offset {offset}"),
            Location::Path(path) => write!(f, "at {path}"),
        }
    }
}

/// A read or write failure: a message and, where known, a location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError {
    pub message: String,
    pub location: Option<Location>,
    /// The path into the data being read or written where the error
    /// happened, relative to its root: `.items[2].name`, or empty for the
    /// root itself (see [`key_segment`] and [`index_segment`]). Readers set
    /// it beside a line and column, writers instead of one.
    pub data_path: Option<Box<str>>,
}

impl FormatError {
    pub fn new(message: impl Into<String>) -> FormatError {
        FormatError {
            message: message.into(),
            location: None,
            data_path: None,
        }
    }

    /// An error at a line and column of the input.
    pub fn at(message: impl Into<String>, line: u64, column: u64) -> FormatError {
        FormatError {
            message: message.into(),
            location: Some(Location::Text { line, column }),
            data_path: None,
        }
    }

    /// An error at a path into the value being written.
    pub fn at_path(message: impl Into<String>, path: impl Into<String>) -> FormatError {
        let path = path.into();
        // The top-level value has the empty path, which says nothing.
        if path.is_empty() {
            return FormatError::new(message);
        }
        FormatError {
            message: message.into(),
            data_path: Some(path.clone().into_boxed_str()),
            location: Some(Location::Path(path)),
        }
    }

    pub fn with_location(mut self, location: Location) -> FormatError {
        self.location = Some(location);
        self
    }

    /// Sets the data path, unless a deeper part of the reader or writer
    /// already set one.
    pub fn with_data_path(mut self, path: impl FnOnce() -> String) -> FormatError {
        if self.data_path.is_none() {
            self.data_path = Some(path().into_boxed_str());
        }
        self
    }

    /// Puts the data path under `segment`: a writer that failed inside
    /// the item or entry `segment` names. Without a path yet, the error is
    /// at the segment itself.
    pub fn under(mut self, segment: impl FnOnce() -> String) -> FormatError {
        let mut path = segment();
        if let Some(inner) = self.data_path.take() {
            path.push_str(&inner);
        }
        self.data_path = Some(path.into_boxed_str());
        self
    }

    pub(crate) fn io(error: &std::io::Error) -> FormatError {
        // A decoder inside a reader reports bad input as a `FormatError`.
        if let Some(inner) = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<FormatError>())
        {
            return inner.clone();
        }
        FormatError::new(format!("I/O error: {error}"))
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(location) = &self.location {
            write!(f, " ({location})")?;
        }
        Ok(())
    }
}

impl std::error::Error for FormatError {}

/// The data path segment of an object key: `.name`, or `."two words"` for
/// a key that is not an identifier.
pub fn key_segment(name: &str) -> String {
    let identifier = name
        .chars()
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-');
    if identifier {
        format!(".{name}")
    } else {
        let mut quoted = String::with_capacity(name.len() + 3);
        quoted.push_str(".\"");
        for ch in name.chars() {
            if matches!(ch, '"' | '\\') {
                quoted.push('\\');
            }
            quoted.push(ch);
        }
        quoted.push('"');
        quoted
    }
}

/// The data path segment of an array index: `[2]`.
pub fn index_segment(index: usize) -> String {
    format!("[{index}]")
}

pub type Result<T, E = FormatError> = std::result::Result<T, E>;

/// The message for a failure to read the input `name` of type `mime`:
/// ``cannot read the input `payload` as JSON: unexpected character `}`,
/// expected a value (line 3, column 1)``.
pub fn input_error_message(mime: &str, name: &str, error: &FormatError) -> String {
    format!(
        "cannot read the input `{name}` as {}: {error}",
        format_name(mime)
    )
}

/// How messages name the format of a MIME type: `JSON`, `CSV`, or the MIME
/// type itself for formats without a short name.
pub fn format_name(mime: &str) -> String {
    let essence = mime.split(';').next().unwrap_or(mime).trim();
    let subtype = essence.rsplit('/').next().unwrap_or(essence);
    let name = match subtype {
        "json" => "JSON",
        "xml" => "XML",
        "csv" => "CSV",
        "yaml" | "x-yaml" => "YAML",
        "x-ndjson" | "ndjson" | "jsonl" | "x-jsonlines" => "NDJSON",
        "plain" => "text",
        "x-www-form-urlencoded" => "URL-encoded form data",
        "x-java-properties" => "properties",
        "form-data" => "multipart form data",
        "lina" => "Lina",
        "octet-stream" | "x-binary" => "binary data",
        "avro" | "x-avro-binary" => "Avro",
        "binary" if essence.starts_with("avro/") => "Avro",
        "x-protobuf" | "protobuf" | "vnd.google.protobuf" => "Protocol Buffers",
        "vnd.openxmlformats-officedocument.spreadsheetml.sheet" | "xlsx" => "Excel",
        "flatfile" | "x-flatfile" | "fixedwidth" | "x-fixedwidth" => "flat file",
        _ if subtype.ends_with("+json") => "JSON",
        _ if subtype.ends_with("+xml") => "XML",
        _ => return format!("`{essence}`"),
    };
    name.to_owned()
}

/// A character as messages show it: `` `x` ``, `a space`, `a backtick`,
/// or `U+000A` for a control or other invisible character.
pub(crate) fn describe_char(ch: char) -> String {
    match ch {
        ' ' => "a space".to_owned(),
        '`' => "a backtick".to_owned(),
        _ if ch.is_control() || ch.is_whitespace() || is_invisible(ch) => {
            format!("U+{:04X}", u32::from(ch))
        }
        _ => format!("`{ch}`"),
    }
}

fn is_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
    )
}

/// `unexpected character `x``, `unexpected space` or `unexpected end of
/// the input` for what a reader found where it expected something else.
pub(crate) fn unexpected(found: Option<char>) -> String {
    match found {
        None => "unexpected end of the input".to_owned(),
        Some(' ') => "unexpected space".to_owned(),
        Some(ch) => format!("unexpected character {}", describe_char(ch)),
    }
}

/// As [`unexpected`], for a reader that looks at bytes: a byte that
/// starts a multi-byte UTF-8 character is `a non-ASCII character`.
pub(crate) fn unexpected_byte(found: Option<u8>) -> String {
    match found {
        Some(byte) if !byte.is_ascii() => "unexpected non-ASCII character".to_owned(),
        other => unexpected(other.map(char::from)),
    }
}

/// A type name with its indefinite article: `an Array`, `a String`.
pub(crate) fn a(type_name: &str) -> String {
    let vowel = type_name
        .chars()
        .next()
        .is_some_and(|first| matches!(first, 'A' | 'E' | 'I' | 'O' | 'a' | 'e' | 'i' | 'o'));
    if vowel {
        format!("an {type_name}")
    } else {
        format!("a {type_name}")
    }
}

/// `count` with `noun`, plural when it is not 1: `1 node`, `3 nodes`.
pub(crate) fn counted(count: i128, noun: &str) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The message for a number literal beyond the bounds of Lina's numbers
/// (more than 100,000 digits, or an exponent too large: dynamic.md
/// 4.6.3), naming at most
/// the first 40 characters of the text.
pub(crate) fn number_out_of_range(text: &str) -> String {
    let shown = match text.char_indices().nth(40) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    };
    // Hexadecimal and octal text (YAML's `0x`, `0o`) has no exponent.
    let radix = text.starts_with("0x") || text.starts_with("0o");
    if radix || lina_value::Number::literal_digits(text) > lina_value::MAX_DIGITS {
        format!(
            "the number `{shown}` has more than {} digits, the most a Lina number has",
            lina_value::MAX_DIGITS
        )
    } else {
        format!("the number `{shown}` is out of range: its exponent is too large")
    }
}
