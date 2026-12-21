//! Source formatter for Lina with trivia-aware comment preservation.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use lina_ast::{
    Annotation, AnnotationDecl, BinaryOp, DoBlock, Expr, ExprKind, ImportDecl, InputDecl, Lambda,
    Module, NamespaceDecl, ObjectField, ObjectPatternField, ObjectTypeField, ObjectTypeKey, Param,
    Pattern, PatternKind, SchemaDecl, StringStyle, TransformOp, TypeAliasDecl, TypeExpr,
    TypeExprKind, TypeParam, UnaryOp, UpdateStep, VarDecl,
};
use lina_syntax::{Token, TokenKind};

/// Why a source could not be formatted.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    /// The source does not parse; the diagnostics, rendered.
    #[error("{0}")]
    Parse(String),
    /// The formatted source would not parse (it would nest too deeply).
    #[error("the formatted source would not parse: {0}")]
    Unparsable(String),
}

pub fn format_source(source: &str) -> Result<String, FormatError> {
    lina_parser::with_stack(|| format_on_stack(source))
}

fn format_on_stack(source: &str) -> Result<String, FormatError> {
    let (parsed, tokens) = lina_parser::parse_with_tokens(source);
    if !parsed.diagnostics.is_empty() {
        let rendered = parsed
            .diagnostics
            .into_iter()
            .map(|diag| {
                lina_diagnostics::render(&diag, source, lina_diagnostics::RenderOptions::default())
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Err(FormatError::Parse(rendered));
    }
    let formatted = format_module_with_tokens(&parsed.module, tokens);
    // The parentheses the formatter adds can take a deeply nested source
    // past the parser's nesting limit; such a source is left as written.
    if let Some(diag) = lina_parser::parse(&formatted).diagnostics.first() {
        return Err(FormatError::Unparsable(diag.message.clone()));
    }
    Ok(formatted)
}

pub fn format_module(module: &Module) -> String {
    format_module_with_tokens(module, Vec::new())
}

fn format_module_with_tokens(module: &Module, tokens: Vec<Token>) -> String {
    let mut formatter = Formatter {
        tokens,
        ..Formatter::default()
    };
    formatter.format_module(module);
    formatter.flush_pending();
    if !formatter.out.ends_with('\n') {
        formatter.out.push('\n');
    }
    formatter.out
}

#[derive(Default)]
struct Formatter<'a> {
    out: String,
    indent: usize,
    tokens: Vec<Token<'a>>,
    trivia_cursor: usize,
    /// Comments waiting for the end of the output line.
    pending: Vec<&'a str>,
}

impl<'a> Formatter<'a> {
    fn format_module(&mut self, module: &Module) {
        // A `//` in a namespace URI is no comment, also where the
        // declaration is written after the types that follow it here.
        self.tokens.retain(|token| {
            token.kind != TokenKind::Comment
                || !module.namespaces.iter().any(|namespace| {
                    namespace.span.start <= token.span.start
                        && token.span.start < namespace.span.end
                })
        });
        if let Some(version) = &module.version {
            if let Some(span) = module.version_span {
                self.emit_comments_before(span.start);
            }
            self.write(&format!("%lina {version}"));
            if let Some(span) = module.version_span {
                self.emit_trailing_comment_after(span.end);
            }
            self.newline();
        }
        if let Some(output) = &module.output {
            if let Some(span) = module.output_span {
                self.emit_comments_before(span.start);
            }
            self.write(&format!("output {output}"));
            if let Some(span) = module.output_span {
                self.emit_trailing_comment_after(span.end);
            }
            self.newline();
        }
        for alias in &module.types {
            self.emit_comments_before(alias.span.start);
            self.format_type_alias(alias);
        }
        for schema in &module.schemas {
            self.emit_comments_before(schema.span.start);
            self.format_schema(schema);
        }
        for input in &module.inputs {
            self.emit_comments_before(input.span.start);
            self.format_input(input);
        }
        for import in &module.imports {
            self.emit_comments_before(import.span.start);
            self.format_import(import);
        }
        for namespace in &module.namespaces {
            self.emit_comments_before(namespace.span.start);
            self.format_namespace(namespace);
        }
        for decl in &module.annotation_decls {
            self.emit_comments_before(decl.span.start);
            self.format_annotation_decl(decl);
        }
        for var in &module.vars {
            self.emit_comments_before(var.span.start);
            self.format_var(var);
        }
        let declared = module.version.is_some()
            || module.output.is_some()
            || !module.types.is_empty()
            || !module.schemas.is_empty()
            || !module.inputs.is_empty()
            || !module.imports.is_empty()
            || !module.namespaces.is_empty()
            || !module.annotation_decls.is_empty()
            || !module.vars.is_empty();
        if declared && module.body.is_some() {
            self.emit_comments_before_separator();
            self.line("---");
        }
        if let Some(body) = &module.body {
            self.emit_comments_before(body.span.start);
            self.format_expr(body, 0);
        }
        self.emit_comments_before(usize::MAX);
    }

    fn format_namespace(&mut self, namespace: &NamespaceDecl) {
        let uri = if namespace.uri.is_empty() || namespace.uri.contains(char::is_whitespace) {
            render_string(&namespace.uri, StringStyle::DoubleQuoted)
        } else {
            namespace.uri.clone()
        };
        self.write(&format!("ns {} {uri}", namespace.prefix));
        // The URI is not a comment, even where it contains `//`.
        while self
            .tokens
            .get(self.trivia_cursor)
            .is_some_and(|token| token.span.end <= namespace.span.end)
        {
            self.trivia_cursor += 1;
        }
        if let Some(comment) = &namespace.comment {
            self.write(" ");
            self.write(comment);
        }
        self.newline();
    }

    /// `do {`, the declarations one per line in their order, `---`, the
    /// body and `}`.
    fn format_do_block(&mut self, block: &DoBlock, end: usize) {
        enum Local<'a> {
            Type(&'a TypeAliasDecl),
            Import(&'a ImportDecl),
            Namespace(&'a NamespaceDecl),
            Var(&'a VarDecl),
        }
        let mut locals: Vec<(usize, Local<'_>)> = Vec::new();
        locals.extend(
            block
                .types
                .iter()
                .map(|decl| (decl.span.start, Local::Type(decl))),
        );
        locals.extend(
            block
                .imports
                .iter()
                .map(|decl| (decl.span.start, Local::Import(decl))),
        );
        locals.extend(
            block
                .namespaces
                .iter()
                .map(|decl| (decl.span.start, Local::Namespace(decl))),
        );
        locals.extend(
            block
                .vars
                .iter()
                .map(|decl| (decl.span.start, Local::Var(decl))),
        );
        locals.sort_by_key(|(start, _)| *start);
        self.write("do {");
        self.indent += 1;
        for (start, local) in &locals {
            self.emit_comments_before(*start);
            self.newline();
            match local {
                Local::Type(decl) => self.format_type_alias(decl),
                Local::Import(decl) => self.format_import(decl),
                Local::Namespace(decl) => self.format_namespace(decl),
                Local::Var(decl) => self.format_var(decl),
            }
            // The declaration ended its line; the next item indents itself.
            while self.out.ends_with(' ') {
                self.out.pop();
            }
        }
        if !locals.is_empty() {
            self.emit_comments_before_separator();
            self.newline();
            self.write("---");
        }
        self.emit_comments_before(block.body.span.start);
        self.newline();
        self.format_expr(&block.body, 0);
        self.emit_nested_trailing_comment_after(block.body.span.end);
        self.indent -= 1;
        self.emit_comments_before(end.saturating_sub(1));
        self.newline();
        self.write("}");
    }

    fn format_type_alias(&mut self, alias: &TypeAliasDecl) {
        if alias.exported {
            self.write("export ");
        }
        self.write(&format!("type {}", alias.name));
        self.format_type_params(&alias.type_params);
        self.write(" = ");
        self.format_type_expr(&alias.target);
        self.emit_trailing_comment_after(alias.span.end);
        self.newline();
    }

    fn format_schema(&mut self, schema: &SchemaDecl) {
        if schema.exported {
            self.write("export ");
        }
        self.write(&format!("schema {}", schema.name));
        if let Some(path) = &schema.source_path {
            self.write(" from ");
            self.write(&render_string(path, StringStyle::DoubleQuoted));
        } else {
            self.write(" = ");
            self.format_type_expr(&schema.target);
        }
        self.write(" format ");
        self.write(&schema.format);
        self.emit_trailing_comment_after(schema.span.end);
        self.newline();
    }

    fn format_input(&mut self, input: &InputDecl) {
        self.write(&format!("input {}", input.name));
        if let Some(schema_ref) = &input.schema_ref {
            self.write(" schema ");
            self.write(schema_ref);
        } else if !input.typed {
            self.write(" ");
            self.write(input.format.as_deref().unwrap_or_default());
        } else {
            self.write(": ");
            self.format_type_expr(&input.annotation);
            if let Some(format) = &input.format {
                self.write(" format ");
                self.write(format);
            }
        }
        self.emit_trailing_comment_after(input.span.end);
        self.newline();
    }

    fn format_import(&mut self, import: &ImportDecl) {
        let what = if import.is_named() {
            let names: Vec<String> = import
                .names
                .iter()
                .map(|name| match &name.alias {
                    Some(alias) => format!("{} as {alias}", name.name),
                    None => name.name.clone(),
                })
                .collect();
            if import.braced {
                format!("{{ {} }}", names.join(", "))
            } else {
                names.join(", ")
            }
        } else {
            import.name.clone()
        };
        if import.quoted {
            self.write(&format!(
                "import {what} from {}",
                render_string(&import.path, StringStyle::DoubleQuoted)
            ));
        } else if import.is_named() || import.is_wildcard() {
            self.write(&format!("import {what} from {}", import.path));
        } else if import.path.rsplit("::").next() == Some(import.name.as_str()) {
            // `import lina::core::Strings`
            self.write(&format!("import {}", import.path));
        } else {
            self.write(&format!("import {} as {what}", import.path));
        }
        self.emit_trailing_comment_after(import.span.end);
        self.newline();
    }

    /// `@Name` or `@Name(arg = value, …)`.
    fn format_annotation(&mut self, annotation: &Annotation) {
        self.write("@");
        self.write(&annotation.name);
        if !annotation.args.is_empty() {
            self.write("(");
            for (index, (name, value)) in annotation.args.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                if let Some((name, _)) = name {
                    self.write(name);
                    self.write(" = ");
                }
                self.format_expr(value, 0);
            }
            self.write(")");
        }
    }

    /// `annotation Info(text: String)`, after the annotations of the
    /// declaration, each on a line of its own.
    fn format_annotation_decl(&mut self, decl: &AnnotationDecl) {
        for annotation in &decl.annotations {
            self.format_annotation(annotation);
            self.newline();
        }
        self.write("annotation ");
        self.write(&decl.name);
        self.write("(");
        for (index, param) in decl.params.iter().enumerate() {
            if index > 0 {
                self.write(", ");
            }
            self.format_param(param);
        }
        self.write(")");
        self.emit_trailing_comment_after(decl.span.end);
        self.newline();
    }

    fn format_var(&mut self, var: &VarDecl) {
        // Each annotation on a line of its own, as `@Name` or
        // `@Name(arg = value)`.
        for annotation in &var.annotations {
            self.format_annotation(annotation);
            self.newline();
        }
        if var.exported {
            self.write("export ");
        }
        self.write("var ");
        self.write(&var.name);
        if let Some(annotation) = &var.annotation {
            self.write(": ");
            self.format_type_expr(annotation);
        }
        self.write(" = ");
        self.format_expr(&var.value, 0);
        self.emit_trailing_comment_after(var.span.end);
        self.newline();
    }

    fn format_expr(&mut self, expr: &Expr, parent_prec: u8) {
        match &expr.kind {
            ExprKind::Transform { .. } => self.format_transform_chain(expr, parent_prec),
            ExprKind::Update { object, fields } => {
                let needs_wrap = parent_prec > 0;
                if needs_wrap {
                    self.write("(");
                }
                self.format_left_operand(object, precedence(expr));
                self.write(" with ");
                self.write("{");
                self.indent += 1;
                for (index, field) in fields.iter().enumerate() {
                    self.emit_comments_before(field.span.start);
                    self.newline();
                    let path = field
                        .path
                        .iter()
                        .map(|segment| render_object_key(segment))
                        .collect::<Vec<_>>();
                    self.write(&path.join("."));
                    self.write(": ");
                    self.format_expr(&field.value, 0);
                    if index + 1 < fields.len() {
                        self.write(",");
                        self.emit_nested_trailing_comment_after(field.span.end);
                    } else {
                        self.emit_nested_trailing_comment_after(field.span.end);
                    }
                }
                self.indent -= 1;
                self.newline();
                self.write("}");
                if needs_wrap {
                    self.write(")");
                }
            }
            ExprKind::UpdateCases { object, cases } => {
                self.format_update_cases(expr, object, cases, parent_prec)
            }
            ExprKind::As {
                expr: inner,
                ty,
                options,
            } => {
                let needs_wrap = parent_prec > precedence(expr);
                if needs_wrap {
                    self.write("(");
                }
                // `-x as T` is `-(x as T)`: a prefix operand keeps its
                // parentheses.
                self.format_expr_inline(inner, precedence(expr) + 1);
                self.write(" as ");
                self.format_as_type(ty);
                if let Some(options) = options {
                    self.write(" ");
                    self.format_expr_inline(options, 0);
                }
                if needs_wrap {
                    self.write(")");
                }
            }
            ExprKind::Match { value, arms } => {
                let needs_wrap = parent_prec > 0;
                if needs_wrap {
                    self.write("(");
                }
                self.write("match (");
                self.format_expr(value, 0);
                self.write(") {");
                self.indent += 1;
                for (index, arm) in arms.iter().enumerate() {
                    self.emit_comments_before(arm.span.start);
                    self.newline();
                    if let Some(regex) = &arm.regex {
                        if !matches!(arm.pattern.kind, PatternKind::Wildcard) {
                            self.format_pattern(&arm.pattern);
                            self.write(" ");
                        }
                        self.write("matches ");
                        self.format_expr(regex, 0);
                    } else {
                        self.format_pattern(&arm.pattern);
                    }
                    if let Some(guard) = &arm.guard {
                        self.write(" if ");
                        self.format_expr(guard, 0);
                    }
                    self.write(" -> ");
                    self.format_expr(&arm.body, 0);
                    if index + 1 < arms.len() {
                        self.write(",");
                        self.emit_nested_trailing_comment_after(arm.span.end);
                    } else {
                        self.emit_nested_trailing_comment_after(arm.span.end);
                    }
                }
                self.indent -= 1;
                self.newline();
                self.write("}");
                if needs_wrap {
                    self.write(")");
                }
            }
            ExprKind::IfElse { .. } => {
                let needs_wrap = parent_prec > 0;
                if needs_wrap {
                    self.write("(");
                }
                self.format_if_chain(expr);
                if needs_wrap {
                    self.write(")");
                }
            }
            _ => self.format_expr_inline(expr, parent_prec),
        }
    }

    /// Prints an `if` and its `else if` branches at one indentation level, in a
    /// loop, so that long chains neither drift right nor recurse.
    fn format_if_chain(&mut self, expr: &Expr) {
        let mut current = expr;
        while let ExprKind::IfElse {
            condition,
            then_branch,
            else_branch,
        } = &current.kind
        {
            self.write("if (");
            self.format_expr(condition, 0);
            self.write(")");
            self.indent += 1;
            self.emit_comments_before(then_branch.span.start);
            self.newline();
            self.format_expr(then_branch, 0);
            self.emit_nested_trailing_comment_after(then_branch.span.end);
            self.indent -= 1;
            self.newline();
            self.write("else");
            if matches!(else_branch.kind, ExprKind::IfElse { .. })
                && !self.has_pending_comment_before(else_branch.span.start)
            {
                self.write(" ");
                current = else_branch;
                continue;
            }
            self.indent += 1;
            self.emit_comments_before(else_branch.span.start);
            self.newline();
            self.format_expr(else_branch, 0);
            self.emit_nested_trailing_comment_after(else_branch.span.end);
            self.indent -= 1;
            return;
        }
    }

    fn format_transform_chain(&mut self, expr: &Expr, parent_prec: u8) {
        let needs_wrap = parent_prec > 0;
        if needs_wrap {
            self.write("(");
        }
        let mut ops = Vec::new();
        let mut current = expr;
        while let ExprKind::Transform {
            input,
            op,
            function,
        } = &current.kind
        {
            ops.push((*op, function.as_ref()));
            current = input;
        }
        ops.reverse();
        self.format_left_operand(current, 0);
        self.indent += 1;
        for (op, function) in ops {
            self.emit_comments_before(function.span.start);
            self.newline();
            self.write(match op {
                TransformOp::Map => "map ",
                TransformOp::FlatMap => "flatMap ",
                TransformOp::Filter => "filter ",
                TransformOp::Some => "some ",
                TransformOp::Every => "every ",
                TransformOp::Find => "find ",
                TransformOp::TakeWhile => "takeWhile ",
                TransformOp::DropWhile => "dropWhile ",
                TransformOp::DistinctBy => "distinctBy ",
                TransformOp::MapObject => "mapObject ",
                TransformOp::FilterObject => "filterObject ",
                TransformOp::GroupBy => "groupBy ",
                TransformOp::OrderBy => "orderBy ",
            });
            // A lambda, and an operand as loose as the transform itself
            // (`xs takeWhile (a f b)`), keep their parentheses.
            if matches!(function.kind, ExprKind::Lambda(_)) || precedence(function) <= 1 {
                self.write("(");
                self.format_expr(function, 0);
                self.write(")");
            } else {
                self.format_expr(function, 0);
            }
            self.emit_nested_trailing_comment_after(function.span.end);
        }
        self.indent -= 1;
        if needs_wrap {
            self.write(")");
        }
    }

    /// The left operand of a transform, `with { … }` or `update { … }`.
    /// A lambda, an `if` and a `match` extend to the right, so without
    /// their parentheses they would take the operator into their body.
    fn format_left_operand(&mut self, expr: &Expr, parent_prec: u8) {
        if matches!(
            expr.kind,
            ExprKind::Lambda(_) | ExprKind::IfElse { .. } | ExprKind::Match { .. }
        ) {
            self.write("(");
            self.format_expr(expr, 0);
            self.write(")");
        } else {
            self.format_expr(expr, parent_prec);
        }
    }

    fn format_expr_inline(&mut self, expr: &Expr, parent_prec: u8) {
        let current_prec = precedence(expr);
        let needs_wrap = current_prec < parent_prec;
        if needs_wrap {
            self.write("(");
        }

        match &expr.kind {
            ExprKind::Error => self.write("<error>"),
            ExprKind::Null => self.write("null"),
            ExprKind::Bool(value) => self.write(if *value { "true" } else { "false" }),
            ExprKind::Number(value) => self.write(render_number(value)),
            // A string that interpolates keeps its text: its interpolations
            // are code.
            ExprKind::String(literal) if literal.interpolates() => self.write(literal.raw()),
            ExprKind::Temporal(text) => self.write(&format!("|{text}|")),
            // Without braces the value ends before a transform or infix
            // call (`xs map d: a map f` is `(xs map d: a) map f`).
            ExprKind::BareField(field) => self.format_field(field, 2),
            ExprKind::String(literal) => self.write(&render_string(
                &lina_parser::unescape_string(literal.raw()),
                literal.style,
            )),
            // A line that starts with `ns` (or `schema`, `annotation`)
            // declares something, and the lexer reads its `/` as division:
            // a name of that spelling keeps a line of its own from
            // starting with it.
            ExprKind::Identifier(name)
                if matches!(name.as_str(), "ns" | "schema" | "annotation")
                    && self.at_line_start() =>
            {
                self.write(&format!("({name})"));
            }
            ExprKind::Identifier(name) => self.write(name),
            ExprKind::Regex(pattern) => self.write(&render_regex(pattern)),
            // The parentheses end null-safe navigation; they stay.
            ExprKind::Group(inner) => {
                self.write("(");
                self.format_expr(inner, 0);
                self.write(")");
            }
            ExprKind::Array(items) => self.format_array(items, expr.span.end),
            ExprKind::Object(fields) => self.format_object(fields, expr.span.end),
            ExprKind::Unary { op, expr: inner } => {
                self.write(match op {
                    UnaryOp::Not => "!",
                    UnaryOp::Negate => "-",
                });
                let start = self.out.len();
                self.format_expr_inline(inner, current_prec);
                // `- -u` must not become the `--` operator.
                if *op == UnaryOp::Negate && self.out[start..].starts_with('-') {
                    self.out.insert(start, ' ');
                }
            }
            ExprKind::Binary { left, op, right } => {
                self.format_expr_inline(left, current_prec);
                self.write(" ");
                self.write(binary_op_text(*op));
                self.write(" ");
                // Operators are left-associative, and `++` and `+` share a
                // level: `a ++ (b + c)` keeps its parentheses.
                let right_prec = if !matches!(op, BinaryOp::And | BinaryOp::Or) {
                    current_prec + 1
                } else {
                    current_prec
                };
                self.format_expr_inline(right, right_prec);
            }
            ExprKind::Member {
                object,
                property,
                optional,
            } => {
                self.format_expr_inline(object, current_prec);
                let text = render_member_property(property, *optional);
                self.write(after_descendants(object, &text));
            }
            ExprKind::ImmediateSelect { object, property } => {
                self.format_expr_inline(object, current_prec);
                self.write(".*");
                if let Some(attribute) = property.strip_prefix('@') {
                    // `.*@name`, or `.*@` alone.
                    self.write("@");
                    if !attribute.is_empty() {
                        self.write(&render_selector_property(attribute));
                    }
                } else if property != "*" {
                    self.write(&render_selector_property(property));
                }
            }
            ExprKind::ImmediateKeyValueSelect { object, property } => {
                self.format_expr_inline(object, current_prec);
                self.write(after_descendants(object, ".&"));
                self.write(&render_selector_property(property));
            }
            ExprKind::DescendantSelect { object, property } => {
                self.format_expr_inline(object, current_prec);
                self.write("..");
                if property == "*" {
                    self.write("*");
                } else if let Some(name) = property.strip_prefix('*') {
                    // `..*name`
                    self.write("*");
                    self.write(&render_selector_property(name));
                } else if !property.is_empty() {
                    self.write(&render_selector_property(property));
                }
            }
            ExprKind::Attributes { object, optional } => {
                self.format_expr_inline(object, current_prec);
                self.write(after_descendants(
                    object,
                    if *optional { "?.@" } else { ".@" },
                ));
            }
            ExprKind::MetadataSelect { object, name } => {
                self.format_expr_inline(object, current_prec);
                self.write(after_descendants(object, ".^"));
                if let Some(name) = name {
                    self.write(&render_metadata_name(name));
                }
            }
            ExprKind::Metadata { value, metadata } => {
                // Left-associative at the level of infix calls.
                match &value.kind {
                    ExprKind::Metadata { .. } | ExprKind::InfixCall { .. } => {
                        self.format_expr_inline(value, current_prec)
                    }
                    ExprKind::Lambda(_) => {
                        self.write("(");
                        self.format_expr(value, 0);
                        self.write(")");
                    }
                    _ => self.format_expr_inline(value, current_prec + 1),
                }
                self.write(" <~ ");
                if matches!(metadata.kind, ExprKind::Lambda(_)) {
                    self.write("(");
                    self.format_expr(metadata, 0);
                    self.write(")");
                } else {
                    self.format_expr_inline(metadata, current_prec + 1);
                }
            }
            ExprKind::Index { object, index } => {
                self.format_expr_inline(object, current_prec);
                self.write("[");
                self.format_expr(index, 0);
                self.write("]");
            }
            ExprKind::DynamicSelect { object, selector } => {
                self.format_expr_inline(object, current_prec);
                self.write("[(");
                self.format_expr(selector, 0);
                self.write(")]");
            }
            ExprKind::DynamicMultiSelect { object, selector } => {
                self.format_expr_inline(object, current_prec);
                self.write("[*(");
                self.format_expr(selector, 0);
                self.write(")]");
            }
            ExprKind::DynamicAttributeSelect { object, selector } => {
                self.format_expr_inline(object, current_prec);
                self.write("[@(");
                self.format_expr(selector, 0);
                self.write(")]");
            }
            ExprKind::DynamicKeyValueSelect { object, selector } => {
                self.format_expr_inline(object, current_prec);
                self.write("[&(");
                self.format_expr(selector, 0);
                self.write(")]");
            }
            ExprKind::Present { object } => {
                self.format_expr_inline(object, current_prec);
                self.write("?");
            }
            ExprKind::AssertPresent { object } => {
                self.format_expr_inline(object, current_prec);
                self.write("!");
            }
            ExprKind::FilterSelect { object, predicate } => {
                self.format_expr_inline(object, current_prec);
                self.write("[? ");
                self.format_expr(predicate, 0);
                self.write("]");
            }
            ExprKind::RangeIndex { object, start, end } => {
                self.format_expr_inline(object, current_prec);
                self.write("[");
                self.format_expr(start, 0);
                self.write(" to ");
                self.format_expr(end, 0);
                self.write("]");
            }
            ExprKind::Call { callee, args } => {
                self.format_expr_inline(callee, current_prec);
                self.write("(");
                for (index, arg) in args.iter().enumerate() {
                    if index > 0 {
                        self.write(", ");
                    }
                    self.format_expr(arg, 0);
                }
                self.write(")");
            }
            ExprKind::As {
                expr: inner,
                ty,
                options,
            } => {
                // `-x as T` is `-(x as T)`, so a prefix operand keeps its
                // parentheses.
                self.format_expr_inline(inner, current_prec + 1);
                self.write(" as ");
                self.format_as_type(ty);
                if let Some(options) = options {
                    self.write(" ");
                    self.format_expr_inline(options, 0);
                }
            }
            ExprKind::InfixCall {
                left,
                function,
                right,
                ..
            } => {
                let left_start = self.out.len();
                match &left.kind {
                    ExprKind::InfixCall { .. } => self.format_expr_inline(left, current_prec),
                    ExprKind::Lambda(_) => {
                        self.write("(");
                        self.format_expr(left, 0);
                        self.write(")");
                    }
                    _ => self.format_expr_inline(left, current_prec + 1),
                }
                // `s.@ f x` would select the attribute `f`, and `s.* f x`
                // the fields `f`: a selector waiting for a name ends in
                // parentheses.
                let left_text = &self.out[left_start..];
                if left_text.ends_with(".@")
                    || left_text.ends_with(".*")
                    || left_text.ends_with(".^")
                {
                    self.out.insert(left_start, '(');
                    self.write(")");
                }
                let left_end = self.out.len();
                self.write(" ");
                self.write(function);
                self.write(" ");
                let right_start = self.out.len();
                // `x with {…}` would be an update, `x match {…}` a match.
                let braced = matches!(function.as_str(), "with" | "match")
                    && matches!(right.kind, ExprKind::Object(_));
                let lambda = matches!(right.kind, ExprKind::Lambda(_));
                if lambda || braced {
                    self.write("(");
                    self.format_expr(right, 0);
                    self.write(")");
                } else {
                    self.format_expr_inline(right, current_prec + 1);
                }
                // `x is <type>` would be the type test: a call of `is`
                // keeps its right operand from starting like a type.
                if function == "is" && starts_like_a_type(&self.out[right_start..]) {
                    if self.out[right_start..].starts_with('-') {
                        // `x is - 1`: the sign apart from the number.
                        self.out.insert(right_start + 1, ' ');
                    } else if let Some((name, field)) = self.out[right_start..].split_once('.')
                        && is_identifier(name)
                        && field.starts_with(|ch: char| ch.is_ascii_uppercase())
                    {
                        // Joining the selector to its target would turn an
                        // infix call into the qualified type test "is m.T".
                        let dot = right_start + name.len();
                        self.out
                            .insert_str(dot, &format!("\n{}", "  ".repeat(self.indent + 1)));
                    } else if let ExprKind::Lambda(lambda) = &right.kind
                        && let Some(param) = shorthand_param(lambda)
                    {
                        // `x is y -> y`, the only lambda a call of `is`
                        // can take, in parentheses that end its body.
                        let head = format!("(({param}) -> ");
                        let body = self.out.split_off(right_start)[head.len()..].to_owned();
                        let left_text = self.out[left_start..left_end].to_owned();
                        self.out.truncate(left_start);
                        self.write(&format!("({left_text} is {param} -> {body}"));
                    }
                }
            }
            ExprKind::Lambda(lambda) => self.format_lambda(lambda),
            ExprKind::Do(block) => self.format_do_block(block, expr.span.end),
            ExprKind::Is { expr: inner, ty } => {
                self.format_expr_inline(inner, current_prec);
                self.write(" is ");
                let start = self.out.len();
                self.format_type_expr(ty);
                // `x is t` would call a function `is`: the parser reads a
                // type after `is` only when it looks like one.
                if !starts_like_a_type(&self.out[start..]) {
                    self.out.insert(start, '(');
                    self.write(")");
                }
            }
            ExprKind::ConditionalItem { value, condition } => {
                self.write("(");
                self.format_expr(value, 0);
                self.write(") if ");
                self.format_expr(condition, 0);
            }
            ExprKind::Transform { .. }
            | ExprKind::Update { .. }
            | ExprKind::UpdateCases { .. }
            | ExprKind::Match { .. }
            | ExprKind::IfElse { .. } => self.format_expr(expr, parent_prec),
        }

        if needs_wrap {
            self.write(")");
        }
    }

    fn format_array(&mut self, items: &[Expr], end: usize) {
        if items.is_empty() {
            self.write("[]");
            return;
        }
        if items.len() <= 3
            && items.iter().all(is_inline_expr)
            && !self.has_comment_between(
                items.first().map(|item| item.span.start).unwrap_or(end),
                end,
            )
        {
            self.write("[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.format_expr(item, 0);
            }
            self.write("]");
            return;
        }
        self.write("[");
        self.indent += 1;
        for (index, item) in items.iter().enumerate() {
            self.emit_comments_before(item.span.start);
            self.newline();
            self.format_expr(item, 0);
            if index + 1 < items.len() {
                self.write(",");
            }
            self.emit_nested_trailing_comment_after(item.span.end);
        }
        self.emit_comments_before(end.saturating_sub(1));
        self.indent -= 1;
        self.newline();
        self.write("]");
    }

    fn format_object(&mut self, fields: &[ObjectField], end: usize) {
        if fields.is_empty() {
            self.write("{}");
            return;
        }
        if fields.len() <= 2
            && fields.iter().all(|field| is_inline_expr(&field.value))
            && !self.has_comment_between(
                fields.first().map(|field| field.span.start).unwrap_or(end),
                end,
            )
        {
            self.write("{ ");
            for (index, field) in fields.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.format_object_field(field);
            }
            self.write(" }");
            return;
        }
        self.write("{");
        self.indent += 1;
        for (index, field) in fields.iter().enumerate() {
            self.emit_comments_before(field.span.start);
            self.newline();
            self.format_object_field(field);
            if index + 1 < fields.len() {
                self.write(",");
            }
            self.emit_nested_trailing_comment_after(field.span.end);
        }
        self.emit_comments_before(end.saturating_sub(1));
        self.indent -= 1;
        self.newline();
        self.write("}");
    }

    // Out of line: `format_expr` recurses for every nested expression, and
    // its frame must stay small.
    #[inline(never)]
    fn format_update_cases(
        &mut self,
        expr: &Expr,
        object: &Expr,
        cases: &[lina_ast::UpdateCase],
        parent_prec: u8,
    ) {
        let needs_wrap = parent_prec > 0;
        if needs_wrap {
            self.write("(");
        }
        self.format_left_operand(object, precedence(expr));
        self.write(" update {");
        self.indent += 1;
        for (index, case) in cases.iter().enumerate() {
            self.emit_comments_before(case.span.start);
            self.newline();
            match (&case.binding, &case.index_binding) {
                (Some(value), Some(index)) => self.write(&format!("({value}, {index}) at ")),
                (Some(value), None) => self.write(&format!("{value} at ")),
                _ => {}
            }
            for step in &case.path {
                match step {
                    UpdateStep::Field(name) => {
                        self.write(".");
                        self.write(&render_selector_property(name));
                    }
                    UpdateStep::Attribute(name) => {
                        self.write(".@");
                        self.write(&render_selector_property(name));
                    }
                    UpdateStep::MultiField(name) => {
                        self.write(".*");
                        self.write(&render_selector_property(name));
                    }
                    UpdateStep::Index(index) => {
                        self.write("[");
                        self.format_expr(index, 0);
                        self.write("]");
                    }
                    UpdateStep::All => self.write("[*]"),
                    UpdateStep::Filter(predicate) => {
                        self.write("[? ");
                        self.format_expr(predicate, 0);
                        self.write("]");
                    }
                }
            }
            if case.create {
                self.write("!");
            }
            if let Some(condition) = &case.condition {
                self.write(" if ");
                self.format_expr(condition, 0);
            }
            self.write(" -> ");
            self.format_expr(&case.value, 0);
            if index + 1 < cases.len() {
                self.write(",");
            }
            self.emit_nested_trailing_comment_after(case.span.end);
        }
        self.indent -= 1;
        self.newline();
        self.write("}");
        if needs_wrap {
            self.write(")");
        }
    }

    #[inline(never)]
    fn format_object_field(&mut self, field: &ObjectField) {
        self.format_field(field, 0);
    }

    /// Writes `field` with its value where an expression of precedence
    /// `value_prec` is expected.
    fn format_field(&mut self, field: &ObjectField, value_prec: u8) {
        if field.condition.is_some() {
            self.write("(");
        }
        if field.spread {
            self.write("(");
            self.format_expr(&field.value, 0);
            self.write(")");
            return;
        }
        match &field.dynamic_key {
            Some(key) => match &key.kind {
                ExprKind::String(literal)
                    if literal.style == StringStyle::Backtick || literal.interpolates() =>
                {
                    self.write(literal.raw())
                }
                _ => {
                    self.write("(");
                    self.format_expr(key, 0);
                    self.write(")");
                }
            },
            None => {
                if let Some(prefix) = &field.namespace {
                    self.write(prefix);
                    self.write("#");
                }
                self.write(&render_object_key(&field.key));
            }
        }
        if !field.attributes.is_empty() {
            self.write(" @(");
            for (index, attribute) in field.attributes.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.format_object_field(attribute);
            }
            self.write(")");
        }
        self.write(": ");
        self.format_expr(&field.value, value_prec);
        if let Some(condition) = &field.condition {
            self.write(") if ");
            self.format_expr(condition, 0);
        }
    }

    fn format_lambda(&mut self, lambda: &Lambda) {
        self.format_type_params(&lambda.type_params);
        self.write("(");
        for (index, param) in lambda.params.iter().enumerate() {
            if index > 0 {
                self.write(", ");
            }
            self.format_param(param);
        }
        self.write(")");
        if let Some(annotation) = &lambda.return_annotation {
            self.write(": ");
            self.format_type_expr(annotation);
        }
        self.write(" -> ");
        self.format_expr(&lambda.body, 0);
    }

    fn format_param(&mut self, param: &Param) {
        for annotation in &param.annotations {
            self.format_annotation(annotation);
            self.write(" ");
        }
        self.write(&param.name);
        if let Some(annotation) = &param.annotation {
            self.write(": ");
            self.format_type_expr(annotation);
        }
        if let Some(default) = &param.default {
            self.write(" = ");
            self.format_expr(default, 0);
        }
    }

    fn format_type_expr(&mut self, ty: &TypeExpr) {
        self.format_type_expr_at(ty, TypePrec::Function);
    }

    /// Writes `ty` where a type of precedence `parent` is expected,
    /// parenthesized when it binds more loosely.
    fn format_type_expr_at(&mut self, ty: &TypeExpr, parent: TypePrec) {
        let own = type_precedence(ty);
        if own < parent {
            self.write("(");
            self.format_type_expr_at(ty, TypePrec::Function);
            self.write(")");
            return;
        }
        match &ty.kind {
            TypeExprKind::Any => self.write("Any"),
            TypeExprKind::Null => self.write("Null"),
            TypeExprKind::Boolean => self.write("Boolean"),
            TypeExprKind::Number => self.write("Number"),
            TypeExprKind::String => self.write("String"),
            TypeExprKind::Date => self.write("Date"),
            TypeExprKind::Time => self.write("Time"),
            TypeExprKind::LocalDateTime => self.write("LocalDateTime"),
            TypeExprKind::DateTime => self.write("DateTime"),
            TypeExprKind::BooleanLiteral(value) => {
                self.write(if *value { "true" } else { "false" })
            }
            TypeExprKind::NumberLiteral(value) => match value.strip_prefix('-') {
                Some(positive) => {
                    self.write("-");
                    self.write(render_number(positive));
                }
                None => self.write(render_number(value)),
            },
            TypeExprKind::StringLiteral(literal) if literal.interpolates() => {
                self.write(literal.raw())
            }
            TypeExprKind::StringLiteral(literal) => self.write(&render_string(
                &lina_parser::unescape_string(literal.raw()),
                StringStyle::DoubleQuoted,
            )),
            TypeExprKind::Named(name) => self.write(name),
            TypeExprKind::Applied { name, args } => {
                self.write(name);
                self.format_type_args(args);
            }
            TypeExprKind::Array(item) => {
                self.write("Array");
                self.format_type_args(std::slice::from_ref(&**item));
            }
            TypeExprKind::Object {
                fields,
                closed,
                ordered,
            } => self.format_object_type(fields, *closed, *ordered, ty.span.end),
            TypeExprKind::Function { params, result } => {
                self.write("(");
                for (index, param) in params.iter().enumerate() {
                    if index > 0 {
                        self.write(", ");
                    }
                    if let Some(name) = &param.name {
                        self.write(name);
                        if param.optional {
                            self.write("?");
                        }
                        self.write(": ");
                    }
                    self.format_type_expr(&param.ty);
                }
                self.write(") -> ");
                self.format_type_expr_at(result, TypePrec::Function);
            }
            TypeExprKind::Union(members) => {
                for (index, member) in members.iter().enumerate() {
                    if index > 0 {
                        self.write(" | ");
                    }
                    self.format_type_expr_at(member, TypePrec::Intersection);
                }
            }
            TypeExprKind::Intersection(members) => {
                for (index, member) in members.iter().enumerate() {
                    if index > 0 {
                        self.write(" & ");
                    }
                    self.format_type_expr_at(member, TypePrec::Postfix);
                }
            }
            TypeExprKind::Select { target, field } => {
                self.format_type_expr_at(target, TypePrec::Postfix);
                self.write(".");
                self.write(&render_object_key(field));
            }
            TypeExprKind::Metadata {
                ty: inner,
                metadata,
            } => {
                self.format_type_expr_at(inner, TypePrec::Postfix);
                self.write(" ");
                self.format_expr_inline(metadata, 0);
            }
        }
    }

    /// The type of an `as`. Braces after it would be the options, so a type
    /// with metadata keeps its parentheses.
    #[inline(never)]
    fn format_as_type(&mut self, ty: &TypeExpr) {
        if matches!(ty.kind, TypeExprKind::Metadata { .. }) {
            self.write("(");
            self.format_type_expr(ty);
            self.write(")");
        } else {
            self.format_type_expr(ty);
        }
    }

    fn format_type_args(&mut self, args: &[TypeExpr]) {
        self.write("<");
        for (index, arg) in args.iter().enumerate() {
            if index > 0 {
                self.write(", ");
            }
            self.format_type_expr(arg);
        }
        self.write(">");
    }

    fn format_type_params(&mut self, params: &[TypeParam]) {
        if params.is_empty() {
            return;
        }
        self.write("<");
        for (index, param) in params.iter().enumerate() {
            if index > 0 {
                self.write(", ");
            }
            self.write(&param.name);
            if let Some(bound) = &param.bound {
                self.write(" <: ");
                self.format_type_expr(bound);
            }
        }
        self.write(">");
    }

    fn format_object_type_field(&mut self, field: &ObjectTypeField) {
        match &field.key {
            ObjectTypeKey::Name(name) if name == "_" => self.write("\"_\""),
            ObjectTypeKey::Name(name) => self.write(&render_object_key(name)),
            ObjectTypeKey::Namespaced { prefix, name } => {
                self.write(prefix);
                self.write("#");
                self.write(&render_object_key(name));
            }
            ObjectTypeKey::Any => self.write("_"),
            ObjectTypeKey::Type(key) => {
                self.write("(");
                self.format_type_expr(key);
                self.write(")");
            }
        }
        if field.repeated {
            self.write("*");
        }
        if field.optional {
            self.write("?");
        }
        if !field.attributes.is_empty() {
            self.write(" @(");
            for (index, attribute) in field.attributes.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.format_object_type_field(attribute);
            }
            self.write(")");
        }
        self.write(": ");
        self.format_type_expr(&field.ty);
    }

    fn format_object_type(
        &mut self,
        fields: &[ObjectTypeField],
        closed: bool,
        ordered: bool,
        end: usize,
    ) {
        let open = match (closed, ordered) {
            (true, true) => "{-|",
            (true, false) => "{|",
            (false, true) => "{-",
            (false, false) => "{",
        };
        let close = match (closed, ordered) {
            (true, true) => "|-}",
            (true, false) => "|}",
            (false, true) => "-}",
            (false, false) => "}",
        };
        if fields.is_empty() {
            self.write(open);
            self.write(close);
            return;
        }
        if fields.len() <= 2
            && fields.iter().all(is_inline_type_field)
            && !self.has_comment_between(
                fields.first().map(|field| field.span.start).unwrap_or(end),
                end,
            )
        {
            self.write(open);
            self.write(" ");
            for (index, field) in fields.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.format_object_type_field(field);
            }
            self.write(" ");
            self.write(close);
            return;
        }
        self.write(open);
        self.indent += 1;
        for (index, field) in fields.iter().enumerate() {
            self.emit_comments_before(field.span.start);
            self.newline();
            self.format_object_type_field(field);
            if index + 1 < fields.len() {
                self.write(",");
            }
            self.emit_nested_trailing_comment_after(field.span.end);
        }
        self.emit_comments_before(end.saturating_sub(1));
        self.indent -= 1;
        self.newline();
        self.write(close);
    }

    fn format_pattern(&mut self, pattern: &Pattern) {
        match &pattern.kind {
            PatternKind::Wildcard => self.write("_"),
            PatternKind::Binding(name) => self.write(name),
            PatternKind::Bound { name, pattern } => {
                self.write(name);
                self.write(": ");
                self.format_pattern(pattern);
            }
            PatternKind::Type(ty) => self.format_type_expr(ty),
            PatternKind::Null => self.write("null"),
            PatternKind::Bool(value) => self.write(if *value { "true" } else { "false" }),
            PatternKind::Number(value) => self.write(render_number(value)),
            PatternKind::String(value) => {
                self.write(&render_string(value, StringStyle::DoubleQuoted))
            }
            PatternKind::Array(items) => {
                if items.is_empty() {
                    self.write("[]");
                } else if items.len() <= 3
                    && !self.has_comment_between(
                        items
                            .first()
                            .map(|item| item.span.start)
                            .unwrap_or(pattern.span.end),
                        pattern.span.end,
                    )
                {
                    self.write("[");
                    for (index, item) in items.iter().enumerate() {
                        if index > 0 {
                            self.write(", ");
                        }
                        self.format_pattern(item);
                    }
                    self.write("]");
                } else {
                    self.write("[");
                    self.indent += 1;
                    for (index, item) in items.iter().enumerate() {
                        self.emit_comments_before(item.span.start);
                        self.newline();
                        self.format_pattern(item);
                        if index + 1 < items.len() {
                            self.write(",");
                        }
                        self.emit_nested_trailing_comment_after(item.span.end);
                    }
                    self.emit_comments_before(pattern.span.end.saturating_sub(1));
                    self.indent -= 1;
                    self.newline();
                    self.write("]");
                }
            }
            PatternKind::Object(fields) => self.format_object_pattern(fields),
            PatternKind::ArrayHeadTail { head, tail } => {
                self.write(&format!("[{head}, ...{tail}]"));
            }
            PatternKind::ObjectHeadTail { key, value, tail } => {
                self.write(&format!("{{ ({key}): {value}, ...{tail} }}"));
            }
        }
    }

    fn format_object_pattern(&mut self, fields: &[ObjectPatternField]) {
        if fields.is_empty() {
            self.write("{ }");
            return;
        }
        if fields.len() <= 2
            && !self.has_comment_between(
                fields
                    .first()
                    .map(|field| field.span.start)
                    .unwrap_or(usize::MAX),
                fields
                    .last()
                    .map(|field| field.span.end)
                    .unwrap_or(usize::MAX),
            )
        {
            self.write("{ ");
            for (index, field) in fields.iter().enumerate() {
                if index > 0 {
                    self.write(", ");
                }
                self.write(&render_object_key(&field.name));
                if matches!(&field.pattern.kind, PatternKind::Binding(name) if name == &field.name)
                {
                    continue;
                }
                self.write(": ");
                self.format_pattern(&field.pattern);
            }
            self.write(" }");
            return;
        }
        self.write("{");
        self.indent += 1;
        for (index, field) in fields.iter().enumerate() {
            self.emit_comments_before(field.span.start);
            self.newline();
            self.write(&render_object_key(&field.name));
            if !matches!(&field.pattern.kind, PatternKind::Binding(name) if name == &field.name) {
                self.write(": ");
                self.format_pattern(&field.pattern);
            }
            if index + 1 < fields.len() {
                self.write(",");
            }
            self.emit_nested_trailing_comment_after(field.span.end);
        }
        self.indent -= 1;
        self.newline();
        self.write("}");
    }

    fn write(&mut self, text: &str) {
        self.out.push_str(text);
    }

    /// Moves the trivia cursor over one token. A comment it passes that
    /// was not printed waits for the end of the output line, so that no
    /// comment is lost, wherever the printer jumps over it.
    fn advance(&mut self) {
        if let Some(token) = self.tokens.get(self.trivia_cursor)
            && token.kind == TokenKind::Comment
        {
            self.pending.push(token.text.trim_end());
        }
        self.trivia_cursor += 1;
    }

    /// Prints the comments waiting for the end of the line: block comments
    /// first, then line comments, each further line comment on a line of
    /// its own. A line comment never has code after it on its line.
    fn flush_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        let (blocks, lines): (Vec<&str>, Vec<&str>) = pending
            .into_iter()
            .partition(|comment| comment.starts_with("/*"));
        for (index, comment) in blocks.iter().chain(&lines).enumerate() {
            let line_comment = index >= blocks.len();
            if line_comment && index > blocks.len() {
                self.out.push('\n');
            }
            if self.out.is_empty() || self.out.ends_with('\n') {
                for _ in 0..self.indent {
                    self.out.push_str("  ");
                }
            } else if !self.out.ends_with(' ') {
                self.out.push(' ');
            }
            self.out.push_str(comment);
        }
    }

    fn emit_comments_before(&mut self, end: usize) {
        let mut saw_newline = false;
        while let Some(token) = self.tokens.get(self.trivia_cursor).copied() {
            if token.kind == TokenKind::Eof || token.span.start >= end {
                break;
            }
            match token.kind {
                TokenKind::Newline => {
                    saw_newline = true;
                }
                TokenKind::Comment => {
                    if saw_newline || self.out.is_empty() || self.out.ends_with('\n') {
                        // A comment on a line of its own.
                        self.flush_pending();
                        if !self.out.is_empty() && !self.out.ends_with('\n') {
                            self.out.push('\n');
                        }
                        for _ in 0..self.indent {
                            self.out.push_str("  ");
                        }
                        self.out.push_str(token.text.trim_end());
                        self.out.push('\n');
                    } else {
                        // A comment after code on its line stays there.
                        self.pending.push(token.text.trim_end());
                    }
                    saw_newline = false;
                    self.trivia_cursor += 1;
                    continue;
                }
                TokenKind::Whitespace => {}
                // Code printed already, such as `else`: a comment after it
                // on its line stays on that line.
                _ => saw_newline = false,
            }
            self.advance();
        }
    }

    /// The comments before the next `---`, which stay before it.
    fn emit_comments_before_separator(&mut self) {
        let separator = self.tokens[self.trivia_cursor.min(self.tokens.len())..]
            .iter()
            .find(|token| token.kind == TokenKind::Separator)
            .map(|token| token.span.start);
        if let Some(start) = separator {
            self.emit_comments_before(start);
        }
    }

    /// The comments after a declaration on its last line.
    fn emit_trailing_comment_after(&mut self, end: usize) {
        let mut scan = self.trivia_cursor;
        let mut saw_newline_before_end = false;
        while let Some(token) = self.tokens.get(scan) {
            if token.kind == TokenKind::Eof {
                return;
            }
            if token.span.end > end {
                break;
            }
            if token.kind == TokenKind::Newline {
                saw_newline_before_end = true;
            }
            scan += 1;
        }
        if saw_newline_before_end {
            return;
        }
        while self.trivia_cursor < scan {
            self.advance();
        }
        while let Some(token) = self.tokens.get(self.trivia_cursor) {
            match token.kind {
                TokenKind::Eof => break,
                TokenKind::Newline if token.span.start >= end => break,
                _ => self.advance(),
            }
        }
    }

    /// The comments after an item of a list on its line: the item's own
    /// tokens, its `,` and the comments after them, up to the line break
    /// or the next item.
    fn emit_nested_trailing_comment_after(&mut self, end: usize) {
        while let Some(token) = self.tokens.get(self.trivia_cursor) {
            match token.kind {
                TokenKind::Eof => break,
                TokenKind::Newline if token.span.start >= end => break,
                _ if token.span.end <= end => self.advance(),
                TokenKind::Comment | TokenKind::Whitespace | TokenKind::Comma => self.advance(),
                _ => break,
            }
        }
    }

    /// Whether a comment that has not been printed yet starts before `end`.
    fn has_pending_comment_before(&self, end: usize) -> bool {
        self.tokens
            .get(self.trivia_cursor..)
            .unwrap_or_default()
            .iter()
            .take_while(|token| token.span.start < end)
            .any(|token| token.kind == TokenKind::Comment)
    }

    fn has_comment_between(&self, start: usize, end: usize) -> bool {
        // Each inline array or object asks about its own span.
        let first = self
            .tokens
            .partition_point(|token| token.span.start < start);
        self.tokens[first..]
            .iter()
            .take_while(|token| token.span.start < end)
            .any(|token| token.kind == TokenKind::Comment)
    }

    fn line(&mut self, text: &str) {
        self.write(text);
        self.newline();
    }

    /// Whether nothing but indentation precedes the output's end on its line.
    fn at_line_start(&self) -> bool {
        self.out
            .rsplit('\n')
            .next()
            .is_none_or(|line| line.chars().all(|ch| ch == ' '))
    }

    fn newline(&mut self) {
        self.flush_pending();
        if self.out.ends_with('\n') {
            for _ in 0..self.indent {
                self.out.push_str("  ");
            }
            return;
        }
        self.out.push('\n');
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }
}

fn precedence(expr: &Expr) -> u8 {
    match &expr.kind {
        // `>>` and `<<` share the level of `+`.
        ExprKind::InfixCall { function, .. } if function == ">>" || function == "<<" => 8,
        // `a to b` shares the level of the comparisons.
        ExprKind::InfixCall { function, .. } if function == "to" => 7,
        ExprKind::IfElse { .. }
        | ExprKind::Match { .. }
        | ExprKind::Transform { .. }
        | ExprKind::InfixCall { .. }
        | ExprKind::Metadata { .. }
        | ExprKind::Update { .. }
        | ExprKind::UpdateCases { .. } => 1,
        ExprKind::Lambda(_) => 2,
        ExprKind::ConditionalItem { .. } => 0,
        ExprKind::Is { .. } => 7,
        ExprKind::As { .. } => 10,
        ExprKind::Binary { op, .. } => match op {
            BinaryOp::NullishCoalesce => 3,
            BinaryOp::Or => 4,
            BinaryOp::And => 5,
            BinaryOp::Equal | BinaryOp::NotEqual | BinaryOp::Similar => 6,
            BinaryOp::Less | BinaryOp::LessEq | BinaryOp::Greater | BinaryOp::GreaterEq => 7,
            BinaryOp::Merge | BinaryOp::ObjectSubtract | BinaryOp::Add | BinaryOp::Subtract => 8,
            BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Remainder => 9,
        },
        ExprKind::Unary { .. } => 10,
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
        | ExprKind::Call { .. } => 11,
        // An operand on its own: parentheses would make its key an
        // expression.
        ExprKind::BareField(_) | ExprKind::Temporal(_) => 11,
        _ => 12,
    }
}

/// Whether a type printed after `is` starts as the parser expects a type
/// to: an upper-case name, `module.Type`, a literal, `{` or `(`.
/// The parameter of a lambda that can be written `x -> body`: one plain
/// parameter, no types.
fn shorthand_param(lambda: &Lambda) -> Option<&str> {
    match lambda.params.as_slice() {
        [param]
            if lambda.type_params.is_empty()
                && lambda.return_annotation.is_none()
                && param.annotations.is_empty()
                && param.annotation.is_none()
                && param.default.is_none() =>
        {
            Some(&param.name)
        }
        _ => None,
    }
}

fn starts_like_a_type(text: &str) -> bool {
    text.starts_with(|ch: char| {
        ch.is_ascii_uppercase() || ch.is_ascii_digit() || matches!(ch, '"' | '\'' | '`' | '{' | '(')
    }) || text
        .strip_prefix('-')
        .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()))
        || {
            let word: String = text
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            word == "true" || word == "false"
        }
        || text
            .split_once('.')
            .is_some_and(|(_, name)| name.starts_with(|ch: char| ch.is_ascii_uppercase()))
        || {
            // `module::Type`: the last segment of the path names the type.
            let path: String = text
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | ':'))
                .collect();
            path.contains("::")
                && path
                    .rsplit("::")
                    .next()
                    .is_some_and(|name| name.starts_with(|ch: char| ch.is_ascii_uppercase()))
        }
}

fn binary_op_text(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Merge => "++",
        BinaryOp::ObjectSubtract => "--",
        BinaryOp::Add => "+",
        BinaryOp::Subtract => "-",
        BinaryOp::Multiply => "*",
        BinaryOp::Divide => "/",
        BinaryOp::Remainder => "%",
        BinaryOp::Equal => "==",
        BinaryOp::NotEqual => "!=",
        BinaryOp::Less => "<",
        BinaryOp::LessEq => "<=",
        BinaryOp::Greater => ">",
        BinaryOp::GreaterEq => ">=",
        BinaryOp::And => "&&",
        BinaryOp::Or => "||",
        BinaryOp::NullishCoalesce => "??",
        BinaryOp::Similar => "~=",
    }
}

/// Number literals are written as they were.
fn render_number(text: &str) -> &str {
    text
}

fn render_string(value: &str, style: StringStyle) -> String {
    let quote = match style {
        StringStyle::SingleQuoted => '\'',
        StringStyle::DoubleQuoted => '"',
        StringStyle::Backtick => '`',
    };
    let mut out = String::new();
    out.push(quote);
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\'' if quote == '\'' => out.push_str("\\'"),
            '"' if quote == '"' => out.push_str("\\\""),
            '`' if quote == '`' => out.push_str("\\`"),
            // `$` starts an interpolation in every string.
            '$' => out.push_str("\\$"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(ch))),
            _ => out.push(ch),
        }
    }
    out.push(quote);
    out
}

fn render_object_key(key: &str) -> String {
    if is_identifier(key) {
        key.to_owned()
    } else {
        render_string(key, StringStyle::DoubleQuoted)
    }
}

fn render_selector_property(property: &str) -> String {
    let split = lina_ast::split_selector_name(property);
    let name = if is_identifier(&split.name) {
        split.name
    } else {
        render_string(&split.name, StringStyle::DoubleQuoted)
    };
    match split.namespace {
        Some(prefix) => format!("{prefix}#{name}"),
        None => name,
    }
}

/// `/pattern/`, with `/` written `\/`.
fn render_regex(pattern: &str) -> String {
    format!("/{}/", pattern.replace('/', "\\/"))
}

/// A selector after a bare `..` (`x..@id`, `x..^class`, `x..&k`, `x..#`),
/// which selects every descendant, is written without its own `.`.
fn after_descendants<'a>(object: &Expr, selector: &'a str) -> &'a str {
    match &object.kind {
        ExprKind::DescendantSelect { property, .. } if property.is_empty() => {
            selector.strip_prefix('.').unwrap_or(selector)
        }
        _ => selector,
    }
}

/// A metadata name is a plain name: `#` and `@` have no meaning in it.
fn render_metadata_name(name: &str) -> String {
    if is_identifier(name) {
        name.to_owned()
    } else {
        render_string(name, StringStyle::DoubleQuoted)
    }
}

fn render_member_property(property: &str, optional: bool) -> String {
    let prefix = if optional { "?." } else { "." };
    // `.#`: the namespace selector.
    if property == "#" {
        return format!("{prefix}#");
    }
    if let Some(attribute) = property.strip_prefix('@') {
        format!("{prefix}@{}", render_selector_property(attribute))
    } else {
        format!("{prefix}{}", render_selector_property(property))
    }
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(ch) if ch == '_' || ch.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn is_inline_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Error
        | ExprKind::Null
        | ExprKind::Bool(_)
        | ExprKind::Number(_)
        | ExprKind::String(_)
        | ExprKind::Regex(_)
        | ExprKind::Temporal(_)
        | ExprKind::Identifier(_) => true,
        ExprKind::BareField(field) => {
            field.dynamic_key.as_deref().is_none_or(is_inline_expr) && is_inline_expr(&field.value)
        }
        ExprKind::Array(items) => items.len() <= 3 && items.iter().all(is_inline_expr),
        ExprKind::Object(fields) => {
            fields.len() <= 2
                && fields.iter().all(|field| {
                    field.condition.is_none()
                        && field.dynamic_key.is_none()
                        && field.attributes.is_empty()
                        && !field.spread
                        && is_inline_expr(&field.value)
                })
        }
        ExprKind::Unary { expr, .. } | ExprKind::Group(expr) => is_inline_expr(expr),
        ExprKind::Binary { left, right, .. } => is_inline_expr(left) && is_inline_expr(right),
        ExprKind::Member { object, .. } => is_inline_expr(object),
        ExprKind::ImmediateSelect { object, .. } => is_inline_expr(object),
        ExprKind::ImmediateKeyValueSelect { object, .. } => is_inline_expr(object),
        ExprKind::DescendantSelect { object, .. } => is_inline_expr(object),
        ExprKind::Attributes { object, .. } => is_inline_expr(object),
        ExprKind::MetadataSelect { object, .. } => is_inline_expr(object),
        ExprKind::Metadata { value, metadata } => is_inline_expr(value) && is_inline_expr(metadata),
        ExprKind::Index { object, index } => is_inline_expr(object) && is_inline_expr(index),
        ExprKind::DynamicSelect { object, selector }
        | ExprKind::DynamicMultiSelect { object, selector }
        | ExprKind::DynamicAttributeSelect { object, selector }
        | ExprKind::DynamicKeyValueSelect { object, selector } => {
            is_inline_expr(object) && is_inline_expr(selector)
        }
        ExprKind::Present { object } | ExprKind::AssertPresent { object } => is_inline_expr(object),
        ExprKind::FilterSelect { object, predicate } => {
            is_inline_expr(object) && is_inline_expr(predicate)
        }
        ExprKind::RangeIndex { object, start, end } => {
            is_inline_expr(object) && is_inline_expr(start) && is_inline_expr(end)
        }
        ExprKind::As { expr, options, .. } => {
            is_inline_expr(expr) && options.as_deref().is_none_or(is_inline_expr)
        }
        ExprKind::Call { callee, args } => {
            is_inline_expr(callee) && args.iter().all(is_inline_expr)
        }
        ExprKind::Is { expr, ty } => is_inline_expr(expr) && is_inline_type(ty),
        ExprKind::ConditionalItem { value, condition } => {
            is_inline_expr(value) && is_inline_expr(condition)
        }
        // `a to b` reads as one value, as a binary operator does.
        ExprKind::InfixCall {
            function,
            left,
            right,
            ..
        } if function == "to" => is_inline_expr(left) && is_inline_expr(right),
        ExprKind::Lambda(_)
        | ExprKind::Do(_)
        | ExprKind::Transform { .. }
        | ExprKind::InfixCall { .. }
        | ExprKind::Update { .. }
        | ExprKind::UpdateCases { .. }
        | ExprKind::Match { .. }
        | ExprKind::IfElse { .. } => false,
    }
}

fn is_inline_type(ty: &TypeExpr) -> bool {
    match &ty.kind {
        TypeExprKind::Any
        | TypeExprKind::Null
        | TypeExprKind::Boolean
        | TypeExprKind::Number
        | TypeExprKind::String
        | TypeExprKind::Date
        | TypeExprKind::Time
        | TypeExprKind::LocalDateTime
        | TypeExprKind::DateTime
        | TypeExprKind::BooleanLiteral(_)
        | TypeExprKind::NumberLiteral(_)
        | TypeExprKind::StringLiteral(_)
        | TypeExprKind::Named(_) => true,
        TypeExprKind::Applied { args, .. } => args.iter().all(is_inline_type),
        TypeExprKind::Array(item) => is_inline_type(item),
        TypeExprKind::Object { fields, .. } => {
            fields.len() <= 2 && fields.iter().all(is_inline_type_field)
        }
        TypeExprKind::Function { params, result } => {
            params.iter().all(|param| is_inline_type(&param.ty)) && is_inline_type(result)
        }
        TypeExprKind::Union(members) | TypeExprKind::Intersection(members) => {
            members.iter().all(is_inline_type)
        }
        TypeExprKind::Select { target, .. } => is_inline_type(target),
        TypeExprKind::Metadata { ty, .. } => is_inline_type(ty),
    }
}

fn is_inline_type_field(field: &ObjectTypeField) -> bool {
    field.attributes.is_empty() && is_inline_type(&field.ty)
}

/// How tightly a type binds, loosest first: a function type's result
/// extends to the right, `|` binds more loosely than `&`, and selectors
/// and metadata apply to a single type.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TypePrec {
    Function,
    Union,
    Intersection,
    Postfix,
}

fn type_precedence(ty: &TypeExpr) -> TypePrec {
    match &ty.kind {
        TypeExprKind::Function { .. } => TypePrec::Function,
        TypeExprKind::Union(_) => TypePrec::Union,
        TypeExprKind::Intersection(_) => TypePrec::Intersection,
        // `Number {…}` cannot take a selector; it groups as a postfix
        // operand only in parentheses.
        TypeExprKind::Metadata { .. } => TypePrec::Intersection,
        _ => TypePrec::Postfix,
    }
}

#[cfg(test)]
mod tests {
    use super::format_source;
    use lina_lexer::lex;
    use lina_parser::parse;
    use lina_syntax::TokenKind;
    use lina_value::{Key as ValueKey, Object, Value};
    use proptest::prelude::*;

    /// Runs a Lina module on the runtime and returns its result, printed.
    fn parse_and_eval(source: &str, payload: Option<Value>) -> Result<String, String> {
        let parsed = lina_lower::parse(source);
        if let Some(error) = parsed.errors.first() {
            return Err(error.message.clone());
        }
        let program = lina_runtime::compile(
            &parsed.module,
            &lina_runtime::NoModules,
            &lina_runtime::CompileOptions::default(),
        )
        .map_err(|errors| format!("{errors:?}"))?;
        let mut inputs = std::collections::HashMap::new();
        if let Some(payload) = payload {
            inputs.insert("payload".to_owned(), payload);
        }
        lina_runtime::run(&program, &inputs, &lina_runtime::RunOptions::default())
            .map(|value| format!("{value:?}"))
            .map_err(|error| error.message)
    }

    const KEYWORDS: &[&str] = &[
        "null", "true", "false", "import", "from", "export", "type", "match", "with", "if", "else",
        "input", "var", "output", "default", "as", "map", "flatMap", "filter", "groupBy",
        "orderBy",
    ];

    fn arb_ident() -> impl Strategy<Value = String> {
        "[a-z]{1,8}".prop_filter("plain identifier", |value| {
            let lexed = lex(value);
            lexed.tokens[0].kind == TokenKind::Ident
                && !matches!(
                    value.as_str(),
                    "schema" | "format" | "some" | "every" | "find" | "to"
                )
        })
    }

    #[derive(Debug, Clone, Copy)]
    enum Quote {
        Double,
        Single,
        Backtick,
    }

    /// Writes `text` as a Lina string literal, independently of the formatter.
    fn quoted(text: &str, quote: Quote) -> String {
        let quote = match quote {
            Quote::Backtick if text.contains("${") => '"',
            Quote::Double => '"',
            Quote::Single => '\'',
            Quote::Backtick => '`',
        };
        let mut out = String::from(quote);
        for ch in text.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                // `$` interpolates in every string.
                '$' => out.push_str("\\$"),
                ch if ch == quote => {
                    out.push('\\');
                    out.push(ch);
                }
                ch => out.push(ch),
            }
        }
        out.push(quote);
        out
    }

    fn arb_quote() -> impl Strategy<Value = Quote> {
        prop_oneof![
            Just(Quote::Double),
            Just(Quote::Single),
            Just(Quote::Backtick)
        ]
    }

    /// Text with quotes, backslashes, control characters, unicode and keyword names.
    fn arb_text() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            6 => "[A-Za-z0-9 _-]",
            1 => Just("\"".to_owned()),
            1 => Just("'".to_owned()),
            1 => Just("`".to_owned()),
            1 => Just("\\".to_owned()),
            1 => Just("\n".to_owned()),
            1 => Just("\t".to_owned()),
            1 => Just("é".to_owned()),
            1 => Just("日本".to_owned()),
            1 => Just("🙂".to_owned()),
            1 => Just("$".to_owned()),
            1 => Just("{".to_owned()),
            1 => prop::sample::select(KEYWORDS).prop_map(str::to_owned),
        ];
        prop::collection::vec(piece, 0..8).prop_map(|pieces| pieces.concat())
    }

    fn arb_string_literal() -> impl Strategy<Value = String> {
        (arb_text(), arb_quote()).prop_map(|(text, quote)| quoted(&text, quote))
    }

    /// An object key as written in source, and a selector that reads it back.
    #[derive(Debug, Clone)]
    struct Key {
        source: String,
        selector: String,
    }

    fn arb_key() -> impl Strategy<Value = Key> {
        prop_oneof![
            arb_ident().prop_map(|name| Key {
                selector: format!(".{name}"),
                source: name,
            }),
            prop::sample::select(KEYWORDS).prop_map(|name| Key {
                source: name.to_owned(),
                selector: format!(".{name}"),
            }),
            (arb_text(), arb_quote(), arb_quote()).prop_map(|(text, key_quote, selector_quote)| {
                Key {
                    source: quoted(&text, key_quote),
                    selector: format!(".{}", quoted(&text, selector_quote)),
                }
            }),
        ]
    }

    fn arb_simple_expr() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("true".to_owned()),
            Just("false".to_owned()),
            (0u16..5000).prop_map(|value| value.to_string()),
            arb_string_literal(),
            prop::sample::select(
                &[
                    "payload.name",
                    "payload.type",
                    "payload.\"x\\\"y\"",
                    "payload.'x\"y'",
                    "upper(payload.name)",
                    "payload.id",
                ][..]
            )
            .prop_map(str::to_owned),
        ]
    }

    fn arb_valid_module() -> impl Strategy<Value = String> {
        prop_oneof![
            arb_simple_expr().prop_map(|expr| format!("%lina 0.1\n---\n{expr}\n")),
            prop::collection::vec((arb_key(), arb_simple_expr()), 1..4).prop_map(|fields| {
                let fields = fields
                    .iter()
                    .map(|(key, expr)| format!("{}: {expr}", key.source))
                    .collect::<Vec<_>>();
                format!(
                    "%lina 0.1\ninput payload: {{ id: Number }}\n---\n{{\n  {}\n}}\n",
                    fields.join(",\n  ")
                )
            }),
            (arb_ident(), arb_simple_expr())
                .prop_map(|(name, expr)| format!("%lina 0.1\nvar {name} = {expr}\n---\n{name}\n")),
            (arb_key(), arb_simple_expr()).prop_map(|(key, expr)| format!(
                "---\n{{ {}: {expr} }}{}\n",
                key.source, key.selector
            )),
            (arb_key(), arb_key(), arb_simple_expr()).prop_map(|(outer, inner, expr)| format!(
                "---\n{{ {}: {{ {}: 1 }} }} with {{ {}.{}: {expr} }}\n",
                outer.source, inner.source, outer.source, inner.source
            )),
            (arb_key(), arb_simple_expr()).prop_map(|(key, expr)| format!(
                "---\nmatch ({{ {}: {expr} }}) {{ {{ {}: value }} -> value, _ -> null }}\n",
                key.source, key.source
            )),
            arb_key().prop_map(|key| format!(
                "type Shape = {{ {}?: String, id: Number }}\n---\n1\n",
                key.source
            )),
        ]
    }

    fn test_payload() -> Value {
        Value::Object(Object::from_entries(vec![
            (ValueKey::new("id"), Value::from(7i64)),
            (ValueKey::new("name"), Value::from("Ada")),
            (ValueKey::new("type"), Value::from("vip")),
            (ValueKey::new("x\"y"), Value::from("quoted")),
        ]))
    }

    #[test]
    fn refuses_output_past_the_nesting_limit() {
        // Found by the formatter fuzzer: each lambda body gains parentheses.
        let source = "1-a->".repeat(40) + "1";
        assert!(parse(&source).diagnostics.is_empty());
        if let Ok(formatted) = format_source(&source) {
            assert!(parse(&formatted).diagnostics.is_empty(), "{formatted}");
        }
    }

    /// The lowered tree's debug text without its spans (`12..30`).
    fn lowered_without_spans(source: &str) -> String {
        let lowered = lina_lower::parse(source);
        assert!(lowered.errors.is_empty(), "{source}: {:?}", lowered.errors);
        let text = format!("{:?}", lowered.module);
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(start) = rest.find(|ch: char| ch.is_ascii_digit()) {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            let digits = |text: &str| {
                text.find(|ch: char| !ch.is_ascii_digit())
                    .unwrap_or(text.len())
            };
            let first = digits(rest);
            let after = &rest[first..];
            match after.strip_prefix("..") {
                Some(end) if end.starts_with(|ch: char| ch.is_ascii_digit()) => {
                    out.push('_');
                    rest = &end[digits(end)..];
                }
                _ => {
                    out.push_str(&rest[..first]);
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn keeps_the_meaning_of_line_breaks_after_is_and_ns() {
        // Found by the formatter fuzzer: a type after `is` on the next
        // line, behind a line comment, was read as a call of `is`, and the
        // formatter joined the lines into a type test. A call of `is`
        // whose operand the formatter printed like a type became one too.
        // So did a name `ns` joined with the line after it.
        for source in [
            "[\n  null is//c\n  ((a, b) -> a) is Function\n]\n",
            "[\n  null is//c\n  {} is Object\n]\n",
            "[\n  null is//c\n  1 to 3 is Range\n]\n",
            "[\n  null is//c\n  \"a\" f Binary\n]\n",
            "[\n  1 to 3 is\n  1 to 3\n    map $ * 10\n]\n",
            "[\n  a is - 1,\n  a //c\n  is -(1)\n]\n",
            "[\n  a is x -> x,\n  (a is x -> x) map f,\n  a is /* c */ x -> x + 1\n]\n",
            "[\n  a + //c\n  b,\n  a map //c\n  $ + 1,\n  a f //c\n  b\n]\n",
            "ns\n  i2 \"2fxa0i2a\"\n",
            "ns //c\n  R /?f!./\n",
            "[ns, ns R /a/, ns.x]\n",
            "[v, schema\n  x y]\n",
            "---\nschema\n  x y\n",
            "do { ns\n  x \"y\" }\n",
            "[do { annotation\n  x(1) }]\n",
        ] {
            let formatted = format_source(source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
            assert_eq!(
                lowered_without_spans(source),
                lowered_without_spans(&formatted),
                "{source}formatted as\n{formatted}"
            );
            assert_eq!(format_source(&formatted).unwrap(), formatted);
        }
        assert_eq!(format_source("ns\n  x \"y\"").unwrap(), "(ns) x \"y\"\n");
        assert_eq!(
            format_source("[a is - 1, a is x -> x]").unwrap(),
            "[\n  a is - 1,\n  (a is x -> x)\n]\n"
        );
    }

    #[test]
    fn keeps_a_qualified_type_after_is_bare() {
        let source = "import util from \"./util.lina\"\n---\nx is util::Customer\n";
        assert_eq!(format_source(source).unwrap(), source);
    }

    #[test]
    fn keeps_the_meaning_of_range_expressions() {
        for (source, expected) in [
            (
                "---\n[(a < b) to c, 1 to n - 1]\n",
                "[(a < b) to c, 1 to n - 1]\n",
            ),
            (
                "---\n[(1 to 3) + 4, xs[1 to 2]]\n",
                "[(1 to 3) + 4, xs[1 to 2]]\n",
            ),
        ] {
            assert_eq!(format_source(source).unwrap(), expected);
        }
    }

    #[test]
    fn round_trips_the_batch_three_constructs() {
        let source = r#"import * from "acme::Utils"
@TailRec
var f = (n, acc = 0) -> if (n == 0) acc else f(n - 1, acc + n)
@Since(version = "1.0")
var g = (a: String) -> a
var g = (a: Number, b) -> a + b
---
{
  a: x.#,
  b: x..*name,
  c: x.*@id,
  d: x..@id,
  e: x."a#b",
  f: x."@a",
  g: (x.a)[0],
  h: (x.a)..b,
  i: "a-b" replace /-\// with "+",
  j: "abc" match /b/,
  k: [1e3, 1.5E-2, a / b],
  l: "banana" find "an",
  m: y with ({ a: 1 }),
  k @((attrs), (b: 2) if c): 1,
  (key) @(x: 1): 2,
}
"#;
        let formatted = format_source(source).unwrap();
        for expected in [
            "import * from \"acme::Utils\"\n",
            "@TailRec\nvar f = ",
            "@Since(version = \"1.0\")\nvar g = (a: String) -> a\nvar g = (a: Number, b) -> a + b\n",
            "a: x.#,",
            "b: x..*name,",
            "c: x.*@id,",
            "d: x..@id,",
            "e: x.\"a#b\",",
            "f: x.\"@a\",",
            "g: (x.a)[0],",
            "h: (x.a)..b,",
            "i: \"a-b\" replace /-\\// with \"+\",",
            "j: \"abc\" match /b/,",
            "k: [1e3, 1.5E-2, a / b],",
            "l: \"banana\" find \"an\",",
            "m: y with ({ a: 1 }),",
            "k @((attrs), (b: 2) if c): 1,",
            "(key) @(x: 1): 2\n",
        ] {
            assert!(formatted.contains(expected), "{expected}\n{formatted}");
        }
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        // A library module keeps having no body.
        let formatted = format_source("export var a = 1\nexport var b = 2\n").unwrap();
        assert_eq!(formatted, "export var a = 1\nexport var b = 2\n");
    }

    #[test]
    fn keeps_language_level_spelling_and_deprecation_status() {
        for level in ["0.1", r#""0.1""#, "'0.1'", "`0.1`", "`pc0`"] {
            let source = format!("%lina {level}\n---\n1\n");
            assert_eq!(format_source(&source).unwrap(), source);
        }
    }

    #[test]
    fn keeps_dollars_temporal_literals_interpolations_and_unquoted_paths() {
        let source = r#"import camelize, capitalize as cap from lina::core::Strings
import { pluralize } from lina::core::Strings
import lina::core::Arrays
import lina::core::Objects as O
import S from "lina::core::Strings"
input payload application/csv separator=";"
---
{
  a: payload map $.name,
  b: payload mapObject ($$): $ + 1,
  c: payload[?($.price > 1)],
  d: |2024-01-15| + |P1D|,
  e: "n=$n, $(n + 1), cost \$5",
  f: `t=${n} $(n)`,
  g: lina::core::Strings::camelize("a b"),
  h: { "k$(n)": 1 },
  i: "plain"
}
"#;
        let formatted = format_source(source).unwrap();
        for expected in [
            "import camelize, capitalize as cap from lina::core::Strings\n",
            "import { pluralize } from lina::core::Strings\n",
            "import lina::core::Arrays\n",
            "import lina::core::Objects as O\n",
            "import S from \"lina::core::Strings\"\n",
            "input payload application/csv separator=\";\"\n",
            "map $.name",
            "mapObject ($$): $ + 1",
            "$.price > 1",
            "|2024-01-15| + |P1D|",
            "\"n=$n, $(n + 1), cost \\$5\"",
            "`t=${n} $(n)`",
            "lina::core::Strings::camelize(\"a b\")",
            "{ \"k$(n)\": 1 }",
        ] {
            assert!(formatted.contains(expected), "{expected}\n{formatted}");
        }
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn round_trips_named_imports_and_annotation_declarations() {
        let source = r#"import {camelize,capitalize as cap} from "lina::core::Strings"
@AnnotationTarget(targets = ["Parameter"])
annotation Info(text: String, level: Number = 1)
annotation Marker
var f = (@Info(text = "a") a: Number, @Experimental b = 1) -> a + b
---
f(1)
"#;
        let formatted = format_source(source).unwrap();
        for expected in [
            "import { camelize, capitalize as cap } from \"lina::core::Strings\"\n",
            "@AnnotationTarget(targets = [\"Parameter\"])\nannotation Info(text: String, level: Number = 1)\n",
            "annotation Marker()\n",
            "var f = (@Info(text = \"a\") a: Number, @Experimental b = 1) -> a + b\n",
        ] {
            assert!(formatted.contains(expected), "{expected}\n{formatted}");
        }
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn keeps_parentheses_around_a_loose_transform_function() {
        // Found by the formatter fuzzer.
        let source = "xs takeWhile ((item) t -e > mi.active)\n";
        let formatted = format_source(source).unwrap();
        assert!(
            formatted.contains("takeWhile (item t -e > mi.active)"),
            "{formatted}"
        );
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn keeps_nested_negations_apart() {
        // Found by the formatter fuzzer: `--` is an operator.
        let formatted = format_source("-\r-u").unwrap();
        assert_eq!(formatted.trim_end(), "- -u");
        assert!(lina_parser::parse(&formatted).diagnostics.is_empty());
    }

    #[test]
    fn formats_modules_deterministically() {
        let source = r#"%lina 0.1
input payload:{id:Number, alias?:String|Null, items:Array<{id:Number,name:String,active:Boolean}>}
var label=(value:String):String-> `${value}:${payload.id}`
---
if(payload.alias default "guest"=="vip"){customer:label("customer")}else payload
filter((item)->item.active)
map((item)->{id:item.id,name:item.name})"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(
            formatted,
            r#"%lina 0.1
input payload: {
  id: Number,
  alias?: String | Null,
  items: Array<{
    id: Number,
    name: String,
    active: Boolean
  }>
}
var label = (value: String): String -> `${value}:${payload.id}`
---
if (payload.alias ?? "guest" == "vip")
  { customer: label("customer") }
else
  payload
    filter ((item) -> item.active)
    map ((item) -> { id: item.id, name: item.name })
"#
        );
    }

    #[test]
    fn formatter_is_idempotent() {
        let source = r#"%lina 0.1
export schema CustomerXml = {
customer:{"@id":Number,name:String,tag:Array<String>}
} format application/xml
---
match(payload){ {customer:{name}, tags:[first, second]}->{customer:name, firstTag:first, secondTag:second}, _->{customer:"unknown", firstTag:null, secondTag:null}}"#;

        let first = format_source(source).unwrap();
        let second = format_source(&first).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn formats_else_if_chains_flat() {
        let source = "if (payload.a) 1 else if (payload.b) 2 else if (payload.c) 3 else 4";
        let formatted = format_source(source).unwrap();
        assert_eq!(
            formatted,
            "if (payload.a)\n  1\nelse if (payload.b)\n  2\nelse if (payload.c)\n  3\nelse\n  4\n"
        );
        assert_eq!(format_source(&formatted).unwrap(), formatted);

        let mut chain = String::new();
        for index in 0..1_000 {
            chain.push_str(&format!("if (payload == {index}) {index} else "));
        }
        chain.push_str("null");
        let formatted = format_source(&chain).unwrap();
        assert_eq!(formatted.lines().count(), 2 * 1_000 + 2);
        assert!(formatted.lines().all(|line| line.len() < 40));
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn keeps_comments_between_else_and_if() {
        let source =
            "if (payload.a)\n  1\nelse\n  // second case\n  if (payload.b)\n    2\n  else\n    3\n";
        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source);
    }

    #[test]
    fn formats_escaped_object_keys_without_changing_them() {
        let source = "---\n{ \"x\\\"y\": 1, 'a\\\\b': 2 }\n";
        let first = format_source(source).unwrap();
        assert_eq!(first, "{ \"x\\\"y\": 1, \"a\\\\b\": 2 }\n");
        assert_eq!(format_source(&first).unwrap(), first);
        assert_eq!(
            parse_and_eval(&first, None).unwrap(),
            parse_and_eval(source, None).unwrap()
        );
    }

    #[test]
    fn quotes_update_paths_and_literal_star_selectors() {
        let source = r#"[{ "a-b": { "*": 1 } } with { "a-b"."x.y": 2 }, payload."*"]"#;
        let formatted = format_source(source).unwrap();
        assert!(
            formatted.contains(r#""a-b"."x.y": 2"#),
            "update path lost its quotes: {formatted}"
        );
        assert!(
            formatted.contains(r#"payload."*""#),
            "literal `*` selector lost its quotes: {formatted}"
        );
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn formats_selector_variants() {
        let source = r#"payload.*id ++ payload..code ++ payload.meta.* ++ payload..*"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_filter_selectors() {
        let source = r#"payload.items[? ((item) -> item.active)] ++ payload.meta[? ((value, key) -> key != "secret")]"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(
            formatted,
            "payload.items[? (item) -> item.active] ++ payload.meta[? (value, key) -> key != \"secret\"]\n"
        );
    }

    #[test]
    fn formats_key_value_selectors() {
        let source = r#"payload.&"customer-name" ++ payload..&code"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_attribute_selectors() {
        let source =
            r#"payload.customer.@id ++ payload.customer?.@"data-id" ++ payload.customer.@"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_metadata_selectors_and_assignment() {
        let source = r#"{
  all: v.^,
  one: v.^class,
  quoted: v.^"content-type",
  tagged: [1] ++ [2] <~ { a: 1 } <~ { b: 2 },
  grouped: x <~ ({ a: 1 } <~ { b: 2 }),
  nested: (x <~ { a: 1 }).^a
}
"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source);
        assert_eq!(
            format_source("v.^ map (m) -> m").unwrap(),
            "v.^\n  map ((m) -> m)\n"
        );
    }

    #[test]
    fn formats_namespace_selectors() {
        let source = r#"payload.root.h#table.@h#id ++ payload..f#table ++ payload.root.*h#table"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_dynamic_conditional_and_namespaced_fields() {
        let source = "ns h http://example.com/html // the HTML namespace\n---\n{\n  (k): 1,\n  `k${i}`: 2,\n  (a: 3) if c,\n  h#t: 4,\n}\n";
        let formatted = format_source(source).unwrap();
        assert_eq!(
            formatted,
            "ns h http://example.com/html // the HTML namespace\n---\n{\n  (k): 1,\n  `k${i}`: 2,\n  (a: 3) if c,\n  h#t: 4\n}\n"
        );
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn keeps_a_bare_field_value_in_parentheses() {
        // Found by the formatter fuzzer: the inner `map` moved out of the
        // field's value.
        let source = "xs map d: (ys map f($))\n";
        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("map d: (ys"), "{formatted}");
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn ends_a_bare_selector_before_an_infix_call() {
        // Found by the formatter fuzzer: on one line, `s.@ f` selects the
        // attribute `f`.
        let source = "s.@\n  f x\n";
        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, "(s.@) f x\n");
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        let source = "s.*\n  f x\n";
        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, "(s.*) f x\n");
        assert_eq!(format_source(&formatted).unwrap(), formatted);
    }

    #[test]
    fn keeps_parentheses_around_an_operand_that_extends_right() {
        // Without them, a lambda, an `if` or a `match` on the left of a
        // transform, `with { … }` or `update { … }` takes the operator
        // into its body.
        for source in [
            "((x) -> x + 1) groupBy $\n",
            "((x) -> x) map $\n",
            "(<T>(x: T): T -> x) map $\n",
            "((x) -> x) with { a: 1 }\n",
            "((x) -> x) update { .a -> 1 }\n",
            "(if (c) xs else ys) map $ + 1\n",
            "(match (x) { _ -> xs }) filter $ > 1\n",
        ] {
            let formatted = format_source(source).unwrap();
            assert_eq!(
                lowered_without_spans(&formatted),
                lowered_without_spans(source),
                "{source} became {formatted}"
            );
            assert_eq!(format_source(&formatted).unwrap(), formatted);
        }
    }

    #[test]
    fn formats_comments_around_else_in_one_pass() {
        // A line break before `else` made the comment after `else`, on its
        // line, a comment of its own line in the second pass.
        let source = "if /* a */ (c) /* b */ 1 /* d */ else /* e */ 2\n";
        let formatted = format_source(source).unwrap();
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        assert!(formatted.contains("else /* e */"), "{formatted}");
    }

    #[test]
    fn keeps_parentheses_that_change_the_tree() {
        // `-x as T` is `-(x as T)`; `a ++ b + c` is `(a ++ b) + c`.
        for source in ["(-0) as String\n", "\"n\" ++ (1 + 2)\n", "a - (b - c)\n"] {
            assert_eq!(format_source(source).unwrap(), source);
        }
    }

    #[test]
    fn formats_do_blocks_is_similar_items_and_head_tail_patterns() {
        let source = "{ a: do { // local\nvar y = 2 // two\ntype T = Number\nns h http://h\n--- y as T }, b: do { 1 }, c: [1, (2) if x is Number, 3], d: \"1\" ~= 1, e: x is (t), f: match (x) { [h, ...t] -> h, {(k): v, ...r} -> k, g: (Number) -> String -> 1, _ -> 0 } }";
        let formatted = format_source(source).unwrap();
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        for expected in [
            "a: do { // local\n    var y = 2 // two\n    type T = Number\n    ns h http://h\n    ---\n    y as T\n  },",
            "b: do {\n    1\n  },",
            "c: [1, (2) if x is Number, 3],",
            "d: \"1\" ~= 1,",
            "e: x is (t),",
            "[h, ...t] -> h,",
            "{ (k): v, ...r } -> k,",
            "g: (Number) -> String -> 1,",
        ] {
            assert!(formatted.contains(expected), "{expected}\n{formatted}");
        }
    }

    #[test]
    fn formats_the_full_type_grammar() {
        let source = r##"type Box<T,N<:Number>={value:T}
type Pair={a:Number}&{b:String}|Null
type Grouped=({a:Number}|Null)&{b:String}
type Fns=((Number)->String)|Null
type Strict={|a:Number|}
type Both={-|a:Number|-}
type Empty={||}
type Fields={_:Number,a*:String,h#b?:Number,c@(id:String):String,(String):Boolean,"_":Null}
type Fn=(Number,label?:String)->Boolean
type Small=-1|"x"
type Euro=Number{format:"#.00"}
type Inner=Box<String>.value
type City=User.address.city
var id=<T>(x:T):T->x
---
[1 is Array,x is -1,2 as (Number{format:"0"}),3 as Number{format:"0"}]"##;
        let formatted = format_source(source).unwrap();
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        for expected in [
            "type Box<T, N <: Number> = { value: T }",
            "type Pair = { a: Number } & { b: String } | Null",
            "type Grouped = ({ a: Number } | Null) & { b: String }",
            "type Fns = ((Number) -> String) | Null",
            "type Strict = {| a: Number |}",
            "type Both = {-| a: Number |-}",
            "type Empty = {||}",
            "  _: Number,\n  a*: String,\n  h#b?: Number,\n  c @(id: String): String,\n  (String): Boolean,\n  \"_\": Null\n}",
            "type Fn = (Number, label?: String) -> Boolean",
            "type Small = -1 | \"x\"",
            "type Euro = Number { format: \"#.00\" }",
            "type Inner = Box<String>.value",
            "type City = User.address.city",
            "var id = <T>(x: T): T -> x",
            "  1 is Array,\n  x is -1,\n  2 as (Number { format: \"0\" }),\n  3 as Number { format: \"0\" }\n]",
        ] {
            assert!(formatted.contains(expected), "{expected}\n{formatted}");
        }
    }

    #[test]
    fn infix_is_preserves_a_selector_that_looks_like_a_type() {
        for input in ["1 is m\n.Field", "1 is m.\nField", r#"1 is m."Field""#] {
            let formatted = format_source(input).unwrap();
            assert_eq!(formatted, "1 is m\n  .Field\n");
            assert_eq!(format_source(&formatted).unwrap(), formatted);
        }
        assert_eq!(format_source("1 is m.Field").unwrap(), "1 is m.Field\n");
    }

    #[test]
    fn formats_infix_calls() {
        let source = "{ a: xs joinBy \",\" splitBy \",\", b: (xs map ((x) -> x)) joinBy \"\" }";
        let formatted = format_source(source).unwrap();
        assert_eq!(format_source(&formatted).unwrap(), formatted);
        assert!(
            formatted.contains("xs joinBy \",\" splitBy \",\""),
            "{formatted}"
        );
        let reduce = "xs reduce ((item, acc) -> acc + item)\n";
        assert_eq!(format_source(reduce).unwrap(), reduce);
    }

    #[test]
    fn formats_default_namespace_selectors() {
        let source = r##"payload.#root.#table.@id ++ payload..#table ++ payload.*#table ++ payload.#root.#table["#text"]"##;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_dynamic_selectors() {
        let source =
            r#"payload[(name)] ++ payload[*(name)] ++ payload[@(name)] ++ payload[&(name)]"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_selector_modifiers() {
        let source = r#"payload.name? ++ payload.lastName! ++ payload.note.@lang?"#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn formats_quoted_selector_properties() {
        let source =
            r#"payload."customer-name" ++ payload.orders.*"line-id" ++ payload.."error-code""#;

        let formatted = format_source(source).unwrap();
        assert_eq!(formatted, source.to_owned() + "\n");
    }

    #[test]
    fn preserves_comments_from_source() {
        let source = r#"%lina 0.1
// leading payload contract
input payload: {
  // primary identifier
  id: Number,
  name: String
}
---
{
  // keep identity
  customerId: payload.id,
  // preserve naming note
  customerName: payload.name
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("// leading payload contract"));
        assert!(formatted.contains("// primary identifier"));
        assert!(formatted.contains("// keep identity"));
        assert!(formatted.contains("// preserve naming note"));
    }

    #[test]
    fn preserves_trailing_comments_on_object_fields() {
        let source = r#"{
  id: payload.id, // keep identifier
  name: payload.name, // keep display name
  active: true
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("id: payload.id, // keep identifier"));
        assert!(formatted.contains("name: payload.name, // keep display name"));
    }

    #[test]
    fn preserves_trailing_comments_on_multiline_object_literals() {
        let source = r#"{
  id: payload.id, // keep identifier
  meta: {
    region: payload.region
  }, // keep nested object
  active: true
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("id: payload.id, // keep identifier"));
        assert!(formatted.contains("}, // keep nested object"));
    }

    #[test]
    fn preserves_trailing_comments_on_top_level_lines() {
        let source = r#"%lina 0.1
input payload: { id: Number } // typed payload
var label = "vip" // default segment
---
payload.id // emit id
"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("input payload: { id: Number } // typed payload"));
        assert!(formatted.contains("var label = \"vip\" // default segment"));
        assert!(formatted.contains("payload.id // emit id"));
    }

    #[test]
    fn preserves_trailing_comments_on_multiline_array_items() {
        let source = r#"[
  payload.id, // keep identifier
  payload.name, // keep display name
  true
]"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("payload.id, // keep identifier"));
        assert!(formatted.contains("payload.name, // keep display name"));
    }

    #[test]
    fn preserves_trailing_comments_on_multiline_object_type_fields() {
        let source = r#"%lina 0.1
type Customer = {
  id: Number, // primary id
  alias?: String | Null, // optional alias
  active: Boolean
}
---
null"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("id: Number, // primary id"));
        assert!(formatted.contains("alias?: String | Null, // optional alias"));
    }

    #[test]
    fn preserves_comments_in_multiline_match_patterns() {
        let source = r#"match (payload) {
  {
    id, // keep id binding
    meta: [
      region, // keep region binding
      tier
    ]
  } -> payload,
  _ -> null
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("id, // keep id binding"));
        assert!(formatted.contains("region, // keep region binding"));
    }

    #[test]
    fn preserves_trailing_comments_on_update_fields() {
        let source = r#"payload with {
  meta.region: "eu", // keep region update
  meta.tier: "gold" // keep tier update
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("meta.region: \"eu\", // keep region update"));
        assert!(formatted.contains("meta.tier: \"gold\" // keep tier update"));
    }

    #[test]
    fn preserves_leading_comments_on_update_fields() {
        let source = r#"payload with {
  // keep region update
  meta.region: "eu",
  // keep tier update
  meta.tier: "gold"
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("// keep region update"));
        assert!(formatted.contains("// keep tier update"));
    }

    #[test]
    fn preserves_trailing_comments_on_match_arms() {
        let source = r#"match (payload) {
  { id } -> payload.id, // keep id arm
  _ -> null // keep fallback arm
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("{ id } -> payload.id, // keep id arm"));
        assert!(formatted.contains("_ -> null // keep fallback arm"));
    }

    #[test]
    fn preserves_leading_comments_on_match_arms() {
        let source = r#"match (payload) {
  // keep id arm
  { id } -> payload.id,
  // keep fallback arm
  _ -> null
}"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("// keep id arm"));
        assert!(formatted.contains("// keep fallback arm"));
    }

    #[test]
    fn preserves_trailing_comments_on_transform_steps() {
        let source = r#"payload
  filter ((item) -> item.active) // keep active filter
  map ((item) -> item.name) // keep name projection
"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("filter ((item) -> item.active) // keep active filter"));
        assert!(formatted.contains("map ((item) -> item.name) // keep name projection"));
    }

    #[test]
    fn preserves_leading_comments_on_transform_steps() {
        let source = r#"payload
  // keep active filter
  filter ((item) -> item.active)
  // keep name projection
  map ((item) -> item.name)
"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("// keep active filter"));
        assert!(formatted.contains("// keep name projection"));
    }

    #[test]
    fn preserves_trailing_comments_on_if_else_branches() {
        let source = r#"if (payload.active)
  payload.id // keep active branch
else
  null // keep fallback branch
"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("payload.id // keep active branch"));
        assert!(formatted.contains("null // keep fallback branch"));
    }

    #[test]
    fn preserves_leading_comments_on_if_else_branches() {
        let source = r#"if (payload.active)
  // keep active branch
  payload.id
else
  // keep fallback branch
  null
"#;

        let formatted = format_source(source).unwrap();
        assert!(formatted.contains("// keep active branch"));
        assert!(formatted.contains("// keep fallback branch"));
    }

    /// The syntax tree without its spans, to compare what two sources mean.
    fn shape(source: &str) -> String {
        let parsed = parse(source);
        assert!(
            parsed.diagnostics.is_empty(),
            "{source}: {:?}",
            parsed.diagnostics
        );
        let text = format!("{:?}", parsed.module);
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("Span {") {
            out.push_str(&rest[..at]);
            let close = rest[at..].find('}').map_or(rest.len(), |end| at + end + 1);
            rest = &rest[close..];
        }
        out.push_str(rest);
        out
    }

    /// Every comment survives formatting, in every position, the result
    /// means the same, parses, and formats to itself.
    #[test]
    fn keeps_every_comment_in_every_position() {
        let sources = [
            "{\n  a: 1 // second\n}",
            "[\n  1,\n  2 // two\n]",
            "type T = {\n  a: Number // c\n}\n---\n1",
            "var x /* c */ = 1\n---\nx",
            "var x = /* c */ 1\n---\nx",
            "((a /* c */, b) -> a)(1, 2)",
            "input payload /* c */ : Number\n---\npayload",
            "type T = /* c */ Number\n---\n1",
            "{ a /* c */ : 1 }",
            "import * /* c */ from lina::core::Strings\n---\n1",
            "[1, 2, 3] map (n) -> n * 10 filter (m) -> m > 10 // c",
            "[1, /* x */ 2 // y\n, 3] map /* z */ $ + 1",
            "[1, 2 // y\n, 3]",
            "// head\n%lina 0.1\n// before output\noutput application/json // out\n---\n// body\n1 // end\n// tail",
            "match (1) {\n  1 -> \"a\", // one\n  // other\n  _ -> \"b\" /* b */\n}",
            "do {\n  var a = 1 // a\n  // b\n  ---\n  a // body\n}",
            "if (true) // cond\n  1 // then\nelse /* e */\n  2 // else",
            "{ a: 1 } update {\n  .a -> 2 // two\n}",
            "{ a: 1 } with { a: 2 /* two */ }",
            "var f = (a, b) -> a + b\n---\nf(1, /* c */ 2) // call",
            "sizeOf([1]) /* a */ + /* b */ 2 // c",
            "\"s\" ++ /* c */ \"t\"",
            "[1, 2] map (x) -> /* c */ x + 1",
            "var f = (x /* c */ = 1) -> x\n---\nf()",
            "type T = {\n  // lead\n  a: Number, // a\n  b: String /* b */\n}\n---\n1",
            "match ([1, 2]) {\n  [a, // first\n  b] -> a\n}",
            "{\n  a: 1,\n  // last comment\n}",
            "[\n  1\n  // after last\n]",
            "{ a: [1, // x\n  2] }",
            "[1, 2, 3, 4] // all\n  filter $ > 1 // big\n  map $ * 2 // doubled",
            "var a = 1 // one\n// between\nvar b = 2 /* two */\n---\na + b",
            "import * from lina::core::Strings // strings\n---\nupper(\"a\") // shout",
            "/* first */ 1",
            "1 /* last */",
            "// only a comment\n1",
            "{\n  a: 1, /* one */ // and more\n  b: 2\n}",
            "[1, 2] map ((x) -> x) // ok\n// trailing line",
            "{ (\"k\"): 1 /* dynamic */ }",
            "[ // open\n  1\n]",
            "{ // open\n  a: 1\n}",
            "// head\n%lina 0.1 // level\n// before output\noutput application/json // out\n// before sep\n---\n// body\n1 // end\n// tail",
            "do {\n  var a = 1 // a\n  // b\n  ---\n  a // body\n}",
        ];
        for source in sources {
            let formatted = format_source(source)
                .unwrap_or_else(|error| panic!("{source:?} does not format: {error}"));
            let comments = lex(source)
                .tokens
                .into_iter()
                .filter(|token| token.kind == TokenKind::Comment)
                .map(|token| token.text.trim_end().to_owned())
                .collect::<Vec<_>>();
            for comment in &comments {
                assert!(
                    formatted.contains(comment.as_str()),
                    "{source:?} lost {comment:?}:\n{formatted}"
                );
            }
            assert_eq!(
                lex(&formatted)
                    .tokens
                    .iter()
                    .filter(|token| token.kind == TokenKind::Comment)
                    .count(),
                comments.len(),
                "{source:?}:\n{formatted}"
            );
            assert_eq!(shape(source), shape(&formatted), "{source:?}:\n{formatted}");
            assert_eq!(
                format_source(&formatted).unwrap(),
                formatted,
                "{source:?} is not stable"
            );
        }
    }

    proptest! {
        #[test]
        fn formatting_valid_modules_is_idempotent_and_preserves_output(source in arb_valid_module()) {
            let first = format_source(&source).unwrap();
            let second = format_source(&first).unwrap();
            prop_assert_eq!(&first, &second);

            let reparsed = parse(&first);
            prop_assert!(
                reparsed.diagnostics.is_empty(),
                "formatted source did not reparse cleanly: {}\n{:?}",
                first,
                reparsed.diagnostics
            );

            let before = parse_and_eval(&source, Some(test_payload()));
            prop_assert!(before.is_ok(), "{source}\n{before:?}");
            let after = parse_and_eval(&first, Some(test_payload()));
            prop_assert_eq!(before.ok(), after.ok(), "{}\nformatted as\n{}", source, first);
        }
    }
}
