//! Walks over values of any depth.
//!
//! Readers stop at 1000 levels, but a script can build values far deeper
//! (`(1 to 200000) reduce (i, acc = [1]) -> [acc]`). So equality, the
//! canonical order, hashing and dropping walk values with an explicit stack
//! instead of recursion: no value can overflow the stack, whatever its
//! depth. A walk one level deep keeps its stack inline and does not
//! allocate.
//!
//! A value whose parts are shared (`[acc, acc]` built in a `reduce`) can
//! hold exponentially more values than it takes memory, so a walk over it
//! may not finish in any time. Every walk counts the values it visits
//! ([`WalkBudget`]) and, inside a run, stops at the run's deadline or
//! cancellation; the run then fails with `LR011`.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::{Key, Value};

/// A stack whose top lives inline, so a walk one level deep does not
/// allocate.
struct Stack<T> {
    top: Option<T>,
    below: Vec<T>,
}

impl<T> Stack<T> {
    fn new() -> Stack<T> {
        Stack {
            top: None,
            below: Vec::new(),
        }
    }

    fn push(&mut self, item: T) {
        if let Some(top) = self.top.replace(item) {
            self.below.push(top);
        }
    }

    fn top(&mut self) -> Option<&mut T> {
        self.top.as_mut()
    }

    fn pop(&mut self) {
        self.top = self.below.pop();
    }
}

/// The children of two containers, compared pair by pair.
enum Pairs<'a> {
    Items(std::slice::Iter<'a, Value>, std::slice::Iter<'a, Value>),
    Entries(
        std::slice::Iter<'a, (Key, Value)>,
        std::slice::Iter<'a, (Key, Value)>,
    ),
}

/// Two values compared one level deep: the outcome, or the children that
/// decide it.
enum Shallow<'a, T> {
    Done(T),
    Children(Pairs<'a>),
}

/// [`Value::op_equals`].
pub(crate) fn equals(a: &Value, b: &Value) -> bool {
    let mut stack = Stack::new();
    let mut pair = Some((a, b));
    let mut budget = WalkBudget::new();
    loop {
        if let Some((a, b)) = pair.take() {
            if budget.stops() {
                return false;
            }
            match equals_shallow(a, b) {
                Shallow::Done(false) => return false,
                Shallow::Done(true) => {}
                Shallow::Children(pairs) => stack.push(pairs),
            }
        }
        let Some(pairs) = stack.top() else {
            return true;
        };
        // Both sides have the same length.
        match pairs {
            Pairs::Items(x, y) => match (x.next(), y.next()) {
                (Some(a), Some(b)) => pair = Some((a, b)),
                _ => stack.pop(),
            },
            Pairs::Entries(x, y) => match (x.next(), y.next()) {
                (Some((ka, va)), Some((kb, vb))) => {
                    if !ka.same_name(kb) {
                        return false;
                    }
                    pair = Some((va, vb));
                }
                _ => stack.pop(),
            },
        }
    }
}

fn equals_shallow<'a>(a: &'a Value, b: &'a Value) -> Shallow<'a, bool> {
    match (a.plain(), b.plain()) {
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                Shallow::Done(false)
            } else if Arc::ptr_eq(x, y) {
                Shallow::Done(true)
            } else {
                Shallow::Children(Pairs::Items(x.iter(), y.iter()))
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.len() != y.len() {
                Shallow::Done(false)
            } else if x.ptr_eq(y) {
                Shallow::Done(true)
            } else {
                Shallow::Children(Pairs::Entries(x.entries().iter(), y.entries().iter()))
            }
        }
        (a, b) => Shallow::Done(a.scalar_equals(b)),
    }
}

/// [`Value::canonical_cmp`].
pub(crate) fn canonical_cmp(a: &Value, b: &Value) -> Ordering {
    let mut stack = Stack::new();
    let mut pair = Some((a, b));
    let mut budget = WalkBudget::new();
    loop {
        if let Some((a, b)) = pair.take() {
            if budget.stops() {
                return Ordering::Equal;
            }
            match cmp_shallow(a, b) {
                Shallow::Done(Ordering::Equal) => {}
                Shallow::Done(order) => return order,
                Shallow::Children(pairs) => stack.push(pairs),
            }
        }
        let Some(pairs) = stack.top() else {
            return Ordering::Equal;
        };
        // Item by item, then the shorter first.
        match pairs {
            Pairs::Items(x, y) => match (x.next(), y.next()) {
                (Some(a), Some(b)) => pair = Some((a, b)),
                (None, None) => stack.pop(),
                (None, Some(_)) => return Ordering::Less,
                (Some(_), None) => return Ordering::Greater,
            },
            Pairs::Entries(x, y) => match (x.next(), y.next()) {
                (Some((ka, va)), Some((kb, vb))) => {
                    let order = ka
                        .name
                        .cmp(&kb.name)
                        .then_with(|| ka.namespace_uri().cmp(kb.namespace_uri()));
                    if order != Ordering::Equal {
                        return order;
                    }
                    pair = Some((va, vb));
                }
                (None, None) => stack.pop(),
                (None, Some(_)) => return Ordering::Less,
                (Some(_), None) => return Ordering::Greater,
            },
        }
    }
}

fn cmp_shallow<'a>(a: &'a Value, b: &'a Value) -> Shallow<'a, Ordering> {
    let (a, b) = (a.plain(), b.plain());
    let rank = a.canonical_rank().cmp(&b.canonical_rank());
    if rank != Ordering::Equal {
        return Shallow::Done(rank);
    }
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            if Arc::ptr_eq(x, y) {
                Shallow::Done(Ordering::Equal)
            } else {
                Shallow::Children(Pairs::Items(x.iter(), y.iter()))
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.ptr_eq(y) {
                Shallow::Done(Ordering::Equal)
            } else {
                Shallow::Children(Pairs::Entries(x.entries().iter(), y.entries().iter()))
            }
        }
        (a, b) => Shallow::Done(a.scalar_cmp(b)),
    }
}

/// The children of a value being hashed.
enum Children<'a> {
    Items(std::slice::Iter<'a, Value>),
    Entries(std::slice::Iter<'a, (Key, Value)>),
}

/// `Hash for Value`.
pub(crate) fn hash<H: Hasher>(value: &Value, state: &mut H) {
    let mut stack = Stack::new();
    let mut next = Some(value);
    let mut budget = WalkBudget::new();
    loop {
        if let Some(value) = next.take() {
            if budget.stops() {
                return;
            }
            match value.plain() {
                Value::Array(items) => {
                    4u8.hash(state);
                    items.len().hash(state);
                    stack.push(Children::Items(items.iter()));
                }
                Value::Object(object) => {
                    5u8.hash(state);
                    object.len().hash(state);
                    stack.push(Children::Entries(object.entries().iter()));
                }
                other => other.hash_scalar(state),
            }
        }
        let Some(children) = stack.top() else {
            return;
        };
        match children {
            Children::Items(items) => match items.next() {
                Some(item) => next = Some(item),
                None => stack.pop(),
            },
            Children::Entries(entries) => match entries.next() {
                Some((key, value)) => {
                    key.name.hash(state);
                    next = Some(value);
                }
                None => stack.pop(),
            },
        }
    }
}

// Stopping a walk ----------------------------------------------------------

/// The values a walk visits between two checks of the run's deadline and
/// cancel flag.
const CHECK_WALKED: u32 = 1 << 16;

thread_local! {
    /// Whether a walk on this thread stopped at the run's deadline or
    /// cancellation since the run last asked ([`take_stopped_walk`]).
    static WALK_STOPPED: Cell<bool> = const { Cell::new(false) };
}

/// Counts the values one walk visits, and checks the deadline and cancel
/// flag of the run on this thread ([`DropScope`]) once per 65,536 of them.
/// Once the run must stop, the walk returns at once with any answer, and
/// the run fails with `LR011` when it next asks [`take_stopped_walk`]: a
/// walk over a value whose parts are shared may otherwise not end. Outside
/// a run, a walk never stops.
pub struct WalkBudget {
    left: u32,
    stopped: bool,
}

impl WalkBudget {
    /// The budget of a walk that starts now: it stops at once when an
    /// earlier walk of the run stopped.
    #[inline]
    pub fn new() -> WalkBudget {
        WalkBudget {
            left: CHECK_WALKED,
            stopped: WALK_STOPPED.try_with(Cell::get).unwrap_or(false),
        }
    }

    /// Counts one value; whether the walk must stop.
    #[inline]
    pub fn stops(&mut self) -> bool {
        self.left -= 1;
        if self.left == 0 {
            self.left = CHECK_WALKED;
            self.stopped = self.stopped || walk_must_stop();
        }
        self.stopped
    }
}

impl Default for WalkBudget {
    fn default() -> WalkBudget {
        WalkBudget::new()
    }
}

/// Run a long operation in interruptible steps only if this thread
/// actually has a deadline or cancellation flag.
pub(crate) fn watched() -> bool {
    WATCH
        .try_with(|watch| {
            watch
                .borrow()
                .as_ref()
                .is_some_and(|w| w.deadline.is_some() || w.cancel.is_some())
        })
        .unwrap_or(false)
}

#[cold]
pub(crate) fn walk_must_stop() -> bool {
    let passed = WATCH
        .try_with(|watch| watch.borrow().as_ref().is_some_and(DropWatch::passed))
        .unwrap_or(false);
    if passed {
        let _ = WALK_STOPPED.try_with(|stopped| stopped.set(true));
        stopping();
    }
    passed
}

/// Whether a walk on this thread stopped at the run's deadline or
/// cancellation since the last call. A run that finds it did fails with
/// `LR011`: the answer of the stopped walk is meaningless.
#[inline]
pub fn take_stopped_walk() -> bool {
    WALK_STOPPED
        .try_with(|stopped| stopped.replace(false))
        .unwrap_or(false)
}

// Dropping -----------------------------------------------------------------
//
// Dropping a value drops the values inside it, and the compiler's drop
// would recurse once per level. Instead, a container drops its children
// itself, counting how many such drops are open on the thread's stack;
// past `MAX_NESTED`, a value waits in a list that the outermost drop works
// through. The stack then holds at most `MAX_NESTED` levels, whatever the
// depth of the value.
//
// A run stops at its deadline or on cancellation, and dropping millions
// of values takes longer than the stop may: the values it leaves behind
// (its inputs, what it built so far), or a large value it drops just
// then. While a run is in a [`DropScope`], drops count the values they
// drop and check the run's deadline and cancel flag every
// `CHECK_DROPPED` of them. Once the run stops ([`stopping`]), the
// containers it drops wait in a second list instead, and go in batches to
// one thread that drops them, so the host has the run's error first.
// Without threads (`wasm32`), or while that thread is behind, a batch
// drops where it is.

/// The container drops that may be open on the stack at once. A drop's
/// frame holds the deadline counting too, so 64 of them overflowed a
/// 64 KiB stack in a debug build on x86_64; deeper values wait in
/// `DEFERRED`, which costs no stack.
const MAX_NESTED: u32 = 16;

/// The values dropped between two checks of the run's deadline.
const CHECK_DROPPED: u32 = 1 << 16;

/// The containers sent to the dropping thread at once.
const AWAY_BATCH: usize = 4096;

/// The batches that may wait for the dropping thread; past them a batch
/// drops where it is.
const AWAY_QUEUE: usize = 256;

/// The state of dropping on one thread.
struct Drops {
    /// The container drops open on this thread's stack.
    depth: Cell<u32>,
    /// Whether values wait in `DEFERRED`.
    waiting: Cell<bool>,
    /// The [`DropScope`]s open.
    scopes: Cell<u32>,
    /// Whether the run in the scope stops, so that the containers it drops
    /// wait in `AWAY`.
    stopping: Cell<bool>,
    /// The values dropped in the scope since its deadline was last
    /// checked.
    dropped: Cell<u32>,
}

thread_local! {
    static DROPS: Drops = const {
        Drops {
            depth: Cell::new(0),
            waiting: Cell::new(false),
            scopes: Cell::new(0),
            stopping: Cell::new(false),
            dropped: Cell::new(0),
        }
    };
    /// Values too deep to drop where they were reached.
    static DEFERRED: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    /// The containers dropped since the run began to stop, not yet sent.
    static AWAY: RefCell<Vec<Away>> = const { RefCell::new(Vec::new()) };
    /// The deadline and cancel flag of the innermost [`DropScope`].
    static WATCH: RefCell<Option<DropWatch>> = const { RefCell::new(None) };
}

impl Drop for Value {
    #[inline]
    fn drop(&mut self) {
        if owns_children(self) {
            drop_children(self);
        }
    }
}

/// Whether dropping `value` drops values inside it: it is the last
/// reference to an array, object, annotated value or function.
#[inline]
fn owns_children(value: &Value) -> bool {
    match value {
        Value::Array(items) => !items.is_empty() && Arc::strong_count(items) == 1,
        Value::Object(object) => !object.is_empty() && object.is_unique(),
        Value::Annotated(annotated) => Arc::strong_count(annotated) == 1,
        Value::Function(function) => Arc::strong_count(&function.0) == 1,
        _ => false,
    }
}

fn drop_children(value: &mut Value) {
    // Unavailable only while the thread exits: the value then drops as the
    // compiler drops it.
    let Ok((depth, stopping)) = DROPS.try_with(|drops| (drops.depth.get(), drops.stopping.get()))
    else {
        return;
    };
    if stopping {
        drop_away(std::mem::replace(value, Value::Null));
        return;
    }
    if depth >= MAX_NESTED {
        let deferred = DEFERRED.try_with(|deferred| {
            deferred
                .borrow_mut()
                .push(std::mem::replace(value, Value::Null));
        });
        if deferred.is_ok() {
            DROPS.with(|drops| drops.waiting.set(true));
        }
        return;
    }
    let stopped = {
        let _open = Open::at(depth);
        match value {
            // A long array counts its items as it goes, so that the run
            // can stop within it.
            Value::Array(items) => match Arc::get_mut(items) {
                Some(items) => {
                    let mut stopped = false;
                    for chunk in items.chunks_mut(CHECK_DROPPED as usize) {
                        for item in chunk.iter_mut() {
                            if owns_children(item) {
                                drop(std::mem::replace(item, Value::Null));
                            }
                        }
                        if count_dropped(chunk.len()) {
                            stopped = true;
                            break;
                        }
                    }
                    stopped
                }
                None => false,
            },
            _ => {
                let mut children = 0;
                for_each_child(value, &mut |child| {
                    children += 1;
                    if owns_children(child) {
                        drop(std::mem::replace(child, Value::Null));
                    }
                });
                count_dropped(children)
            }
        }
    };
    // The run stopped while the array dropped: the rest goes with it.
    if stopped && matches!(value, Value::Array(_)) {
        drop_away(std::mem::replace(value, Value::Null));
    }
    if depth == 0 && DROPS.with(|drops| drops.waiting.get()) {
        drain();
    }
}

/// Counts `count` values dropped and, once per [`CHECK_DROPPED`] in a
/// [`DropScope`], checks the run's deadline and cancel flag. Whether the
/// run stops.
#[inline]
fn count_dropped(count: usize) -> bool {
    DROPS.with(|drops| {
        if drops.scopes.get() == 0 {
            return false;
        }
        let dropped = drops
            .dropped
            .get()
            .saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        if dropped < CHECK_DROPPED {
            drops.dropped.set(dropped);
            return false;
        }
        drops.dropped.set(0);
        if drops.stopping.get()
            || WATCH.with_borrow(|watch| watch.as_ref().is_some_and(DropWatch::passed))
        {
            drops.stopping.set(true);
        }
        drops.stopping.get()
    })
}

/// One more container drop open on the stack, until this is dropped, also
/// when a drop panics.
struct Open(u32);

impl Open {
    fn at(depth: u32) -> Open {
        DROPS.with(|drops| drops.depth.set(depth + 1));
        Open(depth)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        DROPS.with(|drops| drops.depth.set(self.0));
    }
}

/// Drops the values that waited, and those they defer in turn, one level
/// below the outermost drop.
#[cold]
fn drain() {
    let _open = Open::at(0);
    while let Some(value) = DEFERRED
        .try_with(|deferred| deferred.borrow_mut().pop())
        .ok()
        .flatten()
    {
        drop(value);
    }
    let _ = DEFERRED.try_with(|deferred| {
        let mut deferred = deferred.borrow_mut();
        if deferred.capacity() > 1024 {
            *deferred = Vec::new();
        }
    });
    DROPS.with(|drops| drops.waiting.set(false));
}

/// What a stopped run dropped: a container, or anything else
/// [`drop_later`] took.
enum Away {
    Value(#[allow(dead_code)] Value),
    Other(#[allow(dead_code)] Box<dyn Send>),
}

/// Drops `garbage`, on another thread when the run on this thread stops
/// in a [`DropScope`]: for what a builtin builds, such as a `Vec` of
/// millions of values, which then goes at once instead of value by value.
pub fn drop_later<T: Send + 'static>(garbage: T) {
    if DROPS
        .try_with(|drops| drops.stopping.get())
        .unwrap_or(false)
    {
        keep_away(Away::Other(Box::new(garbage)));
    } else {
        drop(garbage);
    }
}

/// A host's cancellation signal. Polling must be cheap, must not block,
/// and must not enter the interpreter. It can happen while dropping values.
pub trait Cancellation: Send + Sync + std::fmt::Debug {
    fn is_cancelled(&self) -> bool;
}

impl Cancellation for std::sync::atomic::AtomicBool {
    fn is_cancelled(&self) -> bool {
        self.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The deadline and cancel flag a [`DropScope`] checks.
struct DropWatch {
    deadline: Option<std::time::Instant>,
    cancel: Option<Arc<dyn Cancellation>>,
}

impl DropWatch {
    fn passed(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|cancel| cancel.is_cancelled())
            // The clock is read only for a deadline: `wasm32-unknown-unknown`
            // has none.
            || self
                .deadline
                .is_some_and(|deadline| std::time::Instant::now() > deadline)
    }
}

/// A run on this thread, with its deadline and cancel flag. While it is
/// open, drops check them as they go, and the values the run drops once it
/// stops ([`stopping`], or a drop that finds the deadline passed) are
/// dropped on another thread. Open one before the run and drop it after
/// the run's values: what still waits is sent then. Scopes nest; the
/// outermost one ends the stop.
pub struct DropScope {
    /// The watch of the scope around this one.
    outer: Option<DropWatch>,
    /// Bound to its thread.
    _thread: std::marker::PhantomData<*const ()>,
}

impl DropScope {
    pub fn enter(
        deadline: Option<std::time::Instant>,
        cancel: Option<Arc<dyn Cancellation>>,
    ) -> DropScope {
        let _ = DROPS.try_with(|drops| drops.scopes.set(drops.scopes.get() + 1));
        let outer = WATCH
            .try_with(|watch| watch.replace(Some(DropWatch { deadline, cancel })))
            .ok()
            .flatten();
        DropScope {
            outer,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for DropScope {
    fn drop(&mut self) {
        let _ = WATCH.try_with(|watch| watch.replace(self.outer.take()));
        let outermost = DROPS
            .try_with(|drops| {
                drops.scopes.set(drops.scopes.get().saturating_sub(1));
                drops.scopes.get() == 0
            })
            .unwrap_or(false);
        if outermost {
            let _ = DROPS.try_with(|drops| {
                drops.stopping.set(false);
                drops.dropped.set(0);
            });
            let _ = WALK_STOPPED.try_with(|stopped| stopped.set(false));
            send_away();
        }
    }
}

/// The run on this thread stops: in a [`DropScope`], the containers it
/// drops from now on are dropped on another thread.
pub fn stopping() {
    let _ = DROPS.try_with(|drops| {
        if drops.scopes.get() > 0 {
            drops.stopping.set(true);
        }
    });
}

/// Keeps a container dropped while the run stops, to send with the next
/// batch.
#[cold]
fn drop_away(value: Value) {
    keep_away(Away::Value(value));
}

fn keep_away(garbage: Away) {
    let full = AWAY.try_with(|away| {
        let mut away = away.borrow_mut();
        away.push(garbage);
        away.len() >= AWAY_BATCH
    });
    if full.unwrap_or(false) {
        send_away();
    }
}

/// Sends the containers that wait to the dropping thread, or drops them
/// here when it cannot take them.
fn send_away() {
    let Ok(batch) = AWAY.try_with(|away| std::mem::take(&mut *away.borrow_mut())) else {
        return;
    };
    if batch.is_empty() {
        return;
    }
    static DROPPER: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<Vec<Away>>>> =
        std::sync::OnceLock::new();
    let dropper = DROPPER.get_or_init(|| {
        let (sender, batches) = std::sync::mpsc::sync_channel::<Vec<Away>>(AWAY_QUEUE);
        std::thread::Builder::new()
            .name("lina-drop".to_owned())
            .spawn(move || batches.into_iter().for_each(drop))
            .ok()
            .map(|_| sender)
    });
    let batch = match dropper {
        Some(sender) => match sender.try_send(batch) {
            Ok(()) => return,
            Err(
                std::sync::mpsc::TrySendError::Full(batch)
                | std::sync::mpsc::TrySendError::Disconnected(batch),
            ) => batch,
        },
        None => batch,
    };
    // Dropped where it is, as outside a scope, so that it does not wait
    // again.
    let (scopes, stopping) =
        DROPS.with(|drops| (drops.scopes.replace(0), drops.stopping.replace(false)));
    drop(batch);
    DROPS.with(|drops| {
        drops.scopes.set(scopes);
        drops.stopping.set(stopping);
    });
}

/// Calls `f` with each value directly inside `value`, when `value` is the
/// last reference to them.
fn for_each_child(value: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    match value {
        Value::Array(items) => {
            if let Some(items) = Arc::get_mut(items) {
                for item in items {
                    f(item);
                }
            }
        }
        Value::Object(object) => object.for_each_value_mut(f),
        Value::Annotated(annotated) => {
            if let Some(annotated) = Arc::get_mut(annotated) {
                f(&mut annotated.value);
                annotated.metadata.for_each_value_mut(f);
                if let Some(attributes) = &mut annotated.attributes {
                    crate::object::attribute_values_mut(attributes, f);
                }
            }
        }
        Value::Function(function) => {
            if let Some(callable) = Arc::get_mut(&mut function.0) {
                callable.for_each_value_mut(f);
            }
        }
        _ => {}
    }
}

// Printing -----------------------------------------------------------------

/// The deepest level `Debug` prints; deeper values print as `…`. Printing
/// recurses, through the formatter's frames, so this stays small.
const MAX_DEBUG_DEPTH: u32 = 64;

thread_local! {
    static DEBUG_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Runs `print` for a container one level deeper, or prints `…` past
/// [`MAX_DEBUG_DEPTH`], so `Debug` stays shallow on any value.
pub(crate) fn debug_nested(
    f: &mut std::fmt::Formatter<'_>,
    print: impl FnOnce(&mut std::fmt::Formatter<'_>) -> std::fmt::Result,
) -> std::fmt::Result {
    let depth = DEBUG_DEPTH.try_with(Cell::get).unwrap_or(MAX_DEBUG_DEPTH);
    if depth >= MAX_DEBUG_DEPTH {
        return f.write_str("…");
    }
    DEBUG_DEPTH.set(depth + 1);
    let result = print(f);
    DEBUG_DEPTH.set(depth);
    result
}

#[cfg(test)]
mod tests {
    use std::hash::BuildHasher;

    use super::*;
    use crate::{Annotated, Attributes, Callable, Function, Object, QName};

    /// Deeper than any recursive walk survives on a small stack.
    const DEPTH: usize = 200_000;

    /// Runs `test` on a thread with a 256 KiB stack: a walk that recursed
    /// once per level would overflow it many times over.
    fn on_small_stack(test: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(test)
            .unwrap()
            .join()
            .unwrap();
    }

    fn nested(wrap: impl Fn(Value) -> Value) -> Value {
        (0..DEPTH).fold(Value::from(1), |inner, _| wrap(inner))
    }

    fn array(inner: Value) -> Value {
        Value::array(vec![inner])
    }

    fn object(inner: Value) -> Value {
        Value::Object(Object::from_entries(vec![(Key::new("a"), inner)]))
    }

    #[derive(Debug)]
    struct Holder(Vec<Value>);

    impl Callable for Holder {
        fn name(&self) -> Option<&str> {
            None
        }
        fn arity(&self) -> usize {
            0
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn for_each_value_mut(&mut self, f: &mut dyn FnMut(&mut Value)) {
            self.0.iter_mut().for_each(f);
        }
    }

    #[test]
    fn values_of_any_depth_drop() {
        on_small_stack(|| {
            drop(nested(array));
            drop(nested(object));
            // In metadata, in key attributes and in a function's values.
            drop(nested(|inner| {
                Value::from(1).with_metadata(object(inner).as_object().unwrap().clone())
            }));
            drop(nested(|inner| {
                let key = Key::new("a")
                    .with_attributes(Attributes::from_entries(vec![(QName::local("x"), inner)]));
                Value::Object(Object::from_entries(vec![(key, Value::Null)]))
            }));
            drop(nested(|inner| {
                Value::Annotated(Arc::new(Annotated {
                    value: Value::Null,
                    metadata: Object::new(),
                    attributes: Some(Arc::new(Attributes::from_entries(vec![(
                        QName::local("x"),
                        inner,
                    )]))),
                    namespace: None,
                    raw: None,
                }))
            }));
            drop(nested(|inner| {
                Value::Function(Function::new(Holder(vec![inner])))
            }));
            // Two levels of each, alternating.
            drop(nested(|inner| object(array(inner))));
        });
    }

    /// A run that stops leaves its values to the dropping thread: they go
    /// at once, deep ones too, and the scope sends what waits as it ends.
    /// A drop in a scope whose deadline passed stops within a large array.
    #[test]
    fn a_stopped_run_drops_its_values_elsewhere() {
        on_small_stack(|| {
            let many = || -> Vec<Value> {
                (0..200_000)
                    .map(|i| Value::array(vec![Value::from(i), Value::string("x")]))
                    .collect()
            };
            let scope = DropScope::enter(None, None);
            stopping();
            drop(many());
            drop(nested(array));
            assert!(DROPS.with(|drops| drops.stopping.get()));
            assert!(AWAY.with_borrow(|away| !away.is_empty()));
            drop(scope);
            assert!(!DROPS.with(|drops| drops.stopping.get()));
            assert!(AWAY.with_borrow(Vec::is_empty));

            let passed = std::time::Instant::now();
            let scope = DropScope::enter(Some(passed), None);
            drop(Value::array(many()));
            // The array was moved away part way, with the items its drop
            // reached after the check.
            assert!(DROPS.with(|drops| drops.stopping.get()));
            assert!((1..100_000).contains(&AWAY.with_borrow(Vec::len)));
            drop(scope);

            // Outside a scope, `stopping` changes nothing.
            stopping();
            assert!(!DROPS.with(|drops| drops.stopping.get()));
            drop(many());
            assert!(AWAY.with_borrow(Vec::is_empty));
        });
    }

    #[test]
    fn shared_parts_survive_a_drop() {
        on_small_stack(|| {
            let shared = nested(array);
            let outer = nested(|inner| Value::array(vec![inner, shared.clone()]));
            drop(outer);
            let mut depth = 0;
            let mut value = &shared;
            while let Some([inner]) = value.as_array() {
                value = inner;
                depth += 1;
            }
            assert_eq!(depth, DEPTH);
            assert_eq!(value, &Value::from(1));
        });
    }

    #[test]
    fn values_of_any_depth_compare_and_hash() {
        on_small_stack(|| {
            for wrap in [array as fn(Value) -> Value, object] {
                let a = nested(wrap);
                let b = nested(wrap);
                let c = wrap(nested(wrap));
                assert!(a.op_equals(&b));
                assert!(!a.op_equals(&c));
                assert_eq!(a.canonical_cmp(&b), Ordering::Equal);
                assert_eq!(a.canonical_cmp(&c), Ordering::Less);
                assert_eq!(c.canonical_cmp(&a), Ordering::Greater);
                let state = std::collections::hash_map::RandomState::new();
                assert_eq!(state.hash_one(&a), state.hash_one(&b));
            }
        });
    }

    #[test]
    fn debug_stops_at_a_bounded_depth() {
        for wrap in [array as fn(Value) -> Value, object] {
            let printed = format!("{:?}", nested(wrap));
            assert!(printed.contains('…') && printed.len() < 10_000, "{printed}");
        }
    }

    #[test]
    fn walks_agree_with_a_recursive_definition() {
        let samples = [
            Value::array(vec![Value::from(1), Value::array(vec![Value::from(2)])]),
            Value::array(vec![Value::from(1), Value::array(vec![Value::from(3)])]),
            Value::array(vec![Value::from(1)]),
            Value::Range(crate::Range { start: 1, end: 2 }),
            Value::array(vec![Value::from(1), Value::from(2)]),
            object(Value::from(1)),
            Value::Object(Object::from_entries(vec![
                (Key::new("a"), Value::from(1)),
                (Key::new("b"), Value::from(2)),
            ])),
            Value::Object(Object::from_entries(vec![(Key::new("b"), Value::from(1))])),
        ];
        for a in &samples {
            for b in &samples {
                let order = a.canonical_cmp(b);
                assert_eq!(order == Ordering::Equal, a.op_equals(b), "{a:?} {b:?}");
                assert_eq!(order.reverse(), b.canonical_cmp(a), "{a:?} {b:?}");
            }
        }
        assert_eq!(samples[0].canonical_cmp(&samples[1]), Ordering::Less);
        assert_eq!(samples[2].canonical_cmp(&samples[0]), Ordering::Less);
        assert_eq!(samples[3].canonical_cmp(&samples[4]), Ordering::Greater);
        assert_eq!(samples[5].canonical_cmp(&samples[6]), Ordering::Less);
        assert_eq!(samples[6].canonical_cmp(&samples[7]), Ordering::Less);
    }
}
