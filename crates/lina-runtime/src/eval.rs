//! The evaluator.

// Allowed: slots and captures are indexed by numbers the compiler allocated
// for the frame, and counters are bounded by the run's limits.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Instant;

use lina_tree::Span;
use lina_value::{Attributes, Callable, Function, Items, Key, Number, Object, Str, Value, Zoned};

use crate::compile::{GlobalKind, Program};
use crate::ctx::{RunOptions, Watch};
use crate::error::{ErrorKind, Result, RuntimeError, TraceFrame};
use crate::node::*;
use crate::registry::{BuiltinId, BuiltinValue, registry};
use crate::{coerce, ops, select, typecheck, update};

/// The top-level program and inputs can be borrowed (including streaming
/// inputs). Programs started by `eval` own theirs in `ScriptOrigin`. Keep
/// their globals separately so a function cannot keep its own slot alive.
pub(crate) struct ScriptScope<'p> {
    root: (&'p Program, &'p dyn crate::InputSource),
    suspended: Vec<Suspended>,
}

struct Suspended {
    origin: Arc<ScriptOrigin>,
    globals: Vec<Vec<GlobalState>>,
}

impl<'p> ScriptScope<'p> {
    fn take(&mut self) -> Self {
        Self {
            root: self.root,
            suspended: std::mem::take(&mut self.suspended),
        }
    }

    fn remove(&mut self, origin: &Arc<ScriptOrigin>) -> Option<Suspended> {
        let index = self
            .suspended
            .iter()
            .rposition(|item| Arc::ptr_eq(&item.origin, origin))?;
        Some(self.suspended.swap_remove(index))
    }
}

/// Identity belongs to a run, not to the compiled program. A host may
/// carry a Function into a different run of the same script.
pub(crate) enum ScriptOrigin {
    Root,
    Evaluated {
        program: Arc<Program>,
        inputs: Arc<dyn crate::InputSource + Send>,
    },
}

impl std::fmt::Debug for ScriptOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptOrigin").finish_non_exhaustive()
    }
}

/// A closure created by a lambda or a `do`-block `fun`.
#[derive(Debug)]
pub(crate) struct Closure {
    pub(crate) origin: Arc<ScriptOrigin>,
    pub template: Arc<Template>,
    pub captures: Arc<[Value]>,
    pub group: Option<Arc<GroupInstance>>,
}

impl Callable for Closure {
    fn name(&self) -> Option<&str> {
        self.template.name.as_deref()
    }

    fn for_each_value_mut(&mut self, f: &mut dyn FnMut(&mut Value)) {
        if let Some(captures) = Arc::get_mut(&mut self.captures) {
            captures.iter_mut().for_each(&mut *f);
        }
        if let Some(group) = self.group.as_mut().and_then(Arc::get_mut)
            && let Some(captures) = Arc::get_mut(&mut group.captures)
        {
            captures.iter_mut().for_each(f);
        }
    }

    fn arity(&self) -> usize {
        self.template.params.len()
    }

    fn min_arity(&self) -> usize {
        required_params(&self.template)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn hash_identity(&self, state: &mut dyn std::hash::Hasher) {
        if let Some(group) = &self.group {
            state.write_usize(Arc::as_ptr(group) as usize);
            state.write_usize(Arc::as_ptr(&self.template) as usize);
        } else {
            state.write_usize(std::ptr::from_ref(self) as usize);
        }
    }

    /// A `do`-block function is read as a new closure each time; the reads
    /// of one function of one block instance are the same function.
    fn same(&self, other: &dyn Callable) -> bool {
        let Some(other) = other.as_any().downcast_ref::<Closure>() else {
            return false;
        };
        match (&self.group, &other.group) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) && Arc::ptr_eq(&self.template, &other.template),
            _ => false,
        }
    }

    fn param_names(&self) -> Vec<Str> {
        self.template
            .params
            .iter()
            .map(|param| param.name.clone())
            .collect()
    }

    fn param_types(&self) -> Vec<Option<String>> {
        self.template
            .params
            .iter()
            .map(|param| param.ty.as_ref().map(|ty| ty.name()))
            .collect()
    }
}

/// The parameters a call of `template` must pass: those without a default.
fn required_params(template: &Template) -> usize {
    template
        .params
        .iter()
        .filter(|param| param.default.is_none())
        .count()
}

/// The shared state of a group of `do`-block functions.
#[derive(Debug)]
pub(crate) struct GroupInstance {
    pub def: Arc<GroupDef>,
    pub captures: Arc<[Value]>,
}

/// A module-level function used as a value.
#[derive(Debug)]
pub(crate) struct ModuleFunction {
    pub(crate) origin: Arc<ScriptOrigin>,
    pub module: ModuleIdx,
    pub index: u32,
    pub name: Str,
    pub arity: usize,
    /// The function's overloads, in declaration order.
    pub overloads: Vec<Arc<Template>>,
    /// For a `fun` of a `do` block, its group, whose captures the
    /// overloads run with.
    pub group: Option<Arc<GroupInstance>>,
}

impl Callable for ModuleFunction {
    /// An overloaded function prints, for each position, the names its
    /// overloads give that parameter: `(arg0:a | a, arg1:b) -> ???`.
    fn printed_params(&self) -> Option<String> {
        if self.overloads.len() < 2 {
            return None;
        }
        let params = (0..self.arity)
            .map(|index| {
                let names: Vec<&str> = self
                    .overloads
                    .iter()
                    .filter_map(|template| template.params.get(index))
                    .map(|param| &*param.name)
                    .collect();
                format!("arg{index}:{}", names.join(" | "))
            })
            .collect::<Vec<_>>();
        Some(params.join(", "))
    }

    fn param_types(&self) -> Vec<Option<String>> {
        self.overloads
            .first()
            .map(|template| {
                template
                    .params
                    .iter()
                    .map(|param| param.ty.as_ref().map(|ty| ty.name()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn param_names(&self) -> Vec<Str> {
        self.overloads
            .first()
            .map(|template| {
                template
                    .params
                    .iter()
                    .map(|param| param.name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn name(&self) -> Option<&str> {
        Some(&self.name)
    }

    fn arity(&self) -> usize {
        self.arity
    }

    fn min_arity(&self) -> usize {
        self.overloads
            .iter()
            .map(|template| required_params(template))
            .min()
            .unwrap_or(0)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn hash_identity(&self, state: &mut dyn std::hash::Hasher) {
        state.write_usize(Arc::as_ptr(&self.origin) as usize);
        state.write_u32(self.module);
        state.write_u32(self.index);
        if let Some(group) = &self.group {
            state.write_usize(Arc::as_ptr(group) as usize);
        }
    }

    /// A module or `do`-block function is a new value each time its name is
    /// read; reads of one function (of one block instance) are the same.
    fn same(&self, other: &dyn Callable) -> bool {
        let Some(other) = other.as_any().downcast_ref::<ModuleFunction>() else {
            return false;
        };
        let same_group = match (&self.group, &other.group) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.origin, &other.origin)
            && self.module == other.module
            && self.index == other.index
            && same_group
    }
}

enum GlobalState {
    Pending,
    Running,
    Done(Value),
    Failed(RuntimeError),
}

/// The state of one run. Builtins receive it to call functions, count
/// steps and reach the host.
pub struct Interp<'p> {
    pub(crate) origin: Arc<ScriptOrigin>,
    scope: ScriptScope<'p>,
    program: &'p Program,
    options: &'p RunOptions,
    inputs: &'p dyn crate::InputSource,
    globals: Vec<Vec<GlobalState>>,
    depth: usize,
    /// The deepest `depth` reached.
    peak_depth: usize,
    /// How many calls the run has made, and the number of the one in
    /// progress (0 in the script's body), for probes.
    calls: u64,
    call: u64,
    /// How deeply `eval` is nested in the current call; every
    /// [`NODE_GROW_EVERY`] levels it makes sure the stack has room.
    node_depth: u32,
    steps: u64,
    /// The size of the arguments builtins were called with: see
    /// [`Interp::count_work`].
    work: u64,
    watch: Watch,
    /// The fixed `now()` of the run; `None` without a clock and a time the
    /// host passed.
    now: Option<Zoned>,
    /// Initialized only by a script that asks for randomness.
    random: Option<Random>,
    /// Reuse the last dynamic pattern across rows, without retaining every distinct input.
    pub(crate) last_regex: std::cell::RefCell<Option<lina_value::RegexValue>>,
    trace: Vec<TraceFrame>,
    /// The arrays that conditions look items up in (see `lookup`).
    pub(crate) lookups: crate::lookup::Lookups,
}

/// Only defaults and locals require a private, writable frame.
enum Slots<'a> {
    Borrowed(&'a [Value]),
    Owned(Arguments),
}

impl std::ops::Deref for Slots<'_> {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        match self {
            Self::Borrowed(args) => args,
            Self::Owned(slots) => slots,
        }
    }
}

impl std::ops::DerefMut for Slots<'_> {
    fn deref_mut(&mut self) -> &mut [Value] {
        if let Self::Borrowed(args) = self {
            *self = Self::Owned(args.iter().cloned().collect());
        }
        let Self::Owned(slots) = self else {
            unreachable!()
        };
        slots
    }
}

pub(crate) struct Frame<'f> {
    // With no defaults to fill or locals to bind the arguments are the
    // entire frame. Borrow them for the duration of this call.
    slots: Slots<'f>,
    /// Function groups of `do` blocks, by the slot the compiler assigned.
    groups: Vec<(u32, Arc<GroupInstance>)>,
    captures: &'f [Value],
    group: Option<&'f Arc<GroupInstance>>,
    template: &'f Arc<Template>,
}

/// A closure's call frame, for evaluating parts of its body one by one.
pub(crate) struct ClosureFrame<'i, 'p, 'f> {
    interp: &'i mut Interp<'p>,
    frame: Frame<'f>,
}

impl<'p> ClosureFrame<'_, 'p, '_> {
    pub(crate) fn eval(&mut self, node: &Node) -> Result<Value> {
        self.interp.eval(node, &mut self.frame)
    }

    pub(crate) fn condition(&mut self, node: &Node, span: Span) -> Result<bool> {
        self.interp.condition(node, &mut self.frame, span)
    }

    pub(crate) fn run_steps(&mut self, steps: &[Step]) -> Result<()> {
        self.interp.run_steps(steps, &mut self.frame)
    }

    pub(crate) fn interp(&mut self) -> &mut Interp<'p> {
        self.interp
    }
}

/// The work an operator or a conversion does on `value`, for the deadline
/// checks of [`Interp::work`]: the bytes of a text or a binary, and of the
/// digits of a long number. An operator counts no step, so without this a
/// script of operators on long numbers or texts never checks its deadline.
fn operand_work(value: &Value) -> u64 {
    match value.plain() {
        Value::String(text) | Value::Uri(text) => text.len() as u64,
        Value::Binary(bytes) => bytes.len() as u64,
        Value::Number(number) => number.heap_bytes(),
        _ => 0,
    }
}

/// How many fields [`field_place`] follows. Each selector of a longer chain
/// tries again from its end, so this also bounds that work and the nesting.
const MAX_PLACE_FIELDS: u32 = 8;

/// The value of a local or captured variable, or of a field in it
/// (`item.meta.score`), where it is: evaluating the selectors one by one
/// copies and drops every value on the way. `None` for any other node, and
/// for a field of anything but an object or null or under a key with
/// attributes, which the value would carry.
fn field_place<'f>(node: &Node, frame: &'f Frame<'_>, fields: u32) -> Option<&'f Value> {
    match node {
        Node::Local(slot) => frame.slots.get(*slot as usize),
        Node::Capture(index) => frame.captures.get(*index as usize),
        Node::Select {
            target,
            selector: SelectorNode::Field(name),
            modifier: lina_tree::SelectorModifier::None,
            ..
        } if fields > 0 => match field_place(target, frame, fields - 1)?.plain() {
            Value::Null => Some(&lina_value::NULL),
            Value::Object(object) => {
                match object.get_entry(&name.name, name.namespace_uri.as_deref()) {
                    None => Some(&lina_value::NULL),
                    Some((key, value)) => key
                        .attributes
                        .as_ref()
                        .is_none_or(|attributes| attributes.is_empty())
                        .then_some(value),
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether walking `value` can take long: it is an array or an object.
fn is_container(value: &Value) -> bool {
    matches!(value.plain(), Value::Array(_) | Value::Object(_))
}

pub(crate) fn not_boolean(what: &str, value: &Value) -> RuntimeError {
    let error = RuntimeError::type_error(format!(
        "{what} must be a Boolean, got {}",
        crate::message::described(value)
    ))
    .with_kind_label(crate::error::kind::TYPE_MISMATCH);
    match crate::stdlib::util::as_type_help(value, &lina_value::Type::Boolean) {
        Some(help) => error.with_help(help),
        None => error,
    }
}

/// Most calls pass only a value, a pair, or an indexed value and context.
/// Keep these inline, including across jumps in a tail-recursive function.
type Arguments = smallvec::SmallVec<[Value; 3]>;

/// The outcome of evaluating a node in tail position.
enum Flow {
    Value(Value),
    /// A call of the current function in tail position, with its arguments.
    TailCall(Arguments),
}

const STACK_RED_ZONE: usize = 256 * 1024;
/// How many nested `eval`s may run between two checks of the stack, and
/// the room they need: generous for unoptimized builds.
const NODE_GROW_EVERY: u32 = 4;
const NODE_RED_ZONE: usize = 256 * 1024;

/// Runs `f` with at least `red_zone` bytes of stack, on a new stack segment
/// when the thread has less left. Growing only when the stack runs low
/// keeps ordinary runs on the host's own stack, where a JVM needs its
/// callbacks to run.
fn with_room<T>(red_zone: usize, f: impl FnOnce() -> Result<T>) -> Result<T> {
    stacker::maybe_grow(red_zone, STACK_SEGMENT, f)
}
const STACK_SEGMENT: usize = 8 * 1024 * 1024;

impl<'p> Interp<'p> {
    pub(crate) fn new(
        program: &'p Program,
        options: &'p RunOptions,
        inputs: &'p dyn crate::InputSource,
    ) -> Interp<'p> {
        let globals = program
            .modules
            .iter()
            .map(|module| {
                module
                    .globals
                    .iter()
                    .map(|_| GlobalState::Pending)
                    .collect()
            })
            .collect();
        let now = options.now.clone().or_else(|| {
            lina_value::clock::now()
                .and_then(|now| jiff::Timestamp::try_from(now).ok())
                .map(|now| now.to_zoned(options.time_zone.clone()))
        });
        Interp {
            origin: Arc::new(ScriptOrigin::Root),
            scope: ScriptScope {
                root: (program, inputs),
                suspended: Vec::new(),
            },
            program,
            options,
            inputs,
            globals,
            depth: 0,
            peak_depth: 0,
            calls: 0,
            call: 0,
            node_depth: 0,
            steps: 0,
            work: 0,
            watch: Watch::new(options).until(inputs.deadline()),
            now,
            random: None,
            last_regex: Default::default(),
            trace: Vec::new(),
            lookups: Default::default(),
        }
    }

    pub fn options(&self) -> &RunOptions {
        self.options
    }

    /// The program being run.
    pub fn program(&self) -> &'p Program {
        self.program
    }

    /// The fixed `now()` of this run; an error on a host without a clock
    /// that passed no time.
    pub fn now(&self) -> Result<&Zoned> {
        self.now
            .as_ref()
            .ok_or_else(|| RuntimeError::no_clock("`now()`"))
    }

    /// A pseudo-random number in `[0, 1)`, from the run's seed.
    pub fn random(&mut self) -> f64 {
        let mut bytes = [0u8; 8];
        self.random_bytes(&mut bytes);
        (u64::from_le_bytes(bytes) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Pseudo-random bytes, from the run's seed: every bit of them.
    pub fn random_bytes(&mut self, out: &mut [u8]) {
        self.random
            .get_or_insert_with(|| Random::for_run(self.options.random_seed))
            .fill(out);
    }

    /// The interpreter of a script that `eval` or `run` starts, counting
    /// on from the steps and call depth of the run that starts it.
    pub(crate) fn counting_from(mut self, counted: crate::EvalStats) -> Interp<'p> {
        self.steps = counted.steps;
        self.depth = counted.peak_depth;
        self.peak_depth = counted.peak_depth;
        self
    }

    /// Transfer the slots, including Running markers for globals being
    /// initialized, so a callback can re-enter us during a nested call.
    pub(crate) fn suspend(&mut self) -> ScriptScope<'p> {
        self.scope.suspended.push(Suspended {
            origin: self.origin.clone(),
            globals: std::mem::take(&mut self.globals),
        });
        self.scope.take()
    }

    pub(crate) fn resume(&mut self, mut scope: ScriptScope<'_>) -> Result<()> {
        self.globals = scope
            .remove(&self.origin)
            .ok_or_else(|| RuntimeError::internal("missing script bindings for the caller"))?
            .globals;
        self.scope.suspended = scope.suspended;
        Ok(())
    }

    pub(crate) fn evaluate<'a: 'p>(
        &mut self,
        scope: &mut ScriptScope<'a>,
        write_output: bool,
    ) -> Result<Value> {
        self.scope = scope.take();
        let result = self.force_main_vars().and_then(|()| self.run_main());
        // A written result or a plain scalar cannot expose this script's
        // functions or named types to its caller.
        if !write_output
            && let Ok(value) = &result
            && matches!(
                value.plain(),
                Value::Array(_) | Value::Object(_) | Value::Function(_) | Value::Type(_)
            )
            && (Arc::strong_count(&self.origin) > 1
                || self
                    .program
                    .modules
                    .iter()
                    .any(|module| !module.declared_types.is_empty()))
        {
            self.scope.suspended.push(Suspended {
                origin: self.origin.clone(),
                globals: std::mem::take(&mut self.globals),
            });
        }
        scope.suspended = std::mem::take(&mut self.scope.suspended);
        result
    }

    /// Calls in either direction use the defining script's slots and
    /// inputs. Limits, cancellation, random state and clock belong to the
    /// caller, including when a call fails.
    fn in_script<T>(
        &mut self,
        origin: &Arc<ScriptOrigin>,
        call: impl FnOnce(&mut Interp<'_>) -> Result<T>,
    ) -> Result<T> {
        let saved = self.scope.remove(origin).ok_or_else(|| {
            RuntimeError::type_error("the function belongs to a different script run")
        })?;
        let (program, inputs) = match origin.as_ref() {
            ScriptOrigin::Evaluated { program, inputs } => {
                (program.as_ref(), inputs.as_ref() as &dyn crate::InputSource)
            }
            ScriptOrigin::Root => self.scope.root,
        };
        let mut child = Interp {
            program,
            inputs,
            origin: saved.origin,
            globals: saved.globals,
            scope: self.suspend(),
            watch: self.watch.clone(),
            now: self.now.clone(),
            random: self.random.clone(),
            last_regex: Default::default(),
            trace: Vec::new(),
            lookups: Default::default(),
            ..*self
        };
        let result = call(&mut child);
        self.count_script(child.stats());
        self.resume(child.suspend())?;
        self.random = child.random;
        self.work = child.work;
        self.calls = child.calls;
        result
    }

    /// The steps taken so far and the current call depth, for a script
    /// this run starts ([`crate::ScriptRequest::counted`]).
    pub(crate) fn counted(&self) -> crate::EvalStats {
        crate::EvalStats {
            steps: self.steps,
            peak_depth: self.depth,
        }
    }

    /// Takes over the counters of a script this run started: its steps
    /// count as the run's own.
    pub(crate) fn count_script(&mut self, counted: crate::EvalStats) {
        self.steps = self.steps.max(counted.steps);
        self.peak_depth = self.peak_depth.max(counted.peak_depth);
    }

    /// What the run has done so far: steps and the deepest call nesting.
    pub fn stats(&self) -> crate::EvalStats {
        crate::EvalStats {
            steps: self.steps,
            peak_depth: self.peak_depth,
        }
    }

    const STEP_INTERVAL: u64 = 4096;

    /// One stage step and one closure entry per callback, plus each
    /// builtin. If a check falls inside the row, leave all counters alone
    /// so the interpreter can perform it at the exact original operation.
    pub(crate) fn charge_projection(&mut self, calls: u64, builtins: u64, work: u64) -> bool {
        let steps = self.steps.saturating_add(2 * calls + builtins);
        let work = self.work.saturating_add(work);
        if self.options.probe.is_some()
            || self.depth >= self.options.limits.max_call_depth
            || steps > self.options.limits.max_steps
            || self.steps / Self::STEP_INTERVAL != steps / Self::STEP_INTERVAL
            || self.work >> 16 != work >> 16
        {
            return false;
        }
        self.steps = steps;
        self.work = work;
        self.calls += calls;
        self.peak_depth = self.peak_depth.max(self.depth + 1);
        true
    }

    /// Counts work done by a builtin, and checks the step limit, the
    /// deadline and cancellation.
    pub fn tick(&mut self, steps: u64) -> Result<()> {
        let before = self.steps;
        self.steps = self.steps.saturating_add(steps);
        if self.steps > self.options.limits.max_steps {
            return Err(RuntimeError::limit(format!(
                "the run exceeded its limit of {} evaluation steps",
                self.options.limits.max_steps
            )));
        }
        if before / Self::STEP_INTERVAL != self.steps / Self::STEP_INTERVAL {
            self.check_interrupt()?;
        }
        Ok(())
    }

    /// Charge the logical iterations of a constant-time range operation.
    /// Reach the first interruption checkpoint before a later step limit,
    /// and never charge past the first step the limit would have rejected.
    pub(crate) fn tick_range(&mut self, count: usize) -> Result<()> {
        let left = self.options.limits.max_steps.saturating_sub(self.steps);
        let steps = (count as u64).min(left.saturating_add(1));
        let next = Self::STEP_INTERVAL - self.steps % Self::STEP_INTERVAL;
        if steps > next {
            self.tick(next)?;
            self.tick(steps - next)
        } else {
            self.tick(steps)
        }
    }

    /// Counts the callbacks for `items` items that a builtin answered
    /// without making them (see `lookup`), as [`Interp::tick`] and the calls
    /// would. Returns false, and counts nothing, when making them would
    /// reach the step or the depth limit.
    pub(crate) fn count_skipped_calls(&mut self, items: usize) -> Result<bool> {
        let limits = &self.options.limits;
        // One step for the item and one for the call.
        let steps = (items as u64).saturating_mul(2);
        if self.depth >= limits.max_call_depth
            || self.steps.saturating_add(steps) > limits.max_steps
        {
            return Ok(false);
        }
        self.peak_depth = self.peak_depth.max(self.depth + 1);
        self.calls += items as u64;
        self.tick(steps)?;
        Ok(true)
    }

    /// Counts the size of a builtin's arguments (bytes of text and binary,
    /// items of arrays and objects), and checks the deadline and
    /// cancellation once per 65,536 of them. A builtin counts one step
    /// however large its arguments: without this, `upper` of a long string
    /// called in a loop runs thousands of times between two checks.
    pub(crate) fn count_work(&mut self, args: &[Value]) -> Result<()> {
        let size = args
            .iter()
            .map(|arg| match arg.plain() {
                Value::String(text) | Value::Uri(text) => text.len(),
                Value::Binary(bytes) => bytes.len(),
                Value::Array(items) => items.len(),
                Value::Object(object) => object.len(),
                _ => 0,
            })
            .fold(0u64, |sum, size| sum.saturating_add(size as u64));
        self.work(size)
    }

    /// Counts `amount` of work a builtin does as it goes (bytes of text it
    /// went through, items it built), and checks the deadline and
    /// cancellation once per 65,536 of it: for a builtin whose one call
    /// on a large argument takes long (`replace` with many matches).
    pub fn work(&mut self, amount: impl TryInto<u64>) -> Result<()> {
        let before = self.work;
        self.work = before.saturating_add(amount.try_into().unwrap_or(u64::MAX));
        if before >> 16 != self.work >> 16 {
            self.check_interrupt()?;
        }
        Ok(())
    }

    pub(crate) fn check_interrupt(&self) -> Result<()> {
        self.watch.check()
    }

    /// Fails with `LR011` when a walk over a value (equality, order,
    /// hashing, a type test) stopped at the run's deadline or cancellation
    /// ([`lina_value::WalkBudget`]): its answer is meaningless, so the run
    /// must not go on with it. Checked where such answers are used: after
    /// every builtin and callback, after operators and type tests on
    /// arrays and objects, and before the run's result is returned.
    pub(crate) fn check_walks(&self) -> Result<()> {
        if lina_value::take_stopped_walk() {
            self.watch.check()?;
            return Err(RuntimeError::new(
                ErrorKind::Cancelled,
                "the run exceeded its time limit",
            ));
        }
        Ok(())
    }

    /// The run's deadline and cancel flag, for work a builtin hands to
    /// its host (`write`).
    pub fn watch(&self) -> &Watch {
        &self.watch
    }

    /// Fails when a collection would exceed the size limit.
    pub fn check_len(&self, len: usize) -> Result<()> {
        if len > self.options.limits.max_collection_len {
            Err(RuntimeError::items_limit(
                self.options.limits.max_collection_len,
            ))
        } else {
            Ok(())
        }
    }

    /// Arrays and ranges as a list of items. A range is built only within
    /// the collection limit, and the build stops on cancellation or the
    /// deadline. Builtins that only iterate use [`Value::items`] instead.
    pub fn items(&self, value: &Value) -> Result<Option<Arc<[Value]>>> {
        match value.plain() {
            Value::Array(items) => Ok(Some(items.clone())),
            Value::Range(range) => {
                self.check_len(range.len())?;
                let mut out = Vec::with_capacity(range.len().min(1 << 16));
                self.extend_checked(&mut out, Items::Range(*range))?;
                Ok(Some(out.into()))
            }
            _ => Ok(None),
        }
    }

    /// Appends items, checking cancellation and the deadline as it goes.
    /// The caller checks the collection limit.
    pub fn extend_checked(&self, out: &mut Vec<Value>, items: Items<'_>) -> Result<()> {
        match items {
            Items::Array(items) => {
                for chunk in items.chunks(4096) {
                    out.extend_from_slice(chunk);
                    if chunk.len() == 4096 {
                        self.check_interrupt()?;
                    }
                }
            }
            Items::Range(_) => {
                for (index, item) in items.iter().enumerate() {
                    if index % 4096 == 4095 {
                        self.check_interrupt()?;
                    }
                    out.push(item);
                }
            }
        }
        Ok(())
    }

    /// Fails when a string, array or object exceeds its size limit.
    pub(crate) fn check_size(&self, value: &Value) -> Result<()> {
        match value {
            Value::String(text) => self.check_string_len(text.len()),
            Value::Array(items) => self.check_len(items.len()),
            Value::Object(object) => self.check_len(object.len()),
            _ => Ok(()),
        }
    }

    /// When the run's time limit ends, if it has one.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.watch.deadline
    }

    /// Fails when a string would exceed the size limit.
    pub fn check_string_len(&self, bytes: usize) -> Result<()> {
        if bytes > self.options.limits.max_string_bytes {
            Err(RuntimeError::string_limit(
                self.options.limits.max_string_bytes,
            ))
        } else {
            Ok(())
        }
    }

    pub(crate) fn run_main(&mut self) -> Result<Value> {
        // A run cancelled before it starts does not start.
        self.check_interrupt()?;
        let module = &self.program.modules[self.program.main as usize];
        // A script without a body (no `---` and expression) has no result.
        let Some(main) = module.main.clone() else {
            return Err(RuntimeError::new(
                ErrorKind::MissingValue,
                "the script has no body: write `---` and the expression it evaluates to",
            ));
        };
        let result = self.call_template(&main, &[], None, &[], main.span);
        // Neither a result nor an error is meaningful after a walk stopped.
        let result = self.check_walks().and(result);
        result.map_err(|mut error| {
            if error.module.is_none() {
                error.module = Some(module.name.clone());
            }
            error
        })
    }

    /// Evaluates the main module's `var`s that are not evaluated yet.
    /// Header variables are evaluated eagerly, before the body, so
    /// one that fails fails the script even when nothing uses it or the
    /// body reads it under `try` or `default`.
    pub(crate) fn force_main_vars(&mut self) -> Result<()> {
        let program = self.program;
        let main = program.main;
        let module = &program.modules[main as usize];
        for (slot, global) in module.globals.iter().enumerate() {
            if let GlobalKind::Var(template) = &global.kind
                && matches!(self.globals[main as usize][slot], GlobalState::Pending)
            {
                let value = self.global(main, slot as u32, template.span);
                self.check_walks().and(value).map_err(|mut error| {
                    if error.module.is_none() {
                        error.module = Some(module.name.clone());
                    }
                    error
                })?;
            }
        }
        Ok(())
    }

    // ---- calls ----

    /// Calls a function value with arguments. Extra arguments are ignored
    /// when the function declares fewer parameters, as for
    /// callbacks such as `(item) -> …` given to `map`.
    pub fn call(&mut self, function: &Value, args: &[Value], span: Span) -> Result<Value> {
        let Value::Function(callable) = function.plain() else {
            return self.call_from_script(function, args, span);
        };
        let result = self.call_function(callable, args, true, span);
        self.check_walks()?;
        result
    }

    /// A call written in the script must supply the declared arguments.
    fn call_from_script(&mut self, function: &Value, args: &[Value], span: Span) -> Result<Value> {
        let Value::Function(function) = function.plain() else {
            return Err(RuntimeError::type_error(format!(
                "a {} cannot be called as a function",
                function.type_name()
            ))
            .at(span));
        };
        self.call_function(function, args, false, span)
    }

    /// Calls a function value. `trim` drops the arguments after those the
    /// function declares, as for a callback such as `(item) -> …` that a
    /// builtin calls with the item and its index.
    pub(crate) fn call_function(
        &mut self,
        function: &Function,
        args: &[Value],
        trim: bool,
        span: Span,
    ) -> Result<Value> {
        if let Some(closure) = function.downcast::<Closure>() {
            if !Arc::ptr_eq(&self.origin, &closure.origin) {
                return self.in_script(&closure.origin, |interp| {
                    interp.call_function(function, args, trim, span)
                });
            }
            let args = trimmed(args, closure.template.params.len(), trim);
            return self.call_template(
                &closure.template,
                &closure.captures,
                closure.group.as_ref(),
                args,
                span,
            );
        }
        if let Some(builtin) = function.downcast::<BuiltinValue>() {
            let max = registry().get(builtin.id).max_args;
            return self.call_builtin(builtin.id, trimmed(args, max, trim), span);
        }
        if let Some(native) = function.downcast::<crate::registry::NativeClosure>() {
            self.tick(1)?;
            return (native.imp.0)(self, &native.captured, args, span)
                .map_err(|error| error.at(span));
        }
        if let Some(module_fn) = function.downcast::<ModuleFunction>() {
            if !Arc::ptr_eq(&self.origin, &module_fn.origin) {
                return self.in_script(&module_fn.origin, |interp| {
                    interp.call_function(function, args, trim, span)
                });
            }
            let args = trimmed(args, module_fn.arity, trim);
            if let Some(group) = &module_fn.group {
                return self.call_overloads(
                    &module_fn.name,
                    &module_fn.overloads,
                    Some(group),
                    args,
                    span,
                );
            }
            return self.call_module_fn(module_fn.module, module_fn.index, args, span);
        }
        Err(RuntimeError::type_error("this value cannot be called").at(span))
    }

    /// The number of parameters a function value declares.
    pub fn arity(&self, function: &Value) -> usize {
        match function.plain() {
            Value::Function(function) => function.arity(),
            _ => 0,
        }
    }

    pub(crate) fn call_builtin(
        &mut self,
        id: BuiltinId,
        args: &[Value],
        span: Span,
    ) -> Result<Value> {
        let builtin = registry().get(id);
        if args.len() < builtin.min_args || args.len() > builtin.max_args {
            // The message names the parameters the builtin declares.
            let expected =
                match crate::stdlib::util::printed_param_names(builtin.module, builtin.name) {
                    Some(names) if !names.is_empty() => format!(
                        "{} ({})",
                        arity_text(builtin.min_args, builtin.max_args),
                        names.join(", ")
                    ),
                    _ => arity_text(builtin.min_args, builtin.max_args),
                };
            return Err(crate::message::wrong_count(builtin.name, &expected, args.len()).at(span));
        }
        // A function must take the arguments its parameter's type gives
        // it, also where the builtin does not call it (`map([], (a, b, c)
        // -> a)`); arguments it does not declare are dropped.
        for (arg, params) in args.iter().zip(builtin.callback_params()) {
            if let (Some(params), Value::Function(function)) = (params, arg.plain())
                && function.min_arity() > *params
            {
                return Err(crate::stdlib::util::unable_to_call(builtin.name, args).at(span));
            }
        }
        self.tick(1)?;
        self.count_work(args)?;
        if args.first().is_some_and(Value::is_null) && builtin.returns_null_for_any_tail(args.len())
        {
            return Ok(Value::Null);
        }
        // Every builtin result counts against the size limits (`a ++ b`).
        // Arguments are taken as they are: `abs("-3")` fails, `abs("-3" as
        // Number)` does not.
        let result = (builtin.imp)(self, args, span).and_then(|value| {
            self.check_size(&value)?;
            Ok(value)
        });
        // A builtin that compared, hashed or tested a value whose walk
        // stopped at the deadline has no meaningful result or error.
        self.check_walks().map_err(|error| error.at(span))?;
        result.map_err(|error| {
            // An argument of the wrong type: the error lists the call.
            let error = if error.argument {
                let call = crate::stdlib::util::no_overload_in(builtin.module, builtin.name, args);
                // A value where `map` and the like take a function.
                let help = match args {
                    [_, operand]
                        if builtin.name != "with"
                            && lina_tree::implicit::stdlib_arity(builtin.name).is_some()
                            && !matches!(operand.plain(), Value::Function(_)) =>
                    {
                        Some(Box::new(lina_tree::implicit::constant_operand_help(
                            builtin.name,
                            None,
                        )))
                    }
                    _ => crate::stdlib::util::text_param_help(builtin.module, builtin.name, args)
                        .or_else(|| {
                            crate::stdlib::util::typed_param_help(
                                builtin.module,
                                builtin.name,
                                args,
                            )
                        })
                        .map(Box::new)
                        .or(call.help),
                };
                RuntimeError {
                    argument: false,
                    message: call.message,
                    help,
                    kind_label: call.kind_label,
                    ..error
                }
            } else if error.kind == ErrorKind::Type
                && error
                    .message
                    .starts_with(&format!("`{}` cannot take", builtin.name))
                && let Some(help) =
                    crate::stdlib::util::text_param_help(builtin.module, builtin.name, args)
            {
                // A scalar where the function takes text: the help shows
                // how to write it as text.
                error.with_help(help)
            } else {
                error
            };
            // A call rejected for its argument types is "on null" when one
            // of them was null. An error that already has a place arose in
            // a function the builtin called, such as the callback of
            // `onNull`, and keeps its own cause: `(null onNull () -> "a" +
            // 1) default 0` fails.
            let error = if error.kind == ErrorKind::Type && error.span.is_none() {
                error.null_cause(&args.iter().collect::<Vec<_>>())
            } else {
                error
            };
            error.at(span)
        })
    }

    fn call_module_fn(
        &mut self,
        module: ModuleIdx,
        index: u32,
        args: &[Value],
        span: Span,
    ) -> Result<Value> {
        let program = self.program;
        let function = &program.modules[module as usize].functions[index as usize];
        self.call_overloads(&function.name, &function.overloads, None, args, span)
    }

    /// Calls the first overload that takes the arguments as they are. A
    /// `do` block's `fun` runs with its group's captures.
    fn call_overloads(
        &mut self,
        name: &str,
        overloads: &[Arc<Template>],
        group: Option<&Arc<GroupInstance>>,
        args: &[Value],
        span: Span,
    ) -> Result<Value> {
        let captures = group.map(|group| group.captures.clone());
        let captures: &[Value] = captures.as_deref().unwrap_or(&[]);
        if overloads.len() == 1 {
            return self.call_template(&overloads[0], captures, group, args, span);
        }
        for template in overloads {
            if self.accepts(template, args) {
                return self.call_template(template, captures, group, args, span);
            }
        }
        Err(RuntimeError::type_error(format!(
            "unable to call `{}` with ({})",
            name,
            args.iter()
                .map(|arg| arg.type_name())
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .at(span))
    }

    /// True when the arguments fit the template's parameter count and types.
    fn accepts(&self, template: &Template, args: &[Value]) -> bool {
        let Some(positions) = argument_positions(template, args.len()) else {
            return false;
        };
        template.params[positions]
            .iter()
            .zip(args)
            .all(|(param, arg)| {
                param
                    .ty
                    .as_ref()
                    .is_none_or(|ty| typecheck::fits_declared(arg, ty))
            })
    }

    /// The source text of a module by name (`None` and `"main"` are the
    /// main module), when the host gave it.
    pub fn source_of(&self, module: Option<&str>) -> Option<&crate::source::SourceText> {
        self.program.source_of(module)
    }

    /// Tells the probe where the run is.
    #[cold]
    fn notify(&self, probe: &dyn crate::probe::Probe, span: Span, frame: &Frame<'_>) {
        let module = self.program.modules.get(frame.template.module as usize);
        probe.enter(&crate::probe::ProbePoint {
            module: module.map_or("main", |module| module.name.as_str()),
            span,
            depth: self.depth,
            call: self.call,
            source: module.and_then(|module| module.source.as_deref()),
            function: frame.template.name.as_deref(),
            slots: &frame.slots,
            names: &frame.template.locals,
        });
    }

    fn call_template(
        &mut self,
        template: &Arc<Template>,
        captures: &[Value],
        group: Option<&Arc<GroupInstance>>,
        args: &[Value],
        span: Span,
    ) -> Result<Value> {
        self.depth += 1;
        self.peak_depth = self.peak_depth.max(self.depth);
        if self.depth > self.options.limits.max_call_depth {
            self.depth -= 1;
            return Err(RuntimeError::limit(format!(
                "the call depth exceeded its limit of {}",
                self.options.limits.max_call_depth
            ))
            .at(span));
        }
        if let Err(error) = self.tick(1) {
            self.depth -= 1;
            return Err(error);
        }
        let outer = self.call;
        self.calls += 1;
        self.call = self.calls;
        let result = with_room(STACK_RED_ZONE, || {
            self.run_template(template, captures, group, args, span)
        });
        self.call = outer;
        self.depth -= 1;
        result.map_err(|mut error| {
            // A located error raised in the function's body is in the
            // function's module.
            if error.span.is_some() && error.module.is_none() {
                error.module = Some(self.program.modules[template.module as usize].name.clone());
            }
            if error.is_catchable()
                && self.trace.len() < 64
                && let Some(name) = &template.name
            {
                error.trace.push(TraceFrame {
                    function: name.to_string(),
                    module: self.program.modules[template.module as usize].name.clone(),
                    span,
                });
            }
            error
        })
    }

    /// Binds `args` to `closure`'s parameters as a call would, then lets
    /// `body` evaluate parts of the closure's body in that frame. For
    /// builtins that run a callback's body piecewise (see `accumulate`).
    pub(crate) fn in_closure_frame<T>(
        &mut self,
        closure: &Closure,
        args: &[Value],
        span: Span,
        body: impl FnOnce(&mut ClosureFrame<'_, 'p, '_>) -> Result<T>,
    ) -> Result<T> {
        self.depth += 1;
        self.peak_depth = self.peak_depth.max(self.depth);
        if self.depth > self.options.limits.max_call_depth {
            self.depth -= 1;
            return Err(RuntimeError::limit(format!(
                "the call depth exceeded its limit of {}",
                self.options.limits.max_call_depth
            ))
            .at(span));
        }
        let outer = self.call;
        self.calls += 1;
        self.call = self.calls;
        let result = self.tick(1).and_then(|()| {
            with_room(STACK_RED_ZONE, || {
                let frame = self.bind_params(
                    &closure.template,
                    &closure.captures,
                    closure.group.as_ref(),
                    args,
                    span,
                )?;
                body(&mut ClosureFrame {
                    interp: self,
                    frame,
                })
            })
        });
        self.call = outer;
        self.depth -= 1;
        result
    }

    fn run_template(
        &mut self,
        template: &Arc<Template>,
        captures: &[Value],
        group: Option<&Arc<GroupInstance>>,
        initial: &[Value],
        span: Span,
    ) -> Result<Value> {
        let mut tail;
        let mut args = initial;
        loop {
            let mut frame = self.bind_params(template, captures, group, args, span)?;
            match self.eval_tail(&template.body, &mut frame)? {
                // A declared return or `var` type is checked, not coerced.
                Flow::Value(value) => match &template.ret {
                    Some(ty) if template.checks_ret && !typecheck::fits_declared(&value, ty) => {
                        let message = match (&template.name, template.is_var) {
                            (Some(name), true) => format!(
                                "the variable `{name}` must be {}, got {}",
                                ty.name(),
                                crate::message::described(&value)
                            ),
                            _ => format!(
                                "{} must return {}, got {}",
                                template_label(template),
                                ty.name(),
                                crate::message::described(&value)
                            ),
                        };
                        return Err(RuntimeError::type_error(message).at(template.span));
                    }
                    _ => return Ok(value),
                },
                Flow::TailCall(next) => {
                    self.tick(1)?;
                    tail = next;
                    args = &tail;
                }
            }
        }
    }

    fn bind_params<'f>(
        &mut self,
        template: &'f Arc<Template>,
        captures: &'f [Value],
        group: Option<&'f Arc<GroupInstance>>,
        args: &'f [Value],
        span: Span,
    ) -> Result<Frame<'f>> {
        let given = args.len();
        if given == template.params.len()
            && given == template.frame_size as usize
            && template.params.iter().all(|param| param.ty.is_none())
        {
            return Ok(Frame {
                slots: Slots::Borrowed(args),
                groups: Vec::new(),
                captures,
                group,
                template,
            });
        }
        let Some(positions) = argument_positions(template, given) else {
            return Err(RuntimeError::type_error(format!(
                "{} takes {}, but was called with {}",
                template_label(template),
                plural(template.params.len(), "argument"),
                plural(given, "argument")
            ))
            .with_kind_label(crate::error::kind::WRONG_ARGUMENT_COUNT)
            .at(span));
        };
        let size = template.frame_size as usize;
        let direct = given == size && given == template.params.len();
        let mut frame = Frame {
            slots: if direct {
                Slots::Borrowed(args)
            } else {
                Slots::Owned(Arguments::from_elem(Value::Null, size))
            },
            groups: Vec::new(),
            captures,
            group,
            template,
        };
        for (index, param) in template.params.iter().enumerate() {
            if !direct {
                let value = if positions.contains(&index) {
                    args[index - positions.start].clone()
                } else if let Some(default) = &param.default {
                    self.eval(default, &mut frame)?
                } else {
                    return Err(RuntimeError::internal("a parameter has no source"));
                };
                frame.slots[index] = value;
            }
            let value = &frame.slots[index];
            // An argument must have the parameter's type: `"3"` is not a
            // Number (write `"3" as Number`). A Range is an Array.
            if let Some(ty) = &param.ty
                && !typecheck::fits_declared(value, ty)
            {
                let error = RuntimeError::type_error(format!(
                    "the argument `{}` of {} must be {}, got {}",
                    param.name,
                    template_label(template),
                    ty.name(),
                    crate::message::described(value)
                ))
                .with_kind_label(crate::error::kind::TYPE_MISMATCH);
                let error = match crate::stdlib::util::as_type_help(value, &ty.resolved()) {
                    Some(help) => error.with_help(help),
                    None => error,
                };
                return Err(error.null_cause(&[value]).at(span));
            }
        }
        Ok(frame)
    }

    fn global(&mut self, module: ModuleIdx, slot: u32, span: Span) -> Result<Value> {
        let state = &self.globals[module as usize][slot as usize];
        match state {
            GlobalState::Done(value) => return Ok(value.clone()),
            GlobalState::Failed(error) => return Err(error.clone()),
            GlobalState::Running => {
                let name = &self.program.modules[module as usize].globals[slot as usize].name;
                return Err(RuntimeError::type_error(format!(
                    "`{name}` is defined in terms of itself"
                ))
                .at(span));
            }
            GlobalState::Pending => {}
        }
        let program = self.program;
        let global = &program.modules[module as usize].globals[slot as usize];
        let result = match &global.kind {
            GlobalKind::Input(name) => match self.inputs.input(name) {
                Some(value) => value.map_err(|error| error.at(span)),
                None => Err(RuntimeError::new(
                    ErrorKind::UnresolvedReference,
                    format!("`{name}` is not defined"),
                )
                .with_help(format!(
                    "declare it with `var`, import it, or pass an input named `{name}`"
                ))
                .at(span)),
            },
            GlobalKind::Var(template) => {
                self.globals[module as usize][slot as usize] = GlobalState::Running;
                self.call_template(template, &[], None, &[], span)
            }
        };
        self.globals[module as usize][slot as usize] = match &result {
            Ok(value) => GlobalState::Done(value.clone()),
            Err(error) if error.is_catchable() => GlobalState::Failed(error.clone()),
            Err(_) => GlobalState::Pending,
        };
        result
    }

    fn module_fn_value(&self, module: ModuleIdx, index: u32) -> Value {
        let function = &self.program.modules[module as usize].functions[index as usize];
        let arity = function
            .overloads
            .iter()
            .map(|overload| overload.params.len())
            .max()
            .unwrap_or(0);
        Value::Function(Function::new(ModuleFunction {
            origin: self.origin.clone(),
            module,
            index,
            name: function.name.clone(),
            arity,
            overloads: function.overloads.clone(),
            group: None,
        }))
    }

    /// The function of a `do` block at `index`. A group made before a
    /// `var` holds only the functions declared before it, so a call from
    /// that `var`'s value of a function declared later finds none.
    fn group_template(group: &GroupInstance, index: u32) -> Result<Arc<Template>> {
        group
            .def
            .templates()
            .get(index as usize)
            .cloned()
            .ok_or_else(|| {
                RuntimeError::new(
                    ErrorKind::UnresolvedReference,
                    "a function of the `do` block is used before its declaration",
                )
            })
    }

    fn group_fn_value(&self, group: &Arc<GroupInstance>, index: u32) -> Result<Value> {
        let template = Self::group_template(group, index)?;
        if let Some(overloads) = group.def.overloads_of(index) {
            let first = &overloads[0];
            return Ok(Value::Function(Function::new(ModuleFunction {
                origin: self.origin.clone(),
                module: first.module,
                index,
                name: first.name.clone().unwrap_or_default(),
                arity: overloads
                    .iter()
                    .map(|overload| overload.params.len())
                    .max()
                    .unwrap_or(0),
                overloads,
                group: Some(group.clone()),
            })));
        }
        Ok(Value::Function(Function::new(Closure {
            origin: self.origin.clone(),
            template,
            captures: group.captures.clone(),
            group: Some(group.clone()),
        })))
    }

    /// Calls the `fun` of a `do` block at `index`, dispatching over its
    /// overloads when it has several.
    fn call_group_fn(
        &mut self,
        group: &Arc<GroupInstance>,
        index: u32,
        args: &[Value],
        span: Span,
    ) -> Result<Value> {
        let template = Self::group_template(group, index).map_err(|error| error.at(span))?;
        if let Some(overloads) = group.def.overloads_of(index) {
            let name = template.name.clone().unwrap_or_default();
            return self.call_overloads(&name, &overloads, Some(group), args, span);
        }
        let captures = group.captures.clone();
        self.call_template(&template, &captures, Some(group), args, span)
    }

    fn local_group(frame: &Frame<'_>, slot: u32) -> Result<Arc<GroupInstance>> {
        frame
            .groups
            .iter()
            .rev()
            .find(|(group_slot, _)| *group_slot == slot)
            .map(|(_, group)| group.clone())
            // No group yet: a `var` before the block's first function uses one.
            .ok_or_else(|| {
                RuntimeError::new(
                    ErrorKind::UnresolvedReference,
                    "a function of the `do` block is used before its declaration",
                )
            })
    }

    // ---- evaluation ----

    #[inline]
    fn eval_tail(&mut self, mut node: &Node, frame: &mut Frame<'_>) -> Result<Flow> {
        // `if`, blocks and `match` pass the tail position on in a loop, so
        // a long `else if` chain takes no stack.
        loop {
            node = match node {
                Node::If {
                    condition,
                    then,
                    otherwise,
                    span,
                } => {
                    if self.condition(condition, frame, *span)? {
                        then
                    } else {
                        otherwise
                    }
                }
                Node::Block { steps, body } => {
                    self.run_steps(steps, frame)?;
                    body
                }
                Node::Match { value, cases, span } => {
                    let value = self.eval(value, frame)?;
                    let mut chosen = None;
                    for case in cases {
                        if self.match_pattern(&case.pattern, &value, frame)? {
                            chosen = Some(&case.body);
                            break;
                        }
                    }
                    match chosen {
                        Some(body) => body,
                        None => return Err(unmatched(&value, *span)),
                    }
                }
                _ => return self.eval_tail_call(node, frame),
            };
        }
    }

    fn eval_tail_call(&mut self, node: &Node, frame: &mut Frame<'_>) -> Result<Flow> {
        match node {
            Node::CallModuleFn {
                module,
                index,
                args,
                span,
            } => {
                let program = self.program;
                let function = &program.modules[*module as usize].functions[*index as usize];
                let is_self = function.overloads.len() == 1
                    && Arc::ptr_eq(&function.overloads[0], frame.template);
                let args = self.eval_args(args, frame)?;
                if is_self {
                    Ok(Flow::TailCall(args))
                } else {
                    self.call_module_fn(*module, *index, &args, *span)
                        .map(Flow::Value)
                }
            }
            Node::CallGroupFn { index, args, span } => {
                let Some(group) = frame.group.cloned() else {
                    return Err(RuntimeError::internal("a group function has no group"));
                };
                let template = &Self::group_template(&group, *index).map_err(|e| e.at(*span))?;
                let args = self.eval_args(args, frame)?;
                if let Some(overloads) = group.def.overloads_of(*index) {
                    let name = template.name.clone().unwrap_or_default();
                    return self
                        .call_overloads(&name, &overloads, Some(&group), &args, *span)
                        .map(Flow::Value);
                }
                if Arc::ptr_eq(template, frame.template) {
                    Ok(Flow::TailCall(args))
                } else {
                    let template = template.clone();
                    let captures = group.captures.clone();
                    self.call_template(&template, &captures, Some(&group), &args, *span)
                        .map(Flow::Value)
                }
            }
            // A lambda bound to a `var` calling itself (`var f = (n) -> …
            // f(n - 1)`): the same closure, so the same
            // captures, run again in this frame.
            Node::Call { callee, args, span } if frame.template.tail_calls_closures() => {
                if let Node::Lambda { template, captures } = &**callee {
                    return self
                        .call_literal(template, captures, args, frame, *span)
                        .map(Flow::Value);
                }
                let callee = self.eval(callee, frame)?;
                let args = self.eval_args(args, frame)?;
                if let Value::Function(function) = callee.plain()
                    && let Some(closure) = function.0.as_any().downcast_ref::<Closure>()
                    && Arc::ptr_eq(&closure.template, frame.template)
                    && std::ptr::eq(closure.captures.as_ptr(), frame.captures.as_ptr())
                    && match (&closure.group, frame.group) {
                        (None, None) => true,
                        (Some(own), Some(current)) => Arc::ptr_eq(own, current),
                        _ => false,
                    }
                {
                    return Ok(Flow::TailCall(args));
                }
                self.call_from_script(&callee, &args, *span)
                    .map(Flow::Value)
            }
            node => self.eval(node, frame).map(Flow::Value),
        }
    }

    /// Calling a lambda literal needs no allocated function object. Like
    /// the ordinary call, evaluate the captures before the arguments.
    /// The lambda has no probe span of its own.
    fn call_literal(
        &mut self,
        template: &Arc<Template>,
        captures: &[Node],
        args: &[Node],
        frame: &mut Frame<'_>,
        span: Span,
    ) -> Result<Value> {
        let captures = self.eval_args(captures, frame)?;
        let args = self.eval_args(args, frame)?;
        self.call_template(template, &captures, None, &args, span)
    }

    fn eval_args(&mut self, args: &[Node], frame: &mut Frame<'_>) -> Result<Arguments> {
        let mut values = Arguments::with_capacity(args.len());
        for arg in args {
            values.push(self.eval(arg, frame)?);
        }
        Ok(values)
    }

    /// The condition of a filter selector (`[?(…)]`): a Boolean. Null
    /// keeps no item; any other value is an error (`"true"` is a String:
    /// write `$.flag as Boolean`).
    fn filter_condition(&mut self, node: &Node, frame: &mut Frame<'_>, span: Span) -> Result<bool> {
        let value = self.eval(node, frame)?;
        match value.plain() {
            Value::Bool(value) => Ok(*value),
            Value::Null => Ok(false),
            other => Err(not_boolean("the filter condition", other).at(span)),
        }
    }

    /// The condition of an `if`: a Boolean. Text is not read as one:
    /// `if ("true")` fails, `if ("true" as Boolean)` does not.
    fn condition(&mut self, node: &Node, frame: &mut Frame<'_>, span: Span) -> Result<bool> {
        match self.eval(node, frame)? {
            Value::Bool(value) => Ok(value),
            value => match value.plain() {
                Value::Bool(value) => Ok(*value),
                other => Err(not_boolean("the `if` condition", other)
                    .null_cause(&[other])
                    .at(span)),
            },
        }
    }

    /// An operand of `!`, `&&` or `||`: a Boolean. One of `!` is
    /// reported as a call that no overload takes.
    fn logical(&mut self, node: &Node, frame: &mut Frame<'_>, span: Span) -> Result<bool> {
        self.logical_operand(node, frame, span, false)
    }

    fn logical_operand(
        &mut self,
        node: &Node,
        frame: &mut Frame<'_>,
        span: Span,
        negation: bool,
    ) -> Result<bool> {
        let value = self.eval(node, frame)?;
        match value.plain() {
            Value::Bool(value) => Ok(*value),
            _ if negation => {
                let error = crate::stdlib::util::no_overload_expecting(
                    "not",
                    &[crate::stdlib::util::argument_text(&value)],
                    Some("(Boolean)"),
                );
                let error =
                    match crate::stdlib::util::as_type_help(&value, &lina_value::Type::Boolean) {
                        Some(help) => error.with_help(help),
                        None => error,
                    };
                Err(error.null_cause(&[&value]).at(span))
            }
            other => Err(not_boolean("an operand of `&&` or `||`", other)
                .null_cause(&[&value])
                .at(span)),
        }
    }

    fn eval(&mut self, node: &Node, frame: &mut Frame<'_>) -> Result<Value> {
        // A leaf never recurses or has a probe span. Check the size of
        // folded constants just as for values built during evaluation.
        match node {
            Node::Local(slot) => return Ok(frame.slots[*slot as usize].clone()),
            Node::Capture(index) => return Ok(frame.captures[*index as usize].clone()),
            Node::Const(value) => {
                self.check_size(value)?;
                return Ok(value.clone());
            }
            _ => {}
        }
        // A deep expression (a long chain of operators or selectors)
        // nests here without calls; grow the stack before it runs out.
        self.node_depth += 1;
        let result = if self.node_depth.is_multiple_of(NODE_GROW_EVERY) {
            with_room(NODE_RED_ZONE, || self.eval_node(node, frame))
        } else {
            self.eval_node(node, frame)
        };
        self.node_depth -= 1;
        result
    }

    fn eval_node(&mut self, node: &Node, frame: &mut Frame<'_>) -> Result<Value> {
        if let Some(probe) = self.options.probe.as_deref()
            && matches!(*self.origin, ScriptOrigin::Root)
            && let Some(span) = node.probe_span()
        {
            self.notify(probe, span, frame);
        }
        match node {
            Node::Const(_) | Node::Local(_) | Node::Capture(_) => {
                unreachable!("leaves are evaluated directly")
            }
            Node::Global { module, slot, span } => self.global(*module, *slot, *span),
            Node::ModuleFn { module, index } => Ok(self.module_fn_value(*module, *index)),
            Node::GroupFn(index) => match frame.group {
                Some(group) => self.group_fn_value(group, *index),
                None => Err(RuntimeError::internal("a group function has no group")),
            },
            Node::LocalGroupFn { slot, index } => {
                let group = Self::local_group(frame, *slot)?;
                self.group_fn_value(&group, *index)
            }
            Node::Builtin(id) => Ok(registry().function_value(*id)),
            Node::Interpolate(parts, spans) => {
                // The parts are appended one by one. A part that has no text
                // form fails with the coercion error of `as String` (LR002,
                // which `default` catches), named for the interpolation
                // where it is not the only part.
                let mut text = String::new();
                for (index, part) in parts.iter().enumerate() {
                    let value = self.eval(part, frame)?;
                    self.work(operand_work(&value))?;
                    match value.plain() {
                        Value::String(part) => text.push_str(part),
                        other => match coerce::to_string(other, None) {
                            Ok(part) => text.push_str(&part),
                            Err(error) if error.kind != ErrorKind::Coercion => return Err(error),
                            Err(error) if parts.len() == 1 => {
                                return Err(error.at(spans.get(index).copied().unwrap_or_default()));
                            }
                            Err(error) => {
                                return Err(RuntimeError {
                                    message: format!(
                                        "cannot interpolate {} into a string",
                                        crate::message::described(&value)
                                    ),
                                    help: Some(Box::new(
                                        "interpolate a field of the value, or turn it into text with `write`"
                                            .to_owned(),
                                    )),
                                    from_null: value.is_null() || error.from_null,
                                    ..error
                                });
                            }
                        },
                    }
                }
                self.check_string_len(text.len())?;
                Ok(Value::string(text))
            }
            Node::Array(items) => {
                let mut values = Vec::with_capacity(items.len().min(1 << 16));
                for item in items {
                    match item {
                        ArrayNode::Value(value) => values.push(self.eval(value, frame)?),
                        ArrayNode::Conditional { value, condition } => {
                            if self.condition(condition, frame, Span::default())? {
                                values.push(self.eval(value, frame)?);
                            }
                        }
                    }
                }
                self.check_len(values.len())?;
                Ok(Value::array(values))
            }
            Node::Object(members) => {
                let entries = self.object_entries(members, frame)?;
                Ok(Value::Object(if entries.is_empty() {
                    Object::default()
                } else {
                    Object::from_exact(entries.into_iter())
                }))
            }
            Node::Not(operand, span) => Ok(Value::Bool(
                !self.logical_operand(operand, frame, *span, true)?,
            )),
            Node::Neg(operand, span) => {
                let value = self.eval(operand, frame)?;
                self.work(operand_work(&value))?;
                ops::negate(&value).map_err(|error| error.at(*span))
            }
            Node::Binary {
                op,
                left,
                right,
                span,
            } => {
                let left = self.eval(left, frame)?;
                let right = self.eval(right, frame)?;
                self.work(operand_work(&left).saturating_add(operand_work(&right)))?;
                // Comparing null with another type is not an operation on
                // null that `default` replaces: `(x < 1) default 0` fails.
                let comparison = matches!(
                    op,
                    lina_tree::BinaryOp::Lt
                        | lina_tree::BinaryOp::LtEq
                        | lina_tree::BinaryOp::Gt
                        | lina_tree::BinaryOp::GtEq
                );
                let result = ops::binary(self, *op, &left, &right);
                if is_container(&left) || is_container(&right) {
                    self.check_walks().map_err(|error| error.at(*span))?;
                }
                result.map_err(|error| {
                    if comparison {
                        error.at(*span)
                    } else {
                        error.null_cause(&[&left, &right]).at(*span)
                    }
                })
            }
            Node::And(left, right, span) => {
                if self.logical(left, frame, *span)? {
                    Ok(Value::Bool(self.logical(right, frame, *span)?))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            Node::Or(left, right, span) => {
                if self.logical(left, frame, *span)? {
                    Ok(Value::Bool(true))
                } else {
                    Ok(Value::Bool(self.logical(right, frame, *span)?))
                }
            }
            Node::Default(left, right) => match self.eval(left, frame) {
                Ok(value) if !value.is_null() => Ok(value),
                Ok(_) => self.eval(right, frame),
                Err(error) if error.is_defaultable() => self.eval(right, frame),
                Err(error) => Err(error),
            },
            Node::Call { callee, args, span } => {
                if let Node::Lambda { template, captures } = &**callee {
                    return self.call_literal(template, captures, args, frame, *span);
                }
                let callee = self.eval(callee, frame)?;
                let args = self.eval_args(args, frame)?;
                self.call_from_script(&callee, &args, *span)
            }
            Node::CallBuiltin { id, args, span } => {
                // A builtin borrows its arguments only for this call. Avoid
                // allocating a list per record for unary and binary calls.
                let values: &[Value] = match args.as_slice() {
                    [one] => &[self.eval(one, frame)?],
                    [left, right] => &[self.eval(left, frame)?, self.eval(right, frame)?],
                    _ => &self.eval_args(args, frame)?,
                };
                self.call_builtin(*id, values, *span)
            }
            Node::CallModuleFn {
                module,
                index,
                args,
                span,
            } => {
                let args = self.eval_args(args, frame)?;
                self.call_module_fn(*module, *index, &args, *span)
            }
            Node::CallGroupFn { index, args, span } => {
                let Some(group) = frame.group.cloned() else {
                    return Err(RuntimeError::internal("a group function has no group"));
                };
                let args = self.eval_args(args, frame)?;
                self.call_group_fn(&group, *index, &args, *span)
            }
            Node::CallLocalGroupFn {
                slot,
                index,
                args,
                span,
            } => {
                let group = Self::local_group(frame, *slot).map_err(|error| error.at(*span))?;
                let args = self.eval_args(args, frame)?;
                self.call_group_fn(&group, *index, &args, *span)
            }
            Node::Lambda { template, captures } => {
                let captures = match captures.as_slice() {
                    [a] => Arc::from([self.eval(a, frame)?]),
                    [a, b] => Arc::from([self.eval(a, frame)?, self.eval(b, frame)?]),
                    _ => captures
                        .iter()
                        .map(|capture| self.eval(capture, frame))
                        .collect::<Result<Arc<[Value]>>>()?,
                };
                Ok(Value::Function(Function::new(Closure {
                    origin: self.origin.clone(),
                    template: template.clone(),
                    captures,
                    group: None,
                })))
            }
            Node::If { .. } | Node::Block { .. } | Node::Match { .. } => {
                match self.eval_tail(node, frame)? {
                    Flow::Value(value) => Ok(value),
                    // Only calls are tail calls, and they are handled above.
                    Flow::TailCall(_) => Err(RuntimeError::internal("unexpected tail call")),
                }
            }
            Node::Select {
                target,
                selector,
                modifier,
                span,
            } => {
                if self.options.probe.is_none()
                    && let Some(value) = field_place(node, frame, MAX_PLACE_FIELDS)
                {
                    return Ok(value.clone());
                }
                let value_only = matches!(modifier, lina_tree::SelectorModifier::None);
                let result = self.select(target, selector, frame, *span, value_only);
                select::apply_modifier(result, *modifier, *span)
            }
            Node::Update {
                target,
                cases,
                span,
            } => {
                let value = self.eval(target, frame)?;
                self.update_cases(value, cases, frame)
                    .map_err(|error| error.at(*span))
            }
            Node::As {
                value,
                ty,
                options,
                span,
            } => {
                let value = self.eval(value, frame)?;
                self.work(operand_work(&value))?;
                let evaluated;
                let (options, prepared) = match options.as_deref() {
                    Some(AsOptions {
                        literal: Some(options),
                        ..
                    }) => (Some(options.checked(self)?), Some(&**options)),
                    Some(options) => {
                        evaluated = self.eval(&options.expr, frame)?;
                        (Some(&evaluated), None)
                    }
                    None => (None, None),
                };
                let result = coerce::coerce(self, &value, ty, options, prepared);
                if is_container(&value) {
                    self.check_walks().map_err(|error| error.at(*span))?;
                }
                result.map_err(|error| error.at(*span))
            }
            Node::Is { value, ty } => {
                let value = self.eval(value, frame)?;
                let conforms = typecheck::conforms(&value, ty);
                if is_container(&value) {
                    self.check_walks()?;
                }
                Ok(Value::Bool(conforms))
            }
            Node::Metadata {
                value,
                metadata,
                span,
            } => {
                let value = self.eval(value, frame)?;
                let metadata = self.eval(metadata, frame)?;
                let Some(metadata) = metadata.as_object().cloned() else {
                    return Err(RuntimeError::type_error(format!(
                        "metadata must be an Object, got {}",
                        crate::message::described(&metadata)
                    ))
                    .at(*span));
                };
                // A second `<~` replaces the metadata rather than merging.
                Ok(value.with_metadata(metadata))
            }
            Node::With {
                target,
                updates,
                span,
            } => {
                let mut value = self.eval(target, frame)?;
                for (path, update) in updates {
                    let replacement = self.eval(update, frame)?;
                    value = update::with_path(value, path, replacement)
                        .map_err(|error| error.at(*span))?;
                }
                Ok(value)
            }
            Node::Fail { message, span } => {
                Err(RuntimeError::new(ErrorKind::UnresolvedReference, message.clone()).at(*span))
            }
        }
    }

    fn run_steps(&mut self, steps: &[Step], frame: &mut Frame<'_>) -> Result<()> {
        for step in steps {
            match step {
                Step::Set { slot, value } => {
                    let value = self.eval(value, frame)?;
                    frame.slots[*slot as usize] = value;
                }
                Step::Group {
                    slot,
                    group,
                    captures,
                } => {
                    let captures = captures
                        .iter()
                        .map(|capture| self.eval(capture, frame))
                        .collect::<Result<Vec<_>>>()?;
                    let instance = Arc::new(GroupInstance {
                        def: group.clone(),
                        captures: captures.into(),
                    });
                    frame.groups.retain(|(existing, _)| existing != slot);
                    frame.groups.push((*slot, instance));
                }
            }
        }
        Ok(())
    }

    fn object_entries(
        &mut self,
        members: &[MemberNode],
        frame: &mut Frame<'_>,
    ) -> Result<ObjectEntries> {
        let mut entries = ObjectEntries::with_capacity(members.len());
        for member in members {
            match member {
                MemberNode::Field {
                    key,
                    value,
                    condition,
                } => {
                    if let Some(condition) = condition
                        && !self.condition(condition, frame, key.span)?
                    {
                        continue;
                    }
                    let key = self.key(key, frame)?;
                    let value = self.eval(value, frame)?;
                    entries.push((key, value));
                }
                MemberNode::Spread {
                    value,
                    condition,
                    span,
                } => {
                    if let Some(condition) = condition
                        && !self.condition(condition, frame, *span)?
                    {
                        continue;
                    }
                    let value = self.eval(value, frame)?;
                    spread_into(&mut entries, &value).map_err(|error| error.at(*span))?;
                }
            }
        }
        self.check_len(entries.len())?;
        Ok(entries)
    }

    fn key(&mut self, key: &KeyNode, frame: &mut Frame<'_>) -> Result<Key> {
        let mut result = match &key.name {
            KeyNameNode::Static(key) => key.clone(),
            KeyNameNode::Dynamic(node) => {
                let value = self.eval(node, frame)?;
                match value.plain() {
                    Value::Key(existing) => (**existing).clone(),
                    // A key is text: other values must be written as text
                    // (`("$(id)"): v`). A null fails as a call on null,
                    // which `default` catches.
                    other => match crate::stdlib::util::coerced_text(other) {
                        Some(text) => Key::new(text),
                        None => {
                            let error = RuntimeError::type_error(format!(
                                "cannot use {} as a key: a key must be a String",
                                crate::message::described(other)
                            ));
                            let error = match crate::stdlib::util::as_text_help(other) {
                                Some(help) => error.with_help(help),
                                None => error,
                            };
                            return Err(error.null_cause(&[&value]).at(key.span));
                        }
                    },
                }
            }
        };
        if key.namespace.is_some() {
            result = result.with_namespace(key.namespace.clone());
        }
        if !key.attributes.is_empty() {
            let entries = self.object_entries(&key.attributes, frame)?;
            let mut attributes = Attributes::new();
            for (name, value) in entries {
                attributes.push(name.qname(), value);
            }
            result = result.with_attributes(attributes);
        }
        Ok(result)
    }

    // ---- patterns ----

    fn match_pattern(
        &mut self,
        pattern: &PatternNode,
        value: &Value,
        frame: &mut Frame<'_>,
    ) -> Result<bool> {
        Ok(match pattern {
            PatternNode::Wildcard => true,
            PatternNode::Bind(slot) => {
                frame.slots[*slot as usize] = value.clone();
                true
            }
            PatternNode::Literal {
                slot,
                value: literal,
            } => {
                // A literal case matches an equal value of the same type, as
                // `==` does: `"1"` does not match `case 1`.
                let literal = self.eval(literal, frame)?;
                let matched = ops::equals(&literal, value);
                if is_container(value) {
                    self.check_walks()?;
                }
                if matched && let Some(slot) = slot {
                    frame.slots[*slot as usize] = value.clone();
                }
                matched
            }
            PatternNode::Type { slot, ty } => {
                let matched = typecheck::conforms(value, ty);
                if is_container(value) {
                    self.check_walks()?;
                }
                if matched && let Some(slot) = slot {
                    frame.slots[*slot as usize] = value.clone();
                }
                matched
            }
            PatternNode::Regex { slot, regex } => {
                let regex = self.eval(regex, frame)?;
                // Only text matches a regex: other values do not match.
                let Some(text) = crate::stdlib::util::coerced_text(value) else {
                    return Ok(false);
                };
                let text = text.as_ref();
                let Value::Regex(regex) = regex.plain() else {
                    return Ok(false);
                };
                // The whole text must match.
                match crate::stdlib::core::strings::whole_match(self, regex, text)? {
                    Some(groups) => {
                        if let Some(slot) = slot {
                            frame.slots[*slot as usize] = Value::array(groups);
                        }
                        true
                    }
                    None => false,
                }
            }
            PatternNode::Guard { pattern, condition } => {
                self.match_pattern(pattern, value, frame)?
                    && self.condition(condition, frame, Span::default())?
            }
            PatternNode::ArrayHeadTail { head, tail } => match value.plain() {
                Value::Range(range) => {
                    frame.slots[*head as usize] = Value::from(range.start);
                    frame.slots[*tail as usize] = match range.get(1) {
                        Some(start) => Value::Range(lina_value::Range {
                            start,
                            end: range.end,
                        }),
                        None => Value::array(Vec::new()),
                    };
                    true
                }
                Value::Array(items) if !items.is_empty() => {
                    frame.slots[*head as usize] = items[0].clone();
                    frame.slots[*tail as usize] = Value::array(items[1..].to_vec());
                    true
                }
                _ => false,
            },
            PatternNode::ObjectHeadTail {
                key,
                value: value_slot,
                tail,
            } => match value.as_object() {
                Some(object) if !object.is_empty() => {
                    let (first_key, first_value) = &object.entries()[0];
                    frame.slots[*key as usize] = Value::Key(Arc::new(first_key.clone()));
                    frame.slots[*value_slot as usize] = first_value.clone();
                    frame.slots[*tail as usize] =
                        Value::Object(Object::from_entries(object.entries()[1..].to_vec()));
                    true
                }
                _ => false,
            },
            PatternNode::Array(patterns) => match value.items() {
                Some(items) if items.len() == patterns.len() => {
                    for (pattern, item) in patterns.iter().zip(items.iter()) {
                        if !self.match_pattern(pattern, &item, frame)? {
                            return Ok(false);
                        }
                    }
                    true
                }
                _ => false,
            },
            PatternNode::Object(fields) => match value.as_object() {
                Some(object) => {
                    for (name, pattern) in fields {
                        let Some(field) = object.get(name) else {
                            return Ok(false);
                        };
                        let field = field.clone();
                        if !self.match_pattern(pattern, &field, frame)? {
                            return Ok(false);
                        }
                    }
                    true
                }
                None => false,
            },
        })
    }

    // ---- selectors ----

    /// `input.^name` on an input that has not been read: `raw`, `encoding`
    /// and `mediaType` come from the input source without reading the
    /// value, as inputs are read lazily. `input.^` reads the value,
    /// and gives just those entries when the input cannot be read. `None`
    /// when the selection needs the value.
    fn input_metadata(
        &mut self,
        target: &Node,
        name: Option<&str>,
    ) -> Option<Result<select::Selection>> {
        let Node::Global { module, slot, span } = target else {
            return None;
        };
        let program = self.program;
        let GlobalKind::Input(input) =
            &program.modules[*module as usize].globals[*slot as usize].kind
        else {
            return None;
        };
        if matches!(
            self.globals[*module as usize][*slot as usize],
            GlobalState::Done(_)
        ) {
            return None;
        }
        let schema = self.inputs.input_schema(input)?;
        match name {
            Some(name) => schema
                .get(name)
                .map(|value| Ok(select::Selection::Value(value.clone()))),
            None => match self.global(*module, *slot, *span) {
                Ok(_) => None,
                Err(error) if error.kind == ErrorKind::Format => {
                    Some(Ok(select::Selection::Value(Value::Object(schema))))
                }
                Err(error) => Some(Err(error)),
            },
        }
    }

    fn select(
        &mut self,
        target: &Node,
        selector: &SelectorNode,
        frame: &mut Frame<'_>,
        span: Span,
        value_only: bool,
    ) -> Result<select::Selection> {
        // A field read on a local or capture can borrow its target directly.
        // These leaf nodes have neither side effects nor their own probe spans.
        if let SelectorNode::Field(name) = selector {
            let value = match target {
                Node::Local(slot) => &frame.slots[*slot as usize],
                Node::Capture(index) => &frame.captures[*index as usize],
                other => &self.eval(other, frame)?,
            };
            // Modifiers and chained attribute reads need the original entry,
            // including the distinction between a missing field and null.
            if value_only && let Value::Object(object) = value.plain() {
                let entry = object.get_entry(&name.name, name.namespace_uri.as_deref());
                return Ok(entry.map_or(select::Selection::Missing, |(key, value)| {
                    select::Selection::Value(select::carry_attributes(key, value.clone()))
                }));
            }
            return select::field(value, name, true).map_err(|error| error.at(span));
        }
        if let SelectorNode::Metadata(name) = selector
            && let Some(selection) = self.input_metadata(target, name.as_deref())
        {
            return selection;
        }
        // Attribute, namespace and key-value selectors need the keys the
        // target was selected by.
        let target_node = target;
        // The metadata selector needs to know whether the target selected
        // anything.
        let needs_keys = matches!(
            selector,
            SelectorNode::Attribute(_)
                | SelectorNode::MultiAttribute(_)
                | SelectorNode::Namespace
                | SelectorNode::AttributeIndex(_)
                | SelectorNode::Metadata(_)
        );
        let dynamic = matches!(
            selector,
            SelectorNode::Index(_)
                | SelectorNode::MultiIndex(_)
                | SelectorNode::AttributeIndex(_)
                | SelectorNode::KeyValueIndex(_)
        );
        let chained = matches!(target_node, Node::Select { .. });
        let target = if needs_keys {
            match target {
                Node::Select {
                    target: inner_target,
                    selector: inner,
                    modifier: lina_tree::SelectorModifier::None,
                    span: inner_span,
                } => self.select(inner_target, inner, frame, *inner_span, false)?,
                other => select::Selection::Value(self.eval(other, frame)?),
            }
        } else {
            select::Selection::Value(self.eval(target, frame)?)
        };
        let target_is_null = match &target {
            select::Selection::Value(value) => value.is_null(),
            select::Selection::Entry((_, value)) => value.is_null(),
            select::Selection::Entries(_) => false,
            select::Selection::Missing => true,
        };
        // Null-safe navigation: a selector applied to the null result of
        // another selection, whether it found a null or nothing, is null,
        // without evaluating its index or key (`{"id": null}.id[0 to 1]`,
        // `vars.missing[(vars.n as Number) - 1]`). On a null held by a
        // variable or in parentheses, a range or a descendants selector
        // fails.
        if dynamic && chained && target_is_null {
            return Ok(select::Selection::Missing);
        }
        let argument = match selector {
            SelectorNode::Index(node)
            | SelectorNode::MultiIndex(node)
            | SelectorNode::AttributeIndex(node)
            | SelectorNode::KeyValueIndex(node) => Some(self.eval(node, frame)?),
            _ => None,
        };
        if target_is_null && !chained && !matches!(target_node, Node::Const(_)) {
            if let (SelectorNode::Index(_), Some(argument)) = (selector, &argument)
                && matches!(argument.plain(), Value::Range(_))
            {
                return Err(select::dynamic_selector_error(&lina_value::NULL, argument).at(span));
            }
            if matches!(
                selector,
                SelectorNode::Descendants(_)
                    | SelectorNode::DescendantsMulti(_)
                    | SelectorNode::AllDescendants
            ) {
                return Err(select::selector_error(
                    "Descendants Selector ..",
                    &lina_value::NULL,
                    None,
                )
                .at(span));
            }
        }
        if let SelectorNode::Filter { slot, condition } = selector {
            let value = target.into_value();
            return self.filter_selector(&value, *slot, condition, frame, span);
        }
        select::select(self, target, selector, argument.as_ref()).map_err(|error| error.at(span))
    }

    fn filter_selector(
        &mut self,
        value: &Value,
        slot: u32,
        condition: &Node,
        frame: &mut Frame<'_>,
        span: Span,
    ) -> Result<select::Selection> {
        match value.plain() {
            Value::Null => Ok(select::Selection::Missing),
            Value::Object(object) => {
                let mut kept = Vec::new();
                for (key, item) in object.iter() {
                    frame.slots[slot as usize] = item.clone();
                    frame.slots[slot as usize + 1] = Value::Key(Arc::new(key.clone()));
                    if self.filter_condition(condition, frame, span)? {
                        kept.push((key.clone(), item.clone()));
                    }
                }
                // A filter that keeps nothing selects nothing (null).
                Ok(if kept.is_empty() {
                    select::Selection::Missing
                } else {
                    select::Selection::Value(Value::Object(Object::from_entries(kept)))
                })
            }
            other => match other.items() {
                Some(items) => {
                    let mut kept = Vec::new();
                    let array = match other {
                        Value::Array(items) => Some(items),
                        _ => None,
                    };
                    let hits = match array {
                        Some(items) => crate::lookup::hits(
                            self,
                            frame.template,
                            condition,
                            slot,
                            |node| match node {
                                Node::Local(local) => frame.slots.get(*local as usize),
                                Node::Capture(index) => frame.captures.get(*index as usize),
                                _ => None,
                            },
                            items,
                        )?,
                        None => None,
                    };
                    if let (Some(items), Some(hits)) = (array, hits) {
                        // The items before `next` are done.
                        let mut next = 0;
                        for (index, item) in hits.items(items) {
                            self.tick_range(index + 1 - next)?;
                            next = index + 1;
                            if hits.more() {
                                frame.slots[slot as usize] = item.clone();
                                frame.slots[slot as usize + 1] = Value::from(index);
                                if !self.filter_condition(condition, frame, span)? {
                                    continue;
                                }
                            }
                            kept.push(item.clone());
                        }
                        self.tick_range(items.len() - next)?;
                    } else {
                        for (index, item) in items.iter().enumerate() {
                            self.tick(1)?;
                            frame.slots[slot as usize] = item.clone();
                            frame.slots[slot as usize + 1] = Value::from(index);
                            if self.filter_condition(condition, frame, span)? {
                                kept.push(item.clone());
                            }
                        }
                        if let Some(items) = array {
                            crate::lookup::scanned(self, condition, items, items.len());
                        }
                    }
                    Ok(if kept.is_empty() {
                        select::Selection::Missing
                    } else {
                        select::Selection::Value(Value::array(kept))
                    })
                }
                None => Err(RuntimeError::type_error(format!(
                    "a filter selector cannot be applied to {}",
                    other.type_name()
                ))
                .at(span)),
            },
        }
    }

    // ---- update ----

    /// Applies the cases of an `update` in order, each to the result of
    /// the ones before it (see [`update`]).
    fn update_cases(
        &mut self,
        value: Value,
        cases: &[UpdateCaseNode],
        frame: &mut Frame<'_>,
    ) -> Result<Value> {
        let mut paths = Vec::with_capacity(cases.len());
        for case in cases {
            let mut path = Vec::with_capacity(case.path.len());
            for step in &case.path {
                path.push(match step {
                    UpdateStepNode::Field(name) => update::PathStep::Field(name),
                    UpdateStepNode::Attribute(name) => update::PathStep::Attribute(name),
                    UpdateStepNode::Index(node) => update::PathStep::Index(self.eval(node, frame)?),
                    UpdateStepNode::All => update::PathStep::All,
                    UpdateStepNode::Filter { slot, condition } => {
                        update::PathStep::Filter(*slot, condition)
                    }
                    UpdateStepNode::MultiField(name) => update::PathStep::MultiField(name),
                });
            }
            paths.push(path);
        }
        let routes: Vec<update::Route<'_, '_>> = cases
            .iter()
            .zip(&paths)
            .enumerate()
            .map(|(number, (case, path))| update::Route {
                case: number,
                path,
                create: case.create,
            })
            .collect();
        let mut env = CaseEnv { cases, frame };
        // Each case applies to the result of the cases before it.
        let mut value = value;
        for route in &routes {
            value = update::apply(self, value, None, std::slice::from_ref(route), &mut env)?;
        }
        Ok(value)
    }
}

/// Evaluates the update cases' conditions, values and path filters.
struct CaseEnv<'c, 'f, 'g> {
    cases: &'c [UpdateCaseNode],
    frame: &'f mut Frame<'g>,
}

impl update::Env for CaseEnv<'_, '_, '_> {
    fn replace(
        &mut self,
        interp: &mut Interp<'_>,
        case: usize,
        current: Value,
        index: Option<Value>,
    ) -> Result<Option<Value>> {
        let case = &self.cases[case];
        self.frame.slots[case.value_slot as usize] = current;
        if let Some(slot) = case.index_slot {
            self.frame.slots[slot as usize] = index.unwrap_or(Value::Null);
        }
        if let Some(condition) = &case.condition
            && !interp.condition(condition, self.frame, Span::default())?
        {
            return Ok(None);
        }
        interp.eval(&case.value, self.frame).map(Some)
    }

    fn keep(
        &mut self,
        interp: &mut Interp<'_>,
        slot: u32,
        condition: &Node,
        item: &Value,
        key: Value,
    ) -> Result<bool> {
        self.frame.slots[slot as usize] = item.clone();
        self.frame.slots[slot as usize + 1] = key;
        interp.condition(condition, self.frame, Span::default())
    }
}

/// True when parameter `index` of a lambda or function has a default.
pub(crate) fn param_has_default(function: &Value, index: usize) -> bool {
    match function.plain() {
        Value::Function(function) => function
            .downcast::<Closure>()
            .and_then(|closure| closure.template.params.get(index))
            .is_some_and(|param| param.default.is_some()),
        _ => false,
    }
}

impl Interp<'_> {
    /// Evaluates the default of parameter `index` of a closure, as if the
    /// function were called with no arguments.
    pub fn param_default(
        &mut self,
        function: &Value,
        index: usize,
        span: Span,
    ) -> Result<Option<Value>> {
        let Value::Function(callable) = function.plain() else {
            return Ok(None);
        };
        let Some(closure) = callable.downcast::<Closure>() else {
            return Ok(None);
        };
        if !Arc::ptr_eq(&self.origin, &closure.origin) {
            return self.in_script(&closure.origin, |interp| {
                interp.param_default(function, index, span)
            });
        }
        let Some(default) = closure
            .template
            .params
            .get(index)
            .and_then(|param| param.default.as_ref())
        else {
            return Ok(None);
        };
        let mut frame = Frame {
            slots: Slots::Owned(Arguments::from_elem(
                Value::Null,
                closure.template.frame_size as usize,
            )),
            groups: Vec::new(),
            captures: &closure.captures,
            group: closure.group.as_ref(),
            template: &closure.template,
        };
        self.eval(default, &mut frame)
            .map(Some)
            .map_err(|error| error.at(span))
    }
}

// Keep small projections inline until all fallible fields have succeeded.
type ObjectEntries = smallvec::SmallVec<[(Key, Value); 4]>;

/// Splices an object, or an array of objects, into object entries.
fn spread_into(entries: &mut ObjectEntries, value: &Value) -> Result<()> {
    match value.plain() {
        Value::Null => Ok(()),
        Value::Object(object) => {
            entries.extend(object.iter().cloned());
            Ok(())
        }
        // An array spreads its objects; nested arrays are not flattened.
        other => match other.items() {
            Some(items) => {
                for item in items.iter() {
                    match item.plain() {
                        Value::Null => {}
                        Value::Object(object) => entries.extend(object.iter().cloned()),
                        item => {
                            return Err(RuntimeError::type_error(format!(
                                "only Objects can be spread into an object, got {}",
                                crate::message::described(item)
                            )));
                        }
                    }
                }
                Ok(())
            }
            None => Err(RuntimeError::type_error(format!(
                "only Objects and Arrays of Objects can be spread into an object, got {}",
                crate::message::described(other)
            ))),
        },
    }
}

/// Supplied arguments fill consecutive parameters. If the first
/// parameter has a default, omit leading parameters. Otherwise omit
/// trailing ones. Calls with no defaults only need an arity check.
fn argument_positions(template: &Template, given: usize) -> Option<std::ops::Range<usize>> {
    let count = template.params.len();
    let missing = count.checked_sub(given)?;
    if missing == 0 {
        return Some(0..count);
    }
    let (omitted, supplied) = if template.params.first()?.default.is_some() {
        (0..missing, missing..count)
    } else {
        (given..count, 0..given)
    };
    template.params[omitted]
        .iter()
        .all(|param| param.default.is_some())
        .then_some(supplied)
}

/// `args` without those after the first `max` when `trim` is set.
fn trimmed(args: &[Value], max: usize, trim: bool) -> &[Value] {
    if trim { trim_args(args, max) } else { args }
}

fn trim_args(args: &[Value], max: usize) -> &[Value] {
    &args[..args.len().min(max)]
}

fn template_label(template: &Template) -> String {
    match &template.name {
        Some(name) => format!("`{name}`"),
        None => "the function".to_owned(),
    }
}

fn unmatched(value: &Value, span: Span) -> RuntimeError {
    RuntimeError::new(
        ErrorKind::MissingValue,
        format!(
            "no case of the `match` matches {}",
            crate::message::described(value)
        ),
    )
    .with_help("add a last case `_ -> …` for the other values")
    .at(span)
}

pub(crate) fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}

fn arity_text(min: usize, max: usize) -> String {
    if min == max {
        plural(min, "argument")
    } else if max == usize::MAX {
        format!("at least {}", plural(min, "argument"))
    } else {
        format!("{min} to {max} arguments")
    }
}

/// Helper for builtins: the number argument at `index`.
pub fn number_arg<'v>(args: &'v [Value], index: usize, function: &str) -> Result<&'v Number> {
    args.get(index)
        .and_then(Value::as_number)
        .ok_or_else(|| expected(function, index, "Number", args.get(index)))
}

pub fn string_arg<'v>(args: &'v [Value], index: usize, function: &str) -> Result<&'v str> {
    args.get(index)
        .and_then(Value::as_str)
        .ok_or_else(|| expected(function, index, "String", args.get(index)))
}

/// The standard error for an argument of the wrong type.
pub fn expected(
    function: &str,
    index: usize,
    expected: &str,
    found: Option<&Value>,
) -> RuntimeError {
    RuntimeError::type_error(format!(
        "the {} argument of `{function}` must be {expected}, got {}",
        crate::message::ordinal(index + 1),
        found.map_or("nothing".to_owned(), crate::message::described)
    ))
    .for_argument()
}

/// The random numbers of a run: SHA-256 of a 256-bit key and a counter.
/// The key comes from the host's seed, so a seed repeats a run, or from
/// the operating system's entropy and the clock; values seen in a run,
/// such as one `uuid()`, do not give away the ones that follow.
#[derive(Clone)]
struct Random {
    key: [u8; 32],
    counter: u64,
    block: [u8; 32],
    used: usize,
}

impl Random {
    fn for_run(seed: Option<u64>) -> Self {
        match seed {
            Some(seed) => Random::new(&seed.to_le_bytes()),
            None => {
                // RandomState is keyed from the OS (also on WASI, unlike
                // process ids): two hashes of it give its 128 key bits.
                use std::hash::{BuildHasher, Hasher};
                let state = std::collections::hash_map::RandomState::new();
                let mut material = Vec::with_capacity(32);
                for part in 0u8..2 {
                    let mut hasher = state.build_hasher();
                    hasher.write_u8(part);
                    material.extend_from_slice(&hasher.finish().to_le_bytes());
                }
                if let Some(now) =
                    lina_value::clock::now().and_then(|now| jiff::Timestamp::try_from(now).ok())
                {
                    material.extend_from_slice(&now.as_nanosecond().to_le_bytes());
                }
                Random::new(&material)
            }
        }
    }

    fn new(material: &[u8]) -> Random {
        use sha2::Digest;
        let mut key = sha2::Sha256::new();
        key.update(b"lina random\0");
        key.update(material);
        Random {
            key: key.finalize().into(),
            counter: 0,
            block: [0; 32],
            used: 32,
        }
    }

    fn fill(&mut self, out: &mut [u8]) {
        use sha2::Digest;
        for byte in out {
            if self.used == self.block.len() {
                let mut block = sha2::Sha256::new();
                block.update(self.key);
                block.update(self.counter.to_le_bytes());
                self.block = block.finalize().into();
                self.counter = self.counter.wrapping_add(1);
                self.used = 0;
            }
            *byte = self.block[self.used];
            self.used += 1;
        }
    }
}
