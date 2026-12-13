//! Runs cancelled at random moments, from many threads at once, release
//! all their memory. A test binary of its own: the allocator counts the
//! bytes every thread of the process holds.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Duration;

use lina::{Engine, Inputs, RunOptions};

/// The system allocator, counting the bytes allocated and not freed.
struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call is passed to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: forwarded.
        unsafe { System.dealloc(pointer, layout) };
        LIVE.fetch_sub(layout.size() as isize, Ordering::Relaxed);
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            LIVE.fetch_add(layout.size() as isize, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: forwarded.
        let moved = unsafe { System.realloc(pointer, layout, size) };
        if !moved.is_null() {
            LIVE.fetch_add(size as isize - layout.size() as isize, Ordering::Relaxed);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A JSON array of `records` objects.
fn records(records: usize) -> Vec<u8> {
    let mut text = String::from("[");
    for i in 0..records {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&format!(r#"{{"id":{i},"name":"record {i}"}}"#));
    }
    text.push(']');
    text.into_bytes()
}

#[test]
fn cancelled_runs_release_their_memory() {
    let engine = Engine::new();
    let scripts = [
        // Reading and evaluating: the payload, a large range and the
        // records built from it are live when the run is cancelled.
        "%lina 0.1\noutput application/json\n---\nsizeOf((1 to 2000000) map ((i) -> { i: i, r: payload[i % 1000] }))",
        // Writing a huge text from a small value.
        "%lina 0.1\noutput application/json\n---\n(1 to 30) reduce ((i, acc = \"ab\") -> [acc, { a: acc, b: [acc] }])",
        // Streaming.
        "%lina 0.1\noutput application/json\n---\npayload map { id: $.id, name: upper($.name) }",
    ];
    let scripts: Vec<_> = scripts
        .iter()
        .map(|source| engine.compile(source).unwrap())
        .collect();
    let payload = records(100_000);
    let run = |script: &lina::Script, delay: Duration| {
        let cancel = Arc::new(AtomicBool::new(false));
        let options = RunOptions {
            cancel: Some(cancel.clone()),
            ..RunOptions::default()
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(delay);
                cancel.store(true, Ordering::Relaxed);
            });
            let mut out = Vec::new();
            let inputs = Inputs::new().reader("payload", &payload[..], Some("application/json"));
            let result = script.run_to(inputs, &mut out, &options);
            if let Err(error) = result {
                assert_eq!(error.code, "LR011", "{error:?}");
            }
        });
    };
    // Each round runs every script on threads of its own, which end with
    // the round, so nothing a thread keeps outlives it.
    let round = |delay: u64| {
        std::thread::scope(|scope| {
            for (i, script) in scripts.iter().enumerate() {
                for thread in 0..4 {
                    let delay = Duration::from_millis(delay + (i * 4 + thread) as u64 * 3);
                    scope.spawn(move || run(script, delay));
                }
            }
        });
    };
    // Plans and other values made once per script or process.
    round(5);
    let before = LIVE.load(Ordering::SeqCst);
    for delay in [0, 1, 2, 4, 8, 16, 32, 64, 1, 0] {
        round(delay);
    }
    // A stopped run's values are freed on another thread, a moment later.
    let waited = std::time::Instant::now();
    let mut after = LIVE.load(Ordering::SeqCst);
    while after - before >= 64 * 1024 && waited.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
        after = LIVE.load(Ordering::SeqCst);
    }
    assert!(
        after - before < 64 * 1024,
        "{} bytes more are held after the cancelled runs ({before} before, {after} after)",
        after - before
    );
}
