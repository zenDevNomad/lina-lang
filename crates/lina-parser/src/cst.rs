//! Lossless concrete syntax trees for editor tooling.

use std::borrow::Cow;

use lina_ast::{
    DoBlock, Expr, ExprKind, ImportDecl, InputDecl, Lambda, MatchArm, Module, ObjectField,
    ObjectPatternField, ObjectTypeField, ObjectTypeKey, Param, Pattern, PatternKind, SchemaDecl,
    TypeAliasDecl, TypeExpr, TypeExprKind, UpdateField, UpdateStep, VarDecl,
};
use lina_diagnostics::Span;
use lina_lexer::lex;
use lina_syntax::{LinaLanguage, SyntaxKind, SyntaxNode, Token, TokenKind};
use rowan::{GreenNodeBuilder, Language};

use crate::{Parser, with_stack};

/// Build the syntax tree with comments, whitespace and original token boundaries.
pub fn parse_cst(input: &str) -> SyntaxNode {
    with_stack(|| {
        let lexed = lex(input);
        // Keep the lexer's tokens for the lossless tree. Parsing only needs
        // a private copy when it splits a `>=` after a type parameter.
        let mut parser = Parser::new(Cow::Borrowed(&lexed.tokens), &lexed.diagnostics);
        let module = parser.parse_module();
        build_lossless_cst(&module, &lexed.tokens)
    })
}

fn build_lossless_cst(module: &Module, tokens: &[Token]) -> SyntaxNode {
    let mut builder = LosslessCstBuilder::new(tokens);
    let source_end = tokens
        .iter()
        .rev()
        .find(|token| token.kind != TokenKind::Eof)
        .map(|token| token.span.end)
        .unwrap_or(0);
    builder.start(SyntaxKind::Root);
    builder.within(
        SyntaxKind::SourceFile,
        Span::new(0, source_end),
        |builder| {
            builder.emit_module(module);
        },
    );
    builder.emit_remaining();
    builder.finish_node();
    SyntaxNode::new_root(builder.finish())
}

struct LosslessCstBuilder<'a> {
    builder: GreenNodeBuilder<'static>,
    tokens: &'a [Token],
    cursor: usize,
}

impl<'a> LosslessCstBuilder<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self {
            builder: GreenNodeBuilder::new(),
            tokens,
            cursor: 0,
        }
    }

    fn finish(self) -> rowan::GreenNode {
        self.builder.finish()
    }

    fn start(&mut self, kind: SyntaxKind) {
        self.builder.start_node(LinaLanguage::kind_to_raw(kind));
    }

    fn finish_node(&mut self) {
        self.builder.finish_node();
    }

    fn emit_raw_token(&mut self, token: &Token) {
        self.builder
            .token(LinaLanguage::kind_to_raw(token.kind.into()), &token.text);
    }

    fn emit_until(&mut self, end: usize) {
        while let Some(token) = self.tokens.get(self.cursor) {
            if token.kind == TokenKind::Eof || token.span.end > end {
                break;
            }
            self.emit_raw_token(token);
            self.cursor += 1;
        }
    }

    fn emit_remaining(&mut self) {
        while let Some(token) = self.tokens.get(self.cursor) {
            self.emit_raw_token(token);
            self.cursor += 1;
        }
    }

    fn within(&mut self, kind: SyntaxKind, span: Span, f: impl FnOnce(&mut Self)) {
        self.start(kind);
        f(self);
        self.emit_until(span.end);
        self.finish_node();
    }

    fn emit_module(&mut self, module: &Module) {
        enum TopLevel<'a> {
            Version(Span),
            Output(Span),
            Type(&'a TypeAliasDecl),
            Schema(&'a SchemaDecl),
            Input(&'a InputDecl),
            Import(&'a ImportDecl),
            Var(&'a VarDecl),
            Body(&'a Expr),
        }

        let mut items = Vec::new();
        if let Some(span) = module.version_span {
            items.push(TopLevel::Version(span));
        }
        if let Some(span) = module.output_span {
            items.push(TopLevel::Output(span));
        }
        items.extend(module.types.iter().map(TopLevel::Type));
        items.extend(module.schemas.iter().map(TopLevel::Schema));
        items.extend(module.inputs.iter().map(TopLevel::Input));
        items.extend(module.imports.iter().map(TopLevel::Import));
        items.extend(module.vars.iter().map(TopLevel::Var));
        items.extend(module.body.as_ref().map(TopLevel::Body));
        items.sort_by_key(|item| match item {
            TopLevel::Version(span) | TopLevel::Output(span) => span.start,
            TopLevel::Type(decl) => decl.span.start,
            TopLevel::Schema(decl) => decl.span.start,
            TopLevel::Input(decl) => decl.span.start,
            TopLevel::Import(decl) => decl.span.start,
            TopLevel::Var(decl) => decl.span.start,
            TopLevel::Body(expr) => expr.span.start,
        });

        for item in items {
            let span = match &item {
                TopLevel::Version(span) | TopLevel::Output(span) => *span,
                TopLevel::Type(decl) => decl.span,
                TopLevel::Schema(decl) => decl.span,
                TopLevel::Input(decl) => decl.span,
                TopLevel::Import(decl) => decl.span,
                TopLevel::Var(decl) => decl.span,
                TopLevel::Body(expr) => expr.span,
            };
            self.emit_until(span.start);
            match item {
                TopLevel::Version(span) => self.within(SyntaxKind::VersionDirective, span, |_| {}),
                TopLevel::Output(span) => self.within(SyntaxKind::OutputDirective, span, |_| {}),
                TopLevel::Type(decl) => self.emit_type_alias_decl(decl),
                TopLevel::Schema(decl) => self.emit_schema_decl(decl),
                TopLevel::Input(decl) => self.emit_input_decl(decl),
                TopLevel::Import(decl) => self.emit_import_decl(decl),
                TopLevel::Var(decl) => self.emit_var_decl(decl),
                TopLevel::Body(expr) => self.emit_expr(expr),
            }
        }
    }

    fn emit_type_alias_decl(&mut self, decl: &TypeAliasDecl) {
        self.within(SyntaxKind::TypeDeclaration, decl.span, |builder| {
            builder.emit_until(decl.target.span.start);
            builder.emit_type_expr(&decl.target);
        });
    }

    fn emit_schema_decl(&mut self, decl: &SchemaDecl) {
        self.within(SyntaxKind::SchemaDeclaration, decl.span, |builder| {
            if decl.source_path.is_none() {
                builder.emit_until(decl.target.span.start);
                builder.emit_type_expr(&decl.target);
            }
        });
    }

    fn emit_input_decl(&mut self, decl: &InputDecl) {
        self.within(SyntaxKind::InputDeclaration, decl.span, |builder| {
            builder.emit_until(decl.annotation.span.start);
            match &decl.annotation.kind {
                TypeExprKind::Named(name) if decl.schema_ref.is_some() && name.contains('.') => {
                    builder.within(SyntaxKind::QualifiedName, decl.annotation.span, |_| {});
                }
                _ => builder.emit_type_expr(&decl.annotation),
            }
        });
    }

    fn emit_import_decl(&mut self, decl: &ImportDecl) {
        self.within(SyntaxKind::ImportDeclaration, decl.span, |_| {});
    }

    fn emit_var_decl(&mut self, decl: &VarDecl) {
        self.within(SyntaxKind::VariableDeclaration, decl.span, |builder| {
            if let Some(annotation) = &decl.annotation {
                builder.emit_until(annotation.span.start);
                builder.emit_type_expr(annotation);
            }
            builder.emit_until(decl.value.span.start);
            builder.emit_expr(&decl.value);
        });
    }

    fn emit_type_expr(&mut self, ty: &TypeExpr) {
        let kind = match &ty.kind {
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
            | TypeExprKind::Named(_) => SyntaxKind::PrimitiveType,
            TypeExprKind::Applied { .. } => SyntaxKind::GenericType,
            TypeExprKind::Array(_) => SyntaxKind::ArrayType,
            TypeExprKind::Object { .. } => SyntaxKind::ObjectType,
            TypeExprKind::Function { .. } => SyntaxKind::FunctionType,
            TypeExprKind::Union(_) => SyntaxKind::UnionType,
            TypeExprKind::Intersection(_) => SyntaxKind::IntersectionType,
            TypeExprKind::Select { .. } => SyntaxKind::TypeSelector,
            TypeExprKind::Metadata { .. } => SyntaxKind::TypeMetadata,
        };
        self.within(kind, ty.span, |builder| match &ty.kind {
            TypeExprKind::Array(inner) => {
                builder.emit_until(inner.span.start);
                builder.emit_type_expr(inner);
            }
            TypeExprKind::Applied { name, args } => {
                if name.contains('.') {
                    let end = ty.span.start + name.len();
                    builder.within(
                        SyntaxKind::QualifiedName,
                        Span::new(ty.span.start, end),
                        |_| {},
                    );
                }
                for arg in args {
                    builder.emit_until(arg.span.start);
                    builder.emit_type_expr(arg);
                }
            }
            TypeExprKind::Object { fields, .. } => {
                for field in fields {
                    builder.emit_until(field.span.start);
                    builder.emit_object_type_field(field);
                }
            }
            TypeExprKind::Function { params, result } => {
                for param in params {
                    builder.emit_until(param.ty.span.start);
                    builder.emit_type_expr(&param.ty);
                }
                builder.emit_until(result.span.start);
                builder.emit_type_expr(result);
            }
            TypeExprKind::Union(members) | TypeExprKind::Intersection(members) => {
                for member in members {
                    builder.emit_until(member.span.start);
                    builder.emit_type_expr(member);
                }
            }
            TypeExprKind::Select { target, .. } => {
                builder.emit_until(target.span.start);
                builder.emit_type_expr(target);
            }
            TypeExprKind::Metadata {
                ty: inner,
                metadata,
            } => {
                builder.emit_until(inner.span.start);
                builder.emit_type_expr(inner);
                builder.emit_until(metadata.span.start);
                builder.emit_expr(metadata);
            }
            TypeExprKind::Named(name) if name.contains('.') => {
                builder.within(SyntaxKind::QualifiedName, ty.span, |_| {});
            }
            _ => {}
        });
    }

    fn emit_object_type_field(&mut self, field: &ObjectTypeField) {
        self.within(SyntaxKind::ObjectTypeField, field.span, |builder| {
            if let ObjectTypeKey::Type(key) = &field.key {
                builder.emit_until(key.span.start);
                builder.emit_type_expr(key);
            }
            for attribute in &field.attributes {
                builder.emit_until(attribute.span.start);
                builder.emit_object_type_field(attribute);
            }
            builder.emit_until(field.ty.span.start);
            builder.emit_type_expr(&field.ty);
        });
    }

    fn emit_expr(&mut self, expr: &Expr) {
        if let ExprKind::Lambda(lambda) = &expr.kind {
            self.emit_lambda(lambda);
            return;
        }
        let kind = match &expr.kind {
            ExprKind::Error => SyntaxKind::Error,
            ExprKind::Null => SyntaxKind::NullExpr,
            ExprKind::Bool(_) => SyntaxKind::BoolExpr,
            ExprKind::Number(_) => SyntaxKind::NumberExpr,
            ExprKind::String(_) => SyntaxKind::StringExpr,
            ExprKind::Identifier(_) => SyntaxKind::IdentifierExpr,
            ExprKind::Lambda(_) => SyntaxKind::LambdaExpr,
            ExprKind::Array(_) => SyntaxKind::ArrayExpr,
            ExprKind::Object(_) => SyntaxKind::ObjectExpr,
            ExprKind::Unary { .. } => SyntaxKind::UnaryExpr,
            ExprKind::Binary { .. } => SyntaxKind::BinaryExpr,
            ExprKind::Member { .. } => SyntaxKind::MemberExpr,
            ExprKind::ImmediateSelect { .. } => SyntaxKind::ImmediateSelectExpr,
            ExprKind::ImmediateKeyValueSelect { .. } => SyntaxKind::ImmediateKeyValueSelectExpr,
            ExprKind::DescendantSelect { .. } => SyntaxKind::DescendantSelectExpr,
            ExprKind::Attributes { .. } => SyntaxKind::AttributesExpr,
            ExprKind::MetadataSelect { .. } => SyntaxKind::MetadataSelectExpr,
            ExprKind::Metadata { .. } => SyntaxKind::MetadataExpr,
            ExprKind::Index { .. } => SyntaxKind::IndexExpr,
            ExprKind::DynamicSelect { .. } => SyntaxKind::DynamicSelectExpr,
            ExprKind::DynamicMultiSelect { .. } => SyntaxKind::DynamicMultiSelectExpr,
            ExprKind::DynamicAttributeSelect { .. } => SyntaxKind::DynamicAttributeSelectExpr,
            ExprKind::DynamicKeyValueSelect { .. } => SyntaxKind::DynamicKeyValueSelectExpr,
            ExprKind::Present { .. } => SyntaxKind::PresentExpr,
            ExprKind::AssertPresent { .. } => SyntaxKind::AssertPresentExpr,
            ExprKind::FilterSelect { .. } => SyntaxKind::FilterSelectExpr,
            ExprKind::RangeIndex { .. } => SyntaxKind::RangeIndexExpr,
            ExprKind::Call { .. } | ExprKind::InfixCall { .. } => SyntaxKind::CallExpr,
            ExprKind::Transform { .. } => SyntaxKind::TransformExpr,
            ExprKind::Update { .. } | ExprKind::UpdateCases { .. } => SyntaxKind::UpdateExpr,
            ExprKind::As { .. } => SyntaxKind::AsExpr,
            ExprKind::Match { .. } => SyntaxKind::MatchExpr,
            ExprKind::IfElse { .. } => SyntaxKind::IfExpr,
            ExprKind::Do(_) => SyntaxKind::DoExpr,
            ExprKind::Is { .. } => SyntaxKind::IsExpr,
            ExprKind::ConditionalItem { .. } => SyntaxKind::ConditionalItem,
            ExprKind::Group(_) => SyntaxKind::GroupExpr,
            ExprKind::Regex(_) => SyntaxKind::RegexExpr,
            ExprKind::Temporal(_) => SyntaxKind::TemporalExpr,
            ExprKind::BareField(_) => SyntaxKind::BareFieldExpr,
        };
        self.within(kind, expr.span, |builder| match &expr.kind {
            ExprKind::Group(inner) => {
                builder.emit_until(inner.span.start);
                builder.emit_expr(inner);
            }
            ExprKind::Array(items) => {
                for item in items {
                    builder.emit_until(item.span.start);
                    builder.emit_expr(item);
                }
            }
            ExprKind::Object(fields) => {
                for field in fields {
                    builder.emit_until(field.span.start);
                    builder.emit_object_field(field);
                }
            }
            ExprKind::Unary { expr, .. } => {
                builder.emit_until(expr.span.start);
                builder.emit_expr(expr);
            }
            ExprKind::Binary { left, right, .. } => {
                builder.emit_until(left.span.start);
                builder.emit_expr(left);
                builder.emit_until(right.span.start);
                builder.emit_expr(right);
            }
            ExprKind::Member { object, .. }
            | ExprKind::ImmediateSelect { object, .. }
            | ExprKind::ImmediateKeyValueSelect { object, .. }
            | ExprKind::DescendantSelect { object, .. }
            | ExprKind::Attributes { object, .. }
            | ExprKind::MetadataSelect { object, .. } => {
                builder.emit_until(object.span.start);
                builder.emit_expr(object);
            }
            ExprKind::Metadata { value, metadata } => {
                builder.emit_until(value.span.start);
                builder.emit_expr(value);
                builder.emit_until(metadata.span.start);
                builder.emit_expr(metadata);
            }
            ExprKind::Index { object: _, index }
            | ExprKind::DynamicSelect {
                object: _,
                selector: index,
            }
            | ExprKind::DynamicMultiSelect {
                object: _,
                selector: index,
            }
            | ExprKind::DynamicAttributeSelect {
                object: _,
                selector: index,
            }
            | ExprKind::DynamicKeyValueSelect {
                object: _,
                selector: index,
            }
            | ExprKind::Present { object: index }
            | ExprKind::AssertPresent { object: index } => {
                builder.emit_until(index.span.start);
                builder.emit_expr(index);
            }
            ExprKind::FilterSelect { object, predicate } => {
                builder.emit_until(object.span.start);
                builder.emit_expr(object);
                builder.emit_until(predicate.span.start);
                builder.emit_expr(predicate);
            }
            ExprKind::RangeIndex { object, start, end } => {
                builder.emit_until(object.span.start);
                builder.emit_expr(object);
                builder.emit_until(start.span.start);
                builder.emit_expr(start);
                builder.emit_until(end.span.start);
                builder.emit_expr(end);
            }
            ExprKind::Call { callee, args } => {
                builder.emit_until(callee.span.start);
                builder.emit_expr(callee);
                for arg in args {
                    builder.emit_until(arg.span.start);
                    builder.emit_expr(arg);
                }
            }
            ExprKind::InfixCall { left, right, .. } => {
                builder.emit_until(left.span.start);
                builder.emit_expr(left);
                builder.emit_until(right.span.start);
                builder.emit_expr(right);
            }
            ExprKind::Transform {
                input, function, ..
            } => {
                builder.emit_until(input.span.start);
                builder.emit_expr(input);
                builder.emit_until(function.span.start);
                builder.emit_expr(function);
            }
            ExprKind::Update { object, fields } => {
                builder.emit_until(object.span.start);
                builder.emit_expr(object);
                for field in fields {
                    builder.emit_until(field.span.start);
                    builder.emit_update_field(field);
                }
            }
            ExprKind::UpdateCases { object, cases } => {
                builder.emit_until(object.span.start);
                builder.emit_expr(object);
                for case in cases {
                    for step in &case.path {
                        if let UpdateStep::Index(expr) | UpdateStep::Filter(expr) = step {
                            builder.emit_until(expr.span.start);
                            builder.emit_expr(expr);
                        }
                    }
                    if let Some(condition) = &case.condition {
                        builder.emit_until(condition.span.start);
                        builder.emit_expr(condition);
                    }
                    builder.emit_until(case.value.span.start);
                    builder.emit_expr(&case.value);
                }
            }
            ExprKind::As { expr, ty, options } => {
                builder.emit_until(expr.span.start);
                builder.emit_expr(expr);
                builder.emit_until(ty.span.start);
                builder.emit_type_expr(ty);
                if let Some(options) = options {
                    builder.emit_until(options.span.start);
                    builder.emit_expr(options);
                }
            }
            ExprKind::Match { value, arms } => {
                builder.emit_until(value.span.start);
                builder.emit_expr(value);
                for arm in arms {
                    builder.emit_until(arm.span.start);
                    builder.emit_match_arm(arm);
                }
            }
            ExprKind::IfElse {
                condition,
                then_branch,
                else_branch,
            } => {
                builder.emit_until(condition.span.start);
                builder.emit_expr(condition);
                builder.emit_until(then_branch.span.start);
                builder.emit_expr(then_branch);
                builder.emit_until(else_branch.span.start);
                builder.emit_expr(else_branch);
            }
            ExprKind::Do(block) => builder.emit_do_block(block),
            ExprKind::Is { expr, ty } => {
                builder.emit_until(expr.span.start);
                builder.emit_expr(expr);
                builder.emit_until(ty.span.start);
                builder.emit_type_expr(ty);
            }
            ExprKind::ConditionalItem { value, condition } => {
                builder.emit_until(value.span.start);
                builder.emit_expr(value);
                builder.emit_until(condition.span.start);
                builder.emit_expr(condition);
            }
            ExprKind::BareField(field) => {
                builder.emit_until(field.span.start);
                builder.emit_object_field(field);
            }
            ExprKind::Error
            | ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::String(_)
            | ExprKind::Regex(_)
            | ExprKind::Temporal(_)
            | ExprKind::Identifier(_)
            | ExprKind::Lambda(_) => {}
        });
    }

    fn emit_do_block(&mut self, block: &DoBlock) {
        enum Local<'a> {
            Type(&'a TypeAliasDecl),
            Import(&'a ImportDecl),
            Var(&'a VarDecl),
        }
        let mut items: Vec<Local<'_>> = Vec::new();
        items.extend(block.types.iter().map(Local::Type));
        items.extend(block.imports.iter().map(Local::Import));
        items.extend(block.vars.iter().map(Local::Var));
        items.sort_by_key(|item| match item {
            Local::Type(decl) => decl.span.start,
            Local::Import(decl) => decl.span.start,
            Local::Var(decl) => decl.span.start,
        });
        for item in items {
            match item {
                Local::Type(decl) => {
                    self.emit_until(decl.span.start);
                    self.emit_type_alias_decl(decl);
                }
                Local::Import(decl) => {
                    self.emit_until(decl.span.start);
                    self.emit_import_decl(decl);
                }
                Local::Var(decl) => {
                    self.emit_until(decl.span.start);
                    self.emit_var_decl(decl);
                }
            }
        }
        self.emit_until(block.body.span.start);
        self.emit_expr(&block.body);
    }

    fn emit_object_field(&mut self, field: &ObjectField) {
        self.within(SyntaxKind::ObjectField, field.span, |builder| {
            if let Some(key) = &field.dynamic_key {
                builder.emit_until(key.span.start);
                builder.emit_expr(key);
            }
            for attribute in &field.attributes {
                builder.emit_until(attribute.span.start);
                builder.emit_object_field(attribute);
            }
            builder.emit_until(field.value.span.start);
            builder.emit_expr(&field.value);
            if let Some(condition) = &field.condition {
                builder.emit_until(condition.span.start);
                builder.emit_expr(condition);
            }
        });
    }

    fn emit_lambda(&mut self, lambda: &Lambda) {
        self.within(SyntaxKind::LambdaExpr, lambda.span, |builder| {
            for param in &lambda.params {
                builder.emit_until(param.span.start);
                builder.emit_param(param);
            }
            if let Some(annotation) = &lambda.return_annotation {
                builder.emit_until(annotation.span.start);
                builder.emit_type_expr(annotation);
            }
            builder.emit_until(lambda.body.span.start);
            builder.emit_expr(&lambda.body);
        });
    }

    fn emit_param(&mut self, param: &Param) {
        self.within(SyntaxKind::Parameter, param.span, |builder| {
            if let Some(annotation) = &param.annotation {
                builder.emit_until(annotation.span.start);
                builder.emit_type_expr(annotation);
            }
            if let Some(default) = &param.default {
                builder.emit_until(default.span.start);
                builder.emit_expr(default);
            }
        });
    }

    fn emit_update_field(&mut self, field: &UpdateField) {
        self.within(SyntaxKind::UpdateField, field.span, |builder| {
            builder.emit_until(field.value.span.start);
            builder.emit_expr(&field.value);
        });
    }

    fn emit_match_arm(&mut self, arm: &MatchArm) {
        self.within(SyntaxKind::MatchArm, arm.span, |builder| {
            builder.emit_until(arm.pattern.span.start);
            builder.emit_pattern(&arm.pattern);
            if let Some(regex) = &arm.regex {
                builder.emit_until(regex.span.start);
                builder.emit_expr(regex);
            }
            if let Some(guard) = &arm.guard {
                builder.emit_until(guard.span.start);
                builder.emit_expr(guard);
            }
            builder.emit_until(arm.body.span.start);
            builder.emit_expr(&arm.body);
        });
    }

    fn emit_pattern(&mut self, pattern: &Pattern) {
        let kind = match &pattern.kind {
            PatternKind::Wildcard => SyntaxKind::WildcardPattern,
            PatternKind::Binding(_) | PatternKind::Bound { .. } => SyntaxKind::BindingPattern,
            PatternKind::Type(_) => SyntaxKind::PrimitiveType,
            PatternKind::Null
            | PatternKind::Bool(_)
            | PatternKind::Number(_)
            | PatternKind::String(_) => SyntaxKind::LiteralPattern,
            PatternKind::Array(_) => SyntaxKind::ArrayPattern,
            PatternKind::Object(_) => SyntaxKind::ObjectPattern,
            PatternKind::ArrayHeadTail { .. } | PatternKind::ObjectHeadTail { .. } => {
                SyntaxKind::HeadTailPattern
            }
        };
        self.within(kind, pattern.span, |builder| match &pattern.kind {
            PatternKind::Array(items) => {
                for item in items {
                    builder.emit_until(item.span.start);
                    builder.emit_pattern(item);
                }
            }
            PatternKind::Object(fields) => {
                for field in fields {
                    builder.emit_until(field.span.start);
                    builder.emit_object_pattern_field(field);
                }
            }
            PatternKind::Type(ty) => {
                builder.emit_type_expr(ty);
            }
            PatternKind::Bound { pattern, .. } => {
                builder.emit_until(pattern.span.start);
                builder.emit_pattern(pattern);
            }
            _ => {}
        });
    }

    fn emit_object_pattern_field(&mut self, field: &ObjectPatternField) {
        self.within(SyntaxKind::ObjectPatternField, field.span, |builder| {
            builder.emit_until(field.pattern.span.start);
            builder.emit_pattern(&field.pattern);
        });
    }
}
