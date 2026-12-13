//! Diagnostics infrastructure for Lina.

use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub fn join(self, other: Span) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// The help text for a word that Lina does not use as a keyword but that
/// readers often try there: `fun`, `unless`, `using`, `not`, `and`, `or`,
/// `mod`, `case`, and `match` written after its value. Each hint names the
/// Lina way to write the same thing.
pub fn keyword_spelling_help(word: &str) -> Option<&'static str> {
    Some(match word {
        "fun" => "Lina declares functions with `var f = (x) -> …`",
        "unless" => "Lina has no `unless`; write `if (!condition) value else other`",
        "using" => "Lina declares local names in a block: `do { var x = … --- body }`",
        "not" => "Lina negates with `!value`",
        "and" => "Lina writes logical and as `a && b`",
        "or" => "Lina writes logical or as `a || b`",
        "mod" => "Lina writes the remainder as `a % b`",
        "case" => {
            "Lina match arms have no `case`; write the pattern alone: `match (x) { 1 -> \"one\", _ -> \"other\" }`"
        }
        "update-case" => {
            "Lina update entries have no `case`; write the path alone: `x update { .a -> 9 }`"
        }
        "match" => "Lina puts the value first: `match (value) { pattern -> … }`",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub span: Span,
    pub message: Option<String>,
    pub primary: bool,
}

impl Label {
    pub fn primary(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: Some(message.into()),
            primary: true,
        }
    }

    pub const fn primary_span(span: Span) -> Self {
        Self {
            span,
            message: None,
            primary: true,
        }
    }

    pub fn secondary(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: Some(message.into()),
            primary: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub severity: Severity,
    pub code: Option<String>,
    pub help: Option<String>,
    pub notes: Vec<String>,
    pub labels: Vec<Label>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            severity: Severity::Error,
            code: None,
            help: None,
            notes: Vec::new(),
            labels: vec![Label::primary_span(span)],
        }
    }

    pub fn warning(message: impl Into<String>, span: Span) -> Self {
        Self::new(message, span).with_severity(Severity::Warning)
    }

    pub fn note(message: impl Into<String>, span: Span) -> Self {
        Self::new(message, span).with_severity(Severity::Note)
    }

    pub fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    pub fn with_label(mut self, label: Label) -> Self {
        if label.primary {
            self.span = label.span;
        }
        self.labels.push(label);
        self
    }

    pub fn with_primary_label(mut self, message: impl Into<String>) -> Self {
        if let Some(label) = self.labels.iter_mut().find(|label| label.primary) {
            label.message = Some(message.into());
        } else {
            self.labels.push(Label::primary(self.span, message));
        }
        self
    }

    pub fn primary_label(&self) -> Option<&Label> {
        self.labels
            .iter()
            .find(|label| label.primary)
            .or_else(|| self.labels.first())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions<'a> {
    pub path: Option<&'a str>,
    pub include_path: bool,
    pub include_location: bool,
    pub include_snippet: bool,
    pub include_footer: bool,
}

impl<'a> Default for RenderOptions<'a> {
    fn default() -> Self {
        Self {
            path: None,
            include_path: true,
            include_location: true,
            include_snippet: true,
            include_footer: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedLocation {
    pub path: Option<String>,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub offset: usize,
    pub end_offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedDiagnostic {
    pub header: String,
    pub location: Option<RenderedLocation>,
    pub snippet: Option<String>,
    pub footer: Vec<String>,
}

pub fn render(diagnostic: &Diagnostic, source: &str, options: RenderOptions<'_>) -> String {
    let rendered = render_parts(diagnostic, source, options);
    let mut out = String::new();
    out.push_str(&rendered.header);
    if let Some(location) = rendered.location {
        out.push('\n');
        out.push_str(" --> ");
        if let Some(path) = location.path {
            out.push_str(&path);
            out.push(':');
        }
        out.push_str(&(location.line + 1).to_string());
        out.push(':');
        out.push_str(&(location.column + 1).to_string());
    }
    if let Some(snippet) = rendered.snippet {
        out.push('\n');
        out.push_str("  |\n");
        out.push_str(&snippet);
    }
    if !rendered.footer.is_empty() {
        out.push('\n');
        out.push_str(&rendered.footer.join("\n"));
    }

    out.trim_end().to_owned()
}

pub fn render_parts(
    diagnostic: &Diagnostic,
    source: &str,
    options: RenderOptions<'_>,
) -> RenderedDiagnostic {
    let mut header = String::new();
    header.push_str(diagnostic.severity.as_str());
    if let Some(code) = &diagnostic.code {
        header.push('[');
        header.push_str(code);
        header.push(']');
    }
    header.push_str(": ");
    header.push_str(&diagnostic.message);

    let primary = diagnostic
        .primary_label()
        .map(|label| label.span)
        .unwrap_or(diagnostic.span);
    let start = offset_to_line_col(source, primary.start);
    let end = offset_to_line_col(source, primary.end.max(primary.start + 1));
    let location = options.include_location.then(|| RenderedLocation {
        path: if options.include_path {
            options.path.map(ToOwned::to_owned)
        } else {
            None
        },
        line: start.line,
        column: start.column,
        end_line: end.line,
        end_column: end.column,
        offset: primary.start,
        end_offset: primary.end,
    });

    let snippet = options.include_snippet.then(|| {
        let mut labels = diagnostic.labels.clone();
        labels.sort_by_key(|label| (label.span.start, label.span.end, !label.primary));
        let mut snippet = String::new();
        for label in labels {
            render_label(&mut snippet, source, &label);
        }
        snippet.trim_end().to_owned()
    });

    let mut footer = Vec::new();
    if options.include_footer {
        if let Some(help) = &diagnostic.help {
            footer.push(format!("  = help: {help}"));
        }
        footer.extend(
            diagnostic
                .notes
                .iter()
                .map(|note| format!("  = note: {note}")),
        );
    }

    RenderedDiagnostic {
        header,
        location,
        snippet,
        footer,
    }
}

/// Longest source line shown in a snippet, in characters. Longer lines are cut
/// to a window around the label, so that a huge one-line file cannot make each
/// diagnostic as large as the file.
const MAX_SNIPPET_LINE: usize = 120;
/// Characters kept before the label when a line is cut.
const SNIPPET_CONTEXT: usize = 40;
const ELLIPSIS: &str = "...";

fn render_label(out: &mut String, source: &str, label: &Label) {
    let start = offset_to_line_col(source, label.span.start);
    let end = offset_to_line_col(source, label.span.end.max(label.span.start + 1));
    let line_number = start.line + 1;
    let line = source_line(source, start.line).unwrap_or_default();
    let chars = line.trim_end_matches('\r').chars().collect::<Vec<_>>();
    let label_end = if start.line == end.line {
        end.column
    } else {
        chars.len()
    };

    let (window_start, window_end) = if chars.len() <= MAX_SNIPPET_LINE {
        (0, chars.len())
    } else {
        let window_start = start
            .column
            .saturating_sub(SNIPPET_CONTEXT)
            .min(chars.len() - MAX_SNIPPET_LINE);
        (window_start, window_start + MAX_SNIPPET_LINE)
    };
    let prefix = if window_start > 0 { ELLIPSIS } else { "" };
    let suffix = if window_end < chars.len() {
        ELLIPSIS
    } else {
        ""
    };
    let shown = chars[window_start..window_end]
        .iter()
        .map(|ch| visible_char(*ch))
        .collect::<String>();

    out.push_str(&format!("{line_number:>3} | {prefix}{shown}{suffix}\n"));
    out.push_str("    | ");
    for _ in 0..prefix.len() + start.column - window_start {
        out.push(' ');
    }
    let marker = if label.primary { '^' } else { '-' };
    let width = label_end
        .min(window_end)
        .saturating_sub(start.column)
        .max(1);
    for _ in 0..width {
        out.push(marker);
    }
    if let Some(message) = &label.message {
        out.push(' ');
        out.push_str(message);
    }
    out.push('\n');
}

fn source_line(source: &str, target_line: usize) -> Option<Cow<'_, str>> {
    source.lines().nth(target_line).map(Cow::from).or({
        if target_line == 0 && source.is_empty() {
            Some(Cow::Borrowed(""))
        } else {
            None
        }
    })
}

#[derive(Debug, Clone, Copy)]
struct LineCol {
    line: usize,
    column: usize,
}

fn offset_to_line_col(source: &str, target: usize) -> LineCol {
    let mut line = 0usize;
    let mut column = 0usize;
    for (offset, ch) in source.char_indices() {
        if offset >= target {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    LineCol { line, column }
}

/// `ch` as an excerpt shows it: a control character other than a tab as
/// its control picture (`␌` for a form feed), so that it neither acts on
/// the terminal nor hides, and a byte order mark as a space.
pub fn visible_char(ch: char) -> char {
    match ch {
        '\t' => ch,
        '\u{feff}' => ' ',
        '\u{7f}' => '\u{2421}',
        _ if (ch as u32) < 0x20 => char::from_u32(0x2400 + ch as u32).unwrap_or('?'),
        _ => ch,
    }
}

/// `ch` as a message names it: in backticks, or by its code point when it
/// is invisible (a control character, a byte order mark, a zero-width or
/// other format character).
pub fn describe_char(ch: char) -> String {
    let invisible = ch.is_control()
        || matches!(
            ch,
            '\u{00a0}' | '\u{00ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'
        );
    if invisible {
        format!("U+{:04X}", ch as u32)
    } else {
        format!("`{ch}`")
    }
}

#[cfg(test)]
mod tests {
    use super::{Diagnostic, Label, RenderOptions, Span, render, render_parts};

    #[test]
    fn renders_primary_and_secondary_labels_with_help() {
        let source = "input payload: { kind: String }\n---\npayload.code\n";
        let diagnostic = Diagnostic::new(
            "property `code` is not available on every union variant",
            Span::new(37, 49),
        )
        .with_code("LC019")
        .with_primary_label("this access can fail for some input shapes")
        .with_label(Label::secondary(
            Span::new(6, 13),
            "`payload` is the declared input value",
        ))
        .with_help("check `payload.kind` first, then access variant-specific fields")
        .with_note("great diagnostics should explain both the problem and the next move");

        let rendered = render(
            &diagnostic,
            source,
            RenderOptions {
                path: Some("example.lina"),
                ..RenderOptions::default()
            },
        );
        assert!(
            rendered
                .contains("error[LC019]: property `code` is not available on every union variant")
        );
        assert!(rendered.contains("--> example.lina:"));
        assert!(rendered.contains("payload.code"));
        assert!(rendered.contains("this access can fail for some input shapes"));
        assert!(rendered.contains("`payload` is the declared input value"));
        assert!(rendered.contains("help: check `payload.kind` first"));
    }

    #[test]
    fn cuts_long_source_lines_to_a_window_around_the_label() {
        let source = format!("{}target{}\n", "(".repeat(50_000), ")".repeat(50_000));
        let diagnostic =
            Diagnostic::new("found it", Span::new(50_000, 50_006)).with_primary_label("this one");
        let snippet = render_parts(&diagnostic, &source, RenderOptions::default())
            .snippet
            .unwrap();
        let lines = snippet.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 2, "{snippet}");
        assert_eq!(
            lines[0],
            format!(
                "  1 | ...{}target{}...",
                "(".repeat(40),
                ")".repeat(120 - 46)
            )
        );
        let marker = lines[1].find('^').unwrap();
        assert_eq!(&lines[0][marker..marker + 6], "target");
        assert!(lines[1].ends_with("^^^^^^ this one"), "{snippet}");

        let start = Diagnostic::new("at start", Span::new(0, 1));
        let snippet = render_parts(&start, &source, RenderOptions::default())
            .snippet
            .unwrap();
        assert_eq!(snippet, format!("  1 | {}...\n    | ^", "(".repeat(120)));

        let end = Diagnostic::new("at end", Span::new(100_005, 100_006));
        let snippet = render_parts(&end, &source, RenderOptions::default())
            .snippet
            .unwrap();
        assert_eq!(
            snippet,
            format!(
                "  1 | ...{}\n    | {}^",
                ")".repeat(120),
                " ".repeat(3 + 119)
            )
        );
    }

    #[test]
    fn render_parts_can_omit_paths_for_embedders() {
        let source = "payload.customer.nam\n";
        let diagnostic = Diagnostic::new("unknown property `nam` on object", Span::new(0, 20))
            .with_primary_label("`nam` does not exist on this object")
            .with_help("did you mean `name`?");

        let rendered = render_parts(
            &diagnostic,
            source,
            RenderOptions {
                include_path: false,
                path: Some("/tmp/example.lina"),
                ..RenderOptions::default()
            },
        );

        let location = rendered.location.unwrap();
        assert_eq!(location.path, None);
        assert_eq!(location.line, 0);
        assert_eq!(location.column, 0);
        assert_eq!(location.offset, 0);
        assert_eq!(location.end_offset, 20);
        assert!(rendered.snippet.unwrap().contains("payload.customer.nam"));
    }
}
