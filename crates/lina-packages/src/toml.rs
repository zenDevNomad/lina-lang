//! The subset of TOML that `lina.toml` and `lina.lock` use.
//!
//! Supported: comments, `[table]` and dotted `[a.b]` headers, bare and
//! quoted keys, basic (`"…"`) and literal (`'…'`) strings, booleans,
//! integers, single-line arrays and inline tables. Anything else (dotted
//! keys, multi-line strings, dates, floats, arrays of tables) is reported
//! as an error with its line, never guessed at.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A TOML value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    String(String),
    Integer(i64),
    Boolean(bool),
    Array(Vec<Value>),
    Table(Table),
}

/// A table: keys in sorted order, each with the line it was defined on.
pub type Table = BTreeMap<String, (usize, Value)>;

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::String(_) => "a string",
            Value::Integer(_) => "an integer",
            Value::Boolean(_) => "a boolean",
            Value::Array(_) => "an array",
            Value::Table(_) => "a table",
        }
    }
}

/// A syntax error, with its 1-based line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub message: String,
}

/// Parses a document into its root table.
pub fn parse(text: &str) -> Result<Table, SyntaxError> {
    let mut root = Table::new();
    let mut current: Vec<String> = Vec::new();
    // Tables opened by a header, so that a second `[a]` is an error.
    let mut headers: Vec<Vec<String>> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let error = |message: String| SyntaxError { line, message };
        let mut cursor = Cursor {
            chars: raw.char_indices().peekable(),
            line,
        };
        cursor.skip_space();
        match cursor.peek() {
            None | Some('#') => continue,
            Some('[') => {
                cursor.next();
                if cursor.peek() == Some('[') {
                    return Err(error("arrays of tables (`[[…]]`) are not supported".into()));
                }
                let mut path = Vec::new();
                loop {
                    cursor.skip_space();
                    path.push(cursor.key().map_err(error)?);
                    cursor.skip_space();
                    match cursor.next() {
                        Some('.') => continue,
                        Some(']') => break,
                        _ => return Err(error("expected `.` or `]` in a table header".into())),
                    }
                }
                cursor.end().map_err(error)?;
                if headers.contains(&path) {
                    return Err(error(format!(
                        "the table `{}` is defined twice",
                        path.join(".")
                    )));
                }
                table_at(&mut root, &path, line).map_err(error)?;
                headers.push(path.clone());
                current = path;
            }
            Some(_) => {
                let key = cursor.key().map_err(error)?;
                cursor.skip_space();
                match cursor.next() {
                    Some('=') => {}
                    Some('.') => return Err(error("dotted keys are not supported".into())),
                    _ => return Err(error(format!("expected `=` after the key `{key}`"))),
                }
                cursor.skip_space();
                let value = cursor.value().map_err(error)?;
                cursor.end().map_err(error)?;
                let table = table_at(&mut root, &current, line).map_err(error)?;
                if table.contains_key(&key) {
                    return Err(error(format!("the key `{key}` is defined twice")));
                }
                table.insert(key, (line, value));
            }
        }
    }
    Ok(root)
}

fn table_at<'a>(
    root: &'a mut Table,
    path: &[String],
    line: usize,
) -> Result<&'a mut Table, String> {
    let mut table = root;
    for segment in path {
        let entry = table
            .entry(segment.clone())
            .or_insert_with(|| (line, Value::Table(Table::new())));
        table = match &mut entry.1 {
            Value::Table(inner) => inner,
            other => {
                return Err(format!("`{segment}` is {}, not a table", other.type_name()));
            }
        };
    }
    Ok(table)
}

struct Cursor<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    line: usize,
}

impl Cursor<'_> {
    fn peek(&mut self) -> Option<char> {
        self.chars.peek().map(|(_, c)| *c)
    }

    fn next(&mut self) -> Option<char> {
        self.chars.next().map(|(_, c)| c)
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.next();
        }
    }

    /// Only spaces and a comment may follow.
    fn end(&mut self) -> Result<(), String> {
        self.skip_space();
        match self.peek() {
            None | Some('#') => Ok(()),
            Some(other) => Err(format!("unexpected `{other}`")),
        }
    }

    fn key(&mut self) -> Result<String, String> {
        match self.peek() {
            Some('"') => {
                self.next();
                self.basic_string()
            }
            Some('\'') => {
                self.next();
                self.literal_string()
            }
            _ => {
                let mut key = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        key.push(c);
                        self.next();
                    } else {
                        break;
                    }
                }
                if key.is_empty() {
                    Err("expected a key".into())
                } else {
                    Ok(key)
                }
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some('"') => {
                self.next();
                if self.peek() == Some('"') {
                    self.next();
                    if self.peek() == Some('"') {
                        return Err("multi-line strings are not supported".into());
                    }
                    return Ok(Value::String(String::new()));
                }
                self.basic_string().map(Value::String)
            }
            Some('\'') => {
                self.next();
                self.literal_string().map(Value::String)
            }
            Some('[') => {
                self.next();
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.peek() == Some(']') {
                        self.next();
                        break;
                    }
                    items.push(self.value()?);
                    self.skip_space();
                    match self.next() {
                        Some(',') => continue,
                        Some(']') => break,
                        _ => return Err("expected `,` or `]` in an array".into()),
                    }
                }
                Ok(Value::Array(items))
            }
            Some('{') => {
                self.next();
                let mut table = Table::new();
                self.skip_space();
                if self.peek() == Some('}') {
                    self.next();
                    return Ok(Value::Table(table));
                }
                loop {
                    self.skip_space();
                    let key = self.key()?;
                    self.skip_space();
                    match self.next() {
                        Some('=') => {}
                        Some('.') => return Err("dotted keys are not supported".into()),
                        _ => return Err(format!("expected `=` after the key `{key}`")),
                    }
                    self.skip_space();
                    let value = self.value()?;
                    if table.contains_key(&key) {
                        return Err(format!("the key `{key}` is defined twice"));
                    }
                    table.insert(key, (self.line, value));
                    self.skip_space();
                    match self.next() {
                        Some(',') => continue,
                        Some('}') => break,
                        _ => return Err("expected `,` or `}` in an inline table".into()),
                    }
                }
                Ok(Value::Table(table))
            }
            Some(_) => {
                let mut word = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | ':') {
                        word.push(c);
                        self.next();
                    } else {
                        break;
                    }
                }
                match word.as_str() {
                    "true" => Ok(Value::Boolean(true)),
                    "false" => Ok(Value::Boolean(false)),
                    "" => Err("expected a value".into()),
                    _ => word
                        .replace('_', "")
                        .parse()
                        .map(Value::Integer)
                        .map_err(|_| format!("unsupported value `{word}`; quote strings")),
                }
            }
            None => Err("expected a value".into()),
        }
    }

    fn basic_string(&mut self) -> Result<String, String> {
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("unterminated string".into()),
                Some('"') => return Ok(out),
                Some('\\') => match self.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('b') => out.push('\u{8}'),
                    Some('f') => out.push('\u{c}'),
                    Some(kind @ ('u' | 'U')) => {
                        let len = if kind == 'u' { 4 } else { 8 };
                        let digits: String = (0..len).filter_map(|_| self.next()).collect();
                        let c = u32::from_str_radix(&digits, 16)
                            .ok()
                            .filter(|_| digits.len() == len)
                            .and_then(char::from_u32)
                            .ok_or_else(|| format!("invalid escape `\\{kind}{digits}`"))?;
                        out.push(c);
                    }
                    Some(other) => return Err(format!("invalid escape `\\{other}`")),
                    None => return Err("unterminated string".into()),
                },
                Some(c) if c.is_control() && c != '\t' => {
                    return Err("control characters must be escaped in strings".into());
                }
                Some(c) => out.push(c),
            }
        }
    }

    fn literal_string(&mut self) -> Result<String, String> {
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("unterminated string".into()),
                Some('\'') => return Ok(out),
                Some(c) => out.push(c),
            }
        }
    }
}

/// A basic string literal for `text`.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A key, quoted unless it is bare.
pub fn key(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        text.to_owned()
    } else {
        quote(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(table: &Table, key: &str) -> String {
        match &table[key].1 {
            Value::String(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_tables_and_values() {
        let root = parse(
            "# comment\n[package]\nname = \"a\" # trailing\nversion = '1.0'\n\n\
             [dependencies]\nx = { path = \"../x\", n = 3, on = true }\n\
             [dependencies.y]\ngit = \"u\"\nlist = [\"a\", 'b']\n",
        )
        .unwrap();
        let Value::Table(package) = &root["package"].1 else {
            panic!()
        };
        assert_eq!(string(package, "name"), "a");
        assert_eq!(string(package, "version"), "1.0");
        let Value::Table(deps) = &root["dependencies"].1 else {
            panic!()
        };
        let Value::Table(x) = &deps["x"].1 else {
            panic!()
        };
        assert_eq!(x["n"].1, Value::Integer(3));
        assert_eq!(x["on"].1, Value::Boolean(true));
        let Value::Table(y) = &deps["y"].1 else {
            panic!()
        };
        assert_eq!(y["git"].0, 9);
        assert_eq!(
            y["list"].1,
            Value::Array(vec![Value::String("a".into()), Value::String("b".into())])
        );
    }

    #[test]
    fn reports_errors_with_lines() {
        let cases = [
            ("a = \"x", 1, "unterminated"),
            ("\n\na.b = 1", 3, "dotted keys"),
            ("[a]\n[a]", 2, "defined twice"),
            ("a = 1\na = 2", 2, "defined twice"),
            ("a = 1.5", 1, "unsupported value"),
            ("[[a]]", 1, "arrays of tables"),
            ("a = 1 b", 1, "unexpected"),
            ("a = 1\n[a]", 2, "not a table"),
            ("a = \"\"\"x\"\"\"", 1, "multi-line"),
        ];
        for (text, line, message) in cases {
            let error = parse(text).unwrap_err();
            assert_eq!(error.line, line, "{text}");
            assert!(error.message.contains(message), "{text}: {}", error.message);
        }
    }

    #[test]
    fn quotes_round_trip() {
        let text = "a \"b\" \\ c\n\u{1}";
        let root = parse(&format!("k = {}", quote(text))).unwrap();
        assert_eq!(string(&root, "k"), text);
        assert_eq!(key("a-b_1"), "a-b_1");
        assert_eq!(key("a.b"), "\"a.b\"");
    }
}
