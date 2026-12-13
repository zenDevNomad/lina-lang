//! Source text of a compiled module, to turn spans into location
//! values: `location(x)`, `locationString(x)`, the `location` and
//! `stack` of a failed `try`, and the errors of `eval`.
//!
//! Positions count characters: `index` from 0, `line` and `column` from 1.
//! A location string shows the line with its number and carets under the
//! span: `"\n5| try(() -> 10 / 0)\n             ^^^^^^"`.

// Allowed: line and column arithmetic over offsets into the script's own
// text.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;

use lina_tree::Span;
use lina_value::{ObjectBuilder, Value};

/// A module's text and the identifier reported for it (`main`,
/// `script`, `lina::Runtime`, `anonymous`).
#[derive(Debug)]
pub struct SourceText {
    text: Arc<str>,
    identifier: String,
    /// Byte offsets where lines start.
    line_starts: Vec<usize>,
}

/// A position in a source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// Characters before the position.
    pub index: usize,
    pub line: usize,
    pub column: usize,
}

impl SourceText {
    pub fn new(text: impl Into<Arc<str>>, identifier: impl Into<String>) -> SourceText {
        let text = text.into();
        let mut line_starts = vec![0];
        line_starts.extend(
            text.bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(offset, _)| offset + 1),
        );
        SourceText {
            text,
            identifier: identifier.into(),
            line_starts,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    fn floor(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    /// The 0-based line holding the byte offset.
    fn line_of(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(line) => line,
            Err(next) => next.saturating_sub(1),
        }
    }

    /// The text of a 0-based line, without its line break.
    fn line_text(&self, line: usize) -> &str {
        let start = self
            .line_starts
            .get(line)
            .copied()
            .unwrap_or(self.text.len());
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(self.text.len(), |next| next - 1);
        self.text
            .get(start..end.max(start))
            .unwrap_or_default()
            .trim_end_matches('\r')
    }

    pub fn position(&self, offset: usize) -> Position {
        let offset = self.floor(offset);
        let line = self.line_of(offset);
        let line_start = self.line_starts.get(line).copied().unwrap_or(0);
        let column = self
            .text
            .get(line_start..offset)
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        let index = self.text.get(..offset).unwrap_or_default().chars().count();
        Position {
            index,
            line: line + 1,
            column,
        }
    }

    /// The lines a span covers, as shown in a location's
    /// `text`: the line trimmed, or for several lines the first trimmed,
    /// `...` and the last.
    pub fn snippet(&self, span: Span) -> String {
        let (first, last) = self.lines(span);
        if first == last {
            return self.line_text(first).trim().to_owned();
        }
        format!(
            "{}\n...\n{}",
            self.line_text(first).trim(),
            self.line_text(last)
        )
    }

    fn lines(&self, span: Span) -> (usize, usize) {
        let start = self.floor(span.start as usize);
        let end = self.floor((span.end as usize).max(span.start as usize));
        let first = self.line_of(start);
        // A span ending right after a line break ends on the line before.
        let last = self
            .line_of(end.saturating_sub(usize::from(end > start)))
            .max(first);
        (first, last)
    }

    /// The source line with its number and carets under the span.
    pub fn location_string(&self, span: Span) -> String {
        let (first, last) = self.lines(span);
        let number = first + 1;
        let line = self.line_text(first);
        if first != last {
            return format!("\n{number}| {line}\n...\n{}\n", self.line_text(last));
        }
        let start = self.position(span.start as usize);
        let end = self.position(span.end as usize);
        let width = end.index.saturating_sub(start.index).max(1);
        let indent = format!("{number}| ").chars().count() + start.column - 1;
        format!(
            "\n{number}| {line}\n{}{}",
            " ".repeat(indent),
            "^".repeat(width)
        )
    }

    /// The location value for a span: `{start, end, locationString,
    /// text, sourceIdentifier}`.
    pub fn location_value(&self, span: Span) -> Value {
        let mut object = ObjectBuilder::new();
        object.push("start", position_value(self.position(span.start as usize)));
        object.push("end", position_value(self.position(span.end as usize)));
        object.push("locationString", Value::string(self.location_string(span)));
        object.push("text", Value::string(self.snippet(span)));
        object.push("sourceIdentifier", Value::string(self.identifier.as_str()));
        Value::object(object.build())
    }
}

fn position_value(position: Position) -> Value {
    let mut object = ObjectBuilder::new();
    object.push("index", Value::from(position.index));
    object.push("line", Value::from(position.line));
    object.push("column", Value::from(position.column));
    Value::object(object.build())
}

/// The location value of something without a source position.
pub fn unknown_location(identifier: &str) -> Value {
    let zero = position_value(Position {
        index: 0,
        line: 0,
        column: 0,
    });
    let mut object = ObjectBuilder::new();
    object.push("start", zero.clone());
    object.push("end", zero);
    object.push("locationString", Value::string("unknown location"));
    object.push("text", Value::string(""));
    object.push("sourceIdentifier", Value::string(identifier));
    Value::object(object.build())
}

/// The identifier locations report for a script or module file name: the
/// path without its `.lina` extension and with `::` between directories
/// (`lib/Fees.lina` is `lib::Fees`).
pub fn identifier_for(name: &str) -> String {
    let name = name.trim_start_matches('/');
    let stem = name.strip_suffix(".lina").unwrap_or(name);
    stem.split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("::")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_name_line_and_column() {
        let source = SourceText::new("%lina 0.1\n---\ntry(() -> 10 / 0)\n", "script");
        let start = "%lina 0.1\n---\ntry(() -> ".len() as u32;
        let span = Span {
            start,
            end: start + 6,
        };
        assert_eq!(
            source.location_string(span),
            "\n3| try(() -> 10 / 0)\n             ^^^^^^"
        );
        assert_eq!(source.snippet(span), "try(() -> 10 / 0)");
        assert_eq!(
            source.position(span.start as usize),
            Position {
                index: 24,
                line: 3,
                column: 11
            }
        );
        assert_eq!(identifier_for("/lib/Fees.lina"), "lib::Fees");
        assert_eq!(identifier_for("script.lina"), "script");
    }
}
