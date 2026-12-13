//! Names in scope in a Lina document: every declaration with the part of
//! the source where it is visible, and every plain name a script uses.
//!
//! Signature help for user functions, go-to-definition on local names,
//! completion of names in scope and inlay hints inside `do` blocks answer
//! from one [`Scopes`], built per request from the parsed module.

use lina_ast::{
    DoBlock, Expr, ExprKind, Lambda, MatchArm, Module, ObjectField, Pattern, PatternKind, VarDecl,
};
use lina_diagnostics::Span;
use tower_lsp::lsp_types::{CompletionItemKind, Documentation, MarkupContent, MarkupKind};

use crate::analysis::name_within;

/// What a declared name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BindingKind {
    /// A `var` of the header or of a `do` block.
    Var,
    /// A lambda parameter.
    Param,
    /// A name bound by a `match` pattern or an `update` case.
    PatternBinding,
}

#[derive(Clone, Debug)]
pub(crate) struct Binding {
    pub name: String,
    pub kind: BindingKind,
    pub name_span: Span,
    /// The whole declaration.
    pub decl_span: Span,
    /// Where the name is visible.
    pub scope: Span,
    /// Whether the binding is a `var` of the module's header.
    pub header: bool,
    /// A `var` bound to a lambda: the signature as written, such as
    /// `total(items: Array<Item>, rate = 1): Number`.
    pub signature: Option<String>,
    /// The value of a `var` without a declared type, whose type the
    /// checker infers.
    pub untyped_value: Option<Span>,
}

pub(crate) struct Scopes<'a> {
    source: &'a str,
    bindings: Vec<Binding>,
    /// Plain names the script uses: `x`, `total`, and the function of an
    /// infix call (`xs myJoin ","`).
    uses: Vec<(Span, String)>,
}

impl<'a> Scopes<'a> {
    pub(crate) fn new(source: &'a str, module: &Module) -> Scopes<'a> {
        let mut scopes = Scopes {
            source,
            bindings: Vec::new(),
            uses: Vec::new(),
        };
        let whole = Span::new(0, source.len());
        for var in &module.vars {
            scopes.var(var, whole, true);
        }
        if let Some(body) = &module.body {
            scopes.expr(body);
        }
        scopes
    }

    // Collection.

    fn bind(&mut self, name: &str, kind: BindingKind, decl_span: Span, scope: Span) -> usize {
        let found = name_within(
            self.source,
            lina_tree::Span::new(decl_span.start, decl_span.end),
            name,
        );
        self.bindings.push(Binding {
            name: name.to_owned(),
            kind,
            name_span: Span::new(found.start as usize, found.end as usize),
            decl_span,
            scope,
            header: false,
            signature: None,
            untyped_value: None,
        });
        self.bindings.len() - 1
    }

    fn var(&mut self, var: &VarDecl, scope: Span, header: bool) {
        let index = self.bind(&var.name, BindingKind::Var, var.span, scope);
        let signature = match &var.value.kind {
            ExprKind::Lambda(lambda) => Some(self.signature(&var.name, lambda)),
            _ => None,
        };
        let binding = &mut self.bindings[index];
        binding.header = header;
        binding.signature = signature;
        if var.annotation.is_none() {
            binding.untyped_value = Some(var.value.span);
        }
        for annotation in &var.annotations {
            for (_, arg) in &annotation.args {
                self.expr(arg);
            }
        }
        self.expr(&var.value);
    }

    /// `name(x: T, y = 1): R` from the lambda as written.
    fn signature(&self, name: &str, lambda: &Lambda) -> String {
        let text = |span: Span| {
            self.source
                .get(span.start..span.end)
                .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
                .unwrap_or_default()
        };
        let params: Vec<String> = lambda.params.iter().map(|param| text(param.span)).collect();
        let mut label = format!("{name}({})", params.join(", "));
        if let Some(ret) = &lambda.return_annotation {
            label.push_str(": ");
            label.push_str(&text(ret.span));
        }
        label
    }

    fn lambda(&mut self, lambda: &Lambda) {
        for param in &lambda.params {
            self.bind(&param.name, BindingKind::Param, param.span, lambda.span);
            for annotation in &param.annotations {
                for (_, arg) in &annotation.args {
                    self.expr(arg);
                }
            }
            if let Some(default) = &param.default {
                self.expr(default);
            }
        }
        self.expr(&lambda.body);
    }

    fn do_block(&mut self, block: &DoBlock, scope: Span) {
        for var in &block.vars {
            self.var(var, scope, false);
        }
        self.expr(&block.body);
    }

    fn arm(&mut self, arm: &MatchArm) {
        self.pattern(&arm.pattern, arm.span);
        if let Some(guard) = &arm.guard {
            self.expr(guard);
        }
        if let Some(regex) = &arm.regex {
            self.expr(regex);
        }
        self.expr(&arm.body);
    }

    fn pattern(&mut self, pattern: &Pattern, scope: Span) {
        let bind = |this: &mut Self, name: &str| {
            if !name.is_empty() && name != "_" {
                this.bind(name, BindingKind::PatternBinding, pattern.span, scope);
            }
        };
        match &pattern.kind {
            PatternKind::Binding(name) => bind(self, name),
            PatternKind::Bound { name, pattern } => {
                bind(self, name);
                self.pattern(pattern, scope);
            }
            PatternKind::ArrayHeadTail { head, tail } => {
                bind(self, head);
                bind(self, tail);
            }
            PatternKind::ObjectHeadTail { key, value, tail } => {
                bind(self, key);
                bind(self, value);
                bind(self, tail);
            }
            PatternKind::Array(items) => {
                for item in items {
                    self.pattern(item, scope);
                }
            }
            PatternKind::Object(fields) => {
                for field in fields {
                    self.pattern(&field.pattern, scope);
                }
            }
            PatternKind::Wildcard
            | PatternKind::Type(_)
            | PatternKind::Null
            | PatternKind::Bool(_)
            | PatternKind::Number(_)
            | PatternKind::String(_) => {}
        }
    }

    fn fields(&mut self, fields: &[ObjectField]) {
        for field in fields {
            self.field(field);
        }
    }

    fn field(&mut self, field: &ObjectField) {
        if let Some(key) = &field.dynamic_key {
            self.expr(key);
        }
        self.fields(&field.attributes);
        if let Some(condition) = &field.condition {
            self.expr(condition);
        }
        self.expr(&field.value);
    }

    fn expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Error
            | ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Regex(_)
            | ExprKind::Temporal(_)
            // Interpolations are kept as raw text until lowering.
            | ExprKind::String(_) => {}
            ExprKind::Identifier(name) => {
                if !name.contains("::") && !name.starts_with('$') {
                    self.uses.push((expr.span, name.clone()));
                }
            }
            ExprKind::Array(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::Object(fields) => self.fields(fields),
            ExprKind::BareField(field) => self.field(field),
            ExprKind::Unary { expr: inner, .. }
            | ExprKind::Group(inner)
            | ExprKind::Member { object: inner, .. }
            | ExprKind::ImmediateSelect { object: inner, .. }
            | ExprKind::ImmediateKeyValueSelect { object: inner, .. }
            | ExprKind::DescendantSelect { object: inner, .. }
            | ExprKind::Attributes { object: inner, .. }
            | ExprKind::MetadataSelect { object: inner, .. }
            | ExprKind::Present { object: inner }
            | ExprKind::AssertPresent { object: inner }
            | ExprKind::Is { expr: inner, .. } => self.expr(inner),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Index {
                object: left,
                index: right,
            }
            | ExprKind::DynamicSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicMultiSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicAttributeSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicKeyValueSelect {
                object: left,
                selector: right,
            }
            | ExprKind::FilterSelect {
                object: left,
                predicate: right,
            }
            | ExprKind::Transform {
                input: left,
                function: right,
                ..
            }
            | ExprKind::Metadata {
                value: left,
                metadata: right,
            }
            | ExprKind::ConditionalItem {
                value: left,
                condition: right,
            } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::RangeIndex { object, start, end } => {
                self.expr(object);
                self.expr(start);
                self.expr(end);
            }
            ExprKind::Call { callee, args } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::InfixCall {
                left,
                function,
                function_span,
                right,
            } => {
                self.expr(left);
                self.uses.push((*function_span, function.clone()));
                self.expr(right);
            }
            ExprKind::Lambda(lambda) => self.lambda(lambda),
            ExprKind::Update { object, fields } => {
                self.expr(object);
                for field in fields {
                    self.expr(&field.value);
                }
            }
            ExprKind::UpdateCases { object, cases } => {
                self.expr(object);
                for case in cases {
                    for name in [&case.binding, &case.index_binding].into_iter().flatten() {
                        self.bind(name, BindingKind::PatternBinding, case.span, case.span);
                    }
                    for step in &case.path {
                        if let lina_ast::UpdateStep::Index(inner)
                        | lina_ast::UpdateStep::Filter(inner) = step
                        {
                            self.expr(inner);
                        }
                    }
                    if let Some(condition) = &case.condition {
                        self.expr(condition);
                    }
                    self.expr(&case.value);
                }
            }
            ExprKind::As { expr, options, .. } => {
                self.expr(expr);
                if let Some(options) = options {
                    self.expr(options);
                }
            }
            ExprKind::Match { value, arms } => {
                self.expr(value);
                for arm in arms {
                    self.arm(arm);
                }
            }
            ExprKind::IfElse {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition);
                self.expr(then_branch);
                self.expr(else_branch);
            }
            ExprKind::Do(block) => self.do_block(block, expr.span),
        }
    }

    // Queries.

    /// The innermost declaration of `name` visible at `offset`.
    pub(crate) fn resolve(&self, name: &str, offset: usize) -> Option<&Binding> {
        self.bindings
            .iter()
            .filter(|binding| binding.name == name && contains(binding.scope, offset))
            .min_by_key(|binding| binding.scope.end - binding.scope.start)
    }

    /// The declaration the name at `offset` refers to: the declaration
    /// itself when `offset` is on a declared name, else the declaration a
    /// use of a plain name resolves to.
    pub(crate) fn definition_at(&self, offset: usize) -> Option<&Binding> {
        if let Some(binding) = self
            .bindings
            .iter()
            .find(|binding| contains(binding.name_span, offset))
        {
            return Some(binding);
        }
        let (span, name) = self
            .uses
            .iter()
            .filter(|(span, _)| contains(*span, offset))
            .min_by_key(|(span, _)| span.end - span.start)?;
        self.resolve(name, span.start)
    }

    /// Every declaration visible at `offset`, innermost last, without the
    /// one whose name is being typed there.
    pub(crate) fn visible(&self, offset: usize) -> Vec<&Binding> {
        let mut visible: Vec<&Binding> = self
            .bindings
            .iter()
            .filter(|binding| contains(binding.scope, offset))
            .filter(|binding| !contains(binding.name_span, offset))
            .collect();
        visible.sort_by_key(|binding| std::cmp::Reverse(binding.scope.end - binding.scope.start));
        visible
    }

    /// The `var`s of `do` blocks without a declared type: the name and the
    /// value.
    pub(crate) fn untyped_locals(&self) -> impl Iterator<Item = (Span, Span)> + '_ {
        self.bindings
            .iter()
            .filter(|binding| !binding.header && binding.kind == BindingKind::Var)
            .filter_map(|binding| Some((binding.name_span, binding.untyped_value?)))
    }

    /// The documentation comment written just above a declaration.
    pub(crate) fn leading_comment(&self, binding: &Binding) -> Option<Documentation> {
        let before = self.source.get(..binding.decl_span.start)?;
        let mut lines: Vec<&str> = Vec::new();
        for line in before
            .lines()
            .rev()
            .skip_while(|line| line.trim().is_empty())
        {
            match line.trim().strip_prefix("//") {
                Some(text) => lines.push(text.trim()),
                None => break,
            }
        }
        // `before` ends inside the declaration's line when it starts after
        // other text; only whole comment lines count.
        if lines.is_empty() || !before.trim_end_matches([' ', '\t']).ends_with('\n') {
            return None;
        }
        lines.reverse();
        Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: lines.join("\n"),
        }))
    }
}

impl Binding {
    pub(crate) fn completion_kind(&self) -> CompletionItemKind {
        match (self.kind, &self.signature) {
            (_, Some(_)) => CompletionItemKind::FUNCTION,
            _ => CompletionItemKind::VARIABLE,
        }
    }

    /// A short description for completion: the signature of a function,
    /// else what kind of name it is.
    pub(crate) fn detail(&self) -> String {
        match (&self.signature, self.kind) {
            (Some(signature), _) => signature.clone(),
            (None, BindingKind::Var) => format!("var {}", self.name),
            (None, BindingKind::Param) => "parameter".to_owned(),
            (None, BindingKind::PatternBinding) => "pattern binding".to_owned(),
        }
    }
}

fn contains(span: Span, offset: usize) -> bool {
    span.start <= offset && offset <= span.end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scopes(source: &str) -> Scopes<'_> {
        let parsed = lina_parser::parse(source);
        Scopes::new(source, &parsed.module)
    }

    #[test]
    fn resolves_lambda_parameters_and_locals() {
        let source = "---\npayload map (item) -> do {\n  var total = item.price * 2\n  ---\n  total + item.qty\n}";
        let scopes = scopes(source);
        let use_of_item = source.rfind("item.qty").unwrap();
        let binding = scopes.definition_at(use_of_item).unwrap();
        assert_eq!(binding.kind, BindingKind::Param);
        assert_eq!(
            &source[binding.name_span.start..binding.name_span.end],
            "item"
        );
        assert_eq!(binding.name_span.start, source.find("item").unwrap());
        let use_of_total = source.rfind("total").unwrap();
        let binding = scopes.definition_at(use_of_total).unwrap();
        assert_eq!(binding.kind, BindingKind::Var);
        assert_eq!(binding.name_span.start, source.find("total").unwrap());
        // Outside the lambda, `item` is not in scope.
        assert!(scopes.resolve("item", 2).is_none());
    }

    #[test]
    fn inner_declarations_shadow_outer_ones() {
        let source = "var x = 1\n---\n[1] map (x) -> x + 1";
        let scopes = scopes(source);
        let binding = scopes.definition_at(source.rfind('x').unwrap()).unwrap();
        assert_eq!(binding.kind, BindingKind::Param);
        let names: Vec<&str> = scopes
            .visible(source.rfind('x').unwrap() - 1)
            .iter()
            .map(|binding| binding.name.as_str())
            .collect();
        assert_eq!(names, ["x", "x"]);
    }

    #[test]
    fn binds_match_patterns_and_update_cases() {
        let source =
            "---\nmatch (payload) {\n  [head, ...rest] -> head,\n  s: String -> s,\n  _ -> null\n}";
        let scopes = scopes(source);
        let head = scopes.definition_at(source.rfind("head").unwrap()).unwrap();
        assert_eq!(head.kind, BindingKind::PatternBinding);
        assert_eq!(head.name_span.start, source.find("head").unwrap());
        let s = scopes
            .definition_at(source.rfind("-> s").unwrap() + 3)
            .unwrap();
        assert_eq!(s.name_span.start, source.find("s: String").unwrap());
    }

    #[test]
    fn records_signatures_of_lambda_vars() {
        let source = "// Adds tax.\nvar gross = (net: Number, rate = 0.2): Number -> net * (1 + rate)\n---\ngross(1)";
        let scopes = scopes(source);
        let binding = scopes.resolve("gross", source.len()).unwrap();
        assert_eq!(
            binding.signature.as_deref(),
            Some("gross(net: Number, rate = 0.2): Number")
        );
        let Some(Documentation::MarkupContent(doc)) = scopes.leading_comment(binding) else {
            panic!("no documentation");
        };
        assert_eq!(doc.value, "Adds tax.");
    }
}
