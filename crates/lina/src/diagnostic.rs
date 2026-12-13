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
        let offset = offset.min(source.len());
        let offset = (0..=offset)
            .rev()
            .find(|index| source.is_char_boundary(*index))
            .unwrap_or(0);
        let before = &source[..offset];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |index| index + 1);
        // A byte order mark at the start of the file is no column.
        let text = &source[line_start..offset];
        let text = if line_start == 0 {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        } else {
            text
        };
        let column = text.chars().count() + 1;
        Location { line, column }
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
    fn locates_offsets() {
        let source = "a\nbé\ncd";
        assert_eq!(Location::of(source, 0), Location { line: 1, column: 1 });
        assert_eq!(Location::of(source, 2), Location { line: 2, column: 1 });
        assert_eq!(Location::of(source, 5), Location { line: 2, column: 3 });
        assert_eq!(Location::of(source, 7), Location { line: 3, column: 2 });
    }
}
