//! Watching a run: a [`Probe`] is told before each expression with a source
//! position is evaluated, for coverage reports and debuggers. Without a
//! probe a run pays one branch per expression.

// Allowed: slot indexes the compiler allocated.
#![allow(clippy::indexing_slicing)]

use std::collections::BTreeSet;

use lina_tree::Span;
use lina_value::{Str, Value};

use crate::compile::Program;
use crate::node::{
    ArrayNode, CaseNode, KeyNameNode, KeyNode, MemberNode, Node, PatternNode, SelectorNode, Step,
    Template, UpdateCaseNode, UpdateStepNode,
};
use crate::source::SourceText;

/// Told about every expression a run evaluates that has a source position.
/// Called on the thread running the script; a debugger may block in
/// [`Probe::enter`] until its user continues.
pub trait Probe: Send + Sync {
    fn enter(&self, point: &ProbePoint<'_>);
}

/// Where a run is: the module, the expression's span and the call depth,
/// with the frame's named local values.
pub struct ProbePoint<'a> {
    pub module: &'a str,
    pub span: Span,
    /// Calls in progress (0 in the script's body).
    pub depth: usize,
    /// The call in progress: each call gets a new number, so two calls of
    /// the same function at the same depth tell apart (0 in the script's
    /// body).
    pub call: u64,
    pub(crate) source: Option<&'a SourceText>,
    pub(crate) function: Option<&'a str>,
    pub(crate) slots: &'a [Value],
    pub(crate) names: &'a [Str],
}

impl ProbePoint<'_> {
    /// The 1-based line and column of the expression's start, when the
    /// module's text is known.
    pub fn line_column(&self) -> Option<(usize, usize)> {
        let position = self.source?.position(self.span.start as usize);
        Some((position.line, position.column))
    }

    /// The function being evaluated, if it has a name.
    pub fn function(&self) -> Option<&str> {
        self.function
    }

    /// The frame's named values: parameters and `var`s bound so far, in
    /// slot order. Slots not yet assigned hold `null`.
    pub fn locals(&self) -> Vec<(&str, &Value)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, value)| {
                let name = self
                    .names
                    .get(slot)
                    .map(|name| &**name)
                    .filter(|name| !name.is_empty())?;
                Some((name, value))
            })
            .collect()
    }
}

impl Node {
    /// The span the probe reports for this expression, if it stops here.
    /// Leaves (constants, locals) and containers have none: their parts
    /// are reported instead.
    pub(crate) fn probe_span(&self) -> Option<Span> {
        match self {
            Node::Global { span, .. }
            | Node::Not(_, span)
            | Node::Neg(_, span)
            | Node::Binary { span, .. }
            | Node::And(_, _, span)
            | Node::Or(_, _, span)
            | Node::Call { span, .. }
            | Node::CallBuiltin { span, .. }
            | Node::CallModuleFn { span, .. }
            | Node::CallGroupFn { span, .. }
            | Node::CallLocalGroupFn { span, .. }
            | Node::If { span, .. }
            | Node::Match { span, .. }
            | Node::Select { span, .. }
            | Node::Update { span, .. }
            | Node::As { span, .. }
            | Node::Metadata { span, .. }
            | Node::With { span, .. }
            | Node::Fail { span, .. } => Some(*span),
            _ => None,
        }
    }

    /// Calls `f` on every expression under this one, this one included,
    /// and on the bodies of the functions it creates.
    fn visit(&self, f: &mut dyn FnMut(&Node)) {
        f(self);
        match self {
            Node::Const(_)
            | Node::Local(_)
            | Node::Capture(_)
            | Node::Global { .. }
            | Node::ModuleFn { .. }
            | Node::GroupFn(_)
            | Node::LocalGroupFn { .. }
            | Node::Builtin(_)
            | Node::Is { .. }
            | Node::Fail { .. } => {}
            Node::Interpolate(parts, _) => parts.iter().for_each(|part| part.visit(f)),
            Node::Array(items) => {
                for item in items {
                    match item {
                        ArrayNode::Value(value) => value.visit(f),
                        ArrayNode::Conditional { value, condition } => {
                            value.visit(f);
                            condition.visit(f);
                        }
                    }
                }
            }
            Node::Object(members) => members.iter().for_each(|member| visit_member(member, f)),
            Node::Not(value, _) | Node::Neg(value, _) => value.visit(f),
            Node::Binary { left, right, .. } => {
                left.visit(f);
                right.visit(f);
            }
            Node::And(left, right, _) | Node::Or(left, right, _) | Node::Default(left, right) => {
                left.visit(f);
                right.visit(f);
            }
            Node::Call { callee, args, .. } => {
                callee.visit(f);
                args.iter().for_each(|arg| arg.visit(f));
            }
            Node::CallBuiltin { args, .. }
            | Node::CallModuleFn { args, .. }
            | Node::CallGroupFn { args, .. }
            | Node::CallLocalGroupFn { args, .. } => args.iter().for_each(|arg| arg.visit(f)),
            Node::Lambda { template, captures } => {
                captures.iter().for_each(|capture| capture.visit(f));
                template.visit(f);
            }
            Node::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                condition.visit(f);
                then.visit(f);
                otherwise.visit(f);
            }
            Node::Match { value, cases, .. } => {
                value.visit(f);
                cases.iter().for_each(|case| visit_case(case, f));
            }
            Node::Block { steps, body } => {
                // The group steps of a block make ever longer lists of its
                // functions; each function is visited once.
                let mut visited = 0;
                for step in steps {
                    match step {
                        Step::Set { value, .. } => value.visit(f),
                        Step::Group {
                            group, captures, ..
                        } => {
                            captures.iter().for_each(|capture| capture.visit(f));
                            group.templates()[visited..]
                                .iter()
                                .for_each(|template| template.visit(f));
                            visited = group.templates().len();
                        }
                    }
                }
                body.visit(f);
            }
            Node::Select {
                target, selector, ..
            } => {
                target.visit(f);
                visit_selector(selector, f);
            }
            Node::Update { target, cases, .. } => {
                target.visit(f);
                cases.iter().for_each(|case| visit_update_case(case, f));
            }
            Node::As { value, options, .. } => {
                value.visit(f);
                if let Some(options) = options {
                    options.expr.visit(f);
                }
            }
            Node::Metadata {
                value, metadata, ..
            } => {
                value.visit(f);
                metadata.visit(f);
            }
            Node::With {
                target, updates, ..
            } => {
                target.visit(f);
                updates.iter().for_each(|(_, value)| value.visit(f));
            }
        }
    }
}

fn visit_member(member: &MemberNode, f: &mut dyn FnMut(&Node)) {
    match member {
        MemberNode::Field {
            key,
            value,
            condition,
        } => {
            visit_key(key, f);
            value.visit(f);
            if let Some(condition) = condition {
                condition.visit(f);
            }
        }
        MemberNode::Spread {
            value, condition, ..
        } => {
            value.visit(f);
            if let Some(condition) = condition {
                condition.visit(f);
            }
        }
    }
}

fn visit_key(key: &KeyNode, f: &mut dyn FnMut(&Node)) {
    if let KeyNameNode::Dynamic(name) = &key.name {
        name.visit(f);
    }
    key.attributes
        .iter()
        .for_each(|member| visit_member(member, f));
}

fn visit_selector(selector: &SelectorNode, f: &mut dyn FnMut(&Node)) {
    match selector {
        SelectorNode::Index(node)
        | SelectorNode::MultiIndex(node)
        | SelectorNode::AttributeIndex(node)
        | SelectorNode::KeyValueIndex(node)
        | SelectorNode::Filter {
            condition: node, ..
        } => node.visit(f),
        _ => {}
    }
}

fn visit_case(case: &CaseNode, f: &mut dyn FnMut(&Node)) {
    visit_pattern(&case.pattern, f);
    case.body.visit(f);
}

fn visit_pattern(pattern: &PatternNode, f: &mut dyn FnMut(&Node)) {
    match pattern {
        PatternNode::Literal { value: node, .. } | PatternNode::Regex { regex: node, .. } => {
            node.visit(f)
        }
        PatternNode::Guard { pattern, condition } => {
            visit_pattern(pattern, f);
            condition.visit(f);
        }
        PatternNode::Array(items) => items.iter().for_each(|item| visit_pattern(item, f)),
        PatternNode::Object(fields) => fields
            .iter()
            .for_each(|(_, pattern)| visit_pattern(pattern, f)),
        _ => {}
    }
}

fn visit_update_case(case: &UpdateCaseNode, f: &mut dyn FnMut(&Node)) {
    for step in &case.path {
        match step {
            UpdateStepNode::Index(node)
            | UpdateStepNode::Filter {
                condition: node, ..
            } => node.visit(f),
            _ => {}
        }
    }
    if let Some(condition) = &case.condition {
        condition.visit(f);
    }
    case.value.visit(f);
}

impl Template {
    fn visit(&self, f: &mut dyn FnMut(&Node)) {
        for param in &self.params {
            if let Some(default) = &param.default {
                default.visit(f);
            }
        }
        self.body.visit(f);
    }
}

impl Program {
    /// Every place a probe can be told about, by module name: the spans of
    /// the expressions [`Probe::enter`] reports, in the script and every
    /// module it imports. For coverage: what ran against what could have.
    pub fn probe_points(&self) -> Vec<(String, BTreeSet<Span>)> {
        self.modules
            .iter()
            .map(|module| {
                let mut spans = BTreeSet::new();
                let mut collect = |node: &Node| {
                    if let Some(span) = node.probe_span() {
                        spans.insert(span);
                    }
                };
                if let Some(main) = &module.main {
                    main.visit(&mut collect);
                }
                for function in &module.functions {
                    for template in &function.overloads {
                        template.visit(&mut collect);
                    }
                }
                for global in &module.globals {
                    if let crate::compile::GlobalKind::Var(template) = &global.kind {
                        template.visit(&mut collect);
                    }
                }
                (module.name.clone(), spans)
            })
            .collect()
    }

    /// The name of the script's own module in [`ProbePoint::module`].
    pub fn main_module_name(&self) -> &str {
        self.modules
            .get(self.main as usize)
            .map_or("main", |module| module.name.as_str())
    }

    /// The module's text by its name in [`ProbePoint::module`].
    pub fn module_source(&self, module: &str) -> Option<&SourceText> {
        let module = self
            .modules
            .iter()
            .find(|candidate| candidate.name == module)?;
        module.source.as_deref().or(module.probe_source.as_deref())
    }
}
