//! Linear-time accumulation for `reduce`.
//!
//! Values are immutable, so `acc ++ {(k): v}`, `acc ++ [x]`, `acc + x` and
//! `acc ++ "text"` copy the accumulator on every step and make a reduce
//! over `n` items cost `O(n²)`. When a reducer's body has only that shape,
//! possibly under `if` branches, and the appended part never reads the
//! accumulator, `reduce` can keep the accumulator in a growable buffer and
//! append to it in place. Anything else, including an append whose operands
//! the fast path does not cover, goes through the ordinary operator, so
//! results and errors are unchanged.

use lina_tree::{BinaryOp, Span};
use lina_value::{Key, Object, Value};

use crate::error::Result;
use crate::eval::{Closure, ClosureFrame, Interp};
use crate::node::{
    ArrayNode, CaseNode, KeyNameNode, MemberNode, Node, PatternNode, SelectorNode, Step,
    UpdateStepNode,
};
use crate::ops;
use crate::registry::{BuiltinId, CORE, registry};

/// The accumulator's parameter slot in a reducer `(item, acc) -> …`.
const ACC: u32 = 1;

/// What a reducer's body does with the accumulator.
pub(crate) enum Plan<'n> {
    /// Returns `acc` with each part appended in turn (`acc ++ a + b`), or
    /// `acc` itself when there are no parts.
    Append(smallvec::SmallVec<[Part<'n>; 1]>),
    If {
        condition: &'n Node,
        then: Box<Plan<'n>>,
        otherwise: Box<Plan<'n>>,
        span: Span,
    },
    /// A `do` block: run its steps, then follow the plan of its body.
    Block {
        steps: &'n [Step],
        body: Box<Plan<'n>>,
    },
}

/// One `++ part` or `+ part` applied to the accumulator.
pub(crate) struct Part<'n> {
    op: AppendOp,
    node: &'n Node,
    span: Span,
}

#[derive(Clone, Copy)]
enum AppendOp {
    Concat(BuiltinId),
    Push(BuiltinId),
    Add,
}

/// The plan for `reducer`, when it is a lambda of two untyped parameters
/// whose body only appends to or returns its accumulator.
pub(crate) fn plan(reducer: &Value) -> Option<(&Closure, Plan<'_>)> {
    let Value::Function(function) = reducer.plain() else {
        return None;
    };
    let closure = function.downcast::<Closure>()?;
    let template = &closure.template;
    if template.params.len() != 2
        || template.ret.is_some()
        || template.params.iter().any(|param| param.ty.is_some())
    {
        return None;
    }
    let concat = registry().lookup(CORE, "++")?;
    let plan = body_plan(&template.body, concat)?;
    // A body that never appends gains nothing.
    plan.appends().then_some((closure, plan))
}

fn body_plan(node: &Node, concat: BuiltinId) -> Option<Plan<'_>> {
    match node {
        Node::If {
            condition,
            then,
            otherwise,
            span,
        } if !reads(condition, ACC) => Some(Plan::If {
            condition,
            then: Box::new(body_plan(then, concat)?),
            otherwise: Box::new(body_plan(otherwise, concat)?),
            span: *span,
        }),
        Node::Block { steps, body }
            if steps.iter().all(|step| match step {
                Step::Set { value, .. } => !reads(value, ACC),
                Step::Group { .. } => false,
            }) =>
        {
            Some(Plan::Block {
                steps,
                body: Box::new(body_plan(body, concat)?),
            })
        }
        node => {
            let mut parts = smallvec::SmallVec::new();
            chain(node, concat, &mut parts)?;
            Some(Plan::Append(parts))
        }
    }
}

/// Collects the parts of `acc ++ a ++ b + c`, which nests to the left.
fn chain<'n>(
    node: &'n Node,
    concat: BuiltinId,
    parts: &mut smallvec::SmallVec<[Part<'n>; 1]>,
) -> Option<()> {
    let (left, part) = match node {
        Node::Local(ACC) => return Some(()),
        Node::CallBuiltin { id, args, span }
            if *id == concat
                || (registry().get(*id).module == CORE && registry().get(*id).name == "<<") =>
        {
            match args.as_slice() {
                [left, part] => (
                    left,
                    Part {
                        op: if *id == concat {
                            AppendOp::Concat(*id)
                        } else {
                            AppendOp::Push(*id)
                        },
                        node: part,
                        span: *span,
                    },
                ),
                _ => return None,
            }
        }
        Node::Binary {
            op: BinaryOp::Add,
            left,
            right,
            span,
        } => (
            &**left,
            Part {
                op: AppendOp::Add,
                node: right,
                span: *span,
            },
        ),
        _ => return None,
    };
    if reads(part.node, ACC) {
        return None;
    }
    chain(left, concat, parts)?;
    parts.push(part);
    Some(())
}

impl Plan<'_> {
    fn appends(&self) -> bool {
        match self {
            Plan::Append(parts) => !parts.is_empty(),
            Plan::If {
                then, otherwise, ..
            } => then.appends() || otherwise.appends(),
            Plan::Block { body, .. } => body.appends(),
        }
    }

    /// Runs the plan in the reducer's frame, appending to `acc`. Parts are
    /// evaluated and applied in the order the body would.
    fn run(&self, frame: &mut ClosureFrame<'_, '_, '_>, acc: &mut Acc) -> Result<()> {
        match self {
            Plan::Append(parts) => {
                for part in parts {
                    let value = frame.eval(part.node)?;
                    let current = std::mem::replace(acc, Acc::Other(Value::Null));
                    *acc = append(frame.interp(), current, part.op, value, part.span)?;
                }
                Ok(())
            }
            Plan::If {
                condition,
                then,
                otherwise,
                span,
            } => {
                if frame.condition(condition, *span)? {
                    then.run(frame, acc)
                } else {
                    otherwise.run(frame, acc)
                }
            }
            Plan::Block { steps, body } => {
                frame.run_steps(steps)?;
                body.run(frame, acc)
            }
        }
    }
}

/// An accumulator that can grow in place.
pub(crate) enum Acc {
    Array(Vec<Value>),
    Object(Vec<(Key, Value)>),
    String(String),
    Other(Value),
}

impl Acc {
    fn new(value: Value) -> Acc {
        match &value {
            Value::Array(items) => Acc::Array(items.to_vec()),
            Value::Object(object) => Acc::Object(object.to_entries()),
            Value::String(text) => Acc::String(String::from(&**text)),
            _ => Acc::Other(value),
        }
    }

    pub(crate) fn into_value(self) -> Value {
        match self {
            Acc::Array(items) => Value::array(items),
            Acc::Object(entries) => Value::Object(Object::from_entries(entries)),
            Acc::String(text) => Value::string(text),
            Acc::Other(value) => value,
        }
    }
}

/// Keep the same growing accumulator across calls from the record reader.
/// The first item still binds defaults with an ordinary call.
pub(crate) fn feed(
    interp: &mut Interp<'_>,
    reducer: &Value,
    prev: Option<Acc>,
    item: Value,
    span: Span,
) -> Result<Acc> {
    let Some(prev) = prev else {
        return if crate::eval::param_has_default(reducer, 1) {
            interp.tick(1)?;
            interp.call(reducer, &[item], span).map(Acc::Other)
        } else {
            Ok(Acc::Other(item))
        };
    };
    interp.tick(1)?;
    if let Some((closure, plan)) = plan(reducer)
        && std::sync::Arc::ptr_eq(&interp.origin, &closure.origin)
    {
        let mut acc = match prev {
            Acc::Other(value) => Acc::new(value),
            other => other,
        };
        interp.in_closure_frame(closure, &[item, Value::Null], span, |frame| {
            plan.run(frame, &mut acc)
        })?;
        Ok(acc)
    } else {
        interp
            .call(reducer, &[item, prev.into_value()], span)
            .map(Acc::Other)
    }
}

/// Runs `reduce` over `items` with a reducer that has a [`Plan`]. The
/// accumulator starts as `initial`.
pub(crate) fn reduce(
    interp: &mut Interp<'_>,
    closure: &Closure,
    plan: &Plan<'_>,
    initial: Value,
    items: impl Iterator<Item = Value>,
    span: Span,
) -> Result<Value> {
    let mut acc = Acc::new(initial);
    for item in items {
        interp.tick(1)?;
        // The body does not read the accumulator, so its slot stays null.
        interp.in_closure_frame(closure, &[item, Value::Null], span, |frame| {
            plan.run(frame, &mut acc)
        })?;
    }
    Ok(acc.into_value())
}

fn append(interp: &mut Interp<'_>, acc: Acc, op: AppendOp, part: Value, span: Span) -> Result<Acc> {
    match (acc, op, part.plain()) {
        // `++` of arrays and of objects keeps every item and entry, in order.
        (
            Acc::Array(mut items),
            AppendOp::Concat(_),
            more @ (Value::Array(_) | Value::Range(_)),
        ) => {
            interp.tick(1)?;
            if let Some(more) = more.items() {
                interp
                    .check_len(items.len().saturating_add(more.len()))
                    .map_err(|error| error.at(span))?;
                items.extend(more);
            }
            Ok(Acc::Array(items))
        }
        (Acc::Object(mut entries), AppendOp::Concat(_), Value::Object(more)) => {
            interp.tick(1)?;
            interp
                .check_len(entries.len().saturating_add(more.len()))
                .map_err(|error| error.at(span))?;
            entries.extend(more.iter().cloned());
            Ok(Acc::Object(entries))
        }
        (Acc::String(mut text), AppendOp::Concat(_), Value::String(more)) => {
            interp.tick(1)?;
            interp
                .check_string_len(text.len().saturating_add(more.len()))
                .map_err(|error| error.at(span))?;
            text.push_str(more);
            Ok(Acc::String(text))
        }
        // `array + item` appends the item.
        (Acc::Array(mut items), AppendOp::Add | AppendOp::Push(_), _) => {
            if matches!(op, AppendOp::Push(_)) {
                interp.tick(1)?;
                interp.work(items.len())?;
                interp.count_work(std::slice::from_ref(&part))?;
            }
            interp
                .check_len(items.len().saturating_add(1))
                .map_err(|error| error.at(span))?;
            items.push(part);
            Ok(Acc::Array(items))
        }
        (acc, AppendOp::Concat(id) | AppendOp::Push(id), _) => {
            let result = interp.call_builtin(id, &[acc.into_value(), part], span)?;
            Ok(Acc::new(result))
        }
        (acc, AppendOp::Add, _) => {
            let left = acc.into_value();
            let result = ops::binary(interp, BinaryOp::Add, &left, &part)
                .map_err(|error| error.null_cause(&[&left, &part]).at(span))?;
            Ok(Acc::new(result))
        }
    }
}

/// True when evaluating `node` may read frame slot `slot`.
fn reads(node: &Node, slot: u32) -> bool {
    let any = |nodes: &[Node]| nodes.iter().any(|node| reads(node, slot));
    match node {
        Node::Local(local) => *local == slot,
        Node::Const(_)
        | Node::Capture(_)
        | Node::Global { .. }
        | Node::ModuleFn { .. }
        | Node::GroupFn(_)
        | Node::Builtin(_)
        | Node::Fail { .. } => false,
        Node::LocalGroupFn { slot: group, .. } => *group == slot,
        Node::Interpolate(parts, _) => any(parts),
        Node::Array(items) => items.iter().any(|item| match item {
            ArrayNode::Value(value) => reads(value, slot),
            ArrayNode::Conditional { value, condition } => {
                reads(value, slot) || reads(condition, slot)
            }
        }),
        Node::Object(members) => members.iter().any(|member| member_reads(member, slot)),
        Node::Not(operand, _) | Node::Neg(operand, _) => reads(operand, slot),
        Node::Binary { left, right, .. } => reads(left, slot) || reads(right, slot),
        Node::And(left, right, _) | Node::Or(left, right, _) | Node::Default(left, right) => {
            reads(left, slot) || reads(right, slot)
        }
        Node::Call { callee, args, .. } => reads(callee, slot) || any(args),
        Node::CallBuiltin { args, .. }
        | Node::CallModuleFn { args, .. }
        | Node::CallGroupFn { args, .. } => any(args),
        Node::CallLocalGroupFn {
            slot: group, args, ..
        } => *group == slot || any(args),
        // A lambda's body runs in its own frame; it sees this one only
        // through the captures, which are evaluated here.
        Node::Lambda { captures, .. } => any(captures),
        Node::If {
            condition,
            then,
            otherwise,
            ..
        } => reads(condition, slot) || reads(then, slot) || reads(otherwise, slot),
        Node::Match { value, cases, .. } => {
            reads(value, slot) || cases.iter().any(|case| case_reads(case, slot))
        }
        Node::Block { steps, body } => {
            steps.iter().any(|step| match step {
                Step::Set { value, .. } => reads(value, slot),
                Step::Group { captures, .. } => any(captures),
            }) || reads(body, slot)
        }
        Node::Select {
            target, selector, ..
        } => {
            reads(target, slot)
                || match selector {
                    SelectorNode::Index(index)
                    | SelectorNode::MultiIndex(index)
                    | SelectorNode::AttributeIndex(index)
                    | SelectorNode::KeyValueIndex(index) => reads(index, slot),
                    SelectorNode::Filter { condition, .. } => reads(condition, slot),
                    _ => false,
                }
        }
        Node::Update { target, cases, .. } => {
            reads(target, slot)
                || cases.iter().any(|case| {
                    case.path.iter().any(|step| match step {
                        UpdateStepNode::Index(index) => reads(index, slot),
                        UpdateStepNode::Filter { condition, .. } => reads(condition, slot),
                        _ => false,
                    }) || case
                        .condition
                        .as_ref()
                        .is_some_and(|condition| reads(condition, slot))
                        || reads(&case.value, slot)
                })
        }
        Node::As { value, options, .. } => {
            reads(value, slot)
                || options
                    .as_ref()
                    .is_some_and(|options| reads(&options.expr, slot))
        }
        Node::Is { value, .. } => reads(value, slot),
        Node::Metadata {
            value, metadata, ..
        } => reads(value, slot) || reads(metadata, slot),
        Node::With {
            target, updates, ..
        } => reads(target, slot) || updates.iter().any(|(_, value)| reads(value, slot)),
    }
}

fn member_reads(member: &MemberNode, slot: u32) -> bool {
    match member {
        MemberNode::Field {
            key,
            value,
            condition,
        } => {
            matches!(&key.name, KeyNameNode::Dynamic(name) if reads(name, slot))
                || key
                    .attributes
                    .iter()
                    .any(|attribute| member_reads(attribute, slot))
                || reads(value, slot)
                || condition
                    .as_ref()
                    .is_some_and(|condition| reads(condition, slot))
        }
        MemberNode::Spread {
            value, condition, ..
        } => {
            reads(value, slot)
                || condition
                    .as_ref()
                    .is_some_and(|condition| reads(condition, slot))
        }
    }
}

fn case_reads(case: &CaseNode, slot: u32) -> bool {
    pattern_reads(&case.pattern, slot) || reads(&case.body, slot)
}

fn pattern_reads(pattern: &PatternNode, slot: u32) -> bool {
    match pattern {
        PatternNode::Literal { value, .. } => reads(value, slot),
        PatternNode::Regex { regex, .. } => reads(regex, slot),
        PatternNode::Guard { pattern, condition } => {
            pattern_reads(pattern, slot) || reads(condition, slot)
        }
        PatternNode::Array(items) => items.iter().any(|item| pattern_reads(item, slot)),
        PatternNode::Object(fields) => fields.iter().any(|(_, field)| pattern_reads(field, slot)),
        PatternNode::Type { .. }
        | PatternNode::ArrayHeadTail { .. }
        | PatternNode::ObjectHeadTail { .. }
        | PatternNode::Bind(_)
        | PatternNode::Wildcard => false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::{CompileOptions, NoModules, RunOptions, compile, run};

    /// Runs a body and shows the result or the error message.
    fn eval(body: &str) -> String {
        let source = format!("%lina 0.1\noutput application/json\n---\n{body}");
        let parsed = lina_lower::parse(&source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let program = compile(&parsed.module, &NoModules, &CompileOptions::default())
            .unwrap_or_else(|errors| panic!("{body}: {}", errors[0].message));
        match run(&program, &HashMap::new(), &RunOptions::default()) {
            Ok(value) => format!("{value:?}"),
            Err(error) => format!("error: {}", error.message),
        }
    }

    /// Checks `reducer` against the same reducer with every `acc` read
    /// through `(acc default acc)`, which takes the ordinary path.
    #[track_caller]
    fn same_as_ordinary(items: &str, reducer: &str, expected: &str) {
        let fast = eval(&format!("{items} reduce {reducer}"));
        let (params, body) = reducer.split_once("->").expect("a lambda");
        let ordinary = eval(&format!(
            "{items} reduce {params}->{}",
            body.replace("acc", "(acc default acc)")
        ));
        assert_eq!(fast, ordinary, "for {reducer}");
        assert_eq!(fast, expected, "for {reducer}");
    }

    #[test]
    fn append_keeps_each_items_metadata() {
        for op in ["+", "<<"] {
            let script = format!(
                "([1, 2, 3] reduce ((x, acc = []) -> acc {op} (x <~ {{source: x}}))) map $.^source"
            );
            assert_eq!(eval(&script), "[1, 2, 3]");
        }
        same_as_ordinary("[1,2,3]", "((x, acc = []) -> acc << x)", "[1, 2, 3]");
    }

    #[test]
    fn appends_like_the_operators() {
        same_as_ordinary(
            "[1, 2, 1]",
            "((x, acc = {}) -> acc ++ {(\"$(x)\"): x * 10})",
            r#"{"1": 10, "2": 20, "1": 10}"#,
        );
        same_as_ordinary("[[1], [2, 3]]", "((x, acc) -> acc ++ x)", "[1, 2, 3]");
        same_as_ordinary(
            "[1, 2, 3]",
            "((x, acc = []) -> acc + x + [x])",
            "[1, [1], 2, [2], 3, [3]]",
        );
        same_as_ordinary(
            r#"["a", "b"]"#,
            r#"((x, acc = "") -> acc ++ x ++ ";")"#,
            r#""a;b;""#,
        );
        same_as_ordinary(
            "[1, 2, 3, 4]",
            "((x, acc = []) -> if ((x mod 2) == 0) acc + x else acc)",
            "[2, 4]",
        );
        same_as_ordinary(
            "[1, 2]",
            "((x, acc = []) -> do { var y = x * 2 --- acc ++ [y] })",
            "[2, 4]",
        );
    }

    #[test]
    fn falls_back_to_the_operators_for_other_operands() {
        // A number is not text: both paths fail alike.
        let error = eval(r#"[1, 2] reduce ((x, acc = "") -> acc ++ x)"#);
        assert!(error.starts_with("error: "), "{error}");
        assert_eq!(
            error,
            eval(r#"[1, 2] reduce ((x, acc = "") -> (acc default acc) ++ x)"#)
        );
        same_as_ordinary("[1, 2]", "((x, acc = 0) -> acc + x)", "3");
        let error = eval("[1, 2] reduce ((x, acc = []) -> acc ++ x)");
        assert!(error.starts_with("error: "), "{error}");
        assert_eq!(
            error,
            eval("[1, 2] reduce ((x, acc = []) -> (acc default acc) ++ x)")
        );
        assert_eq!(
            eval("[1, 0] reduce ((x, acc = []) -> acc + (1 / x))"),
            eval("[1, 0] reduce ((x, acc = []) -> (acc default acc) + (1 / x))")
        );
    }

    #[test]
    fn keeps_the_default_for_empty_input() {
        assert_eq!(
            eval("[] reduce ((x, acc = {a: 1}) -> acc ++ {b: x})"),
            r#"{"a": 1}"#
        );
        assert_eq!(eval("[] reduce ((x, acc) -> acc ++ x)"), "null");
    }

    #[test]
    fn a_part_that_reads_the_accumulator_takes_the_ordinary_path() {
        assert_eq!(
            eval("[1, 2, 3] reduce ((x, acc = []) -> acc + sizeOf(acc))"),
            "[0, 1, 2]"
        );
    }
}
