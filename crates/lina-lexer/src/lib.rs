//! Lexer for Lina source text.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use lina_diagnostics::{Diagnostic, Span};
use lina_syntax::{Token, TokenKind};

#[derive(Debug, Default)]
pub struct Lexed<'a> {
    pub tokens: Vec<Token<'a>>,
    pub diagnostics: Vec<Diagnostic>,
}

/// A token that is not trivia, as the regex rule reads it.
#[derive(Clone, Copy)]
struct Significant {
    kind: TokenKind,
    /// For a `)`: whether it closes the condition of an `if`.
    closes_if: bool,
    /// Whether it directly follows the token before it, with nothing
    /// between them.
    joined: bool,
}

/// Whether the significant token at `index` ends an operand, so that a `/`
/// after it divides.
fn ends_operand(tokens: &[Significant], index: usize) -> bool {
    let Significant {
        kind, closes_if, ..
    } = tokens[index];
    let before = index.checked_sub(1).map(|before| tokens[before].kind);
    match kind {
        _ if breaks_words(kind) => false,
        // A dotted word is a property; any other word ends the run of
        // words, which the caller reads.
        _ if kind.is_word() => true,
        TokenKind::Number
        | TokenKind::String
        | TokenKind::Regex
        | TokenKind::Temporal
        | TokenKind::Dollar => true,
        TokenKind::RBracket | TokenKind::RBrace => true,
        // `if (c) /a/ else …`: the condition is no operand.
        TokenKind::RParen => !closes_if,
        // `x.*`, `x.@`, `x.#`, `x.^`
        TokenKind::Star | TokenKind::At | TokenKind::Hash | TokenKind::Caret => matches!(
            before,
            Some(TokenKind::Dot | TokenKind::DotDot | TokenKind::QuestionDot)
        ),
        // `x.a?`, `x.a!`: postfix after an operand.
        TokenKind::Question | TokenKind::Bang => before.is_some_and(|before| {
            before.is_word()
                || matches!(
                    before,
                    TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
                )
        }),
        _ => false,
    }
}

/// Words after which an operand starts: they are neither operands nor
/// infix functions.
fn breaks_words(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::KwIf
            | TokenKind::KwElse
            | TokenKind::KwVar
            | TokenKind::KwInput
            | TokenKind::KwOutput
            | TokenKind::KwImport
            | TokenKind::KwFrom
            | TokenKind::KwExport
    )
}

/// The first significant token of a line, where it decides how the line
/// is read: a format or a namespace URI is no expression.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineHead {
    Input,
    Output,
    Export,
    Schema,
    Ns,
    Other,
}

/// The start of the logical line being lexed: a physical line, or several
/// when a bracket closed on this line was opened on an earlier one.
#[derive(Clone, Copy)]
struct LineStart {
    /// The index in `tokens` of the line's first token.
    at: usize,
    head: Option<LineHead>,
    /// Whether a declaration may start the line: in the header, or in a
    /// `do` block before its `---`. Elsewhere `input:` and `ns` are a key
    /// and a name like any other.
    declaration: bool,
}

/// An open bracket, with the line it was opened on.
struct Open {
    line: LineStart,
    /// A `(` right after an `if` that starts an expression, not a guard.
    if_condition: bool,
    /// The `{` of a `do` block whose `---` has not come yet.
    declarations: bool,
}

pub fn lex(input: &str) -> Lexed<'_> {
    Interpolations::default().lex(input, 0)
}

/// Closing delimiters by the absolute byte offset immediately after the
/// opening `$(` or `${`. A nested parse reuses the outer scan, including
/// the boundaries of strings further down in the expression.
#[derive(Default)]
pub struct Interpolations {
    ends: std::collections::HashMap<usize, usize>,
}

impl Interpolations {
    /// Token and diagnostic spans are byte ranges in the entire source,
    /// even when the input is a slice inside a string interpolation.
    pub fn lex<'a>(&mut self, input: &'a str, base: usize) -> Lexed<'a> {
        if base == 0 {
            self.ends.clear();
        }
        let mut lexer = Lexer::new(input, base);
        lexer.lex_until(input.len(), &mut |start| self.end(input, base, start));
        lexer.finish()
    }

    /// The closing delimiter relative to this slice of the source.
    pub fn end(&mut self, input: &str, base: usize, start: usize) -> Option<usize> {
        if !input.is_char_boundary(start) {
            return None;
        }
        let bytes = input.as_bytes();
        let open = *bytes.get(start.checked_sub(1)?)?;
        if !matches!(open, b'(' | b'{') {
            return None;
        }
        let limit = base.checked_add(input.len())?;
        if let Some(&end) = self.ends.get(&(base + start)) {
            return (end < limit).then(|| end - base);
        }
        // Scan iteratively. Even an invalid string can nest much deeper
        // than the parser's expression limit.
        enum Frame<'a> {
            Expr {
                start: usize,
                open: u8,
                depth: usize,
                tokens: Option<Box<Lexer<'a>>>,
            },
            Quote(u8),
        }
        let mut frame = Frame::Expr {
            start,
            open,
            depth: 0,
            tokens: None,
        };
        let mut stack = Vec::new();
        let mut i = start;
        while let Some(&byte) = bytes.get(i) {
            match &mut frame {
                Frame::Expr {
                    start,
                    open,
                    depth,
                    tokens,
                } => match byte {
                    // Let the lexer decide whether this opens a comment,
                    // regex or temporal literal. Resume from the last such
                    // token. All nested strings before it were already
                    // scanned, so this lookup cannot recurse.
                    b'/' | b'|' => {
                        let offset = base + *start;
                        let lexer = tokens
                            .get_or_insert_with(|| Box::new(Lexer::new(&input[*start..], offset)));
                        lexer.lex_until(i + 1 - *start, &mut |at| {
                            self.ends.get(&(offset + at)).map(|&end| end - offset)
                        });
                        i = *start + lexer.offset;
                        continue;
                    }
                    b'"' | b'\'' | b'`' => {
                        stack.push(frame);
                        frame = Frame::Quote(byte);
                    }
                    c if c == *open => *depth += 1,
                    c if c == (if *open == b'(' { b')' } else { b'}' }) => {
                        if *depth == 0 {
                            self.ends.insert(base + *start, base + i);
                            let Some(parent) = stack.pop() else {
                                return Some(i);
                            };
                            frame = parent;
                        } else {
                            *depth -= 1;
                        }
                    }
                    _ => {}
                },
                Frame::Quote(quote) => match byte {
                    b'\\' => i += 1,
                    c if c == *quote => frame = stack.pop()?,
                    b'\r' | b'\n' if *quote != b'`' => frame = stack.pop()?,
                    b'$' if bytes.get(i + 1) == Some(&b'(')
                        || (*quote == b'`' && bytes.get(i + 1) == Some(&b'{')) =>
                    {
                        i += 1;
                        stack.push(frame);
                        frame = Frame::Expr {
                            start: i + 1,
                            open: bytes[i],
                            depth: 0,
                            tokens: None,
                        };
                    }
                    _ => {}
                },
            }
            i += 1;
        }
        None
    }
}

struct Lexer<'a> {
    input: &'a str,
    base: usize,
    offset: usize,
    tokens: Vec<Token<'a>>,
    /// The tokens so far that are not trivia, for telling a regex literal
    /// from a division.
    significant: Vec<Significant>,
    /// The logical line being lexed. It is tracked as the tokens come, so
    /// that deciding what a `/` or a `|` is takes constant time.
    line: LineStart,
    /// The line after the last `---`: the header ends there, also within a
    /// line.
    separator: Option<LineStart>,
    /// Whether the top-level `---` has not come yet.
    header: bool,
    opens: Vec<Open>,
    /// The index in `tokens` of the last `format` word.
    last_format: Option<usize>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str, base: usize) -> Self {
        Self {
            input,
            base,
            offset: 0,
            tokens: Vec::new(),
            significant: Vec::new(),
            line: LineStart {
                at: 0,
                head: None,
                declaration: true,
            },
            separator: None,
            header: true,
            opens: Vec::new(),
            last_format: None,
            diagnostics: Vec::new(),
        }
    }

    fn span(&self, start: usize, end: usize) -> Span {
        Span::new(
            self.base.saturating_add(start),
            self.base.saturating_add(end),
        )
    }

    fn finish(mut self) -> Lexed<'a> {
        let eof = self.span(self.offset, self.offset);
        self.tokens.push(Token::new(TokenKind::Eof, "", eof));
        Lexed {
            tokens: self.tokens,
            diagnostics: self.diagnostics,
        }
    }

    fn lex_until(&mut self, end: usize, interpolation: &mut dyn FnMut(usize) -> Option<usize>) {
        // A byte order mark at the start of the file is whitespace.
        if self.offset == 0 && self.input.starts_with('\u{feff}') {
            self.bump_char();
            self.push(TokenKind::Whitespace, 0, self.offset);
        }
        while self.offset < end
            && let Some(ch) = self.peek_char()
        {
            match ch {
                ' ' | '\t' => {
                    self.lex_whitespace();
                }
                '\n' => {
                    let start = self.offset;
                    self.bump_char();
                    self.push(TokenKind::Newline, start, self.offset);
                }
                '\r' => {
                    let start = self.offset;
                    self.bump_char();
                    if self.peek_char() == Some('\n') {
                        self.bump_char();
                    }
                    self.push(TokenKind::Newline, start, self.offset);
                }
                '/' if self.peek_next_char() == Some('/') => self.lex_line_comment(),
                '/' if self.peek_next_char() == Some('*') => self.lex_block_comment(),
                '/' if self.operand_expected() => self.lex_regex(),
                '\'' | '"' | '`' => self.lex_string(ch, interpolation),
                '0'..='9' => self.lex_number(),
                'a'..='z' | 'A'..='Z' | '_' => self.lex_ident_or_keyword(),
                '%' if self.remaining().starts_with("%lina") => {
                    let start = self.offset;
                    self.offset += "%lina".len();
                    self.push(TokenKind::DirectiveLina, start, self.offset);
                }
                '-' if self.remaining().starts_with("---") => {
                    let start = self.offset;
                    self.offset += 3;
                    self.push(TokenKind::Separator, start, self.offset);
                }
                '?' if self.remaining().starts_with("?.") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::QuestionDot, start, self.offset);
                }
                '.' if self.remaining().starts_with("...") => {
                    let start = self.offset;
                    self.offset += 3;
                    self.push(TokenKind::Ellipsis, start, self.offset);
                }
                '~' if self.remaining().starts_with("~=") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::TildeEq, start, self.offset);
                }
                '.' if self.remaining().starts_with("..") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::DotDot, start, self.offset);
                }
                '?' if self.remaining().starts_with("??") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::QuestionQuestion, start, self.offset);
                }
                '?' => self.single(TokenKind::Question),
                '&' if self.remaining().starts_with("&&") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::AndAnd, start, self.offset);
                }
                '&' => self.single(TokenKind::Ampersand),
                '@' => self.single(TokenKind::At),
                '^' => self.single(TokenKind::Caret),
                '|' if self.remaining().starts_with("||") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::OrOr, start, self.offset);
                }
                '|' if self.temporal_follows() => self.lex_temporal(),
                '|' => self.single(TokenKind::Pipe),
                '$' => {
                    let start = self.offset;
                    while self.offset - start < 3 && self.peek_char() == Some('$') {
                        self.bump_char();
                    }
                    self.push(TokenKind::Dollar, start, self.offset);
                }
                ':' if self.remaining().starts_with("::") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::ColonColon, start, self.offset);
                }
                '=' if self.remaining().starts_with("==") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::EqEq, start, self.offset);
                }
                '!' if self.remaining().starts_with("!=") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::BangEq, start, self.offset);
                }
                // `value <~ { meta: 1 }`: metadata assignment.
                '<' if self.remaining().starts_with("<~") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::LtTilde, start, self.offset);
                }
                '<' if self.remaining().starts_with("<=") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::LtEq, start, self.offset);
                }
                '>' if self.remaining().starts_with(">=") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::GtEq, start, self.offset);
                }
                '-' if self.remaining().starts_with("->") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::Arrow, start, self.offset);
                }
                '(' => self.single(TokenKind::LParen),
                ')' => self.single(TokenKind::RParen),
                '{' => self.single(TokenKind::LBrace),
                '}' => self.single(TokenKind::RBrace),
                '[' => self.single(TokenKind::LBracket),
                ']' => self.single(TokenKind::RBracket),
                ',' => self.single(TokenKind::Comma),
                ':' => self.single(TokenKind::Colon),
                '.' => self.single(TokenKind::Dot),
                '#' => self.single(TokenKind::Hash),
                '=' => self.single(TokenKind::Assign),
                '+' if self.remaining().starts_with("++") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::PlusPlus, start, self.offset);
                }
                '-' if self.remaining().starts_with("--") => {
                    let start = self.offset;
                    self.offset += 2;
                    self.push(TokenKind::MinusMinus, start, self.offset);
                }
                '+' => self.single(TokenKind::Plus),
                '-' => self.single(TokenKind::Minus),
                '*' => self.single(TokenKind::Star),
                '/' => self.single(TokenKind::Slash),
                '%' => self.single(TokenKind::Percent),
                '!' => self.single(TokenKind::Bang),
                '<' => self.single(TokenKind::Lt),
                '>' => self.single(TokenKind::Gt),
                _ => {
                    let start = self.offset;
                    self.bump_char();
                    let span = self.span(start, self.offset);
                    self.diagnostics.push(Diagnostic::new(
                        format!(
                            "unexpected character {}",
                            lina_diagnostics::describe_char(ch)
                        ),
                        span,
                    ));
                    self.push(TokenKind::Error, start, self.offset);
                }
            }
        }
    }

    fn lex_line_comment(&mut self) {
        let start = self.offset;
        while let Some(ch) = self.peek_char() {
            if matches!(ch, '\n' | '\r') {
                break;
            }
            self.bump_char();
        }
        self.push(TokenKind::Comment, start, self.offset);
    }

    fn lex_whitespace(&mut self) {
        let start = self.offset;
        while matches!(self.peek_char(), Some(' ' | '\t')) {
            self.bump_char();
        }
        self.push(TokenKind::Whitespace, start, self.offset);
    }

    fn lex_block_comment(&mut self) {
        let start = self.offset;
        self.offset += 2;
        while self.offset < self.input.len() && !self.remaining().starts_with("*/") {
            self.bump_char();
        }
        if self.remaining().starts_with("*/") {
            self.offset += 2;
        } else {
            self.diagnostics.push(Diagnostic::new(
                "unterminated block comment",
                self.span(start, self.offset),
            ));
        }
        self.push(TokenKind::Comment, start, self.offset);
    }

    fn lex_string(&mut self, quote: char, interpolation: &mut dyn FnMut(usize) -> Option<usize>) {
        let start = self.offset;
        self.bump_char();

        while let Some(ch) = self.peek_char() {
            if ch == quote {
                self.bump_char();
                self.push(TokenKind::String, start, self.offset);
                return;
            }

            if ch == '\\' {
                let escape_start = self.offset;
                self.bump_char();
                match self.peek_char() {
                    Some('n' | 'r' | 't' | 'b' | 'f' | '\\' | '"' | '\'' | '`' | '$' | '/') => {
                        self.bump_char();
                    }
                    Some('u') => {
                        self.bump_char();
                        let digits = self.remaining().chars().take(4);
                        if digits.clone().count() == 4
                            && digits.clone().all(|d| d.is_ascii_hexdigit())
                        {
                            self.offset += 4;
                        } else {
                            self.diagnostics.push(
                                Diagnostic::new(
                                    "invalid unicode escape",
                                    self.span(escape_start, self.offset),
                                )
                                .with_code("LP001")
                                .with_help("write `\\u` followed by exactly four hex digits, for example `\\u00e9`"),
                            );
                        }
                    }
                    Some(other) if other != '\n' && other != '\r' => {
                        self.bump_char();
                        self.diagnostics.push(
                            Diagnostic::new(
                                format!("unknown escape `\\{other}`"),
                                self.span(escape_start, self.offset),
                            )
                            .with_code("LP001")
                            .with_help(
                                "valid escapes are \\n \\r \\t \\b \\f \\\\ \\\" \\' \\` \\$ \\/ and \\uXXXX",
                            ),
                        );
                    }
                    // A line break ends a quoted string; in a template,
                    // a backslash before it is no escape.
                    Some(_) if quote == '`' => {
                        self.diagnostics.push(
                            Diagnostic::new(
                                "a backslash before a line break is no escape",
                                self.span(escape_start, self.offset),
                            )
                            .with_code("LP001")
                            .with_help("remove the backslash, or write `\\\\` for a backslash"),
                        );
                    }
                    Some(_) => {}
                    None => break,
                }
                continue;
            }

            if (quote == '`' && self.remaining().starts_with("${"))
                || self.remaining().starts_with("$(")
            {
                self.offset =
                    interpolation(self.offset + 2).map_or(self.input.len(), |end| end + 1);
                continue;
            }

            if matches!(ch, '\n' | '\r') && quote != '`' {
                break;
            }

            self.bump_char();
        }

        self.diagnostics.push(Diagnostic::new(
            "unterminated string literal",
            self.span(start, self.offset),
        ));
        self.push(TokenKind::String, start, self.offset);
    }

    /// Whether a `|` here opens a temporal literal: an operand is
    /// expected, a date, time, zone or period starts right after it, and a
    /// closing `|` follows on the same line. Elsewhere `|` separates the
    /// members of a union type.
    fn temporal_follows(&self) -> bool {
        let rest = &self.remaining()[1..];
        let starts = rest
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit() || matches!(ch, 'P' | 'Z' | '+' | '-'));
        starts
            && rest
                .find(['|', '\n', '\r'])
                .is_some_and(|at| rest.as_bytes()[at] == b'|')
            && self.operand_expected()
    }

    /// `|…|`: the text between the bars is checked when lowering.
    fn lex_temporal(&mut self) {
        let start = self.offset;
        self.bump_char();
        while let Some(ch) = self.bump_char() {
            if ch == '|' {
                break;
            }
        }
        self.push(TokenKind::Temporal, start, self.offset);
    }

    fn lex_number(&mut self) {
        let start = self.offset;
        while matches!(self.peek_char(), Some('0'..='9')) {
            self.bump_char();
        }
        if self.peek_char() == Some('.') && matches!(self.peek_next_char(), Some('0'..='9')) {
            self.bump_char();
            while matches!(self.peek_char(), Some('0'..='9')) {
                self.bump_char();
            }
        }
        // An exponent: `1e3`, `1.5E-2`.
        let bytes = self.input.as_bytes();
        if matches!(bytes.get(self.offset), Some(b'e' | b'E')) {
            let mut at = self.offset + 1;
            if matches!(bytes.get(at), Some(b'+' | b'-')) {
                at += 1;
            }
            if bytes.get(at).is_some_and(u8::is_ascii_digit) {
                self.offset = at;
                while bytes.get(self.offset).is_some_and(u8::is_ascii_digit) {
                    self.offset += 1;
                }
            }
        }
        self.push(TokenKind::Number, start, self.offset);
    }

    /// Whether a `/` here starts an operand, and so a regex literal, rather
    /// than a division. Words alternate between operands and infix
    /// functions (`text replace /a/`, `a contains b / 2`), so the run of
    /// words before the `/` decides, with what comes before the run: a `/`
    /// after an infix function's name starts an operand, one after an
    /// operand divides.
    fn operand_expected(&self) -> bool {
        // Header text that is no expression: a format (`output text/csv`,
        // `format application/csv`) or a namespace URI. A declaration whose
        // type spans lines (`input payload: Array<{` … `}> format …`) is one
        // line here: a bracket closed on this line reaches back to the line
        // that opened it.
        let line = match self.separator {
            Some(separator) if separator.at > self.line.at => separator,
            _ => self.line,
        };
        let format = self.last_format.is_some_and(|at| at >= line.at);
        match line.head {
            _ if !line.declaration => {}
            // `input payload application/json`: the format needs no
            // `format` word, and an input line holds no expression.
            Some(LineHead::Input | LineHead::Output | LineHead::Ns) => return false,
            Some(LineHead::Schema) if format => return false,
            _ => {}
        }
        // `m matches /a/ ->` and the arm `matches /a/ ->`.
        let mut significant = self
            .tokens
            .iter()
            .rev()
            .filter(|token| !token.kind.is_trivia());
        let last = significant.next();
        let property = significant
            .next()
            .is_some_and(|token| matches!(token.kind, TokenKind::Dot | TokenKind::QuestionDot));
        if !property
            && last.is_some_and(|token| token.kind == TokenKind::Ident && token.text == "matches")
        {
            return true;
        }
        let tokens = &self.significant;
        let mut index = tokens.len();
        let mut run = 0usize;
        while index > 0 {
            let kind = tokens[index - 1].kind;
            // A selected name (`.name`, `..name`, `.@name`, `.*name`,
            // `.^name`) ends an operand. After `@`, `*`, `^` and `#` the
            // name follows directly: in `x.* replace /a/ with "b"` the word
            // after the space is an infix function.
            let selector = |at: usize| {
                matches!(
                    tokens[at].kind,
                    TokenKind::Dot | TokenKind::QuestionDot | TokenKind::DotDot
                )
            };
            let dotted = index >= 2
                && (selector(index - 2)
                    || (index >= 3
                        && tokens[index - 1].joined
                        && matches!(
                            tokens[index - 2].kind,
                            TokenKind::At | TokenKind::Star | TokenKind::Caret | TokenKind::Hash
                        )
                        && selector(index - 3)));
            if !kind.is_word() || dotted || breaks_words(kind) {
                break;
            }
            run += 1;
            index -= 1;
        }
        let after_operand = index > 0 && ends_operand(tokens, index - 1);
        // With an operand before the run, its words are function, operand,
        // function, …; without one, operand, function, ….
        if after_operand {
            run % 2 == 1
        } else {
            run.is_multiple_of(2)
        }
    }

    /// `/pattern/`, where only `\/` is an escape. The
    /// literal ends at the line's end.
    fn lex_regex(&mut self) {
        let start = self.offset;
        self.bump_char();
        while let Some(ch) = self.peek_char() {
            match ch {
                '\\' if self.peek_next_char() == Some('/') => {
                    self.offset += 2;
                }
                '/' => {
                    self.bump_char();
                    self.push(TokenKind::Regex, start, self.offset);
                    return;
                }
                '\n' | '\r' => break,
                _ => {
                    self.bump_char();
                }
            }
        }
        self.diagnostics.push(Diagnostic::new(
            "unterminated regex literal",
            self.span(start, self.offset),
        ));
        self.push(TokenKind::Regex, start, self.offset);
    }

    fn lex_ident_or_keyword(&mut self) {
        let start = self.offset;
        self.bump_char();
        while matches!(
            self.peek_char(),
            Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_')
        ) {
            self.bump_char();
        }

        let text = &self.input[start..self.offset];
        let kind = match text {
            "null" => TokenKind::KwNull,
            "true" => TokenKind::KwTrue,
            "false" => TokenKind::KwFalse,
            "import" => TokenKind::KwImport,
            "from" => TokenKind::KwFrom,
            "export" => TokenKind::KwExport,
            "type" => TokenKind::KwType,
            "match" => TokenKind::KwMatch,
            "with" => TokenKind::KwWith,
            "if" => TokenKind::KwIf,
            "else" => TokenKind::KwElse,
            "input" => TokenKind::KwInput,
            "var" => TokenKind::KwVar,
            "output" => TokenKind::KwOutput,
            "default" => TokenKind::KwDefault,
            "as" => TokenKind::KwAs,
            "map" => TokenKind::KwMap,
            "flatMap" => TokenKind::KwFlatMap,
            "filter" => TokenKind::KwFilter,
            "groupBy" => TokenKind::KwGroupBy,
            "orderBy" => TokenKind::KwOrderBy,
            _ => TokenKind::Ident,
        };

        self.push(kind, start, self.offset);
    }

    fn single(&mut self, kind: TokenKind) {
        let start = self.offset;
        self.bump_char();
        self.push(kind, start, self.offset);
    }

    fn push(&mut self, kind: TokenKind, start: usize, end: usize) {
        let index = self.tokens.len();
        match kind {
            TokenKind::Newline => {
                self.line = LineStart {
                    at: index + 1,
                    head: None,
                    declaration: self
                        .opens
                        .last()
                        .map_or(self.header, |open| open.declarations),
                };
            }
            TokenKind::Separator => {
                match self.opens.last_mut() {
                    None => self.header = false,
                    Some(open) => open.declarations = false,
                }
                self.separator = Some(LineStart {
                    at: index + 1,
                    head: None,
                    declaration: false,
                });
            }
            _ => {}
        }
        if !kind.is_trivia() && kind != TokenKind::Separator {
            let text = &self.input[start..end];
            // `export schema S = … format …`: the word after `export`
            // decides.
            let exported = if kind == TokenKind::Ident && text == "schema" {
                LineHead::Schema
            } else {
                LineHead::Other
            };
            for head in [
                Some(&mut self.line.head),
                self.separator.as_mut().map(|line| &mut line.head),
            ]
            .into_iter()
            .flatten()
            {
                if *head == Some(LineHead::Export) {
                    *head = Some(exported);
                }
            }
            let head = match kind {
                TokenKind::KwInput => LineHead::Input,
                TokenKind::KwOutput => LineHead::Output,
                TokenKind::KwExport => LineHead::Export,
                TokenKind::Ident if text == "schema" => LineHead::Schema,
                TokenKind::Ident if text == "ns" => LineHead::Ns,
                _ => LineHead::Other,
            };
            // A second declaration can start on the same line. Its format
            // lasts until the newline, even if a property is malformed.
            if kind == TokenKind::KwOutput
                && self.header
                && self.opens.is_empty()
                && self
                    .significant
                    .len()
                    .checked_sub(1)
                    .is_some_and(|last| ends_operand(&self.significant, last))
            {
                self.line.head = Some(LineHead::Output);
            }
            self.line.head.get_or_insert(head);
            if let Some(separator) = &mut self.separator {
                separator.head.get_or_insert(head);
            }
            if kind == TokenKind::Ident && text == "format" {
                self.last_format = Some(index);
            }
        }
        let mut closes_if = false;
        match kind {
            // Format text cannot open a multiline expression.
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace
                if self.line.declaration && self.line.head == Some(LineHead::Output) => {}
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                // `if (c) /a/ else …` starts an expression; the guard
                // `n if (n + 1) / 2 > 3` and the conditional item
                // `(x) if (c) / 2` follow an operand.
                let count = self.significant.len();
                let if_condition = kind == TokenKind::LParen
                    && self
                        .significant
                        .last()
                        .is_some_and(|token| token.kind == TokenKind::KwIf)
                    && (count < 2 || !ends_operand(&self.significant, count - 2));
                let declarations = kind == TokenKind::LBrace
                    && self
                        .tokens
                        .iter()
                        .rev()
                        .find(|token| !token.kind.is_trivia())
                        .is_some_and(|token| token.kind == TokenKind::Ident && token.text == "do");
                self.opens.push(Open {
                    line: self.line,
                    if_condition,
                    declarations,
                });
            }
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                // A stray closer cannot change the logical line. In a format
                // the slash still belongs to the MIME name, even if the
                // format itself is invalid.
                if let Some(open) = self.opens.pop() {
                    self.line = open.line;
                    closes_if = kind == TokenKind::RParen && open.if_condition;
                }
            }
            _ => {}
        }
        if !kind.is_trivia() {
            let joined = self.tokens.last().is_some_and(|before| {
                !before.kind.is_trivia() && before.span.end == self.base.saturating_add(start)
            });
            self.significant.push(Significant {
                kind,
                closes_if,
                joined,
            });
        }
        self.tokens.push(Token::new(
            kind,
            &self.input[start..end],
            self.span(start, end),
        ));
    }

    fn remaining(&self) -> &'a str {
        &self.input[self.offset..]
    }

    fn peek_char(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    fn peek_next_char(&self) -> Option<char> {
        let mut chars = self.remaining().chars();
        chars.next()?;
        chars.next()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.offset += ch.len_utf8();
        Some(ch)
    }
}

#[cfg(test)]
mod comment_tests {
    use super::lex;
    use lina_syntax::TokenKind;

    #[test]
    fn interpolation_ranges_are_bounded_by_the_current_source() {
        let mut index = super::Interpolations::default();
        for start in [0, 1, 3, 10, usize::MAX] {
            assert_eq!(index.end("$(1)", 0, start), None);
        }
        assert_eq!(index.end("$(1)", usize::MAX, 2), None);
        index.lex("\"$(1)\"", 0);
        let other = "\"$(123)\"";
        assert!(index.lex(other, 0).diagnostics.is_empty());
        assert_eq!(index.end(other, 0, 3), Some(6));
    }

    #[test]
    fn nested_strings_use_file_offsets_and_an_iterative_scan() {
        let n = 30_000;
        let input = format!("{}1{}", "\"$(".repeat(n), ")\"".repeat(n));
        let mut index = super::Interpolations::default();
        let lexed = index.lex(&input, 0);
        assert!(lexed.diagnostics.is_empty());
        assert_eq!(lexed.tokens[0].text, input);
        assert_eq!(index.ends.len(), n);
        let inner = &input[3..input.len() - 2];
        assert_eq!(index.end(inner, 3, 3), Some(inner.len() - 2));
        let broken = &input[..n * 3];
        assert!(!lex(broken).diagnostics.is_empty());
    }

    #[test]
    fn deep_interpolation_with_slashes_does_not_recurse_or_rescan_children() {
        let n = 6000;
        let input = format!("{}1{}", "\"$(".repeat(n), " / 1)\"".repeat(n));
        let mut index = super::Interpolations::default();
        let lexed = index.lex(&input, 0);
        assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
        assert_eq!(lexed.tokens[0].text, input);
        assert_eq!(index.ends.len(), n);
    }

    #[test]
    fn lexes_comment_tokens() {
        let lexed = lex("// hi\n/* block */payload");
        let kinds = lexed
            .tokens
            .iter()
            .map(|token| token.kind)
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            vec![
                TokenKind::Comment,
                TokenKind::Newline,
                TokenKind::Comment,
                TokenKind::Ident,
                TokenKind::Eof,
            ]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::lex;
    use lina_syntax::TokenKind;

    #[test]
    fn lexes_module_headers_and_ops() {
        let lexed = lex(
            "%lina 0.1\noutput application/json\n---\npayload?.items ?? payload.*name ..name .&name .@id .ns#name -- \"secret\"",
        );
        let kinds: Vec<TokenKind> = lexed.tokens.iter().map(|token| token.kind).collect();
        assert!(lexed.diagnostics.is_empty());
        assert!(kinds.contains(&TokenKind::DirectiveLina));
        assert!(kinds.contains(&TokenKind::QuestionDot));
        assert!(kinds.contains(&TokenKind::DotDot));
        assert!(kinds.contains(&TokenKind::Hash));
        assert!(kinds.contains(&TokenKind::Ampersand));
        assert!(kinds.contains(&TokenKind::At));
        assert!(kinds.contains(&TokenKind::QuestionQuestion));
        assert!(kinds.contains(&TokenKind::MinusMinus));
        assert!(kinds.contains(&TokenKind::Separator));
    }

    #[test]
    fn lexes_metadata_operators() {
        let lexed = lex("(x <~ {a: 1}).^a < ~1");
        let kinds: Vec<TokenKind> = lexed.tokens.iter().map(|token| token.kind).collect();
        assert!(kinds.contains(&TokenKind::LtTilde));
        assert!(kinds.contains(&TokenKind::Caret));
        // `<` and `~` apart are not the operator; `~` alone is still an error.
        assert!(kinds.contains(&TokenKind::Lt));
        assert_eq!(lexed.diagnostics.len(), 1);
    }

    #[test]
    fn a_selected_attribute_ends_an_operand() {
        let kinds = |source: &str| -> Vec<TokenKind> {
            lex(source)
                .tokens
                .iter()
                .map(|token| token.kind)
                .filter(|kind| !kind.is_trivia())
                .collect()
        };
        assert!(kinds("x.@a splitBy /,/").contains(&TokenKind::Regex));
        assert!(kinds("x.@a / 2").contains(&TokenKind::Slash));
        assert!(kinds("x.*a / 2").contains(&TokenKind::Slash));
    }

    #[test]
    fn a_long_line_lexes_in_linear_time() {
        // Telling a regex from a division, or a temporal literal from a
        // union, once read the whole line before the `/` or `|`, so one
        // long line took quadratic time.
        let shapes = [
            format!("[{}1]", "4 / 2, ".repeat(100_000)),
            format!("[{}1]", "|2024-01-01|, ".repeat(100_000)),
            format!("[{}1]", "(1) / 2, ".repeat(100_000)),
            format!("type T = {}Number", "Number | ".repeat(100_000)),
            format!("{}1{}", "(".repeat(50_000), ") / 2".repeat(50_000)),
        ];
        for source in shapes {
            let started = std::time::Instant::now();
            let lexed = lex(&source);
            assert!(lexed.diagnostics.is_empty(), "{}", &source[..40]);
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "{} took {:?}",
                &source[..40],
                started.elapsed()
            );
        }
    }

    #[test]
    fn slashes_in_format_lines_are_never_regexes() {
        for source in [
            "%lina 0.1\noutput ) application/json\n---\n1",
            "%lina 0.1\noutput text] /plain\n---\n1",
            "%lina 0.1\noutput ( application/json\ninput payload application/json\n---\npayload",
            "var x = 1 output application/json\n---\nx",
            "input payload: Array<{\n  qty: Number | Null\n}> format application/csv\n---\npayload",
            "input payload: Array<[\n  Number\n]> format text/csv\n---\npayload",
            "export schema S = Array<{\n  a: String\n}> format application/csv\n---\n1",
        ] {
            let lexed = lex(source);
            assert!(lexed.diagnostics.is_empty(), "{source}");
            assert!(
                !lexed
                    .tokens
                    .iter()
                    .any(|token| token.kind == TokenKind::Regex),
                "{source}"
            );
        }
        // In the body, a bracket from an earlier line does not turn a
        // regex into a division.
        let body = lex("---\n{\n  a: 1\n}.a splitBy /,/");
        assert!(
            body.tokens
                .iter()
                .any(|token| token.kind == TokenKind::Regex)
        );
    }

    #[test]
    fn a_word_after_a_selector_and_a_space_is_an_infix_function() {
        let has_regex = |source: &str| {
            lex(source)
                .tokens
                .iter()
                .any(|token| token.kind == TokenKind::Regex)
        };
        // The name of `.*`, `.@`, `.^` and `.#` follows them directly: a
        // word after a space is a function called infix, and the `/` after
        // it starts its operand.
        for source in [
            "---\nx.* matching /a/",
            "---\nx.@ matching /a/",
            "---\nx.^ matching /a/",
            "---\nx.# matching /a/",
        ] {
            assert!(has_regex(source), "{source}");
        }
        // A `/` after the selected name divides.
        for source in [
            "---\nx.*name / 2 / 1",
            "---\nx.@name / 2 / 1",
            "---\nx.^name / 2 / 1",
            "---\nx.#name / 2 / 1",
            "---\nx.name / 2 / 1",
        ] {
            assert!(!has_regex(source), "{source}");
        }
    }
}
