//! The C ABI from many native threads at once, as a server host calls it:
//! one compiled script run with each thread's own inputs, limits, log
//! callbacks and cancellation tokens, and one engine compiling with a
//! module callback on every thread.

// The failure is a test fixture, returned rarely.
#![allow(clippy::result_large_err)]

use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread;
use std::time::{Duration, Instant};

use lina_capi::*;

const THREADS: usize = 12;
/// How long a cancelled or timed-out run may go on, with room for a debug
/// build on a loaded machine.
/// `LINA_TEST_SLACK` multiplies it, for builds that run many times slower
/// (ThreadSanitizer).
fn prompt_bound() -> Duration {
    let slack: u32 = std::env::var("LINA_TEST_SLACK")
        .ok()
        .and_then(|slack| slack.parse().ok())
        .unwrap_or(1);
    Duration::from_millis(750) * slack
}

fn text(pointer: *const c_char) -> String {
    assert!(!pointer.is_null());
    // SAFETY: the library returns NUL-terminated strings owned by a live handle.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// An error's code and message, the error freed.
fn failure(error: *mut LinaError) -> (String, String) {
    assert!(!error.is_null(), "a failed call must set the error");
    // SAFETY: a live error, freed once.
    unsafe {
        let failure = (
            text(lina_error_code(error)),
            text(lina_error_message(error)),
        );
        lina_error_free(error);
        failure
    }
}

struct Engine(*mut LinaEngine);

// SAFETY: compiling with an engine from many threads at once is allowed;
// only adding a resolver and freeing need it alone.
unsafe impl Send for Engine {}
// SAFETY: as above.
unsafe impl Sync for Engine {}

impl Engine {
    fn new() -> Engine {
        let mut error = ptr::null_mut();
        // SAFETY: no roots; `error` is writable.
        let engine = unsafe { lina_engine_new(ptr::null(), 0, &mut error) };
        assert!(error.is_null() && !engine.is_null());
        Engine(engine)
    }

    fn compile(&self, source: &str) -> Result<Script, (String, String)> {
        let mut error = ptr::null_mut();
        // SAFETY: a live engine and a valid source buffer.
        let script = unsafe {
            lina_engine_compile(
                self.0,
                source.as_ptr(),
                source.len(),
                c"main.lina".as_ptr(),
                std::ptr::null(),
                &mut error,
            )
        };
        if script.is_null() {
            Err(failure(error))
        } else {
            Ok(Script(script))
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_new`, freed once.
        unsafe { lina_engine_free(self.0) };
    }
}

struct Script(*mut LinaScript);

// SAFETY: a `LinaScript` is documented as safe to run from many threads.
unsafe impl Send for Script {}
// SAFETY: as above.
unsafe impl Sync for Script {}

impl Script {
    fn run(&self, payload: &[u8], options: &LinaRunOptions) -> Result<String, (String, String)> {
        let input = LinaInput {
            name: c"payload".as_ptr(),
            bytes: payload.as_ptr(),
            len: payload.len(),
            mime: c"application/json".as_ptr(),
        };
        let mut error = ptr::null_mut();
        // SAFETY: a live script, one valid input and valid options.
        let result = unsafe { lina_script_run(self.0, &input, 1, options, &mut error) };
        if result.is_null() {
            return Err(failure(error));
        }
        // SAFETY: a live result, freed once.
        unsafe {
            let len = lina_result_len(result);
            let bytes = if len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(lina_result_bytes(result), len).to_vec()
            };
            lina_result_free(result);
            Ok(String::from_utf8(bytes).unwrap())
        }
    }

    /// Runs with `payload` read through a callback and the output written
    /// through one.
    fn run_stream(
        &self,
        payload: &[u8],
        options: &LinaRunOptions,
    ) -> Result<(i32, String), (String, String)> {
        let mut source = payload;
        let reader = LinaReader {
            name: c"payload".as_ptr(),
            read: Some(read_slice),
            user_data: (&mut source as *mut &[u8]).cast(),
            mime: c"application/json".as_ptr(),
        };
        let mut out = Vec::<u8>::new();
        let mut error = ptr::null_mut();
        // SAFETY: a live script, one reader and a writer whose user data
        // outlive the call.
        let route = unsafe {
            lina_script_run_stream(
                self.0,
                ptr::null(),
                0,
                &reader,
                1,
                Some(write_vec),
                (&mut out as *mut Vec<u8>).cast(),
                options,
                &mut error,
            )
        };
        if route < 0 {
            return Err(failure(error));
        }
        Ok((route, String::from_utf8(out).unwrap()))
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_compile`, freed once.
        unsafe { lina_script_free(self.0) };
    }
}

unsafe extern "C" fn read_slice(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize {
    // SAFETY: `user` is the `&[u8]` passed by `run_stream`, and `buffer`
    // has room for `capacity` bytes.
    unsafe {
        let source = &mut *(user as *mut &[u8]);
        let len = source.len().min(capacity).min(8192);
        ptr::copy_nonoverlapping(source.as_ptr(), buffer, len);
        *source = &source[len..];
        len as isize
    }
}

unsafe extern "C" fn write_vec(user: *mut c_void, bytes: *const u8, len: usize) -> i32 {
    // SAFETY: `user` is the `Vec` passed by `run_stream`.
    unsafe { (*(user as *mut Vec<u8>)).extend_from_slice(std::slice::from_raw_parts(bytes, len)) };
    0
}

/// Each run's log callback writes to the run's own buffer.
unsafe extern "C" fn log_to(
    level: i32,
    prefix: *const c_char,
    line: *const c_char,
    user: *mut c_void,
) {
    // SAFETY: `user` is the run's `Mutex`.
    let entries = unsafe { &*(user as *const Mutex<Vec<String>>) };
    entries
        .lock()
        .unwrap()
        .push(format!("{level} {}: {}", text(prefix), text(line)));
}

fn options() -> LinaRunOptions {
    let mut options = std::mem::MaybeUninit::<LinaRunOptions>::uninit();
    // SAFETY: `init` writes every field.
    unsafe {
        lina_run_options_init(options.as_mut_ptr());
        options.assume_init()
    }
}

struct Cancel(*mut LinaCancel);

// SAFETY: a token may be raised from any thread while runs use it.
unsafe impl Send for Cancel {}
// SAFETY: as above.
unsafe impl Sync for Cancel {}

impl Cancel {
    fn new() -> Cancel {
        Cancel(lina_cancel_new())
    }

    fn cancel(&self) {
        // SAFETY: a live token.
        unsafe { lina_cancel_cancel(self.0) };
    }
}

impl Drop for Cancel {
    fn drop(&mut self) {
        // SAFETY: created by `lina_cancel_new`, freed once, after every run
        // that used it returned.
        unsafe { lina_cancel_free(self.0) };
    }
}

/// The tests of this file run at once, but the two that time how soon runs
/// stop measure them alone on the machine: each runs 12 threads, and on 8
/// vCPUs a debug build of one held up the other's cancelled runs past the
/// bound. The other tests share this lock, and those two hold it alone.
static TURNS: RwLock<()> = RwLock::new(());

/// A test that may run with the others.
fn together() -> RwLockReadGuard<'static, ()> {
    TURNS.read().unwrap_or_else(PoisonError::into_inner)
}

/// A test that runs alone among this file's tests.
fn alone() -> RwLockWriteGuard<'static, ()> {
    TURNS.write().unwrap_or_else(PoisonError::into_inner)
}

fn on_threads<T: Send>(threads: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let barrier = Barrier::new(threads);
    thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|thread| {
                let (barrier, f) = (&barrier, &f);
                scope.spawn(move || {
                    barrier.wait();
                    f(thread)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    })
}

/// Many native threads run one script at once, each with its own inputs,
/// limits, log callback and properties: every run gives what it gives
/// alone, and logs only to its own callback.
#[test]
#[cfg_attr(
    miri,
    ignore = "minutes of runs on many threads; the ThreadSanitizer run covers it"
)]
fn one_script_runs_on_many_native_threads() {
    let _turn = together();
    let engine = Engine::new();
    let script = engine
        .compile(
            "%lina 0.1\nimport prop from lina::Runtime\noutput application/json indent=false\n---\n\
             { n: log(\"n\", payload.n), who: prop(\"who\"), items: (1 to payload.n) map ($ * 2) }",
        )
        .unwrap();
    let run = |thread: usize, round: usize| {
        let n = 1 + (thread * 7 + round) % 40;
        let who = std::ffi::CString::new(format!("thread {thread}")).unwrap();
        let property = LinaProperty {
            name: c"who".as_ptr(),
            value: who.as_ptr(),
        };
        let entries = Mutex::new(Vec::<String>::new());
        let mut options = options();
        options.log = Some(log_to);
        options.log_user_data = &entries as *const _ as *mut c_void;
        options.properties = &property;
        options.property_count = 1;
        // Odd rounds allow fewer items than some payloads have.
        options.max_collection_len = if round % 2 == 1 { 20 } else { 0 };
        let result = script.run(format!(r#"{{"n": {n}}}"#).as_bytes(), &options);
        (n, round % 2 == 1, result, entries.into_inner().unwrap())
    };
    on_threads(THREADS, |thread| {
        for round in 0..40 {
            let (n, limited, result, logs) = run(thread, round);
            if limited && n > 20 {
                let (code, message) = result.unwrap_err();
                assert_eq!(code, "LR010");
                assert!(message.contains("20 items"), "{message}");
            } else {
                let items: Vec<String> = (1..=n).map(|i| (i * 2).to_string()).collect();
                assert_eq!(
                    result.unwrap(),
                    format!(
                        r#"{{"n":{n},"who":"thread {thread}","items":[{}]}}"#,
                        items.join(",")
                    )
                );
            }
            assert_eq!(logs, vec![format!("{LINA_LOG_INFO} n: {n}")]);
        }
    });
}

/// Called on every thread that compiles with the engine.
unsafe extern "C" fn modules(
    user: *mut c_void,
    path: *const c_char,
    _kind: *mut i32,
) -> *const c_char {
    // SAFETY: the test passes a counter as user data.
    let calls = unsafe { &*(user as *const AtomicUsize) };
    calls.fetch_add(1, Ordering::Relaxed);
    // SAFETY: Lina passes a NUL-terminated path.
    match unsafe { CStr::from_ptr(path) }.to_bytes() {
        b"acme::Fees" => c"%lina 0.1\nexport var fee = (amount) -> amount / 50".as_ptr(),
        _ => ptr::null(),
    }
}

/// One engine compiles on many native threads at once, its module callback
/// called on each.
#[test]
#[cfg_attr(
    miri,
    ignore = "minutes of runs on many threads; the ThreadSanitizer run covers it"
)]
fn one_engine_compiles_on_many_native_threads() {
    let _turn = together();
    let engine = Engine::new();
    let calls = AtomicUsize::new(0);
    let mut error = ptr::null_mut();
    // SAFETY: the engine is not used elsewhere yet; the counter outlives it.
    let added = unsafe {
        lina_engine_add_module_resolver(
            engine.0,
            Some(modules),
            &calls as *const _ as *mut c_void,
            &mut error,
        )
    };
    assert_eq!(added, 0);
    on_threads(THREADS, |thread| {
        for round in 0..20 {
            let amount = thread * 100 + round * 50;
            let script = engine
                .compile(&format!(
                    "%lina 0.1\nimport * from acme::Fees\noutput application/json\n---\nfee({amount})"
                ))
                .unwrap();
            // Every amount is a multiple of 50.
            assert_eq!(
                script.run(b"null", &options()).unwrap(),
                (amount / 50).to_string()
            );
        }
    });
    assert_eq!(calls.load(Ordering::Relaxed), THREADS * 20);
}

/// A script that runs long in each way a host runs it, and how.
struct Long {
    name: &'static str,
    script: Script,
    payload: Vec<u8>,
    stream: bool,
}

impl Long {
    fn run(&self, options: &LinaRunOptions) -> Result<String, (String, String)> {
        if self.stream {
            self.script
                .run_stream(&self.payload, options)
                .map(|(route, out)| {
                    assert_eq!(route, LINA_RUN_STREAMED);
                    out
                })
        } else {
            self.script.run(&self.payload, options)
        }
    }
}

fn long_runs(engine: &Engine) -> Vec<Long> {
    let mut records = String::from("[");
    for i in 0..200_000 {
        if i > 0 {
            records.push(',');
        }
        records.push_str(&format!(r#"{{"id":{i},"name":"record {i}"}}"#));
    }
    records.push(']');
    vec![
        Long {
            name: "evaluating",
            script: engine
                .compile("%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(payload.n)")
                .unwrap(),
            payload: br#"{"n": 40}"#.to_vec(),
            stream: false,
        },
        Long {
            name: "writing",
            script: engine
                .compile("%lina 0.1\noutput application/json\n---\n(1 to payload.n) reduce ((i, acc = \"ab\") -> [acc, acc])")
                .unwrap(),
            payload: br#"{"n": 40}"#.to_vec(),
            stream: false,
        },
        Long {
            name: "streaming",
            script: engine
                .compile("%lina 0.1\noutput application/json\n---\npayload map ((r) -> { id: r.id, n: (1 to 200) reduce ((i, acc = 0) -> acc + i) })")
                .unwrap(),
            payload: records.into_bytes(),
            stream: true,
        },
    ]
}

/// Tokens raised from other threads at random moments end the runs that
/// use them promptly with `LR011`; the script then runs as before.
#[test]
#[cfg_attr(
    miri,
    ignore = "minutes of runs on many threads; the ThreadSanitizer run covers it"
)]
fn cancellation_from_other_native_threads() {
    let _turn = alone();
    let engine = Engine::new();
    let runs = long_runs(&engine);
    let quick = engine
        .compile("%lina 0.1\noutput application/json\n---\nsizeOf(payload)")
        .unwrap();
    for long in &runs {
        let worst = on_threads(THREADS, |thread| {
            let mut worst = Duration::ZERO;
            for round in 0..4 {
                let cancel = Cancel::new();
                let mut options = options();
                options.cancel = cancel.0;
                let delay = Duration::from_millis(((thread * 17 + round * 31) % 60) as u64);
                let (result, late) = thread::scope(|scope| {
                    let canceller = scope.spawn(|| {
                        thread::sleep(delay);
                        cancel.cancel();
                        Instant::now()
                    });
                    let result = long.run(&options);
                    let ended = Instant::now();
                    (
                        result,
                        ended.saturating_duration_since(canceller.join().unwrap()),
                    )
                });
                let (code, message) = result.unwrap_err();
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    ("LR011", "the run was cancelled"),
                    "{}",
                    long.name
                );
                worst = worst.max(late);
                // The same token, lowered, lets the next run finish.
                // SAFETY: a live token.
                unsafe { lina_cancel_reset(cancel.0) };
                assert_eq!(quick.run(b"[1, 2]", &options).unwrap(), "2");
            }
            worst
        })
        .into_iter()
        .max()
        .unwrap();
        assert!(
            worst < prompt_bound(),
            "{}: a cancelled run went on for {worst:?}",
            long.name
        );
    }
}

/// Runs with a time limit stop soon after it, on every thread at once.
#[test]
#[cfg_attr(
    miri,
    ignore = "minutes of runs on many threads; the ThreadSanitizer run covers it"
)]
fn deadlines_hold_on_many_native_threads() {
    let _turn = alone();
    let engine = Engine::new();
    for long in &long_runs(&engine) {
        on_threads(THREADS, |_| {
            let mut options = options();
            options.timeout_ms = 50;
            let started = Instant::now();
            let (code, message) = long.run(&options).unwrap_err();
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("LR011", "the run exceeded its time limit"),
                "{}",
                long.name
            );
            assert!(
                started.elapsed() < Duration::from_millis(50) + prompt_bound(),
                "{}: {:?}",
                long.name,
                started.elapsed()
            );
        });
    }
}
