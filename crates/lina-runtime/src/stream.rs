//! Running a pipeline one record at a time.
//!
//! A host that streams a payload evaluates a program once to obtain the
//! pipeline's functions (a [`Session`] keeps one run's state: globals, the
//! clock, the step count and the deadline), then feeds every record
//! through the [`Stage`]s and into a [`Fold`] or a writer. Each stage and
//! fold does for one item exactly what the builtin of the same name does
//! for each item of an array, in the same order, with the same index, so
//! the streamed result is the result of the materialized run.

use std::cmp::Ordering;

use lina_tree::{BinaryOp, Span};
use lina_value::{Key, Number, Value};

use crate::compile::Program;
use crate::ctx::RunOptions;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::{BuiltinValue, registry};
use crate::stdlib::util::{
    accepts_args, coerced_text, criterion, function, index_value, no_overload, unable_to_call,
};

/// The state of one run that is fed records from outside.
pub struct Session<'p> {
    interp: Interp<'p>,
}

impl<'p> Session<'p> {
    pub fn new(
        program: &'p Program,
        options: &'p RunOptions,
        inputs: &'p dyn crate::InputSource,
    ) -> Session<'p> {
        Session {
            interp: Interp::new(program, options, inputs),
        }
    }

    /// Evaluates the program's body.
    pub fn run_main(&mut self) -> Result<Value> {
        self.interp.run_main()
    }

    /// The interpreter, to call functions or check limits.
    pub fn interp(&mut self) -> &mut Interp<'p> {
        &mut self.interp
    }
}

/// The module and name of a builtin function value, such as
/// `("lina::Core", "map")`.
pub fn builtin_name(value: &Value) -> Option<(&'static str, &'static str)> {
    let Value::Function(function) = value.plain() else {
        return None;
    };
    let builtin = function.downcast::<BuiltinValue>()?;
    let builtin = registry().get(builtin.id);
    Some((builtin.module, builtin.name))
}

/// The item a multi-value selector (`.*name`) gives for an entry: the value
/// with the key's attributes and namespace.
pub fn selected_item(key: &Key, value: Value) -> Value {
    crate::select::carry_key(key, value)
}

/// A per-item stage of a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    Map,
    Filter,
    FlatMap,
}

impl StageKind {
    pub fn name(self) -> &'static str {
        match self {
            StageKind::Map => "map",
            StageKind::Filter => "filter",
            StageKind::FlatMap => "flatMap",
        }
    }

    /// The stage of the `lina::Core` builtin `name`, as the registry
    /// declares it.
    pub fn from_name(name: &str) -> Option<StageKind> {
        let registry = crate::registry::registry();
        match registry
            .get(registry.lookup(crate::registry::CORE, name)?)
            .streaming
        {
            crate::registry::Streaming::Stage(kind) => Some(kind),
            _ => None,
        }
    }
}

mod projection;
#[doc(hidden)]
pub use projection::{Mapped, Projection, ProjectionPlan};

/// Avoid evaluating user globals while probing the standard pipeline functions.
/// A portable projection must be self-contained, including after loading.
pub fn standalone(program: &Program) -> bool {
    matches!(program.modules.as_slice(), [module] if module.globals.iter()
        .all(|global| matches!(global.kind, crate::compile::GlobalKind::Input(_))))
}

/// The fields a stream pipeline reads before it replaces its input with
/// the first map result. A true flag means the only use is core `sizeOf`.
/// Inspect the resolved callbacks so a user function named `sizeOf` cannot
/// be mistaken for the builtin. An unknown use needs the whole record.
#[doc(hidden)]
pub fn projected_fields(
    program: &Program,
    stages: &[(StageKind, Span)],
) -> Option<Vec<(String, bool)>> {
    use crate::node::{ArrayNode, KeyNameNode, MemberNode, Node};
    use std::collections::BTreeMap;

    use projection::field;
    fn reads<'a>(node: &'a Node, fields: &mut BTreeMap<&'a str, bool>, depth: u8) -> Option<()> {
        // Keep this analysis and the borrowed predicates on a bounded stack.
        let next = depth.checked_sub(1)?;
        match node {
            Node::Const(_) | Node::Local(1) | Node::Capture(_) => {}
            Node::Binary { left, right, .. }
            | Node::And(left, right, _)
            | Node::Or(left, right, _) => {
                reads(left, fields, next)?;
                reads(right, fields, next)?;
            }
            Node::Object(members) => {
                for member in members {
                    let MemberNode::Field {
                        key,
                        value,
                        condition: None,
                    } = member
                    else {
                        return None;
                    };
                    if !matches!(key.name, KeyNameNode::Static(_)) || !key.attributes.is_empty() {
                        return None;
                    }
                    reads(value, fields, next)?;
                }
            }
            Node::Select { .. } => {
                fields.insert(field(node)?, false);
            }
            Node::CallBuiltin { id, args, .. }
                if registry().lookup(crate::registry::CORE, "sizeOf") == Some(*id) =>
            {
                let [arg] = args.as_slice() else { return None };
                fields.entry(field(arg)?).or_insert(true);
            }
            _ => return None,
        }
        Some(())
    }

    let main = program.modules.get(program.main as usize)?.main.as_ref()?;
    let Node::Array(callbacks) = &main.body else {
        return None;
    };
    let mut fields = BTreeMap::new();
    for ((kind, _), callback) in stages.iter().zip(callbacks) {
        let ArrayNode::Value(Node::Lambda { template, .. }) = callback else {
            return None;
        };
        if template.params.is_empty()
            || template
                .params
                .iter()
                .any(|p| p.ty.is_some() || p.default.is_some())
        {
            return None;
        }
        reads(&template.body, &mut fields, 32)?;
        match kind {
            StageKind::Filter => {}
            StageKind::Map => {
                return Some(
                    fields
                        .into_iter()
                        .map(|(name, count)| (name.to_owned(), count))
                        .collect(),
                );
            }
            StageKind::FlatMap => return None,
        }
    }
    None
}

/// One stage: the function and the index of the next item it sees.
pub struct Stage {
    kind: StageKind,
    function: Value,
    index: usize,
    span: Span,
}

impl Stage {
    /// A stage calling `function`; `span` is the call's location.
    pub fn new(kind: StageKind, callback: Value, span: Span) -> Result<Stage> {
        let args = [Value::Null, callback];
        function(&args, 1, kind.name()).map_err(|error| error.at(span))?;
        let [_, callback] = args;
        Ok(Stage {
            kind,
            function: callback,
            index: 0,
            span,
        })
    }

    pub fn kind(&self) -> StageKind {
        self.kind
    }

    /// Feeds one item and appends what the stage produces for it.
    pub fn feed(
        &mut self,
        session: &mut Session<'_>,
        item: Value,
        out: &mut Vec<Value>,
    ) -> Result<()> {
        let interp = session.interp();
        let index = index_value(self.index);
        self.index = self.index.saturating_add(1);
        interp.tick(1)?;
        match self.kind {
            StageKind::Map => out.push(interp.call(&self.function, &[item, index], self.span)?),
            StageKind::Filter => {
                let args = [item, index];
                let keep = interp.call(&self.function, &args, self.span)?;
                if filter_truthy(&keep)? {
                    let [item, _] = args;
                    out.push(item);
                }
            }
            StageKind::FlatMap => {
                let mapped = interp.call(&self.function, &[item, index], self.span)?;
                match mapped.items() {
                    Some(mapped) => {
                        interp.check_len(mapped.len())?;
                        out.extend(mapped);
                    }
                    None => {
                        return Err(crate::message::mismatch(
                            "an Array from the function of `flatMap`",
                            &mapped,
                        )
                        .at(self.span));
                    }
                }
            }
        }
        Ok(())
    }
}

/// `filter`'s reading of its criteria's result.
fn filter_truthy(value: &Value) -> Result<bool> {
    match value.plain() {
        Value::Bool(value) => Ok(*value),
        other => Err(crate::stdlib::util::boolean_expected(
            format!(
                "the criteria of `filter` must return a Boolean, got {}",
                crate::message::described(other)
            ),
            other,
        )),
    }
}

/// A function that reduces a whole pipeline to one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldKind {
    /// `sizeOf(items)`
    Size,
    /// `sum(items)`
    Sum,
    /// `avg(items)`
    Avg,
    /// `sumBy(items, f)`
    SumBy,
    /// `countBy(items, f)`
    CountBy,
    /// `maxBy(items, f)`
    MaxBy,
    /// `minBy(items, f)`
    MinBy,
    /// `items[0]`
    First,
    /// `firstWith(items, f)`
    FirstWith,
    /// `some(items, f)`
    Some,
    /// `every(items, f)`
    Every,
    /// `items reduce f`
    Reduce,
    /// `isEmpty(items)`
    IsEmpty,
    /// `items contains x`
    Contains,
    /// `items joinBy separator`
    JoinBy,
    /// `items find x`
    Find,
}

impl FoldKind {
    /// The function's name; `First` is the selector `[0]`.
    pub fn name(self) -> &'static str {
        match self {
            FoldKind::Size => "sizeOf",
            FoldKind::Sum => "sum",
            FoldKind::Avg => "avg",
            FoldKind::SumBy => "sumBy",
            FoldKind::CountBy => "countBy",
            FoldKind::MaxBy => "maxBy",
            FoldKind::MinBy => "minBy",
            FoldKind::First => "[0]",
            FoldKind::FirstWith => "firstWith",
            FoldKind::Some => "some",
            FoldKind::Every => "every",
            FoldKind::Reduce => "reduce",
            FoldKind::IsEmpty => "isEmpty",
            FoldKind::Contains => "contains",
            FoldKind::JoinBy => "joinBy",
            FoldKind::Find => "find",
        }
    }

    /// The fold for a builtin, by its module and name, and its number of
    /// arguments, as the registry declares it.
    pub fn of_builtin(module: &str, name: &str, args: usize) -> Option<FoldKind> {
        let registry = crate::registry::registry();
        let kind = match registry.get(registry.lookup(module, name)?).streaming {
            crate::registry::Streaming::Fold(kind) => kind,
            _ => return None,
        };
        (kind.arity() == args).then_some(kind)
    }

    /// The number of arguments, counting the items.
    pub fn arity(self) -> usize {
        match self {
            FoldKind::Size
            | FoldKind::Sum
            | FoldKind::Avg
            | FoldKind::IsEmpty
            | FoldKind::First => 1,
            _ => 2,
        }
    }

    /// Whether the fold may stop before the last item.
    pub fn short_circuits(self) -> bool {
        matches!(
            self,
            FoldKind::First
                | FoldKind::FirstWith
                | FoldKind::Some
                | FoldKind::Every
                | FoldKind::IsEmpty
                | FoldKind::Contains
        )
    }
}

enum FoldState {
    Count(usize),
    Sum(Option<Number>),
    Avg {
        total: Number,
        count: usize,
    },
    Total(Value),
    /// The best key and item so far; `alone` while only one item came.
    Best {
        best: Option<(Value, Value)>,
        alone: bool,
    },
    Found(Option<Value>),
    Flag(bool),
    Accumulator(Option<crate::accumulate::Acc>),
    Text(Option<String>),
    Indexes(Vec<Value>),
}

/// The running state of a fold over the items of a pipeline.
pub struct Fold {
    kind: FoldKind,
    /// The second argument: a callback, the value to find, the separator.
    arg: Value,
    separator: String,
    index: usize,
    state: FoldState,
    done: bool,
    span: Span,
}

impl Fold {
    /// A fold; `arg` is the function's second argument, if it has one.
    pub fn new(kind: FoldKind, arg: Option<Value>, span: Span) -> Result<Fold> {
        let arg = arg.unwrap_or(Value::Null);
        let check = |count: usize, name: &str| -> Result<()> {
            if accepts_args(&arg, count) {
                Ok(())
            } else {
                Err(unable_to_call(name, &[Value::array(Vec::new()), arg.clone()]).at(span))
            }
        };
        // A function that needs more arguments than the fold gives it fails
        // before the first item, as the call that does not stream does.
        let at_most = |count: usize, name: &str| -> Result<()> {
            function(&[Value::Null, arg.clone()], 1, name).map_err(|e| e.at(span))?;
            match arg.plain() {
                Value::Function(function) if function.min_arity() > count => {
                    Err(unable_to_call(name, &[Value::array(Vec::new()), arg.clone()]).at(span))
                }
                _ => Ok(()),
            }
        };
        let mut separator = String::new();
        let state = match kind {
            FoldKind::Size => FoldState::Count(0),
            FoldKind::Sum => FoldState::Sum(None),
            FoldKind::Avg => FoldState::Avg {
                total: Number::ZERO,
                count: 0,
            },
            FoldKind::SumBy => {
                check(1, "sumBy")?;
                FoldState::Total(Value::Number(Number::from_i64(0)))
            }
            FoldKind::CountBy => {
                check(1, "countBy")?;
                FoldState::Count(0)
            }
            FoldKind::MaxBy | FoldKind::MinBy => {
                // The criteria gets the item and its index.
                at_most(2, kind.name())?;
                FoldState::Best {
                    best: None,
                    alone: false,
                }
            }
            FoldKind::First => FoldState::Found(None),
            FoldKind::FirstWith => {
                check(1, "firstWith").or_else(|_| check(2, "firstWith"))?;
                FoldState::Found(None)
            }
            FoldKind::Some => {
                check(1, "some")?;
                FoldState::Flag(false)
            }
            FoldKind::Every => {
                check(1, "every")?;
                FoldState::Flag(true)
            }
            FoldKind::Reduce => {
                at_most(2, "reduce")?;
                FoldState::Accumulator(None)
            }
            FoldKind::IsEmpty => FoldState::Flag(true),
            FoldKind::Contains => FoldState::Flag(false),
            FoldKind::JoinBy => {
                separator = coerced_text(&arg)
                    .ok_or_else(|| {
                        crate::eval::expected("joinBy", 1, "String", Some(&arg)).at(span)
                    })?
                    .to_string();
                FoldState::Text(None)
            }
            FoldKind::Find => FoldState::Indexes(Vec::new()),
        };
        Ok(Fold {
            kind,
            arg,
            separator,
            index: 0,
            state,
            done: false,
            span,
        })
    }

    pub fn kind(&self) -> FoldKind {
        self.kind
    }

    /// Whether the result is known, so later items need not be read.
    pub fn done(&self) -> bool {
        self.done
    }

    /// Feeds the next item.
    pub fn feed(&mut self, session: &mut Session<'_>, item: Value) -> Result<()> {
        if self.done {
            return Ok(());
        }
        let span = self.span;
        let index = self.index;
        self.index = self.index.saturating_add(1);
        let interp = session.interp();
        match (&mut self.state, self.kind) {
            (FoldState::Count(count), FoldKind::Size) => *count = (*count).saturating_add(1),
            (FoldState::Sum(total), _) => {
                let number = number_item(&item)?;
                *total = Some(match total.take() {
                    None => number,
                    Some(total) => total.add(&number)?,
                });
            }
            (FoldState::Avg { total, count }, _) => {
                let number = number_item(&item)?;
                *total = total.add(&number)?;
                *count = (*count).saturating_add(1);
            }
            (FoldState::Total(total), _) => {
                interp.tick(1)?;
                let selected = interp.call(&self.arg, std::slice::from_ref(&item), span)?;
                if !matches!(selected.plain(), Value::Number(_)) {
                    return Err(crate::stdlib::util::expecting("Number", &selected));
                }
                *total = crate::ops::binary(interp, BinaryOp::Add, total, &selected)?;
            }
            (FoldState::Count(count), _) => {
                interp.tick(1)?;
                let result = interp.call(&self.arg, std::slice::from_ref(&item), span)?;
                if criterion(&result)? {
                    *count = (*count).saturating_add(1);
                }
            }
            (FoldState::Best { best, alone }, kind) => {
                interp.tick(1)?;
                let key = interp.call(&self.arg, &[item.clone(), index_value(index)], span)?;
                let want = if kind == FoldKind::MaxBy {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
                if crate::stdlib::core::numbers::extreme_replaces(
                    &key,
                    best.as_ref().map(|(current, _)| current),
                    want,
                )? {
                    *alone = best.is_none();
                    *best = Some((key, item));
                } else {
                    *alone = false;
                }
            }
            (FoldState::Found(found), FoldKind::First) => {
                *found = Some(item);
                self.done = true;
            }
            (FoldState::Found(found), _) => {
                interp.tick(1)?;
                let result = interp.call(&self.arg, &[item.clone(), index_value(index)], span)?;
                if criterion(&result)? {
                    *found = Some(item);
                    self.done = true;
                }
            }
            (FoldState::Flag(flag), FoldKind::Some | FoldKind::Every) => {
                interp.tick(1)?;
                let result = interp.call(&self.arg, std::slice::from_ref(&item), span)?;
                let stop = self.kind == FoldKind::Some;
                if criterion(&result)? == stop {
                    *flag = stop;
                    self.done = true;
                }
            }
            (FoldState::Flag(flag), FoldKind::IsEmpty) => {
                *flag = false;
                self.done = true;
            }
            (FoldState::Flag(flag), _) => {
                if crate::ops::equals(&item, &self.arg) {
                    *flag = true;
                    self.done = true;
                }
            }
            (FoldState::Accumulator(accumulator), _) => {
                *accumulator = Some(crate::accumulate::feed(
                    interp,
                    &self.arg,
                    accumulator.take(),
                    item,
                    span,
                )?);
            }
            (FoldState::Text(text), _) => {
                let part = match item.plain() {
                    Value::Array(_) | Value::Object(_) | Value::Range(_) | Value::Function(_) => {
                        return Err(no_overload(
                            "joinBy",
                            &[Value::array(vec![item.clone()]), self.arg.clone()],
                        )
                        .at(span));
                    }
                    _ => coerced_text(&item).ok_or_else(|| {
                        crate::stdlib::core::collections::join_item_error(&item).at(span)
                    })?,
                };
                let length = text
                    .as_ref()
                    .map_or(0, |prev| prev.len().saturating_add(self.separator.len()))
                    .saturating_add(part.len());
                interp.check_string_len(length).map_err(|e| e.at(span))?;
                match text {
                    None => *text = Some(part.to_string()),
                    Some(text) => {
                        text.push_str(&self.separator);
                        text.push_str(&part);
                    }
                }
            }
            (FoldState::Indexes(indexes), _) => {
                if crate::ops::equals(&item, &self.arg) {
                    interp
                        .check_len(indexes.len().saturating_add(1))
                        .map_err(|e| e.at(span))?;
                    indexes.push(Value::from(index));
                }
            }
        }
        Ok(())
    }

    /// The fold's result after the last item.
    pub fn finish(self, session: &mut Session<'_>) -> Result<Value> {
        Ok(match self.state {
            FoldState::Count(count) => index_value(count),
            FoldState::Sum(total) => match total {
                Some(total) => Value::Number(total.canonical()),
                None => Value::from(0i64),
            },
            FoldState::Avg { total, count } => {
                if count == 0 {
                    return Err(
                        RuntimeError::from(lina_value::ArithmeticError::DivisionByZero)
                            .at(self.span),
                    );
                }
                Value::Number(total.div(&Number::from_usize(count))?)
            }
            FoldState::Total(total) => total,
            FoldState::Best { best, alone } => {
                if let (true, Some((key, _))) = (alone, &best) {
                    crate::ops::check_ordered(key, "compare").map_err(|e| e.at(self.span))?;
                }
                best.map(|(_, item)| item).unwrap_or(Value::Null)
            }
            FoldState::Found(found) => found.unwrap_or(Value::Null),
            FoldState::Flag(flag) => Value::Bool(flag),
            FoldState::Accumulator(Some(value)) => value.into_value(),
            FoldState::Accumulator(None) => session
                .interp()
                .param_default(&self.arg, 1, self.span)?
                .unwrap_or(Value::Null),
            FoldState::Text(text) => Value::string(text.unwrap_or_default()),
            FoldState::Indexes(indexes) => Value::array(indexes),
        })
    }
}

/// An item of `sum` or `avg`, which do not coerce: `sum(["1"])` fails.
fn number_item(item: &Value) -> Result<Number> {
    item.as_number()
        .cloned()
        .ok_or_else(|| crate::message::mismatch("Number", item))
}
