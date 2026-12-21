//! Source locations and rendered diagnostics.

use crate::Error;

/// A 1-based line and column (in characters) within a source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

impl Location {
    pub fn of(source: &str, offset: usize) -> Location {
        let offset = source.floor_char_boundary(offset);
        Self::START.advance(&source[..offset], true)
    }

    const START: Self = Self { line: 1, column: 1 };

    fn advance(self, text: &str, first: bool) -> Self {
        let (column, last) = match text.rsplit_once('\n') {
            Some((_, last)) => (1, last),
            None if first => (self.column, text.strip_prefix('\u{feff}').unwrap_or(text)),
            None => (self.column, text),
        };
        Self {
            line: self.line + text.matches('\n').count(),
            column: column + last.chars().count(),
        }
    }
}

/// A batch of diagnostics can be in any order, even on a single long
/// line. Save the location every 256 bytes as the first lookups need it.
pub(crate) struct Locations<'a> {
    text: &'a str,
    blocks: Vec<Location>,
}

impl<'a> Locations<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            blocks: Vec::new(),
        }
    }

    pub(crate) fn at(&mut self, offset: usize) -> Location {
        const BLOCK: usize = 256;
        let offset = self.text.floor_char_boundary(offset);
        let block = offset / BLOCK;
        let boundary = |i: usize| self.text.floor_char_boundary(i * BLOCK);
        while self.blocks.len() < block {
            let i = self.blocks.len();
            let from = self.blocks.last().copied().unwrap_or(Location::START);
            self.blocks
                .push(from.advance(&self.text[boundary(i)..boundary(i + 1)], i == 0));
        }
        let from = block
            .checked_sub(1)
            .and_then(|i| self.blocks.get(i))
            .copied()
            .unwrap_or(Location::START);
        from.advance(&self.text[boundary(block)..offset], block == 0)
    }
}

/// Renders an error with its location and a source excerpt, in the style
/// of `rustc`: `error[CODE]: message`, `--> module:line:column`, the line
/// and a caret.
pub fn render(error: &Error, source: Option<&str>) -> String {
    let mut out = format!("error[{}]: {}\n", error.code, error.message);
    if let Some(location) = error.location {
        out.push_str(&format!(
            " --> {}:{}:{}\n",
            error.module, location.line, location.column
        ));
        let source = error.module_text.as_deref().or(source);
        if let Some(text) = source.and_then(|source| source.lines().nth(location.line - 1)) {
            let text = if location.line == 1 {
                text.strip_prefix('\u{feff}').unwrap_or(text)
            } else {
                text
            };
            // Control characters as their pictures (`␌`), so that they
            // neither act on the terminal nor hide.
            let shown: String = text
                .chars()
                .take(200)
                .map(|ch| match ch {
                    '\t' => ch,
                    '\u{7f}' => '\u{2421}',
                    _ if (ch as u32) < 0x20 => char::from_u32(0x2400 + ch as u32).unwrap_or('?'),
                    _ => ch,
                })
                .collect();
            let gutter = location.line.to_string();
            let pad = " ".repeat(gutter.len());
            out.push_str(&format!("{pad} |\n{gutter} | {shown}\n{pad} | "));
            let width = error
                .span
                .map(|span| (span.end.saturating_sub(span.start)) as usize)
                .unwrap_or(1)
                .clamp(
                    1,
                    shown
                        .chars()
                        .count()
                        .saturating_sub(location.column - 1)
                        .max(1),
                );
            out.push_str(&" ".repeat(location.column - 1));
            out.push_str(&"^".repeat(width));
            out.push('\n');
        }
    } else if !error.module.is_empty() {
        out.push_str(&format!(" --> {}\n", error.module));
    }
    if let Some(help) = &error.help {
        out.push_str(&format!("  = help: {help}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_locations_follow_scalar_columns_and_ignore_only_the_initial_bom() {
        let text = format!(
            "\u{feff}{}🦦\r\n{}",
            "x".repeat(252),
            "é𝄞\u{feff}\n\rλ".repeat(160)
        );
        let mut positions = Locations::new(&text);
        for offset in (0..=text.len() + 4)
            .step_by(17)
            .chain((0..=text.len()).rev())
        {
            let end = text.floor_char_boundary(offset);
            let before = text[..end].strip_prefix('\u{feff}').unwrap_or(&text[..end]);
            let expected = Location {
                line: before.matches('\n').count() + 1,
                column: before.rsplit('\n').next().unwrap().chars().count() + 1,
            };
            assert_eq!(positions.at(offset), expected, "offset {offset}");
            assert_eq!(Location::of(&text, offset), expected);
        }
    }

    #[test]
    fn locates_offsets() {
        let source = "a\nbé\ncd";
        assert_eq!(Location::of(source, 0), Location { line: 1, column: 1 });
        assert_eq!(Location::of(source, 2), Location { line: 2, column: 1 });
        assert_eq!(Location::of(source, 5), Location { line: 2, column: 3 });
        assert_eq!(Location::of(source, 7), Location { line: 3, column: 2 });
    }
}
