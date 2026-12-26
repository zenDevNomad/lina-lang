//! The memory a run holds: the heap bytes its thread allocated and did not
//! free since the run started.
//!
//! Lina cannot see allocations itself; the process's global allocator
//! does. A host that counts them per thread (`lina::CountingAllocator`, or
//! an allocator of its own) installs a counter with
//! [`set_allocation_counter`], and runs are then held to
//! [`Limits::max_memory_bytes`](crate::Limits::max_memory_bytes). The
//! allocator only counts: it never refuses an allocation. The run checks
//! the count where it checks its deadline, and as strings and collections
//! grow ([`crate::grow`]).

use std::cell::Cell;
use std::sync::OnceLock;

use crate::error::{Result, RuntimeError};

/// What the current thread has allocated and freed since it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AllocationCount {
    /// Heap allocations; a reallocation counts as one.
    pub allocations: u64,
    /// The bytes they asked for; a reallocation counts its new size.
    pub allocated_bytes: u64,
    /// The bytes freed; a reallocation counts its old size.
    pub freed_bytes: u64,
}

impl AllocationCount {
    /// The bytes allocated and not freed, modulo 2^64: a thread may free
    /// what another one allocated.
    fn live(self) -> u64 {
        self.allocated_bytes.wrapping_sub(self.freed_bytes)
    }
}

static COUNTER: OnceLock<fn() -> AllocationCount> = OnceLock::new();

/// Installs the function that returns what the current thread has
/// allocated and freed so far. A host that counts allocations (with its
/// own `#[global_allocator]`) installs it once; the first call wins.
pub fn set_allocation_counter(counter: fn() -> AllocationCount) {
    let _ = COUNTER.set(counter);
}

/// What the current thread has allocated and freed so far, when a counter
/// is installed.
pub fn allocation_count() -> Option<AllocationCount> {
    COUNTER.get().map(|counter| counter())
}

thread_local! {
    /// The thread's live bytes when the outermost run on it started.
    static RUN_START: Cell<Option<u64>> = const { Cell::new(None) };
}

/// The memory limit of a run: it fails once the run holds more than `max`
/// bytes.
#[derive(Clone, Copy, Debug)]
pub struct MemoryLimit {
    start: u64,
    max: u64,
}

impl MemoryLimit {
    /// The limit of `max` bytes for the run on this thread, counted from
    /// the start of the outermost run on it, or from now outside a run.
    /// `None` when `max` is `u64::MAX` (unlimited) or no counter is
    /// installed.
    pub fn new(max: u64) -> Option<MemoryLimit> {
        if max == u64::MAX {
            return None;
        }
        let now = allocation_count()?.live();
        let start = RUN_START.try_with(Cell::get).ok().flatten().unwrap_or(now);
        Some(MemoryLimit { start, max })
    }

    /// The bytes the run's thread allocated since the run started and did
    /// not free; 0 when it freed more than it allocated.
    pub fn used(&self) -> u64 {
        let now = allocation_count().map_or(self.start, AllocationCount::live);
        u64::try_from(now.wrapping_sub(self.start) as i64).unwrap_or(0)
    }

    /// The bytes the run may still allocate.
    pub(crate) fn left(&self) -> u64 {
        self.max.saturating_sub(self.used())
    }

    /// Fails with `LR010` once the run holds more than the limit. The
    /// values the run then drops are dropped on another thread
    /// ([`lina_value::DropScope`]).
    pub fn check(&self) -> Result<()> {
        self.check_allocation(0)
    }

    /// Check a buffer's planned growth before allocating it. The limit
    /// counts the live bytes, so an existing capacity counts only once.
    pub fn check_allocation(&self, additional: u64) -> Result<()> {
        if self.used().saturating_add(additional) > self.max {
            lina_value::stopping();
            return Err(RuntimeError::memory_limit(self.max));
        }
        Ok(())
    }
}

/// The scope of a run on this thread (see [`crate::Watch::scope`]): the
/// memory it holds is counted from its start, and the values it drops
/// once it stops are dropped on another thread. Scopes nest; a run that
/// `eval` or `run` starts counts towards the outermost one.
pub struct RunScope {
    outer: Option<u64>,
    _drops: lina_value::DropScope,
}

impl RunScope {
    pub(crate) fn enter(drops: lina_value::DropScope) -> RunScope {
        let now = allocation_count().map(AllocationCount::live);
        let outer = RUN_START
            .try_with(|start| {
                let outer = start.get();
                start.set(outer.or(now));
                outer
            })
            .ok()
            .flatten();
        RunScope {
            outer,
            _drops: drops,
        }
    }
}

impl Drop for RunScope {
    fn drop(&mut self) {
        let _ = RUN_START.try_with(|start| start.set(self.outer));
    }
}
