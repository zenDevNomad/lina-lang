//! Static cost estimation: how a program's work grows with the size of
//! its inputs, estimated from its compiled form without running it, in the
//! spirit of CEL's cost estimator.
//!
//! The estimate is a polynomial degree in `n`, the size of the largest
//! collection the program iterates: `O(1)` for a program that only selects
//! and computes, `O(n)` for one that maps over an input, `O(n^2)` for a map
//! inside a map, and so on. A builtin that takes a function (`map`,
//! `filter`, `reduce`, `groupBy`, …) or iterates by itself (`sum`,
//! `joinBy`, the descendants selector `..`) adds one level around the
//! function it calls. A call of a user function counts its body; a function
//! that can call itself, directly or through others, makes the estimate
//! unbounded, since its depth depends on the data. Calls of function
//! values that are not known statically count their arguments only.
//!
//! It is an estimate for spotting quadratic mappings and runaway
//! recursion before they meet production data, not a bound: a lambda
//! stored in a variable and called later, or a loop over a constant-size
//! array, is counted where it appears.

// Allowed: indexes the compiler allocated.
#![allow(clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::Arc;

use lina_tree::Span;

use crate::compile::{GlobalKind, Program};
use crate::node::{
    ArrayNode, KeyNameNode, MemberNode, Node, PatternNode, SelectorNode, Step, Template,
    UpdateStepNode,
};
use crate::registry::{Streaming, registry};

/// How the work grows with the input size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Growth {
    /// `n` to this power: 0 for constant work.
    Polynomial(u32),
    /// A recursive function: the depth depends on the data.
    Unbounded {
        /// The function that can call itself.
        function: String,
    },
}

impl Growth {
    fn times_n(self) -> Growth {
        match self {
            Growth::Polynomial(degree) => Growth::Polynomial(degree.saturating_add(1)),
            unbounded => unbounded,
        }
    }

    /// `O(1)`, `O(n)`, `O(n^2)`, or `unbounded`.
    pub fn display(&self) -> String {
        match self {
            Growth::Polynomial(0) => "O(1)".to_owned(),
            Growth::Polynomial(1) => "O(n)".to_owned(),
            Growth::Polynomial(degree) => format!("O(n^{degree})"),
            Growth::Unbounded { .. } => "unbounded".to_owned(),
        }
    }
}

/// The estimate for a program: its growth and where the worst part is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostEstimate {
    pub growth: Growth,
    /// The module and span of the iteration or call that sets the growth,
    /// when it is above `O(1)`.
    pub site: Option<(String, Span)>,
}

/// Function bodies by identity, with their state in the walk.
#[derive(Clone)]
enum Memo {
    InProgress,
    Done(Growth, Option<(String, Span)>),
}

struct Estimator<'p> {
    program: &'p Program,
    memo: HashMap<*const Template, Memo>,
    /// The groups of `do`-block functions in scope, by frame slot, and the
    /// group of the function being walked.
    local_groups: Vec<(u32, Arc<crate::node::GroupDef>)>,
    current_group: Vec<Option<Arc<crate::node::GroupDef>>>,
    module: Vec<u32>,
}

impl Program {
    /// Estimates how the work of the program's body grows with its
    /// inputs; see the module documentation.
    pub fn estimate_cost(&self) -> CostEstimate {
        let mut estimator = Estimator {
            program: self,
            memo: HashMap::new(),
            local_groups: Vec::new(),
            current_group: vec![None],
            module: vec![self.main],
        };
        let Some(main) = self
            .modules
            .get(self.main as usize)
            .and_then(|module| module.main.clone())
        else {
            return CostEstimate {
                growth: Growth::Polynomial(0),
                site: None,
            };
        };
        let (growth, site) = estimator.template(&main, None);
        CostEstimate { growth, site }
    }
}

type Cost = (Growth, Option<(String, Span)>);

fn constant() -> Cost {
    (Growth::Polynomial(0), None)
}

fn worse(a: Cost, b: Cost) -> Cost {
    match (&a.0, &b.0) {
        (Growth::Unbounded { .. }, _) => a,
        (_, Growth::Unbounded { .. }) => b,
        (Growth::Polynomial(x), Growth::Polynomial(y)) => {
            if y > x {
                b
            } else {
                a
            }
        }
    }
}

impl Estimator<'_> {
    fn module_name(&self) -> String {
        let index = self.module.last().copied().unwrap_or(self.program.main);
        self.program
            .modules
            .get(index as usize)
            .map_or_else(|| "main".to_owned(), |module| module.name.clone())
    }

    /// The cost of evaluating a function body once.
    fn template(
        &mut self,
        template: &Arc<Template>,
        group: Option<Arc<crate::node::GroupDef>>,
    ) -> Cost {
        let key = Arc::as_ptr(template);
        match self.memo.get(&key) {
            Some(Memo::Done(growth, site)) => return (growth.clone(), site.clone()),
            Some(Memo::InProgress) => {
                let function = template
                    .name
                    .as_deref()
                    .map_or_else(|| "a lambda".to_owned(), |name| format!("`{name}`"));
                let site = Some((self.module_name(), template.span));
                return (Growth::Unbounded { function }, site);
            }
            None => {}
        }
        self.memo.insert(key, Memo::InProgress);
        self.module.push(template.module);
        self.current_group.push(group);
        let mut cost = self.node(&template.body);
        for param in &template.params {
            if let Some(default) = &param.default {
                cost = worse(cost, self.node(default));
            }
        }
        self.current_group.pop();
        self.module.pop();
        self.memo
            .insert(key, Memo::Done(cost.0.clone(), cost.1.clone()));
        cost
    }

    fn nodes<'n>(&mut self, nodes: impl IntoIterator<Item = &'n Node>) -> Cost {
        nodes
            .into_iter()
            .fold(constant(), |cost, node| worse(cost, self.node(node)))
    }

    /// The cost of a function argument when the callee calls it per item:
    /// a lambda's body, or nothing for a builtin or a plain value.
    fn per_item(&mut self, node: &Node) -> Cost {
        match node {
            Node::Lambda { template, captures } => {
                let captured = self.nodes(captures);
                worse(captured, self.template(template, None))
            }
            Node::ModuleFn { module, index } => self.module_fn(*module, *index),
            other => self.node(other),
        }
    }

    /// The initializer of a module-level `var` bound to a lambda.
    fn global_lambda(&self, module: u32, slot: u32) -> Option<Arc<Template>> {
        let global = self
            .program
            .modules
            .get(module as usize)?
            .globals
            .get(slot as usize)?;
        match &global.kind {
            GlobalKind::Var(template) => {
                matches!(template.body, Node::Lambda { .. }).then(|| template.clone())
            }
            GlobalKind::Input(_) => None,
        }
    }

    fn module_fn(&mut self, module: u32, index: u32) -> Cost {
        let Some(function) = self
            .program
            .modules
            .get(module as usize)
            .and_then(|compiled| compiled.functions.get(index as usize))
        else {
            return constant();
        };
        let overloads = function.overloads.clone();
        overloads.iter().fold(constant(), |cost, template| {
            worse(cost, self.template(template, None))
        })
    }

    fn group_fn(&mut self, group: Option<Arc<crate::node::GroupDef>>, index: u32) -> Cost {
        let Some(group) = group else {
            return constant();
        };
        let Some(template) = group.templates().get(index as usize).cloned() else {
            return constant();
        };
        self.template(&template, Some(group))
    }

    fn node(&mut self, node: &Node) -> Cost {
        match node {
            Node::Const(_)
            | Node::Local(_)
            | Node::Capture(_)
            | Node::Builtin(_)
            | Node::Is { .. }
            | Node::Fail { .. }
            | Node::ModuleFn { .. }
            | Node::GroupFn(_)
            | Node::LocalGroupFn { .. } => constant(),
            Node::Global { module, slot, .. } => {
                let template = self
                    .program
                    .modules
                    .get(*module as usize)
                    .and_then(|compiled| compiled.globals.get(*slot as usize))
                    .and_then(|global| match &global.kind {
                        GlobalKind::Var(template) => Some(template.clone()),
                        GlobalKind::Input(_) => None,
                    });
                match template {
                    Some(template) => self.template(&template, None),
                    None => constant(),
                }
            }
            Node::Interpolate(parts, _) => self.nodes(parts),
            Node::Array(items) => items.iter().fold(constant(), |cost, item| {
                let item = match item {
                    ArrayNode::Value(value) => self.node(value),
                    ArrayNode::Conditional { value, condition } => {
                        worse(self.node(value), self.node(condition))
                    }
                };
                worse(cost, item)
            }),
            Node::Object(members) => members
                .iter()
                .fold(constant(), |cost, member| worse(cost, self.member(member))),
            Node::Not(value, _) | Node::Neg(value, _) => self.node(value),
            Node::Binary { left, right, .. } => worse(self.node(left), self.node(right)),
            Node::And(left, right, _) | Node::Or(left, right, _) | Node::Default(left, right) => {
                worse(self.node(left), self.node(right))
            }
            Node::Call { callee, args, .. } => {
                let args = self.nodes(args);
                let body = match callee.as_ref() {
                    Node::Lambda { .. } | Node::ModuleFn { .. } => self.per_item(callee),
                    Node::Global { module, slot, .. } => match self.global_lambda(*module, *slot) {
                        // A function declared as a `var` bound to a lambda.
                        Some(var) => self.per_item(&var.body),
                        None => self.node(callee),
                    },
                    other => self.node(other),
                };
                worse(args, body)
            }
            Node::CallBuiltin { id, args, span } => self.builtin(*id, args, *span),
            Node::CallModuleFn {
                module,
                index,
                args,
                ..
            } => {
                let args = self.nodes(args);
                worse(args, self.module_fn(*module, *index))
            }
            Node::CallGroupFn { index, args, .. } => {
                let args = self.nodes(args);
                let group = self.current_group.last().cloned().flatten();
                worse(args, self.group_fn(group, *index))
            }
            Node::CallLocalGroupFn {
                slot, index, args, ..
            } => {
                let args = self.nodes(args);
                let group = self
                    .local_groups
                    .iter()
                    .rev()
                    .find(|(known, _)| known == slot)
                    .map(|(_, group)| group.clone());
                worse(args, self.group_fn(group, *index))
            }
            // A lambda costs nothing until it is called; where it is called
            // per item, `per_item` counts its body.
            Node::Lambda { captures, .. } => self.nodes(captures),
            Node::If {
                condition,
                then,
                otherwise,
                ..
            } => worse(
                self.node(condition),
                worse(self.node(then), self.node(otherwise)),
            ),
            Node::Match { value, cases, .. } => {
                cases.iter().fold(self.node(value), |cost, case| {
                    let pattern = self.pattern(&case.pattern);
                    worse(cost, worse(pattern, self.node(&case.body)))
                })
            }
            Node::Block { steps, body } => {
                let groups = self.local_groups.len();
                let mut cost = constant();
                for step in steps {
                    match step {
                        Step::Set { value, .. } => cost = worse(cost, self.node(value)),
                        Step::Group {
                            slot,
                            group,
                            captures,
                        } => {
                            self.local_groups.push((*slot, group.clone()));
                            cost = worse(cost, self.nodes(captures));
                        }
                    }
                }
                cost = worse(cost, self.node(body));
                self.local_groups.truncate(groups);
                cost
            }
            Node::Select {
                target,
                selector,
                span,
                ..
            } => {
                let target = self.node(target);
                let selector = match selector {
                    SelectorNode::Index(node)
                    | SelectorNode::MultiIndex(node)
                    | SelectorNode::AttributeIndex(node)
                    | SelectorNode::KeyValueIndex(node) => self.node(node),
                    // A filter runs its condition per item.
                    SelectorNode::Filter { condition, .. } => {
                        let per_item = self.node(condition);
                        self.iterate(per_item, *span)
                    }
                    // `..` walks the whole value.
                    SelectorNode::Descendants(_)
                    | SelectorNode::DescendantsMulti(_)
                    | SelectorNode::AllDescendants => self.iterate(constant(), *span),
                    _ => constant(),
                };
                worse(target, selector)
            }
            Node::Update {
                target,
                cases,
                span,
            } => {
                let mut cost = self.node(target);
                for case in cases {
                    let mut per_value = self.node(&case.value);
                    for step in &case.path {
                        match step {
                            UpdateStepNode::Index(node) => {
                                per_value = worse(per_value, self.node(node))
                            }
                            UpdateStepNode::Filter { condition, .. } => {
                                per_value = worse(per_value, self.node(condition));
                            }
                            _ => {}
                        }
                    }
                    if let Some(condition) = &case.condition {
                        per_value = worse(per_value, self.node(condition));
                    }
                    // `[*]` and filters visit every item.
                    let iterates = case.path.iter().any(|step| {
                        matches!(step, UpdateStepNode::All | UpdateStepNode::Filter { .. })
                    });
                    let case_cost = if iterates {
                        self.iterate(per_value, *span)
                    } else {
                        per_value
                    };
                    cost = worse(cost, case_cost);
                }
                cost
            }
            Node::As { value, options, .. } => {
                let options = options
                    .as_deref()
                    .map_or_else(constant, |options| self.node(&options.expr));
                worse(self.node(value), options)
            }
            Node::Metadata {
                value, metadata, ..
            } => worse(self.node(value), self.node(metadata)),
            Node::With {
                target, updates, ..
            } => updates.iter().fold(self.node(target), |cost, (_, value)| {
                worse(cost, self.node(value))
            }),
        }
    }

    /// Work done once per item of a collection: one more level of `n`.
    fn iterate(&self, per_item: Cost, span: Span) -> Cost {
        let (growth, site) = per_item;
        let growth = growth.times_n();
        // The outermost iteration that reaches the highest degree.
        let site = match growth {
            Growth::Unbounded { .. } => site,
            _ => Some((self.module_name(), span)),
        };
        (growth, site)
    }

    fn builtin(&mut self, id: crate::registry::BuiltinId, args: &[Node], span: Span) -> Cost {
        let builtin = registry().get(id);
        let iterating = !matches!(builtin.streaming, Streaming::No);
        let takes_function = args.iter().any(|arg| {
            matches!(
                arg,
                Node::Lambda { .. } | Node::Builtin(_) | Node::ModuleFn { .. }
            )
        });
        let mut plain = constant();
        let mut per_item = constant();
        for arg in args {
            match arg {
                Node::Lambda { .. } | Node::ModuleFn { .. } => {
                    per_item = worse(per_item, self.per_item(arg))
                }
                other => plain = worse(plain, self.node(other)),
            }
        }
        if iterating || takes_function {
            worse(plain, self.iterate(per_item, span))
        } else {
            worse(plain, per_item)
        }
    }

    fn member(&mut self, member: &MemberNode) -> Cost {
        match member {
            MemberNode::Field {
                key,
                value,
                condition,
            } => {
                let mut cost = self.node(value);
                if let KeyNameNode::Dynamic(name) = &key.name {
                    cost = worse(cost, self.node(name));
                }
                for attribute in &key.attributes {
                    cost = worse(cost, self.member(attribute));
                }
                if let Some(condition) = condition {
                    cost = worse(cost, self.node(condition));
                }
                cost
            }
            MemberNode::Spread {
                value, condition, ..
            } => {
                let cost = self.node(value);
                match condition {
                    Some(condition) => worse(cost, self.node(condition)),
                    None => cost,
                }
            }
        }
    }

    fn pattern(&mut self, pattern: &PatternNode) -> Cost {
        match pattern {
            PatternNode::Literal { value: node, .. } | PatternNode::Regex { regex: node, .. } => {
                self.node(node)
            }
            PatternNode::Guard { pattern, condition } => {
                worse(self.pattern(pattern), self.node(condition))
            }
            PatternNode::Array(items) => items
                .iter()
                .fold(constant(), |cost, item| worse(cost, self.pattern(item))),
            PatternNode::Object(fields) => fields.iter().fold(constant(), |cost, (_, item)| {
                worse(cost, self.pattern(item))
            }),
            _ => constant(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estimate(source: &str) -> CostEstimate {
        let parsed = lina_lower::parse(source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = crate::compile(
            &parsed.module,
            &crate::NoModules,
            &crate::CompileOptions::default(),
        )
        .unwrap();
        program.estimate_cost()
    }

    #[test]
    fn counts_nested_iteration() {
        assert_eq!(
            estimate("%lina 0.1\n---\npayload.a + 1").growth,
            Growth::Polynomial(0)
        );
        assert_eq!(
            estimate("%lina 0.1\n---\npayload map (item) -> item.price * 2").growth,
            Growth::Polynomial(1)
        );
        let quadratic = estimate(
            "%lina 0.1\n---\npayload.orders map (order) -> {\n  lines: payload.items filter (item) -> item.order == order.id\n}",
        );
        assert_eq!(quadratic.growth, Growth::Polynomial(2));
        assert!(quadratic.site.is_some());
        assert_eq!(
            estimate("%lina 0.1\n---\nsum(payload)").growth,
            Growth::Polynomial(1)
        );
    }

    #[test]
    fn follows_functions_and_spots_recursion() {
        let through_function = estimate(
            "%lina 0.1\nvar lines = (xs) -> xs map (x) -> xs filter (y) -> y == x\n---\nlines(payload)",
        );
        assert_eq!(through_function.growth, Growth::Polynomial(2));
        let recursive = estimate(
            "%lina 0.1\nvar count = (n) -> if (n <= 0) 0 else 1 + count(n - 1)\n---\ncount(payload.n)",
        );
        assert_eq!(
            recursive.growth,
            Growth::Unbounded {
                function: "`count`".to_owned()
            }
        );
        assert_eq!(recursive.growth.display(), "unbounded");
    }
}
