//! Analysis of Lina documents on the Lina AST and the workspace
//! module graph. Positions are UTF-16 code units, as LSP requires.

use std::collections::{BTreeMap, HashMap, HashSet};

use lina_ast::{Expr, ExprKind, MatchArm, Module, Pattern, PatternKind, TypeExpr, TypeExprKind};
use lina_diagnostics::Span;
use lina_lexer::lex;
use lina_syntax::{SyntaxKind, TokenKind};
use tower_lsp::lsp_types::*;

use crate::typing::{Workspace, member_completions, shown};

/// Hover for the token at `offset`: keyword and builtin documentation,
/// else the inferred type of the expression the token ends or the `var`
/// it declares.
pub(crate) fn hover(source: &str, offset: usize, workspace: &Workspace) -> Option<Hover> {
    #[cfg(test)]
    test_hooks(source);
    let lexed = lex(source);
    let token = lexed
        .tokens
        .iter()
        .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::Eof)
        .find(|token| token.span.start <= offset && offset <= token.span.end)?;
    let markdown = |value: String| Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: Some(span_to_range(source, token.span)),
    };
    if let Some(contents) = hover_contents(token.kind) {
        return Some(markdown(contents.to_owned()));
    }
    if token.kind != TokenKind::Ident {
        return None;
    }
    let parsed = lina_parser::parse(source);
    let declared = module_symbols(&parsed.module)
        .iter()
        .any(|symbol| symbol.name == token.text);
    if !declared && let Some(builtin) = crate::assist::lina_builtin(&token.text) {
        return Some(markdown(crate::assist::builtin_markdown(builtin, "lina")));
    }
    let typing = workspace.typing(source);
    for var in &parsed.module.vars {
        let name = var_name_span(source, var);
        if name.start <= offset && offset <= name.end {
            let ty = match &var.annotation {
                Some(annotation) => source
                    .get(annotation.span.start..annotation.span.end)
                    .map(str::to_owned),
                None => typing.at(tree_span(var.value.span)).map(shown),
            };
            let detail = match ty {
                Some(ty) => format!("var {}: {ty}", var.name),
                None => format!("var {}", var.name),
            };
            return Some(markdown(format!("```lina\n{detail}\n```\n\n*variable*")));
        }
    }
    if let Some((span, ty)) = typing.innermost_ending_at(offset, token.span.end) {
        let text = source
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = if text.len() > 80 {
            let mut end = 80;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        } else {
            text
        };
        return Some(markdown(format!("```lina\n{text}: {}\n```", shown(ty))));
    }
    None
}

fn tree_span(span: Span) -> lina_tree::Span {
    lina_tree::Span::new(span.start, span.end)
}

/// The name of a `var` declaration.
fn var_name_span(source: &str, var: &lina_ast::VarDecl) -> Span {
    let found = name_within(source, tree_span(var.span), &var.name);
    Span::new(found.start as usize, found.end as usize)
}

/// Quick fixes for unknown names (`LC003`): similar names in scope, and an
/// import of a module file of that name next to the document.
pub(crate) fn code_actions(
    source: &str,
    diagnostics: &[tower_lsp::lsp_types::Diagnostic],
    workspace: &Workspace,
) -> Vec<CodeActionOrCommand> {
    let parsed = lina_parser::parse(source);
    let index = crate::text::LineIndex::new(source);
    let mut candidates: Vec<String> = module_symbols(&parsed.module)
        .into_iter()
        .map(|symbol| symbol.name)
        .collect();
    candidates.push("payload".to_owned());
    for module in
        std::iter::once(lina_runtime::CORE).chain(lina_runtime::LINA_PRELUDE.iter().copied())
    {
        candidates.extend(
            lina_runtime::registry()
                .module_names(module)
                .into_iter()
                .filter(|name| name.bytes().all(is_ident_byte))
                .map(str::to_owned),
        );
    }
    let mut actions = Vec::new();
    for diagnostic in diagnostics {
        if diagnostic.code != Some(NumberOrString::String("LC003".to_owned())) {
            continue;
        }
        let (Some(start), Some(end)) = (
            index.offset(diagnostic.range.start),
            index.offset(diagnostic.range.end),
        ) else {
            continue;
        };
        let name = source.get(start..end).unwrap_or_default().trim();
        if name.is_empty() || !name.bytes().all(is_ident_byte) {
            continue;
        }
        let suggestions = crate::assist::suggestions(name, candidates.iter().map(String::as_str));
        for (position, suggestion) in suggestions.into_iter().enumerate() {
            actions.push(quick_fix(
                format!("Change to `{suggestion}`"),
                workspace,
                diagnostic,
                vec![TextEdit::new(diagnostic.range, suggestion)],
                position == 0,
            ));
        }
        let imported = parsed
            .module
            .imports
            .iter()
            .any(|import| import.name == name);
        if imported {
            continue;
        }
        let Some(dir) = workspace.base_dir() else {
            continue;
        };
        {
            let file = format!("{name}.lina");
            if !workspace.exists(&dir.join(&file)) {
                continue;
            }
            let after = parsed
                .module
                .imports
                .iter()
                .map(|import| import.span.end)
                .max()
                .or_else(|| parsed.module.version_span.map(|span| span.end));
            let line = format!("import {name} from \"./{file}\"");
            actions.push(quick_fix(
                format!("Import `{name}` from \"./{file}\""),
                workspace,
                diagnostic,
                vec![insert_line_after(source, &index, after, &line)],
                false,
            ));
        }
    }
    actions
}

/// The inferred types of top-level `var`s declared without one.
pub(crate) fn inlay_hints(source: &str, range: Range, workspace: &Workspace) -> Vec<InlayHint> {
    let parsed = lina_parser::parse(source);
    let index = crate::text::LineIndex::new(source);
    let start = index.offset(range.start).unwrap_or(0);
    let end = index.offset(range.end).unwrap_or(source.len());
    // The `var`s of the header and of `do` blocks that declare no type.
    let scopes = crate::scope::Scopes::new(source, &parsed.module);
    let untyped: Vec<_> = parsed
        .module
        .vars
        .iter()
        .filter(|var| var.annotation.is_none())
        .map(|var| (var_name_span(source, var), var.value.span))
        .chain(scopes.untyped_locals())
        .filter(|(name, _)| start <= name.start && name.end <= end)
        .collect();
    if untyped.is_empty() {
        return Vec::new();
    }
    let typing = workspace.typing(source);
    untyped
        .into_iter()
        .filter_map(|(name, value)| {
            let ty = typing.at(tree_span(value))?;
            Some(type_hint(index.position(name.end), ty))
        })
        .collect()
}

/// Top-level declarations of a document.
#[allow(deprecated)]
pub(crate) fn document_symbols(source: &str) -> Vec<DocumentSymbol> {
    let parsed = lina_parser::parse(source);
    module_symbols(&parsed.module)
        .into_iter()
        .map(|symbol| DocumentSymbol {
            name: symbol.name,
            detail: None,
            kind: symbol.kind,
            tags: None,
            deprecated: None,
            range: span_to_range(source, symbol.span),
            selection_range: span_to_range(source, symbol.span),
            children: None,
        })
        .collect()
}

/// Formatting edits for a whole document.
pub(crate) fn formatting(source: &str) -> Option<Vec<TextEdit>> {
    let formatted = lina_formatter::format_source(source).ok()?;
    if formatted == *source {
        return Some(Vec::new());
    }
    Some(vec![TextEdit {
        range: full_document_range(source),
        new_text: formatted,
    }])
}

/// Diagnostics of a Lina document: what `lina check` finds (syntax, names,
/// imports, schemas and types), with type errors in untyped code as
/// warnings. Imported modules are read from the open documents first, then
/// from the document's directory and the workspace folders. A name the
/// script neither declares nor imports is an input read when it runs, as
/// for the CLI; one other than `payload` gets an `LC003` warning, in case it
/// is a typo.
pub(crate) fn collect_workspace_diagnostics(
    target_uri: &Url,
    documents: &HashMap<Url, String>,
    roots: &[std::path::PathBuf],
) -> Vec<(Url, Vec<tower_lsp::lsp_types::Diagnostic>)> {
    let Some(source) = documents.get(target_uri) else {
        return vec![(target_uri.clone(), Vec::new())];
    };
    #[cfg(test)]
    test_hooks(source);
    let path = url_to_path(target_uri);
    let overrides = documents
        .iter()
        .filter_map(|(uri, text)| Some((url_to_path(uri)?, text.clone())))
        .collect::<HashMap<_, _>>();
    let engine = crate::cancel::engine(crate::typing::module_roots(target_uri, roots))
        .with_file_overrides(overrides);
    let mut found = engine
        .clone()
        .with_inputs(vec!["payload".to_owned()])
        .analyze(source, path.as_deref());
    if found.iter().any(|diagnostic| diagnostic.code == "LC003") {
        let undefined: Vec<lina::Diagnostic> = found
            .into_iter()
            .filter(|diagnostic| diagnostic.code == "LC003")
            .collect();
        found = engine.analyze(source, path.as_deref());
        for mut diagnostic in undefined {
            if !found
                .iter()
                .any(|other| other.code == "LC003" && other.span == diagnostic.span)
            {
                diagnostic.severity = lina::Severity::Warning;
                diagnostic.help =
                    Some("it is read as an input of that name when the script runs".to_owned());
                found.push(diagnostic);
            }
        }
    }
    let diagnostics = found
        .into_iter()
        .map(|diagnostic| analysis_diagnostic(source, diagnostic))
        .collect();
    vec![(target_uri.clone(), diagnostics)]
}

fn analysis_diagnostic(
    source: &str,
    diagnostic: lina::Diagnostic,
) -> tower_lsp::lsp_types::Diagnostic {
    let span = diagnostic
        .span
        .map(|span| Span::new(span.start as usize, span.end as usize))
        .unwrap_or_else(|| Span::new(0, 0));
    let mut message = diagnostic.message;
    if let Some(help) = &diagnostic.help {
        message.push_str("\nhelp: ");
        message.push_str(help);
    }
    tower_lsp::lsp_types::Diagnostic {
        range: span_to_range(source, span),
        severity: Some(match diagnostic.severity {
            lina::Severity::Error => DiagnosticSeverity::ERROR,
            lina::Severity::Warning => DiagnosticSeverity::WARNING,
        }),
        source: Some("lina".to_owned()),
        code: Some(tower_lsp::lsp_types::NumberOrString::String(
            diagnostic.code.to_owned(),
        )),
        message,
        ..tower_lsp::lsp_types::Diagnostic::default()
    }
}

pub(crate) fn completion_items(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
    workspace: &Workspace,
) -> Vec<CompletionItem> {
    #[cfg(test)]
    test_hooks(source);
    let parsed = lina_parser::parse(source);
    let context = completion_context(source, offset);
    let mut items = BTreeMap::<String, CompletionItem>::new();

    let offset = offset.min(source.len());
    let bytes = source.as_bytes();
    let mut start = offset;
    while start > 0 && is_ident_byte(bytes[start - 1]) {
        start -= 1;
    }
    let after_dot = start > 0 && bytes[start - 1] == b'.';
    let import_alias = context.qualifier.as_deref().filter(|alias| {
        parsed
            .module
            .imports
            .iter()
            .any(|import| import.name == *alias)
    });
    if after_dot && import_alias.is_none() {
        // A selector: the fields of the declared or inferred type.
        return member_completions(source, start - 1, offset, workspace);
    }

    if let Some(alias) = import_alias {
        if let Some(path) = url_to_path(uri) {
            let overrides = documents
                .iter()
                .filter_map(|(uri, source)| url_to_path(uri).map(|path| (path, source.clone())))
                .collect::<BTreeMap<_, _>>();
            if let Ok(modules) = crate::lina_imports::imported_module_definitions(&path, &overrides)
                && let Some(module) = modules.get(alias)
            {
                for item in imported_module_completions(module, context.prefix.as_deref()) {
                    items.insert(item.label.clone(), item);
                }
            }
        }
    } else {
        for item in keyword_completions() {
            if matches_prefix(&item.label, context.prefix.as_deref()) {
                items.insert(item.label.clone(), item);
            }
        }
        for item in builtin_completions() {
            if matches_prefix(&item.label, context.prefix.as_deref()) {
                items.insert(item.label.clone(), item);
            }
        }
        for symbol in module_symbols(&parsed.module) {
            if matches_prefix(&symbol.name, context.prefix.as_deref()) {
                let item = CompletionItem {
                    label: symbol.name.clone(),
                    kind: Some(completion_kind_for_symbol(symbol.kind)),
                    ..CompletionItem::default()
                };
                items.insert(item.label.clone(), item);
            }
        }
        // Names in scope at the cursor: lambda parameters, `do` block
        // locals and pattern bindings. Innermost last, so they win.
        let scopes = crate::scope::Scopes::new(source, &parsed.module);
        for binding in scopes.visible(offset) {
            if matches_prefix(&binding.name, context.prefix.as_deref()) {
                let item = CompletionItem {
                    label: binding.name.clone(),
                    kind: Some(binding.completion_kind()),
                    detail: Some(binding.detail()),
                    documentation: scopes.leading_comment(binding),
                    ..CompletionItem::default()
                };
                items.insert(item.label.clone(), item);
            }
        }
    }

    items.into_values().collect()
}

pub(crate) fn definition_location(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
) -> Option<Location> {
    let lexed = lex(source);
    let token = lexed.tokens.iter().find(|token| {
        token.kind == TokenKind::Ident && token.span.start <= offset && offset <= token.span.end
    })?;

    if let Some(path) = url_to_path(uri) {
        let overrides = documents
            .iter()
            .filter_map(|(uri, source)| url_to_path(uri).map(|path| (path, source.clone())))
            .collect::<BTreeMap<_, _>>();
        if let Ok(definitions) = crate::lina_imports::imported_module_definitions(&path, &overrides)
            && let Some(reference) =
                qualified_reference_qualifier_at(source, token.span.start, token.span.end)
            && let Some(module) = definitions.get(&reference.qualifier)
        {
            let target_uri = Url::from_file_path(&module.path).ok()?;
            return Some(Location::new(
                target_uri,
                Range::new(Position::new(0, 0), Position::new(0, 0)),
            ));
        }
        if let Some(reference) = qualified_reference_at(source, token.span.start, token.span.end)
            && let Ok(definitions) =
                crate::lina_imports::imported_module_definitions(&path, &overrides)
            && let Some(module) = definitions.get(&reference.qualifier)
        {
            let span = module
                .values
                .get(&reference.member)
                .or_else(|| module.types.get(&reference.member))
                .or_else(|| module.schemas.get(&reference.member))
                .copied()
                .or_else(|| {
                    if reference.member == "default" {
                        Some(module.default_value)
                    } else {
                        None
                    }
                });
            if let Some(span) = span {
                let target_source = documents
                    .iter()
                    .find_map(|(candidate_uri, source)| {
                        (url_to_path(candidate_uri).as_ref() == Some(&module.path))
                            .then_some(source.clone())
                    })
                    .or_else(|| crate::lina_imports::read_module_file(&module.path))?;
                let target_uri = Url::from_file_path(&module.path).ok()?;
                return Some(Location::new(
                    target_uri,
                    span_to_range(&target_source, span),
                ));
            }
        }
    }

    let parsed = lina_parser::parse(source);
    // A lambda parameter, a `do` block local or a pattern binding, as
    // scoping resolves the name at the cursor. A `var` of the header is
    // found below, as a top-level declaration.
    let scopes = crate::scope::Scopes::new(source, &parsed.module);
    if let Some(binding) = scopes.definition_at(offset)
        && !binding.header
    {
        return Some(Location::new(
            uri.clone(),
            span_to_range(source, binding.name_span),
        ));
    }
    let symbol = module_symbols(&parsed.module)
        .into_iter()
        .find(|symbol| symbol.name == token.text)?;
    Some(Location::new(
        uri.clone(),
        span_to_range(source, symbol.span),
    ))
}

#[derive(Clone)]
struct ModuleSymbol {
    name: String,
    kind: SymbolKind,
    span: Span,
}

fn module_symbols(module: &Module) -> Vec<ModuleSymbol> {
    let mut symbols = Vec::new();
    for decl in &module.types {
        symbols.push(ModuleSymbol {
            name: decl.name.clone(),
            kind: SymbolKind::CLASS,
            span: decl.span,
        });
    }
    for decl in &module.schemas {
        symbols.push(ModuleSymbol {
            name: decl.name.clone(),
            kind: SymbolKind::INTERFACE,
            span: decl.span,
        });
    }
    for decl in &module.inputs {
        symbols.push(ModuleSymbol {
            name: decl.name.clone(),
            kind: SymbolKind::VARIABLE,
            span: decl.span,
        });
    }
    for decl in module.imports.iter().filter(|decl| decl.alias().is_some()) {
        symbols.push(ModuleSymbol {
            name: decl.name.clone(),
            kind: SymbolKind::MODULE,
            span: decl.span,
        });
    }
    for decl in &module.vars {
        symbols.push(ModuleSymbol {
            name: decl.name.clone(),
            kind: SymbolKind::VARIABLE,
            span: decl.span,
        });
    }
    symbols
}

#[derive(Debug, PartialEq, Eq)]
struct CompletionContext {
    qualifier: Option<String>,
    prefix: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct QualifiedReference {
    qualifier: String,
    member: String,
}

enum SymbolTarget {
    LocalTopLevel {
        path: std::path::PathBuf,
        uri: Url,
        name: String,
        declaration_span: Span,
    },
    ImportAlias {
        path: std::path::PathBuf,
        uri: Url,
        alias: String,
        declaration_span: Span,
    },
    ImportedMember {
        target_path: std::path::PathBuf,
        target_uri: Url,
        member: String,
        declaration_span: Span,
    },
}

fn completion_context(source: &str, offset: usize) -> CompletionContext {
    let offset = offset.min(source.len());
    let bytes = source.as_bytes();
    let mut cursor = offset;
    while cursor > 0 && is_ident_byte(bytes[cursor - 1]) {
        cursor -= 1;
    }
    let prefix = if cursor < offset {
        Some(source[cursor..offset].to_owned())
    } else {
        None
    };
    if cursor == 0 || bytes[cursor - 1] != b'.' {
        return CompletionContext {
            qualifier: None,
            prefix,
        };
    }
    let mut qual_end = cursor - 1;
    while qual_end > 0 && bytes[qual_end - 1].is_ascii_whitespace() {
        qual_end -= 1;
    }
    let mut qual_start = qual_end;
    while qual_start > 0 && is_ident_byte(bytes[qual_start - 1]) {
        qual_start -= 1;
    }
    let qualifier = if qual_start < qual_end {
        Some(source[qual_start..qual_end].to_owned())
    } else {
        None
    };
    CompletionContext { qualifier, prefix }
}

fn qualified_reference_at(
    source: &str,
    token_start: usize,
    token_end: usize,
) -> Option<QualifiedReference> {
    let bytes = source.as_bytes();
    if token_start == 0 || token_end > bytes.len() || bytes[token_start - 1] != b'.' {
        return None;
    }
    let member = source[token_start..token_end].to_owned();
    let mut qual_end = token_start - 1;
    while qual_end > 0 && bytes[qual_end - 1].is_ascii_whitespace() {
        qual_end -= 1;
    }
    let mut qual_start = qual_end;
    while qual_start > 0 && is_ident_byte(bytes[qual_start - 1]) {
        qual_start -= 1;
    }
    if qual_start == qual_end {
        return None;
    }
    Some(QualifiedReference {
        qualifier: source[qual_start..qual_end].to_owned(),
        member,
    })
}

fn qualified_reference_qualifier_at(
    source: &str,
    token_start: usize,
    token_end: usize,
) -> Option<QualifiedReference> {
    let bytes = source.as_bytes();
    if token_end >= bytes.len() || bytes[token_end] != b'.' {
        return None;
    }
    let qualifier = source[token_start..token_end].to_owned();
    let mut member_start = token_end + 1;
    while member_start < bytes.len() && bytes[member_start].is_ascii_whitespace() {
        member_start += 1;
    }
    let mut member_end = member_start;
    while member_end < bytes.len() && is_ident_byte(bytes[member_end]) {
        member_end += 1;
    }
    if member_start == member_end {
        return None;
    }
    Some(QualifiedReference {
        qualifier,
        member: source[member_start..member_end].to_owned(),
    })
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn matches_prefix(label: &str, prefix: Option<&str>) -> bool {
    prefix.is_none_or(|prefix| label.starts_with(prefix))
}

pub(crate) fn reference_locations(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
) -> Vec<Location> {
    let Some(target) = resolve_symbol_target(uri, source, offset, documents) else {
        return Vec::new();
    };
    let references = collect_symbol_references(&target, documents);
    references
        .into_iter()
        .map(|reference| {
            Location::new(
                reference.uri,
                span_to_range(&reference.source, reference.span),
            )
        })
        .collect()
}

pub(crate) fn rename_workspace_edit(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
    new_name: &str,
) -> Option<WorkspaceEdit> {
    let target = resolve_symbol_target(uri, source, offset, documents)?;
    let edits = collect_symbol_references(&target, documents)
        .into_iter()
        .fold(
            HashMap::<Url, Vec<TextEdit>>::new(),
            |mut edits, reference| {
                edits.entry(reference.uri).or_default().push(TextEdit {
                    range: span_to_range(&reference.source, reference.span),
                    new_text: new_name.to_owned(),
                });
                edits
            },
        );

    (!edits.is_empty()).then_some(WorkspaceEdit {
        changes: Some(edits),
        document_changes: None,
        change_annotations: None,
    })
}

pub(crate) fn prepare_rename(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
) -> Option<PrepareRenameResponse> {
    let target = resolve_symbol_target(uri, source, offset, documents)?;
    let span = match target {
        SymbolTarget::LocalTopLevel {
            uri: target_uri,
            name,
            declaration_span,
            ..
        } if target_uri == *uri => local_symbol_occurrences(source, &name)
            .into_iter()
            .find(|span| span_contains_offset(*span, offset))
            .unwrap_or(declaration_span),
        SymbolTarget::ImportAlias { alias, .. } => import_alias_occurrences(source, &alias)
            .into_iter()
            .find(|span| span_contains_offset(*span, offset))?,
        SymbolTarget::ImportedMember { member, .. } => {
            let (alias, _) = alias_and_member_at(source, offset)?;
            qualified_member_occurrences(source, &alias, &member)
                .into_iter()
                .find(|span| span_contains_offset(*span, offset))?
        }
        _ => return None,
    };
    let range = span_to_range(source, span);
    let placeholder = source.get(span.start..span.end)?.to_owned();
    Some(PrepareRenameResponse::RangeWithPlaceholder { range, placeholder })
}

pub(crate) fn document_highlights(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
) -> Vec<DocumentHighlight> {
    let Some(target) = resolve_symbol_target(uri, source, offset, documents) else {
        return Vec::new();
    };
    match target {
        SymbolTarget::LocalTopLevel {
            uri: target_uri,
            name,
            declaration_span,
            ..
        } if &target_uri == uri => {
            let declaration = declaration_span;
            local_symbol_occurrences(source, &name)
                .into_iter()
                .map(|span| DocumentHighlight {
                    range: span_to_range(source, span),
                    kind: Some(if span == declaration {
                        DocumentHighlightKind::WRITE
                    } else {
                        DocumentHighlightKind::READ
                    }),
                })
                .collect()
        }
        SymbolTarget::ImportAlias {
            alias,
            declaration_span,
            ..
        } => import_alias_occurrences(source, &alias)
            .into_iter()
            .map(|span| DocumentHighlight {
                range: span_to_range(source, span),
                kind: Some(if span == declaration_span {
                    DocumentHighlightKind::WRITE
                } else {
                    DocumentHighlightKind::READ
                }),
            })
            .collect(),
        SymbolTarget::ImportedMember { member, .. } => {
            let Some((alias, _)) = alias_and_member_at(source, offset) else {
                return Vec::new();
            };
            qualified_member_occurrences(source, &alias, &member)
                .into_iter()
                .map(|span| DocumentHighlight {
                    range: span_to_range(source, span),
                    kind: Some(DocumentHighlightKind::READ),
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn resolve_symbol_target(
    uri: &Url,
    source: &str,
    offset: usize,
    documents: &HashMap<Url, String>,
) -> Option<SymbolTarget> {
    let path = url_to_path(uri)?;
    let lexed = lex(source);
    let token = lexed.tokens.iter().find(|token| {
        token.kind == TokenKind::Ident && token.span.start <= offset && offset <= token.span.end
    })?;
    let parsed = lina_parser::parse(source);

    if let Some(reference) =
        qualified_reference_qualifier_at(source, token.span.start, token.span.end)
    {
        let symbol = module_symbols(&parsed.module).into_iter().find(|symbol| {
            symbol.kind == SymbolKind::MODULE && symbol.name == reference.qualifier
        })?;
        return Some(SymbolTarget::ImportAlias {
            path,
            uri: uri.clone(),
            alias: reference.qualifier,
            declaration_span: symbol.span,
        });
    }

    if let Some(reference) = qualified_reference_at(source, token.span.start, token.span.end) {
        let overrides = documents
            .iter()
            .filter_map(|(candidate_uri, source)| {
                url_to_path(candidate_uri).map(|path| (path, source.clone()))
            })
            .collect::<BTreeMap<_, _>>();
        let definitions =
            crate::lina_imports::imported_module_definitions(&path, &overrides).ok()?;
        let module = definitions.get(&reference.qualifier)?;
        let span = module
            .values
            .get(&reference.member)
            .or_else(|| module.types.get(&reference.member))
            .or_else(|| module.schemas.get(&reference.member))
            .copied()
            .or_else(|| (reference.member == "default").then_some(module.default_value))?;
        let target_uri = Url::from_file_path(&module.path).ok()?;
        return Some(SymbolTarget::ImportedMember {
            target_path: module.path.clone(),
            target_uri,
            member: reference.member,
            declaration_span: span,
        });
    }

    let symbol = module_symbols(&parsed.module)
        .into_iter()
        .find(|symbol| symbol.name == token.text)?;
    if symbol.kind == SymbolKind::MODULE {
        return Some(SymbolTarget::ImportAlias {
            path,
            uri: uri.clone(),
            alias: symbol.name,
            declaration_span: symbol.span,
        });
    }
    Some(SymbolTarget::LocalTopLevel {
        path,
        uri: uri.clone(),
        name: symbol.name,
        declaration_span: symbol.span,
    })
}

#[derive(Clone)]
struct SymbolReference {
    uri: Url,
    source: String,
    span: Span,
}

fn collect_symbol_references(
    target: &SymbolTarget,
    documents: &HashMap<Url, String>,
) -> Vec<SymbolReference> {
    match target {
        SymbolTarget::LocalTopLevel {
            path,
            uri,
            name,
            declaration_span,
        } => {
            let mut references = Vec::new();
            if let Some(source) = source_for_path(documents, path) {
                references.extend(local_symbol_occurrences(&source, name).into_iter().map(
                    |span| SymbolReference {
                        uri: uri.clone(),
                        source: source.clone(),
                        span,
                    },
                ));
            } else {
                references.push(SymbolReference {
                    uri: uri.clone(),
                    source: crate::lina_imports::read_module_file(path).unwrap_or_default(),
                    span: *declaration_span,
                });
            }
            references.extend(imported_member_references_in_open_docs(
                path, name, documents,
            ));
            dedup_references(references)
        }
        SymbolTarget::ImportAlias {
            uri,
            alias,
            declaration_span,
            path,
        } => {
            let source = source_for_path(documents, path)
                .or_else(|| crate::lina_imports::read_module_file(path))
                .unwrap_or_default();
            import_alias_occurrences(&source, alias)
                .into_iter()
                .chain(std::iter::once(*declaration_span))
                .map(|span| SymbolReference {
                    uri: uri.clone(),
                    source: source.clone(),
                    span,
                })
                .collect::<Vec<_>>()
        }
        SymbolTarget::ImportedMember {
            target_path,
            target_uri,
            member,
            declaration_span,
        } => {
            let target_source = source_for_path(documents, target_path)
                .or_else(|| crate::lina_imports::read_module_file(target_path))
                .unwrap_or_default();
            let mut references = local_symbol_occurrences(&target_source, member)
                .into_iter()
                .map(|span| SymbolReference {
                    uri: target_uri.clone(),
                    source: target_source.clone(),
                    span,
                })
                .collect::<Vec<_>>();
            if !references
                .iter()
                .any(|reference| reference.span == *declaration_span)
            {
                references.push(SymbolReference {
                    uri: target_uri.clone(),
                    source: target_source,
                    span: *declaration_span,
                });
            }
            references.extend(imported_member_references_in_open_docs(
                target_path,
                member,
                documents,
            ));
            dedup_references(references)
        }
    }
}

fn dedup_references(references: Vec<SymbolReference>) -> Vec<SymbolReference> {
    let mut seen = BTreeMap::<(String, usize, usize), SymbolReference>::new();
    for reference in references {
        seen.entry((
            reference.uri.to_string(),
            reference.span.start,
            reference.span.end,
        ))
        .or_insert(reference);
    }
    seen.into_values().collect()
}

fn source_for_path(documents: &HashMap<Url, String>, path: &std::path::Path) -> Option<String> {
    documents.iter().find_map(|(uri, source)| {
        (url_to_path(uri).as_deref() == Some(path)).then_some(source.clone())
    })
}

fn imported_member_references_in_open_docs(
    target_path: &std::path::Path,
    member: &str,
    documents: &HashMap<Url, String>,
) -> Vec<SymbolReference> {
    let mut references = Vec::new();
    for (uri, source) in documents {
        let Some(doc_path) = url_to_path(uri) else {
            continue;
        };
        for alias in import_aliases_for_target(&doc_path, source, target_path) {
            references.extend(
                qualified_member_occurrences(source, &alias, member)
                    .into_iter()
                    .map(|span| SymbolReference {
                        uri: uri.clone(),
                        source: source.clone(),
                        span,
                    }),
            );
        }
    }
    references
}

fn import_aliases_for_target(
    doc_path: &std::path::Path,
    source: &str,
    target_path: &std::path::Path,
) -> Vec<String> {
    let parsed = lina_parser::parse(source);
    parsed
        .module
        .imports
        .into_iter()
        .filter_map(|import| {
            let resolved = crate::lina_imports::resolve_import_path(doc_path, &import.path).ok()?;
            (resolved == target_path && import.alias().is_some()).then_some(import.name)
        })
        .collect()
}

fn local_symbol_occurrences(source: &str, name: &str) -> Vec<Span> {
    let lexed = lex(source);
    lexed
        .tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Ident && token.text == name)
        .filter(|token| {
            qualified_reference_at(source, token.span.start, token.span.end).is_none()
                && qualified_reference_qualifier_at(source, token.span.start, token.span.end)
                    .is_none()
        })
        .map(|token| token.span)
        .collect()
}

fn import_alias_occurrences(source: &str, alias: &str) -> Vec<Span> {
    let parsed = lina_parser::parse(source);
    let declaration = module_symbols(&parsed.module)
        .into_iter()
        .find(|symbol| symbol.kind == SymbolKind::MODULE && symbol.name == alias)
        .map(|symbol| symbol.span);
    let lexed = lex(source);
    let mut spans = declaration.into_iter().collect::<Vec<_>>();
    spans.extend(
        lexed
            .tokens
            .iter()
            .filter(|token| token.kind == TokenKind::Ident && token.text == alias)
            .filter(|token| {
                qualified_reference_qualifier_at(source, token.span.start, token.span.end)
                    .as_ref()
                    .is_some_and(|reference| reference.qualifier == alias)
            })
            .map(|token| token.span),
    );
    spans
}

fn qualified_member_occurrences(source: &str, alias: &str, member: &str) -> Vec<Span> {
    let lexed = lex(source);
    lexed
        .tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Ident && token.text == member)
        .filter(|token| {
            qualified_reference_at(source, token.span.start, token.span.end)
                .as_ref()
                .is_some_and(|reference| reference.qualifier == alias && reference.member == member)
        })
        .map(|token| token.span)
        .collect()
}

fn alias_and_member_at(source: &str, offset: usize) -> Option<(String, String)> {
    let lexed = lex(source);
    let token = lexed.tokens.iter().find(|token| {
        token.kind == TokenKind::Ident && token.span.start <= offset && offset <= token.span.end
    })?;
    qualified_reference_at(source, token.span.start, token.span.end)
        .map(|reference| (reference.qualifier, reference.member))
        .or_else(|| {
            qualified_reference_qualifier_at(source, token.span.start, token.span.end)
                .map(|reference| (reference.qualifier, reference.member))
        })
}

fn imported_module_completions(
    module: &crate::lina_imports::ImportedModuleDefinitions,
    prefix: Option<&str>,
) -> Vec<CompletionItem> {
    let mut items = BTreeMap::new();
    let mut add = |name: &str, kind: CompletionItemKind| {
        if matches_prefix(name, prefix) {
            items.insert(
                name.to_owned(),
                CompletionItem {
                    label: name.to_owned(),
                    kind: Some(kind),
                    ..CompletionItem::default()
                },
            );
        }
    };
    for (name, kind) in &module.value_kinds {
        add(name, *kind);
    }
    for name in module.types.keys() {
        add(name, CompletionItemKind::CLASS);
    }
    for name in module.schemas.keys() {
        add(name, CompletionItemKind::INTERFACE);
    }
    items.into_values().collect()
}

fn completion_kind_for_symbol(kind: SymbolKind) -> CompletionItemKind {
    match kind {
        SymbolKind::CLASS => CompletionItemKind::CLASS,
        SymbolKind::INTERFACE => CompletionItemKind::INTERFACE,
        SymbolKind::MODULE => CompletionItemKind::MODULE,
        _ => CompletionItemKind::VARIABLE,
    }
}

#[allow(deprecated)]
pub(crate) fn workspace_symbol_items(
    documents: &HashMap<Url, String>,
    query: &str,
) -> Vec<SymbolInformation> {
    let query = query.to_lowercase();
    let overrides = documents
        .iter()
        .filter_map(|(uri, source)| url_to_path(uri).map(|path| (path, source.clone())))
        .collect::<BTreeMap<_, _>>();
    let mut symbols = Vec::new();

    for (uri, source) in documents.iter() {
        let parsed = lina_parser::parse(source);
        for symbol in module_symbols(&parsed.module) {
            if !query.is_empty() && !symbol.name.to_lowercase().contains(&query) {
                continue;
            }
            symbols.push(SymbolInformation {
                name: symbol.name,
                kind: symbol.kind,
                tags: None,
                deprecated: None,
                location: Location::new(uri.clone(), span_to_range(source, symbol.span)),
                container_name: None,
            });
        }

        let Some(path) = url_to_path(uri) else {
            continue;
        };
        let Ok(definitions) = crate::lina_imports::imported_module_definitions(&path, &overrides)
        else {
            continue;
        };
        for (alias, module) in definitions {
            let target_uri = match Url::from_file_path(&module.path) {
                Ok(uri) => uri,
                Err(_) => continue,
            };
            let target_source = documents
                .iter()
                .find_map(|(candidate_uri, source)| {
                    (url_to_path(candidate_uri).as_ref() == Some(&module.path))
                        .then_some(source.clone())
                })
                .or_else(|| crate::lina_imports::read_module_file(&module.path));
            let Some(target_source) = target_source else {
                continue;
            };

            for (name, span) in module.values {
                if !query.is_empty() && !name.to_lowercase().contains(&query) {
                    continue;
                }
                symbols.push(SymbolInformation {
                    name,
                    kind: SymbolKind::VARIABLE,
                    tags: None,
                    deprecated: None,
                    location: Location::new(
                        target_uri.clone(),
                        span_to_range(&target_source, span),
                    ),
                    container_name: Some(alias.clone()),
                });
            }
            for (name, span) in module.types {
                if !query.is_empty() && !name.to_lowercase().contains(&query) {
                    continue;
                }
                symbols.push(SymbolInformation {
                    name,
                    kind: SymbolKind::CLASS,
                    tags: None,
                    deprecated: None,
                    location: Location::new(
                        target_uri.clone(),
                        span_to_range(&target_source, span),
                    ),
                    container_name: Some(alias.clone()),
                });
            }
            for (name, span) in module.schemas {
                if !query.is_empty() && !name.to_lowercase().contains(&query) {
                    continue;
                }
                symbols.push(SymbolInformation {
                    name,
                    kind: SymbolKind::INTERFACE,
                    tags: None,
                    deprecated: None,
                    location: Location::new(
                        target_uri.clone(),
                        span_to_range(&target_source, span),
                    ),
                    container_name: Some(alias.clone()),
                });
            }
        }
    }

    symbols
}

pub(crate) fn url_to_path(uri: &Url) -> Option<std::path::PathBuf> {
    let path = uri.to_file_path().ok()?;
    crate::lina_imports::normalize_path(&path).ok()
}

pub(crate) fn span_to_range(source: &str, span: Span) -> Range {
    Range::new(
        offset_to_position(source, span.start),
        offset_to_position(source, span.end),
    )
}

pub(crate) fn offset_to_position(source: &str, target: usize) -> Position {
    crate::text::offset_to_position(source, target)
}

pub(crate) fn position_to_offset(source: &str, position: Position) -> Option<usize> {
    crate::text::position_to_offset(source, position)
}

fn full_document_range(source: &str) -> Range {
    Range::new(
        Position::new(0, 0),
        offset_to_position(source, source.len()),
    )
}

pub(crate) fn semantic_token_legend() -> SemanticTokensLegend {
    SemanticTokensLegend {
        token_types: semantic_token_types(),
        token_modifiers: Vec::new(),
    }
}

pub(crate) fn folding_ranges(source: &str) -> Vec<FoldingRange> {
    let parsed = lina_parser::parse(source);
    let mut seen = BTreeMap::<(u32, u32), FoldingRange>::new();
    let mut spans = delimiter_spans(source);
    collect_module_folding_spans(&parsed.module, &mut spans);

    for span in spans {
        let range = span_to_range(source, span);
        if range.start.line >= range.end.line {
            continue;
        }
        seen.entry((range.start.line, range.end.line))
            .or_insert_with(|| FoldingRange {
                start_line: range.start.line,
                start_character: None,
                end_line: range.end.line,
                end_character: None,
                kind: None,
                collapsed_text: None,
            });
    }

    seen.into_values().collect()
}

pub(crate) fn selection_range_chain(source: &str, position: Position) -> SelectionRange {
    let Some(offset) = position_to_offset(source, position) else {
        return SelectionRange {
            range: full_document_range(source),
            parent: None,
        };
    };

    let parsed = lina_parser::parse(source);
    let mut ranges = Vec::new();
    if let Some(token) = token_span_at_offset(source, offset) {
        push_unique_range(&mut ranges, span_to_range(source, token));
    }
    let mut delimiter_ranges = delimiter_spans(source)
        .into_iter()
        .filter(|span| span_contains_offset(*span, offset))
        .collect::<Vec<_>>();
    delimiter_ranges.sort_by_key(|span| (span.end - span.start, span.start));
    for span in delimiter_ranges {
        push_unique_range(&mut ranges, span_to_range(source, span));
    }
    collect_module_selection_ranges(source, &parsed.module, offset, &mut ranges);
    push_unique_range(&mut ranges, full_document_range(source));
    let ranges = nested_ranges(ranges);

    build_selection_range_chain(&ranges).unwrap_or(SelectionRange {
        range: full_document_range(source),
        parent: None,
    })
}

pub(crate) fn signature_help(source: &str, offset: usize) -> Option<SignatureHelp> {
    let call = crate::assist::call_context(source, offset);
    // A function the document declares (`var f = (x) -> …`, in the header
    // or a `do` block) wins over a builtin of the same name.
    if let Some(call) = &call
        && let [name] = call.callee.as_slice()
    {
        let parsed = lina_parser::parse(source);
        let scopes = crate::scope::Scopes::new(source, &parsed.module);
        if let Some(binding) = scopes.resolve(name, offset) {
            let signature = binding.signature.as_deref()?;
            return crate::assist::signature_help(
                vec![crate::assist::signature_information(
                    signature,
                    scopes.leading_comment(binding),
                )],
                call.argument,
            );
        }
    }
    if let Some(call) = call
        && let [name] = call.callee.as_slice()
        && let Some(builtin) = crate::assist::lina_builtin(name)
    {
        return crate::assist::signature_help(
            crate::assist::builtin_signatures(builtin),
            call.argument,
        );
    }
    let call = builtin_call_context(source, offset)?;
    let signature = builtin_signature_information(&call.name)?;
    Some(SignatureHelp {
        signatures: vec![signature],
        active_signature: Some(0),
        active_parameter: Some(call.argument_index),
    })
}

pub(crate) fn document_links(uri: &Url, source: &str) -> Vec<DocumentLink> {
    let Some(base_path) = url_to_path(uri) else {
        return Vec::new();
    };
    let parsed = lina_parser::parse(source);
    let lexed = lex(source);
    let mut links = Vec::new();

    for import in &parsed.module.imports {
        let Some(target_path) =
            crate::lina_imports::resolve_import_path(&base_path, &import.path).ok()
        else {
            continue;
        };
        let Ok(target_uri) = Url::from_file_path(target_path) else {
            continue;
        };
        let Some(range) = first_string_token_range_in_span(source, &lexed.tokens, import.span)
        else {
            continue;
        };
        links.push(DocumentLink {
            range,
            target: Some(target_uri),
            tooltip: Some("Open imported Lina module".to_owned()),
            data: None,
        });
    }

    for schema in &parsed.module.schemas {
        let Some(raw_path) = schema.source_path.as_deref() else {
            continue;
        };
        let Some(target_path) = crate::lina_imports::resolve_import_path(&base_path, raw_path).ok()
        else {
            continue;
        };
        let Ok(target_uri) = Url::from_file_path(target_path) else {
            continue;
        };
        let Some(range) = first_string_token_range_in_span(source, &lexed.tokens, schema.span)
        else {
            continue;
        };
        links.push(DocumentLink {
            range,
            target: Some(target_uri),
            tooltip: Some("Open external schema source".to_owned()),
            data: None,
        });
    }

    links
}

fn build_selection_range_chain(ranges: &[Range]) -> Option<SelectionRange> {
    let mut parent = None;
    for range in ranges.iter().rev() {
        parent = Some(SelectionRange {
            range: *range,
            parent: parent.map(Box::new),
        });
    }
    parent
}

/// Orders the collected ranges from innermost to outermost and drops any range
/// that doesn't contain the one before it, so the chain only ever expands.
/// Token, delimiter and syntax-tree ranges are collected in different orders.
fn nested_ranges(mut ranges: Vec<Range>) -> Vec<Range> {
    let key = |position: Position| (position.line, position.character);
    let contains = |outer: &Range, inner: &Range| {
        key(outer.start) <= key(inner.start) && key(outer.end) >= key(inner.end)
    };
    // Every range contains the cursor, so a later start, then an earlier end,
    // puts each range before the ranges that contain it.
    ranges.sort_by_key(|range| (std::cmp::Reverse(key(range.start)), key(range.end)));
    let mut nested: Vec<Range> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match nested.last() {
            Some(last) if *last == range || !contains(&range, last) => {}
            _ => nested.push(range),
        }
    }
    nested
}

fn push_unique_range(ranges: &mut Vec<Range>, range: Range) {
    if ranges.last().copied() != Some(range) {
        ranges.push(range);
    }
}

fn span_contains_offset(span: Span, offset: usize) -> bool {
    span.start <= offset && offset < span.end
}

fn token_span_at_offset(source: &str, offset: usize) -> Option<Span> {
    let lexed = lex(source);
    lexed
        .tokens
        .into_iter()
        .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::Eof)
        .find(|token| {
            token.span.start <= offset
                && (offset < token.span.end || (offset == token.span.end && token.span.start == 0))
        })
        .map(|token| token.span)
}

#[derive(Debug)]
struct BuiltinCallContext {
    name: String,
    argument_index: u32,
}

fn builtin_call_context(source: &str, offset: usize) -> Option<BuiltinCallContext> {
    #[derive(Clone)]
    struct Frame {
        callee: Option<String>,
        argument_index: u32,
    }

    let lexed = lex(source);
    let mut frames = Vec::<Frame>::new();
    let mut previous_significant: Option<lina_syntax::Token> = None;

    for token in lexed
        .tokens
        .into_iter()
        .take_while(|token| token.span.start < offset)
    {
        if token.kind.is_trivia() || token.kind == TokenKind::Eof {
            continue;
        }
        match token.kind {
            TokenKind::LParen => {
                let callee = previous_significant
                    .as_ref()
                    .and_then(|prev| (prev.kind == TokenKind::Ident).then(|| prev.text.clone()));
                frames.push(Frame {
                    callee,
                    argument_index: 0,
                });
            }
            TokenKind::Comma => {
                if let Some(frame) = frames.last_mut() {
                    frame.argument_index += 1;
                }
            }
            TokenKind::RParen => {
                frames.pop();
            }
            _ => {}
        }
        previous_significant = Some(token);
    }

    let frame = frames.last()?;
    let name = frame.callee.clone()?;
    crate::assist::lina_builtin(&name)?;
    Some(BuiltinCallContext {
        name,
        argument_index: frame.argument_index,
    })
}

fn builtin_signature_information(name: &str) -> Option<SignatureInformation> {
    let builtin = crate::assist::lina_builtin(name)?;
    crate::assist::builtin_signatures(builtin)
        .into_iter()
        .next()
}

fn delimiter_spans(source: &str) -> Vec<Span> {
    let lexed = lex(source);
    let mut stack = Vec::<(TokenKind, Span)>::new();
    let mut spans = Vec::new();

    for token in lexed.tokens {
        match token.kind {
            TokenKind::LBrace | TokenKind::LBracket | TokenKind::LParen => {
                stack.push((token.kind, token.span));
            }
            TokenKind::RBrace => {
                if let Some(index) = stack
                    .iter()
                    .rposition(|(kind, _)| *kind == TokenKind::LBrace)
                {
                    let (_, start) = stack.remove(index);
                    spans.push(start.join(token.span));
                }
            }
            TokenKind::RBracket => {
                if let Some(index) = stack
                    .iter()
                    .rposition(|(kind, _)| *kind == TokenKind::LBracket)
                {
                    let (_, start) = stack.remove(index);
                    spans.push(start.join(token.span));
                }
            }
            TokenKind::RParen => {
                if let Some(index) = stack
                    .iter()
                    .rposition(|(kind, _)| *kind == TokenKind::LParen)
                {
                    let (_, start) = stack.remove(index);
                    spans.push(start.join(token.span));
                }
            }
            _ => {}
        }
    }

    spans
}

fn first_string_token_range_in_span(
    source: &str,
    tokens: &[lina_syntax::Token],
    span: Span,
) -> Option<Range> {
    tokens
        .iter()
        .find(|token| {
            token.kind == TokenKind::String
                && token.span.start >= span.start
                && token.span.end <= span.end
        })
        .map(|token| span_to_range(source, token.span))
}

fn collect_module_folding_spans(module: &Module, spans: &mut Vec<Span>) {
    spans.extend(module.types.iter().map(|decl| decl.span));
    spans.extend(module.schemas.iter().map(|decl| decl.span));
    spans.extend(module.inputs.iter().map(|decl| decl.span));
    spans.extend(module.vars.iter().map(|decl| decl.span));
    for decl in &module.types {
        collect_type_folding_spans(&decl.target, spans);
    }
    for decl in &module.schemas {
        collect_type_folding_spans(&decl.target, spans);
    }
    for decl in &module.inputs {
        collect_type_folding_spans(&decl.annotation, spans);
    }
    for decl in &module.vars {
        collect_expr_folding_spans(&decl.value, spans);
    }
    if let Some(body) = &module.body {
        collect_expr_folding_spans(body, spans);
    }
}

fn collect_type_folding_spans(ty: &TypeExpr, spans: &mut Vec<Span>) {
    match &ty.kind {
        TypeExprKind::Array(inner) => {
            spans.push(ty.span);
            collect_type_folding_spans(inner, spans);
        }
        TypeExprKind::Applied { args, .. } => {
            spans.push(ty.span);
            for arg in args {
                collect_type_folding_spans(arg, spans);
            }
        }
        TypeExprKind::Object { fields, .. } => {
            spans.push(ty.span);
            for field in fields {
                spans.push(field.span);
                collect_type_folding_spans(&field.ty, spans);
            }
        }
        TypeExprKind::Function { params, result } => {
            spans.push(ty.span);
            for param in params {
                collect_type_folding_spans(&param.ty, spans);
            }
            collect_type_folding_spans(result, spans);
        }
        TypeExprKind::Union(members) | TypeExprKind::Intersection(members) => {
            spans.push(ty.span);
            for member in members {
                collect_type_folding_spans(member, spans);
            }
        }
        TypeExprKind::Select { target: inner, .. } | TypeExprKind::Metadata { ty: inner, .. } => {
            spans.push(ty.span);
            collect_type_folding_spans(inner, spans);
        }
        _ => {}
    }
}

fn collect_expr_folding_spans(expr: &Expr, spans: &mut Vec<Span>) {
    match &expr.kind {
        ExprKind::Array(items) => {
            spans.push(expr.span);
            for item in items {
                collect_expr_folding_spans(item, spans);
            }
        }
        ExprKind::Object(fields) => {
            spans.push(expr.span);
            for field in fields {
                spans.push(field.span);
                if let Some(key) = &field.dynamic_key {
                    collect_expr_folding_spans(key, spans);
                }
                collect_expr_folding_spans(&field.value, spans);
                if let Some(condition) = &field.condition {
                    collect_expr_folding_spans(condition, spans);
                }
            }
        }
        ExprKind::Unary { expr, .. } => collect_expr_folding_spans(expr, spans),
        ExprKind::Binary { left, right, .. } => {
            collect_expr_folding_spans(left, spans);
            collect_expr_folding_spans(right, spans);
        }
        ExprKind::Member { object, .. }
        | ExprKind::ImmediateSelect { object, .. }
        | ExprKind::ImmediateKeyValueSelect { object, .. }
        | ExprKind::DescendantSelect { object, .. }
        | ExprKind::Attributes { object, .. }
        | ExprKind::MetadataSelect { object, .. }
        | ExprKind::Group(object)
        | ExprKind::Present { object }
        | ExprKind::AssertPresent { object } => collect_expr_folding_spans(object, spans),
        ExprKind::Metadata { value, metadata } => {
            collect_expr_folding_spans(value, spans);
            collect_expr_folding_spans(metadata, spans);
        }
        ExprKind::Index { object, index }
        | ExprKind::DynamicSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicMultiSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicAttributeSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicKeyValueSelect {
            object,
            selector: index,
        } => {
            collect_expr_folding_spans(object, spans);
            collect_expr_folding_spans(index, spans);
        }
        ExprKind::FilterSelect { object, predicate } => {
            spans.push(expr.span);
            collect_expr_folding_spans(object, spans);
            collect_expr_folding_spans(predicate, spans);
        }
        ExprKind::RangeIndex { object, start, end } => {
            collect_expr_folding_spans(object, spans);
            collect_expr_folding_spans(start, spans);
            collect_expr_folding_spans(end, spans);
        }
        ExprKind::InfixCall { left, right, .. } => {
            collect_expr_folding_spans(left, spans);
            collect_expr_folding_spans(right, spans);
        }
        ExprKind::Call { callee, args } => {
            collect_expr_folding_spans(callee, spans);
            for arg in args {
                collect_expr_folding_spans(arg, spans);
            }
        }
        ExprKind::Lambda(lambda) => {
            spans.push(lambda.span);
            collect_expr_folding_spans(&lambda.body, spans);
        }
        ExprKind::Transform {
            input, function, ..
        } => {
            spans.push(expr.span);
            collect_expr_folding_spans(input, spans);
            collect_expr_folding_spans(function, spans);
        }
        ExprKind::Update { object, fields } => {
            spans.push(expr.span);
            collect_expr_folding_spans(object, spans);
            for field in fields {
                spans.push(field.span);
                collect_expr_folding_spans(&field.value, spans);
            }
        }
        ExprKind::Match { value, arms } => {
            spans.push(expr.span);
            collect_expr_folding_spans(value, spans);
            for arm in arms {
                collect_match_arm_spans(arm, spans);
            }
        }
        ExprKind::IfElse {
            condition,
            then_branch,
            else_branch,
        } => {
            spans.push(expr.span);
            collect_expr_folding_spans(condition, spans);
            collect_expr_folding_spans(then_branch, spans);
            collect_expr_folding_spans(else_branch, spans);
        }
        ExprKind::Do(block) => {
            spans.push(expr.span);
            for var in &block.vars {
                collect_expr_folding_spans(&var.value, spans);
            }
            collect_expr_folding_spans(&block.body, spans);
        }
        ExprKind::Is { expr, .. } => collect_expr_folding_spans(expr, spans),
        ExprKind::ConditionalItem { value, condition } => {
            collect_expr_folding_spans(value, spans);
            collect_expr_folding_spans(condition, spans);
        }
        _ => {}
    }
}

fn collect_match_arm_spans(arm: &MatchArm, spans: &mut Vec<Span>) {
    spans.push(arm.span);
    collect_pattern_spans(&arm.pattern, spans);
    collect_expr_folding_spans(&arm.body, spans);
}

fn collect_pattern_spans(pattern: &Pattern, spans: &mut Vec<Span>) {
    match &pattern.kind {
        PatternKind::Array(items) => {
            spans.push(pattern.span);
            for item in items {
                collect_pattern_spans(item, spans);
            }
        }
        PatternKind::Object(fields) => {
            spans.push(pattern.span);
            for field in fields {
                spans.push(field.span);
                collect_pattern_spans(&field.pattern, spans);
            }
        }
        _ => {}
    }
}

fn collect_module_selection_ranges(
    source: &str,
    module: &Module,
    offset: usize,
    ranges: &mut Vec<Range>,
) {
    for decl in &module.types {
        collect_type_selection_ranges(source, &decl.target, offset, ranges);
    }
    for decl in &module.schemas {
        collect_type_selection_ranges(source, &decl.target, offset, ranges);
    }
    for decl in &module.inputs {
        if span_contains_offset(decl.span, offset) {
            push_unique_range(ranges, span_to_range(source, decl.span));
        }
        collect_type_selection_ranges(source, &decl.annotation, offset, ranges);
    }
    for decl in &module.vars {
        if span_contains_offset(decl.span, offset) {
            push_unique_range(ranges, span_to_range(source, decl.span));
        }
        if let Some(annotation) = &decl.annotation {
            collect_type_selection_ranges(source, annotation, offset, ranges);
        }
        collect_expr_selection_ranges(source, &decl.value, offset, ranges);
    }
    if let Some(body) = &module.body {
        collect_expr_selection_ranges(source, body, offset, ranges);
    }
}

fn collect_type_selection_ranges(
    source: &str,
    ty: &TypeExpr,
    offset: usize,
    ranges: &mut Vec<Range>,
) {
    if !span_contains_offset(ty.span, offset) {
        return;
    }
    push_unique_range(ranges, span_to_range(source, ty.span));
    match &ty.kind {
        TypeExprKind::Array(inner) => collect_type_selection_ranges(source, inner, offset, ranges),
        TypeExprKind::Applied { args, .. } => {
            for arg in args {
                collect_type_selection_ranges(source, arg, offset, ranges);
            }
        }
        TypeExprKind::Object { fields, .. } => {
            for field in fields {
                if span_contains_offset(field.span, offset) {
                    push_unique_range(ranges, span_to_range(source, field.span));
                }
                collect_type_selection_ranges(source, &field.ty, offset, ranges);
            }
        }
        TypeExprKind::Function { params, result } => {
            for param in params {
                collect_type_selection_ranges(source, &param.ty, offset, ranges);
            }
            collect_type_selection_ranges(source, result, offset, ranges);
        }
        TypeExprKind::Union(members) | TypeExprKind::Intersection(members) => {
            for member in members {
                collect_type_selection_ranges(source, member, offset, ranges);
            }
        }
        TypeExprKind::Select { target: inner, .. } | TypeExprKind::Metadata { ty: inner, .. } => {
            collect_type_selection_ranges(source, inner, offset, ranges);
        }
        _ => {}
    }
}

fn collect_expr_selection_ranges(
    source: &str,
    expr: &Expr,
    offset: usize,
    ranges: &mut Vec<Range>,
) {
    if !span_contains_offset(expr.span, offset) {
        return;
    }
    push_unique_range(ranges, span_to_range(source, expr.span));
    match &expr.kind {
        ExprKind::Array(items) => {
            for item in items {
                collect_expr_selection_ranges(source, item, offset, ranges);
            }
        }
        ExprKind::Object(fields) => {
            for field in fields {
                if span_contains_offset(field.span, offset) {
                    push_unique_range(ranges, span_to_range(source, field.span));
                }
                if let Some(key) = &field.dynamic_key {
                    collect_expr_selection_ranges(source, key, offset, ranges);
                }
                collect_expr_selection_ranges(source, &field.value, offset, ranges);
                if let Some(condition) = &field.condition {
                    collect_expr_selection_ranges(source, condition, offset, ranges);
                }
            }
        }
        ExprKind::Unary { expr, .. } => collect_expr_selection_ranges(source, expr, offset, ranges),
        ExprKind::Binary { left, right, .. } => {
            collect_expr_selection_ranges(source, left, offset, ranges);
            collect_expr_selection_ranges(source, right, offset, ranges);
        }
        ExprKind::Member { object, .. }
        | ExprKind::ImmediateSelect { object, .. }
        | ExprKind::ImmediateKeyValueSelect { object, .. }
        | ExprKind::DescendantSelect { object, .. }
        | ExprKind::Attributes { object, .. }
        | ExprKind::MetadataSelect { object, .. }
        | ExprKind::Group(object)
        | ExprKind::Present { object }
        | ExprKind::AssertPresent { object } => {
            collect_expr_selection_ranges(source, object, offset, ranges)
        }
        ExprKind::Metadata { value, metadata } => {
            collect_expr_selection_ranges(source, value, offset, ranges);
            collect_expr_selection_ranges(source, metadata, offset, ranges);
        }
        ExprKind::Index { object, index }
        | ExprKind::DynamicSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicMultiSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicAttributeSelect {
            object,
            selector: index,
        }
        | ExprKind::DynamicKeyValueSelect {
            object,
            selector: index,
        } => {
            collect_expr_selection_ranges(source, object, offset, ranges);
            collect_expr_selection_ranges(source, index, offset, ranges);
        }
        ExprKind::FilterSelect { object, predicate } => {
            collect_expr_selection_ranges(source, object, offset, ranges);
            collect_expr_selection_ranges(source, predicate, offset, ranges);
        }
        ExprKind::RangeIndex { object, start, end } => {
            collect_expr_selection_ranges(source, object, offset, ranges);
            collect_expr_selection_ranges(source, start, offset, ranges);
            collect_expr_selection_ranges(source, end, offset, ranges);
        }
        ExprKind::InfixCall { left, right, .. } => {
            collect_expr_selection_ranges(source, left, offset, ranges);
            collect_expr_selection_ranges(source, right, offset, ranges);
        }
        ExprKind::Call { callee, args } => {
            collect_expr_selection_ranges(source, callee, offset, ranges);
            for arg in args {
                collect_expr_selection_ranges(source, arg, offset, ranges);
            }
        }
        ExprKind::Lambda(lambda) => {
            collect_expr_selection_ranges(source, &lambda.body, offset, ranges)
        }
        ExprKind::Transform {
            input, function, ..
        } => {
            collect_expr_selection_ranges(source, input, offset, ranges);
            collect_expr_selection_ranges(source, function, offset, ranges);
        }
        ExprKind::Update { object, fields } => {
            collect_expr_selection_ranges(source, object, offset, ranges);
            for field in fields {
                if span_contains_offset(field.span, offset) {
                    push_unique_range(ranges, span_to_range(source, field.span));
                }
                collect_expr_selection_ranges(source, &field.value, offset, ranges);
            }
        }
        ExprKind::Match { value, arms } => {
            collect_expr_selection_ranges(source, value, offset, ranges);
            for arm in arms {
                if span_contains_offset(arm.span, offset) {
                    push_unique_range(ranges, span_to_range(source, arm.span));
                }
                collect_pattern_selection_ranges(source, &arm.pattern, offset, ranges);
                collect_expr_selection_ranges(source, &arm.body, offset, ranges);
            }
        }
        ExprKind::IfElse {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_expr_selection_ranges(source, condition, offset, ranges);
            collect_expr_selection_ranges(source, then_branch, offset, ranges);
            collect_expr_selection_ranges(source, else_branch, offset, ranges);
        }
        ExprKind::Do(block) => {
            for var in &block.vars {
                if span_contains_offset(var.span, offset) {
                    push_unique_range(ranges, span_to_range(source, var.span));
                }
                collect_expr_selection_ranges(source, &var.value, offset, ranges);
            }
            collect_expr_selection_ranges(source, &block.body, offset, ranges);
        }
        ExprKind::Is { expr, .. } => collect_expr_selection_ranges(source, expr, offset, ranges),
        ExprKind::ConditionalItem { value, condition } => {
            collect_expr_selection_ranges(source, value, offset, ranges);
            collect_expr_selection_ranges(source, condition, offset, ranges);
        }
        _ => {}
    }
}

fn collect_pattern_selection_ranges(
    source: &str,
    pattern: &Pattern,
    offset: usize,
    ranges: &mut Vec<Range>,
) {
    if !span_contains_offset(pattern.span, offset) {
        return;
    }
    push_unique_range(ranges, span_to_range(source, pattern.span));
    match &pattern.kind {
        PatternKind::Array(items) => {
            for item in items {
                collect_pattern_selection_ranges(source, item, offset, ranges);
            }
        }
        PatternKind::Object(fields) => {
            for field in fields {
                if span_contains_offset(field.span, offset) {
                    push_unique_range(ranges, span_to_range(source, field.span));
                }
                collect_pattern_selection_ranges(source, &field.pattern, offset, ranges);
            }
        }
        _ => {}
    }
}

fn semantic_token_types() -> Vec<SemanticTokenType> {
    vec![
        SemanticTokenType::KEYWORD,
        SemanticTokenType::STRING,
        SemanticTokenType::NUMBER,
        SemanticTokenType::COMMENT,
        SemanticTokenType::VARIABLE,
        SemanticTokenType::FUNCTION,
        SemanticTokenType::TYPE,
        SemanticTokenType::NAMESPACE,
        SemanticTokenType::OPERATOR,
        SemanticTokenType::PROPERTY,
        SemanticTokenType::REGEXP,
    ]
}

fn semantic_token_type_index(ty: SemanticTokenType) -> u32 {
    semantic_token_types()
        .iter()
        .position(|candidate| candidate == &ty)
        .expect("semantic token type must be in legend") as u32
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SemanticSymbolKind {
    Variable,
    Type,
    Namespace,
}

fn semantic_symbol_spans(
    module: &Module,
    tokens: &[lina_syntax::Token],
) -> HashMap<(usize, usize), SemanticSymbolKind> {
    let mut spans = HashMap::new();
    for decl in &module.types {
        if let Some(span) = declaration_name_span(tokens, decl.span, &decl.name) {
            spans.insert((span.start, span.end), SemanticSymbolKind::Type);
        }
    }
    for decl in &module.schemas {
        if let Some(span) = declaration_name_span(tokens, decl.span, &decl.name) {
            spans.insert((span.start, span.end), SemanticSymbolKind::Type);
        }
    }
    for decl in &module.inputs {
        if let Some(span) = declaration_name_span(tokens, decl.span, &decl.name) {
            spans.insert((span.start, span.end), SemanticSymbolKind::Variable);
        }
    }
    for decl in &module.vars {
        if let Some(span) = declaration_name_span(tokens, decl.span, &decl.name) {
            spans.insert((span.start, span.end), SemanticSymbolKind::Variable);
        }
    }
    for decl in &module.imports {
        if let Some(span) = declaration_name_span(tokens, decl.span, &decl.name) {
            spans.insert((span.start, span.end), SemanticSymbolKind::Namespace);
        }
    }
    spans
}

fn declaration_name_span(
    tokens: &[lina_syntax::Token],
    decl_span: Span,
    name: &str,
) -> Option<Span> {
    tokens
        .iter()
        .find(|token| {
            token.kind == TokenKind::Ident
                && token.text == name
                && token.span.start >= decl_span.start
                && token.span.end <= decl_span.end
        })
        .map(|token| token.span)
}

/// Start offsets of the words that name a property: selector names, object
/// keys, object type and pattern fields, and `with` update path segments. Any
/// word, including a keyword, can stand there. Members of imported modules,
/// such as `util.label`, are references rather than properties.
fn property_name_offsets(source: &str, module: &Module) -> HashSet<usize> {
    let is_import = |node: &lina_syntax::SyntaxNode| {
        node.kind() == SyntaxKind::IdentifierExpr
            && module
                .imports
                .iter()
                .any(|import| node.text() == import.name.as_str())
    };
    let mut offsets = HashSet::new();
    for node in lina_parser::parse_cst(source).descendants() {
        match node.kind() {
            SyntaxKind::MemberExpr
                if node.first_child().is_some_and(|object| is_import(&object)) => {}
            SyntaxKind::MemberExpr
            | SyntaxKind::ImmediateSelectExpr
            | SyntaxKind::ImmediateKeyValueSelectExpr
            | SyntaxKind::DescendantSelectExpr
            | SyntaxKind::DescendantKeyValueSelectExpr
            | SyntaxKind::MetadataSelectExpr
            | SyntaxKind::ObjectField
            | SyntaxKind::ObjectTypeField
            | SyntaxKind::UpdateField => offsets.extend(
                node.children_with_tokens()
                    .filter_map(|element| element.into_token())
                    .map(|token| usize::from(token.text_range().start())),
            ),
            // The field name comes first, also in the shorthand `{ name }`.
            SyntaxKind::ObjectPatternField => offsets.extend(
                node.first_token()
                    .map(|token| usize::from(token.text_range().start())),
            ),
            _ => {}
        }
    }
    offsets
}

pub(crate) fn semantic_tokens(source: &str) -> SemanticTokens {
    let parsed = lina_parser::parse(source);
    let lexed = lex(source);
    let symbol_spans = semantic_symbol_spans(&parsed.module, &lexed.tokens);
    let property_offsets = property_name_offsets(source, &parsed.module);
    let mut data = Vec::<SemanticToken>::new();
    let mut previous_line = 0u32;
    let mut previous_start = 0u32;

    for token in &lexed.tokens {
        if matches!(token.kind, TokenKind::Whitespace | TokenKind::Newline)
            || token.kind == TokenKind::Eof
            || token.kind == TokenKind::Error
        {
            continue;
        }
        let Some(token_type) =
            classify_semantic_token(source, token, &symbol_spans, &property_offsets)
        else {
            continue;
        };

        let start = offset_to_position(source, token.span.start);
        let end = offset_to_position(source, token.span.end);
        if start.line != end.line {
            continue;
        }
        let delta_line = start.line.saturating_sub(previous_line);
        let delta_start = if delta_line == 0 {
            start.character.saturating_sub(previous_start)
        } else {
            start.character
        };
        let length = end.character.saturating_sub(start.character);
        if length == 0 {
            continue;
        }
        data.push(SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type,
            token_modifiers_bitset: 0,
        });
        previous_line = start.line;
        previous_start = start.character;
    }

    SemanticTokens {
        result_id: None,
        data,
    }
}

fn classify_semantic_token(
    source: &str,
    token: &lina_syntax::Token,
    symbol_spans: &HashMap<(usize, usize), SemanticSymbolKind>,
    property_offsets: &HashSet<usize>,
) -> Option<u32> {
    let (kind, text, span) = (token.kind, token.text.as_str(), token.span);
    let ty = match kind {
        _ if kind.is_word() && property_offsets.contains(&span.start) => {
            SemanticTokenType::PROPERTY
        }
        TokenKind::Comment => SemanticTokenType::COMMENT,
        TokenKind::Number => SemanticTokenType::NUMBER,
        TokenKind::String => SemanticTokenType::STRING,
        TokenKind::Regex => SemanticTokenType::REGEXP,
        // `|2024-01-15|` reads as a literal value, as numbers do.
        TokenKind::Temporal => SemanticTokenType::NUMBER,
        TokenKind::Dollar => SemanticTokenType::VARIABLE,
        TokenKind::DirectiveLina => SemanticTokenType::KEYWORD,
        _ if kind.is_keyword() => SemanticTokenType::KEYWORD,
        TokenKind::Arrow
        | TokenKind::Assign
        | TokenKind::Plus
        | TokenKind::PlusPlus
        | TokenKind::Minus
        | TokenKind::Star
        | TokenKind::Slash
        | TokenKind::Percent
        | TokenKind::Bang
        | TokenKind::AndAnd
        | TokenKind::Pipe
        | TokenKind::OrOr
        | TokenKind::QuestionQuestion
        | TokenKind::EqEq
        | TokenKind::BangEq
        | TokenKind::Lt
        | TokenKind::LtEq
        | TokenKind::Gt
        | TokenKind::GtEq
        | TokenKind::QuestionDot
        | TokenKind::LtTilde
        | TokenKind::TildeEq
        | TokenKind::Ellipsis
        | TokenKind::ColonColon
        | TokenKind::DotDot => SemanticTokenType::OPERATOR,
        TokenKind::Ident => {
            if let Some(symbol_kind) = symbol_spans.get(&(span.start, span.end)) {
                match symbol_kind {
                    SemanticSymbolKind::Variable => SemanticTokenType::VARIABLE,
                    SemanticSymbolKind::Type => SemanticTokenType::TYPE,
                    SemanticSymbolKind::Namespace => SemanticTokenType::NAMESPACE,
                }
            } else if qualified_reference_qualifier_at(source, span.start, span.end)
                .as_ref()
                .is_some_and(|reference| reference.qualifier == text)
            {
                SemanticTokenType::NAMESPACE
            } else if crate::assist::lina_builtin(text).is_some() {
                SemanticTokenType::FUNCTION
            } else {
                SemanticTokenType::VARIABLE
            }
        }
        _ => return None,
    };
    Some(semantic_token_type_index(ty))
}

fn hover_contents(kind: TokenKind) -> Option<&'static str> {
    match kind {
        TokenKind::DirectiveLina => Some("`%lina` declares the Lina module version."),
        TokenKind::KwImport => keyword_hover("import"),
        TokenKind::KwFrom => Some("`from` introduces an import or external schema source path."),
        TokenKind::KwExport => keyword_hover("export"),
        TokenKind::KwType => keyword_hover("type"),
        TokenKind::KwMatch => keyword_hover("match"),
        TokenKind::KwWith => keyword_hover("with"),
        TokenKind::KwIf => keyword_hover("if"),
        TokenKind::KwElse => keyword_hover("else"),
        TokenKind::KwInput => keyword_hover("input"),
        TokenKind::KwVar => keyword_hover("var"),
        TokenKind::KwOutput => keyword_hover("output"),
        TokenKind::KwDefault | TokenKind::QuestionQuestion => keyword_hover("default"),
        TokenKind::KwMap => keyword_hover("map"),
        TokenKind::KwFlatMap => keyword_hover("flatMap"),
        TokenKind::KwFilter => keyword_hover("filter"),
        TokenKind::KwGroupBy => keyword_hover("groupBy"),
        TokenKind::KwOrderBy => keyword_hover("orderBy"),
        _ => None,
    }
}

fn keyword_hover(text: &str) -> Option<&'static str> {
    match text {
        "import" => Some("`import` loads another Lina module into the current file."),
        "export" => Some("`export` makes a type, schema, or variable part of the module API."),
        "type" => Some("`type` declares a reusable type alias."),
        "match" => Some("`match` selects a branch by pattern."),
        "with" => Some("`with` performs targeted immutable object updates."),
        "if" => Some("`if` selects between two expressions based on a boolean condition."),
        "else" => Some("`else` provides the fallback branch for `if`."),
        "input" => Some("`input` declares a typed external input boundary."),
        "var" => Some("`var` declares a module-level binding."),
        "output" => Some("`output` declares the target media type for evaluation."),
        "default" => Some(
            "Null fallback operator. Returns the right-hand side when the left-hand side is null.",
        ),
        "map" => Some("Transform operator that maps each item to a new value."),
        "flatMap" => {
            Some("Transform operator that maps each item to an array and flattens one level.")
        }
        "filter" => Some("Transform operator that keeps items whose lambda returns true."),
        "groupBy" => Some("Transform operator that groups items by a computed key."),
        "orderBy" => Some("Transform operator that sorts items by a scalar key."),
        _ => None,
    }
}

fn markdown_documentation(value: &'static str) -> Documentation {
    Documentation::MarkupContent(MarkupContent {
        kind: MarkupKind::Markdown,
        value: value.to_owned(),
    })
}

fn keyword_completions() -> Vec<CompletionItem> {
    [
        "import",
        "export",
        "type",
        "schema",
        "input",
        "var",
        "output",
        "if",
        "else",
        "match",
        "with",
        "default",
        "map",
        "flatMap",
        "filter",
        "some",
        "every",
        "find",
        "takeWhile",
        "dropWhile",
        "mapObject",
        "filterObject",
        "groupBy",
        "orderBy",
        "null",
        "true",
        "false",
    ]
    .into_iter()
    .map(|label| CompletionItem {
        label: label.to_owned(),
        kind: Some(CompletionItemKind::KEYWORD),
        documentation: keyword_hover(label).map(markdown_documentation),
        ..CompletionItem::default()
    })
    .collect()
}

fn builtin_completions() -> Vec<CompletionItem> {
    crate::assist::lina_builtins()
        .into_iter()
        .map(|builtin| crate::assist::builtin_completion(builtin, "lina"))
        .collect()
}

/// Test builds panic or spin on documents that hold a marker, to check
/// that the server survives a crashing analysis and stops a cancelled one.
#[cfg(test)]
fn test_hooks(source: &str) {
    if source.contains(crate::tests::PANIC_MARKER) {
        panic!("analysis panicked on purpose");
    }
    if source.contains(crate::tests::SPIN_MARKER) {
        crate::tests::spin_until_cancelled();
    }
}

// Shared editor helpers.

/// The first whole-word occurrence of `name` within `span`, else `span`.
pub(crate) fn name_within(text: &str, span: lina_tree::Span, name: &str) -> lina_tree::Span {
    let start = span.start as usize;
    let Some(slice) = text.get(start..span.end as usize) else {
        return span;
    };
    let bytes = slice.as_bytes();
    let mut from = 0;
    while let Some(found) = slice[from..].find(name) {
        let at = from + found;
        let end = at + name.len();
        let before = at == 0 || !is_ident_byte(bytes[at - 1]);
        let after = end >= bytes.len() || !is_ident_byte(bytes[end]);
        if before && after {
            return lina_tree::Span::new(start + at, start + end);
        }
        from = at + 1;
    }
    span
}

pub(crate) fn quick_fix(
    title: String,
    workspace: &Workspace,
    diagnostic: &Diagnostic,
    edits: Vec<TextEdit>,
    preferred: bool,
) -> CodeActionOrCommand {
    CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: Some(vec![diagnostic.clone()]),
        edit: Some(WorkspaceEdit {
            changes: Some(
                [(workspace.uri.clone(), edits)]
                    .into_iter()
                    .collect::<HashMap<_, _>>(),
            ),
            ..WorkspaceEdit::default()
        }),
        is_preferred: preferred.then_some(true),
        ..CodeAction::default()
    })
}

/// An edit that inserts `line` on the line after byte `after`, or at the
/// start of the text.
pub(crate) fn insert_line_after(
    text: &str,
    index: &crate::text::LineIndex<'_>,
    after: Option<usize>,
    line: &str,
) -> TextEdit {
    let offset = match after {
        Some(end) => text
            .get(end..)
            .and_then(|rest| rest.find('\n'))
            .map_or(text.len(), |newline| end + newline + 1),
        None => 0,
    };
    let mut new_text = format!("{line}\n");
    if offset == text.len() && !text.is_empty() && !text.ends_with('\n') {
        new_text.insert(0, '\n');
    }
    let position = index.position(offset);
    TextEdit::new(Range::new(position, position), new_text)
}

pub(crate) fn type_hint(position: Position, ty: &lina_value::Type) -> InlayHint {
    InlayHint {
        position,
        label: InlayHintLabel::String(format!(": {}", shown(ty))),
        kind: Some(InlayHintKind::TYPE),
        text_edits: None,
        tooltip: None,
        padding_left: Some(false),
        padding_right: Some(false),
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn detects_qualified_completion_context() {
        let source = "util.la";
        let context = completion_context(source, source.len());
        assert_eq!(
            context,
            CompletionContext {
                qualifier: Some("util".to_owned()),
                prefix: Some("la".to_owned())
            }
        );

        let source = "util.";
        let context = completion_context(source, source.len());
        assert_eq!(
            context,
            CompletionContext {
                qualifier: Some("util".to_owned()),
                prefix: None
            }
        );
    }

    #[test]
    fn offers_imported_module_member_completions() {
        let source = r#"%lina 0.1
import util from "./util_explicit.lina"
---
util.la
"#;
        let uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(uri.clone(), source.to_owned());
        let items = completion_items(
            &uri,
            source,
            source.len() - 1,
            &documents,
            &Workspace::alone(uri.as_str()),
        );
        assert!(items.iter().any(|item| item.label == "label"));
        assert!(!items.iter().any(|item| item.label == "prefix"));
    }

    #[test]
    fn offers_imported_type_and_schema_completions() {
        let type_source = r#"%lina 0.1
import util from "./util_explicit.lina"
input payload: util.Cu
---
null
"#;
        let type_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(type_uri.clone(), type_source.to_owned());
        let type_offset = type_source.find("util.Cu").unwrap() + "util.Cu".len();
        let type_items = completion_items(
            &type_uri,
            type_source,
            type_offset,
            &documents,
            &Workspace::alone(type_uri.as_str()),
        );
        assert!(type_items.iter().any(|item| item.label == "Customer"));

        let schema_source = r#"%lina 0.1
import contracts from "./contracts_schema.lina"
input payload schema contracts.Cu
---
null
"#;
        let schema_uri = Url::from_file_path(fixture("schema_import_main.lina")).unwrap();
        documents.clear();
        documents.insert(schema_uri.clone(), schema_source.to_owned());
        let schema_offset = schema_source.find("contracts.Cu").unwrap() + "contracts.Cu".len();
        let schema_items = completion_items(
            &schema_uri,
            schema_source,
            schema_offset,
            &documents,
            &Workspace::alone(schema_uri.as_str()),
        );
        assert!(schema_items.iter().any(|item| item.label == "CustomerXml"));
    }

    #[test]
    fn detects_qualified_reference_for_definition() {
        let source = "util.label(payload)";
        let start = source.find("label").unwrap();
        let end = start + "label".len();
        assert_eq!(
            qualified_reference_at(source, start, end),
            Some(QualifiedReference {
                qualifier: "util".to_owned(),
                member: "label".to_owned()
            })
        );
    }

    #[test]
    fn detects_qualified_reference_qualifier_for_definition() {
        let source = "util.label(payload)";
        let start = source.find("util").unwrap();
        let end = start + "util".len();
        assert_eq!(
            qualified_reference_qualifier_at(source, start, end),
            Some(QualifiedReference {
                qualifier: "util".to_owned(),
                member: "label".to_owned()
            })
        );
    }

    #[test]
    fn resolves_imported_definition_locations() {
        let source = r#"%lina 0.1
import util from "./util_explicit.lina"
input payload: util.Customer
---
util.label(payload)
"#;
        let uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(uri.clone(), source.to_owned());
        let offset = source.find("label").unwrap();
        let location =
            definition_location(&uri, source, offset, &documents).expect("definition exists");
        assert_eq!(
            location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string())),
            Some("util_explicit.lina".into())
        );

        let alias_offset = source.find("util.label").unwrap();
        let alias_location = definition_location(&uri, source, alias_offset, &documents)
            .expect("alias definition exists");
        assert_eq!(
            alias_location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string())),
            Some("util_explicit.lina".into())
        );
    }

    #[test]
    fn resolves_imported_type_and_schema_definition_locations() {
        let type_source = r#"%lina 0.1
import util from "./util_explicit.lina"
input payload: util.Customer
---
null
"#;
        let type_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(type_uri.clone(), type_source.to_owned());
        let type_offset = type_source.find("Customer").unwrap();
        let type_location = definition_location(&type_uri, type_source, type_offset, &documents)
            .expect("type definition exists");
        assert_eq!(
            type_location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string())),
            Some("util_explicit.lina".into())
        );

        let schema_source = r#"%lina 0.1
import contracts from "./contracts_schema.lina"
input payload schema contracts.CustomerXml
---
null
"#;
        let schema_uri = Url::from_file_path(fixture("schema_import_main.lina")).unwrap();
        documents.clear();
        documents.insert(schema_uri.clone(), schema_source.to_owned());
        let schema_offset = schema_source.find("CustomerXml").unwrap();
        let schema_location =
            definition_location(&schema_uri, schema_source, schema_offset, &documents)
                .expect("schema definition exists");
        assert_eq!(
            schema_location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string())),
            Some("contracts_schema.lina".into())
        );
    }

    #[test]
    fn workspace_symbols_include_imported_members() {
        let source = r#"%lina 0.1
import util from "./util_explicit.lina"
---
util.label
"#;
        let uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(uri, source.to_owned());
        let symbols = workspace_symbol_items(&documents, "Customer");
        assert!(symbols.iter().any(|symbol| {
            symbol.name == "Customer" && symbol.container_name.as_deref() == Some("util")
        }));
    }

    #[test]
    fn finds_references_for_imported_members_across_open_documents() {
        let util_uri = Url::from_file_path(fixture("util_explicit.lina")).unwrap();
        let util_source = std::fs::read_to_string(fixture("util_explicit.lina")).unwrap();
        let main_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let main_source = std::fs::read_to_string(fixture("import_explicit_main.lina")).unwrap();

        let mut documents = HashMap::new();
        documents.insert(util_uri.clone(), util_source.clone());
        documents.insert(main_uri.clone(), main_source.clone());

        let offset = main_source.find("util.label").unwrap() + "util.".len();
        let locations = reference_locations(&main_uri, &main_source, offset, &documents);
        assert_eq!(locations.len(), 3);
        assert!(locations.iter().any(|location| {
            location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string()))
                == Some("util_explicit.lina".into())
        }));
        assert!(locations.iter().any(|location| {
            location
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_os_string()))
                == Some("import_explicit_main.lina".into())
        }));
    }

    #[test]
    fn highlights_import_alias_occurrences() {
        let source = r#"%lina 0.1
import util from "./util_explicit.lina"
---
{
  label: util.label(payload),
  prefix: util.prefix
}
"#;
        let uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let mut documents = HashMap::new();
        documents.insert(uri.clone(), source.to_owned());

        let offset = source.find("util.label").unwrap();
        let highlights = document_highlights(&uri, source, offset, &documents);
        assert_eq!(highlights.len(), 3);
    }

    #[test]
    fn renames_imported_member_across_target_and_importer_documents() {
        let util_uri = Url::from_file_path(fixture("util_explicit.lina")).unwrap();
        let util_source = std::fs::read_to_string(fixture("util_explicit.lina")).unwrap();
        let main_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let main_source = std::fs::read_to_string(fixture("import_explicit_main.lina")).unwrap();

        let mut documents = HashMap::new();
        documents.insert(util_uri.clone(), util_source.clone());
        documents.insert(main_uri.clone(), main_source.clone());

        let offset = main_source.find("util.label").unwrap() + "util.".len();
        let edit =
            rename_workspace_edit(&main_uri, &main_source, offset, &documents, "displayLabel")
                .expect("rename edit");
        let changes = edit.changes.expect("changes");
        let util_edits = changes
            .iter()
            .find(|(uri, _)| {
                uri.to_file_path()
                    .ok()
                    .and_then(|path| path.file_name().map(|name| name.to_os_string()))
                    == Some("util_explicit.lina".into())
            })
            .map(|(_, edits)| edits)
            .expect("util edits");
        let main_edits = changes
            .iter()
            .find(|(uri, _)| {
                uri.to_file_path()
                    .ok()
                    .and_then(|path| path.file_name().map(|name| name.to_os_string()))
                    == Some("import_explicit_main.lina".into())
            })
            .map(|(_, edits)| edits)
            .expect("main edits");
        assert!(!util_edits.is_empty());
        assert_eq!(main_edits.len(), 1);
        assert!(
            util_edits
                .iter()
                .all(|edit| edit.new_text == "displayLabel")
        );
        assert!(
            main_edits
                .iter()
                .all(|edit| edit.new_text == "displayLabel")
        );
    }

    #[test]
    fn prepare_rename_returns_placeholder_for_imported_member() {
        let util_uri = Url::from_file_path(fixture("util_explicit.lina")).unwrap();
        let util_source = std::fs::read_to_string(fixture("util_explicit.lina")).unwrap();
        let main_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let main_source = std::fs::read_to_string(fixture("import_explicit_main.lina")).unwrap();

        let mut documents = HashMap::new();
        documents.insert(util_uri, util_source);
        documents.insert(main_uri.clone(), main_source.clone());

        let offset = main_source.find("util.label").unwrap() + "util.".len();
        let prepared =
            prepare_rename(&main_uri, &main_source, offset, &documents).expect("prepare rename");
        match prepared {
            PrepareRenameResponse::RangeWithPlaceholder { placeholder, .. } => {
                assert_eq!(placeholder, "label");
            }
            _ => panic!("expected placeholder response"),
        }
    }

    fn decode_semantic_tokens(source: &str, tokens: &SemanticTokens) -> Vec<(String, String)> {
        let legend = semantic_token_types();
        let mut line = 0u32;
        let mut character = 0u32;
        let mut decoded = Vec::new();

        for token in &tokens.data {
            line += token.delta_line;
            character = if token.delta_line == 0 {
                character + token.delta_start
            } else {
                token.delta_start
            };
            let start = position_to_offset(source, Position::new(line, character)).unwrap();
            let end =
                position_to_offset(source, Position::new(line, character + token.length)).unwrap();
            decoded.push((
                source[start..end].to_owned(),
                legend[token.token_type as usize].as_str().to_owned(),
            ));
        }

        decoded
    }

    fn flatten_selection_ranges(range: &SelectionRange) -> Vec<Range> {
        let mut ranges = Vec::new();
        let mut current = Some(range);
        while let Some(selection) = current {
            ranges.push(selection.range);
            current = selection.parent.as_deref();
        }
        ranges
    }

    #[test]
    fn semantic_tokens_classify_top_level_symbols_and_builtins() {
        let source = r#"%lina 0.1
import util from "./util_explicit.lina"
type Customer = { id: Number }
input payload: Customer
var label = upper("vip")
---
util.label(payload)
"#;
        let tokens = semantic_tokens(source);
        let decoded = decode_semantic_tokens(source, &tokens);

        assert!(decoded.contains(&("%lina".to_owned(), "keyword".to_owned())));
        assert!(decoded.contains(&("util".to_owned(), "namespace".to_owned())));
        assert!(decoded.contains(&("Customer".to_owned(), "type".to_owned())));
        assert!(decoded.contains(&("payload".to_owned(), "variable".to_owned())));
        assert!(decoded.contains(&("label".to_owned(), "variable".to_owned())));
        assert!(decoded.contains(&("upper".to_owned(), "function".to_owned())));
    }

    #[test]
    fn semantic_tokens_classify_metadata() {
        let source = "---\n{ a: (payload <~ { k: 1 }).^k, b: payload.^map, c: payload.^ }\n";
        let decoded = decode_semantic_tokens(source, &semantic_tokens(source));
        assert!(decoded.contains(&("<~".to_owned(), "operator".to_owned())));
        assert!(decoded.contains(&("k".to_owned(), "property".to_owned())));
        assert!(decoded.contains(&("map".to_owned(), "property".to_owned())));
        // The selection walks into both operands of `<~`.
        let offset = source.find("k: 1").unwrap();
        let selection = selection_range_chain(source, offset_to_position(source, offset));
        let ranges = flatten_selection_ranges(&selection);
        assert!(
            ranges.contains(&Range::new(Position::new(1, 17), Position::new(1, 25))),
            "{ranges:#?}"
        );
    }

    #[test]
    fn semantic_tokens_report_keywords_used_as_names_as_properties() {
        let source = r#"type Event = { input: String }
---
{
  type: payload.type,
  as: payload.*map,
  if: payload.@default,
  nested: payload with { map.filter: 1 },
  matched: match (payload) { { type: t, input } -> t, _ -> null },
  cast: payload.id as Number
}
"#;
        let tokens = semantic_tokens(source);
        let words = [
            "type", "input", "as", "map", "if", "default", "with", "filter", "match", "null", "id",
        ];
        let decoded = decode_semantic_tokens(source, &tokens)
            .into_iter()
            .filter(|(text, _)| words.contains(&text.as_str()))
            .collect::<Vec<_>>();
        let expected = [
            ("type", "keyword"),
            ("input", "property"),
            ("type", "property"),
            ("type", "property"),
            ("as", "property"),
            ("map", "property"),
            ("if", "property"),
            ("default", "property"),
            ("with", "keyword"),
            ("map", "property"),
            ("filter", "property"),
            ("match", "keyword"),
            ("type", "property"),
            ("input", "property"),
            ("null", "keyword"),
            ("id", "property"),
            ("as", "keyword"),
        ]
        .map(|(text, ty)| (text.to_owned(), ty.to_owned()));
        assert_eq!(decoded, expected);

        let source = "import util from \"./util.lina\"\n---\nutil.label ++ payload.label";
        let decoded = decode_semantic_tokens(source, &semantic_tokens(source))
            .into_iter()
            .filter(|(text, _)| text == "label")
            .map(|(_, ty)| ty)
            .collect::<Vec<_>>();
        assert_eq!(decoded, ["variable", "property"]);
    }

    #[test]
    fn semantic_tokens_classify_comments_strings_numbers_and_operators() {
        let source = r#"// comment
var total = 42
var text = "vip"
---
text ?? "fallback"
"#;
        let tokens = semantic_tokens(source);
        let decoded = decode_semantic_tokens(source, &tokens);

        assert!(decoded.contains(&("// comment".to_owned(), "comment".to_owned())));
        assert!(decoded.contains(&("42".to_owned(), "number".to_owned())));
        assert!(decoded.contains(&("\"vip\"".to_owned(), "string".to_owned())));
        assert!(decoded.contains(&("??".to_owned(), "operator".to_owned())));
    }

    #[test]
    fn builtin_completion_items_include_detail_and_documentation() {
        let item = builtin_completions()
            .into_iter()
            .find(|item| item.label == "formatNumber")
            .expect("formatNumber completion");
        let builtin = crate::assist::lina_builtin("formatNumber").expect("in the registry");
        assert_eq!(
            item.detail.as_deref(),
            builtin.signature.lines().next().map(str::trim)
        );
        match item.documentation {
            Some(Documentation::MarkupContent(content)) => {
                assert!(content.value.contains("formatNumber"));
            }
            _ => panic!("expected builtin completion documentation"),
        }
    }

    #[test]
    fn folding_ranges_cover_multiline_structural_nodes() {
        let source = r#"%lina 0.1
var result = {
  profile: {
    name: payload.name
  }
}
---
result
"#;
        let ranges = folding_ranges(source);
        assert!(
            ranges
                .iter()
                .any(|range| range.start_line == 1 && range.end_line == 5),
            "{ranges:#?}"
        );
        assert!(
            ranges
                .iter()
                .any(|range| range.start_line == 2 && range.end_line == 4),
            "{ranges:#?}"
        );
    }

    #[test]
    fn selection_ranges_expand_from_token_to_containing_nodes() {
        let source = r#"%lina 0.1
var result = {
  profile: {
    name: payload.name
  }
}
---
result
"#;
        let offset = source.find("payload.name").unwrap() + 2;
        let position = offset_to_position(source, offset);
        let selection = selection_range_chain(source, position);
        let ranges = flatten_selection_ranges(&selection);

        assert!(ranges.len() >= 4, "{ranges:#?}");
        assert_eq!(
            ranges[0],
            Range::new(Position::new(3, 10), Position::new(3, 17)),
            "{ranges:#?}"
        );
        assert!(ranges.windows(2).all(|window| {
            let first = window[0];
            let second = window[1];
            (second.start.line < first.start.line
                || (second.start.line == first.start.line
                    && second.start.character <= first.start.character))
                && (second.end.line > first.end.line
                    || (second.end.line == first.end.line
                        && second.end.character >= first.end.character))
        }));
    }

    #[test]
    fn builtin_call_context_tracks_active_argument_for_nested_calls() {
        let source = r#"---
formatNumber(sumBy(payload, (item) -> item.total), 2)
"#;
        let offset = source.find(", 2").unwrap() + 2;
        let context = builtin_call_context(source, offset).expect("builtin call context");
        assert_eq!(context.name, "formatNumber");
        assert_eq!(context.argument_index, 1);
    }

    #[test]
    fn signature_help_uses_builtin_signature_docs() {
        let source = r#"---
formatNumber(sumBy(payload, (item) -> item.total), 2)
"#;
        let offset = source.find(", 2").unwrap() + 2;
        let help = signature_help(source, offset).expect("signature help");
        assert_eq!(help.active_signature, Some(0));
        assert_eq!(help.active_parameter, Some(1));
        // One signature per overload.
        assert_eq!(help.signatures.len(), 2);
        // From the registry: the signature as `lina::Prelude` declares it.
        let label = &help.signatures[0].label;
        assert!(label.starts_with("formatNumber("), "{label}");
        assert!(
            help.signatures[0]
                .parameters
                .as_ref()
                .is_some_and(|parameters| parameters.len() >= 2),
            "{label}"
        );
    }

    #[test]
    fn document_links_cover_import_and_external_schema_paths() {
        let import_uri = Url::from_file_path(fixture("import_explicit_main.lina")).unwrap();
        let import_source = std::fs::read_to_string(fixture("import_explicit_main.lina")).unwrap();
        let import_links = document_links(&import_uri, &import_source);
        assert_eq!(import_links.len(), 1);
        assert_eq!(
            import_links[0]
                .target
                .as_ref()
                .and_then(|uri| uri.to_file_path().ok())
                .and_then(|path| path.file_name().map(|name| name.to_os_string())),
            Some("util_explicit.lina".into())
        );

        let schema_uri = Url::from_file_path(fixture("external_schema_contracts.lina")).unwrap();
        let schema_source =
            std::fs::read_to_string(fixture("external_schema_contracts.lina")).unwrap();
        let schema_links = document_links(&schema_uri, &schema_source);
        assert!(schema_links.iter().any(|link| {
            link.target
                .as_ref()
                .and_then(|uri| uri.to_file_path().ok())
                .and_then(|path| path.file_name().map(|name| name.to_os_string()))
                == Some("customer_external.schema.json".into())
        }));
    }
}
