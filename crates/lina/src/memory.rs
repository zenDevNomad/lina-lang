//! Counting allocations, so that runs can be held to
//! [`Limits::max_memory_bytes`](lina_runtime::Limits::max_memory_bytes)
//! and [`crate::RunStats`] can report them.
//!
//! The memory a run holds is what its thread allocated since the run
//! started and did not free. The process's global allocator sees that, so
//! a host installs [`CountingAllocator`] as its global allocator, or
//! reports its own allocator's counts with [`set_allocation_counter`].
//! The command line, the C ABI, the Python and the Node bindings install
//! [`CountingAllocator`].

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use lina_runtime::{AllocationCount, RunOptions, Watch};

use crate::{Error, ErrorClass};

pub use lina_runtime::set_allocation_counter;

/// The system allocator, counting what each thread allocates and frees.
/// Install it as the global allocator to use memory limits.
///
/// ```rust
/// #[global_allocator]
/// static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;
/// ```
///
/// Each allocation updates a thread-local counter. The allocator itself
/// never rejects a request for exceeding the limit.
pub struct CountingAllocator;

thread_local! {
    // `const` and without a destructor, so it is safe to touch from the
    // allocator at any point of a thread's life.
    static COUNT: Cell<AllocationCount> = const {
        Cell::new(AllocationCount {
            allocations: 0,
            allocated_bytes: 0,
            freed_bytes: 0,
        })
    };
}

/// Whether the live bytes of the whole process are counted too.
static PROCESS: AtomicBool = AtomicBool::new(false);
static PROCESS_LIVE: AtomicI64 = AtomicI64::new(0);

#[inline]
fn record(allocated: usize, freed: usize) {
    let _ = COUNT.try_with(|count| {
        let mut now = count.get();
        if allocated > 0 {
            now.allocations = now.allocations.wrapping_add(1);
        }
        now.allocated_bytes = now.allocated_bytes.wrapping_add(allocated as u64);
        now.freed_bytes = now.freed_bytes.wrapping_add(freed as u64);
        count.set(now);
    });
    if PROCESS.load(Ordering::Relaxed) {
        PROCESS_LIVE.fetch_add(allocated as i64 - freed as i64, Ordering::Relaxed);
    }
}

// SAFETY: every call is forwarded unchanged to the system allocator; the
// counting touches only a thread-local `Cell` and atomics.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded with the caller's layout.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record(layout.size(), 0);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded with the caller's layout.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record(layout.size(), 0);
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded with the caller's pointer, layout and size.
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if !moved.is_null() {
            record(new_size, layout.size());
        }
        moved
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: forwarded with the caller's pointer and layout.
        unsafe { System.dealloc(pointer, layout) };
        record(0, layout.size());
    }
}

impl CountingAllocator {
    /// What the current thread has allocated and freed so far.
    pub fn current() -> AllocationCount {
        COUNT.try_with(Cell::get).unwrap_or_default()
    }

    /// Starts counting the bytes the whole process holds as well, for
    /// [`CountingAllocator::process_live_bytes`]. Off, it costs one
    /// relaxed load per allocation.
    pub fn count_process() {
        PROCESS.store(true, Ordering::Relaxed);
    }

    /// The bytes allocated since [`CountingAllocator::count_process`] and
    /// not freed yet, less the bytes allocated before and freed since.
    pub fn process_live_bytes() -> i64 {
        PROCESS_LIVE.load(Ordering::Relaxed)
    }

    /// Whether it is the process's global allocator: whether an
    /// allocation shows in its count.
    fn is_global() -> bool {
        let before = CountingAllocator::current().allocations;
        drop(std::hint::black_box(Box::new(0u8)));
        CountingAllocator::current().allocations != before
    }
}

/// Whether the memory runs hold can be measured: a counter is installed,
/// or [`CountingAllocator`] is the global allocator, which is then
/// installed as the counter.
pub(crate) fn measured() -> bool {
    static GLOBAL: OnceLock<bool> = OnceLock::new();
    if *GLOBAL.get_or_init(CountingAllocator::is_global) {
        set_allocation_counter(CountingAllocator::current);
    }
    lina_runtime::allocation_count().is_some()
}

/// Enters a run on this thread ([`Watch::scope`]). Fails with `LI091` when
/// `options` set a memory limit that cannot be measured: a limit that
/// silently did nothing would be worse than none.
pub(crate) fn enter_run(options: &RunOptions) -> Result<lina_runtime::RunScope, Error> {
    if !measured() && options.limits.max_memory_bytes != u64::MAX {
        return Err(Error {
            kind: ErrorClass::Io,
            code: "LI091",
            message: "the run has a memory limit, but this process does not count allocations"
                .to_owned(),
            span: None,
            location: None,
            module: String::new(),
            help: Some(
                "install `lina::CountingAllocator` as the global allocator, or a counter with \
                 `lina::set_allocation_counter`"
                    .to_owned(),
            ),
            data_path: None,
            module_text: None,
        });
    }
    Ok(Watch::new(options).scope())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_memory_limit_that_cannot_be_measured_fails_the_run() {
        // The unit tests run on the system allocator and install no counter.
        let script = crate::Engine::new().compile("%lina 0.1\n---\n1").unwrap();
        let options = RunOptions {
            limits: lina_runtime::Limits {
                max_memory_bytes: 1 << 30,
                ..lina_runtime::Limits::default()
            },
            ..RunOptions::default()
        };
        let error = script.run(crate::Inputs::new(), &options).unwrap_err();
        assert_eq!(error.code, "LI091", "{}", error.message);
        assert_eq!(
            script
                .run(crate::Inputs::new(), &RunOptions::default())
                .unwrap()
                .bytes,
            b"1"
        );
    }

    #[test]
    fn counts_what_a_thread_allocates_and_frees() {
        let allocator = CountingAllocator;
        let layout = Layout::from_size_align(100, 8).unwrap();
        std::thread::spawn(move || {
            let start = CountingAllocator::current();
            // SAFETY: a non-zero layout; each block is freed once with the
            // layout it has.
            unsafe {
                let block = allocator.alloc(layout);
                assert!(!block.is_null());
                let grown = allocator.realloc(block, layout, 300);
                assert!(!grown.is_null());
                let now = CountingAllocator::current();
                assert_eq!(now.allocations - start.allocations, 2);
                assert_eq!(now.allocated_bytes - start.allocated_bytes, 400);
                assert_eq!(now.freed_bytes - start.freed_bytes, 100);
                allocator.dealloc(grown, Layout::from_size_align(300, 8).unwrap());
            }
            let end = CountingAllocator::current();
            assert_eq!(
                (end.allocated_bytes - start.allocated_bytes)
                    - (end.freed_bytes - start.freed_bytes),
                0
            );
        })
        .join()
        .unwrap();
    }
}
