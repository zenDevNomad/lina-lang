//! Conversions between byte offsets and LSP positions, and incremental edits.
//!
//! LSP positions count UTF-16 code units within a line (the default
//! `positionEncoding`), while the parsers report byte offsets into UTF-8
//! text. A character outside the Basic Multilingual Plane, such as an emoji,
//! is one `char`, four bytes and two UTF-16 units.

use std::cell::Cell;

use lina_diagnostics::Span;
use tower_lsp::lsp_types::{Position, Range, TextDocumentContentChangeEvent};

/// Line starts of a text, for repeated conversions on one document.
pub(crate) struct LineIndex<'a> {
    text: &'a str,
    starts: Vec<usize>,
    /// Successive spans (notably semantic tokens) usually move forward.
    /// Do not recount the prefix of a long line for every endpoint.
    last: Cell<(usize, usize)>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(text: &'a str) -> LineIndex<'a> {
        let mut starts = vec![0];
        starts.extend(
            text.bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(index, _)| index + 1),
        );
        LineIndex {
            text,
            starts,
            last: Cell::new((0, 0)),
        }
    }

    /// The position of a byte offset. Offsets past the end clamp to the end;
    /// an offset inside a character counts as the start of that character.
    pub(crate) fn position(&self, offset: usize) -> Position {
        let offset = floor_char_boundary(self.text, offset.min(self.text.len()));
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let start = self.starts[line];
        let (previous, column) = self.last.get();
        let (from, units) = if (start..=offset).contains(&previous) {
            (previous, column)
        } else {
            (start, 0)
        };
        let character = units
            + self.text[from..offset]
                .chars()
                .map(char::len_utf16)
                .sum::<usize>();
        self.last.set((offset, character));
        Position::new(to_u32(line), to_u32(character))
    }

    pub(crate) fn range(&self, span: Span) -> Range {
        Range::new(self.position(span.start), self.position(span.end))
    }

    pub(crate) fn line(&self, offset: usize) -> u32 {
        to_u32(self.starts.partition_point(|start| *start <= offset) - 1)
    }

    /// The byte offset of a position. A character past the end of its line
    /// means the end of the line, as the protocol specifies; a position inside
    /// a surrogate pair means the start of that character. `None` when the
    /// line does not exist.
    pub(crate) fn offset(&self, position: Position) -> Option<usize> {
        let line = position.line as usize;
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line + 1)
            .map_or(self.text.len(), |next| next - 1);
        let text = &self.text[start..end];
        let text = text.strip_suffix('\r').unwrap_or(text);
        let mut units = 0usize;
        for (index, ch) in text.char_indices() {
            let next = units + ch.len_utf16();
            if next > position.character as usize {
                return Some(start + index);
            }
            units = next;
        }
        Some(start + text.len())
    }
}

pub(crate) fn offset_to_position(text: &str, offset: usize) -> Position {
    LineIndex::new(text).position(offset)
}

pub(crate) fn position_to_offset(text: &str, position: Position) -> Option<usize> {
    LineIndex::new(text).offset(position)
}

/// Apply each range to the version produced by the preceding event.
/// Commit the whole batch only after every range has been checked.
pub(crate) fn apply_changes(
    text: &mut String,
    changes: Vec<TextDocumentContentChangeEvent>,
) -> bool {
    let mut next = std::borrow::Cow::Borrowed(text.as_str());
    for change in changes {
        match change.range {
            None => next = std::borrow::Cow::Owned(change.text),
            Some(range) => {
                let index = LineIndex::new(&next);
                let (Some(start), Some(end)) = (index.offset(range.start), index.offset(range.end))
                else {
                    return false;
                };
                if start > end {
                    return false;
                }
                next.to_mut().replace_range(start..end, &change.text);
            }
        }
    }
    if let std::borrow::Cow::Owned(next) = next {
        *text = next;
    }
    true
}

fn floor_char_boundary(text: &str, mut offset: usize) -> usize {
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower_lsp::lsp_types::Range;

    #[test]
    fn repeated_positions_can_jump_back_over_crlf_and_surrogate_pairs() {
        let source = "a😀z\r\nα🧡\nb";
        let index = LineIndex::new(source);
        for offset in (0..=source.len() + 1).chain((0..=source.len()).rev()) {
            let prefix = &source[..source.floor_char_boundary(offset.min(source.len()))];
            let line = prefix.matches('\n').count();
            let column = prefix.rsplit('\n').next().unwrap().encode_utf16().count();
            assert_eq!(
                index.position(offset),
                Position::new(line as u32, column as u32)
            );
            assert_eq!(index.line(offset), line as u32);
        }
    }

    #[test]
    fn counts_utf16_units() {
        let text = "a😀b\né\n";
        let index = LineIndex::new(text);
        // `b` is after one unit for `a` and two for the emoji.
        assert_eq!(index.position(5), Position::new(0, 3));
        assert_eq!(index.offset(Position::new(0, 3)), Some(5));
        // Inside the surrogate pair snaps to the emoji's start.
        assert_eq!(index.offset(Position::new(0, 2)), Some(1));
        assert_eq!(index.position(3), Position::new(0, 1));
        assert_eq!(
            index.position(text.find('é').unwrap() + 2),
            Position::new(1, 1)
        );
        // Past the end of a line is the end of the line.
        assert_eq!(index.offset(Position::new(1, 40)), Some(text.len() - 1));
        assert_eq!(index.offset(Position::new(2, 0)), Some(text.len()));
        assert_eq!(index.offset(Position::new(3, 0)), None);
    }

    #[test]
    fn ignores_carriage_returns_at_line_ends() {
        let text = "ab\r\ncd";
        let index = LineIndex::new(text);
        assert_eq!(index.offset(Position::new(0, 9)), Some(2));
        assert_eq!(index.position(4), Position::new(1, 0));
    }

    #[test]
    fn failed_batch_keeps_the_original_document() {
        let mut text = "original".to_owned();
        let edit = |line| TextDocumentContentChangeEvent {
            range: Some(Range::new(Position::new(line, 0), Position::new(line, 1))),
            range_length: None,
            text: "new".to_owned(),
        };
        let replacement = TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text: "one".to_owned(),
        };
        assert!(!apply_changes(&mut text, vec![edit(0), edit(3)]));
        assert_eq!(text, "original");
        assert!(!apply_changes(&mut text, vec![replacement, edit(5)]));
        assert_eq!(text, "original");
    }

    #[test]
    fn applies_incremental_changes() {
        let mut text = "%lina 0.1\n---\n\"😀\" ++ x".to_owned();
        let changed = apply_changes(
            &mut text,
            vec![
                TextDocumentContentChangeEvent {
                    range: Some(Range::new(Position::new(2, 8), Position::new(2, 9))),
                    range_length: None,
                    text: "yz".to_owned(),
                },
                TextDocumentContentChangeEvent {
                    range: Some(Range::new(Position::new(0, 0), Position::new(0, 0))),
                    range_length: None,
                    text: "// a\n".to_owned(),
                },
            ],
        );
        assert!(changed);
        assert_eq!(text, "// a\n%lina 0.1\n---\n\"😀\" ++ yz");
    }
}
