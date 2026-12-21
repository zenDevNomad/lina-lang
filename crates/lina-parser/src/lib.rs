//! Parser for Lina syntax.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod cst;

use std::borrow::Cow;

pub use cst::{build_lossless_cst, parse_cst};
use lina_ast::{
    Annotation, AnnotationDecl, BinaryOp, DoBlock, Expr, ExprKind, FunctionTypeParam, ImportDecl,
    ImportName, InputDecl, Lambda, MatchArm, Module, NamespaceDecl, ObjectField,
    ObjectPatternField, ObjectTypeField, ObjectTypeKey, Param, Pattern, PatternKind, SchemaDecl,
    StringLiteral, StringStyle, TransformOp, TypeAliasDecl, TypeExpr, TypeExprKind, TypeParam,
    UnaryOp, UpdateCase, UpdateField, UpdateStep, VarDecl, quote_selector_name,
};
use lina_diagnostics::{Diagnostic, Span};
pub use lina_lexer::Interpolations;
use lina_lexer::lex;
use lina_syntax::{Token, TokenKind};

#[derive(Debug)]
pub struct Parse {
    pub module: Module,
    pub diagnostics: Vec<Diagnostic>,
}

/// Diagnostics reported per file. The rest are summarized in one note, so that
/// a broken or hostile file cannot flood the output.
const MAX_DIAGNOSTICS: usize = 100;

pub fn parse(input: &str) -> Parse {
    parse_indexed(input, &mut Interpolations::default())
}

/// Keeps interpolation boundaries for lowering.
pub fn parse_indexed(input: &str, index: &mut Interpolations) -> Parse {
    with_stack(|| {
        let lexed = index.lex(input, 0);
        parse_tokens(Cow::Owned(lexed.tokens), lexed.diagnostics, 0, None)
    })
}

/// The stack the passes over a syntax tree get: [`with_stack`] makes sure
/// this much is free.
pub const PASS_STACK: usize = 256 << 20;

/// Runs `f` with at least half of [`PASS_STACK`] free, on a new stack of
/// that size when the thread has less left. The parser limits the depth
/// of trees to [`MAX_DEPTH`], and the passes over them (lowering,
/// compiling, type checking, formatting) recurse once or more per level,
/// so they run inside this on any thread, however small its stack.
pub fn with_stack<T>(f: impl FnOnce() -> T) -> T {
    if pass_stack() {
        stacker::maybe_grow(PASS_STACK / 2, PASS_STACK, f)
    } else {
        f()
    }
}

thread_local! {
    static PASS_STACK_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether [`with_stack`] moves the passes to a stack of their own on this
/// thread (the default).
pub fn pass_stack() -> bool {
    PASS_STACK_ENABLED.with(std::cell::Cell::get)
}

/// Lets [`with_stack`] move the passes over a tree to a stack of their own
/// on the current thread, or keeps them on the thread's stack, and returns
/// the previous setting. A host whose callbacks must run on the thread's
/// own stack, such as a JVM calling through its foreign function
/// interface (a module resolver is called while a script compiles), keeps
/// them there; a script nested too deeply for the stack that is left
/// then fails to compile with `LR010`.
pub fn set_pass_stack(enabled: bool) -> bool {
    PASS_STACK_ENABLED.with(|enabled_now| enabled_now.replace(enabled))
}

/// The bytes of stack left on this thread, where it can be told.
pub fn remaining_stack() -> Option<usize> {
    stacker::remaining_stack()
}

/// The deepest an expression tree may be, chains of operators, selectors,
/// calls, `else if` branches and string interpolations included. Deeper
/// expressions are syntax errors.
pub const MAX_DEPTH: u32 = Parser::MAX_DEPTH;

/// Parses the expression inside a string interpolation whose
/// string is `depth` levels deep in its expression tree: the snippet's tree
/// counts on top of that against [`MAX_DEPTH`]. The snippet is one
/// expression, the body of the module returned; declarations and `---`
/// are syntax errors.
pub fn parse_nested(
    parent: &StringLiteral,
    range: std::ops::Range<usize>,
    depth: u32,
    index: &mut Interpolations,
) -> Parse {
    with_stack(|| {
        let start = range.start;
        let lexed = index.lex(&parent.raw()[range], parent.span.start + start);
        parse_tokens(
            Cow::Owned(lexed.tokens),
            lexed.diagnostics,
            depth,
            Some(parent),
        )
    })
}

/// Parses a module and keeps the original token stream for callers that
/// need comments and whitespace. Splitting a type's closing `>=` must not
/// change the original tokens.
pub fn parse_with_tokens(input: &str) -> (Parse, Vec<Token<'_>>) {
    with_stack(|| {
        let lexed = lex(input);
        let parsed = parse_tokens(Cow::Borrowed(&lexed.tokens), lexed.diagnostics, 0, None);
        (parsed, lexed.tokens)
    })
}

fn parse_tokens<'a>(
    tokens: Cow<'a, [Token<'a>]>,
    mut diagnostics: Vec<Diagnostic>,
    depth: u32,
    parent: Option<&'a StringLiteral>,
) -> Parse {
    let mut parser = Parser::new(tokens, &diagnostics);
    parser.depth_base = depth;
    parser.parent = parent;
    let module = if parent.is_some() {
        parser.parse_expression_module()
    } else {
        parser.parse_module()
    };

    // Both lists are in source order, and the parser stops recording after
    // `MAX_DIAGNOSTICS`, so the first entries of the merged list are complete.
    diagnostics.extend(parser.diagnostics);
    diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
    let mut hidden = parser.unrecorded;
    let mut first_hidden = parser.first_unrecorded;
    if diagnostics.len() > MAX_DIAGNOSTICS {
        let span = diagnostics[MAX_DIAGNOSTICS].span;
        first_hidden = Some(first_hidden.map_or(span, |hidden: Span| hidden.min(span)));
        hidden += diagnostics.len() - MAX_DIAGNOSTICS;
        diagnostics.truncate(MAX_DIAGNOSTICS);
    }
    if let Some(span) = first_hidden {
        diagnostics.push(Diagnostic::note(
            format!("too many errors: {hidden} more not shown"),
            span,
        ));
    }

    Parse {
        module,
        diagnostics,
    }
}

struct Parser<'a> {
    parent: Option<&'a StringLiteral>,
    tokens: Cow<'a, [Token<'a>]>,
    cursor: usize,
    previous: Span,
    diagnostics: Vec<Diagnostic>,
    /// Diagnostics dropped after `MAX_DIAGNOSTICS` were recorded.
    unrecorded: usize,
    first_unrecorded: Option<Span>,
    last_error_start: Option<usize>,
    /// Source ranges, sorted, in which parser errors are cascades of a lexer
    /// error: from the start of each lexer error to the start of the next
    /// significant token after it.
    lexer_error_regions: Vec<Span>,
    /// Open `(`, `[` and `{` delimiters consumed so far.
    bracket_depth: usize,
    /// Inside a guard (`x if c -> …`, an update case's `if c ->`) at this
    /// depth, `name ->` and `(a) ->` end the guard instead of starting a
    /// lambda.
    guard_depth: Option<usize>,
    /// While a declaration value is parsed, the bracket depth at which a line
    /// break ends it. Line breaks inside brackets opened within the value don't.
    newline_depth: Option<usize>,
    nesting: usize,
    /// The depth of the tree around the source parsed, for the snippets of
    /// string interpolations: their trees nest in the string's.
    depth_base: u32,
    /// While the type of an `as` is parsed outside brackets: braces after
    /// it are the coercion options, not metadata of the type.
    type_metadata_blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recovery {
    /// Skip the rest of a construct that is nested too deeply.
    NestedCode,
    /// Skip the rest of a malformed item in a comma-separated list.
    ListItem,
    /// Skip the rest of a malformed header declaration line.
    Declaration,
    /// Skip the rest of a malformed declaration line in a `do` block.
    LocalDeclaration,
}

/// The kind of the header declaration before the current line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastDeclaration {
    /// An `input`; `format` tells whether its format is given (or cannot be).
    Input {
        format: bool,
    },
    /// A `type` or `schema` declaration.
    Type,
    /// `output`.
    Output,
    Other,
}

impl<'a> Parser<'a> {
    /// Nesting depth of expressions, types and patterns. Each level costs
    /// several stack frames, and later stages recurse over the same tree.
    const MAX_NESTING: usize = 64;

    /// The depth of the expression tree, chains included (see
    /// [`Parser::too_deep`]).
    pub const MAX_DEPTH: u32 = 2000;

    fn new(tokens: Cow<'a, [Token<'a>]>, lexer_diagnostics: &[Diagnostic]) -> Self {
        let lexer_error_regions = lexer_diagnostics
            .iter()
            .map(|diagnostic| {
                let next = tokens.partition_point(|token| token.span.start < diagnostic.span.end);
                let end = tokens[next..]
                    .iter()
                    .find(|token| !token.kind.is_trivia())
                    .map_or(diagnostic.span.end, |token| token.span.start);
                Span::new(diagnostic.span.start, end)
            })
            .collect();
        Self {
            parent: None,
            previous: tokens[0].span,
            tokens,
            cursor: 0,
            diagnostics: Vec::new(),
            unrecorded: 0,
            first_unrecorded: None,
            last_error_start: None,
            lexer_error_regions,
            bracket_depth: 0,
            guard_depth: None,
            newline_depth: None,
            nesting: 0,
            depth_base: 0,
            type_metadata_blocked: false,
        }
    }

    fn parse_module(&mut self) -> Module {
        let mut version = None;
        let mut version_span = None;
        let mut output = None;
        let mut output_span = None;
        let mut types = Vec::new();
        let mut schemas = Vec::new();
        let mut inputs = Vec::new();
        let mut imports = Vec::new();
        let mut namespaces = Vec::new();
        let mut annotation_decls = Vec::new();
        let mut vars = Vec::new();
        // What the declaration before the current line declared, for the
        // messages about lines that do not continue it.
        let mut last = LastDeclaration::Other;

        self.skip_newlines();
        loop {
            let annotations = self.parse_annotations();
            let exported = if self.at(TokenKind::KwExport) {
                self.bump();
                true
            } else {
                false
            };
            if !annotations.is_empty() && !self.at(TokenKind::KwVar) && !self.at_annotation_decl() {
                self.error_here("expected `var` after the annotation");
            }

            if self.at_annotation_decl() {
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                let mut decl = self.parse_annotation_decl();
                if let Some(first) = annotations.first() {
                    decl.span = first.span.join(decl.span);
                }
                decl.annotations = annotations;
                annotation_decls.push(decl);
                last = LastDeclaration::Other;
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::DirectiveLina) {
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                self.bump();
                let version_token = *self.current();
                if matches!(
                    version_token.kind,
                    TokenKind::Number | TokenKind::String | TokenKind::Ident
                ) {
                    let span = self.previous_span().join(version_token.span);
                    if version.is_some() {
                        self.report(
                            Diagnostic::new("`%lina` is declared more than once", span)
                                .with_code("LC001")
                                .with_help(
                                    "a module has one language level; keep one `%lina` line",
                                ),
                        );
                    }
                    // The runtime distinguishes quoted levels from bare numbers.
                    version = Some(version_token.text.to_owned());
                    version_span = Some(span);
                    self.bump();
                } else {
                    self.error_here("expected a version after `%lina`");
                }
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::KwOutput) {
                last = LastDeclaration::Output;
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                let start = self.bump().span;
                let format = self.parse_output_format();
                let span = start.join(self.previous_span());
                if output.is_some() {
                    self.report(
                        Diagnostic::new("`output` is declared more than once", span)
                            .with_code("LC001")
                            .with_help("a script writes one output; keep one `output` line"),
                    );
                }
                output = Some(format);
                output_span = Some(span);
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::KwInput) {
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                let input = self.parse_input_decl();
                last = LastDeclaration::Input {
                    format: input.format.is_some() || input.schema_ref.is_some() || !input.typed,
                };
                inputs.push(input);
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::KwType) {
                types.push(self.parse_type_alias_decl(exported));
                last = LastDeclaration::Type;
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::Ident) && self.current().text == "schema" {
                schemas.push(self.parse_schema_decl(exported));
                last = LastDeclaration::Type;
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::KwImport) {
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                imports.push(self.parse_import_decl());
                last = LastDeclaration::Other;
                self.finish_declaration();
                continue;
            }

            if self.at_namespace_decl() {
                if exported {
                    self.error_here("`export` is only valid before `type`, `schema`, or `var`");
                }
                namespaces.push(self.parse_namespace_decl());
                last = LastDeclaration::Other;
                self.finish_declaration();
                continue;
            }

            if self.at(TokenKind::KwVar) {
                let mut var = self.parse_var_decl(exported);
                var.annotations = annotations;
                vars.push(var);
                last = LastDeclaration::Other;
                self.finish_declaration();
                continue;
            }

            if exported {
                self.error_here("expected `type`, `schema`, or `var` after `export`");
            }

            if self.misplaced_continuation(last) {
                last = LastDeclaration::Other;
                continue;
            }

            break;
        }

        self.skip_newlines();
        let separator = self.at(TokenKind::Separator);
        if separator {
            self.bump();
        }
        self.skip_newlines();

        // Declarations without `---` and a body make a library module.
        let declared = version.is_some()
            || !(types.is_empty()
                && schemas.is_empty()
                && inputs.is_empty()
                && imports.is_empty()
                && namespaces.is_empty()
                && annotation_decls.is_empty()
                && vars.is_empty()
                && output.is_none());
        let body = if declared && !separator && self.at(TokenKind::Eof) {
            None
        } else {
            // After declarations, the body follows `---`.
            if declared && !separator {
                self.report_missing_separator();
            }
            let mut body = self.parse_expr();
            // The snippet of an interpolation nests in its string.
            self.too_deep(&mut body);
            Some(body)
        };
        self.skip_newlines();

        if !self.at(TokenKind::Eof) {
            self.error_here("unexpected trailing tokens");
        }

        Module {
            version,
            version_span,
            output,
            output_span,
            types,
            schemas,
            inputs,
            imports,
            namespaces,
            annotation_decls,
            vars,
            body,
        }
    }

    /// A module of one expression and nothing else: the snippet of an
    /// interpolation.
    fn parse_expression_module(&mut self) -> Module {
        self.skip_newlines();
        let mut body = self.parse_expr();
        self.too_deep(&mut body);
        self.skip_newlines();
        if !self.at(TokenKind::Eof) {
            self.error_here("unexpected trailing tokens");
        }
        Module {
            version: None,
            version_span: None,
            output: None,
            output_span: None,
            types: Vec::new(),
            schemas: Vec::new(),
            inputs: Vec::new(),
            imports: Vec::new(),
            namespaces: Vec::new(),
            annotation_decls: Vec::new(),
            vars: Vec::new(),
            body: Some(body),
        }
    }

    /// `annotation Name(…)` at the start of a declaration line. `annotation`
    /// is not a keyword, so a body such as `annotation + 1` stays an
    /// expression.
    fn at_annotation_decl(&self) -> bool {
        self.at(TokenKind::Ident)
            && self.current().text == "annotation"
            && self.nth(1).kind == TokenKind::Ident
            && matches!(
                self.nth(2).kind,
                TokenKind::LParen | TokenKind::Newline | TokenKind::Eof | TokenKind::Separator
            )
    }

    /// `annotation Info(text: String, level: Number = 1)`
    fn parse_annotation_decl(&mut self) -> AnnotationDecl {
        let start = self.bump().span;
        let name = self.bump().text.to_owned();
        let params = if self.at(TokenKind::LParen) {
            self.parse_param_list("expected `)` after the annotation parameters")
        } else {
            Vec::new()
        };
        AnnotationDecl {
            annotations: Vec::new(),
            name,
            params,
            span: start.join(self.previous_span()),
        }
    }

    /// `ns prefix uri` at the start of a declaration line. `ns` is not a
    /// keyword, so an expression such as `ns + 1` stays an expression.
    fn at_namespace_decl(&self) -> bool {
        self.at(TokenKind::Ident)
            && self.current().text == "ns"
            && self.nth(1).kind == TokenKind::Ident
            && !matches!(
                self.nth(2).kind,
                TokenKind::Newline | TokenKind::Eof | TokenKind::Separator
            )
    }

    /// `ns h http://example.com/html` or `ns h "http://example.com/html"`.
    /// An unquoted URI runs to the next whitespace, so the `//` inside it
    /// is not a comment; a comment may follow it.
    #[inline(never)]
    fn parse_namespace_decl(&mut self) -> NamespaceDecl {
        let start = self.bump().span;
        let prefix = self.bump().text.to_owned();
        let mut line = String::new();
        let mut end = self.previous_span();
        while let Some(token) = self.tokens.get(self.cursor) {
            if matches!(
                token.kind,
                TokenKind::Newline | TokenKind::Eof | TokenKind::Separator
            ) {
                break;
            }
            line.push_str(token.text);
            end = token.span;
            self.cursor += 1;
        }
        let line = line.trim();
        let (uri, rest) = if let Some(quoted) = line.strip_prefix('"') {
            let close = quoted
                .char_indices()
                .find(|&(index, ch)| ch == '"' && !line[..index + 1].ends_with('\\'))
                .map(|(index, _)| index + 2)
                .unwrap_or(line.len());
            (unescape_string(&line[..close]), &line[close..])
        } else {
            let close = line.find(char::is_whitespace).unwrap_or(line.len());
            (line[..close].to_owned(), &line[close..])
        };
        let rest = rest.trim();
        let comment = (rest.starts_with("//") || rest.starts_with("/*")).then(|| rest.to_owned());
        if !rest.is_empty() && comment.is_none() {
            self.report(
                Diagnostic::new("expected a line break after the namespace URI", end)
                    .with_code("LP001"),
            );
        }
        if uri.is_empty() {
            self.error_here("expected a namespace URI after the prefix");
        }
        NamespaceDecl {
            prefix,
            uri,
            comment,
            span: start.join(end),
        }
    }

    fn parse_output_format(&mut self) -> String {
        self.parse_format_text()
    }

    fn parse_var_decl(&mut self, exported: bool) -> VarDecl {
        let start = self.bump().span;
        let name = if self.at(TokenKind::Ident) {
            self.bump().text.to_owned()
        } else {
            self.error_here("expected variable name");
            "_error".to_owned()
        };

        let annotation = if self.at(TokenKind::Colon) {
            self.bump();
            Some(self.parse_type_expr())
        } else {
            None
        };

        self.expect(TokenKind::Assign, "expected `=` in variable declaration");
        let value = self.parse_expr_line_end();
        let span = start.join(value.span);

        VarDecl {
            annotations: Vec::new(),
            exported,
            name,
            annotation,
            value,
            span,
        }
    }

    /// `@Name` or `@Name(arg = value, …)` lines before a `var`.
    fn parse_annotations(&mut self) -> Vec<Annotation> {
        let mut annotations = Vec::new();
        while self.at(TokenKind::At) {
            let start = self.bump().span;
            let (name, name_span) = if self.at_word() {
                let token = self.bump();
                (token.text.to_owned(), token.span)
            } else {
                self.error_here("expected an annotation name after `@`");
                ("_error".to_owned(), self.current().span)
            };
            let mut args = Vec::new();
            if self.at(TokenKind::LParen) {
                self.bump();
                self.skip_newlines();
                while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
                    let label = if self.at_word() && self.nth(1).kind == TokenKind::Assign {
                        let token = self.bump();
                        self.bump();
                        Some((token.text.to_owned(), token.span))
                    } else {
                        None
                    };
                    args.push((label, self.parse_expr()));
                    if !self.continue_list(
                        TokenKind::RParen,
                        true,
                        "expected `,` or `)` after the annotation argument",
                    ) {
                        break;
                    }
                }
                self.expect(
                    TokenKind::RParen,
                    "expected `)` after the annotation arguments",
                );
            }
            annotations.push(Annotation {
                name,
                name_span,
                args,
                span: start.join(self.previous_span()),
            });
            self.skip_newlines();
        }
        annotations
    }

    /// `import M from "m"`, `import * from "m"`, `import { a, b as c } from
    /// "m"`, and with an unquoted path `import a, b as c from m`, `import
    /// m::n` and `import m::n as M`. With a quoted path a bare name binds
    /// the module; with an unquoted one it imports that name.
    fn parse_import_decl(&mut self) -> ImportDecl {
        let start = self.bump().span;
        let mut names = Vec::new();
        let mut braced = false;
        // `import lina::core::Strings` or `import lina::core::Strings as S`.
        if self.at(TokenKind::Ident) && self.nth(1).kind == TokenKind::ColonColon {
            let (path, path_span) = self.parse_module_path();
            let mut end = path_span;
            let name = if self.at(TokenKind::KwAs) {
                self.bump();
                if self.at(TokenKind::Ident) {
                    let alias = self.bump();
                    end = alias.span;
                    alias.text.to_owned()
                } else {
                    self.error_here("expected a module alias after `as`");
                    "_error".to_owned()
                }
            } else {
                path.rsplit("::").next().unwrap_or_default().to_owned()
            };
            return ImportDecl {
                name,
                names,
                path,
                quoted: false,
                braced,
                span: start.join(end),
            };
        }
        let name = if self.at(TokenKind::LBrace) {
            // `import { a, b as c } from "m"`: names of the module.
            braced = true;
            self.bump();
            loop {
                self.skip_newlines();
                if self.at(TokenKind::RBrace) {
                    break;
                }
                if !self.at_word() {
                    self.error_here("expected a name to import");
                    break;
                }
                names.push(self.parse_import_name());
                self.skip_newlines();
                if self.at(TokenKind::Comma) {
                    self.bump();
                } else {
                    break;
                }
            }
            self.skip_newlines();
            self.expect(TokenKind::RBrace, "expected `}` after the imported names");
            if names.is_empty() {
                self.error_here("expected a name to import");
                "_error".to_owned()
            } else {
                String::new()
            }
        } else if self.at(TokenKind::Star) {
            self.bump().text.to_owned()
        } else if self.at(TokenKind::Ident) {
            // `import a, b as c from m`: a list of names, read as one when
            // the path turns out to be unquoted.
            let first = self.parse_import_name();
            let list = first.alias.is_some() || self.at(TokenKind::Comma);
            names.push(first);
            while self.at(TokenKind::Comma) {
                self.bump();
                if !self.at_word() {
                    self.error_here("expected a name to import");
                    break;
                }
                names.push(self.parse_import_name());
            }
            if list {
                String::new()
            } else {
                names[0].name.clone()
            }
        } else {
            self.error_here("expected import name");
            "_error".to_owned()
        };

        self.expect(TokenKind::KwFrom, "expected `from` in import declaration");
        let path_token = *self.current();
        let (path, quoted, end) = if self.at(TokenKind::String) {
            self.bump();
            (unescape_string(path_token.text), true, path_token.span)
        } else if self.at(TokenKind::Ident) {
            let (path, span) = self.parse_module_path();
            (path, false, span)
        } else {
            self.error_here("expected an import path: `lina::core::Strings` or a quoted path");
            (String::new(), true, path_token.span)
        };

        // With a quoted path, `import M from "m"` binds the module.
        if quoted && !braced && !name.is_empty() && name != "*" {
            names.clear();
        } else if quoted && !braced && name.is_empty() {
            self.report(
                Diagnostic::new(
                    "a list of names needs braces when the path is quoted",
                    start.join(end),
                )
                .with_code("LP001")
                .with_help(
                    "write `import { a, b } from \"m\"`, or the module path unquoted: `import a, b from lina::core::Strings`",
                ),
            );
        }
        // With an unquoted path, `import a from m` imports the name `a`.
        let name = if !quoted && !braced && name != "*" {
            String::new()
        } else {
            name
        };

        ImportDecl {
            name,
            names,
            path,
            quoted,
            braced,
            span: start.join(end),
        }
    }

    /// `name` or `name as local` in an import.
    fn parse_import_name(&mut self) -> ImportName {
        let token = self.bump();
        let mut name_span = token.span;
        let alias = if self.at(TokenKind::KwAs) {
            self.bump();
            if self.at(TokenKind::Ident) {
                let alias = self.bump();
                name_span = name_span.join(alias.span);
                Some(alias.text.to_owned())
            } else {
                self.error_here("expected a local name after `as`");
                None
            }
        } else {
            None
        };
        ImportName {
            name: token.text.to_owned(),
            alias,
            span: name_span,
        }
    }

    /// `lina::core::Strings`: an unquoted module path, as written.
    fn parse_module_path(&mut self) -> (String, Span) {
        let first = self.bump();
        let (mut path, mut span) = (first.text.to_owned(), first.span);
        while self.at(TokenKind::ColonColon) {
            self.bump();
            if !self.at_word() {
                self.error_here("expected a module name after `::`");
                break;
            }
            let segment = self.bump();
            path.push_str("::");
            path.push_str(segment.text);
            span = span.join(segment.span);
        }
        (path, span)
    }

    fn parse_input_decl(&mut self) -> InputDecl {
        let start = self.bump().span;
        let name = if self.at(TokenKind::Ident) {
            self.bump().text.to_owned()
        } else {
            self.error_here("expected input name");
            "_error".to_owned()
        };

        let mut typed = true;
        let (annotation, schema_ref, format) =
            if self.at(TokenKind::Ident) && self.current().text == "schema" {
                self.bump();
                let (schema_name, span) = self.parse_qualified_name("expected schema name");
                (
                    TypeExpr::new(TypeExprKind::Named(schema_name.clone()), span),
                    Some(schema_name),
                    None,
                )
            } else if self.at(TokenKind::Ident) {
                // `input payload application/json`: a format and no type.
                let format = self.parse_format_text();
                let span = self.previous_span();
                typed = false;
                (TypeExpr::new(TypeExprKind::Any, span), None, Some(format))
            } else {
                self.expect(
                    TokenKind::Colon,
                    "expected `:` or a format in input declaration",
                );
                let annotation = self.parse_type_expr();
                let format = if self.at(TokenKind::Ident) && self.current().text == "format" {
                    self.bump();
                    Some(self.parse_format_text())
                } else {
                    None
                };
                (annotation, None, format)
            };
        let span = start.join(annotation.span);
        InputDecl {
            name,
            annotation,
            typed,
            schema_ref,
            format,
            span: start.join(self.previous_span()).join(span),
        }
    }

    fn parse_schema_decl(&mut self, exported: bool) -> SchemaDecl {
        let start = self.bump().span;
        let name = if self.at(TokenKind::Ident) {
            self.bump().text.to_owned()
        } else {
            self.error_here("expected schema name");
            "_error".to_owned()
        };
        let (target, source_path) = if self.at(TokenKind::Assign) {
            self.bump();
            (self.parse_type_expr(), None)
        } else if self.at(TokenKind::KwFrom) {
            self.bump();
            let path_token = *self.current();
            let path = if self.at(TokenKind::String) {
                self.bump();
                unescape_string(path_token.text)
            } else {
                self.error_here("expected quoted schema path");
                String::new()
            };
            (
                TypeExpr::new(TypeExprKind::Any, path_token.span),
                Some(path),
            )
        } else {
            self.error_here("expected `=` or `from` in schema declaration");
            (TypeExpr::new(TypeExprKind::Any, start), None)
        };
        let format = if self.at(TokenKind::Ident) && self.current().text == "format" {
            self.bump();
            self.parse_format_text()
        } else {
            self.error_here("expected `format` in schema declaration");
            String::new()
        };
        let span = start.join(self.previous_span()).join(target.span);
        SchemaDecl {
            exported,
            name,
            target,
            source_path,
            format,
            span,
        }
    }

    /// The rest of the line as written, such as `application/json` or
    /// `application/json indent=false`; whitespace between tokens becomes
    /// one space.
    fn parse_format_text(&mut self) -> String {
        let mut text = String::new();
        let mut previous_end = None;
        while !self.at_any(&[TokenKind::Newline, TokenKind::Separator, TokenKind::Eof]) {
            let token = self.bump();
            if previous_end.is_some_and(|end| token.span.start > end) {
                text.push(' ');
            }
            previous_end = Some(token.span.end);
            text.push_str(token.text);
        }
        text
    }

    fn parse_type_alias_decl(&mut self, exported: bool) -> TypeAliasDecl {
        let start = self.bump().span;
        let name = if self.at(TokenKind::Ident) {
            self.bump().text.to_owned()
        } else {
            self.error_here("expected type name");
            "_error".to_owned()
        };
        let type_params = if self.at(TokenKind::Lt) {
            self.parse_type_params()
        } else {
            Vec::new()
        };

        self.expect(TokenKind::Assign, "expected `=` in type declaration");
        let target = self.parse_type_expr();
        let span = start.join(target.span);
        TypeAliasDecl {
            exported,
            name,
            type_params,
            target,
            span,
        }
    }

    fn parse_expr_line_end(&mut self) -> Expr {
        let previous = self.newline_depth;
        self.newline_depth = Some(self.bracket_depth);
        let expr = self.parse_expr();
        self.newline_depth = previous;
        expr
    }

    /// A line break ends a declaration value only when the next line starts
    /// another declaration or the body separator. Any other line continues the
    /// value, so long values can be split across lines like the formatter does.
    fn newline_ends_expr(&self) -> bool {
        self.newline_depth == Some(self.bracket_depth) && self.next_line_starts_declaration()
    }

    fn next_line_starts_declaration(&self) -> bool {
        let next = self.tokens[self.cursor..]
            .iter()
            .find(|token| !matches!(token.kind, TokenKind::Newline) && !token.kind.is_trivia());
        match next {
            None => true,
            Some(token) => {
                matches!(
                    token.kind,
                    TokenKind::KwExport
                        | TokenKind::At
                        | TokenKind::DirectiveLina
                        | TokenKind::KwOutput
                        | TokenKind::KwInput
                        | TokenKind::KwType
                        | TokenKind::KwImport
                        | TokenKind::KwVar
                        | TokenKind::Separator
                        | TokenKind::Eof
                ) || (token.kind == TokenKind::Ident
                    && (token.text == "schema" || token.text == "ns" || token.text == "annotation"))
            }
        }
    }

    fn parse_expr(&mut self) -> Expr {
        self.nested(Self::parse_match, |span| Expr::new(ExprKind::Error, span))
    }

    fn parse_match(&mut self) -> Expr {
        self.skip_newlines();
        if !self.at(TokenKind::KwMatch) {
            return self.parse_if();
        }

        let start = self.bump().span;
        self.skip_newlines();
        self.expect(TokenKind::LParen, "expected `(` after `match`");
        let value = self.parse_expr();
        if self.at(TokenKind::Comma) {
            // `match(text, /re/)`: a match expression takes one value.
            self.report(
                Diagnostic::new("expected `)` after match value", self.current().span)
                    .with_code("LP001")
                    .with_primary_label("parser stopped understanding the source here")
                    .with_help(
                        "`match (…)` starts a match expression; call the function infix, \
                         `text match /re/`, or as `lina::Core::match(text, /re/)`",
                    ),
            );
        } else {
            self.expect(TokenKind::RParen, "expected `)` after match value");
        }
        self.skip_newlines();
        self.expect(TokenKind::LBrace, "expected `{` to start match arms");
        self.skip_newlines();

        let mut arms = Vec::new();
        if !self.at(TokenKind::RBrace) && !self.at(TokenKind::Eof) {
            loop {
                let mut pattern = self.parse_pattern();
                // `m matches re ->` and `matches re ->`.
                let regex = match &pattern.kind {
                    PatternKind::Binding(name)
                        if name == "matches"
                            && !matches!(
                                self.current().kind,
                                TokenKind::Arrow | TokenKind::KwIf
                            ) =>
                    {
                        pattern = Pattern::new(PatternKind::Wildcard, pattern.span);
                        Some(self.parse_guard())
                    }
                    PatternKind::Binding(_)
                        if self.at(TokenKind::Ident) && self.current().text == "matches" =>
                    {
                        self.bump();
                        Some(self.parse_guard())
                    }
                    _ => None,
                };
                self.skip_newlines();
                let guard = if self.at(TokenKind::KwIf) {
                    self.bump();
                    Some(self.parse_guard())
                } else {
                    None
                };
                self.skip_newlines();
                self.expect(TokenKind::Arrow, "expected `->` after match pattern");
                let body = self.parse_expr();
                let span = pattern.span.join(body.span);
                arms.push(MatchArm {
                    pattern,
                    guard,
                    regex,
                    body,
                    span,
                });
                if !self.continue_list(
                    TokenKind::RBrace,
                    true,
                    "expected `,` or `}` after match arm",
                ) {
                    break;
                }
            }
        }

        let end = self.expect(TokenKind::RBrace, "expected `}` after match arms");
        Expr::new(
            ExprKind::Match {
                value: Box::new(value),
                arms,
            },
            start.join(end),
        )
    }

    fn parse_if(&mut self) -> Expr {
        self.skip_newlines();
        if !self.at(TokenKind::KwIf) {
            return self.parse_transform();
        }

        // An `else if` chain is parsed in a loop, so its length doesn't count
        // against the nesting limit. It still nests in the tree.
        let mut branches = Vec::new();
        // The depth of the chain built so far: each branch nests the rest.
        let mut depth = 0u32;
        let else_branch = loop {
            let start = self.bump().span;
            self.skip_newlines();
            self.expect(TokenKind::LParen, "expected `(` after `if`");
            let condition = self.parse_expr();
            self.expect(TokenKind::RParen, "expected `)` after if condition");
            let then_branch = self.parse_expr();
            self.expect(
                TokenKind::KwElse,
                "expected `else` in conditional expression",
            );
            depth = depth.max(condition.depth.max(then_branch.depth) + branches.len() as u32) + 1;
            branches.push((start, condition, then_branch));
            self.skip_newlines();
            let mut chain = Expr {
                depth,
                ..Expr::new(ExprKind::Error, start)
            };
            if self.too_deep(&mut chain) {
                break chain;
            }
            if !self.at(TokenKind::KwIf) {
                break self.parse_expr();
            }
        };

        branches.into_iter().rev().fold(
            else_branch,
            |else_branch, (start, condition, then_branch)| {
                let span = start.join(else_branch.span);
                Expr::new(
                    ExprKind::IfElse {
                        condition: Box::new(condition),
                        then_branch: Box::new(then_branch),
                        else_branch: Box::new(else_branch),
                    },
                    span,
                )
            },
        )
    }

    fn parse_transform(&mut self) -> Expr {
        let mut expr = self.parse_update();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            let op = match self.current().kind {
                TokenKind::KwMap => TransformOp::Map,
                TokenKind::KwFlatMap => TransformOp::FlatMap,
                TokenKind::KwFilter => TransformOp::Filter,
                TokenKind::Ident if self.current().text == "some" => TransformOp::Some,
                TokenKind::Ident if self.current().text == "every" => TransformOp::Every,
                TokenKind::Ident if self.current().text == "find" => TransformOp::Find,
                TokenKind::Ident if self.current().text == "takeWhile" => TransformOp::TakeWhile,
                TokenKind::Ident if self.current().text == "dropWhile" => TransformOp::DropWhile,
                TokenKind::Ident if self.current().text == "distinctBy" => TransformOp::DistinctBy,
                TokenKind::KwGroupBy => TransformOp::GroupBy,
                TokenKind::KwOrderBy => TransformOp::OrderBy,
                TokenKind::Ident if self.current().text == "mapObject" => TransformOp::MapObject,
                TokenKind::Ident if self.current().text == "filterObject" => {
                    TransformOp::FilterObject
                }
                TokenKind::Ident if self.infix_call_follows() => {
                    expr = self.parse_infix_call(expr);
                    continue;
                }
                // `text replace /a/ with "b"`, `"abc" match /b/`: without a
                // `{` after them, `with` and `match` call the functions of
                // those names infix.
                TokenKind::KwWith if self.kind_after_current() != Some(TokenKind::LBrace) => {
                    expr = self.parse_infix_call(expr);
                    continue;
                }
                TokenKind::KwMatch if self.infix_match_follows() => {
                    expr = self.parse_infix_call(expr);
                    continue;
                }
                TokenKind::LtTilde => {
                    expr = self.parse_metadata_assignment(expr);
                    continue;
                }
                _ => break,
            };
            let word = self.bump();
            let function = self.parse_operand();
            let span = expr.span.join(function.span);
            // `"banana bread" find "an"`: with a right operand that is no
            // function, `find` is the standard library function, which
            // gives the indexes of the matches. The lowering decides at
            // run time when the parser cannot tell.
            if op == TransformOp::Find && is_literal_operand(&function) {
                expr = Expr::new(
                    ExprKind::InfixCall {
                        left: Box::new(expr),
                        function: word.text.to_owned(),
                        function_span: word.span,
                        right: Box::new(function),
                    },
                    span,
                );
                continue;
            }
            expr = Expr::new(
                ExprKind::Transform {
                    input: Box::new(expr),
                    op,
                    function: Box::new(function),
                },
                span,
            );
        }
        expr
    }

    /// The right operand of a transform or infix call. `(key): value` and
    /// `name: value` without braces make an object of that one field, as
    /// in `o mapObject ($$): $ + 1`.
    fn parse_operand(&mut self) -> Expr {
        self.skip_newlines();
        let start = self.skip_trivia_tokens(self.cursor);
        let colon_after = |index: usize| {
            self.tokens
                .get(self.skip_trivia_tokens(index))
                .is_some_and(|token| token.kind == TokenKind::Colon)
        };
        let dynamic = self.at(TokenKind::LParen)
            && !self.is_lambda_param_list()
            && self.skip_balanced_tokens(start).is_some_and(colon_after);
        let named =
            (self.at_word() || self.at(TokenKind::String)) && self.nth(1).kind == TokenKind::Colon;
        if !dynamic && !named {
            return self.parse_update();
        }
        let key_start = self.current().span;
        let mut field = if dynamic {
            self.bump();
            let key = self.parse_expr();
            self.expect(TokenKind::RParen, "expected `)` after the dynamic key");
            let mut field = ObjectField::new(
                String::new(),
                Expr::new(ExprKind::Error, key_start),
                key_start,
            );
            field.dynamic_key = Some(Box::new(key));
            field
        } else {
            let token = self.bump();
            let key = if token.kind == TokenKind::String {
                unescape_string(token.text)
            } else {
                token.text.to_owned()
            };
            ObjectField::new(key, Expr::new(ExprKind::Error, key_start), key_start)
        };
        self.expect(TokenKind::Colon, "expected `:` after the key");
        let value = self.parse_update();
        field.span = key_start.join(value.span);
        field.value = value;
        let span = field.span;
        Expr::new(ExprKind::BareField(Box::new(field)), span)
    }

    /// At an identifier after an operand: whether it calls a function infix,
    /// as in `xs joinBy ","`. `to` is the range operator, `a to b`.
    #[inline(never)]
    fn infix_call_follows(&self) -> bool {
        if !self.at(TokenKind::Ident) || self.current().text == "to" {
            return false;
        }
        let next = self.nth(1);
        match next.kind {
            TokenKind::Ident
            | TokenKind::Number
            | TokenKind::String
            | TokenKind::Regex
            | TokenKind::Temporal
            | TokenKind::Dollar
            | TokenKind::KwNull
            | TokenKind::KwTrue
            | TokenKind::KwFalse
            | TokenKind::KwMatch
            | TokenKind::KwIf
            | TokenKind::LParen
            | TokenKind::LBracket
            | TokenKind::LBrace
            | TokenKind::Minus
            | TokenKind::Bang => true,
            // `a f\n b`: the operand may start on the next line.
            TokenKind::Newline => {
                let index = self.skip_newline_tokens(self.skip_trivia_tokens(self.cursor) + 1);
                !self.newline_ends_expr()
                    && self.tokens.get(index).is_some_and(|token| {
                        matches!(
                            token.kind,
                            TokenKind::Ident
                                | TokenKind::Number
                                | TokenKind::String
                                | TokenKind::Regex
                                | TokenKind::Temporal
                                | TokenKind::Dollar
                                | TokenKind::KwNull
                                | TokenKind::KwTrue
                                | TokenKind::KwFalse
                                | TokenKind::LParen
                                | TokenKind::LBracket
                                | TokenKind::LBrace
                        )
                    })
            }
            _ => false,
        }
    }

    /// At `match` after an operand: whether it calls the `match` function
    /// infix (`"abc" match /b/`). A `match` on a line of its own, or one
    /// followed by `{` or by `(value) {`, starts a match expression.
    fn infix_match_follows(&self) -> bool {
        let here = self.skip_trivia_tokens(self.cursor);
        let previous = self.tokens[..here]
            .iter()
            .rev()
            .find(|token| !matches!(token.kind, TokenKind::Whitespace | TokenKind::Comment));
        if previous.is_some_and(|token| token.kind == TokenKind::Newline) {
            return false;
        }
        match self.kind_after_current() {
            Some(TokenKind::LBrace) | None => false,
            Some(TokenKind::LParen) => {
                let open = self.skip_newline_tokens(here + 1);
                let close = self.skip_balanced_tokens(open);
                close.is_none_or(|close| {
                    self.kind_at(self.skip_newline_tokens(close)) != Some(TokenKind::LBrace)
                })
            }
            Some(_) => true,
        }
    }

    /// An expression that ends at a top-level `->`.
    fn parse_guard(&mut self) -> Expr {
        let previous = self.guard_depth;
        self.guard_depth = Some(self.bracket_depth);
        let expr = self.parse_expr();
        self.guard_depth = previous;
        expr
    }

    /// At `update`: whether `{` and an update case follow (`.a`, `[`,
    /// `name at`, `(v, i) at`), rather than a call of a function named
    /// `update`.
    #[inline(never)]
    fn update_cases_follow(&self) -> bool {
        if !(self.at(TokenKind::Ident) && self.current().text == "update") {
            return false;
        }
        let brace = self.skip_newline_tokens(self.skip_trivia_tokens(self.cursor) + 1);
        if self.kind_at(brace) != Some(TokenKind::LBrace) {
            return false;
        }
        let index = self.skip_newline_tokens(brace + 1);
        let Some(first) = self.tokens.get(index) else {
            return false;
        };
        match first.kind {
            // `..name` is no update path, but reads as a case to say so.
            TokenKind::Dot | TokenKind::DotDot | TokenKind::LBracket | TokenKind::LParen => true,
            TokenKind::Ident => {
                let next = self.skip_newline_tokens(self.skip_trivia_tokens(index + 1));
                self.tokens
                    .get(next)
                    .is_some_and(|token| token.kind == TokenKind::Ident && token.text == "at")
            }
            _ => false,
        }
    }

    #[inline(never)]
    fn parse_update_cases(&mut self, object: Expr) -> Expr {
        self.bump();
        self.skip_newlines();
        self.expect(TokenKind::LBrace, "expected `{` after `update`");
        let mut cases = Vec::new();
        self.skip_newlines();
        while !self.at_any(&[TokenKind::RBrace, TokenKind::Eof]) {
            let start = self.current().span;
            let mut binding = None;
            let mut index_binding = None;
            if self.at(TokenKind::LParen) {
                self.bump();
                if self.at(TokenKind::Ident) {
                    binding = Some(self.bump().text.to_owned());
                } else {
                    self.error_here("expected the value binding");
                }
                self.expect(
                    TokenKind::Comma,
                    "expected `,` between the value and index bindings",
                );
                if self.at(TokenKind::Ident) {
                    index_binding = Some(self.bump().text.to_owned());
                } else {
                    self.error_here("expected the index binding");
                }
                self.expect(TokenKind::RParen, "expected `)` after the bindings");
                self.bump_at();
            } else if self.at(TokenKind::Ident) {
                binding = Some(self.bump().text.to_owned());
                self.bump_at();
            }
            let path = self.parse_update_steps();
            let create = self.at(TokenKind::Bang) && {
                self.bump();
                true
            };
            self.skip_newlines();
            let condition = if self.at(TokenKind::KwIf) {
                self.bump();
                Some(self.parse_guard())
            } else {
                None
            };
            self.skip_newlines();
            self.expect(TokenKind::Arrow, "expected `->` after the update path");
            let value = self.parse_expr();
            let span = start.join(value.span);
            cases.push(UpdateCase {
                binding,
                index_binding,
                path,
                create,
                condition,
                value,
                span,
            });
            if !self.continue_list(
                TokenKind::RBrace,
                true,
                "expected `,` or `}` after an update case",
            ) {
                break;
            }
        }
        let end = self.expect(TokenKind::RBrace, "expected `}` after the update cases");
        let span = object.span.join(end);
        Expr::new(
            ExprKind::UpdateCases {
                object: Box::new(object),
                cases,
            },
            span,
        )
    }

    fn bump_at(&mut self) {
        if self.at(TokenKind::Ident) && self.current().text == "at" {
            self.bump();
        } else {
            self.error_here("expected `at` after the binding");
        }
    }

    #[inline(never)]
    fn parse_update_steps(&mut self) -> Vec<UpdateStep> {
        let mut steps = Vec::new();
        loop {
            if self.at(TokenKind::Dot) {
                self.bump();
                if self.at(TokenKind::At) {
                    self.bump();
                    steps.push(UpdateStep::Attribute(
                        self.parse_selector_property("expected an attribute name", false),
                    ));
                } else if self.at(TokenKind::Star) {
                    self.bump();
                    steps.push(UpdateStep::MultiField(
                        self.parse_selector_property("expected a name after `.*`", false),
                    ));
                } else {
                    steps.push(UpdateStep::Field(
                        self.parse_selector_property("expected a name after `.`", false),
                    ));
                }
            } else if self.at(TokenKind::LBracket) {
                self.bump();
                if self.at(TokenKind::Star) && self.nth(1).kind == TokenKind::RBracket {
                    self.bump();
                    steps.push(UpdateStep::All);
                } else if self.at(TokenKind::Question) {
                    self.bump();
                    steps.push(UpdateStep::Filter(self.parse_expr()));
                } else {
                    steps.push(UpdateStep::Index(self.parse_expr()));
                }
                self.expect(TokenKind::RBracket, "expected `]` in the update path");
            } else if self.at(TokenKind::DotDot) {
                // A path names one place; `..` would name many at any depth.
                self.report(
                    Diagnostic::new(
                        "descendant selectors cannot be used in update paths",
                        self.current().span,
                    )
                    .with_code("LC008")
                    .with_help("name the path from the top, such as `.order.items[*].price`"),
                );
                break;
            } else {
                break;
            }
        }
        if steps.is_empty() {
            self.error_here("expected an update path such as `.name` or `[0]`");
        }
        steps
    }

    fn parse_update(&mut self) -> Expr {
        let mut expr = self.parse_default();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            if self.update_cases_follow() {
                expr = self.parse_update_cases(expr);
                continue;
            }
            if !self.at(TokenKind::KwWith) || self.kind_after_current() != Some(TokenKind::LBrace) {
                break;
            }
            self.bump();
            self.skip_newlines();
            let fields = self.parse_update_fields();
            let end = fields.last().map(|field| field.span).unwrap_or(expr.span);
            let start = expr.span;
            expr = Expr::new(
                ExprKind::Update {
                    object: Box::new(expr),
                    fields,
                },
                start.join(end),
            );
            // `x with {…} ?? fallback`: the fallback applies to the update.
            self.skip_newlines();
            while matches!(
                self.current().kind,
                TokenKind::QuestionQuestion | TokenKind::KwDefault
            ) {
                self.bump();
                let right = self.parse_default();
                let span = expr.span.join(right.span);
                expr = Expr::new(
                    ExprKind::Binary {
                        left: Box::new(expr),
                        op: BinaryOp::NullishCoalesce,
                        right: Box::new(right),
                    },
                    span,
                );
                self.skip_newlines();
            }
        }
        expr
    }

    fn parse_default(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_nullish,
            &[TokenKind::KwDefault],
            &[BinaryOp::NullishCoalesce],
        )
    }

    fn parse_nullish(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_logical_or,
            &[TokenKind::QuestionQuestion],
            &[BinaryOp::NullishCoalesce],
        )
    }

    fn parse_logical_or(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_logical_and,
            &[TokenKind::OrOr],
            &[BinaryOp::Or],
        )
    }

    fn parse_logical_and(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_equality,
            &[TokenKind::AndAnd],
            &[BinaryOp::And],
        )
    }

    fn parse_equality(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_comparison,
            &[TokenKind::EqEq, TokenKind::BangEq, TokenKind::TildeEq],
            &[BinaryOp::Equal, BinaryOp::NotEqual, BinaryOp::Similar],
        )
    }

    /// `<`, `<=`, `>`, `>=` and `value is Type`, one level, left to right.
    fn parse_comparison(&mut self) -> Expr {
        let mut expr = self.parse_additive();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            expr = match self.current().kind {
                TokenKind::Lt | TokenKind::LtEq | TokenKind::Gt | TokenKind::GtEq => {
                    self.parse_comparison_operand(expr)
                }
                TokenKind::Ident if self.is_operator_follows() => self.parse_is(expr),
                TokenKind::Ident if self.current().text == "to" => self.parse_range(expr),
                _ => break,
            };
        }
        expr
    }

    /// `start to end`, at `to`: a Range, at the level of the comparisons.
    /// It is a call of `to`, as `[a to b]` in a selector is.
    #[inline(never)]
    fn parse_range(&mut self, start: Expr) -> Expr {
        let function = self.bump();
        let end = self.parse_additive();
        let span = start.span.join(end.span);
        Expr::new(
            ExprKind::InfixCall {
                left: Box::new(start),
                function: function.text.to_owned(),
                function_span: function.span,
                right: Box::new(end),
            },
            span,
        )
    }

    #[inline(never)]
    fn parse_comparison_operand(&mut self, left: Expr) -> Expr {
        let op = match self.bump().kind {
            TokenKind::Lt => BinaryOp::Less,
            TokenKind::LtEq => BinaryOp::LessEq,
            TokenKind::Gt => BinaryOp::Greater,
            _ => BinaryOp::GreaterEq,
        };
        let right = self.parse_additive();
        let span = left.span.join(right.span);
        Expr::new(
            ExprKind::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            },
            span,
        )
    }

    /// `value is Type`, at `is`.
    #[inline(never)]
    fn parse_is(&mut self, value: Expr) -> Expr {
        self.bump();
        let ty = self.parse_type_expr();
        let span = value.span.join(ty.span);
        Expr::new(
            ExprKind::Is {
                expr: Box::new(value),
                ty,
            },
            span,
        )
    }

    /// At `is`: whether a type follows, so that `is` is the type test
    /// rather than an infix call of a function named `is`. A type starts
    /// with an upper-case name, `module.Type`, a literal, `{` or `(`. Line
    /// breaks after `is` are whitespace, as everywhere in an expression.
    #[inline(never)]
    fn is_operator_follows(&self) -> bool {
        if !(self.at(TokenKind::Ident) && self.current().text == "is") {
            return false;
        }
        let first = self.skip_newline_tokens(self.skip_trivia_tokens(self.cursor) + 1);
        let last_index = self.tokens.len() - 1;
        let token = |offset: usize| {
            let mut index = first.min(last_index);
            for _ in 0..offset {
                index = self.skip_trivia_tokens((index + 1).min(last_index));
            }
            &self.tokens[index]
        };
        let next = token(0);
        match next.kind {
            TokenKind::Ident => {
                let upper = |text: &str| text.starts_with(|ch: char| ch.is_ascii_uppercase());
                // `module::Type` (or `lina::core::Module::Type`): the last
                // segment names the type.
                let mut last = 0;
                while token(last + 1).kind == TokenKind::ColonColon
                    && token(last + 2).kind.is_word()
                {
                    last += 2;
                }
                upper(next.text)
                    || (last > 0 && upper(token(last).text))
                    || (token(1).kind == TokenKind::Dot && upper(token(2).text))
            }
            // `x is null` is the type test, whose type reports that
            // `null` is not a type, not a call of a function `is`.
            TokenKind::String
            | TokenKind::Number
            | TokenKind::KwTrue
            | TokenKind::KwFalse
            | TokenKind::KwNull
            | TokenKind::LBrace
            | TokenKind::LParen => true,
            // `x is -1`: a negative literal type.
            TokenKind::Minus => {
                let number = token(1);
                number.kind == TokenKind::Number && number.span.start == next.span.end
            }
            _ => false,
        }
    }

    fn parse_additive(&mut self) -> Expr {
        let ops = [
            (TokenKind::PlusPlus, BinaryOp::Merge),
            (TokenKind::MinusMinus, BinaryOp::ObjectSubtract),
            (TokenKind::Plus, BinaryOp::Add),
            (TokenKind::Minus, BinaryOp::Subtract),
        ];
        let mut expr = self.parse_multiplicative();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            // `dt >> "UTC"` (a time zone shift) and `<<`: two adjacent
            // `>` or `<`, at the level of `+`.
            if let Some(name) = self.shift_operator() {
                expr = self.parse_shift(expr, name);
                continue;
            }
            let Some(op) = ops
                .iter()
                .find(|(kind, _)| *kind == self.current().kind)
                .map(|(_, op)| *op)
            else {
                break;
            };
            self.bump();
            let right = self.parse_multiplicative();
            let span = expr.span.join(right.span);
            expr = Expr::new(
                ExprKind::Binary {
                    left: Box::new(expr),
                    op,
                    right: Box::new(right),
                },
                span,
            );
        }
        expr
    }

    // Out of line, as the other helpers on the expression path: the
    // parser recurses once per nesting level, so its frames stay small.
    #[inline(never)]
    fn parse_shift(&mut self, left: Expr, name: &str) -> Expr {
        let first = self.bump();
        let second = self.bump();
        let right = self.parse_multiplicative();
        let span = left.span.join(right.span);
        Expr::new(
            ExprKind::InfixCall {
                left: Box::new(left),
                function: name.to_owned(),
                function_span: first.span.join(second.span),
                right: Box::new(right),
            },
            span,
        )
    }

    #[inline(never)]
    fn parse_infix_call(&mut self, left: Expr) -> Expr {
        let function = self.bump();
        let right = self.parse_operand();
        let span = left.span.join(right.span);
        Expr::new(
            ExprKind::InfixCall {
                left: Box::new(left),
                function: function.text.to_owned(),
                function_span: function.span,
                right: Box::new(right),
            },
            span,
        )
    }

    /// `value <~ metadata`, at the `<~`: the right operand is parsed as
    /// that of an infix call.
    #[inline(never)]
    fn parse_metadata_assignment(&mut self, value: Expr) -> Expr {
        self.bump();
        let metadata = self.parse_update();
        let span = value.span.join(metadata.span);
        Expr::new(
            ExprKind::Metadata {
                value: Box::new(value),
                metadata: Box::new(metadata),
            },
            span,
        )
    }

    /// `>>` or `<<` at the cursor: two `>` or `<` with nothing between them.
    fn shift_operator(&self) -> Option<&'static str> {
        let (first, second) = (self.nth(0), self.nth(1));
        if first.span.end != second.span.start {
            return None;
        }
        match (first.kind, second.kind) {
            (TokenKind::Gt, TokenKind::Gt) => Some(">>"),
            (TokenKind::Lt, TokenKind::Lt) => Some("<<"),
            _ => None,
        }
    }

    fn parse_multiplicative(&mut self) -> Expr {
        self.parse_binary(
            Parser::parse_unary,
            &[TokenKind::Star, TokenKind::Slash, TokenKind::Percent],
            &[BinaryOp::Multiply, BinaryOp::Divide, BinaryOp::Remainder],
        )
    }

    fn parse_binary(
        &mut self,
        next: fn(&mut Self) -> Expr,
        tokens: &[TokenKind],
        ops: &[BinaryOp],
    ) -> Expr {
        let mut expr = next(self);
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            let Some(index) = tokens.iter().position(|kind| *kind == self.current().kind) else {
                break;
            };
            let _operator = self.bump();
            let right = next(self);
            let span = expr.span.join(right.span);
            expr = Expr::new(
                ExprKind::Binary {
                    left: Box::new(expr),
                    op: ops[index],
                    right: Box::new(right),
                },
                span,
            );
        }
        expr
    }

    fn parse_unary(&mut self) -> Expr {
        self.skip_newlines();
        let op = match self.current().kind {
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::Minus => Some(UnaryOp::Negate),
            _ => None,
        };

        if let Some(op) = op {
            let start = self.bump().span;
            let expr = self.nested(Self::parse_unary, |span| Expr::new(ExprKind::Error, span));
            let span = start.join(expr.span);
            return Expr::new(
                ExprKind::Unary {
                    op,
                    expr: Box::new(expr),
                },
                span,
            );
        }

        self.parse_as()
    }

    fn parse_as(&mut self) -> Expr {
        let mut expr = self.parse_postfix();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            if !self.at(TokenKind::KwAs) {
                break;
            }
            self.bump();
            let blocked = std::mem::replace(&mut self.type_metadata_blocked, true);
            let ty = self.parse_type_expr();
            self.type_metadata_blocked = blocked;
            let mut span = expr.span.join(ty.span);
            // `{` right after the type, on the same line, starts options.
            let options = if self
                .tokens
                .get(self.skip_trivia_tokens(self.cursor))
                .is_some_and(|token| token.kind == TokenKind::LBrace)
            {
                let options = self.parse_object();
                span = span.join(options.span);
                Some(Box::new(options))
            } else {
                None
            };
            expr = Expr::new(
                ExprKind::As {
                    expr: Box::new(expr),
                    ty,
                    options,
                },
                span,
            );
        }
        expr
    }

    fn parse_postfix(&mut self) -> Expr {
        let mut expr = self.parse_primary();
        loop {
            if self.too_deep(&mut expr) {
                break;
            }
            self.skip_newlines();
            if self.at(TokenKind::DotDot) {
                let dots = self.bump().span;
                expr = self.parse_descendant_selector(expr, dots);
                continue;
            }

            if self.at(TokenKind::Dot) || self.at(TokenKind::QuestionDot) {
                let optional = self.at(TokenKind::QuestionDot);
                self.bump();
                expr = self.parse_dot_selector(expr, optional);
                continue;
            }

            if self.at(TokenKind::LBracket) {
                self.bump();
                let next_kind = self.next_non_trivia_kind();
                // `[(name)]` is a dynamic selector; `[(a) + 1]` and
                // `[(-1) to 0]` are an index and a range.
                if (self.at(TokenKind::LParen) && self.paren_closes_bracket())
                    || ((self.at(TokenKind::Star)
                        || self.at(TokenKind::Ampersand)
                        || self.at(TokenKind::At))
                        && next_kind == Some(TokenKind::LParen))
                {
                    let selector_kind = if self.at(TokenKind::Star) {
                        self.bump();
                        1
                    } else if self.at(TokenKind::At) {
                        self.bump();
                        2
                    } else if self.at(TokenKind::Ampersand) {
                        self.bump();
                        3
                    } else {
                        0
                    };
                    self.expect(TokenKind::LParen, "expected `(` in dynamic selector");
                    let selector = self.parse_expr();
                    self.expect(TokenKind::RParen, "expected `)` after dynamic selector");
                    let end =
                        self.expect(TokenKind::RBracket, "expected `]` after dynamic selector");
                    let expr_span = expr.span;
                    expr = Expr::new(
                        match selector_kind {
                            1 => ExprKind::DynamicMultiSelect {
                                object: Box::new(expr),
                                selector: Box::new(selector),
                            },
                            2 => ExprKind::DynamicAttributeSelect {
                                object: Box::new(expr),
                                selector: Box::new(selector),
                            },
                            3 => ExprKind::DynamicKeyValueSelect {
                                object: Box::new(expr),
                                selector: Box::new(selector),
                            },
                            _ => ExprKind::DynamicSelect {
                                object: Box::new(expr),
                                selector: Box::new(selector),
                            },
                        },
                        expr_span.join(end),
                    );
                    continue;
                }
                if self.at(TokenKind::Question) {
                    self.bump();
                    let predicate = self.parse_expr();
                    let end =
                        self.expect(TokenKind::RBracket, "expected `]` after filter selector");
                    let expr_span = expr.span;
                    expr = Expr::new(
                        ExprKind::FilterSelect {
                            object: Box::new(expr),
                            predicate: Box::new(predicate),
                        },
                        expr_span.join(end),
                    );
                    continue;
                }
                let start = self.parse_expr();
                // `[a to b]`: the range expression, kept as a range
                // selector.
                if matches!(&start.kind, ExprKind::InfixCall { function, .. } if function == "to")
                    && let ExprKind::InfixCall {
                        left: start,
                        right: end_expr,
                        ..
                    } = start.kind
                {
                    let end = self.expect(TokenKind::RBracket, "expected `]` after range selector");
                    let expr_span = expr.span;
                    expr = Expr::new(
                        ExprKind::RangeIndex {
                            object: Box::new(expr),
                            start,
                            end: end_expr,
                        },
                        expr_span.join(end),
                    );
                    continue;
                }
                let index = start;
                let end = self.expect(TokenKind::RBracket, "expected `]` after index expression");
                let expr_span = expr.span;
                expr = Expr::new(
                    ExprKind::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    },
                    expr_span.join(end),
                );
                continue;
            }

            if self.at(TokenKind::Question) {
                let end = self.bump().span;
                let expr_span = expr.span;
                expr = Expr::new(
                    ExprKind::Present {
                        object: Box::new(expr),
                    },
                    expr_span.join(end),
                );
                continue;
            }

            if self.at(TokenKind::Bang) {
                let end = self.bump().span;
                let expr_span = expr.span;
                expr = Expr::new(
                    ExprKind::AssertPresent {
                        object: Box::new(expr),
                    },
                    expr_span.join(end),
                );
                continue;
            }

            if self.at(TokenKind::LParen) {
                let args = self.parse_argument_list();
                let end = self.previous_span();
                let expr_span = expr.span;
                expr = Expr::new(
                    ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                    },
                    expr_span.join(end),
                );
                continue;
            }

            break;
        }
        expr
    }

    /// After `..`: `..name`, `..*name`, `..*`, or a selector applied to
    /// every descendant: `..@id`, `..^class`,
    /// `..&k`, `..#` (a bare `..` with the selector after it).
    #[inline(never)]
    fn parse_descendant_selector(&mut self, object: Expr, dots: Span) -> Expr {
        let adjacent = self.current().span.start == dots.end;
        let span = object.span;
        let applies_to_all = adjacent
            && (self.at_any(&[TokenKind::At, TokenKind::Caret, TokenKind::Ampersand])
                || (self.at(TokenKind::Hash) && !self.word_or_string_adjacent_after_current()));
        if applies_to_all {
            let all = Expr::new(
                ExprKind::DescendantSelect {
                    object: Box::new(object),
                    property: String::new(),
                },
                span.join(dots),
            );
            return self.parse_dot_selector(all, false);
        }
        let property = if self.at(TokenKind::Star) {
            let star = self.bump();
            // `..*name`: every value with the name, at any depth.
            if star.span.end == self.current().span.start
                && (self.at_word() || self.at(TokenKind::String) || self.at(TokenKind::Hash))
            {
                format!(
                    "*{}",
                    self.parse_selector_property("expected property name after `..*`", false)
                )
            } else {
                "*".to_owned()
            }
        } else {
            self.parse_selector_property(
                "expected property name or `*` after descendant selector",
                false,
            )
        };
        let end = self.previous_span();
        Expr::new(
            ExprKind::DescendantSelect {
                object: Box::new(object),
                property,
            },
            span.join(end),
        )
    }

    /// Whether a word or a string directly follows the current token, as in
    /// `#name`.
    fn word_or_string_adjacent_after_current(&self) -> bool {
        let next = self.nth(1);
        next.span.start == self.current().span.end
            && (next.kind.is_word() || next.kind == TokenKind::String)
    }

    /// After `.` or `?.`: `name`, `*name`, `*`, `*@name`, `@name`, `@`,
    /// `^name`, `&name` or `#` (the namespace selector).
    #[inline(never)]
    fn parse_dot_selector(&mut self, expr: Expr, optional: bool) -> Expr {
        let expr_span = expr.span;
        // `x.` at the end of a line: the name follows on the next. Without
        // one, the error stays at the end of this line.
        if self
            .kind_after_current()
            .is_some_and(|kind| kind.is_word() || kind == TokenKind::String)
        {
            self.skip_newlines();
        }
        if !optional && self.at(TokenKind::Star) {
            let star = self.bump();
            // The name follows `*` directly: in `x.* default [0]` the word
            // after the space is the operator.
            let adjacent = star.span.end == self.current().span.start;
            let property = if adjacent && self.at(TokenKind::At) {
                // `.*@name`: the attribute of every value; `.*@` alone,
                // all their attributes.
                let at = self.bump();
                if at.span.end == self.current().span.start
                    && (self.at_word() || self.at(TokenKind::String))
                {
                    format!(
                        "@{}",
                        self.parse_selector_property("expected attribute name after `.*@`", false)
                    )
                } else {
                    "@".to_owned()
                }
            } else if adjacent
                && (self.at_word() || self.at(TokenKind::String) || self.at(TokenKind::Hash))
            {
                self.parse_selector_property("expected property name after selector", false)
            } else {
                "*".to_owned()
            };
            let end = self.previous_span();
            return Expr::new(
                ExprKind::ImmediateSelect {
                    object: Box::new(expr),
                    property,
                },
                expr_span.join(end),
            );
        }
        if self.at(TokenKind::At) {
            let at = self.bump();
            let end = self.previous_span();
            if at.span.end == self.current().span.start
                && (self.at_word() || self.at(TokenKind::String) || self.at(TokenKind::Hash))
            {
                let property = format!(
                    "@{}",
                    self.parse_selector_property(
                        "expected attribute name after attribute selector",
                        false
                    )
                );
                let end = self.previous_span();
                return Expr::new(
                    ExprKind::Member {
                        object: Box::new(expr),
                        property,
                        optional,
                    },
                    expr_span.join(end),
                );
            }
            return Expr::new(
                ExprKind::Attributes {
                    object: Box::new(expr),
                    optional,
                },
                expr_span.join(end),
            );
        }
        if !optional && self.at(TokenKind::Caret) {
            return self.parse_metadata_selector(expr);
        }
        if !optional && self.at(TokenKind::Ampersand) {
            self.bump();
            let property = self
                .parse_selector_property("expected property name after key-value selector", false);
            let end = self.previous_span();
            return Expr::new(
                ExprKind::ImmediateKeyValueSelect {
                    object: Box::new(expr),
                    property,
                },
                expr_span.join(end),
            );
        }
        // `.#` without a name after it: the namespace of the value's key.
        if self.at(TokenKind::Hash) && !self.word_or_string_adjacent_after_current() {
            let end = self.bump().span;
            return Expr::new(
                ExprKind::Member {
                    object: Box::new(expr),
                    property: "#".to_owned(),
                    optional,
                },
                expr_span.join(end),
            );
        }
        let property = self.parse_selector_property("expected property name after selector", false);
        let end = self.previous_span();
        Expr::new(
            ExprKind::Member {
                object: Box::new(expr),
                property,
                optional,
            },
            expr_span.join(end),
        )
    }

    /// `.^` or `.^name`, at the `^`. The name, a word or a string, must
    /// follow the `^` directly, so `x.^ map f` selects all metadata and
    /// maps over it.
    #[inline(never)]
    fn parse_metadata_selector(&mut self, object: Expr) -> Expr {
        let caret = self.bump();
        let adjacent = self.current().span.start == caret.span.end;
        let name = if adjacent && self.at_word() {
            Some(self.bump().text.to_owned())
        } else if adjacent && self.at(TokenKind::String) {
            Some(unescape_string(self.bump().text))
        } else {
            None
        };
        let span = object.span.join(self.previous_span());
        Expr::new(
            ExprKind::MetadataSelect {
                object: Box::new(object),
                name,
            },
            span,
        )
    }

    /// At `(` after `[`: whether its `)` is followed by the `]`.
    fn paren_closes_bracket(&self) -> bool {
        let mut index = self.skip_trivia_tokens(self.cursor);
        let mut depth = 0usize;
        while let Some(token) = self.tokens.get(index) {
            match token.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        let next = self.skip_newline_tokens(self.skip_trivia_tokens(index + 1));
                        return self
                            .tokens
                            .get(next)
                            .is_some_and(|token| token.kind == TokenKind::RBracket);
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            index += 1;
        }
        false
    }

    fn parse_argument_list(&mut self) -> Vec<Expr> {
        self.expect(TokenKind::LParen, "expected `(`");
        let mut args = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RParen) {
            self.bump();
            return args;
        }

        loop {
            args.push(self.parse_expr());
            if !self.continue_list(
                TokenKind::RParen,
                false,
                "expected `,` or `)` after argument",
            ) {
                break;
            }
        }

        self.expect(TokenKind::RParen, "expected `)` after arguments");
        args
    }

    fn parse_selector_property(&mut self, error_message: &str, allow_star: bool) -> String {
        if allow_star && self.at(TokenKind::Star) {
            return self.bump().text.to_owned();
        }
        // A quoted name is taken literally: `."a#b"` and `."@id"` are
        // field names (see `quote_selector_name`).
        let property = if self.at(TokenKind::Hash) {
            self.bump();
            if self.at_word() {
                format!("#{}", self.bump().text)
            } else if self.at(TokenKind::String) {
                let token = self.bump();
                format!("#{}", quote_selector_name(&unescape_string(token.text)))
            } else {
                self.error_here("expected local name after default namespace selector `#`");
                "#_error".to_owned()
            }
        } else if self.at_word() {
            self.bump().text.to_owned()
        } else if self.at(TokenKind::String) {
            let token = self.bump();
            return quote_selector_name(&unescape_string(token.text));
        } else {
            self.error_here(error_message);
            return "_error".to_owned();
        };
        if self.at(TokenKind::Hash) && !property.starts_with('#') {
            self.bump();
            if self.at_word() {
                format!("{property}#{}", self.bump().text)
            } else if self.at(TokenKind::String) {
                let token = self.bump();
                format!(
                    "{property}#{}",
                    quote_selector_name(&unescape_string(token.text))
                )
            } else {
                self.error_here("expected local name after namespace selector `#`");
                format!("{property}#_error")
            }
        } else {
            property
        }
    }

    fn string_literal(&self, token: Token<'_>) -> StringLiteral {
        let style = string_style(token.text);
        match self.parent {
            Some(parent) => parent.nested(
                style,
                token.span.start - parent.span.start,
                token.text.len(),
            ),
            None => StringLiteral::new(style, token.text, token.span.start),
        }
    }

    fn parse_primary(&mut self) -> Expr {
        self.skip_newlines();

        let in_guard = self.guard_depth == Some(self.bracket_depth);
        if !in_guard && self.at(TokenKind::Ident) && self.nth(1).kind == TokenKind::Arrow {
            return self.parse_single_param_lambda();
        }

        if !in_guard && self.at(TokenKind::LParen) && self.is_lambda_param_list() {
            return self.parse_paren_lambda();
        }

        // `<T>(x: T): T -> x`: a lambda with type parameters.
        if self.at(TokenKind::Lt) {
            return self.parse_generic_lambda();
        }

        // `do {` starts a block; `do` alone is still a name.
        if self.at(TokenKind::Ident)
            && self.current().text == "do"
            && self.nth(1).kind == TokenKind::LBrace
        {
            return self.parse_do_block();
        }

        let token = *self.current();
        match token.kind {
            TokenKind::KwNull => {
                self.bump();
                Expr::new(ExprKind::Null, token.span)
            }
            TokenKind::KwTrue => {
                self.bump();
                Expr::new(ExprKind::Bool(true), token.span)
            }
            TokenKind::KwFalse => {
                self.bump();
                Expr::new(ExprKind::Bool(false), token.span)
            }
            TokenKind::Number => {
                self.bump();
                let value = self.number_literal(token.text, token.span);
                Expr::new(ExprKind::Number(value), token.span)
            }
            TokenKind::String => {
                self.bump();
                Expr::new(ExprKind::String(self.string_literal(token)), token.span)
            }
            // `Strings::camelize`, `lina::core::Strings::camelize`: a name of
            // a module, kept as written.
            TokenKind::Ident if self.nth(1).kind == TokenKind::ColonColon => {
                self.bump();
                let (mut name, mut span) = (token.text.to_owned(), token.span);
                while self.at(TokenKind::ColonColon) {
                    self.bump();
                    if !self.at_word() {
                        self.error_here("expected a name after `::`");
                        break;
                    }
                    let segment = self.bump();
                    name.push_str("::");
                    name.push_str(segment.text);
                    span = span.join(segment.span);
                }
                Expr::new(ExprKind::Identifier(name), span)
            }
            TokenKind::Ident | TokenKind::Dollar => {
                self.bump();
                Expr::new(ExprKind::Identifier(token.text.to_owned()), token.span)
            }
            // `map(xs, f)`: a transform keyword before `(` is a prefix call
            // of the function of that name.
            TokenKind::KwMap
            | TokenKind::KwFlatMap
            | TokenKind::KwFilter
            | TokenKind::KwGroupBy
            | TokenKind::KwOrderBy
                if self.nth(1).kind == TokenKind::LParen =>
            {
                self.bump();
                Expr::new(ExprKind::Identifier(token.text.to_owned()), token.span)
            }
            // `|2024-01-15|`: the text between the bars, checked when
            // lowering.
            TokenKind::Temporal => {
                self.bump();
                let text = token.text;
                let inner = text
                    .strip_prefix('|')
                    .and_then(|rest| rest.strip_suffix('|'))
                    .unwrap_or_else(|| text.trim_start_matches('|'));
                Expr::new(ExprKind::Temporal(inner.to_owned()), token.span)
            }
            // `/[0-9]+/`: the pattern, with `\/` read as `/`.
            TokenKind::Regex => {
                self.bump();
                let text = token.text;
                let inner = text
                    .strip_prefix('/')
                    .and_then(|rest| rest.strip_suffix('/'))
                    .unwrap_or("");
                Expr::new(ExprKind::Regex(inner.replace("\\/", "/")), token.span)
            }
            TokenKind::LBracket => self.parse_array(),
            TokenKind::LBrace => self.parse_object(),
            TokenKind::LParen => {
                let start = self.bump().span;
                let expr = self.parse_expr();
                let end = self.expect(TokenKind::RParen, "expected `)`");
                let span = start.join(end);
                // `(a.b)[0]`, `(a.b)..c`: the parentheses
                // end null-safe navigation; the selection is a value of its
                // own.
                let next = self.skip_newline_tokens(self.skip_trivia_tokens(self.cursor));
                if is_selection(&expr)
                    && matches!(
                        self.kind_at(next),
                        Some(TokenKind::LBracket | TokenKind::DotDot)
                    )
                {
                    return Expr::new(ExprKind::Group(Box::new(expr)), span);
                }
                Expr::new(expr.kind, span)
            }
            TokenKind::KwWith if self.kind_after_current() == Some(TokenKind::LParen) => {
                // `with(replace(text, /a/), "b")`: `with` is called infix.
                self.report(
                    Diagnostic::new("expected expression, found `with`", token.span)
                        .with_code("LP001")
                        .with_primary_label("parser stopped understanding the source here")
                        .with_help(
                            "`with` is called infix, `text replace /a/ with \"b\"`, \
                             or as `lina::Core::with(…)`",
                        ),
                );
                self.skip_unexpected();
                Expr::new(ExprKind::Error, token.span)
            }
            _ => {
                self.error_here(format!(
                    "expected expression, found {}",
                    token.kind.described()
                ));
                self.skip_unexpected();
                Expr::new(ExprKind::Error, token.span)
            }
        }
    }

    /// `do { declarations --- body }`: `var`, `type`, `import` and `ns`
    /// declarations visible only in the block. Each declaration ends at a
    /// line break, as in the header.
    #[inline(never)]
    fn parse_do_block(&mut self) -> Expr {
        let start = self.bump().span;
        self.bump();
        let mut block = DoBlock {
            types: Vec::new(),
            imports: Vec::new(),
            namespaces: Vec::new(),
            vars: Vec::new(),
            body: Expr::new(ExprKind::Error, start),
        };
        self.skip_newlines();
        loop {
            let annotations = self.parse_annotations();
            if !annotations.is_empty() && !self.at(TokenKind::KwVar) {
                self.error_here("expected `var` after the annotation");
            }
            match self.current().kind {
                TokenKind::KwVar => {
                    let mut var = self.parse_var_decl(false);
                    var.annotations = annotations;
                    block.vars.push(var);
                }
                TokenKind::KwType => {
                    let alias = self.parse_type_alias_decl(false);
                    block.types.push(alias);
                }
                TokenKind::KwImport => {
                    let import = self.parse_import_decl();
                    block.imports.push(import);
                }
                TokenKind::Ident if self.at_namespace_decl() => {
                    let namespace = self.parse_namespace_decl();
                    block.namespaces.push(namespace);
                }
                TokenKind::KwInput
                | TokenKind::KwOutput
                | TokenKind::KwExport
                | TokenKind::DirectiveLina => {
                    let word = self.current().kind.name();
                    self.report(
                        Diagnostic::new(
                            format!("`{word}` cannot appear in a `do` block"),
                            self.current().span,
                        )
                        .with_code("LP001")
                        .with_primary_label("only allowed in the header")
                        .with_help(
                            "a `do` block declares `var`, `type`, `import` and `ns`; move this to the header",
                        ),
                    );
                    self.recover(Recovery::LocalDeclaration);
                }
                TokenKind::Ident
                    if self.current().text == "schema" && self.nth(1).kind == TokenKind::Ident =>
                {
                    self.report(
                        Diagnostic::new(
                            "`schema` cannot appear in a `do` block",
                            self.current().span,
                        )
                        .with_code("LP001")
                        .with_primary_label("only allowed in the header")
                        .with_help("declare the schema in the header, or use a local `type`"),
                    );
                    self.recover(Recovery::LocalDeclaration);
                }
                _ => break,
            }
            self.finish_local_declaration();
        }
        let declared = !(block.vars.is_empty()
            && block.types.is_empty()
            && block.imports.is_empty()
            && block.namespaces.is_empty());
        if self.at(TokenKind::Separator) {
            self.bump();
        } else if declared {
            self.error_here(
                "expected `---` between the declarations and the body of the `do` block",
            );
        }
        self.skip_newlines();
        block.body = self.parse_expr();
        self.skip_newlines();
        let end = self.expect(TokenKind::RBrace, "expected `}` after the `do` block");
        Expr::new(ExprKind::Do(Box::new(block)), start.join(end))
    }

    /// Ends a declaration in a `do` block: a line break, `---`, `}` or the
    /// next declaration must follow.
    fn finish_local_declaration(&mut self) {
        let at_boundary = matches!(
            self.current().kind,
            TokenKind::Newline
                | TokenKind::Separator
                | TokenKind::RBrace
                | TokenKind::Eof
                | TokenKind::KwVar
                | TokenKind::KwType
                | TokenKind::KwImport
        ) || self.at_namespace_decl();
        if !at_boundary {
            if self.at_line_start() {
                let found = self.current().kind.described();
                self.report(
                    Diagnostic::new(
                        format!("expected a declaration or `---` in the `do` block, found {found}"),
                        self.current().span,
                    )
                    .with_code("LP001")
                    .with_primary_label("not part of the declaration above")
                    .with_help(
                        "a `do` block's declarations come first, each on its own line, and `---` separates them from the body: `do { var a = 1 --- a + 1 }`",
                    ),
                );
            } else {
                self.error_here("expected a line break after the declaration");
            }
            self.recover(Recovery::LocalDeclaration);
        }
        self.skip_newlines();
    }

    fn parse_pattern(&mut self) -> Pattern {
        self.nested(Self::parse_pattern_inner, |span| {
            Pattern::new(PatternKind::Wildcard, span)
        })
    }

    fn parse_pattern_inner(&mut self) -> Pattern {
        self.skip_newlines();
        let token = *self.current();
        match token.kind {
            TokenKind::KwNull => {
                self.bump();
                Pattern::new(PatternKind::Null, token.span)
            }
            TokenKind::KwTrue => {
                self.bump();
                Pattern::new(PatternKind::Bool(true), token.span)
            }
            TokenKind::KwFalse => {
                self.bump();
                Pattern::new(PatternKind::Bool(false), token.span)
            }
            TokenKind::Number => {
                self.bump();
                Pattern::new(
                    PatternKind::Number(self.number_literal(token.text, token.span)),
                    token.span,
                )
            }
            TokenKind::String => {
                self.bump();
                Pattern::new(PatternKind::String(unescape_string(token.text)), token.span)
            }
            TokenKind::Ident if token.text == "_" => {
                self.bump();
                Pattern::new(PatternKind::Wildcard, token.span)
            }
            // `s: String`, `x: "a"`.
            TokenKind::Ident if self.nth(1).kind == TokenKind::Colon => {
                self.bump();
                self.bump();
                let pattern = self.parse_pattern_inner();
                let span = token.span.join(pattern.span);
                Pattern::new(
                    PatternKind::Bound {
                        name: token.text.to_owned(),
                        pattern: Box::new(pattern),
                    },
                    span,
                )
            }
            TokenKind::Ident if self.looks_like_type_pattern_start() => {
                let ty = self.parse_type_expr();
                let span = ty.span;
                Pattern::new(PatternKind::Type(ty), span)
            }
            TokenKind::Ident => {
                self.bump();
                Pattern::new(PatternKind::Binding(token.text.to_owned()), token.span)
            }
            TokenKind::LBracket => self.parse_array_pattern(),
            TokenKind::LBrace => self.parse_object_pattern(),
            // `(Number) -> String`: a function type.
            TokenKind::LParen => {
                let ty = self.parse_type_expr();
                let span = ty.span;
                Pattern::new(PatternKind::Type(ty), span)
            }
            _ => {
                self.error_here("expected match pattern");
                self.skip_unexpected();
                Pattern::new(PatternKind::Wildcard, token.span)
            }
        }
    }

    fn looks_like_type_pattern_start(&self) -> bool {
        let TokenKind::Ident = self.current().kind else {
            return false;
        };
        let text = self.current().text;
        matches!(
            text,
            "Any"
                | "Null"
                | "Boolean"
                | "Number"
                | "String"
                | "Date"
                | "Time"
                | "LocalDateTime"
                | "DateTime"
                | "Array"
        ) || text
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
    }

    fn parse_array_pattern(&mut self) -> Pattern {
        let start = self.expect(TokenKind::LBracket, "expected `[`");
        let mut items = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RBracket) {
            let end = self.bump().span;
            return Pattern::new(PatternKind::Array(items), start.join(end));
        }

        loop {
            if self.at(TokenKind::Ellipsis) {
                return self.finish_array_head_tail(start, items);
            }
            items.push(self.parse_pattern());
            if !self.continue_list(
                TokenKind::RBracket,
                true,
                "expected `,` or `]` in array pattern",
            ) {
                break;
            }
        }

        let end = self.expect(TokenKind::RBracket, "expected `]` after array pattern");
        Pattern::new(PatternKind::Array(items), start.join(end))
    }

    /// At `...` in `[head, ...tail]`.
    fn finish_array_head_tail(&mut self, start: Span, items: Vec<Pattern>) -> Pattern {
        let ellipsis = self.bump().span;
        let tail = self.parse_pattern_name("expected a name after `...`: `[head, ...tail]`");
        self.skip_newlines();
        if self.at(TokenKind::Comma) {
            self.bump();
            self.skip_newlines();
        }
        let end = self.expect(TokenKind::RBracket, "expected `]` after `...tail`");
        let span = start.join(end);
        let head = match items.as_slice() {
            [
                Pattern {
                    kind: PatternKind::Binding(name),
                    ..
                },
            ] => name.clone(),
            [
                Pattern {
                    kind: PatternKind::Wildcard,
                    ..
                },
            ] => "_".to_owned(),
            _ => {
                self.report(
                    Diagnostic::new("a head-tail pattern binds one name before `...`", ellipsis)
                        .with_code("LP001")
                        .with_primary_label("expected `[head, ...tail]`")
                        .with_help(
                            "match the first item by name and test it in a guard: `[head, ...tail] if head == 1 -> …`",
                        ),
                );
                "_".to_owned()
            }
        };
        Pattern::new(PatternKind::ArrayHeadTail { head, tail }, span)
    }

    /// A name a head-tail pattern binds: an identifier, or `_`.
    fn parse_pattern_name(&mut self, message: &str) -> String {
        if self.at(TokenKind::Ident) {
            return self.bump().text.to_owned();
        }
        self.error_here(message);
        "_".to_owned()
    }

    /// `{(key): value, ...rest}`, after the `{`.
    fn parse_object_head_tail(&mut self, start: Span) -> Pattern {
        self.bump();
        let key = self.parse_pattern_name("expected a name for the key: `{(key): value, ...rest}`");
        self.expect(TokenKind::RParen, "expected `)` after the key name");
        self.expect(TokenKind::Colon, "expected `:` after `(key)`");
        let value =
            self.parse_pattern_name("expected a name for the value: `{(key): value, ...rest}`");
        self.skip_newlines();
        self.expect(
            TokenKind::Comma,
            "expected `, ...rest` after `(key): value`",
        );
        self.skip_newlines();
        self.expect(
            TokenKind::Ellipsis,
            "expected `...rest` after `(key): value`",
        );
        let tail =
            self.parse_pattern_name("expected a name after `...`: `{(key): value, ...rest}`");
        self.skip_newlines();
        if self.at(TokenKind::Comma) {
            self.bump();
            self.skip_newlines();
        }
        let end = self.expect(TokenKind::RBrace, "expected `}` after `...rest`");
        Pattern::new(
            PatternKind::ObjectHeadTail { key, value, tail },
            start.join(end),
        )
    }

    fn parse_object_pattern(&mut self) -> Pattern {
        let start = self.expect(TokenKind::LBrace, "expected `{`");
        let mut fields = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RBrace) {
            let end = self.bump().span;
            return Pattern::new(PatternKind::Object(fields), start.join(end));
        }
        if self.at(TokenKind::LParen) {
            return self.parse_object_head_tail(start);
        }

        loop {
            if self.at(TokenKind::Ellipsis) {
                self.report(
                    Diagnostic::new("`...rest` needs `(key): value` before it", self.current().span)
                        .with_code("LP001")
                        .with_primary_label("expected `{(key): value, ...rest}`")
                        .with_help(
                            "a head-tail object pattern names the first key, its value and the rest: `{(key): value, ...rest}`",
                        ),
                );
                self.recover(Recovery::ListItem);
                break;
            }
            let field_token = *self.current();
            let name = match field_token.kind {
                kind if kind.is_word() => {
                    self.bump();
                    field_token.text.to_owned()
                }
                TokenKind::String => {
                    self.bump();
                    unescape_string(field_token.text)
                }
                _ => {
                    self.error_here("expected object pattern field name");
                    "_error".to_owned()
                }
            };

            let pattern = if self.at(TokenKind::Colon) {
                self.bump();
                self.parse_pattern()
            } else {
                Pattern::new(PatternKind::Binding(name.clone()), field_token.span)
            };
            let span = field_token.span.join(pattern.span);
            fields.push(ObjectPatternField {
                name,
                pattern,
                span,
            });
            if !self.continue_list(
                TokenKind::RBrace,
                true,
                "expected `,` or `}` in object pattern",
            ) {
                break;
            }
        }

        let end = self.expect(TokenKind::RBrace, "expected `}` after object pattern");
        Pattern::new(PatternKind::Object(fields), start.join(end))
    }

    #[inline(never)]
    fn parse_array(&mut self) -> Expr {
        let start = self.bump().span;
        let mut items = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RBracket) {
            let end = self.bump().span;
            return Expr::new(ExprKind::Array(items), start.join(end));
        }

        loop {
            if self.at(TokenKind::LParen) && self.conditional_item_follows() {
                items.push(self.parse_conditional_item());
            } else {
                items.push(self.parse_expr());
            }
            if !self.continue_list(
                TokenKind::RBracket,
                true,
                "expected `,` or `]` after array item",
            ) {
                break;
            }
        }

        let end = self.expect(TokenKind::RBracket, "expected `]` after array literal");
        Expr::new(ExprKind::Array(items), start.join(end))
    }

    /// At `(` in an array: whether `if` follows the matching `)`, as in
    /// `[a, (b) if c]`.
    fn conditional_item_follows(&self) -> bool {
        let mut index = self.skip_trivia_tokens(self.cursor);
        let mut depth = 0usize;
        while let Some(token) = self.tokens.get(index) {
            match token.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        let next = self.skip_newline_tokens(self.skip_trivia_tokens(index + 1));
                        return token.kind == TokenKind::RParen
                            && self
                                .tokens
                                .get(next)
                                .is_some_and(|token| token.kind == TokenKind::KwIf);
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            index += 1;
        }
        false
    }

    /// `(value) if condition` in an array.
    fn parse_conditional_item(&mut self) -> Expr {
        let start = self.bump().span;
        let value = self.parse_expr();
        self.expect(TokenKind::RParen, "expected `)` after the conditional item");
        self.skip_newlines();
        self.expect(TokenKind::KwIf, "expected `if` after a parenthesized item");
        let condition = self.parse_expr();
        let span = start.join(condition.span);
        Expr::new(
            ExprKind::ConditionalItem {
                value: Box::new(value),
                condition: Box::new(condition),
            },
            span,
        )
    }

    #[inline(never)]
    fn parse_object(&mut self) -> Expr {
        let start = self.bump().span;
        let mut fields = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RBrace) {
            let end = self.bump().span;
            return Expr::new(ExprKind::Object(fields), start.join(end));
        }

        loop {
            if let Some(field) = self.parse_object_field() {
                fields.push(field);
            }
            if !self.continue_list(
                TokenKind::RBrace,
                true,
                "expected `,` or `}` after object field",
            ) {
                break;
            }
        }

        let end = self.expect(TokenKind::RBrace, "expected `}` after object literal");
        Expr::new(ExprKind::Object(fields), start.join(end))
    }

    /// One object field: `key: value`, `ns#key: value`, `(expr): value`, a
    /// template key, or `(field) if condition`.
    #[inline(never)]
    fn parse_object_field(&mut self) -> Option<ObjectField> {
        if self.at(TokenKind::LParen) {
            if self.parenthesized_field_follows() {
                let start = self.bump().span;
                self.skip_newlines();
                let inner = self.parse_object_field();
                self.skip_newlines();
                self.expect(
                    TokenKind::RParen,
                    "expected `)` after the conditional field",
                );
                self.skip_newlines();
                if !self.at(TokenKind::KwIf) {
                    self.error_here("expected `if` after a parenthesized field");
                    return None;
                }
                self.bump();
                let condition = self.parse_expr();
                let mut field = inner?;
                if field.condition.is_some() || field.spread {
                    self.report(
                        Diagnostic::new(
                            "only a key-value pair can be conditional: `(key: value) if condition`",
                            start.join(condition.span),
                        )
                        .with_code("LP001"),
                    );
                    return None;
                }
                field.span = start.join(condition.span);
                field.condition = Some(Box::new(condition));
                return Some(field);
            }
            let start = self.bump().span;
            let key = self.parse_expr();
            let end = self.expect(TokenKind::RParen, "expected `)` after the dynamic key");
            let attributes = self.parse_key_attributes();
            if attributes.is_empty() && !self.at(TokenKind::Colon) {
                // `{ (other) }` splices the entries of `other` in.
                let mut field = ObjectField::new(String::new(), key, start.join(end));
                field.spread = true;
                return Some(field);
            }
            self.expect(TokenKind::Colon, "expected `:` after object key");
            let value = self.parse_expr();
            let span = start.join(value.span);
            let mut field = ObjectField::new(String::new(), value, span);
            field.dynamic_key = Some(Box::new(key));
            field.attributes = attributes;
            return Some(field);
        }
        // `"a$(i)": v`, `` `k${i}`: v ``: a key that interpolates is
        // computed.
        let template =
            self.at(TokenKind::String) && lina_ast::raw_interpolates(self.current().text);
        if template {
            let token = self.bump();
            let attributes = self.parse_key_attributes();
            self.expect(TokenKind::Colon, "expected `:` after object key");
            let value = self.parse_expr();
            let span = token.span.join(value.span);
            let key = Expr::new(ExprKind::String(self.string_literal(token)), token.span);
            let mut field = ObjectField::new(String::new(), value, span);
            field.dynamic_key = Some(Box::new(key));
            field.attributes = attributes;
            return Some(field);
        }
        let Some((mut key, key_span)) = self.parse_object_key() else {
            self.recover_object_field_after_bad_key();
            return None;
        };
        let mut namespace = None;
        if self.at(TokenKind::Hash) {
            self.bump();
            let local = *self.current();
            if local.kind.is_word() {
                self.bump();
                namespace = Some(std::mem::replace(&mut key, local.text.to_owned()));
            } else if local.kind == TokenKind::String {
                self.bump();
                namespace = Some(std::mem::replace(&mut key, unescape_string(local.text)));
            } else {
                self.error_here("expected a local name after `#` in an object key");
            }
        }
        let attributes = self.parse_key_attributes();
        self.expect(TokenKind::Colon, "expected `:` after object key");
        let value = self.parse_expr();
        let span = key_span.join(value.span);
        let mut field = ObjectField::new(key, value, span);
        field.namespace = namespace;
        field.attributes = attributes;
        Some(field)
    }

    /// `@(id: 1, (more), (x: 2) if c)` after a key: the XML attributes, as
    /// fields, spreads of objects and conditional fields.
    fn parse_key_attributes(&mut self) -> Vec<ObjectField> {
        let mut attributes = Vec::new();
        // `room⏎  @(floor: 2): "201"`: the attributes on the next line.
        if self.at(TokenKind::Newline) && self.kind_after_current() == Some(TokenKind::At) {
            self.skip_newlines();
        }
        if !(self.at(TokenKind::At) && self.nth(1).kind == TokenKind::LParen) {
            return attributes;
        }
        self.bump();
        self.bump();
        self.skip_newlines();
        while !self.at_any(&[TokenKind::RParen, TokenKind::Eof]) {
            if let Some(attribute) = self.parse_object_field() {
                attributes.push(attribute);
            }
            if !self.continue_list(
                TokenKind::RParen,
                true,
                "expected `,` or `)` after attribute",
            ) {
                break;
            }
        }
        self.expect(TokenKind::RParen, "expected `)` after the attributes");
        attributes
    }

    /// At `(`: whether the parentheses hold a field (`(a: 1) if c`,
    /// `((other)) if c`) rather than a dynamic key (`(k): 1`) or a spread
    /// (`(other)`). A colon inside usually introduces the value. In a
    /// dynamic key it can also introduce a lambda's result type.
    fn parenthesized_field_follows(&self) -> bool {
        let mut index = self.skip_trivia_tokens(self.cursor) + 1;
        let mut depth = 0usize;
        let mut colon = false;
        while let Some(token) = self.tokens.get(index) {
            match token.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if depth == 0 {
                        let next = self.skip_newline_tokens(self.skip_trivia_tokens(index + 1));
                        return match self.kind_at(next) {
                            Some(TokenKind::Colon | TokenKind::At) => false,
                            Some(TokenKind::KwIf) => token.kind == TokenKind::RParen,
                            _ => colon,
                        };
                    }
                    depth -= 1;
                }
                TokenKind::Colon if depth == 0 => colon = true,
                TokenKind::Eof => return colon,
                _ => {}
            }
            index += 1;
        }
        false
    }

    fn parse_object_key(&mut self) -> Option<(String, Span)> {
        let key_token = *self.current();
        match key_token.kind {
            kind if kind.is_word() => {
                self.bump();
                Some((key_token.text.to_owned(), key_token.span))
            }
            TokenKind::String => {
                self.bump();
                // Templates with `${` were taken as dynamic keys already.
                Some((unescape_string(key_token.text), key_token.span))
            }
            TokenKind::Number
                if self.nth(1).kind == TokenKind::Ident && self.nth(2).kind == TokenKind::Colon =>
            {
                let number = self.bump();
                let ident = self.bump();
                let span = number.span.join(ident.span);
                let text = format!("{}{}", number.text, ident.text);
                self.report(
                    Diagnostic::new(format!("invalid object key `{text}`"), span)
                        .with_code("LP001")
                        .with_primary_label("object keys must be identifiers or quoted strings")
                        .with_help(
                            "quote this key if you want a literal string key, for example `\"3active\"`",
                        ),
                );
                None
            }
            _ => {
                self.report(
                    Diagnostic::new("expected object key", key_token.span)
                        .with_code("LP001")
                        .with_primary_label("object keys must be identifiers or quoted strings")
                        .with_help(
                            "use an identifier like `active` or a quoted key like `\"3active\"`",
                        ),
                );
                None
            }
        }
    }

    /// Skips a field whose key was already reported, still checking its value
    /// when the key is followed by `:`.
    fn recover_object_field_after_bad_key(&mut self) {
        if self.at(TokenKind::Colon) {
            self.bump();
            let _ = self.parse_expr();
        } else {
            self.recover(Recovery::ListItem);
        }
    }

    fn parse_update_fields(&mut self) -> Vec<UpdateField> {
        self.expect(TokenKind::LBrace, "expected `{` after `with`");
        let mut fields = Vec::new();
        self.skip_newlines();
        if self.at(TokenKind::RBrace) {
            self.bump();
            return fields;
        }

        loop {
            let (path, path_span) = self.parse_update_path();
            self.expect(TokenKind::Colon, "expected `:` after update path");
            let value = self.parse_expr();
            let span = path_span.join(value.span);
            fields.push(UpdateField { path, value, span });
            if !self.continue_list(
                TokenKind::RBrace,
                true,
                "expected `,` or `}` after update field",
            ) {
                break;
            }
        }

        self.expect(TokenKind::RBrace, "expected `}` after update block");
        fields
    }

    fn parse_update_path(&mut self) -> (Vec<String>, Span) {
        let mut path = Vec::new();
        let mut span = self.current().span;

        loop {
            let token = *self.current();
            match token.kind {
                kind if kind.is_word() => {
                    self.bump();
                    path.push(token.text.to_owned());
                    span = span.join(token.span);
                }
                TokenKind::String => {
                    self.bump();
                    path.push(unescape_string(token.text));
                    span = span.join(token.span);
                }
                _ => {
                    self.error_here("expected update field path");
                    break;
                }
            }

            if !self.at(TokenKind::Dot) {
                break;
            }
            self.bump();
        }

        (path, span)
    }

    fn parse_single_param_lambda(&mut self) -> Expr {
        let start = self.current().span;
        let name = self.bump().text.to_owned();
        self.expect(TokenKind::Arrow, "expected `->` in lambda");
        let body = self.parse_expr();
        let span = start.join(body.span);
        Expr::new(
            ExprKind::Lambda(Lambda {
                type_params: Vec::new(),
                params: vec![Param {
                    annotations: Vec::new(),
                    name,
                    annotation: None,
                    default: None,
                    span: start,
                }],
                return_annotation: None,
                body: Box::new(body),
                span,
            }),
            span,
        )
    }

    #[inline(never)]
    fn parse_generic_lambda(&mut self) -> Expr {
        let start = self.current().span;
        let type_params = self.parse_type_params();
        if !(self.at(TokenKind::LParen) && self.is_lambda_param_list()) {
            self.error_here("expected a lambda after the type parameters: `<T>(x: T) -> x`");
            return Expr::new(ExprKind::Error, start.join(self.previous_span()));
        }
        let mut lambda = self.parse_paren_lambda();
        if let ExprKind::Lambda(inner) = &mut lambda.kind {
            inner.type_params = type_params;
            inner.span = start.join(inner.span);
        }
        lambda.span = start.join(lambda.span);
        lambda
    }

    fn parse_paren_lambda(&mut self) -> Expr {
        let start = self.current().span;
        let params = self.parse_param_list("expected `)` after lambda parameters");
        self.skip_newlines();
        let return_annotation = if self.at(TokenKind::Colon) {
            self.bump();
            Some(Box::new(self.parse_type_expr()))
        } else {
            None
        };
        self.skip_newlines();
        self.expect(TokenKind::Arrow, "expected `->` in lambda");
        let body = self.parse_expr();
        let span = start.join(body.span);
        Expr::new(
            ExprKind::Lambda(Lambda {
                type_params: Vec::new(),
                params,
                return_annotation,
                body: Box::new(body),
                span,
            }),
            span,
        )
    }

    /// `(@Info(text = "a") a: Number, b = 1)`: the parameters of a lambda
    /// or an annotation declaration, each after its annotations.
    fn parse_param_list(&mut self, close: &str) -> Vec<Param> {
        self.expect(TokenKind::LParen, "expected `(`");
        let mut params = Vec::new();
        self.skip_newlines();
        if !self.at(TokenKind::RParen) {
            loop {
                let annotation_start = self.current().span;
                let annotations = self.parse_annotations();
                if self.at(TokenKind::Ident) {
                    let param_start = if annotations.is_empty() {
                        self.current().span
                    } else {
                        annotation_start
                    };
                    let name = self.bump().text.to_owned();
                    let annotation = if self.at(TokenKind::Colon) {
                        self.bump();
                        Some(self.parse_type_expr())
                    } else {
                        None
                    };
                    let default = if self.at(TokenKind::Assign) {
                        self.bump();
                        Some(self.parse_expr())
                    } else {
                        None
                    };
                    let end = default
                        .as_ref()
                        .map(|default| default.span)
                        .or(annotation.as_ref().map(|annotation| annotation.span))
                        .unwrap_or(param_start);
                    let span = param_start.join(end);
                    params.push(Param {
                        annotations,
                        name,
                        annotation,
                        default,
                        span,
                    });
                } else {
                    self.error_here("expected lambda parameter");
                    break;
                }
                self.skip_newlines();
                if self.at(TokenKind::Comma) {
                    self.bump();
                    self.skip_newlines();
                    continue;
                }
                break;
            }
        }
        self.expect(TokenKind::RParen, close);
        params
    }

    fn is_lambda_param_list(&self) -> bool {
        if !self.at(TokenKind::LParen) {
            return false;
        }

        let lparen_index = self.skip_newline_tokens(self.skip_trivia_tokens(self.cursor));
        let mut index = self.skip_newline_tokens(lparen_index + 1);
        if self
            .tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::RParen)
        {
            return self.lambda_arrow_after_rparen(index);
        }

        loop {
            index = self.skip_annotation_tokens(index);
            let Some(token) = self.tokens.get(index) else {
                return false;
            };
            if token.kind != TokenKind::Ident {
                return false;
            }
            index = self.skip_newline_tokens(index + 1);

            if self
                .tokens
                .get(index)
                .is_some_and(|token| token.kind == TokenKind::Colon)
            {
                let Some(next_index) = self.skip_type_expr_tokens(index + 1, self.nesting) else {
                    return false;
                };
                index = next_index;
            }

            // `= default`: skip the expression up to the `,` or `)` that
            // ends the parameter.
            if self
                .tokens
                .get(index)
                .is_some_and(|token| token.kind == TokenKind::Assign)
            {
                let mut depth = 0usize;
                index += 1;
                while let Some(token) = self.tokens.get(index) {
                    match token.kind {
                        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                        TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
                            if depth > 0 =>
                        {
                            depth -= 1;
                        }
                        TokenKind::Comma | TokenKind::RParen if depth == 0 => break,
                        TokenKind::RBracket | TokenKind::RBrace | TokenKind::Eof => return false,
                        _ => {}
                    }
                    index += 1;
                }
            }

            let Some(token) = self.tokens.get(index) else {
                return false;
            };
            match token.kind {
                TokenKind::Comma => {
                    index = self.skip_newline_tokens(index + 1);
                }
                TokenKind::RParen => {
                    return self.lambda_arrow_after_rparen(index);
                }
                _ => return false,
            }
        }
    }

    /// Past `@Name` or `@Name(…)` annotations of a parameter, from
    /// `index`.
    fn skip_annotation_tokens(&self, mut index: usize) -> usize {
        while self
            .tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::At)
        {
            index = self.skip_newline_tokens(index + 1);
            if !self
                .tokens
                .get(index)
                .is_some_and(|token| token.kind.is_word())
            {
                return index;
            }
            index = self.skip_newline_tokens(index + 1);
            if self
                .tokens
                .get(index)
                .is_some_and(|token| token.kind == TokenKind::LParen)
            {
                let mut depth = 0usize;
                while let Some(token) = self.tokens.get(index) {
                    match token.kind {
                        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                        TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                break;
                            }
                        }
                        TokenKind::Eof => return index,
                        _ => {}
                    }
                    index += 1;
                }
                index = self.skip_newline_tokens(index + 1);
            }
        }
        index
    }

    fn lambda_arrow_after_rparen(&self, rparen_index: usize) -> bool {
        let mut index = self.skip_newline_tokens(rparen_index + 1);

        if self
            .tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::Colon)
        {
            let Some(next_index) = self.skip_type_expr_tokens(index + 1, self.nesting) else {
                return false;
            };
            index = next_index;
        }

        self.tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::Arrow)
    }

    fn parse_type_expr(&mut self) -> TypeExpr {
        self.nested(Self::parse_union_type_expr, |span| {
            TypeExpr::new(TypeExprKind::Any, span)
        })
    }

    /// A type inside brackets: metadata braces are allowed again even in the
    /// type of an `as`, whose own braces are the coercion options.
    fn parse_nested_type_expr(&mut self) -> TypeExpr {
        let blocked = std::mem::replace(&mut self.type_metadata_blocked, false);
        let ty = self.parse_type_expr();
        self.type_metadata_blocked = blocked;
        ty
    }

    fn parse_union_type_expr(&mut self) -> TypeExpr {
        self.skip_newlines();
        let first = self.parse_intersection_type_expr();
        let mut members = vec![first];
        while self.at(TokenKind::Pipe) && !self.at_object_type_closer() {
            self.bump();
            members.push(self.parse_intersection_type_expr());
        }
        Self::type_list(members, TypeExprKind::Union)
    }

    /// `A & B`, binding tighter than `|`.
    fn parse_intersection_type_expr(&mut self) -> TypeExpr {
        let first = self.parse_postfix_type_expr();
        let mut members = vec![first];
        while self.at(TokenKind::Ampersand) {
            self.bump();
            members.push(self.parse_postfix_type_expr());
        }
        Self::type_list(members, TypeExprKind::Intersection)
    }

    fn type_list(mut members: Vec<TypeExpr>, kind: fn(Vec<TypeExpr>) -> TypeExprKind) -> TypeExpr {
        if members.len() == 1
            && let Some(only) = members.pop()
        {
            return only;
        }
        let (Some(first), Some(last)) = (members.first(), members.last()) else {
            return TypeExpr::new(TypeExprKind::Any, Span::new(0, 0));
        };
        let span = first.span.join(last.span);
        TypeExpr::new(kind(members), span)
    }

    /// `|` that closes a closed object type, `|}` or `|-}`, rather than
    /// starting another member of a union.
    fn at_object_type_closer(&self) -> bool {
        let (pipe, next) = (self.nth(0), self.nth(1));
        pipe.span.end == next.span.start
            && match next.kind {
                TokenKind::RBrace => true,
                TokenKind::Minus => {
                    let brace = self.nth(2);
                    brace.kind == TokenKind::RBrace && next.span.end == brace.span.start
                }
                _ => false,
            }
    }

    /// A type followed by selectors `.field` and metadata `{ … }`. Metadata
    /// must start on the line of the type.
    fn parse_postfix_type_expr(&mut self) -> TypeExpr {
        let mut ty = self.parse_primary_type_expr();
        loop {
            if self.at(TokenKind::Dot) {
                self.bump();
                let token = *self.current();
                let field = match token.kind {
                    kind if kind.is_word() => {
                        self.bump();
                        token.text.to_owned()
                    }
                    TokenKind::String => {
                        self.bump();
                        unescape_string(token.text)
                    }
                    _ => {
                        self.error_here("expected a field name after `.`");
                        break;
                    }
                };
                let span = ty.span.join(token.span);
                ty = TypeExpr::new(
                    TypeExprKind::Select {
                        target: Box::new(ty),
                        field,
                    },
                    span,
                );
            } else if self.at(TokenKind::LBrace) && !self.type_metadata_blocked {
                let blocked = std::mem::replace(&mut self.type_metadata_blocked, false);
                let metadata = self.parse_object();
                self.type_metadata_blocked = blocked;
                let span = ty.span.join(metadata.span);
                ty = TypeExpr::new(
                    TypeExprKind::Metadata {
                        ty: Box::new(ty),
                        metadata: Box::new(metadata),
                    },
                    span,
                );
            } else {
                break;
            }
        }
        ty
    }

    fn parse_primary_type_expr(&mut self) -> TypeExpr {
        self.skip_newlines();
        let token = *self.current();
        match token.kind {
            TokenKind::Ident => {
                self.bump();
                match token.text {
                    "Any" => TypeExpr::new(TypeExprKind::Any, token.span),
                    "Null" => TypeExpr::new(TypeExprKind::Null, token.span),
                    "Boolean" => TypeExpr::new(TypeExprKind::Boolean, token.span),
                    "Number" => TypeExpr::new(TypeExprKind::Number, token.span),
                    "String" => TypeExpr::new(TypeExprKind::String, token.span),
                    "Date" => TypeExpr::new(TypeExprKind::Date, token.span),
                    "Time" => TypeExpr::new(TypeExprKind::Time, token.span),
                    "DateTime" => TypeExpr::new(TypeExprKind::DateTime, token.span),
                    _ => self.parse_named_type_expr(token),
                }
            }
            TokenKind::KwTrue => {
                self.bump();
                TypeExpr::new(TypeExprKind::BooleanLiteral(true), token.span)
            }
            TokenKind::KwFalse => {
                self.bump();
                TypeExpr::new(TypeExprKind::BooleanLiteral(false), token.span)
            }
            TokenKind::KwNull => {
                self.error_here("`null` is not a type; use `Null`");
                self.bump();
                TypeExpr::new(TypeExprKind::Null, token.span)
            }
            TokenKind::Number => {
                self.bump();
                let value = self.number_literal(token.text, token.span);
                TypeExpr::new(TypeExprKind::NumberLiteral(value), token.span)
            }
            // `-1`: a negative literal type.
            TokenKind::Minus
                if self.nth(1).kind == TokenKind::Number
                    && self.nth(1).span.start == token.span.end =>
            {
                self.bump();
                let number = self.bump();
                let value = self.number_literal(number.text, number.span);
                TypeExpr::new(
                    TypeExprKind::NumberLiteral(format!("-{value}")),
                    token.span.join(number.span),
                )
            }
            TokenKind::String => {
                self.bump();
                TypeExpr::new(
                    TypeExprKind::StringLiteral(self.string_literal(token)),
                    token.span,
                )
            }
            TokenKind::LBrace => self.parse_object_type(),
            TokenKind::LParen => self.parse_paren_or_function_type(),
            _ => {
                self.error_here("expected type expression");
                self.skip_unexpected();
                TypeExpr::new(TypeExprKind::Any, token.span)
            }
        }
    }

    fn parse_paren_or_function_type(&mut self) -> TypeExpr {
        let start = self.expect(TokenKind::LParen, "expected `(`");
        let mut params = Vec::new();
        let mut saw_comma = false;
        let mut saw_name = false;
        self.skip_newlines();
        if !self.at(TokenKind::RParen) {
            loop {
                let param_start = self.current().span;
                // `name: T` or `name?: T`: a named, possibly optional,
                // parameter.
                let named = self.at(TokenKind::Ident)
                    && (self.nth(1).kind == TokenKind::Colon
                        || (self.nth(1).kind == TokenKind::Question
                            && self.nth(2).kind == TokenKind::Colon));
                let (name, optional) = if named {
                    let name = self.bump().text.to_owned();
                    let optional = self.at(TokenKind::Question);
                    if optional {
                        self.bump();
                    }
                    self.bump();
                    saw_name = true;
                    (Some(name), optional)
                } else {
                    (None, false)
                };
                let ty = self.parse_nested_type_expr();
                let span = param_start.join(ty.span);
                params.push(FunctionTypeParam {
                    name,
                    optional,
                    ty,
                    span,
                });
                self.skip_newlines();
                if self.at(TokenKind::Comma) {
                    saw_comma = true;
                    self.bump();
                    self.skip_newlines();
                    if self.at(TokenKind::RParen) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        let end = self.expect(TokenKind::RParen, "expected `)` after type expression");

        if self.at(TokenKind::Arrow) {
            self.bump();
            let result = self.parse_type_expr();
            return TypeExpr::new(
                TypeExprKind::Function {
                    params,
                    result: Box::new(result.clone()),
                },
                start.join(result.span),
            );
        }

        if params.len() == 1
            && !saw_comma
            && !saw_name
            && let Some(inner) = params.pop()
        {
            return TypeExpr {
                kind: inner.ty.kind,
                span: start.join(end),
            };
        }

        self.error_here("expected `->` after parameter type list");
        TypeExpr::new(TypeExprKind::Any, start.join(end))
    }

    /// Whether the token at `offset` starts right where the one before it
    /// ends.
    fn adjacent(&self, offset: usize) -> bool {
        offset > 0 && self.nth(offset - 1).span.end == self.nth(offset).span.start
    }

    /// `{ a: T }`, closed `{| a: T |}`, ordered `{- a: T -}` or both
    /// `{-| a: T |-}`.
    fn parse_object_type(&mut self) -> TypeExpr {
        let start = self.expect(TokenKind::LBrace, "expected `{`");
        let blocked = std::mem::replace(&mut self.type_metadata_blocked, false);
        let mut ordered = false;
        let mut closed = false;
        let mut empty = false;
        // `{` was consumed: the opener's marks must touch it.
        let touches =
            |parser: &Self, previous_end: usize| parser.current().span.start == previous_end;
        let mut previous_end = start.end;
        if touches(self, previous_end) {
            match self.current().kind {
                TokenKind::MinusMinus => {
                    // `{--}`: an empty ordered object.
                    previous_end = self.bump().span.end;
                    ordered = true;
                    empty = true;
                }
                TokenKind::Minus => {
                    previous_end = self.bump().span.end;
                    ordered = true;
                }
                _ => {}
            }
        }
        if !empty && touches(self, previous_end) {
            match self.current().kind {
                TokenKind::Pipe => {
                    self.bump();
                    closed = true;
                }
                TokenKind::OrOr => {
                    // `{||}` or `{-||-}`: an empty closed object.
                    previous_end = self.bump().span.end;
                    closed = true;
                    empty = true;
                    if ordered {
                        if touches(self, previous_end) && self.at(TokenKind::Minus) {
                            self.bump();
                        } else {
                            self.error_here("expected `|-}` to close the object type");
                        }
                    }
                }
                _ => {}
            }
        }
        let mut fields = Vec::new();
        self.skip_newlines();
        if !empty && !self.at_object_type_end(closed, ordered) {
            loop {
                fields.push(self.parse_object_type_field(true));
                self.skip_newlines();
                if self.at(TokenKind::Comma) {
                    self.bump();
                    self.skip_newlines();
                    if self.at_object_type_end(closed, ordered) {
                        break;
                    }
                    continue;
                }
                if self.at_object_type_end(closed, ordered)
                    || self.at(TokenKind::Eof)
                    || self.at(TokenKind::RBrace)
                {
                    break;
                }
                self.error_here("expected `,` or the end of the object type");
                self.recover(Recovery::ListItem);
                if !self.at(TokenKind::Comma) {
                    break;
                }
                self.bump();
                self.skip_newlines();
            }
        }
        let end = if empty {
            self.expect(TokenKind::RBrace, "expected `}` after object type")
        } else if self.at_object_type_end(closed, ordered) {
            if closed {
                self.bump();
            }
            if ordered {
                self.bump();
            }
            self.bump().span
        } else {
            let close = match (closed, ordered) {
                (true, true) => "|-}",
                (true, false) => "|}",
                (false, true) => "-}",
                (false, false) => "}",
            };
            self.error_here(format!("expected `{close}` after object type"));
            self.expect(TokenKind::RBrace, "expected `}` after object type")
        };
        self.type_metadata_blocked = blocked;
        TypeExpr::new(
            TypeExprKind::Object {
                fields,
                closed,
                ordered,
            },
            start.join(end),
        )
    }

    /// At the end of an object type: `}`, `|}`, `-}` or `|-}`, the marks
    /// written together.
    fn at_object_type_end(&self, closed: bool, ordered: bool) -> bool {
        let mut wanted = Vec::with_capacity(3);
        if closed {
            wanted.push(TokenKind::Pipe);
        }
        if ordered {
            wanted.push(TokenKind::Minus);
        }
        wanted.push(TokenKind::RBrace);
        wanted.iter().enumerate().all(|(offset, kind)| {
            self.nth(offset).kind == *kind && (offset == 0 || self.adjacent(offset))
        })
    }

    /// One field of an object type; an attribute is a field without
    /// attributes of its own.
    fn parse_object_type_field(&mut self, attributes_allowed: bool) -> ObjectTypeField {
        let field_token = *self.current();
        let mut span = field_token.span;
        let key = match field_token.kind {
            TokenKind::Ident if field_token.text == "_" => {
                self.bump();
                ObjectTypeKey::Any
            }
            kind if kind.is_word() => {
                self.bump();
                if self.at(TokenKind::Hash) && self.current().span.start == field_token.span.end {
                    self.bump();
                    let local = *self.current();
                    let name = match local.kind {
                        kind if kind.is_word() => {
                            self.bump();
                            local.text.to_owned()
                        }
                        TokenKind::String => {
                            self.bump();
                            unescape_string(local.text)
                        }
                        _ => {
                            self.error_here("expected a field name after `#`");
                            "_error".to_owned()
                        }
                    };
                    ObjectTypeKey::Namespaced {
                        prefix: field_token.text.to_owned(),
                        name,
                    }
                } else {
                    ObjectTypeKey::Name(field_token.text.to_owned())
                }
            }
            TokenKind::String => {
                self.bump();
                ObjectTypeKey::Name(unescape_string(field_token.text))
            }
            // `(String): T`: any key of the type.
            TokenKind::LParen => {
                self.bump();
                let ty = self.parse_nested_type_expr();
                self.expect(TokenKind::RParen, "expected `)` after the key type");
                ObjectTypeKey::Type(Box::new(ty))
            }
            _ => {
                self.error_here("expected object type field name");
                ObjectTypeKey::Name("_error".to_owned())
            }
        };
        let repeated = attributes_allowed && self.at(TokenKind::Star) && {
            self.bump();
            true
        };
        let optional = if self.at(TokenKind::Question) {
            self.bump();
            true
        } else {
            false
        };
        let mut attributes = Vec::new();
        if self.at(TokenKind::At) {
            if !attributes_allowed {
                self.error_here("an attribute cannot have attributes");
            }
            self.bump();
            self.expect(TokenKind::LParen, "expected `(` after `@`");
            self.skip_newlines();
            while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
                attributes.push(self.parse_object_type_field(false));
                self.skip_newlines();
                if !self.at(TokenKind::Comma) {
                    break;
                }
                self.bump();
                self.skip_newlines();
            }
            self.expect(TokenKind::RParen, "expected `)` after the attribute types");
        }
        self.expect(TokenKind::Colon, "expected `:` after object type field");
        let ty = self.parse_nested_type_expr();
        span = span.join(ty.span);
        ObjectTypeField {
            key,
            repeated,
            optional,
            attributes,
            ty,
            span,
        }
    }

    /// `Item`, `util.Customer`, `Box<Number>`, `Array`, `Array<T>`. Type
    /// arguments are read only when a well-formed list follows, so
    /// `x is Number < 3` still compares.
    fn parse_named_type_expr(&mut self, first: Token) -> TypeExpr {
        let (mut name, mut span) = (first.text.to_owned(), first.span);
        // `util.Customer`, `User.address`: words after dots. A quoted
        // field, `T."a b"`, is a selector read after the name.
        // `Strings::Pair`, `lina::core::Strings::Pair`: a type of a module.
        while self.at(TokenKind::ColonColon) && self.nth(1).kind.is_word() {
            self.bump();
            let token = self.bump();
            name.push_str("::");
            name.push_str(token.text);
            span = span.join(token.span);
        }
        while self.at(TokenKind::Dot) && self.nth(1).kind.is_word() {
            self.bump();
            let token = self.bump();
            name.push('.');
            name.push_str(token.text);
            span = span.join(token.span);
        }
        let lt = self.skip_trivia_tokens(self.cursor);
        if !(self.at(TokenKind::Lt) && self.skip_type_args_tokens(lt, self.nesting).is_some()) {
            return TypeExpr::new(TypeExprKind::Named(name), span);
        }
        self.bump();
        let mut args = Vec::new();
        loop {
            args.push(self.parse_nested_type_expr());
            self.skip_newlines();
            if !self.at(TokenKind::Comma) {
                break;
            }
            self.bump();
        }
        let end = self.expect_type_close("expected `>` after the type arguments");
        let span = span.join(end);
        if name == "Array" {
            if args.len() != 1 {
                self.report(
                    Diagnostic::new("`Array` takes one type argument", span).with_code("LP001"),
                );
            }
            let item = args
                .into_iter()
                .next()
                .unwrap_or_else(|| TypeExpr::new(TypeExprKind::Any, span));
            return TypeExpr::new(TypeExprKind::Array(Box::new(item)), span);
        }
        TypeExpr::new(TypeExprKind::Applied { name, args }, span)
    }

    /// Consume the `>` of `>=` in a declaration and leave the assignment
    /// at the cursor. Inserting a token would move the entire file tail.
    fn expect_type_close(&mut self, message: &str) -> Span {
        if !self.at(TokenKind::GtEq) {
            return self.expect(TokenKind::Gt, message);
        }
        let index = self.skip_trivia_tokens(self.cursor);
        let span = self.tokens[index].span;
        let middle = span.start + 1;
        self.tokens.to_mut()[index] =
            Token::new(TokenKind::Assign, "=", Span::new(middle, span.end));
        self.cursor = index;
        self.previous = Span::new(span.start, middle);
        self.previous
    }

    /// `<T, U <: Number>` after a type name or before a lambda.
    fn parse_type_params(&mut self) -> Vec<TypeParam> {
        self.expect(TokenKind::Lt, "expected `<`");
        let mut params = Vec::new();
        loop {
            self.skip_newlines();
            if !self.at(TokenKind::Ident) {
                self.error_here("expected a type parameter name");
                break;
            }
            let token = self.bump();
            let mut span = token.span;
            let bound = if self.at(TokenKind::Lt) && self.nth(1).kind == TokenKind::Colon {
                self.bump();
                self.bump();
                let bound = self.parse_nested_type_expr();
                span = span.join(bound.span);
                Some(bound)
            } else {
                None
            };
            params.push(TypeParam {
                name: token.text.to_owned(),
                bound,
                span,
            });
            self.skip_newlines();
            if !self.at(TokenKind::Comma) {
                break;
            }
            self.bump();
        }
        self.expect_type_close("expected `>` after the type parameters");
        params
    }

    fn parse_qualified_name(&mut self, missing_message: &str) -> (String, Span) {
        if self.at(TokenKind::Ident) {
            let token = self.bump();
            self.parse_qualified_name_from(token, missing_message)
        } else {
            self.error_here(missing_message);
            ("_error".to_owned(), self.current().span)
        }
    }

    fn parse_qualified_name_from(&mut self, first: Token, missing_message: &str) -> (String, Span) {
        let mut name = first.text.to_owned();
        let mut span = first.span;
        while self.at(TokenKind::Dot) {
            self.bump();
            if self.at(TokenKind::Ident) {
                let token = self.bump();
                name.push('.');
                name.push_str(token.text);
                span = span.join(token.span);
            } else {
                self.error_here(missing_message);
                break;
            }
        }
        (name, span)
    }

    /// Ends a header declaration. Anything other than a line break or the start
    /// of the next declaration is reported once and skipped to the end of the
    /// line, so that the rest of the file is still checked.
    fn finish_declaration(&mut self) {
        let at_boundary = matches!(
            self.current().kind,
            TokenKind::Newline
                | TokenKind::Separator
                | TokenKind::Eof
                | TokenKind::KwExport
                | TokenKind::DirectiveLina
                | TokenKind::KwOutput
                | TokenKind::KwInput
                | TokenKind::KwType
                | TokenKind::KwImport
                | TokenKind::KwVar
        ) || (self.at(TokenKind::Ident) && self.current().text == "schema")
            || self.at_namespace_decl()
            || self.at_annotation_decl();
        if !at_boundary {
            if self.at_line_start() {
                // A line that neither continues the declaration nor starts
                // another one: usually the body without `---`.
                self.report_missing_separator();
            } else {
                self.error_here("expected a line break after the declaration");
            }
            self.recover(Recovery::Declaration);
        }
        self.skip_newlines();
    }

    /// A header line that starts no declaration and is not `---`.
    fn report_missing_separator(&mut self) {
        let found = self.current().kind.described();
        self.report(
            Diagnostic::new(
                format!("expected a declaration or `---`, found {found}"),
                self.current().span,
            )
            .with_code("LP001")
            .with_primary_label("not part of the declaration above")
            .with_help(
                "the header holds declarations, each on its own line, and the body follows `---` on a line of its own; a `var` value continues on the next line only where that line continues the expression",
            ),
        );
    }

    /// Whether a line break comes between the previous token and the
    /// current one.
    fn at_line_start(&self) -> bool {
        let index = self.skip_trivia_tokens(self.cursor);
        self.tokens[..index]
            .iter()
            .rev()
            .take_while(|token| token.kind.is_trivia())
            .any(|token| token.kind == TokenKind::Newline)
    }

    /// A header line that tries to continue the declaration before it in a
    /// way the grammar does not allow: `format` on the line after an
    /// `input` type, a type that goes on with a leading `|` or `&`, or an
    /// `ns` whose URI is on the next line. Reports it, skips the line and
    /// returns true.
    fn misplaced_continuation(&mut self, last: LastDeclaration) -> bool {
        let (message, label, help) = if self.at(TokenKind::Ident)
            && self.current().text == "format"
            && last == (LastDeclaration::Input { format: false })
        {
            (
                "the `format` of an `input` must be on the line where its type ends",
                "`format` on a line of its own",
                "write `format` after the type, on the type's last line: `input payload: Array<Row> format application/csv`",
            )
        } else if matches!(self.current().kind, TokenKind::Pipe | TokenKind::Ampersand)
            && matches!(last, LastDeclaration::Type | LastDeclaration::Input { .. })
        {
            (
                "a type continues on the next line only after a `|` or `&` at the end of a line, or inside brackets",
                "a line cannot start with this operator",
                "move the operator to the end of the line before: `type T = Number |` and then `String`",
            )
        } else if self.at_word()
            && self.nth(1).kind == TokenKind::Assign
            && matches!(
                last,
                LastDeclaration::Output | LastDeclaration::Input { format: true }
            )
        {
            (
                "the properties of a format must be on the line of the format",
                "a property on a line of its own",
                "write the properties after the format, on its line: `output application/csv separator=\";\" header=false`",
            )
        } else if self.at(TokenKind::Ident)
            && self.current().text == "ns"
            && self.nth(1).kind == TokenKind::Ident
            && self.nth(2).kind == TokenKind::Newline
            && matches!(self.nth(3).kind, TokenKind::String | TokenKind::Ident)
        {
            (
                "the URI of an `ns` declaration must be on its line",
                "the URI is missing here",
                "write the declaration on one line: `ns h http://example.com/h`",
            )
        } else {
            return false;
        };
        let at = self.current().span;
        self.report(
            Diagnostic::new(message, at)
                .with_code("LP001")
                .with_primary_label(label)
                .with_help(help),
        );
        let namespace = self.at(TokenKind::Ident) && self.current().text == "ns";
        self.recover(Recovery::Declaration);
        self.skip_newlines();
        // The URI on the line after `ns h`.
        if namespace && !self.at(TokenKind::Separator) && !self.at(TokenKind::Eof) {
            self.recover(Recovery::Declaration);
            self.skip_newlines();
        }
        true
    }

    /// Skips tokens up to the end of the construct named by `recovery`, tracking
    /// brackets so that only a boundary at the current depth stops the skip.
    fn recover(&mut self, recovery: Recovery) {
        let mut depth = 0usize;
        loop {
            let kind = self.current().kind;
            if kind == TokenKind::Eof {
                return;
            }
            if depth == 0 {
                let boundary = match kind {
                    TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                        recovery != Recovery::Declaration
                    }
                    TokenKind::Comma => recovery == Recovery::ListItem,
                    TokenKind::Newline => {
                        matches!(recovery, Recovery::Declaration | Recovery::LocalDeclaration)
                            || self.newline_ends_expr()
                    }
                    TokenKind::Separator => {
                        matches!(recovery, Recovery::Declaration | Recovery::LocalDeclaration)
                    }
                    _ => false,
                };
                if boundary {
                    return;
                }
            }
            match kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                }
                _ => {}
            }
            self.bump();
        }
    }

    /// Continues a comma-separated list after an item and returns whether
    /// another item follows. A malformed item is reported once and skipped up
    /// to the next `,` or closing delimiter, so the remaining items are still
    /// checked.
    fn continue_list(&mut self, close: TokenKind, trailing_comma: bool, message: &str) -> bool {
        self.skip_newlines();
        if !self.at(TokenKind::Comma) {
            if self.at(close) || self.at(TokenKind::Eof) {
                return false;
            }
            self.error_here(message);
            self.recover(Recovery::ListItem);
            if !self.at(TokenKind::Comma) {
                return false;
            }
        }
        self.bump();
        self.skip_newlines();
        !(trailing_comma && self.at(close))
    }

    /// Consumes an unexpected token, unless it is one an enclosing construct
    /// can resume at, such as a closing delimiter, a separator or `else`.
    fn skip_unexpected(&mut self) {
        if !matches!(
            self.current().kind,
            TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::RBrace
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::Arrow
                | TokenKind::KwElse
                | TokenKind::Newline
                | TokenKind::Separator
                | TokenKind::Eof
        ) {
            self.bump();
        }
    }

    /// Whether `expr` is as deep as an expression may be. Chains of
    /// operators, selectors, calls and `else if` branches are parsed in
    /// loops, so they don't count against the nesting limit, but each link
    /// nests in the tree, and the later passes recurse over it. Reports the
    /// error once, replaces `expr` with an error and skips the rest of
    /// the construct.
    fn too_deep(&mut self, expr: &mut Expr) -> bool {
        if expr.depth.saturating_add(self.depth_base) < Self::MAX_DEPTH {
            return false;
        }
        let at = self.current().span;
        self.report(
            Diagnostic::new(
                format!(
                    "expression nested too deeply: more than {} levels",
                    Self::MAX_DEPTH
                ),
                at,
            )
            .with_code("LP001")
            .with_primary_label("nested too deeply")
            .with_help(
                "each operator, selector, call, `else if` branch and string interpolation in a chain counts one level; split the expression with `var` declarations",
            ),
        );
        *expr = Expr::new(ExprKind::Error, expr.span);
        self.recover(Recovery::NestedCode);
        true
    }

    /// Runs `parse` one nesting level deeper. Past `MAX_NESTING` it reports one
    /// error, skips the rest of the nested construct and returns `fallback`.
    fn nested<T>(&mut self, parse: fn(&mut Self) -> T, fallback: fn(Span) -> T) -> T {
        if self.nesting >= Self::MAX_NESTING {
            let start = self.current().span;
            self.report(
                Diagnostic::new(
                    format!("nesting limit of {} levels exceeded", Self::MAX_NESTING),
                    start,
                )
                .with_code("LP001")
                .with_primary_label("nested too deeply")
                .with_help("move inner parts into `var` or `type` declarations"),
            );
            let before = self.cursor;
            self.recover(Recovery::NestedCode);
            let span = if self.cursor > before {
                start.join(self.previous_span())
            } else {
                start
            };
            return fallback(span);
        }
        self.nesting += 1;
        let result = parse(self);
        self.nesting -= 1;
        result
    }

    fn skip_newlines(&mut self) {
        if self.newline_ends_expr() {
            return;
        }

        while self.at(TokenKind::Newline) {
            self.cursor += 1;
        }
    }

    fn at(&self, kind: TokenKind) -> bool {
        self.current().kind == kind
    }

    fn at_word(&self) -> bool {
        self.current().kind.is_word()
    }

    fn at_any(&self, kinds: &[TokenKind]) -> bool {
        kinds.iter().any(|kind| self.at(*kind))
    }

    /// The kind of the token after the current one, across line breaks.
    fn kind_after_current(&self) -> Option<TokenKind> {
        let here = self.skip_trivia_tokens(self.cursor);
        self.kind_at(self.skip_newline_tokens(here + 1))
    }

    fn next_non_trivia_kind(&self) -> Option<TokenKind> {
        let index = self.skip_newline_tokens(self.cursor + 1);
        self.tokens.get(index).map(|token| token.kind)
    }

    fn skip_newline_tokens(&self, mut index: usize) -> usize {
        while self.tokens.get(index).is_some_and(|token| {
            matches!(
                token.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::Newline
            )
        }) {
            index += 1;
        }
        index
    }

    /// Lookahead over a type expression, used to recognize lambda parameter
    /// lists. It gives up past the nesting limit, like the parser itself.
    fn skip_type_expr_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        if depth >= Self::MAX_NESTING {
            return None;
        }
        self.skip_union_type_tokens(index, depth + 1)
    }

    fn kind_at(&self, index: usize) -> Option<TokenKind> {
        self.tokens.get(index).map(|token| token.kind)
    }

    fn adjacent_at(&self, index: usize) -> bool {
        index > 0
            && self
                .tokens
                .get(index)
                .is_some_and(|token| token.span.start == self.tokens[index - 1].span.end)
    }

    fn skip_union_type_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        let mut index = self.skip_postfix_type_tokens(index, depth)?;
        loop {
            let at = self.skip_newline_tokens(index);
            match self.kind_at(at) {
                Some(TokenKind::Ampersand) => {}
                // `|}` and `|-}` close an object type.
                Some(TokenKind::Pipe)
                    if !(self.adjacent_at(at + 1)
                        && matches!(
                            self.kind_at(at + 1),
                            Some(TokenKind::RBrace | TokenKind::Minus)
                        )) => {}
                _ => return Some(at),
            }
            index = self.skip_postfix_type_tokens(at + 1, depth)?;
        }
    }

    fn skip_postfix_type_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        let mut index = self.skip_primary_type_tokens(index, depth)?;
        loop {
            let at = self.skip_trivia_tokens(index);
            match self.kind_at(at) {
                Some(TokenKind::Dot) => match self.kind_at(at + 1) {
                    Some(kind) if kind.is_word() || kind == TokenKind::String => index = at + 2,
                    _ => return None,
                },
                Some(TokenKind::LBrace) => index = self.skip_balanced_tokens(at)?,
                _ => return Some(index),
            }
        }
    }

    /// From an opening bracket to just after its closing one.
    fn skip_balanced_tokens(&self, mut index: usize) -> Option<usize> {
        let mut depth = 0usize;
        loop {
            match self.kind_at(index)? {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(index + 1);
                    }
                }
                TokenKind::Eof => return None,
                _ => {}
            }
            index += 1;
        }
    }

    /// `<T, U>` from the `<`, or `None` when no well-formed list follows.
    fn skip_type_args_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        if self.kind_at(index)? != TokenKind::Lt {
            return None;
        }
        let mut index = index + 1;
        loop {
            index = self.skip_type_expr_tokens(index, depth)?;
            index = self.skip_newline_tokens(index);
            match self.kind_at(index)? {
                TokenKind::Comma => index += 1,
                TokenKind::Gt | TokenKind::GtEq => return Some(index + 1),
                _ => return None,
            }
        }
    }

    fn skip_primary_type_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        let index = self.skip_newline_tokens(index);
        let token = self.tokens.get(index)?;
        match token.kind {
            TokenKind::Ident => {
                let mut index = index + 1;
                while matches!(
                    self.kind_at(index),
                    Some(TokenKind::Dot | TokenKind::ColonColon)
                ) && self.kind_at(index + 1).is_some_and(TokenKind::is_word)
                {
                    index += 2;
                }
                let at = self.skip_trivia_tokens(index);
                if let Some(end) = self.skip_type_args_tokens(at, depth) {
                    return Some(end);
                }
                Some(index)
            }
            TokenKind::KwTrue | TokenKind::KwFalse | TokenKind::Number | TokenKind::String => {
                Some(index + 1)
            }
            TokenKind::Minus
                if self.kind_at(index + 1) == Some(TokenKind::Number)
                    && self.adjacent_at(index + 1) =>
            {
                Some(index + 2)
            }
            TokenKind::LBrace => self.skip_object_type_tokens(index, depth),
            TokenKind::LParen => self.skip_paren_or_function_type_tokens(index, depth),
            _ => None,
        }
    }

    fn skip_object_type_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        // The marks of closed and ordered objects: `{|`, `{-`, `{-|`,
        // `{||}`, `{--}`.
        let mut index = index + 1;
        while matches!(
            self.kind_at(index),
            Some(TokenKind::Minus | TokenKind::Pipe | TokenKind::OrOr | TokenKind::MinusMinus)
        ) && self.adjacent_at(index)
        {
            index += 1;
        }
        loop {
            index = self.skip_newline_tokens(index);
            // The end, possibly after `|` or `-` marks.
            let mut end = index;
            while matches!(self.kind_at(end), Some(TokenKind::Minus | TokenKind::Pipe)) {
                end += 1;
            }
            if self.kind_at(end) == Some(TokenKind::RBrace) {
                return Some(end + 1);
            }
            // The key: a word, `ns#word`, a string or `(Type)`.
            match self.kind_at(index)? {
                TokenKind::LParen => {
                    index = self.skip_type_expr_tokens(index + 1, depth)?;
                    index = self.skip_newline_tokens(index);
                    if self.kind_at(index)? != TokenKind::RParen {
                        return None;
                    }
                    index += 1;
                }
                TokenKind::String => index += 1,
                kind if kind.is_word() => {
                    index += 1;
                    if self.kind_at(index) == Some(TokenKind::Hash) {
                        index += 2;
                    }
                }
                _ => return None,
            }
            index = self.skip_trivia_tokens(index);
            while matches!(
                self.kind_at(index),
                Some(TokenKind::Star | TokenKind::Question)
            ) {
                index = self.skip_trivia_tokens(index + 1);
            }
            if self.kind_at(index) == Some(TokenKind::At) {
                index = self.skip_trivia_tokens(index + 1);
                index = self.skip_balanced_tokens(index)?;
                index = self.skip_trivia_tokens(index);
            }
            if self.kind_at(index)? != TokenKind::Colon {
                return None;
            }
            index = self.skip_type_expr_tokens(index + 1, depth)?;
            index = self.skip_newline_tokens(index);
            if self.kind_at(index) == Some(TokenKind::Comma) {
                index += 1;
            }
        }
    }

    fn skip_paren_or_function_type_tokens(&self, index: usize, depth: usize) -> Option<usize> {
        let mut index = self.skip_newline_tokens(index + 1);
        let mut saw_comma = false;
        let mut saw_name = false;
        if self.tokens.get(index)?.kind != TokenKind::RParen {
            loop {
                // `name: T` or `name?: T`.
                if self.kind_at(index) == Some(TokenKind::Ident) {
                    let after = self.skip_trivia_tokens(index + 1);
                    match self.kind_at(after) {
                        Some(TokenKind::Colon) => {
                            index = after + 1;
                            saw_name = true;
                        }
                        Some(TokenKind::Question)
                            if self.kind_at(self.skip_trivia_tokens(after + 1))
                                == Some(TokenKind::Colon) =>
                        {
                            index = self.skip_trivia_tokens(after + 1) + 1;
                            saw_name = true;
                        }
                        _ => {}
                    }
                }
                index = self.skip_type_expr_tokens(index, depth)?;
                index = self.skip_newline_tokens(index);
                match self.tokens.get(index)?.kind {
                    TokenKind::Comma => {
                        saw_comma = true;
                        index = self.skip_newline_tokens(index + 1);
                        if self.kind_at(index) == Some(TokenKind::RParen) {
                            break;
                        }
                    }
                    TokenKind::RParen => break,
                    _ => return None,
                }
            }
        }

        if self.tokens.get(index)?.kind != TokenKind::RParen {
            return None;
        }
        index += 1;
        index = self.skip_newline_tokens(index);

        if self
            .tokens
            .get(index)
            .is_some_and(|token| token.kind == TokenKind::Arrow)
        {
            return self.skip_type_expr_tokens(index + 1, depth);
        }

        if saw_comma || saw_name {
            return None;
        }

        Some(index)
    }

    fn current(&self) -> &Token<'a> {
        let index = self.skip_trivia_tokens(self.cursor);
        &self.tokens[index]
    }

    fn nth(&self, offset: usize) -> &Token<'a> {
        let mut index = self.skip_trivia_tokens(self.cursor);
        for _ in 0..offset {
            if index < self.tokens.len().saturating_sub(1) {
                index += 1;
            }
            index = self.skip_trivia_tokens(index);
        }
        index = index.min(self.tokens.len() - 1);
        &self.tokens[index]
    }

    fn bump(&mut self) -> Token<'a> {
        let index = self.skip_trivia_tokens(self.cursor);
        let token = self.tokens[index];
        self.cursor = index;
        if self.cursor < self.tokens.len() - 1 {
            self.cursor += 1;
        }
        self.previous = self.tokens[self.cursor.saturating_sub(1)].span;
        match token.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => self.bracket_depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                self.bracket_depth = self.bracket_depth.saturating_sub(1);
            }
            _ => {}
        }
        token
    }

    fn skip_trivia_tokens(&self, mut index: usize) -> usize {
        while self
            .tokens
            .get(index)
            .is_some_and(|token| matches!(token.kind, TokenKind::Comment | TokenKind::Whitespace))
        {
            index += 1;
        }
        index.min(self.tokens.len().saturating_sub(1))
    }

    fn expect(&mut self, kind: TokenKind, message: impl Into<String>) -> Span {
        if self.at(kind) {
            return self.bump().span;
        }

        self.error_here(message);
        self.current().span
    }

    fn previous_span(&self) -> Span {
        self.previous
    }

    /// A number literal keeps its text: numbers are exact decimals of any
    /// size, and the runtime reads the text (decision D3).
    fn number_literal(&mut self, text: &str, _span: Span) -> String {
        text.to_owned()
    }

    fn error_here(&mut self, message: impl Into<String>) {
        let help = self
            .keyword_spelling_hint()
            .unwrap_or("check the token at this location and the expression just before it");
        self.report(
            Diagnostic::new(message.into(), self.current().span)
                .with_code("LP001")
                .with_primary_label("parser stopped understanding the source here")
                .with_help(help),
        );
    }

    /// When the line up to the current token uses a word that Lina has no
    /// keyword for (`fun f(`, `unless (`, `not x`, `a and b`,
    /// `case 1 ->`, `x match {`), the help that names the Lina spelling.
    fn keyword_spelling_hint(&self) -> Option<&'static str> {
        fn starts_operand(kind: TokenKind) -> bool {
            matches!(
                kind,
                TokenKind::Ident
                    | TokenKind::Number
                    | TokenKind::String
                    | TokenKind::KwNull
                    | TokenKind::KwTrue
                    | TokenKind::KwFalse
                    | TokenKind::LParen
                    | TokenKind::LBracket
                    | TokenKind::LBrace
                    | TokenKind::Bang
                    | TokenKind::Minus
            )
        }
        fn ends_operand(kind: TokenKind) -> bool {
            matches!(
                kind,
                TokenKind::Ident
                    | TokenKind::Number
                    | TokenKind::String
                    | TokenKind::KwNull
                    | TokenKind::KwTrue
                    | TokenKind::KwFalse
                    | TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::RBrace
            )
        }
        let significant = |index: usize| {
            let token = &self.tokens[index];
            !token.kind.is_trivia()
        };
        let current = self.skip_trivia_tokens(self.cursor);
        let mut seen = 0;
        let mut index = current;
        loop {
            let token = &self.tokens[index];
            if token.kind == TokenKind::Newline && index != current {
                return None;
            }
            if significant(index) {
                let next = (index + 1..self.tokens.len())
                    .find(|&next| significant(next))
                    .map(|next| self.tokens[next].kind);
                let previous = (0..index)
                    .rev()
                    .find(|&previous| significant(previous))
                    .map(|previous| self.tokens[previous].kind);
                let after_operand = previous.is_some_and(ends_operand);
                let hint = match (token.kind, token.text) {
                    (TokenKind::Ident, "fun") if next == Some(TokenKind::Ident) => Some("fun"),
                    (TokenKind::Ident, word @ ("unless" | "using"))
                        if next == Some(TokenKind::LParen) =>
                    {
                        Some(word)
                    }
                    (TokenKind::Ident, "not") if next.is_some_and(starts_operand) => Some("not"),
                    (TokenKind::Ident, word @ ("and" | "or" | "mod"))
                        if after_operand && next.is_some_and(starts_operand) =>
                    {
                        Some(word)
                    }
                    (TokenKind::Ident, "case")
                        if next.is_some_and(|kind| {
                            starts_operand(kind)
                                || kind == TokenKind::Ident
                                || kind == TokenKind::Dot
                        }) =>
                    {
                        // `x update { case .a -> … }`
                        let in_update = (0..index)
                            .rev()
                            .filter(|&before| significant(before))
                            .take(2)
                            .map(|before| &self.tokens[before])
                            .collect::<Vec<_>>();
                        if matches!(in_update.as_slice(), [brace, word]
                            if brace.kind == TokenKind::LBrace && word.text == "update")
                        {
                            Some("update-case")
                        } else {
                            Some("case")
                        }
                    }
                    (TokenKind::KwMatch, _) if after_operand && next == Some(TokenKind::LBrace) => {
                        Some("match")
                    }
                    _ => None,
                };
                if let Some(word) = hint {
                    return lina_diagnostics::keyword_spelling_help(word);
                }
                seen += 1;
                if seen > 32 {
                    return None;
                }
            }
            if index == 0 {
                return None;
            }
            index -= 1;
        }
    }

    /// Records a parser diagnostic unless it is a cascade: a second error at
    /// the same token, or an error caused by a nearby lexer error, which the
    /// lexer has already reported.
    fn report(&mut self, diagnostic: Diagnostic) {
        let start = diagnostic.span.start;
        if self.last_error_start == Some(start) {
            return;
        }
        self.last_error_start = Some(start);
        let region = self
            .lexer_error_regions
            .partition_point(|region| region.start <= start);
        if region > 0 && start <= self.lexer_error_regions[region - 1].end {
            return;
        }
        if self.diagnostics.len() < MAX_DIAGNOSTICS {
            self.diagnostics.push(diagnostic);
        } else {
            self.unrecorded += 1;
            self.first_unrecorded.get_or_insert(diagnostic.span);
        }
    }
}

/// The text of a template segment (between interpolations) with its
/// escapes decoded, as the parser decodes string literals.
/// Whether an operand is a literal, and so certainly no function.
fn is_literal_operand(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::String(_)
            | ExprKind::Regex(_)
            | ExprKind::Array(_)
            | ExprKind::Object(_)
    )
}

/// Whether an expression is a selection, which parentheses followed by `[`
/// or `..` end (see `ExprKind::Group`).
fn is_selection(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Member { .. }
            | ExprKind::ImmediateSelect { .. }
            | ExprKind::ImmediateKeyValueSelect { .. }
            | ExprKind::DescendantSelect { .. }
            | ExprKind::Attributes { .. }
            | ExprKind::MetadataSelect { .. }
            | ExprKind::Index { .. }
            | ExprKind::DynamicSelect { .. }
            | ExprKind::DynamicMultiSelect { .. }
            | ExprKind::DynamicAttributeSelect { .. }
            | ExprKind::DynamicKeyValueSelect { .. }
            | ExprKind::Present { .. }
            | ExprKind::AssertPresent { .. }
            | ExprKind::FilterSelect { .. }
            | ExprKind::RangeIndex { .. }
    )
}

pub fn unescape_template_text(raw: &str) -> String {
    if !raw.as_bytes().contains(&b'\\') {
        return raw.to_owned();
    }
    unescape_string(&format!("`{raw}`"))
}

pub fn unescape_string(text: &str) -> String {
    let mut chars = text.chars();
    let quote = chars.next();
    if let Some(quote) = quote
        && !text.as_bytes().contains(&b'\\')
    {
        let body = chars.as_str();
        return body.strip_suffix(quote).unwrap_or(body).to_owned();
    }
    let mut result = String::new();

    while let Some(ch) = chars.next() {
        if Some(ch) == quote && chars.as_str().is_empty() {
            break;
        }

        if ch != '\\' {
            result.push(ch);
            continue;
        }

        let escaped = chars.next().unwrap_or('\\');
        match escaped {
            'n' => result.push('\n'),
            'r' => result.push('\r'),
            't' => result.push('\t'),
            'b' => result.push('\u{8}'),
            'f' => result.push('\u{c}'),
            'u' => match unicode_escape(&mut chars) {
                Some(ch) => result.push(ch),
                // The lexer has reported the invalid escape.
                None => result.push('\u{fffd}'),
            },
            other => result.push(other),
        }
    }

    result
}

/// Decodes the four hex digits after `\\u`, joining a UTF-16 surrogate pair
/// when a low surrogate escape follows a high one.
fn unicode_escape(chars: &mut std::str::Chars<'_>) -> Option<char> {
    fn hex4(chars: &mut std::str::Chars<'_>) -> Option<u32> {
        let digits = chars.as_str().get(..4)?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        for _ in 0..4 {
            chars.next();
        }
        Some(value)
    }

    let high = hex4(chars)?;
    if (0xD800..0xDC00).contains(&high) {
        let rest = chars.as_str();
        if let Some(low_digits) = rest.strip_prefix("\\u") {
            let mut lookahead = low_digits.chars();
            if let Some(low) = hex4(&mut lookahead).filter(|low| (0xDC00..0xE000).contains(low)) {
                for _ in 0..6 {
                    chars.next();
                }
                return char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00));
            }
        }
    }
    char::from_u32(high)
}

fn string_style(text: &str) -> StringStyle {
    match text.chars().next() {
        Some('\'') => StringStyle::SingleQuoted,
        Some('"') => StringStyle::DoubleQuoted,
        Some('`') => StringStyle::Backtick,
        _ => StringStyle::DoubleQuoted,
    }
}

#[cfg(test)]
mod tests;
