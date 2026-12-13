//! The Lina front end: parses Lina source with `lina-parser` and lowers
//! the result into the [`lina_tree`] tree the runtime executes.
//!
//! Lina's transform keywords (`map`, `filter`, …) and operators (`++`,
//! `--`, `%`, `??`) lower to calls of the standard library functions of the
//! same meaning.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use std::collections::HashSet;

use lina_ast as ast;
/// The help text that names the Lina spelling of a word Lina does not use.
pub use lina_diagnostics::keyword_spelling_help;
/// Runs a pass over a syntax tree with room for its recursion.
pub use lina_parser::{MAX_DEPTH, pass_stack, set_pass_stack, with_stack};
use lina_tree as tree;
use lina_tree::{Ident, Span};

/// Parses a Lina module.
pub fn parse(source: &str) -> tree::Parsed {
    lina_parser::with_stack(|| parse_on_stack(source))
}

fn parse_on_stack(source: &str) -> tree::Parsed {
    let parsed = lina_parser::parse(source);
    if let Some(error) = too_deep_for_this_stack(&parsed.module) {
        return tree::Parsed {
            module: tree::Module {
                version: None,
                version_span: None,
                directives: Vec::new(),
                body: None,
                span: Span::default(),
            },
            errors: vec![error],
        };
    }
    let mut errors: Vec<tree::SyntaxError> = parsed
        .diagnostics
        .iter()
        .filter(|diagnostic| matches!(diagnostic.severity, lina_diagnostics::Severity::Error))
        .map(|diagnostic| {
            let mut error =
                tree::SyntaxError::new(diagnostic.message.clone(), span(diagnostic.span));
            error.help = diagnostic.help.clone();
            // The parser's compile errors keep their code.
            match diagnostic.code.as_deref() {
                Some("LC001") => error = error.with_code("LC001"),
                Some("LC008") => error = error.with_code("LC008"),
                _ => {}
            }
            error
        })
        .collect();
    // The module's own declarations win over its imports.
    let mut lowerer = Lowerer {
        imports: parsed
            .module
            .imports
            .iter()
            .filter_map(|import| import.alias().map(str::to_owned))
            .filter(|alias| !parsed.module.vars.iter().any(|var| &var.name == alias))
            .collect(),
        locals: Vec::new(),
        errors: Vec::new(),
        dollars: 0,
        funs: module_funs(&parsed.module.imports, &parsed.module.vars),
        depth: 0,
    };
    let mut module = lowerer.module(&parsed.module, source.len());
    // The level as written, quotes included, for the runtime's level check.
    if let Some(at) = parsed.module.version_span {
        module.version_span = Some(span(at));
        if let Some(raw) = source
            .get(at.start..at.end)
            .and_then(|text| text.strip_prefix("%lina"))
        {
            module.version = Some(raw.trim().to_owned());
        }
    }
    errors.append(&mut lowerer.errors);
    tree::Parsed { module, errors }
}

/// Where the passes stay on the thread's own stack (see
/// [`lina_parser::set_pass_stack`]), an `LR010` error when the module is
/// nested more deeply than the stack that is left can lower, compile and
/// check.
fn too_deep_for_this_stack(module: &ast::Module) -> Option<tree::SyntaxError> {
    if lina_parser::pass_stack() {
        return None;
    }
    let left = lina_parser::remaining_stack()?;
    let depth = module
        .vars
        .iter()
        .map(|var| var.value.depth)
        .chain(module.body.iter().map(|body| body.depth))
        .max()
        .unwrap_or(0) as usize;
    // Generous for unoptimized builds, whose frames are much larger.
    let per_level = if cfg!(debug_assertions) { 24 } else { 6 } * 1024;
    let needed = depth * per_level + 128 * 1024;
    (needed > left).then(|| {
        tree::SyntaxError::new(
            format!(
                "the script nests {depth} levels deep, more than the stack of the host's thread can hold; run it on a thread with a larger stack"
            ),
            Span::default(),
        )
        .with_code("LR010")
    })
}

/// The names a pattern binds.
fn pattern_bindings(pattern: &ast::Pattern, names: &mut Vec<String>) {
    match &pattern.kind {
        ast::PatternKind::Binding(name) => names.push(name.clone()),
        ast::PatternKind::Bound { name, pattern } => {
            names.push(name.clone());
            pattern_bindings(pattern, names);
        }
        ast::PatternKind::Array(items) => {
            for item in items {
                pattern_bindings(item, names);
            }
        }
        ast::PatternKind::Object(fields) => {
            for field in fields {
                pattern_bindings(&field.pattern, names);
            }
        }
        ast::PatternKind::ArrayHeadTail { head, tail } => {
            names.extend([head.clone(), tail.clone()]);
        }
        ast::PatternKind::ObjectHeadTail { key, value, tail } => {
            names.extend([key.clone(), value.clone(), tail.clone()]);
        }
        ast::PatternKind::Wildcard
        | ast::PatternKind::Type(_)
        | ast::PatternKind::Null
        | ast::PatternKind::Bool(_)
        | ast::PatternKind::Number(_)
        | ast::PatternKind::String(_) => {}
    }
}

fn span(span: lina_diagnostics::Span) -> Span {
    Span::new(span.start, span.end)
}

struct Lowerer {
    /// Import aliases; `util.label` on one becomes `util::label`.
    imports: HashSet<String>,
    /// The local bindings in scope, innermost last: parameters, pattern
    /// bindings and `do`-block declarations. One shadows an import alias of
    /// its name, so `(order) -> order.total` selects the field.
    locals: Vec<String>,
    errors: Vec<tree::SyntaxError>,
    /// How many `$`, `$$` and `$$$` were lowered so far: an operand that
    /// raised the count uses them, so it becomes an implicit lambda.
    dollars: usize,
    /// Functions declared or imported under another name, with the arity
    /// of the implicit lambda an infix call of them builds (`None` for
    /// none), innermost last. Other names use the standard library's.
    funs: Vec<(String, Option<u8>)>,
    /// The depth of the expression being lowered in the whole tree,
    /// interpolations included: the snippet of an interpolation is parsed
    /// with the depth around it, so nested interpolations count against
    /// the parser's depth limit.
    depth: u32,
}

/// The functions a module declares and the names it imports under an
/// alias, as the implicit lambdas of infix calls need them.
fn module_funs(imports: &[ast::ImportDecl], vars: &[ast::VarDecl]) -> Vec<(String, Option<u8>)> {
    let mut funs = Vec::new();
    for import in imports {
        for name in &import.names {
            if let Some(alias) = &name.alias {
                funs.push((alias.clone(), tree::implicit::stdlib_arity(&name.name)));
            }
        }
    }
    register_vars(&mut funs, vars);
    funs
}

/// `var f = (xs, fn: (Item) -> Out) -> …` wraps the right operand of
/// `xs f $.name` in a lambda of one parameter; any other `var` shadows a
/// standard library function of its name. Overloads that disagree wrap
/// nothing.
fn register_vars(funs: &mut Vec<(String, Option<u8>)>, vars: &[ast::VarDecl]) {
    let mut seen: Vec<(String, Option<u8>)> = Vec::new();
    for var in vars {
        let arity = match &var.value.kind {
            ast::ExprKind::Lambda(lambda) => lambda.params.get(1).and_then(|param| {
                match param.annotation.as_ref().map(|ty| &ty.kind) {
                    Some(ast::TypeExprKind::Function { params, .. }) => {
                        Some(params.len().min(3) as u8)
                    }
                    _ => None,
                }
            }),
            _ => None,
        };
        match seen.iter_mut().find(|(name, _)| *name == var.name) {
            Some(existing) if existing.1 != arity => existing.1 = None,
            Some(_) => {}
            None => seen.push((var.name.clone(), arity)),
        }
    }
    funs.extend(seen);
}

impl Lowerer {
    fn module(&mut self, module: &ast::Module, length: usize) -> tree::Module {
        let mut directives = Vec::new();
        if let Some(output) = &module.output {
            let (mime, properties) = split_format(
                output,
                module.output_span.map(span).unwrap_or_default(),
                &mut self.errors,
            );
            directives.push(tree::Directive::Output {
                mime,
                properties,
                span: module.output_span.map(span).unwrap_or_default(),
            });
        }
        for namespace in &module.namespaces {
            directives.push(tree::Directive::Namespace {
                prefix: Ident::new(namespace.prefix.clone(), span(namespace.span)),
                uri: namespace.uri.clone(),
                span: span(namespace.span),
            });
        }
        for import in &module.imports {
            directives.push(import_directive(import));
        }
        for decl in &module.annotation_decls {
            let annotations = self.annotations(&decl.annotations);
            let params = self.params(&decl.params);
            directives.push(tree::Directive::Annotation {
                name: Ident::new(decl.name.clone(), span(decl.span)),
                params,
                annotations,
                span: span(decl.span),
            });
        }
        for alias in &module.types {
            directives.push(tree::Directive::Type(tree::TypeDecl {
                name: Ident::new(alias.name.clone(), span(alias.span)),
                type_params: self.type_params(&alias.type_params),
                ty: self.ty(&alias.target),
                exported: alias.exported,
                source: None,
                span: span(alias.span),
            }));
        }
        for schema in &module.schemas {
            directives.push(tree::Directive::Type(tree::TypeDecl {
                name: Ident::new(schema.name.clone(), span(schema.span)),
                type_params: Vec::new(),
                ty: self.ty(&schema.target),
                exported: schema.exported,
                source: schema.source_path.clone(),
                span: span(schema.span),
            }));
        }
        for input in &module.inputs {
            let input_span = span(input.span);
            // `input payload schema Orders` reads the payload in the
            // schema's format unless the input names its own.
            let format = input.format.as_ref().or_else(|| {
                let name = input.schema_ref.as_ref()?;
                module
                    .schemas
                    .iter()
                    .find(|schema| &schema.name == name && !schema.format.is_empty())
                    .map(|schema| &schema.format)
            });
            let (mime, properties) = match format {
                Some(format) => {
                    let (mime, properties) = split_format(format, input_span, &mut self.errors);
                    (Some(mime), properties)
                }
                None => (None, Vec::new()),
            };
            // `input payload schema util.Customer` names the schema in its
            // annotation.
            let ty = input.typed.then(|| self.ty(&input.annotation));
            directives.push(tree::Directive::Input {
                name: Ident::new(input.name.clone(), input_span),
                mime,
                ty,
                properties,
                span: input_span,
            });
        }
        for var in &module.vars {
            // Several lambdas bound to one name form an overload set.
            if overloaded(&module.vars, &var.name)
                && let Some(fun) = self.lambda_fun(var)
            {
                directives.push(fun);
                continue;
            }
            directives.push(tree::Directive::Var(tree::VarDecl {
                name: Ident::new(var.name.clone(), span(var.span)),
                annotations: self.annotations(&var.annotations),
                type_params: self.lambda_type_params(&var.value),
                ty: var.annotation.as_ref().map(|ty| self.ty(ty)),
                value: self.expr(&var.value),
                exported: var.exported,
                span: span(var.span),
            }));
        }
        tree::Module {
            version: module.version.clone(),
            version_span: None,
            directives,
            body: module.body.as_ref().map(|body| self.expr(body)),
            span: Span::new(0, length),
        }
    }

    /// The arity of the implicit lambda an infix call of `name` builds: the function's parameter there takes a function.
    fn implicit_arity(&self, name: &str) -> Option<u8> {
        match self.funs.iter().rev().find(|(fun, _)| fun == name) {
            Some((_, arity)) => *arity,
            None => tree::implicit::stdlib_arity(name),
        }
    }

    /// Reports a constant operand where `function` takes a function
    /// (`xs map 0`).
    fn constant_operand(&mut self, function: &str, operand: &tree::Expr) {
        self.errors.push(
            tree::SyntaxError::new(
                format!("`{function}` takes a function, not a constant value"),
                operand.span,
            )
            .with_help(tree::implicit::constant_operand_help(
                function,
                literal_text(operand).as_deref(),
            ))
            .with_code("LC024"),
        );
    }

    fn exprs(&mut self, exprs: &[ast::Expr]) -> Vec<tree::Expr> {
        exprs.iter().map(|expr| self.expr(expr)).collect()
    }

    fn boxed(&mut self, expr: &ast::Expr) -> Box<tree::Expr> {
        Box::new(self.expr(expr))
    }

    fn call(name: &str, args: Vec<tree::Expr>, at: Span, infix: bool) -> tree::Expr {
        tree::Expr::new(
            tree::ExprKind::Call {
                callee: Box::new(tree::Expr::new(
                    tree::ExprKind::Name(Ident::new(name, at)),
                    at,
                )),
                args,
                infix,
            },
            at,
        )
    }

    fn select(&mut self, object: &ast::Expr, selector: tree::Selector, at: Span) -> tree::Expr {
        tree::Expr::new(
            tree::ExprKind::Select {
                target: self.boxed(object),
                selector,
                modifier: tree::SelectorModifier::None,
            },
            at,
        )
    }

    /// `name`, `#name` (any namespace, by local name) or `prefix#name`, a
    /// prefix declared with `ns`.
    fn name_selector(property: &str, at: Span) -> tree::NameSelector {
        let split = ast::split_selector_name(property);
        tree::NameSelector {
            name: split.name,
            namespace: split
                .namespace
                .filter(|prefix| !prefix.is_empty())
                .map(|prefix| Ident::new(prefix, at)),
            span: at,
        }
    }

    fn update_step(&mut self, step: &ast::UpdateStep, at: Span) -> tree::UpdatePathStep {
        match step {
            ast::UpdateStep::Field(name) => {
                tree::UpdatePathStep::Field(Self::name_selector(name, at))
            }
            ast::UpdateStep::Attribute(name) => {
                tree::UpdatePathStep::Attribute(Self::name_selector(name, at))
            }
            ast::UpdateStep::MultiField(name) => {
                tree::UpdatePathStep::MultiField(Self::name_selector(name, at))
            }
            ast::UpdateStep::Index(index) => tree::UpdatePathStep::Index(self.expr(index)),
            ast::UpdateStep::All => tree::UpdatePathStep::All,
            // `[? (item) -> …]` calls the predicate with `$`, as the filter
            // selector does.
            ast::UpdateStep::Filter(predicate) => {
                let before = self.dollars;
                let predicate = self.expr(predicate);
                if self.dollars > before && !matches!(predicate.kind, tree::ExprKind::Lambda { .. })
                {
                    return tree::UpdatePathStep::Filter(predicate);
                }
                let dollar = tree::Expr::new(tree::ExprKind::Name(Ident::new("$", at)), at);
                tree::UpdatePathStep::Filter(tree::Expr::new(
                    tree::ExprKind::Call {
                        callee: Box::new(predicate),
                        args: vec![dollar],
                        infix: false,
                    },
                    at,
                ))
            }
        }
    }

    fn object_field(&mut self, field: &ast::ObjectField) -> tree::ObjectMember {
        let at = span(field.span);
        if field.spread {
            return tree::ObjectMember::Spread {
                value: self.expr(&field.value),
                condition: None,
            };
        }
        let name = match &field.dynamic_key {
            Some(key) => match self.expr(key) {
                tree::Expr {
                    kind: tree::ExprKind::String(parts),
                    ..
                } if parts
                    .iter()
                    .any(|part| matches!(part, tree::StringPart::Interpolation(_))) =>
                {
                    tree::KeyName::Interpolated(parts)
                }
                key => tree::KeyName::Dynamic(key),
            },
            None => tree::KeyName::Static(field.key.clone()),
        };
        tree::ObjectMember::Field {
            key: tree::KeyExpr {
                name,
                namespace: field
                    .namespace
                    .as_ref()
                    .map(|prefix| Ident::new(prefix.clone(), at)),
                attributes: field
                    .attributes
                    .iter()
                    .map(|attribute| self.object_field(attribute))
                    .collect(),
                span: at,
            },
            value: self.expr(&field.value),
            condition: field
                .condition
                .as_ref()
                .map(|condition| self.expr(condition)),
        }
    }

    /// Lowers `expr`, keeping count of the depth for interpolations.
    fn expr(&mut self, expr: &ast::Expr) -> tree::Expr {
        self.depth += 1;
        let lowered = self.lower_expr(expr);
        self.depth -= 1;
        lowered
    }

    fn lower_expr(&mut self, expr: &ast::Expr) -> tree::Expr {
        let at = span(expr.span);
        let kind = match &expr.kind {
            ast::ExprKind::Error => tree::ExprKind::Error,
            ast::ExprKind::Null => tree::ExprKind::Null,
            ast::ExprKind::Bool(value) => tree::ExprKind::Bool(*value),
            ast::ExprKind::Number(text) => tree::ExprKind::Number(text.clone()),
            ast::ExprKind::String(literal) => self.string(literal, at),
            // `Strings::camelize`, `lina::core::Strings::camelize`.
            ast::ExprKind::Identifier(name) if name.contains("::") => {
                let mut offset = at.start as usize;
                let path = name
                    .split("::")
                    .map(|segment| {
                        let end = (offset + segment.len()).min(at.end as usize);
                        let ident = Ident::new(segment, Span::new(offset.min(end), end));
                        offset = end + 2;
                        ident
                    })
                    .collect();
                tree::ExprKind::Qualified { path }
            }
            ast::ExprKind::Identifier(name) => {
                if name.starts_with('$') {
                    self.dollars += 1;
                }
                tree::ExprKind::Name(Ident::new(name.clone(), at))
            }
            ast::ExprKind::Temporal(text) => {
                if let Err(message) = tree::temporal::check_temporal(text) {
                    self.errors.push(tree::SyntaxError::new(message, at));
                }
                tree::ExprKind::Temporal(text.clone())
            }
            ast::ExprKind::BareField(field) => {
                tree::ExprKind::Object(vec![self.object_field(field)])
            }
            ast::ExprKind::Group(inner) => tree::ExprKind::Group(self.boxed(inner)),
            ast::ExprKind::Regex(pattern) => tree::ExprKind::Regex(pattern.clone()),
            ast::ExprKind::Array(items) => tree::ExprKind::Array(
                items
                    .iter()
                    .map(|item| match &item.kind {
                        ast::ExprKind::ConditionalItem { value, condition } => {
                            tree::ArrayItem::Conditional {
                                value: self.expr(value),
                                condition: self.expr(condition),
                            }
                        }
                        _ => tree::ArrayItem::Value(self.expr(item)),
                    })
                    .collect(),
            ),
            ast::ExprKind::ConditionalItem { .. } => {
                self.errors.push(tree::SyntaxError::new(
                    "`(value) if condition` is only allowed as an array item",
                    at,
                ));
                tree::ExprKind::Error
            }
            ast::ExprKind::Do(block) => self.do_block(block),
            ast::ExprKind::Is { expr: value, ty } => tree::ExprKind::Is {
                value: self.boxed(value),
                ty: Box::new(self.ty(ty)),
            },
            ast::ExprKind::Object(fields) => tree::ExprKind::Object(
                fields
                    .iter()
                    .map(|field| self.object_field(field))
                    .collect(),
            ),
            ast::ExprKind::Unary { op, expr: operand } => tree::ExprKind::Unary {
                op: match op {
                    ast::UnaryOp::Not => tree::UnaryOp::Not,
                    ast::UnaryOp::Negate => tree::UnaryOp::Neg,
                },
                operand: self.boxed(operand),
            },
            ast::ExprKind::Binary { left, op, right } => {
                let (left, right) = (self.expr(left), self.expr(right));
                let op = match op {
                    ast::BinaryOp::Merge => return Self::call("++", vec![left, right], at, true),
                    ast::BinaryOp::ObjectSubtract => {
                        return Self::call("--", vec![left, right], at, true);
                    }
                    ast::BinaryOp::Remainder => {
                        return Self::call("mod", vec![left, right], at, true);
                    }
                    ast::BinaryOp::Add => tree::BinaryOp::Add,
                    ast::BinaryOp::Subtract => tree::BinaryOp::Sub,
                    ast::BinaryOp::Multiply => tree::BinaryOp::Mul,
                    ast::BinaryOp::Divide => tree::BinaryOp::Div,
                    ast::BinaryOp::Equal => tree::BinaryOp::Eq,
                    ast::BinaryOp::NotEqual => tree::BinaryOp::NotEq,
                    ast::BinaryOp::Less => tree::BinaryOp::Lt,
                    ast::BinaryOp::LessEq => tree::BinaryOp::LtEq,
                    ast::BinaryOp::Greater => tree::BinaryOp::Gt,
                    ast::BinaryOp::GreaterEq => tree::BinaryOp::GtEq,
                    ast::BinaryOp::And => tree::BinaryOp::And,
                    ast::BinaryOp::Or => tree::BinaryOp::Or,
                    ast::BinaryOp::NullishCoalesce => tree::BinaryOp::Default,
                    ast::BinaryOp::Similar => tree::BinaryOp::Similar,
                };
                tree::ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                }
            }
            ast::ExprKind::Member {
                object,
                property,
                optional: _,
            } => {
                if let ast::ExprKind::Identifier(name) = &object.kind
                    && self.imports.contains(name)
                    && !self.locals.contains(name)
                {
                    return tree::Expr::new(
                        tree::ExprKind::Qualified {
                            path: vec![
                                Ident::new(name.clone(), span(object.span)),
                                Ident::new(property.clone(), at),
                            ],
                        },
                        at,
                    );
                }
                let selector = if property == "#" {
                    tree::Selector::Namespace
                } else {
                    match property.strip_prefix('@') {
                        Some(attribute) => {
                            tree::Selector::Attribute(Some(Self::name_selector(attribute, at)))
                        }
                        None => tree::Selector::Field(Self::name_selector(property, at)),
                    }
                };
                return self.select(object, selector, at);
            }
            ast::ExprKind::ImmediateSelect { object, property } => {
                let selector = if property.is_empty() || property == "*" {
                    tree::Selector::AllValues
                } else if property == "@" {
                    tree::Selector::MultiAttribute(None)
                } else if let Some(attribute) = property.strip_prefix('@') {
                    tree::Selector::MultiAttribute(Some(Self::name_selector(attribute, at)))
                } else {
                    tree::Selector::MultiField(Self::name_selector(property, at))
                };
                return self.select(object, selector, at);
            }
            ast::ExprKind::ImmediateKeyValueSelect { object, property } => {
                return self.select(
                    object,
                    tree::Selector::KeyValue(Some(Self::name_selector(property, at))),
                    at,
                );
            }
            ast::ExprKind::DescendantSelect { object, property } => {
                let selector = if property.is_empty() || property == "*" {
                    tree::Selector::AllDescendants
                } else if let Some(name) = property.strip_prefix('*') {
                    tree::Selector::DescendantsMulti(Self::name_selector(name, at))
                } else {
                    tree::Selector::Descendants(Self::name_selector(property, at))
                };
                return self.select(object, selector, at);
            }
            ast::ExprKind::Attributes { object, .. } => {
                return self.select(object, tree::Selector::Attribute(None), at);
            }
            ast::ExprKind::MetadataSelect { object, name } => {
                return self.select(object, tree::Selector::Metadata(name.clone()), at);
            }
            ast::ExprKind::Metadata { value, metadata } => tree::ExprKind::Metadata {
                value: self.boxed(value),
                metadata: self.boxed(metadata),
            },
            ast::ExprKind::Index { object, index } => {
                let index = self.boxed(index);
                return self.select(object, tree::Selector::Index(index), at);
            }
            ast::ExprKind::DynamicSelect { object, selector } => {
                let selector = self.boxed(selector);
                return self.select(object, tree::Selector::Index(selector), at);
            }
            ast::ExprKind::DynamicMultiSelect { object, selector } => {
                let selector = self.boxed(selector);
                return self.select(object, tree::Selector::MultiIndex(selector), at);
            }
            ast::ExprKind::DynamicAttributeSelect { object, selector } => {
                let selector = self.boxed(selector);
                return self.select(object, tree::Selector::AttributeIndex(selector), at);
            }
            ast::ExprKind::DynamicKeyValueSelect { object, selector } => {
                let selector = self.boxed(selector);
                return self.select(object, tree::Selector::KeyValueIndex(selector), at);
            }
            ast::ExprKind::Present { object } | ast::ExprKind::AssertPresent { object } => {
                let mut selection = self.expr(object);
                let present = matches!(expr.kind, ast::ExprKind::Present { .. });
                if let tree::ExprKind::Select { modifier, .. } = &mut selection.kind {
                    *modifier = if present {
                        tree::SelectorModifier::Exists
                    } else {
                        tree::SelectorModifier::Required
                    };
                } else {
                    // `x?` and `x!` ask about a selection; on another value
                    // they would mean nothing.
                    let (symbol, help) = if present {
                        ("?", "to test a value for null, write `x != null`")
                    } else {
                        (
                            "!",
                            "to require a value that is not null, write `x default fail(\"…\")`",
                        )
                    };
                    self.errors.push(
                        tree::SyntaxError::new(
                            format!("a postfix `{symbol}` must follow a selector, such as `x.name{symbol}`"),
                            at,
                        )
                        .with_help(help),
                    );
                }
                return tree::Expr::new(selection.kind, at);
            }
            ast::ExprKind::FilterSelect { object, predicate } => {
                // `[?($.price > 1)]` tests the condition with `$` and `$$`
                // bound; `[? ((item) -> …)]` calls the predicate with `$`.
                let before = self.dollars;
                let predicate = self.expr(predicate);
                if self.dollars > before && !matches!(predicate.kind, tree::ExprKind::Lambda { .. })
                {
                    return self.select(object, tree::Selector::Filter(Box::new(predicate)), at);
                }
                let dollar = tree::Expr::new(tree::ExprKind::Name(Ident::new("$", at)), at);
                let condition = tree::Expr::new(
                    tree::ExprKind::Call {
                        callee: Box::new(predicate),
                        args: vec![dollar],
                        infix: false,
                    },
                    at,
                );
                return self.select(object, tree::Selector::Filter(Box::new(condition)), at);
            }
            ast::ExprKind::RangeIndex { object, start, end } => {
                let range = Self::call("to", vec![self.expr(start), self.expr(end)], at, true);
                return self.select(object, tree::Selector::Index(Box::new(range)), at);
            }
            ast::ExprKind::InfixCall {
                left,
                function,
                function_span,
                right,
            } => {
                let before = self.dollars;
                let mut right_expr = self.expr(right);
                if let Some(arity) = self.implicit_arity(function) {
                    if self.dollars > before {
                        right_expr = tree::implicit::wrap(right_expr, arity);
                    } else if never_a_function(&right_expr) && function != "with" {
                        // `xs map 0`: a constant where a function belongs.
                        // `with` takes its replacement text as it is.
                        self.constant_operand(function, &right_expr);
                    }
                }
                tree::ExprKind::Call {
                    callee: Box::new(tree::Expr::new(
                        tree::ExprKind::Name(Ident::new(function.clone(), span(*function_span))),
                        span(*function_span),
                    )),
                    args: vec![self.expr(left), right_expr],
                    infix: true,
                }
            }
            ast::ExprKind::Call { callee, args } => tree::ExprKind::Call {
                callee: self.boxed(callee),
                args: self.exprs(args),
                infix: false,
            },
            ast::ExprKind::Lambda(lambda) => self.lambda(lambda),
            ast::ExprKind::Transform {
                input,
                op,
                function,
            } => {
                let name = match op {
                    ast::TransformOp::Map => "map",
                    ast::TransformOp::FlatMap => "flatMap",
                    ast::TransformOp::Filter => "filter",
                    ast::TransformOp::Some => "some",
                    ast::TransformOp::Every => "every",
                    ast::TransformOp::Find => "firstWith",
                    ast::TransformOp::TakeWhile => "takeWhile",
                    ast::TransformOp::DropWhile => "dropWhile",
                    ast::TransformOp::DistinctBy => "distinctBy",
                    ast::TransformOp::MapObject => "mapObject",
                    ast::TransformOp::FilterObject => "filterObject",
                    ast::TransformOp::GroupBy => "groupBy",
                    ast::TransformOp::OrderBy => "orderBy",
                };
                let before = self.dollars;
                let mut function = self.expr(function);
                // `xs map $.name`: an operand that uses `$`, `$$` or `$$$`
                // is the body of a lambda of the function's arity; one that
                // is never a function (`xs map 0`) is an error. `find`
                // searches for a value that is not a function.
                if *op != ast::TransformOp::Find
                    && let Some(arity) = self.implicit_arity(name)
                {
                    if self.dollars > before {
                        function = tree::implicit::wrap(function, arity);
                    } else if never_a_function(&function) {
                        self.constant_operand(name, &function);
                    }
                }
                let lambda = matches!(function.kind, tree::ExprKind::Lambda { .. });
                if *op == ast::TransformOp::Find {
                    if !lambda {
                        let input = self.expr(input);
                        return tree::Expr::new(find_at_run_time(input, function, at), at);
                    }
                    take_index(&mut function);
                }
                return Self::call(name, vec![self.expr(input), function], at, true);
            }
            ast::ExprKind::UpdateCases { object, cases } => tree::ExprKind::Update {
                target: self.boxed(object),
                cases: cases
                    .iter()
                    .map(|case| {
                        let case_span = span(case.span);
                        let scope = self.locals.len();
                        self.locals
                            .extend(case.binding.iter().chain(&case.index_binding).cloned());
                        let path = case
                            .path
                            .iter()
                            .map(|step| self.update_step(step, case_span))
                            .collect();
                        let condition = case
                            .condition
                            .as_ref()
                            .map(|condition| self.expr(condition));
                        let value = self.expr(&case.value);
                        self.locals.truncate(scope);
                        tree::UpdateCase {
                            binding: case
                                .binding
                                .as_ref()
                                .map(|name| Ident::new(name.clone(), case_span)),
                            index_binding: case
                                .index_binding
                                .as_ref()
                                .map(|name| Ident::new(name.clone(), case_span)),
                            path,
                            create: case.create,
                            condition,
                            value,
                            span: case_span,
                        }
                    })
                    .collect(),
            },
            ast::ExprKind::Update { object, fields } => tree::ExprKind::With {
                target: self.boxed(object),
                updates: fields
                    .iter()
                    .map(|field| (field.path.clone(), self.expr(&field.value)))
                    .collect(),
            },
            ast::ExprKind::As {
                expr: value,
                ty,
                options,
            } => tree::ExprKind::As {
                value: self.boxed(value),
                ty: Box::new(self.ty(ty)),
                options: options.as_ref().map(|options| self.boxed(options)),
            },
            ast::ExprKind::Match { value, arms } => tree::ExprKind::Match {
                value: self.boxed(value),
                cases: arms
                    .iter()
                    .map(|arm| {
                        let scope = self.locals.len();
                        pattern_bindings(&arm.pattern, &mut self.locals);
                        let case = tree::MatchCase {
                            pattern: self.arm_pattern(arm),
                            body: self.expr(&arm.body),
                            span: span(arm.span),
                        };
                        self.locals.truncate(scope);
                        case
                    })
                    .collect(),
            },
            ast::ExprKind::IfElse {
                condition,
                then_branch,
                else_branch,
            } => tree::ExprKind::If {
                condition: self.boxed(condition),
                then: self.boxed(then_branch),
                otherwise: self.boxed(else_branch),
            },
        };
        tree::Expr::new(kind, at)
    }

    /// A `do` block lowers to a tree `do` block: local names shadow outer
    /// ones and are visible only in the block. A `var` bound to a lambda
    /// (without a declared type) becomes a local function, so it can call
    /// itself and the block's other
    /// functions, as a `var` in the header can.
    fn do_block(&mut self, block: &ast::DoBlock) -> tree::ExprKind {
        let saved_imports = (!block.imports.is_empty()).then(|| self.imports.clone());
        let saved_funs = self.funs.len();
        let scope = self.locals.len();
        self.locals
            .extend(block.vars.iter().map(|var| var.name.clone()));
        self.funs.extend(module_funs(&block.imports, &block.vars));
        let mut directives = Vec::new();
        for namespace in &block.namespaces {
            directives.push(tree::Directive::Namespace {
                prefix: Ident::new(namespace.prefix.clone(), span(namespace.span)),
                uri: namespace.uri.clone(),
                span: span(namespace.span),
            });
        }
        for import in &block.imports {
            if let Some(alias) = import.alias() {
                self.imports.insert(alias.to_owned());
            }
            directives.push(import_directive(import));
        }
        for alias in &block.types {
            directives.push(tree::Directive::Type(tree::TypeDecl {
                name: Ident::new(alias.name.clone(), span(alias.span)),
                type_params: self.type_params(&alias.type_params),
                ty: self.ty(&alias.target),
                exported: false,
                source: None,
                span: span(alias.span),
            }));
        }
        for var in &block.vars {
            let var_span = span(var.span);
            let name = Ident::new(var.name.clone(), var_span);
            // A name declared more than once must name only lambdas (an
            // overload set); otherwise the declarations stay `var`s, which
            // the compiler reports as duplicates.
            let duplicated = block
                .vars
                .iter()
                .filter(|other| other.name == var.name)
                .count()
                > 1;
            if (!duplicated || overloaded(&block.vars, &var.name))
                && let Some(fun) = self.lambda_fun(var)
            {
                directives.push(fun);
                continue;
            }
            directives.push(tree::Directive::Var(tree::VarDecl {
                name,
                annotations: self.annotations(&var.annotations),
                type_params: self.lambda_type_params(&var.value),
                ty: var.annotation.as_ref().map(|ty| self.ty(ty)),
                value: self.expr(&var.value),
                exported: false,
                span: var_span,
            }));
        }
        let body = self.boxed(&block.body);
        self.funs.truncate(saved_funs);
        self.locals.truncate(scope);
        if let Some(imports) = saved_imports {
            self.imports = imports;
        }
        tree::ExprKind::Do { directives, body }
    }

    /// A `var` bound to a lambda without a declared type, as a `fun`.
    fn lambda_fun(&mut self, var: &ast::VarDecl) -> Option<tree::Directive> {
        let (None, ast::ExprKind::Lambda(lambda)) = (&var.annotation, &var.value.kind) else {
            return None;
        };
        let tree::ExprKind::Lambda {
            params, ret, body, ..
        } = self.lambda(lambda)
        else {
            return None;
        };
        let var_span = span(var.span);
        let annotations = self.annotations(&var.annotations);
        Some(tree::Directive::Fun(tree::FunDecl {
            name: Ident::new(var.name.clone(), var_span),
            annotations,
            type_params: self.type_params(&lambda.type_params),
            params,
            ret: ret.map(|ret| *ret),
            body: *body,
            exported: var.exported,
            span: var_span,
        }))
    }

    fn annotations(&mut self, annotations: &[ast::Annotation]) -> Vec<tree::Annotation> {
        annotations
            .iter()
            .map(|annotation| tree::Annotation {
                name: Ident::new(annotation.name.clone(), span(annotation.name_span)),
                args: annotation
                    .args
                    .iter()
                    .map(|(name, value)| {
                        let name = name
                            .as_ref()
                            .map(|(name, at)| Ident::new(name.clone(), span(*at)));
                        (name, self.expr(value))
                    })
                    .collect(),
                span: span(annotation.span),
            })
            .collect()
    }

    fn params(&mut self, params: &[ast::Param]) -> Vec<tree::Param> {
        params
            .iter()
            .map(|param| tree::Param {
                name: Ident::new(param.name.clone(), span(param.span)),
                annotations: self.annotations(&param.annotations),
                ty: param.annotation.as_ref().map(|ty| self.ty(ty)),
                default: param.default.as_ref().map(|default| self.expr(default)),
                span: span(param.span),
            })
            .collect()
    }

    fn lambda(&mut self, lambda: &ast::Lambda) -> tree::ExprKind {
        let scope = self.locals.len();
        self.locals
            .extend(lambda.params.iter().map(|param| param.name.clone()));
        let kind = tree::ExprKind::Lambda {
            type_params: self.type_params(&lambda.type_params),
            params: self.params(&lambda.params),
            ret: lambda
                .return_annotation
                .as_ref()
                .map(|ty| Box::new(self.ty(ty))),
            body: self.boxed(&lambda.body),
        };
        self.locals.truncate(scope);
        kind
    }

    /// Strings. An unescaped `$` interpolates in every string: `$(expr)`,
    /// `$name`, and `$`, `$$` or `$$$`; a backtick template also takes
    /// `${expr}`. The parts are read here from the literal as written, so
    /// `\$` stays literal text, and an interpolation may hold strings of
    /// its own.
    fn string(&mut self, literal: &ast::StringLiteral, at: Span) -> tree::ExprKind {
        if !literal.interpolates() {
            return tree::ExprKind::String(vec![tree::StringPart::Text(literal.value.clone())]);
        }
        let raw = literal.raw.as_str();
        let quote = raw.chars().next().unwrap_or('"');
        let body = raw[quote.len_utf8()..]
            .strip_suffix(quote)
            .unwrap_or(&raw[quote.len_utf8()..]);
        let backtick = literal.style == ast::StringStyle::Backtick;
        let mut parts = Vec::new();
        let mut text_start = 0;
        let mut cursor = 0;
        let bytes = body.as_bytes();
        while cursor < bytes.len() {
            if bytes[cursor] == b'\\' {
                cursor += 2;
                continue;
            }
            if bytes[cursor] != b'$' {
                cursor += 1;
                continue;
            }
            if cursor > text_start {
                parts.push(tree::StringPart::Text(lina_parser::unescape_template_text(
                    &body[text_start..cursor],
                )));
            }
            let next = bytes.get(cursor + 1).copied();
            if (backtick && next == Some(b'{')) || next == Some(b'(') {
                let end = if next == Some(b'{') {
                    template_expr_end(body, cursor + 2)
                } else {
                    paren_expr_end(body, cursor + 2)
                };
                let Some(end) = end else {
                    self.errors.push(tree::SyntaxError::new(
                        "unterminated string interpolation",
                        at,
                    ));
                    return tree::ExprKind::Error;
                };
                let Some(expr) = self.interpolation(&body[cursor + 2..end], at) else {
                    return tree::ExprKind::Error;
                };
                parts.push(tree::StringPart::Interpolation(expr));
                cursor = end + 1;
            } else if next.is_some_and(|byte| byte.is_ascii_alphabetic()) {
                // `$name`: a name that starts with a letter.
                let start = cursor + 1;
                let mut end = start;
                while bytes
                    .get(end)
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                {
                    end += 1;
                }
                let name = Ident::new(&body[start..end], at);
                parts.push(tree::StringPart::Interpolation(tree::Expr::new(
                    tree::ExprKind::Name(name),
                    at,
                )));
                cursor = end;
            } else {
                // `$`, `$$` or `$$$`: the implicit parameters.
                let mut end = cursor;
                while end - cursor < 3 && bytes.get(end) == Some(&b'$') {
                    end += 1;
                }
                if end - cursor > 1 && bytes.get(end) == Some(&b'(') {
                    self.errors.push(
                        tree::SyntaxError::new(
                            "invalid interpolation: write `$(` with a single `$`",
                            at,
                        )
                        .with_help("write `\\$` for a literal `$`"),
                    );
                }
                self.dollars += 1;
                parts.push(tree::StringPart::Interpolation(tree::Expr::new(
                    tree::ExprKind::Name(Ident::new(&body[cursor..end], at)),
                    at,
                )));
                cursor = end;
            }
            text_start = cursor;
        }
        if text_start < body.len() {
            parts.push(tree::StringPart::Text(lina_parser::unescape_template_text(
                &body[text_start..],
            )));
        }
        tree::ExprKind::String(parts)
    }

    /// The expression of a `$(…)` or `${…}` interpolation, parsed on its
    /// own and lowered with this module's imports.
    fn interpolation(&mut self, snippet: &str, at: Span) -> Option<tree::Expr> {
        let parsed = lina_parser::parse_nested(snippet, self.depth);
        if let Some(diagnostic) = parsed.diagnostics.first() {
            self.errors.push(tree::SyntaxError::new(
                format!("invalid string interpolation: {}", diagnostic.message),
                at,
            ));
            return None;
        }
        let mut inner = Lowerer {
            imports: self.imports.clone(),
            locals: self.locals.clone(),
            errors: Vec::new(),
            dollars: 0,
            funs: self.funs.clone(),
            depth: self.depth,
        };
        let body = parsed.module.body.as_ref()?;
        let mut expr = inner.expr(body);
        self.errors.append(&mut inner.errors);
        self.dollars += inner.dollars;
        relocate(&mut expr, at);
        Some(expr)
    }

    /// An arm's pattern with its guard: `x if c` binds `x` for `c`.
    fn arm_pattern(&mut self, arm: &ast::MatchArm) -> tree::Pattern {
        if let Some(regex) = &arm.regex {
            let binding = match &arm.pattern.kind {
                ast::PatternKind::Binding(name) => {
                    Some(Ident::new(name.clone(), span(arm.pattern.span)))
                }
                _ => None,
            };
            if arm.guard.is_some() {
                self.errors.push(tree::SyntaxError::new(
                    "a `matches` arm cannot have a guard",
                    span(arm.pattern.span),
                ));
            }
            return tree::Pattern::Regex {
                binding,
                regex: self.expr(regex),
            };
        }
        let Some(guard) = &arm.guard else {
            // `_ -> …` binds the value to `$`, as the other arms that name
            // no binding do.
            if arm.pattern.kind == ast::PatternKind::Wildcard {
                return tree::Pattern::Else;
            }
            return self.pattern(&arm.pattern);
        };
        match &arm.pattern.kind {
            ast::PatternKind::Binding(_) | ast::PatternKind::Bound { .. } => tree::Pattern::Guard {
                pattern: Box::new(self.pattern(&arm.pattern)),
                condition: self.expr(guard),
            },
            _ => {
                self.errors.push(tree::SyntaxError::new(
                    "a guard needs a name to bind: `x if condition -> …` or `x: Type if condition -> …`",
                    span(arm.pattern.span),
                ));
                tree::Pattern::Wildcard
            }
        }
    }

    fn pattern(&mut self, pattern: &ast::Pattern) -> tree::Pattern {
        let at = span(pattern.span);
        let literal = |kind| tree::Pattern::Literal {
            binding: None,
            value: tree::Expr::new(kind, at),
        };
        match &pattern.kind {
            ast::PatternKind::Wildcard => tree::Pattern::Wildcard,
            ast::PatternKind::Binding(name) => tree::Pattern::Bind(Ident::new(name.clone(), at)),
            ast::PatternKind::Bound { name, pattern } => {
                let binding = Some(Ident::new(name.clone(), at));
                match self.pattern(pattern) {
                    tree::Pattern::Literal { value, .. } => {
                        tree::Pattern::Literal { binding, value }
                    }
                    tree::Pattern::Type { ty, .. } => tree::Pattern::Type { binding, ty },
                    _ => {
                        self.errors.push(tree::SyntaxError::new(
                            "only a literal or a type pattern can bind a name with `:`",
                            at,
                        ));
                        tree::Pattern::Wildcard
                    }
                }
            }
            ast::PatternKind::Type(ty) => tree::Pattern::Type {
                binding: None,
                ty: self.ty(ty),
            },
            ast::PatternKind::Null => literal(tree::ExprKind::Null),
            ast::PatternKind::Bool(value) => literal(tree::ExprKind::Bool(*value)),
            ast::PatternKind::Number(value) => literal(tree::ExprKind::Number(value.clone())),
            ast::PatternKind::String(value) => {
                literal(tree::ExprKind::String(vec![tree::StringPart::Text(
                    value.clone(),
                )]))
            }
            ast::PatternKind::Array(items) => {
                tree::Pattern::Array(items.iter().map(|item| self.pattern(item)).collect())
            }
            ast::PatternKind::ArrayHeadTail { head, tail } => tree::Pattern::ArrayDestructure {
                head: Ident::new(head.clone(), at),
                tail: Ident::new(tail.clone(), at),
            },
            ast::PatternKind::ObjectHeadTail { key, value, tail } => {
                tree::Pattern::ObjectDestructure {
                    key: Ident::new(key.clone(), at),
                    value: Ident::new(value.clone(), at),
                    tail: Ident::new(tail.clone(), at),
                }
            }
            ast::PatternKind::Object(fields) => tree::Pattern::Object(
                fields
                    .iter()
                    .map(|field| (field.name.clone(), self.pattern(&field.pattern)))
                    .collect(),
            ),
        }
    }

    fn type_params(&mut self, params: &[ast::TypeParam]) -> Vec<tree::TypeParam> {
        params
            .iter()
            .map(|param| tree::TypeParam {
                name: Ident::new(param.name.clone(), span(param.span)),
                bound: param.bound.as_ref().map(|bound| self.ty(bound)),
            })
            .collect()
    }

    /// The type parameters of a `var` bound to `<T>(x: T) -> …`: the tree
    /// keeps them on the function declaration.
    fn lambda_type_params(&mut self, value: &ast::Expr) -> Vec<tree::TypeParam> {
        match &value.kind {
            ast::ExprKind::Lambda(lambda) => self.type_params(&lambda.type_params),
            _ => Vec::new(),
        }
    }

    /// A dotted name: `util.Customer` names a type of an imported module,
    /// any other `T.a.b` selects field types of `T`.
    fn named_type(&self, name: &str, args: Vec<tree::TypeExpr>, at: Span) -> tree::TypeExpr {
        let segments: Vec<&str> = name.split('.').collect();
        // `Strings::Pair`, `lina::core::Strings::Pair`: the whole path.
        if segments[0].contains("::") {
            let mut offset = at.start as usize;
            let path = segments[0]
                .split("::")
                .map(|segment| {
                    let end = (offset + segment.len()).min(at.end as usize);
                    let ident = Ident::new(segment, Span::new(offset.min(end), end));
                    offset = end + 2;
                    ident
                })
                .collect();
            let mut ty = tree::TypeExpr {
                kind: tree::TypeKind::Named { path, args },
                span: at,
            };
            for field in &segments[1..] {
                ty = tree::TypeExpr {
                    kind: tree::TypeKind::Select {
                        target: Box::new(ty),
                        field: (*field).to_owned(),
                    },
                    span: at,
                };
            }
            return ty;
        }
        let qualified = segments.len() > 1 && self.imports.contains(segments[0]);
        let head = if qualified { 2 } else { 1 };
        // Each name of the path at its place in `a.b`, for messages.
        let mut offset = at.start as usize;
        let path = segments[..head]
            .iter()
            .map(|segment| {
                let end = (offset + segment.len()).min(at.end as usize);
                let ident = Ident::new(*segment, Span::new(offset.min(end), end));
                offset = end + 1;
                ident
            })
            .collect();
        let selected = segments.len() > head;
        let mut ty = tree::TypeExpr {
            kind: tree::TypeKind::Named { path, args },
            span: at,
        };
        if selected {
            for field in &segments[head..] {
                ty = tree::TypeExpr {
                    kind: tree::TypeKind::Select {
                        target: Box::new(ty),
                        field: (*field).to_owned(),
                    },
                    span: at,
                };
            }
        }
        ty
    }

    fn field_type(&mut self, field: &ast::ObjectTypeField) -> tree::FieldTypeExpr {
        let at = span(field.span);
        let (name, namespace) = match &field.key {
            ast::ObjectTypeKey::Name(name) => (Some(name.clone()), None),
            ast::ObjectTypeKey::Namespaced { prefix, name } => {
                (Some(name.clone()), Some(Ident::new(prefix.clone(), at)))
            }
            // `(String): T` is any key; the key type is not
            // checked.
            ast::ObjectTypeKey::Any | ast::ObjectTypeKey::Type(_) => (None, None),
        };
        tree::FieldTypeExpr {
            name,
            namespace,
            optional: field.optional,
            repeated: field.repeated,
            attributes: field
                .attributes
                .iter()
                .map(|attribute| self.field_type(attribute))
                .collect(),
            ty: self.ty(&field.ty),
        }
    }

    fn ty(&mut self, ty: &ast::TypeExpr) -> tree::TypeExpr {
        let at = span(ty.span);
        let named = |name: &str| tree::TypeExpr::named(name, at);
        match &ty.kind {
            ast::TypeExprKind::Any => named("Any"),
            ast::TypeExprKind::Null => named("Null"),
            ast::TypeExprKind::Boolean => named("Boolean"),
            ast::TypeExprKind::Number => named("Number"),
            ast::TypeExprKind::String => named("String"),
            ast::TypeExprKind::Date => named("Date"),
            ast::TypeExprKind::Time => named("Time"),
            ast::TypeExprKind::LocalDateTime => named("LocalDateTime"),
            ast::TypeExprKind::DateTime => named("DateTime"),
            ast::TypeExprKind::BooleanLiteral(value) => {
                literal_type(tree::ExprKind::Bool(*value), at)
            }
            ast::TypeExprKind::NumberLiteral(value) => {
                literal_type(tree::ExprKind::Number(value.clone()), at)
            }
            ast::TypeExprKind::StringLiteral(literal) => {
                let kind = self.string(literal, at);
                literal_type(kind, at)
            }
            ast::TypeExprKind::Named(name) => self.named_type(name, Vec::new(), at),
            ast::TypeExprKind::Applied { name, args } => {
                let args = args.iter().map(|arg| self.ty(arg)).collect();
                self.named_type(name, args, at)
            }
            ast::TypeExprKind::Array(item) => tree::TypeExpr {
                kind: tree::TypeKind::Named {
                    path: vec![Ident::new("Array", at)],
                    args: vec![self.ty(item)],
                },
                span: at,
            },
            ast::TypeExprKind::Object {
                fields,
                closed,
                ordered,
            } => tree::TypeExpr {
                kind: tree::TypeKind::Object {
                    fields: fields.iter().map(|field| self.field_type(field)).collect(),
                    closed: *closed,
                    ordered: *ordered,
                },
                span: at,
            },
            ast::TypeExprKind::Function { params, result } => tree::TypeExpr {
                kind: tree::TypeKind::Function {
                    params: params
                        .iter()
                        .map(|param| {
                            (
                                param
                                    .name
                                    .as_ref()
                                    .map(|name| Ident::new(name.clone(), span(param.span))),
                                self.ty(&param.ty),
                                param.optional,
                            )
                        })
                        .collect(),
                    ret: Box::new(self.ty(result)),
                },
                span: at,
            },
            ast::TypeExprKind::Union(members) => tree::TypeExpr {
                kind: tree::TypeKind::Union(members.iter().map(|member| self.ty(member)).collect()),
                span: at,
            },
            ast::TypeExprKind::Intersection(members) => tree::TypeExpr {
                kind: tree::TypeKind::Intersection(
                    members.iter().map(|member| self.ty(member)).collect(),
                ),
                span: at,
            },
            ast::TypeExprKind::Select { target, field } => tree::TypeExpr {
                kind: tree::TypeKind::Select {
                    target: Box::new(self.ty(target)),
                    field: field.clone(),
                },
                span: at,
            },
            ast::TypeExprKind::Metadata {
                ty: inner,
                metadata,
            } => tree::TypeExpr {
                kind: tree::TypeKind::WithMetadata {
                    ty: Box::new(self.ty(inner)),
                    metadata: self.boxed(metadata),
                },
                span: at,
            },
        }
    }
}

/// `firstWith` calls its criteria with the item and its index, and
/// rejects a criteria that takes the item only. Lina's `find`
/// takes `(item) -> …`, so a one-parameter lambda gets an unused index
/// parameter.
/// `xs find f` where the parser cannot tell whether `f` is a function: the
/// first item `f` accepts when it is one (`firstWith`), else the indexes
/// of the matches of `f` (the standard library's `find`). It is a call of
/// a lambda of untyped parameters, so the checker judges neither branch by
/// the operands' types.
fn find_at_run_time(input: tree::Expr, function: tree::Expr, at: Span) -> tree::ExprKind {
    let name = |text: &str| tree::Expr::new(tree::ExprKind::Name(Ident::new(text, at)), at);
    let param = |text: &str| tree::Param {
        name: Ident::new(text, at),
        annotations: Vec::new(),
        ty: None,
        default: None,
        span: at,
    };
    let call = |callee: &str| {
        tree::Expr::new(
            tree::ExprKind::Call {
                callee: Box::new(name(callee)),
                args: vec![name("$items"), name("$matcher")],
                infix: true,
            },
            at,
        )
    };
    // `typeOf($matcher) as String == "Function"`: there is no
    // `Function` type to test with `is`.
    let type_of = tree::Expr::new(
        tree::ExprKind::Call {
            callee: Box::new(name("typeOf")),
            args: vec![name("$matcher")],
            infix: false,
        },
        at,
    );
    let is_function = tree::Expr::new(
        tree::ExprKind::Binary {
            op: tree::BinaryOp::Eq,
            left: Box::new(tree::Expr::new(
                tree::ExprKind::As {
                    value: Box::new(type_of),
                    ty: Box::new(tree::TypeExpr::named("String", at)),
                    options: None,
                },
                at,
            )),
            right: Box::new(tree::Expr::new(
                tree::ExprKind::String(vec![tree::StringPart::Text("Function".to_owned())]),
                at,
            )),
        },
        at,
    );
    let dispatch = tree::Expr::new(
        tree::ExprKind::Lambda {
            type_params: Vec::new(),
            params: vec![param("$items"), param("$matcher")],
            ret: None,
            body: Box::new(tree::Expr::new(
                tree::ExprKind::If {
                    condition: Box::new(is_function),
                    then: Box::new(call("firstWith")),
                    otherwise: Box::new(call("find")),
                },
                at,
            )),
        },
        at,
    );
    tree::ExprKind::Call {
        callee: Box::new(dispatch),
        args: vec![input, function],
        infix: false,
    }
}

/// Whether `expr` is never a function, whatever its operands are: a
/// literal, an array, an object or an operator's result. Such a right
/// operand of `map` and the other functions that take one is the body of
/// an implicit lambda; a name may hold a function, so it
/// is passed as it is.
fn never_a_function(expr: &tree::Expr) -> bool {
    match &expr.kind {
        tree::ExprKind::Null
        | tree::ExprKind::Bool(_)
        | tree::ExprKind::Number(_)
        | tree::ExprKind::String(_)
        | tree::ExprKind::Temporal(_)
        | tree::ExprKind::Regex(_)
        | tree::ExprKind::Array(_)
        | tree::ExprKind::Object(_)
        | tree::ExprKind::Unary { .. }
        | tree::ExprKind::As { .. }
        | tree::ExprKind::Is { .. } => true,
        tree::ExprKind::Binary { op, .. } => !matches!(op, tree::BinaryOp::Default),
        tree::ExprKind::Group(inner) => never_a_function(inner),
        _ => false,
    }
}

/// A short literal as it is written (`0`, `"abc"`, `true`), for help texts.
fn literal_text(expr: &tree::Expr) -> Option<String> {
    let text = match &expr.kind {
        tree::ExprKind::Null => "null".to_owned(),
        tree::ExprKind::Bool(value) => value.to_string(),
        tree::ExprKind::Number(text) => text.clone(),
        tree::ExprKind::String(parts) => match parts.as_slice() {
            [] => "\"\"".to_owned(),
            [tree::StringPart::Text(text)] if !text.contains(['"', '\\', '\n', '$']) => {
                format!("\"{text}\"")
            }
            _ => return None,
        },
        tree::ExprKind::Group(inner) => return literal_text(inner),
        _ => return None,
    };
    (text.chars().count() <= 24).then_some(text)
}

fn take_index(function: &mut tree::Expr) {
    if let tree::ExprKind::Lambda { params, .. } = &mut function.kind
        && params.len() == 1
    {
        let at = params[0].span;
        params.push(tree::Param {
            name: Ident::new("$index", at),
            annotations: Vec::new(),
            ty: None,
            default: None,
            span: at,
        });
    }
}

fn literal_type(kind: tree::ExprKind, at: Span) -> tree::TypeExpr {
    tree::TypeExpr {
        kind: tree::TypeKind::Literal(Box::new(tree::Expr::new(kind, at))),
        span: at,
    }
}

/// Whether `name` is declared more than once, each time as a lambda without
/// a declared type: an overload set.
fn overloaded(vars: &[ast::VarDecl], name: &str) -> bool {
    let mut declarations = vars.iter().filter(|var| var.name == name);
    declarations.clone().count() > 1
        && declarations.all(|var| {
            var.annotation.is_none() && matches!(var.value.kind, ast::ExprKind::Lambda(_))
        })
}

/// `import M from "m"` binds the alias `M`; `import * from "m"` binds every
/// name the module exports; `import { a, b as c } from "m"` binds the names
/// listed.
fn import_directive(import: &ast::ImportDecl) -> tree::Directive {
    let import_span = span(import.span);
    let items = if import.is_wildcard() {
        tree::ImportItems::All
    } else if import.is_named() {
        tree::ImportItems::Names(
            import
                .names
                .iter()
                .map(|name| {
                    let at = span(name.span);
                    (
                        Ident::new(name.name.clone(), at),
                        name.alias.clone().map(|alias| Ident::new(alias, at)),
                    )
                })
                .collect(),
        )
    } else {
        tree::ImportItems::Module {
            alias: Some(Ident::new(import.name.clone(), import_span)),
        }
    };
    tree::Directive::Import {
        items,
        path: if import.quoted {
            module_path(&import.path, import_span)
        } else {
            tree::ModulePath {
                segments: import.path.split("::").map(str::to_owned).collect(),
                is_file: false,
                span: import_span,
            }
        },
        span: import_span,
    }
}

/// `text/csv,delimiter=";",header=false` or `application/json indent=false`
/// into a MIME type and properties, separated by commas or spaces. Lina's
/// `delimiter` is the CSV `separator` property.
/// `"./util.lina"` is a file; `"lina::core::Strings"` names a module.
fn module_path(path: &str, at: Span) -> tree::ModulePath {
    let segments: Vec<&str> = path.split("::").collect();
    let is_module = segments.len() > 1
        && segments.iter().all(|segment| {
            !segment.is_empty() && segment.chars().all(|ch| ch == '_' || ch.is_alphanumeric())
        });
    if is_module {
        tree::ModulePath {
            segments: segments.into_iter().map(str::to_owned).collect(),
            is_file: false,
            span: at,
        }
    } else {
        tree::ModulePath {
            segments: vec![path.to_owned()],
            is_file: true,
            span: at,
        }
    }
}

fn split_format(
    format: &str,
    at: Span,
    errors: &mut Vec<tree::SyntaxError>,
) -> (String, Vec<tree::Property>) {
    let mut parts = format_parts(format).into_iter();
    let mime = parts.next().unwrap_or_default();
    let properties = parts
        .filter_map(|part| {
            // `header false` or `header = false` is no pair: dropping the
            // words would write the file differently from what the line
            // says.
            let pair = part.split_once('=').filter(|(name, _)| {
                !name.is_empty()
                    && name
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
            });
            if pair.is_none() {
                errors.push(
                    tree::SyntaxError::new(
                        format!("expected a property `name=value`, found `{part}`"),
                        at,
                    )
                    .with_code("LC002")
                    .with_help("write each property as `name=value`, with no space around `=`, such as `header=false`"),
                );
            }
            let (name, value) = pair?;
            Some((name.to_owned(), value.to_owned()))
        })
        .map(|(name, value)| {
            let name = name.trim();
            let name = if name == "delimiter" {
                "separator"
            } else {
                name
            };
            let raw = value.trim();
            let quoted = raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"');
            // A quoted value takes escapes: `separator="\t"`.
            let unescaped = quoted.then(|| unescape_property(&raw[1..raw.len() - 1]));
            let value = unescaped.as_deref().unwrap_or(raw);
            let value = match value {
                "true" if !quoted => tree::ExprKind::Bool(true),
                "false" if !quoted => tree::ExprKind::Bool(false),
                number
                    if !quoted
                        && !number.is_empty()
                        && number.parse::<f64>().is_ok()
                        && number
                            .chars()
                            .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '-') =>
                {
                    tree::ExprKind::Number(number.to_owned())
                }
                other => tree::ExprKind::String(vec![tree::StringPart::Text(other.to_owned())]),
            };
            tree::Property {
                name: Ident::new(name, at),
                value: tree::Expr::new(value, at),
            }
        })
        .collect();
    (mime, properties)
}

/// Splits a format text at commas and spaces outside double quotes.
/// The escapes of a quoted format property value.
fn unescape_property(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push_str("\\u");
                        out.push_str(&hex);
                    }
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn format_parts(format: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for ch in format.chars() {
        if escaped {
            escaped = false;
            current.push(ch);
            continue;
        }
        match ch {
            '\\' if quoted => {
                escaped = true;
                current.push(ch);
            }
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            ',' | ' ' | '\t' if !quoted => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// The end of a `${…}` interpolation starting at `start`: the offset of
/// its closing `}`, skipping nested braces, strings and templates.
fn template_expr_end(template: &str, start: usize) -> Option<usize> {
    let bytes = template.as_bytes();
    let mut depth = 0usize;
    let mut cursor = start;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'{' => depth += 1,
            b'}' if depth == 0 => return Some(cursor),
            b'}' => depth -= 1,
            quote @ (b'"' | b'\'' | b'`') => {
                cursor = quoted_end(template, cursor, quote)?;
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

/// The end of a `$(…)` interpolation starting at `start`: the offset of
/// its closing `)`, skipping nested parentheses and strings.
fn paren_expr_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut cursor = start;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(cursor),
            b')' => depth -= 1,
            quote @ (b'"' | b'\'' | b'`') => {
                cursor = quoted_end(text, cursor, quote)?;
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

/// The offset of the quote that closes the string opened at `start`.
fn quoted_end(template: &str, start: usize, quote: u8) -> Option<usize> {
    let bytes = template.as_bytes();
    let mut cursor = start + 1;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\\' => cursor += 1,
            b'$' if quote == b'`' && bytes.get(cursor + 1) == Some(&b'{') => {
                cursor = template_expr_end(template, cursor + 2)?;
            }
            b'$' if bytes.get(cursor + 1) == Some(&b'(') => {
                cursor = paren_expr_end(template, cursor + 2)?;
            }
            byte if byte == quote => return Some(cursor),
            _ => {}
        }
        cursor += 1;
    }
    None
}

/// Interpolation snippets are parsed on their own; point their spans at
/// the template so errors land somewhere sensible.
fn relocate(expr: &mut tree::Expr, at: Span) {
    expr.span = at;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_transforms_to_calls() {
        let parsed = parse("---\npayload map ((item) -> item.name) ++ [1]");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let body = parsed.module.body.unwrap();
        let tree::ExprKind::Call { callee, .. } = &body.kind else {
            panic!("{body:?}");
        };
        assert!(
            matches!(&callee.kind, tree::ExprKind::Name(name) if name.name == "map" || name.name == "++")
        );
    }

    #[test]
    fn lowers_metadata_to_the_shared_tree() {
        let parsed = parse("---\n(\"v\" <~ {a: 1}).^a");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let body = parsed.module.body.unwrap();
        let tree::ExprKind::Select {
            target, selector, ..
        } = &body.kind
        else {
            panic!("{body:?}");
        };
        assert_eq!(selector, &tree::Selector::Metadata(Some("a".to_owned())));
        assert!(matches!(target.kind, tree::ExprKind::Metadata { .. }));
    }

    #[test]
    fn lowers_output_properties() {
        let parsed = parse("output application/json indent=false\n---\n1");
        let tree::Directive::Output {
            mime, properties, ..
        } = &parsed.module.directives[0]
        else {
            panic!("{:?}", parsed.module.directives);
        };
        assert_eq!(mime, "application/json");
        assert_eq!(properties[0].name.name, "indent");
        assert_eq!(properties[0].value.kind, tree::ExprKind::Bool(false));
        let parsed = parse("output text/csv,delimiter=\";\",header=false\n---\n1");
        let tree::Directive::Output { properties, .. } = &parsed.module.directives[0] else {
            panic!();
        };
        assert_eq!(properties.len(), 2);
        assert_eq!(properties[0].name.name, "separator");
    }

    #[test]
    fn keeps_escaped_interpolations_and_nests_templates() {
        let parsed = parse("---\n`a \\${x} ${`b ${1 + 1}`} ${\"}\"}`");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let tree::ExprKind::String(parts) = &parsed.module.body.unwrap().kind else {
            panic!();
        };
        assert_eq!(parts[0], tree::StringPart::Text("a ${x} ".to_owned()));
        let tree::StringPart::Interpolation(inner) = &parts[1] else {
            panic!("{parts:?}");
        };
        assert!(matches!(&inner.kind, tree::ExprKind::String(inner) if inner.len() == 2));
        assert_eq!(parts.len(), 4);
    }

    #[test]
    fn parses_a_fallback_after_an_update() {
        for source in [
            "---\n{x: 1} with {a: 1} ?? 2",
            "---\nnull with {a: 1} default 2",
        ] {
            let parsed = parse(source);
            assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
        }
    }

    #[test]
    fn lowers_do_blocks() {
        let parsed = parse(
            "---\ndo {\n  var x = 1\n  var f = (n) -> if (n == 0) x else f(n - 1)\n  var g: Number = 2\n  type T = Number\n  ---\n  f(3)\n}",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let tree::ExprKind::Do { directives, .. } = &parsed.module.body.unwrap().kind else {
            panic!();
        };
        // A local function can call itself, so a lambda becomes a `fun`.
        assert!(matches!(directives[0], tree::Directive::Type(_)));
        assert!(matches!(directives[1], tree::Directive::Var(_)));
        assert!(matches!(directives[2], tree::Directive::Fun(_)));
        assert!(matches!(directives[3], tree::Directive::Var(_)));
    }

    #[test]
    fn lowers_is_similar_items_and_head_tail_patterns() {
        let parsed = parse(
            "---\n[1 is Number, 1 ~= \"1\", (2) if true, match ([1]) { [h, ...t] -> h, {(k): v, ...r} -> k }]",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let tree::ExprKind::Array(items) = &parsed.module.body.unwrap().kind else {
            panic!();
        };
        let value = |index: usize| match &items[index] {
            tree::ArrayItem::Value(value) => value.kind.clone(),
            other => panic!("{other:?}"),
        };
        assert!(matches!(value(0), tree::ExprKind::Is { .. }));
        assert!(matches!(
            value(1),
            tree::ExprKind::Binary {
                op: tree::BinaryOp::Similar,
                ..
            }
        ));
        assert!(matches!(items[2], tree::ArrayItem::Conditional { .. }));
        let tree::ExprKind::Match { cases, .. } = value(3) else {
            panic!();
        };
        assert!(matches!(
            cases[0].pattern,
            tree::Pattern::ArrayDestructure { .. }
        ));
        assert!(matches!(
            cases[1].pattern,
            tree::Pattern::ObjectDestructure { .. }
        ));
    }

    #[test]
    fn lowers_dotted_type_names_by_the_imports() {
        let parsed = parse(
            "import util from \"./util.lina\"\ntype A = util.Customer\ntype B = User.address.city\ntype C = util.Customer.id\nvar f = <T>(x: T) -> x\n---\n1",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let types: Vec<&tree::TypeDecl> = parsed
            .module
            .directives
            .iter()
            .filter_map(|directive| match directive {
                tree::Directive::Type(decl) => Some(decl),
                _ => None,
            })
            .collect();
        // An import alias qualifies the name.
        assert!(matches!(
            &types[0].ty.kind,
            tree::TypeKind::Named { path, .. } if path.len() == 2
        ));
        // Any other dotted name selects field types.
        let tree::TypeKind::Select { target, field } = &types[1].ty.kind else {
            panic!("{:?}", types[1].ty);
        };
        assert_eq!(field, "city");
        assert!(matches!(&target.kind, tree::TypeKind::Select { field, .. } if field == "address"));
        let tree::TypeKind::Select { target, field } = &types[2].ty.kind else {
            panic!("{:?}", types[2].ty);
        };
        assert_eq!(field, "id");
        assert!(matches!(&target.kind, tree::TypeKind::Named { path, .. } if path.len() == 2));
        // A var keeps the type parameters of its lambda.
        let var = parsed
            .module
            .directives
            .iter()
            .find_map(|directive| match directive {
                tree::Directive::Var(var) => Some(var),
                _ => None,
            })
            .unwrap();
        assert_eq!(var.type_params.len(), 1);
    }

    #[test]
    fn parses_template_interpolations() {
        let parsed = parse("---\n`id=${payload.id}!`");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let tree::ExprKind::String(parts) = &parsed.module.body.unwrap().kind else {
            panic!();
        };
        assert_eq!(parts.len(), 3);
    }

    fn body(source: &str) -> tree::Expr {
        let parsed = parse(source);
        assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
        parsed.module.body.unwrap()
    }

    /// The parameter names of the lambda an infix call or transform passes.
    fn implicit_params(source: &str) -> Option<Vec<String>> {
        let tree::ExprKind::Call { args, .. } = body(source).kind else {
            panic!("{source}");
        };
        match &args[1].kind {
            tree::ExprKind::Lambda { params, .. } => {
                Some(params.iter().map(|param| param.name.name.clone()).collect())
            }
            _ => None,
        }
    }

    #[test]
    fn wraps_operands_that_use_dollars_in_implicit_lambdas() {
        let two = Some(vec!["$".to_owned(), "$$".to_owned()]);
        let three = Some(vec!["$".to_owned(), "$$".to_owned(), "$$$".to_owned()]);
        assert_eq!(implicit_params("payload map $.name"), two);
        assert_eq!(implicit_params("payload map { n: $.name, i: $$ }"), two);
        assert_eq!(implicit_params("payload map upper($.name)"), two);
        assert_eq!(implicit_params("payload map \"$($.name)!\""), two);
        assert_eq!(implicit_params("[1] reduce ($$ + $)"), two);
        assert_eq!(implicit_params("payload mapObject ($$): $"), three);
        assert_eq!(implicit_params("payload pluck $$"), three);
        assert_eq!(implicit_params("1 then $ + 1"), Some(vec!["$".to_owned()]));
        // A name is passed as it is.
        assert_eq!(implicit_params("var f = (x) -> x\n---\n[1] map f"), None);
        assert_eq!(
            implicit_params("[1] map (x) -> x"),
            Some(vec!["x".to_owned()])
        );
        // A function of the script that takes a function there.
        assert_eq!(
            implicit_params(
                "var by = (xs, f: (Number) -> Number) -> xs map (x) -> f(x)\n---\n[1] by $ * 2"
            ),
            Some(vec!["$".to_owned()])
        );
        // A function that takes no function there passes the value.
        assert_eq!(
            implicit_params("var by = (xs, n) -> n\n---\n[1] by $"),
            None
        );
    }

    #[test]
    fn rejects_constant_operands_of_transforms() {
        for source in [
            "---\n[1, 2] map 5",
            "---\n[1] filter true",
            "---\n[1] groupBy \"abc\"",
            "---\n[1] orderBy -1",
            "---\n[[1]] flatMap [2]",
            "---\n[1] map (1 + 2)",
            "---\nnull onNull \"n/a\"",
            "---\nnull orElse 0",
            "---\nnull orElseTry [1]",
        ] {
            let parsed = parse(source);
            let codes: Vec<_> = parsed.errors.iter().map(tree::SyntaxError::code).collect();
            assert_eq!(codes, ["LC024"], "{source}");
        }
        let parsed = parse("---\n[1, 2] map 5");
        assert_eq!(
            parsed.errors[0].help.as_deref(),
            Some(
                "write a function, `xs map (x) -> 5`, for the same result every time, or use `$`, as in `xs map $.name`"
            )
        );
        // A fallback is a function without parameters.
        assert_eq!(
            parse("---\nnull onNull 5").errors[0].help.as_deref(),
            Some("write a function without parameters, `x onNull () -> 5`")
        );
        // `with` takes its replacement text as it is.
        assert!(
            parse("---\n\"a-b\" replace \"-\" with \"+\"")
                .errors
                .is_empty()
        );
    }

    #[test]
    fn tests_filter_selectors_with_dollars_directly() {
        let tree::ExprKind::Select { selector, .. } = body("payload[?($.a > 1)]").kind else {
            panic!();
        };
        let tree::Selector::Filter(condition) = selector else {
            panic!("{selector:?}");
        };
        assert!(matches!(condition.kind, tree::ExprKind::Binary { .. }));
    }

    #[test]
    fn lowers_interpolations_in_quoted_strings() {
        let tree::ExprKind::String(parts) =
            body("var n = 1\n---\n\"n=$n, $(n + 1), \\$5, $\"").kind
        else {
            panic!();
        };
        let interpolations = parts
            .iter()
            .filter(|part| matches!(part, tree::StringPart::Interpolation(_)))
            .count();
        assert_eq!(interpolations, 3);
        assert!(parts.contains(&tree::StringPart::Text(", $5, ".to_owned())));
        let tree::ExprKind::String(parts) = body("'plain \\$(x)'").kind else {
            panic!();
        };
        assert_eq!(parts, vec![tree::StringPart::Text("plain $(x)".to_owned())]);
    }

    #[test]
    fn lowers_temporal_literals_and_qualified_names() {
        assert_eq!(
            body("|P1D|").kind,
            tree::ExprKind::Temporal("P1D".to_owned())
        );
        assert!(!parse("|2023-02-29|").errors.is_empty());
        let tree::ExprKind::Call { callee, .. } = body("lina::core::Strings::camelize(\"a\")").kind
        else {
            panic!();
        };
        assert!(matches!(&callee.kind, tree::ExprKind::Qualified { path } if path.len() == 4));
    }

    /// Found by the `formatter` fuzzer: lowering copied both operands of
    /// every binary operator, so a chain of n operators copied O(n²)
    /// nodes and `1 + 1 + …` at the parser's depth limit took a third of
    /// a second, seconds in a fuzzing build.
    #[test]
    fn lowers_long_operator_chains_in_linear_time() {
        let source = format!("---\n1{}", " + 1".repeat(1990));
        let started = std::time::Instant::now();
        for _ in 0..10 {
            let parsed = parse(&source);
            assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}
