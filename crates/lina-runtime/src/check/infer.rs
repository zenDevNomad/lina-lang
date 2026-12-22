//! The checker: infers the static type of every expression of a module
//! and reports the calls, operators and declarations that cannot work.
//!
//! Types come from literals, declared types, builtin signatures (see
//! [`super::signature`]), lambdas and user functions. Whatever the checker
//! cannot follow is `Any`, which fits everywhere: analysis must never reject
//! a valid script it does not understand (decision D6).

// Allowed: nesting counters that go up and down in pairs, and indexes into
// overload lists this module built.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;

use lina_tree as tree;
use lina_tree::Span;
use lina_value::{FunctionType, Number, ObjectType, ParamType, Type, Value};

use super::types::{
    self, Bindings, Fit, Mode, bind, display, fits, is_known, members, non_null, substitute, union,
};
use super::{Diagnostic, NameInfo, Resolver};
use crate::error::ErrorKind;
use crate::registry::{BuiltinId, registry};

/// A static type and whether it comes from declared types (`typed`): a
/// mismatch in typed code is an error, elsewhere a warning.
#[derive(Clone, Debug)]
pub(crate) struct Ty {
    pub ty: Type,
    pub typed: bool,
}

impl Ty {
    fn new(ty: Type, typed: bool) -> Ty {
        Ty { ty, typed }
    }

    fn any() -> Ty {
        Ty::new(Type::Any, false)
    }

    fn of(ty: Type) -> Ty {
        Ty::new(ty, false)
    }
}

/// Segments from leaf to root. A quoted name can itself contain dots.
type FieldPath = smallvec::SmallVec<[String; 2]>;
type Facts = HashMap<FieldPath, Ty>;

#[derive(Clone, Debug)]
struct Local {
    ty: Ty,
    /// How many frames of narrowing facts there were when the name was
    /// bound: the earlier ones are about an outer binding it shadows.
    facts: usize,
}

#[derive(Clone)]
enum Cached {
    Running,
    Done(Ty),
}

/// One `fun` overload of the module.
struct FunInfo<'m> {
    decl: &'m tree::FunDecl,
    signature: FunctionType,
    result: Option<Cached>,
}

pub(crate) struct Checker<'m, 'r> {
    resolver: &'r dyn Resolver,
    module: &'m tree::Module,
    scopes: Vec<HashMap<String, Local>>,
    /// The bodies of the `do` blocks that import, innermost last.
    import_blocks: Vec<Span>,
    /// Narrowed types of names and field paths (`payload.a` after `payload.a
    /// != null`), innermost last.
    facts: Vec<Facts>,
    vars: HashMap<&'m str, (&'m tree::VarDecl, Option<Cached>)>,
    funs: HashMap<String, Vec<FunInfo<'m>>>,
    /// While positive, diagnostics are dropped (types computed twice).
    quiet: usize,
    /// Argument types already inferred for the call being checked, so
    /// that nested operators are not inferred again.
    inferred_args: Vec<(Span, Ty)>,
    depth: usize,
    pub diagnostics: Vec<Diagnostic>,
    reported: HashMap<Span, smallvec::SmallVec<[usize; 1]>>,
}

/// How deeply expressions nest before the checker stops looking (`Any`).
const MAX_DEPTH: usize = 200;

impl<'m, 'r> Checker<'m, 'r> {
    pub(crate) fn new(module: &'m tree::Module, resolver: &'r dyn Resolver) -> Checker<'m, 'r> {
        let mut checker = Checker {
            resolver,
            module,
            scopes: Vec::new(),
            import_blocks: Vec::new(),
            facts: Vec::new(),
            vars: HashMap::new(),
            funs: HashMap::new(),
            quiet: 0,
            inferred_args: Vec::new(),
            depth: 0,
            diagnostics: Vec::new(),
            reported: HashMap::new(),
        };
        for directive in &module.directives {
            if let tree::Directive::Var(var) = directive {
                checker.vars.entry(&var.name.name).or_insert((var, None));
            } else if let tree::Directive::Fun(fun) = directive {
                let signature = checker.fun_signature(fun);
                checker
                    .funs
                    .entry(fun.name.name.clone())
                    .or_default()
                    .push(FunInfo {
                        decl: fun,
                        signature,
                        result: None,
                    });
            }
        }
        checker
    }

    /// Checks every declaration and the body.
    pub(crate) fn check(&mut self) {
        let module = self.module;
        for directive in &module.directives {
            match directive {
                tree::Directive::Var(var) => {
                    self.global_var(&var.name.name);
                }
                tree::Directive::Fun(fun) => {
                    let name = fun.name.name.clone();
                    let count = self.funs.get(&name).map_or(0, Vec::len);
                    for index in 0..count {
                        self.fun_result(&name, index);
                    }
                }
                _ => {}
            }
        }
        if let Some(body) = &module.body {
            self.infer(body);
        }
    }

    fn report(&mut self, code: &'static str, message: String, span: Span, typed: bool) {
        if self.quiet > 0 {
            return;
        }
        let here = self.reported.entry(span).or_default();
        if here.iter().any(|&i| self.diagnostics[i].message == message) {
            return;
        }
        here.push(self.diagnostics.len());
        self.diagnostics.push(Diagnostic {
            code,
            message,
            span,
            typed,
        });
    }

    // ---- scopes ----

    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop(&mut self) {
        self.scopes.pop();
    }

    fn bind_local(&mut self, name: &str, ty: Ty) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.to_owned(),
                Local {
                    ty,
                    facts: self.facts.len(),
                },
            );
        }
    }

    fn local(&self, name: &str) -> Option<&Local> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn fact(&self, path: &FieldPath) -> Option<Ty> {
        // `x != null` says nothing about an inner `x` that shadows it.
        let root = path.last()?;
        let bound = self.local(root).map_or(0, |local| local.facts);
        self.facts[bound.min(self.facts.len())..]
            .iter()
            .rev()
            .find_map(|facts| facts.get(path))
            .cloned()
    }

    /// A declared type; a union as written is normalized as the checker's
    /// own unions are, so `Number | 2` is `Number`.
    fn declared(&self, ty: &tree::TypeExpr) -> Type {
        match self.resolver.type_of(ty) {
            Type::Union(members) => union(members),
            ty => ty,
        }
    }

    /// Runs `f` with module-level scope only, as a module `fun` body sees it.
    fn at_module_level<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let scopes = std::mem::take(&mut self.scopes);
        let facts = std::mem::take(&mut self.facts);
        let result = f(self);
        self.scopes = scopes;
        self.facts = facts;
        result
    }

    // ---- declarations ----

    fn fun_signature(&self, fun: &tree::FunDecl) -> FunctionType {
        FunctionType {
            params: fun
                .params
                .iter()
                .map(|param| ParamType {
                    name: Some(param.name.name.as_str().into()),
                    value: param.ty.as_ref().map_or(Type::Any, |ty| self.declared(ty)),
                    optional: param.default.is_some(),
                })
                .collect(),
            result: fun.ret.as_ref().map(|ty| Box::new(self.declared(ty))),
        }
    }

    fn global_var(&mut self, name: &str) -> Ty {
        let Some((var, cached)) = self.vars.get_mut(name) else {
            return Ty::any();
        };
        match cached {
            Some(Cached::Done(ty)) => return ty.clone(),
            Some(Cached::Running) => return Ty::any(),
            None => *cached = Some(Cached::Running),
        }
        let var = *var;
        let ty = self.at_module_level(|checker| checker.var_value(var));
        self.vars
            .insert(&var.name.name, (var, Some(Cached::Done(ty.clone()))));
        ty
    }

    /// The type of a `var`: its declared type, checked against the value.
    fn var_value(&mut self, var: &tree::VarDecl) -> Ty {
        let value = self.infer(&var.value);
        match &var.ty {
            Some(declared) => {
                let declared = self.declared(declared);
                self.check_declared(&value, &declared, var.value.span, "the variable");
                Ty::new(declared, true)
            }
            None => value,
        }
    }

    /// A declared `var` or return type is checked, not coerced.
    fn check_declared(&mut self, value: &Ty, declared: &Type, span: Span, what: &str) {
        // A path to the failing item or field is more useful than the
        // complete types of both containers.
        if let Some(misfit) = super::types::declared_misfits(&value.ty, declared)
            .into_iter()
            .find(|misfit| {
                // For a single field show both object types side by side.
                misfit.missing.is_none()
                    && (misfit.path.contains('.') || misfit.path.starts_with('['))
            })
        {
            let message = format!(
                "expected `{}` at `{}` of {what}, got `{}`",
                display(&misfit.expected),
                misfit.path,
                display(&misfit.got)
            );
            self.report("LC017", message, span, true);
            return;
        }
        if fits(&value.ty, declared, Mode::Exact) != Fit::No {
            return;
        }
        let message = format!(
            "expected `{}` for {what}, got `{}`",
            display(declared),
            display(&value.ty)
        );
        self.report("LC017", message, span, true);
    }

    /// The result type of overload `index` of a module `fun`: declared, or
    /// inferred from its body (which is checked once, here).
    fn fun_result(&mut self, name: &str, index: usize) -> Ty {
        let Some(info) = self
            .funs
            .get(name)
            .and_then(|overloads| overloads.get(index))
        else {
            return Ty::any();
        };
        match &info.result {
            Some(Cached::Done(ty)) => return ty.clone(),
            Some(Cached::Running) => {
                return match &info.signature.result {
                    Some(result) => Ty::new((**result).clone(), true),
                    None => Ty::any(),
                };
            }
            None => {}
        }
        let decl = info.decl;
        let signature = info.signature.clone();
        self.set_fun_result(name, index, Cached::Running);
        let result = self.at_module_level(|checker| {
            checker.push();
            for (param, declared) in decl.params.iter().zip(&signature.params) {
                if let Some(default) = &param.default {
                    checker.infer(default);
                }
                let typed = param.ty.is_some();
                checker.bind_local(&param.name.name, Ty::new(declared.value.clone(), typed));
            }
            let body = checker.infer(&decl.body);
            checker.pop();
            match &signature.result {
                Some(declared) => {
                    checker.check_declared(&body, declared, decl.body.span, "the function result");
                    Ty::new((**declared).clone(), true)
                }
                None => body,
            }
        });
        self.set_fun_result(name, index, Cached::Done(result.clone()));
        result
    }

    fn set_fun_result(&mut self, name: &str, index: usize, state: Cached) {
        if let Some(info) = self
            .funs
            .get_mut(name)
            .and_then(|overloads| overloads.get_mut(index))
        {
            info.result = Some(state);
        }
    }

    // ---- expressions ----

    pub(crate) fn infer(&mut self, expr: &tree::Expr) -> Ty {
        self.infer_with(expr, None)
    }

    fn infer_with(&mut self, expr: &tree::Expr, branches: Option<&mut (Facts, Facts)>) -> Ty {
        if self.depth > MAX_DEPTH || crate::compile::compile_stops_now() {
            return Ty::any();
        }
        self.depth += 1;
        let ty = stacker::maybe_grow(64 * 1024, 1024 * 1024, || self.infer_kind(expr, branches));
        self.depth -= 1;
        super::record::note(self.module, expr.span, &ty.ty, self.quiet > 0);
        ty
    }

    fn infer_kind(&mut self, expr: &tree::Expr, branches: Option<&mut (Facts, Facts)>) -> Ty {
        let span = expr.span;
        if !self.facts.is_empty()
            && let Some(path) = path_of(expr)
            && let Some(fact) = self.fact(&path)
        {
            // Still check the parts of the path (index expressions).
            return fact;
        }
        match &expr.kind {
            tree::ExprKind::Null => Ty::of(Type::Null),
            tree::ExprKind::Group(inner) => self.infer(inner),
            tree::ExprKind::Bool(value) => Ty::of(Type::Literal(Value::Bool(*value))),
            tree::ExprKind::Number(text) => match Number::parse(text) {
                // A negative zero shows as written: `-0`.
                Some(number) if number.is_zero() && text.starts_with('-') => Ty::of(Type::Literal(
                    Value::Number(Number::with_source_text(number, text)),
                )),
                Some(number) => Ty::of(Type::Literal(Value::Number(number))),
                None => Ty::of(Type::Number),
            },
            tree::ExprKind::String(parts) => {
                let mut text = String::new();
                let mut literal = true;
                let mut typed = false;
                for part in parts {
                    match part {
                        tree::StringPart::Text(part) => text.push_str(part),
                        tree::StringPart::Interpolation(expr) => {
                            literal = false;
                            let part = self.infer(expr);
                            typed |= part.typed;
                        }
                    }
                }
                if literal {
                    Ty::of(Type::Literal(Value::string(text)))
                } else {
                    Ty::new(Type::String, typed)
                }
            }
            // A date or time literal is a literal like any other: its
            // checks are warnings (3.5.1).
            tree::ExprKind::Temporal(text) => match crate::coerce::parse_temporal_literal(text) {
                // Periods are kept: date and time periods add to different
                // values.
                Some(value @ Value::Period(_)) => Ty::of(Type::Literal(value)),
                Some(value) => Ty::of(types::widen(&types::of_value(&value))),
                None => Ty::any(),
            },
            tree::ExprKind::Regex(_) => Ty::of(Type::Regex),
            tree::ExprKind::Name(ident) => self.name(&ident.name),
            tree::ExprKind::Qualified { path } => match self
                .resolver
                .resolve_qualified(path, self.import_blocks.last().copied())
            {
                NameInfo::Const(value) => Ty::of(types::of_value(&value)),
                NameInfo::TypeValue(ty) => Ty::of(Type::Type(Box::new((*ty).clone()))),
                _ => Ty::any(),
            },
            tree::ExprKind::Array(items) => {
                let mut item_types = Vec::new();
                let mut typed = false;
                for item in items {
                    match item {
                        tree::ArrayItem::Value(value) => {
                            let ty = self.infer(value);
                            typed |= ty.typed;
                            item_types.push(ty.ty);
                        }
                        tree::ArrayItem::Conditional { value, condition } => {
                            self.infer(condition);
                            let ty = self.infer(value);
                            typed |= ty.typed;
                            item_types.push(ty.ty);
                        }
                    }
                }
                Ty::new(bounded(Type::Array(Box::new(union(item_types)))), typed)
            }
            tree::ExprKind::Object(members) => self.object(members),
            tree::ExprKind::Unary { op, operand } => {
                match op {
                    tree::UnaryOp::Not => {
                        let operand_ty = if let Some(out) = branches {
                            let ty = self.infer_with(operand, Some(out));
                            std::mem::swap(&mut out.0, &mut out.1);
                            ty
                        } else {
                            self.infer(operand)
                        };
                        self.check_boolean(&operand_ty, operand.span, "the operand of `!`");
                        Ty::new(Type::Boolean, operand_ty.typed)
                    }
                    tree::UnaryOp::Neg => {
                        let operand_ty = self.infer(operand);
                        let ty = match &operand_ty.ty {
                            Type::Literal(value) => match &crate::ops::negate(value) {
                                // A negated zero shows as written: `-0`.
                                Ok(Value::Number(result))
                                    if result.is_zero()
                                        && let tree::ExprKind::Number(text) = &operand.kind =>
                                {
                                    Type::Literal(Value::Number(Number::with_source_text(
                                        result.clone(),
                                        &format!("-{text}"),
                                    )))
                                }
                                Ok(result) => types::of_value(result),
                                Err(_) => {
                                    // Text is not negated: `-"3"` fails.
                                    if matches!(value, Value::String(_) | Value::Bool(_)) {
                                        self.report(
                                            "LC017",
                                            format!(
                                                "`-` cannot be applied to `{}`: it takes a Number or a Period",
                                                display(&operand_ty.ty)
                                            ),
                                            span,
                                            operand_ty.typed,
                                        );
                                    }
                                    Type::Any
                                }
                            },
                            // Literals count as their kind: `-$` on items
                            // of `42 | -3` negates numbers.
                            ty if types::is_known(ty)
                                && members(ty).iter().all(|member| {
                                    matches!(&*types::widen(member).resolved(), Type::Number)
                                }) =>
                            {
                                Type::Number
                            }
                            ty => {
                                // Text is not negated: `-"3"` fails.
                                if types::is_known(ty)
                                    && members(ty).iter().all(|member| {
                                        matches!(
                                            &*types::widen(member).resolved(),
                                            Type::String | Type::Boolean
                                        )
                                    })
                                {
                                    self.report(
                                        "LC017",
                                        format!(
                                            "`-` cannot be applied to `{}`: it takes a Number or a Period",
                                            display(ty)
                                        ),
                                        span,
                                        operand_ty.typed,
                                    );
                                }
                                Type::Any
                            }
                        };
                        Ty::new(ty, operand_ty.typed)
                    }
                }
            }
            tree::ExprKind::Binary { op, left, right } => {
                self.binary(*op, left, right, span, branches)
            }
            tree::ExprKind::Call { callee, args, .. } => self.call(callee, args, span),
            tree::ExprKind::Lambda {
                params, ret, body, ..
            } => self.lambda(params, ret.as_deref(), body, None, false).0,
            tree::ExprKind::If {
                condition,
                then,
                otherwise,
            } => self.conditional(condition, then, otherwise),
            tree::ExprKind::Match { value, cases } => self.match_cases(value, cases),
            tree::ExprKind::Do { directives, body } => self.block(directives, body),
            tree::ExprKind::Select {
                target,
                selector,
                modifier,
            } => self.select(target, selector, *modifier, span),
            tree::ExprKind::Update { target, cases } => {
                let target = self.infer(target);
                for case in cases {
                    self.push();
                    // `$` is the value at the path, also inside an
                    // implicit lambda's `$`.
                    self.bind_local("$", Ty::any());
                    if let Some(binding) = &case.binding {
                        self.bind_local(&binding.name, Ty::any());
                    }
                    if let Some(binding) = &case.index_binding {
                        self.bind_local(&binding.name, Ty::of(Type::Number));
                    }
                    for step in &case.path {
                        match step {
                            tree::UpdatePathStep::Index(expr)
                            | tree::UpdatePathStep::Filter(expr) => {
                                self.with_dollar(Ty::any(), Ty::any(), |checker| {
                                    checker.infer(expr);
                                });
                            }
                            _ => {}
                        }
                    }
                    if let Some(condition) = &case.condition {
                        self.infer(condition);
                    }
                    self.infer(&case.value);
                    self.pop();
                }
                Ty::new(Type::Any, target.typed)
            }
            tree::ExprKind::As { value, ty, options } => {
                self.infer(value);
                if let Some(options) = options {
                    self.infer(options);
                    // Extra keys are legal metadata. Warn only about
                    // likely misspellings of conversion options.
                    if let tree::ExprKind::Object(fields) = &options.kind {
                        for field in fields {
                            if let tree::ObjectMember::Field { key, .. } = field
                                && let tree::KeyName::Static(name) = &key.name
                                && key.namespace.is_none()
                                && let Some(suggested) = crate::coerce::similar_option(name)
                            {
                                self.report(
                                    "LC019",
                                    format!("`{name}` is metadata only. Did you mean the `as` option `{suggested}`?"),
                                    key.span,
                                    false,
                                );
                            }
                        }
                    }
                }
                let declared = self.declared(ty);
                Ty::new(declared, true)
            }
            tree::ExprKind::Is { value, ty } => {
                let current = self.infer(value);
                if let Some((yes, no)) = branches
                    && let Some(path) = path_of(value)
                {
                    let (inside, outside) = split_by(&current.ty, &self.declared(ty));
                    yes.insert(path.clone(), Ty::new(inside, current.typed));
                    no.insert(path, Ty::new(outside, current.typed));
                }
                Ty::new(Type::Boolean, current.typed)
            }
            tree::ExprKind::Metadata { value, metadata } => {
                let value = self.infer(value);
                self.infer(metadata);
                value
            }
            tree::ExprKind::Type(ty) => Ty::of(Type::Type(Box::new(self.declared(ty)))),
            tree::ExprKind::With { target, updates } => {
                let target = self.infer(target);
                for (_, value) in updates {
                    self.infer(value);
                }
                Ty::new(Type::Any, target.typed)
            }
            tree::ExprKind::Error => Ty::any(),
        }
    }

    fn name(&mut self, name: &str) -> Ty {
        if let Some(local) = self.local(name) {
            return local.ty.clone();
        }
        match self
            .resolver
            .resolve_global(name, self.import_blocks.last().copied())
        {
            NameInfo::GlobalVar => self.global_var(name),
            NameInfo::GlobalFun => match self.funs.get(name) {
                Some(overloads) if overloads.len() == 1 => {
                    Ty::of(Type::Function(overloads[0].signature.clone()))
                }
                _ => Ty::of(Type::Function(FunctionType {
                    params: Vec::new(),
                    result: None,
                })),
            },
            NameInfo::Input(Some(ty)) => Ty::new((*ty).clone(), true),
            NameInfo::Const(value) => Ty::of(types::of_value(&value)),
            NameInfo::TypeValue(ty) => Ty::of(Type::Type(Box::new((*ty).clone()))),
            NameInfo::Namespace => Ty::of(Type::Namespace),
            // A builtin value can dispatch each call to a different
            // overload. In particular, upper accepts both String and Null.
            NameInfo::Builtin(id) => match registry().get(id).signatures() {
                // Overloads of different arities have no one parameter list.
                signatures
                    if signatures.is_empty()
                        || signatures.iter().any(|signature| {
                            signature.params.len() != signatures[0].params.len()
                                || signature.params.iter().filter(|p| p.optional).count()
                                    != signatures[0].params.iter().filter(|p| p.optional).count()
                        }) =>
                {
                    Ty::of(Type::Function(FunctionType {
                        params: Vec::new(),
                        result: None,
                    }))
                }
                signatures => Ty::of(Type::Function(FunctionType {
                    params: signatures[0]
                        .params
                        .iter()
                        .enumerate()
                        .map(|(index, param)| ParamType {
                            name: Some(param.name.as_str().into()),
                            value: union(signatures.iter().map(|sig| sig.params[index].ty.clone())),
                            optional: param.optional,
                        })
                        .collect(),
                    result: Some(Box::new(union(
                        signatures.iter().map(|signature| signature.result.clone()),
                    ))),
                })),
            },
            NameInfo::ModuleFun(signatures) => match &signatures[..] {
                [signature] => Ty::of(Type::Function(signature.clone())),
                _ => Ty::any(),
            },
            NameInfo::Input(None) | NameInfo::Other => Ty::any(),
        }
    }

    fn object(&mut self, object_members: &[tree::ObjectMember]) -> Ty {
        let mut fields = Vec::new();
        let mut closed = true;
        let mut typed = false;
        for member in object_members {
            match member {
                tree::ObjectMember::Field {
                    key,
                    value,
                    condition,
                } => {
                    if let Some(condition) = condition {
                        self.infer(condition);
                    }
                    match &key.name {
                        tree::KeyName::Static(_) => {}
                        tree::KeyName::Dynamic(expr) => {
                            self.infer(expr);
                        }
                        tree::KeyName::Interpolated(parts) => {
                            for part in parts {
                                if let tree::StringPart::Interpolation(expr) = part {
                                    self.infer(expr);
                                }
                            }
                        }
                    }
                    for attribute in &key.attributes {
                        if let tree::ObjectMember::Field { value, .. } = attribute {
                            self.infer(value);
                        }
                    }
                    let value = self.infer(value);
                    typed |= value.typed;
                    match &key.name {
                        tree::KeyName::Static(name) if key.namespace.is_none() => {
                            fields.push(types::field(name, value.ty, condition.is_some()));
                        }
                        _ => closed = false,
                    }
                }
                tree::ObjectMember::Spread { value, condition } => {
                    if let Some(condition) = condition {
                        self.infer(condition);
                    }
                    let spread = self.infer(value);
                    typed |= spread.typed;
                    closed = false;
                }
            }
        }
        if !closed {
            fields.clear();
        }
        Ty::new(
            bounded(Type::Object(ObjectType {
                fields: fields.into(),
                closed,
                ordered: false,
            })),
            typed,
        )
    }

    // ---- conditions and narrowing ----

    /// Infer the condition and record what must be true in either branch.
    fn condition(&mut self, expr: &tree::Expr) -> (Ty, (Facts, Facts)) {
        let mut branches = Default::default();
        let ty = self.infer_with(expr, Some(&mut branches));
        (ty, branches)
    }

    /// The caller can reuse the guard when extending a chain. Empty
    /// frames would force field paths to be built even without a guard.
    fn under<T>(&mut self, facts: Facts, f: impl FnOnce(&mut Self) -> T) -> (T, Facts) {
        if facts.is_empty() {
            return (f(self), facts);
        }
        self.facts.push(facts);
        let result = f(self);
        (result, self.facts.pop().unwrap_or_default())
    }

    /// The parser associates logical operators to the left. Walk that
    /// spine in source order so the first guard is still checked on long
    /// chains. The nested operands keep the usual inference depth limit.
    fn logical(
        &mut self,
        op: tree::BinaryOp,
        mut left: &tree::Expr,
        right: &tree::Expr,
        branches: Option<&mut (Facts, Facts)>,
    ) -> Ty {
        use tree::BinaryOp::{And, Or};
        let mut inner = Vec::new();
        while let tree::ExprKind::Binary {
            op: op @ (And | Or),
            left: head,
            right,
        } = &left.kind
        {
            if crate::compile::compile_stops() {
                return Ty::any();
            }
            inner.push((*op, &**right, Some(left.span)));
            left = head;
        }
        let (first, mut facts) = self.condition(left);
        self.check_boolean(&first, left.span, "an operand of `&&` or `||`");
        let mut typed = first.typed;
        for (op, operand, span) in inner.into_iter().rev().chain([(op, right, None)]) {
            if crate::compile::compile_stops_now() {
                return Ty::any();
            }
            let and = op == And;
            let guard = if and { facts.0 } else { facts.1 };
            let mut next = (Facts::new(), Facts::new());
            let need_facts = span.is_some() || branches.is_some();
            let (ty, mut known) = self.under(guard, |c| {
                c.infer_with(operand, need_facts.then_some(&mut next))
            });
            self.check_boolean(&ty, operand.span, "an operand of `&&` or `||`");
            typed |= ty.typed;
            if let Some(span) = span {
                super::record::note(self.module, span, &Type::Boolean, self.quiet > 0);
            }
            // Only the true branch of AND, or the false branch of OR,
            // establishes both operands' facts. The right side refines
            // earlier facts about the same path.
            facts = if and {
                known.extend(next.0);
                (known, Facts::new())
            } else {
                known.extend(next.1);
                (Facts::new(), known)
            };
        }
        if let Some(out) = branches {
            *out = facts;
        }
        Ty::new(Type::Boolean, typed)
    }

    fn conditional(
        &mut self,
        condition: &tree::Expr,
        then: &tree::Expr,
        otherwise: &tree::Expr,
    ) -> Ty {
        let (condition_ty, (then_facts, else_facts)) = self.condition(condition);
        self.check_boolean(&condition_ty, condition.span, "the condition");
        let (then_ty, _) = self.under(then_facts, |c| c.infer(then));
        let (else_ty, _) = self.under(else_facts, |c| c.infer(otherwise));
        let typed = then_ty.typed || else_ty.typed || condition_ty.typed;
        // The branch a literal condition selects is the only one the
        // checker takes.
        if let tree::ExprKind::Bool(taken) = condition.kind {
            return Ty::new(if taken { then_ty.ty } else { else_ty.ty }, typed);
        }
        Ty::new(union([then_ty.ty, else_ty.ty]), typed)
    }

    fn match_cases(&mut self, value: &tree::Expr, cases: &[tree::MatchCase]) -> Ty {
        let scrutinee = self.infer(value);
        let path = path_of(value);
        let mut remaining = scrutinee.ty.clone();
        let mut results = Vec::new();
        let mut typed = scrutinee.typed;
        // A case every value matches: `_`, `else` or a bare binding.
        let mut catch_all = false;
        // `[head, ...tail]` takes the arrays that are not empty, and `[]`
        // the empty one: both together take every array.
        let (mut non_empty_arrays, mut empty_array) = (false, false);
        for case in cases {
            self.push();
            let mut narrowed: Option<Type> = None;
            let mut covered: Option<Type> = None;
            // A guard's pattern binds as it does alone, but the case neither
            // covers its values nor catches every value.
            let (pattern, guard) = match &case.pattern {
                tree::Pattern::Guard { pattern, condition } => (&**pattern, Some(condition)),
                pattern => (pattern, None),
            };
            let catches_before = catch_all;
            match pattern {
                tree::Pattern::Literal { binding, value } => {
                    let literal = self.infer(value);
                    if let Some(binding) = binding {
                        self.bind_local(&binding.name, literal.clone());
                    }
                    if types::is_null(&literal.ty) {
                        covered = Some(Type::Null);
                    } else if matches!(literal.ty, Type::Literal(_)) {
                        // A literal covers its value, so
                        // cases for "open" and "closed" cover `"open" |
                        // "closed"`, and `true` and `false` cover Boolean.
                        if matches!(literal.ty, Type::Literal(Value::Bool(_))) {
                            remaining = expand_booleans(&remaining);
                        }
                        covered = Some(literal.ty.clone());
                    }
                }
                tree::Pattern::Type { binding, ty } => {
                    let tested = self.declared(ty);
                    let (inside, _) = split_by(&remaining, &tested);
                    if let Some(binding) = binding {
                        self.bind_local(&binding.name, Ty::new(inside.clone(), scrutinee.typed));
                    }
                    narrowed = Some(inside);
                    covered = Some(tested);
                }
                tree::Pattern::Regex { binding, regex } => {
                    self.infer(regex);
                    if let Some(binding) = binding {
                        let groups = Type::Array(Box::new(Type::String));
                        self.bind_local(&binding.name, Ty::of(groups));
                    }
                }
                // Lowering nests no guard in a guard.
                tree::Pattern::Guard { .. } => {}
                tree::Pattern::ArrayDestructure { head, tail } => {
                    non_empty_arrays = true;
                    let item = item_type(&remaining);
                    self.bind_local(&head.name, Ty::new(item.clone(), scrutinee.typed));
                    self.bind_local(
                        &tail.name,
                        Ty::new(Type::Array(Box::new(item)), scrutinee.typed),
                    );
                }
                tree::Pattern::ObjectDestructure { key, value, tail } => {
                    self.bind_local(&key.name, Ty::of(Type::Key));
                    self.bind_local(&value.name, Ty::any());
                    self.bind_local(&tail.name, Ty::of(Type::Object(ObjectType::default())));
                }
                tree::Pattern::Bind(ident) => {
                    self.bind_local(&ident.name, Ty::new(remaining.clone(), scrutinee.typed));
                    narrowed = Some(remaining.clone());
                    catch_all = true;
                }
                tree::Pattern::Array(items) if items.is_empty() => empty_array = true,
                tree::Pattern::Array(_) | tree::Pattern::Object(_) => {
                    self.bind_pattern(pattern, &remaining, scrutinee.typed);
                }
                tree::Pattern::Wildcard | tree::Pattern::Else => catch_all = true,
            }
            let mut facts = HashMap::new();
            if let (Some(path), Some(narrowed)) = (&path, &narrowed) {
                facts.insert(path.clone(), Ty::new(narrowed.clone(), scrutinee.typed));
            }
            let (body, _) = self.under(facts, |c| {
                if let Some(guard) = guard {
                    c.infer(guard);
                    catch_all = catches_before;
                    covered = None;
                }
                c.infer(&case.body)
            });
            self.pop();
            typed |= body.typed;
            results.push(body.ty);
            if non_empty_arrays && empty_array {
                covered = Some(Type::Array(Box::new(Type::Any)));
            }
            if let Some(covered) = covered {
                remaining = split_by(&remaining, &covered).1;
            }
        }
        // Values of a known type that no case takes fail the run; say so
        // before it runs. A warning, as the cases may be all the values the
        // script ever sees.
        if !catch_all && is_known(&remaining) && !matches!(&*remaining.resolved(), Type::Nothing) {
            self.report(
                "LC023",
                format!(
                    "this match does not cover every value: no case matches `{}`, and such a value fails the run",
                    display(&remaining)
                ),
                value.span,
                false,
            );
        }
        Ty::new(union(results), typed)
    }

    /// The bindings of a Lina structural pattern.
    fn bind_pattern(&mut self, pattern: &tree::Pattern, ty: &Type, typed: bool) {
        match pattern {
            tree::Pattern::Bind(ident) => self.bind_local(&ident.name, Ty::new(ty.clone(), typed)),
            tree::Pattern::Array(items) => {
                let item = item_type(ty);
                for item_pattern in items {
                    self.bind_pattern(item_pattern, &item, typed);
                }
            }
            tree::Pattern::Object(fields) => {
                for (name, field_pattern) in fields {
                    let field = field_type(ty, name).unwrap_or(Type::Any);
                    self.bind_pattern(field_pattern, &field, typed);
                }
            }
            tree::Pattern::Literal { value, .. } => {
                self.infer(value);
            }
            _ => {}
        }
    }

    fn block(&mut self, directives: &[tree::Directive], body: &tree::Expr) -> Ty {
        let imports = directives
            .iter()
            .any(|directive| matches!(directive, tree::Directive::Import { .. }));
        if imports {
            self.import_blocks.push(body.span);
        }
        self.push();
        // Local functions are visible in the whole block.
        let funs: Vec<&tree::FunDecl> = directives
            .iter()
            .filter_map(|directive| match directive {
                tree::Directive::Fun(fun) => Some(fun),
                _ => None,
            })
            .collect();
        // An overloaded local `fun` has no single signature.
        let mut counts = HashMap::with_capacity(funs.len());
        for fun in &funs {
            *counts.entry(fun.name.name.as_str()).or_insert(0usize) += 1;
        }
        let overloaded = |name: &str| counts.get(name).is_some_and(|&n| n > 1);
        for fun in &funs {
            let ty = if overloaded(&fun.name.name) {
                Type::Any
            } else {
                Type::Function(self.fun_signature(fun))
            };
            self.bind_local(&fun.name.name, Ty::of(ty));
        }
        let mut funs_checked = false;
        for directive in directives {
            match directive {
                tree::Directive::Var(var) => {
                    let ty = self.var_value(var);
                    self.bind_local(&var.name.name, ty);
                }
                tree::Directive::Fun(_) if !funs_checked => {
                    funs_checked = true;
                    for fun in &funs {
                        let mut signature = self.fun_signature(fun);
                        let result = self.local_fun_body(fun, &signature);
                        if signature.result.is_none() {
                            signature.result = Some(Box::new(result.ty));
                        }
                        if !overloaded(&fun.name.name) {
                            self.bind_local(&fun.name.name, Ty::of(Type::Function(signature)));
                        }
                    }
                }
                _ => {}
            }
        }
        let result = self.infer(body);
        self.pop();
        if imports {
            self.import_blocks.pop();
        }
        result
    }

    fn local_fun_body(&mut self, fun: &tree::FunDecl, signature: &FunctionType) -> Ty {
        self.push();
        for (param, declared) in fun.params.iter().zip(&signature.params) {
            if let Some(default) = &param.default {
                self.infer(default);
            }
            let typed = param.ty.is_some();
            self.bind_local(&param.name.name, Ty::new(declared.value.clone(), typed));
        }
        let body = self.infer(&fun.body);
        self.pop();
        match &signature.result {
            Some(declared) => {
                self.check_declared(&body, declared, fun.body.span, "the function result");
                Ty::new((**declared).clone(), true)
            }
            None => body,
        }
    }

    /// Runs `f` with `$` and `$$` bound, as in filter selectors.
    fn with_dollar<T>(&mut self, item: Ty, key: Ty, f: impl FnOnce(&mut Self) -> T) -> T {
        self.push();
        self.bind_local("$", item);
        self.bind_local("$$", key);
        let result = f(self);
        self.pop();
        result
    }

    // ---- lambdas ----

    /// Infers a lambda; `expected` gives the types of untyped parameters.
    /// Returns the lambda's function type and its body's type.
    fn lambda(
        &mut self,
        params: &[tree::Param],
        ret: Option<&tree::TypeExpr>,
        body: &tree::Expr,
        expected: Option<&FunctionType>,
        typed_context: bool,
    ) -> (Ty, Ty) {
        self.push();
        let mut param_types = Vec::new();
        let mut typed = false;
        for (index, param) in params.iter().enumerate() {
            if let Some(default) = &param.default {
                self.infer(default);
            }
            let (ty, param_typed) = match &param.ty {
                Some(ty) => (self.declared(ty), true),
                None => (
                    expected
                        .and_then(|expected| expected.params.get(index))
                        .map_or(Type::Any, |param| param.value.clone()),
                    typed_context,
                ),
            };
            typed |= param_typed;
            self.bind_local(&param.name.name, Ty::new(ty.clone(), param_typed));
            param_types.push(ParamType {
                name: Some(param.name.name.as_str().into()),
                value: ty,
                optional: param.default.is_some(),
            });
        }
        let body_ty = self.infer(body);
        self.pop();
        let result = match ret {
            Some(ret) => {
                let declared = self.declared(ret);
                self.check_declared(&body_ty, &declared, body.span, "the lambda result");
                Ty::new(declared, true)
            }
            None => body_ty,
        };
        (
            Ty::new(
                Type::Function(FunctionType {
                    params: param_types,
                    result: Some(Box::new(result.ty.clone())),
                }),
                typed || result.typed,
            ),
            result,
        )
    }

    // ---- operators ----

    fn binary(
        &mut self,
        op: tree::BinaryOp,
        left: &tree::Expr,
        right: &tree::Expr,
        span: Span,
        branches: Option<&mut (Facts, Facts)>,
    ) -> Ty {
        match op {
            tree::BinaryOp::And | tree::BinaryOp::Or => {
                return self.logical(op, left, right, branches);
            }
            tree::BinaryOp::Default => {
                let left_ty = self.infer(left);
                let right_ty = self.infer(right);
                return Ty::new(
                    union([non_null(&left_ty.ty), right_ty.ty]),
                    left_ty.typed || right_ty.typed,
                );
            }
            _ => {}
        }
        let left_ty = self.infer(left);
        let right_ty = self.infer(right);
        let typed = left_ty.typed || right_ty.typed;
        match op {
            tree::BinaryOp::Add
            | tree::BinaryOp::Sub
            | tree::BinaryOp::Mul
            | tree::BinaryOp::Div => {
                // `|2024-02-29| + |PT36H|` is folded too, and fails when it
                // runs.
                let constant = |expr: &tree::Expr| {
                    literal_expr(expr) || matches!(expr.kind, tree::ExprKind::Temporal(_))
                };
                let folded = constant(left) && constant(right);
                self.arithmetic(op, &left_ty, &right_ty, span, folded)
            }
            tree::BinaryOp::Lt
            | tree::BinaryOp::LtEq
            | tree::BinaryOp::Gt
            | tree::BinaryOp::GtEq => {
                self.comparison(op, &left_ty, &right_ty, span);
                Ty::new(Type::Boolean, typed)
            }
            tree::BinaryOp::Eq | tree::BinaryOp::NotEq => {
                if let Some((yes, no)) = branches {
                    let (subject, current, other) = if matches!(right.kind, tree::ExprKind::Null) {
                        (left, left_ty, right)
                    } else {
                        (right, right_ty, left)
                    };
                    if matches!(other.kind, tree::ExprKind::Null)
                        && let Some(path) = path_of(subject)
                    {
                        let (present, absent) = if op == tree::BinaryOp::NotEq {
                            (yes, no)
                        } else {
                            (no, yes)
                        };
                        present.insert(path.clone(), Ty::new(non_null(&current.ty), current.typed));
                        absent.insert(path, Ty::new(Type::Null, current.typed));
                    }
                }
                Ty::new(Type::Boolean, typed)
            }
            _ => Ty::new(Type::Boolean, typed),
        }
    }

    /// A condition or logical operand whose type is known and has no
    /// Boolean in it: `if ("true")` fails, as only a Boolean is one.
    fn check_boolean(&mut self, ty: &Ty, span: Span, what: &str) {
        if !types::is_known(&ty.ty) {
            return;
        }
        let members = members(&ty.ty);
        let never_boolean = members.iter().all(|member| match &*member.resolved() {
            Type::Literal(value) => !matches!(value, Value::Bool(_) | Value::Null),
            Type::String
            | Type::Number
            | Type::Date
            | Type::DateTime
            | Type::LocalDateTime
            | Type::Time
            | Type::LocalTime
            | Type::Period
            | Type::Array(_)
            | Type::Object(_) => true,
            _ => false,
        });
        if never_boolean {
            self.report(
                "LC017",
                format!("{what} must be a Boolean, got `{}`", display(&ty.ty)),
                span,
                ty.typed,
            );
        }
    }

    /// `<`, `<=`, `>` and `>=` on operand types whose values never compare:
    /// each pair of representative values runs through the runtime's
    /// comparison, so `"10" > 9` is reported. Pairs with null are left to
    /// the run, as a nullable operand is often guarded.
    fn comparison(&mut self, op: tree::BinaryOp, left: &Ty, right: &Ty, span: Span) {
        let left_members = members(&left.ty);
        let right_members = members(&right.ty);
        if left_members.len() * right_members.len() > 64 {
            return;
        }
        for left_member in &left_members {
            for right_member in &right_members {
                let (Some(a), Some(b)) = (sample(left_member), sample(right_member)) else {
                    continue;
                };
                if a.is_null() || b.is_null() {
                    continue;
                }
                if crate::ops::compare(&a, &b).is_err() {
                    // Periods, Arrays and Objects never compare, even with
                    // their own kind: `|P1D| < |P2D|` fails.
                    let reason = if a.kind() == b.kind() {
                        format!("{} values have no order", a.type_name())
                    } else {
                        "they have different types".to_owned()
                    };
                    self.report(
                        "LC017",
                        format!(
                            "`{}` cannot compare `{}` with `{}`: {reason}",
                            op.symbol(),
                            display(left_member),
                            display(right_member)
                        ),
                        span,
                        left.typed || right.typed,
                    );
                    return;
                }
            }
        }
    }

    /// Arithmetic on the members of both operand types: each pair of
    /// representative values runs through the runtime's operator, so the
    /// checker accepts exactly what the runtime accepts.
    /// `folded`: both operands are literals, which the compiler folds and
    /// reports itself.
    fn arithmetic(
        &mut self,
        op: tree::BinaryOp,
        left: &Ty,
        right: &Ty,
        span: Span,
        folded: bool,
    ) -> Ty {
        let typed = left.typed || right.typed;
        let left_members = members(&left.ty);
        let right_members = members(&right.ty);
        if left_members.len() * right_members.len() > 64 {
            return Ty::new(Type::Any, typed);
        }
        let mut results = Vec::new();
        for left_member in &left_members {
            for right_member in &right_members {
                let (Some(a), Some(b)) = (sample(left_member), sample(right_member)) else {
                    results.push(Type::Any);
                    continue;
                };
                match crate::ops::evaluate(op, &a, &b) {
                    Ok(value) => {
                        let both_literal = matches!(left_member, Type::Literal(_))
                            && matches!(right_member, Type::Literal(_));
                        let ty = types::of_value(&value);
                        results.push(if both_literal { ty } else { types::widen(&ty) });
                    }
                    Err(error) if matches!(error.kind, ErrorKind::Type | ErrorKind::Coercion) => {
                        let message = if left_members.len() > 1 || right_members.len() > 1 {
                            format!(
                                "`{}` cannot be applied to `{}` and `{}`: it fails for `{}` and `{}`",
                                op.symbol(),
                                display(&left.ty),
                                display(&right.ty),
                                display(left_member),
                                display(right_member)
                            )
                        } else if op == tree::BinaryOp::Div {
                            match (a.plain(), b.plain()) {
                                (Value::Number(_), _) => format!(
                                    "division requires a Number on the right, found `{}`",
                                    display(right_member)
                                ),
                                (_, Value::Number(_)) => format!(
                                    "division requires a Number on the left, found `{}`",
                                    display(left_member)
                                ),
                                _ => format!(
                                    "division requires two numbers, found `{}` and `{}`",
                                    display(left_member),
                                    display(right_member)
                                ),
                            }
                        } else {
                            format!(
                                "`{}` cannot be applied to `{}` and `{}`",
                                op.symbol(),
                                display(left_member),
                                display(right_member)
                            )
                        };
                        // Constant + and - fail at run time, where `default`
                        // and `try` can catch them.
                        let constants =
                            folded && matches!(op, tree::BinaryOp::Add | tree::BinaryOp::Sub);
                        self.report("LC017", message, span, typed && !constants);
                        return Ty::new(Type::Any, typed);
                    }
                    Err(_) => results.push(Type::Any),
                }
            }
        }
        Ty::new(union(results), typed)
    }

    // ---- calls ----

    fn call(&mut self, callee: &tree::Expr, args: &[tree::Expr], span: Span) -> Ty {
        match &callee.kind {
            tree::ExprKind::Name(ident) => {
                if let Some(local) = self.local(&ident.name).cloned() {
                    return self.call_value(&local.ty, args, &ident.name, span);
                }
                match self
                    .resolver
                    .resolve_global(&ident.name, self.import_blocks.last().copied())
                {
                    NameInfo::Builtin(id) => self.builtin_call(id, args, span),
                    NameInfo::GlobalFun => self.fun_call(&ident.name, args, span),
                    NameInfo::ModuleFun(signatures) => {
                        self.module_fun_call(&ident.name, &signatures, args, span)
                    }
                    NameInfo::GlobalVar => {
                        let ty = self.global_var(&ident.name);
                        self.call_value(&ty, args, &ident.name, span)
                    }
                    _ => {
                        self.infer_args(args);
                        Ty::any()
                    }
                }
            }
            tree::ExprKind::Qualified { path } => match self
                .resolver
                .resolve_qualified(path, self.import_blocks.last().copied())
            {
                NameInfo::Builtin(id) => self.builtin_call(id, args, span),
                NameInfo::ModuleFun(signatures) => {
                    let name = path.last().map_or("", |ident| ident.name.as_str());
                    self.module_fun_call(name, &signatures, args, span)
                }
                _ => {
                    self.infer_args(args);
                    Ty::any()
                }
            },
            _ => {
                let callee_ty = self.infer(callee);
                self.call_value(&callee_ty, args, "", span)
            }
        }
    }

    fn infer_args(&mut self, args: &[tree::Expr]) -> Vec<Ty> {
        args.iter().map(|arg| self.infer_arg(arg)).collect()
    }

    /// The type of an argument, inferred once.
    fn infer_arg(&mut self, arg: &tree::Expr) -> Ty {
        match self
            .inferred_args
            .iter()
            .position(|(span, _)| *span == arg.span)
        {
            Some(index) => self.inferred_args.remove(index).1,
            None => self.infer(arg),
        }
    }

    /// A call of a function value: a lambda in a variable or a local `fun`.
    fn call_value(&mut self, callee: &Ty, args: &[tree::Expr], name: &str, span: Span) -> Ty {
        let Type::Function(function) = &*callee.ty.resolved() else {
            self.infer_args(args);
            return Ty::any();
        };
        let function = function.clone();
        if function.params.is_empty() && function.result.is_none() {
            self.infer_args(args);
            return Ty::any();
        }
        let arg_types = self.infer_args(args);
        let required = function
            .params
            .iter()
            .filter(|param| !param.optional)
            .count();
        if args.len() < required || args.len() > function.params.len() {
            let takes = if required == function.params.len() {
                crate::message::plural(required, "argument")
            } else {
                format!("{required} to {} arguments", function.params.len())
            };
            let callee = if name.is_empty() {
                "the function".to_owned()
            } else {
                format!("`{name}`")
            };
            self.report(
                "LC018",
                format!("{callee} takes {takes}, but was called with {}", args.len()),
                span,
                true,
            );
            return Ty::any();
        }
        self.check_user_args(
            name,
            std::slice::from_ref(&function),
            args,
            &arg_types,
            span,
        );
        let typed = arg_types.iter().any(|arg| arg.typed);
        match &function.result {
            Some(result) => Ty::new(
                instantiate(&function, &arg_types, result),
                typed || callee.typed,
            ),
            None => Ty::any(),
        }
    }

    fn fun_call(&mut self, name: &str, args: &[tree::Expr], span: Span) -> Ty {
        let signatures: Vec<FunctionType> = self
            .funs
            .get(name)
            .map(|overloads| {
                overloads
                    .iter()
                    .map(|info| info.signature.clone())
                    .collect()
            })
            .unwrap_or_default();
        match self.overload_call(name, &signatures, args, span) {
            Some((index, typed, arg_types)) => {
                let mut result = self.fun_result(name, index);
                result.ty = instantiate(&signatures[index], &arg_types, &result.ty);
                result.typed |= typed;
                result
            }
            None => Ty::any(),
        }
    }

    /// A call of a function another module declares. Its
    /// arguments are checked against the declared parameter types; the
    /// result is the declared result type.
    fn module_fun_call(
        &mut self,
        name: &str,
        signatures: &[FunctionType],
        args: &[tree::Expr],
        span: Span,
    ) -> Ty {
        match self.overload_call(name, signatures, args, span) {
            Some((index, typed, arg_types)) => match &signatures[index].result {
                Some(result) => Ty::new(instantiate(&signatures[index], &arg_types, result), true),
                None => Ty::new(Type::Any, typed),
            },
            None => Ty::any(),
        }
    }

    /// Checks a call of a declared function with the given overloads.
    /// Returns the chosen overload and whether an argument is typed.
    fn overload_call(
        &mut self,
        name: &str,
        signatures: &[FunctionType],
        args: &[tree::Expr],
        span: Span,
    ) -> Option<(usize, bool, Vec<Ty>)> {
        if signatures.is_empty() {
            self.infer_args(args);
            return None;
        }
        let arg_types: Vec<Ty> = args
            .iter()
            .enumerate()
            .map(|(index, arg)| match &arg.kind {
                tree::ExprKind::Lambda {
                    params, ret, body, ..
                } => {
                    let expected = signatures.iter().find_map(|signature| {
                        match signature
                            .params
                            .get(index)
                            .map(|param| param.value.resolved())
                        {
                            Some(ty) => match &*ty {
                                Type::Function(function) => Some(function.clone()),
                                _ => None,
                            },
                            None => None,
                        }
                    });
                    self.lambda(params, ret.as_deref(), body, expected.as_ref(), false)
                        .0
                }
                _ => self.infer(arg),
            })
            .collect();
        let arity: Vec<usize> = signatures
            .iter()
            .enumerate()
            .filter(|(_, signature)| {
                let required = signature
                    .params
                    .iter()
                    .filter(|param| !param.optional)
                    .count();
                required <= args.len() && args.len() <= signature.params.len()
            })
            .map(|(index, _)| index)
            .collect();
        if arity.is_empty() {
            let expected = signatures
                .iter()
                .map(|signature| signature.params.len().to_string())
                .collect::<Vec<_>>()
                .join(" or ");
            self.report(
                "LC018",
                format!(
                    "`{name}` takes {expected} {}, but was called with {}",
                    if expected == "1" {
                        "argument"
                    } else {
                        "arguments"
                    },
                    args.len()
                ),
                span,
                true,
            );
            return None;
        }
        let candidates: Vec<FunctionType> = arity
            .iter()
            .map(|index| signatures[*index].clone())
            .collect();
        let chosen = self.check_user_args(name, &candidates, args, &arg_types, span);
        let typed = arg_types.iter().any(|arg| arg.typed);
        chosen.map(|position| (arity[position], typed, arg_types))
    }

    /// Checks arguments against the declared parameter types of user
    /// functions (the runtime coerces arguments as `as` would). Returns the
    /// overload that takes them.
    fn check_user_args(
        &mut self,
        name: &str,
        candidates: &[FunctionType],
        args: &[tree::Expr],
        arg_types: &[Ty],
        span: Span,
    ) -> Option<usize> {
        let fit_of = |candidate: &FunctionType, types: &[Type]| {
            candidate
                .params
                .iter()
                .zip(types)
                .map(|(param, arg)| fits(arg, &param.value, Mode::Argument))
                .fold(Fit::Yes, |all, fit| match (all, fit) {
                    (Fit::No, _) | (_, Fit::No) => Fit::No,
                    (Fit::Maybe, _) | (_, Fit::Maybe) => Fit::Maybe,
                    _ => Fit::Yes,
                })
        };
        let types: Vec<Type> = arg_types.iter().map(|arg| arg.ty.clone()).collect();
        if let Some(position) = candidates
            .iter()
            .position(|candidate| fit_of(candidate, &types) == Fit::Yes)
            .or_else(|| {
                candidates
                    .iter()
                    .position(|candidate| fit_of(candidate, &types) != Fit::No)
            })
        {
            return Some(position);
        }
        // With one signature, diagnose the first argument that actually fails.
        // A failure elsewhere would reject every split of an unrelated union.
        if candidates.len() == 1 {
            for (index, (param, arg)) in candidates[0].params.iter().zip(&types).enumerate() {
                if fits(arg, &param.value, Mode::Argument) == Fit::No {
                    let misfit = types::misfits(arg, &param.value, Mode::Argument);
                    let got = if misfit.is_empty() {
                        arg.clone()
                    } else {
                        union(misfit)
                    };
                    self.report(
                        "LC017",
                        format!(
                            "expected `{}`, got `{}`",
                            display(&param.value),
                            display(&got)
                        ),
                        args[index].span,
                        true,
                    );
                    return None;
                }
            }
        }
        // A union argument fits when each of its members fits an overload.
        let unions: Vec<usize> = types
            .iter()
            .enumerate()
            .filter(|(_, ty)| members(ty).len() > 1)
            .map(|(index, _)| index)
            .collect();
        if let [index] = unions[..] {
            let mut failed = false;
            let mut first = None;
            let mut split = types.clone();
            for member in members(&types[index]) {
                split[index] = member;
                match candidates
                    .iter()
                    .position(|candidate| fit_of(candidate, &split) != Fit::No)
                {
                    Some(position) => {
                        first.get_or_insert(position);
                    }
                    None => {
                        failed = true;
                        break;
                    }
                }
            }
            if !failed {
                return first;
            }
        }
        self.report(
            "LC017",
            format!(
                "`{name}` cannot take {}",
                crate::message::listed(
                    &types
                        .iter()
                        .map(|ty| format!("`{}`", display(ty)))
                        .collect::<Vec<_>>()
                )
            ),
            span,
            true,
        );
        None
    }

    fn builtin_call(&mut self, id: BuiltinId, args: &[tree::Expr], span: Span) -> Ty {
        let builtin = registry().get(id);
        if args.len() < builtin.min_args || args.len() > builtin.max_args {
            self.infer_args(args);
            let expected = if builtin.min_args == builtin.max_args {
                builtin.min_args.to_string()
            } else {
                format!("{} to {}", builtin.min_args, builtin.max_args)
            };
            self.report(
                "LC018",
                format!(
                    "`{}` takes {expected} {}, but was called with {}",
                    builtin.name,
                    if expected == "1" {
                        "argument"
                    } else {
                        "arguments"
                    },
                    args.len()
                ),
                span,
                true,
            );
            return Ty::any();
        }
        let candidates: Vec<&super::signature::Signature> = builtin
            .signatures()
            .iter()
            .filter(|signature| {
                signature.required() <= args.len() && args.len() <= signature.params.len()
            })
            .collect();
        if candidates.is_empty() {
            self.infer_args(args);
            return Ty::any();
        }
        // Arguments other than lambdas first: they bind the type variables
        // the lambdas' parameters get.
        let mut arg_types: Vec<Option<Ty>> = args
            .iter()
            .map(|arg| match arg.kind {
                tree::ExprKind::Lambda { .. } => None,
                _ => Some(self.infer_arg(arg)),
            })
            .collect();
        let typed = arg_types.iter().flatten().any(|arg| arg.typed);
        let evaluate = |types: &[Option<Type>], candidate: &super::signature::Signature| {
            let mut bindings = Bindings::new();
            for (param, arg) in candidate.params.iter().zip(types) {
                if let Some(arg) = arg {
                    bind(&param.ty, arg, &mut bindings);
                }
            }
            let mut fit = Fit::Yes;
            for (index, (param, arg)) in candidate.params.iter().zip(types).enumerate() {
                let expected = substitute(&param.ty, &bindings);
                let param = checked_param(&param.ty, &candidate.params, types);
                let arg_fit = match arg {
                    Some(arg) if accepts_function(&param) => {
                        if function_fits(arg, &param) {
                            Fit::Yes
                        } else {
                            Fit::No
                        }
                    }
                    Some(arg) => fits(arg, &expected, Mode::Coerce),
                    None => {
                        if accepts_function(&param) && lambda_fits(&args[index], &param) {
                            Fit::Yes
                        } else {
                            Fit::No
                        }
                    }
                };
                fit = match (fit, arg_fit) {
                    (Fit::No, _) | (_, Fit::No) => Fit::No,
                    (Fit::Maybe, _) | (_, Fit::Maybe) => Fit::Maybe,
                    _ => Fit::Yes,
                };
            }
            (fit, bindings)
        };
        let types: Vec<Option<Type>> = arg_types
            .iter()
            .map(|arg| arg.as_ref().map(|arg| arg.ty.clone()))
            .collect();
        let fits_of: Vec<(Fit, Bindings)> = candidates
            .iter()
            .map(|candidate| evaluate(&types, candidate))
            .collect();
        let pick = fits_of
            .iter()
            .position(|(fit, _)| *fit == Fit::Yes)
            .or_else(|| fits_of.iter().position(|(fit, _)| *fit == Fit::Maybe));
        let Some(pick) = pick else {
            return self.builtin_misfit(
                builtin.name,
                &candidates,
                args,
                &mut arg_types,
                &types,
                span,
                typed,
            );
        };
        let candidate = candidates[pick];
        let mut bindings = fits_of[pick].1.clone();
        self.builtin_lambdas(
            builtin.name,
            candidate,
            args,
            &mut arg_types,
            &mut bindings,
            typed,
        );
        // The builtin supplies these values, so the callback must accept
        // them. This applies equally to a named function and a lambda.
        for ((param, arg), expr) in candidate.params.iter().zip(&arg_types).zip(args) {
            let Some(arg) = arg else { continue };
            let Type::Function(given) = &*arg.ty.resolved() else {
                continue;
            };
            let Some(expected) = function_of(&param.ty) else {
                continue;
            };
            for (index, (sends, accepts)) in expected.params.iter().zip(&given.params).enumerate() {
                let sent = substitute(&sends.value, &bindings);
                if fits(&sent, &accepts.value, Mode::Argument) == Fit::No {
                    self.report(
                        "LC017",
                        format!(
                            "{} passes {} to callback parameter {}, which expects {}",
                            builtin.name,
                            display(&sent),
                            index + 1,
                            display(&accepts.value)
                        ),
                        expr.span,
                        true,
                    );
                    break;
                }
            }
        }
        let mut result = substitute(&candidate.result, &bindings);
        // Several overloads may apply to arguments that are not exactly
        // known; the result is known only when they agree.
        if fits_of[pick].0 == Fit::Maybe {
            let agree = candidates
                .iter()
                .zip(&fits_of)
                .all(|(other, (fit, other_bindings))| {
                    *fit == Fit::No || substitute(&other.result, other_bindings) == result
                });
            if !agree {
                result = Type::Any;
            }
        }
        let typed = typed || arg_types.iter().flatten().any(|arg| arg.typed);
        Ty::new(result, typed)
    }

    /// Infers the lambda arguments of a builtin call against the chosen
    /// overload, binding the type variables of their results.
    fn builtin_lambdas(
        &mut self,
        name: &str,
        candidate: &super::signature::Signature,
        args: &[tree::Expr],
        arg_types: &mut [Option<Ty>],
        bindings: &mut Bindings,
        typed: bool,
    ) {
        for (index, arg) in args.iter().enumerate() {
            let tree::ExprKind::Lambda {
                params, ret, body, ..
            } = &arg.kind
            else {
                continue;
            };
            let expected = candidate
                .params
                .get(index)
                .and_then(|param| function_of(&param.ty))
                .map(
                    |function| match substitute(&Type::Function(function), bindings) {
                        Type::Function(function) => function,
                        _ => FunctionType {
                            params: Vec::new(),
                            result: None,
                        },
                    },
                );
            let (ty, result) = self.lambda(params, ret.as_deref(), body, expected.as_ref(), typed);
            if let Some(expected) = &expected
                && let Some(expected_result) = &expected.result
            {
                // The declared function type before substitution binds R.
                if let Some(original) = candidate
                    .params
                    .get(index)
                    .and_then(|param| function_of(&param.ty))
                    && let Some(original_result) = &original.result
                {
                    bind(original_result, &result.ty, bindings);
                }
                if types::is_known(expected_result)
                    && fits(&result.ty, expected_result, Mode::Coerce) == Fit::No
                {
                    self.report(
                        "LC017",
                        format!(
                            "the function passed to `{name}` must return `{}`, but returns `{}`",
                            display(expected_result),
                            display(&result.ty)
                        ),
                        body.span,
                        result.typed || ty.typed,
                    );
                }
            }
            arg_types[index] = Some(ty);
        }
    }

    /// No overload takes the arguments as they are: a union argument may
    /// still fit member by member, else the call is reported.
    #[allow(clippy::too_many_arguments)]
    fn builtin_misfit(
        &mut self,
        name: &str,
        candidates: &[&super::signature::Signature],
        args: &[tree::Expr],
        arg_types: &mut [Option<Ty>],
        types: &[Option<Type>],
        span: Span,
        typed: bool,
    ) -> Ty {
        let evaluate = |types: &[Option<Type>], candidate: &super::signature::Signature| {
            let mut bindings = Bindings::new();
            for (param, arg) in candidate.params.iter().zip(types) {
                if let Some(arg) = arg {
                    bind(&param.ty, arg, &mut bindings);
                }
            }
            let ok = candidate.params.iter().zip(types).all(|(param, arg)| {
                let checked = checked_param(&param.ty, &candidate.params, types);
                match arg {
                    Some(arg) if accepts_function(&checked) => function_fits(arg, &checked),
                    Some(arg) => {
                        fits(arg, &substitute(&param.ty, &bindings), Mode::Coerce) != Fit::No
                    }
                    None => accepts_function(&checked),
                }
            });
            ok.then_some(bindings)
        };
        // Union arguments fit when every combination of their members fits
        // an overload.
        let unions: Vec<(usize, Vec<Type>)> = types
            .iter()
            .enumerate()
            .filter_map(|(index, ty)| {
                let ty = ty.as_ref()?;
                let all = members(ty);
                (all.len() > 1).then_some((index, all))
            })
            .collect();
        let combinations: usize = unions.iter().map(|(_, all)| all.len()).product();
        if unions.is_empty() || combinations > 64 {
            self.infer_lambdas_unchecked(args, arg_types);
            if unions.is_empty() {
                // The arguments that fit no parameter of the overload with
                // the most parameters are named in the message.
                let relevant: Vec<&&super::signature::Signature> = candidates
                    .iter()
                    .filter(|candidate| {
                        !candidate.params.iter().zip(types).any(|(param, ty)| {
                            matches!(&*param.ty.resolved(), Type::Null)
                                && ty.as_ref().is_none_or(|ty| !matches!(ty, Type::Null))
                        })
                    })
                    .collect();
                // The arguments that fit no parameter of the longest
                // overload are named; among several of that length (`++`),
                // the one with the fewest misfits, and when several tie no
                // single parameter list is meant, so the call is listed.
                let longest = relevant
                    .iter()
                    .map(|candidate| candidate.params.len())
                    .max()
                    .unwrap_or(0);
                let misfits: Vec<Vec<(usize, String)>> = relevant
                    .iter()
                    .filter(|candidate| candidate.params.len() == longest)
                    .map(|candidate| {
                        let mut bindings = Bindings::new();
                        for (param, arg) in candidate.params.iter().zip(types) {
                            if let Some(arg) = arg {
                                bind(&param.ty, arg, &mut bindings);
                            }
                        }
                        candidate
                            .params
                            .iter()
                            .zip(types)
                            .zip(args)
                            .enumerate()
                            .filter_map(|(position, ((param, ty), arg))| {
                                let checked = checked_param(&param.ty, &candidate.params, types);
                                let fits_param = match ty {
                                    Some(ty) if accepts_function(&checked) => {
                                        function_fits(ty, &checked)
                                    }
                                    Some(ty) => {
                                        fits(ty, &substitute(&param.ty, &bindings), Mode::Coerce)
                                            != Fit::No
                                    }
                                    None => accepts_function(&checked),
                                };
                                (!fits_param).then(|| {
                                    if let Some(message) =
                                        ty.as_ref().and_then(|ty| bound_misfit(&param.ty, ty))
                                    {
                                        return (position, message);
                                    }
                                    let expected = shown_expected(&checked, ty.as_ref());
                                    let got = argument_text(arg, ty.as_ref());
                                    let message =
                                        format!("expected {}, got {got}", type_text(&expected));
                                    (position, message)
                                })
                            })
                            .collect()
                    })
                    .collect();
                let fewest = misfits.iter().map(Vec::len).min().unwrap_or(0);
                let found: Vec<(usize, String)> =
                    match misfits.iter().filter(|found| found.len() == fewest).count() {
                        1 => misfits
                            .into_iter()
                            .find(|found| found.len() == fewest)
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                // One argument that fits no overload is named; several are
                // named together, except callbacks, whose call is listed.
                let misfit = match &found[..] {
                    [] => None,
                    [(_, message)] => Some(message.clone()),
                    several
                        if several.iter().all(|(position, _)| {
                            !matches!(args[*position].kind, tree::ExprKind::Lambda { .. })
                        }) =>
                    {
                        // The same mismatch in several arguments is said
                        // once, naming them.
                        let mut messages: Vec<(Vec<usize>, &str)> = Vec::new();
                        for (position, message) in several {
                            match messages.iter_mut().find(|(_, known)| *known == message) {
                                Some((positions, _)) => positions.push(*position),
                                None => messages.push((vec![*position], message.as_str())),
                            }
                        }
                        Some(
                            messages
                                .iter()
                                .map(|(positions, message)| match &positions[..] {
                                    [_] => (*message).to_owned(),
                                    _ => {
                                        let named: Vec<String> = positions
                                            .iter()
                                            .map(|position| crate::message::ordinal(position + 1))
                                            .collect();
                                        format!("the {} arguments: {message}", named.join(" and "))
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("; "),
                        )
                    }
                    _ => None,
                };
                let message = misfit.unwrap_or_else(|| unable_to_call_args(name, args, arg_types));
                self.report("LC017", message, span, typed);
            }
            return Ty::any();
        }
        let mut failing: Vec<Vec<Type>> = Vec::new();
        let mut results = Vec::new();
        let mut lambdas_done = false;
        for combination in 0..combinations {
            let mut split = types.to_vec();
            let mut chosen = Vec::new();
            let mut rest = combination;
            for (index, all) in &unions {
                let member = all[rest % all.len()].clone();
                rest /= all.len();
                split[*index] = Some(member.clone());
                chosen.push(member);
            }
            match candidates.iter().find_map(|candidate| {
                evaluate(&split, candidate).map(|bindings| (*candidate, bindings))
            }) {
                Some((candidate, mut bindings)) => {
                    if !lambdas_done
                        && candidate.params.iter().any(|param| {
                            accepts_function(&param.ty) && !matches!(param.ty, Type::Any)
                        })
                    {
                        lambdas_done = true;
                        self.builtin_lambdas(
                            name,
                            candidate,
                            args,
                            arg_types,
                            &mut bindings,
                            typed,
                        );
                    }
                    results.push(substitute(&candidate.result, &bindings));
                }
                None => failing.push(chosen),
            }
        }
        if !lambdas_done {
            self.infer_lambdas_unchecked(args, arg_types);
        }
        if failing.is_empty() {
            return Ty::new(union(results), typed);
        }
        // A union with a member known only at run time (`Array<Any>`, from
        // an untyped parameter) is not rejected:
        // `[e.a] map $ default "" joinBy "|"` with `e` from an input.
        if unions.iter().any(|(_, all)| all.iter().any(runtime_typed)) {
            return Ty::any();
        }
        let params = candidates
            .iter()
            .map(|candidate| candidate.params.len())
            .max()
            .unwrap_or(0);
        if params == 1 && candidates.len() == 1 {
            let got = union(failing.into_iter().flatten());
            let message = format!(
                "expected `{}`, got `{}`",
                display(&candidates[0].params[0].ty),
                display(&got)
            );
            self.report("LC017", message, args[unions[0].0].span, typed);
        } else {
            self.report(
                "LC017",
                unable_to_call_args(name, args, arg_types),
                span,
                typed,
            );
        }
        Ty::any()
    }

    fn infer_lambdas_unchecked(&mut self, args: &[tree::Expr], arg_types: &mut [Option<Ty>]) {
        for (index, arg) in args.iter().enumerate() {
            if arg_types[index].is_none()
                && let tree::ExprKind::Lambda {
                    params, ret, body, ..
                } = &arg.kind
            {
                arg_types[index] = Some(self.lambda(params, ret.as_deref(), body, None, false).0);
            }
        }
    }

    // ---- selectors ----

    fn select(
        &mut self,
        target: &tree::Expr,
        selector: &tree::Selector,
        modifier: tree::SelectorModifier,
        span: Span,
    ) -> Ty {
        let target_ty = self.infer(target);
        let typed = target_ty.typed;
        let selected = match selector {
            tree::Selector::Field(name) => {
                self.field_selection(&target_ty, &name.name, span, false)
            }
            tree::Selector::MultiField(name) => {
                self.field_selection(&target_ty, &name.name, span, true)
            }
            tree::Selector::Index(index) => {
                let index_ty = self.infer(index);
                self.index_selection(&target_ty, &index_ty, index, span)
            }
            tree::Selector::MultiIndex(expr)
            | tree::Selector::AttributeIndex(expr)
            | tree::Selector::KeyValueIndex(expr) => {
                self.infer(expr);
                Type::Any
            }
            tree::Selector::Filter(condition) => {
                let item = Ty::new(item_type(&target_ty.ty), typed);
                self.with_dollar(item, Ty::any(), |checker| {
                    checker.infer(condition);
                });
                match &*target_ty.ty.resolved() {
                    Type::Array(_) | Type::Object(_) | Type::String | Type::Null => {
                        target_ty.ty.clone()
                    }
                    _ => Type::Any,
                }
            }
            tree::Selector::Namespace => Type::Any,
            _ => Type::Any,
        };
        match modifier {
            tree::SelectorModifier::Exists => Ty::new(Type::Boolean, typed),
            tree::SelectorModifier::Required => Ty::new(non_null(&selected), typed),
            tree::SelectorModifier::None => Ty::new(selected, typed),
        }
    }

    fn field_selection(&mut self, target: &Ty, name: &str, span: Span, multi: bool) -> Type {
        self.select_fields(target, name, span, multi, &mut Vec::new())
    }

    fn select_fields(
        &mut self,
        target: &Ty,
        name: &str,
        span: Span,
        multi: bool,
        active: &mut Vec<*const Type>,
    ) -> Type {
        if active.len() > MAX_DEPTH || crate::compile::compile_stops() {
            return Type::Any;
        }
        let mut results = Vec::new();
        let target_members = members(&target.ty);
        let mut missing_in = 0;
        let mut objects = 0;
        for member in &target_members {
            let resolved = member.resolved();
            match &*resolved {
                Type::Object(object) => {
                    objects += 1;
                    match object.fields.named(name) {
                        Some(field) => {
                            let value = if field.optional {
                                union([field.value.clone(), Type::Null])
                            } else {
                                field.value.clone()
                            };
                            results.push(if multi {
                                Type::Array(Box::new(field.value.clone()))
                            } else {
                                value
                            });
                        }
                        None if object.closed => {
                            missing_in += 1;
                            results.push(Type::Null);
                        }
                        None if object.fields.is_empty()
                            || object.fields.iter().any(|field| field.name.is_none()) =>
                        {
                            results.push(Type::Any)
                        }
                        None => {
                            missing_in += 1;
                            results.push(Type::Any);
                        }
                    }
                }
                Type::Array(item) => {
                    // `.name` on an array selects from its objects.
                    // Array aliases can recurse through unions. The guard keeps
                    // the resolved declaration alive for the entire descent.
                    let resolved = item.resolved();
                    let id = std::ptr::from_ref(&*resolved);
                    if active.contains(&id) {
                        results.push(Type::Any);
                        continue;
                    }
                    active.push(id);
                    let inner = Ty::new((**item).clone(), target.typed);
                    self.quiet += 1;
                    let selected = stacker::maybe_grow(64 * 1024, 1024 * 1024, || {
                        self.select_fields(&inner, name, span, multi, active)
                    });
                    self.quiet -= 1;
                    active.pop();
                    results.push(match selected {
                        Type::Any => Type::Any,
                        selected => Type::Array(Box::new(non_null(&selected))),
                    });
                }
                Type::Null => results.push(Type::Null),
                Type::Any | Type::Parameter(_) => results.push(Type::Any),
                other => {
                    // Dates, times and periods have fields: `d.year`, also
                    // a period literal, which keeps its literal type.
                    if kind_is_scalar(other) && !has_fields(&types::widen(other)) {
                        let selector = if multi {
                            format!(".*{name}")
                        } else {
                            format!(".{name}")
                        };
                        self.report(
                            "LC019",
                            format!(
                                "the selector `{selector}` needs an Object or an Array, got `{}`",
                                display(member)
                            ),
                            span,
                            target.typed,
                        );
                        return Type::Any;
                    }
                    results.push(Type::Any);
                }
            }
        }
        if target.typed && missing_in > 0 {
            let message = if objects > 1 && missing_in < objects {
                format!(
                    "the field `{name}` is not declared on every member of `{}`",
                    display(&target.ty)
                )
            } else {
                format!(
                    "the field `{name}` is not declared on `{}`",
                    display(&target.ty)
                )
            };
            // Declared object types are open: the field may still be
            // there, so this is a warning even in typed code.
            self.report("LC019", message, span, false);
            return Type::Any;
        }
        union(results)
    }

    fn index_selection(
        &mut self,
        target: &Ty,
        index: &Ty,
        index_expr: &tree::Expr,
        span: Span,
    ) -> Type {
        let is_range = matches!(&*index.ty.resolved(), Type::Range)
            || matches!(&index_expr.kind, tree::ExprKind::Call { callee, infix: true, .. }
                if matches!(&callee.kind, tree::ExprKind::Name(name) if name.name == "to"));
        let numeric = members(&index.ty).iter().all(|member| {
            matches!(&*member.resolved(), Type::Number)
                || matches!(&*member.resolved(), Type::Literal(Value::Number(_)))
        }) && types::is_known(&index.ty);
        let mut results = Vec::new();
        for member in members(&target.ty) {
            let resolved = member.resolved();
            match &*resolved {
                Type::Array(item) if is_range => results.push(Type::Array(item.clone())),
                Type::Array(item) if numeric => results.push((**item).clone()),
                Type::String | Type::Literal(Value::String(_)) if is_range || numeric => {
                    results.push(Type::String)
                }
                Type::Null => results.push(Type::Null),
                // `bytes[0]` and `bytes[0 to 1]` are Binary values.
                Type::Binary if (is_range || numeric) => results.push(Type::Binary),
                other if is_range && kind_is_scalar(other) => {
                    self.report(
                        "LC019",
                        format!(
                            "a range selector needs an Array, a String or a Binary, got `{}`",
                            display(&member)
                        ),
                        span,
                        target.typed,
                    );
                    return Type::Any;
                }
                _ => results.push(Type::Any),
            }
        }
        union(results)
    }
}

/// The field path an expression reads: `payload`, `payload.a.b`.
fn path_of(mut expr: &tree::Expr) -> Option<FieldPath> {
    let mut path = FieldPath::new();
    while let tree::ExprKind::Select {
        target,
        selector: tree::Selector::Field(name),
        modifier: tree::SelectorModifier::None,
    } = &expr.kind
    {
        if name.namespace.is_some() {
            return None;
        }
        path.push(name.name.clone());
        expr = target;
    }
    let tree::ExprKind::Name(ident) = &expr.kind else {
        return None;
    };
    path.push(ident.name.clone());
    Some(path)
}

/// The members of `ty` that fit `tested` and those that may not.
fn split_by(ty: &Type, tested: &Type) -> (Type, Type) {
    if matches!(&*ty.resolved(), Type::Any) {
        return (tested.clone(), Type::Any);
    }
    let mut inside = Vec::new();
    let mut outside = Vec::new();
    for member in members(ty) {
        match fits(&member, tested, Mode::Exact) {
            Fit::Yes => inside.push(member),
            Fit::Maybe => {
                inside.push(member.clone());
                outside.push(member);
            }
            Fit::No => outside.push(member),
        }
    }
    (union(inside), union(outside))
}

/// `ty` with `Boolean` written as `true | false`, so that literal cases
/// can cover it one value at a time.
fn expand_booleans(ty: &Type) -> Type {
    union(members(ty).into_iter().flat_map(|member| {
        if matches!(&*member.resolved(), Type::Boolean) {
            vec![
                Type::Literal(Value::Bool(true)),
                Type::Literal(Value::Bool(false)),
            ]
        } else {
            vec![member]
        }
    }))
}

/// The item type of arrays (and the character type of strings) in `ty`.
fn item_type(ty: &Type) -> Type {
    union(members(ty).iter().map(|member| match &*member.resolved() {
        Type::Array(item) => (**item).clone(),
        Type::String | Type::Literal(Value::String(_)) => Type::String,
        Type::Range => Type::Number,
        _ => Type::Any,
    }))
}

fn field_type(ty: &Type, name: &str) -> Option<Type> {
    match &*ty.resolved() {
        Type::Object(object) => object.fields.named(name).map(|field| field.value.clone()),
        _ => None,
    }
}

/// Scalars that field selectors read parts of (`d.year`, `p.hours`).
fn has_fields(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Date
            | Type::Time
            | Type::LocalTime
            | Type::DateTime
            | Type::LocalDateTime
            | Type::Period
    )
}

fn kind_is_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Boolean
            | Type::Number
            | Type::String
            | Type::Literal(_)
            | Type::Date
            | Type::Time
            | Type::LocalTime
            | Type::DateTime
            | Type::LocalDateTime
            | Type::Period
            | Type::Binary
            | Type::Regex
    )
}

/// True when a function may be passed where `ty` is expected.
/// Whether a lambda argument takes no more parameters than the function
/// the parameter expects (fewer are fine: `map((x) -> x)`).
fn lambda_fits(arg: &tree::Expr, param: &Type) -> bool {
    let tree::ExprKind::Lambda { params, .. } = &arg.kind else {
        return true;
    };
    match function_of(param) {
        Some(function) => params.len() <= function.params.len(),
        None => true,
    }
}

/// Whether an argument fits a parameter that takes a function: a function
/// or an unknown value does; another value only when the parameter also
/// takes a type it fits (`text replace "-" with "+"`). A value is never
/// wrapped in a function: `onNull(null, "y")` does not fit.
fn function_fits(arg: &Type, param: &Type) -> bool {
    // A function value whose declared result cannot be what the callback
    // returns does not fit (`flatMap(xs, upper)`).
    if let (Type::Function(given), Some(wanted)) = (&*arg.resolved(), function_of(param))
        && let (Some(given), Some(wanted)) = (&given.result, &wanted.result)
        && types::is_known(given)
        && types::is_known(wanted)
        && matches!(&*wanted.resolved(), Type::Array(_))
        && fits(given, wanted, Mode::Coerce) == Fit::No
    {
        return false;
    }
    if members(arg).iter().all(|member| {
        matches!(
            &*member.resolved(),
            Type::Function(_) | Type::Any | Type::Parameter(_) | Type::Nothing
        )
    }) {
        return true;
    }
    members(param)
        .iter()
        .any(|member| match &*member.resolved() {
            Type::Function(_) => false,
            Type::Any | Type::Parameter(_) => true,
            _ => fits(arg, member, Mode::Coerce) != Fit::No,
        })
}

/// The type an argument is checked against: the parameter's declared
/// type, or for a type variable that a function argument declares as a
/// type that takes a function, that declared type.
/// `with(toBeReplaced: (replacement: T) -> R, replacer: T)` takes what the
/// function it completes declares, and the replacer does not widen it.
fn checked_param(
    param: &Type,
    params: &[super::signature::SignatureParam],
    types: &[Option<Type>],
) -> Type {
    let Type::Parameter(name) = &*param.resolved() else {
        return param.clone();
    };
    let declared = params.iter().zip(types).find_map(|(other, arg)| {
        let Type::Function(wanted) = &*other.ty.resolved() else {
            return None;
        };
        let Type::Function(given) = &*arg.as_ref()?.resolved() else {
            return None;
        };
        wanted
            .params
            .iter()
            .zip(&given.params)
            .find(|(wanted, _)| matches!(&wanted.value, Type::Parameter(other) if other == name))
            .map(|(_, given)| given.value.clone())
    });
    match declared {
        Some(declared) if function_of(&declared).is_some() => declared,
        _ => param.clone(),
    }
}

fn accepts_function(ty: &Type) -> bool {
    members(ty).iter().any(|member| {
        matches!(
            &*member.resolved(),
            Type::Function(_) | Type::Any | Type::Parameter(_)
        )
    })
}

fn function_of(ty: &Type) -> Option<FunctionType> {
    members(ty)
        .iter()
        .find_map(|member| match &*member.resolved() {
            Type::Function(function) => Some(function.clone()),
            _ => None,
        })
}

/// The message for an array whose items do not fit the alias bounding
/// its type variable (`max(values: Array<T <: Comparable>)`): the first item
/// type that fits none of the alias's members.
fn bound_misfit(param: &Type, got: &Type) -> Option<String> {
    let (Type::Array(expected), Type::Array(item)) = (&*param.resolved(), &*got.resolved()) else {
        return None;
    };
    let Type::Intersection(parts) = &**expected else {
        return None;
    };
    let [
        Type::Parameter(variable),
        bound @ Type::Named { name, target },
    ] = &parts[..]
    else {
        return None;
    };
    let Type::Union(alternatives) = &**target else {
        return None;
    };
    let bad = members(item)
        .into_iter()
        .find(|member| fits(member, bound, Mode::Coerce) == Fit::No)?;
    let bad = display(&bad);
    let alternatives: Vec<String> = alternatives
        .iter()
        .map(|alternative| format!("`{}`", display(alternative)))
        .collect();
    Some(format!(
        "the items must be `{name}` ({}) for the type parameter `{variable}`, got `{bad}`",
        alternatives.join(" | ")
    ))
}

/// The parameter type named for an argument that does not fit it: a
/// nullable parameter shows without `Null` for an argument that is not
/// null, as the overload for values is reported (`String`, not
/// `String | Null`).
fn shown_expected(param: &Type, got: Option<&Type>) -> Type {
    match got {
        Some(got) if !types::accepts_null(got) => non_null(param),
        _ => param.clone(),
    }
}

fn type_text(ty: &Type) -> String {
    match &*ty.resolved() {
        Type::Function(_) => display(ty),
        _ => format!("`{}`", display(ty)),
    }
}

/// An argument as a call error shows it: its type in backticks, a
/// lambda as its parameters (`(item, index) -> …`).
fn argument_text(arg: &tree::Expr, ty: Option<&Type>) -> String {
    if let tree::ExprKind::Lambda { params, .. } = &arg.kind {
        let names: Vec<&str> = params
            .iter()
            .map(|param| param.name.name.as_str())
            .collect();
        return format!("`({}) -> …`", names.join(", "));
    }
    match ty {
        Some(ty) => format!("`{}`", display(ty)),
        None => "`Function`".to_owned(),
    }
}

fn unable_to_call_args(name: &str, args: &[tree::Expr], arg_types: &[Option<Ty>]) -> String {
    format!(
        "`{name}` cannot take {}",
        crate::message::listed(
            &args
                .iter()
                .zip(arg_types)
                .map(|(arg, ty)| argument_text(arg, ty.as_ref().map(|ty| &ty.ty)))
                .collect::<Vec<_>>()
        )
    )
}

/// A representative value of a type for running an operator, when the
/// operator's outcome depends only on the kind of the value. Strings are
/// left out: whether they coerce depends on their text.
fn sample(ty: &Type) -> Option<Value> {
    let temporal = |text: &str| crate::coerce::parse_temporal_literal(text);
    match &*ty.resolved() {
        Type::Literal(value) => Some(value.clone()),
        Type::Null => Some(Value::Null),
        Type::Number => Some(Value::Number(Number::from_i64(1))),
        Type::Boolean => Some(Value::Bool(true)),
        Type::String => Some(Value::string("a")),
        Type::Date => temporal("2020-01-01"),
        Type::DateTime => temporal("2020-01-01T00:00:00Z"),
        Type::LocalDateTime => temporal("2020-01-01T00:00:00"),
        Type::Time => temporal("10:00:00Z"),
        Type::LocalTime => temporal("10:00:00"),
        Type::Array(_) => Some(Value::array(Vec::new())),
        Type::Object(object) if object.fields.is_empty() || object.closed => {
            Some(Value::Object(lina_value::Object::default()))
        }
        _ => None,
    }
}

/// A type that depends on data known only at run time.
fn runtime_typed(ty: &Type) -> bool {
    match ty {
        Type::Any => true,
        Type::Array(item) => matches!(**item, Type::Any),
        Type::Union(members) => members.iter().any(runtime_typed),
        _ => false,
    }
}

/// A literal operand the compiler folds: a number, a string without
/// interpolation, a boolean or null.
fn literal_expr(expr: &tree::Expr) -> bool {
    match &expr.kind {
        tree::ExprKind::Null | tree::ExprKind::Bool(_) | tree::ExprKind::Number(_) => true,
        tree::ExprKind::String(parts) => parts
            .iter()
            .all(|part| matches!(part, tree::StringPart::Text(_))),
        _ => false,
    }
}

/// `ty`, a type from the signature of a generic function, with its type
/// parameters bound by the call's argument types: `<T>(xs: Array<T>): T`
/// called with `[1, 2]` gives `1 | 2`. Unbound parameters stay as they are.
fn instantiate(signature: &FunctionType, arg_types: &[Ty], ty: &Type) -> Type {
    let mut bindings = Bindings::new();
    for (param, arg) in signature.params.iter().zip(arg_types) {
        bind(&param.value, &arg.ty, &mut bindings);
    }
    if bindings.is_empty() {
        return ty.clone();
    }
    bounded(substitute(ty, &bindings))
}

/// Widen an oversized inferred type to its kind.
fn bounded(ty: Type) -> Type {
    let mut budget = types::MAX_TYPE_PARTS;
    if types::within(&ty, &mut budget) {
        return ty;
    }
    match ty {
        Type::Object(_) => Type::Object(ObjectType {
            fields: Default::default(),
            closed: false,
            ordered: false,
        }),
        Type::Array(_) => Type::Array(Box::new(Type::Any)),
        _ => Type::Any,
    }
}
