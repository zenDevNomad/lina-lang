//! `xtask soak`: embeds Lina the way a long-running service does and checks
//! that it does not leak. One process compiles and runs the whole corpus
//! (`tests/corpus`) round after round, through the `lina` facade and
//! through the C ABI, from a pool of threads, with runs that fail, runs
//! cancelled before and during the run, runs that hit a deadline,
//! streamed runs, invalid C arguments and programs saved and loaded again
//! mixed in. Every round compiles every case again on new engines and drops
//! all of them at its end.
//!
//! After each round the command measures the bytes allocated and not yet
//! freed (a counting global allocator), the resident set size, and the C
//! ABI's live handles. It fails when a handle is still live after a round,
//! when the live heap after the last round exceeds the one after the
//! warm-up rounds by more than [`HEAP_SLACK`], when the resident set of
//! the last rounds exceeds that of the warm-up by more than [`RSS_SLACK`],
//! or when a run gives another result than its case expects (the facade)
//! or than the facade gave (the C ABI).
//!
//! The warm-up is long because process-wide caches fill over several
//! rounds: each regex in a `OnceLock` (the rules of `singularize` and
//! `pluralize`) keeps a lazy DFA cache, of bounded size, per thread that
//! used it, and every round brings new threads.
//!
//! It runs in a release build: from a debug build it starts
//! `cargo run --release` with the same arguments.

use std::ffi::{CStr, CString, c_char, c_void};
use std::io::Read;
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use lina_capi::*;

use crate::concurrency::{self, Prepared};
use crate::corpus;

/// How much the live heap may grow from the end of the warm-up to the end
/// of the last round. A round makes about 138,000 runs, so over the
/// default four measured rounds a leak of 2 bytes a run exceeds it. The
/// caches that still fill after the warm-up add about 250 KiB.
const HEAP_SLACK: isize = 1 << 20;
/// How much the resident set of the last two rounds (the smaller one) may
/// exceed the largest of the warm-up rounds. It catches what the live heap
/// does not count, such as memory a run maps itself: about 120 bytes a run
/// over the default rounds. After `malloc_trim` the resident set still
/// swings by up to 80 MiB between rounds on glibc, which hands memory back
/// unevenly, so one round's spike does not count.
const RSS_SLACK: i64 = 64 << 20;
/// Runs that loop until they are stopped.
const SPIN: &str =
    "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)";

/// The bytes allocated since counting began and not freed yet (less the
/// bytes allocated before and freed since), as the global allocator,
/// `lina::CountingAllocator`, counts them.
fn live_heap() -> isize {
    isize::try_from(lina::CountingAllocator::process_live_bytes()).unwrap_or(isize::MAX)
}

/// The live heap once it stops changing: the values of runs that were
/// stopped are freed on Lina's dropping thread a moment after the run
/// returns.
fn settled_heap() -> isize {
    let mut last = live_heap();
    let mut steady = 0;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(20));
        let now = live_heap();
        steady = if now == last { steady + 1 } else { 0 };
        last = now;
        if steady == 5 {
            break;
        }
    }
    last
}

struct Options {
    rounds: usize,
    warmup: usize,
    threads: usize,
}

pub fn soak(args: impl Iterator<Item = String>) -> Result<()> {
    let args: Vec<String> = args.collect();
    if cfg!(debug_assertions) {
        let mut command = vec!["run", "--release", "--locked", "-q", "-p", "xtask", "--"];
        command.push("soak");
        command.extend(args.iter().map(String::as_str));
        return crate::run(crate::repo_root(), "cargo", &command);
    }
    let mut options = Options {
        // The glibc resident set can settle as late as round six even
        // with a flat live heap. Keep four full measured rounds.
        rounds: 10,
        warmup: 6,
        threads: 4,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| -> Result<usize> {
            Ok(args
                .next()
                .with_context(|| format!("{name} needs a value"))?
                .parse()?)
        };
        match arg.as_str() {
            "--rounds" => options.rounds = value("--rounds")?,
            "--warmup" => options.warmup = value("--warmup")?,
            "--threads" => options.threads = value("--threads")?.max(1),
            other => bail!("unknown option `{other}`"),
        }
    }
    if options.rounds <= options.warmup {
        bail!("--rounds must be larger than --warmup");
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // glibc opens up to eight malloc arenas per core as new threads
        // contend, and an arena keeps its memory: on 8 cores the resident
        // set stepped up by 69 MiB after the warm-up and then held. Capping
        // the arenas makes the resident set the same on every machine.
        // SAFETY: `mallopt` has no preconditions, and no other thread runs.
        unsafe { libc::mallopt(libc::M_ARENA_MAX, (options.threads * 2) as i32) };
    }
    let root = crate::repo_root();
    let cases = corpus::discover(&root.join(corpus::CORPUS))?;
    let scratch = std::env::temp_dir().join(format!("lina-soak-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let result = soak_rounds(&cases, &options, &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn soak_rounds(cases: &[corpus::Case], options: &Options, scratch: &Path) -> Result<()> {
    let started = Instant::now();
    lina::CountingAllocator::count_process();
    let mut samples = Vec::new();
    for round in 1..=options.rounds {
        let began = Instant::now();
        let tally = soak_round(cases, options.threads, scratch)?;
        let handles = live_handles();
        if handles != LiveHandles::default() {
            bail!("round {round} left C handles live: {handles:?}");
        }
        let (heap, rss) = (settled_heap(), rss()?);
        eprintln!(
            "xtask> soak round {round}: {} runs in {:.1}s; live heap {} KiB, resident {:.1} MiB",
            tally.runs,
            began.elapsed().as_secs_f64(),
            heap >> 10,
            rss as f64 / 1048576.0,
        );
        if !tally.failures.is_empty() {
            for failure in tally.failures.iter().take(20) {
                println!("  {failure}");
            }
            bail!(
                "round {round}: {} runs gave a wrong result",
                tally.failures.len()
            );
        }
        samples.push((heap, rss));
    }
    let base_heap = samples[options.warmup - 1].0;
    let last_heap = samples[samples.len() - 1].0;
    let heap_growth = last_heap - base_heap;
    let base_rss = samples[..options.warmup]
        .iter()
        .map(|sample| sample.1)
        .max();
    let last_rss = samples[samples.len().saturating_sub(2).max(options.warmup)..]
        .iter()
        .map(|sample| sample.1)
        .min();
    let rss_growth = last_rss.unwrap_or(0) as i64 - base_rss.unwrap_or(0) as i64;
    eprintln!(
        "xtask> soak: after the warm-up the live heap grew by {heap_growth} bytes (at most {HEAP_SLACK}) and the resident set by {:.1} MiB (at most {} MiB) in {:.0}s",
        rss_growth as f64 / 1048576.0,
        RSS_SLACK >> 20,
        started.elapsed().as_secs_f64(),
    );
    if heap_growth > HEAP_SLACK {
        bail!("the live heap grew by {heap_growth} bytes after the warm-up: a leak");
    }
    if rss_growth > RSS_SLACK {
        bail!(
            "the resident set grew by {:.1} MiB after the warm-up",
            rss_growth as f64 / 1048576.0
        );
    }
    Ok(())
}

#[derive(Default)]
struct Tally {
    runs: usize,
    failures: Vec<String>,
}

impl Tally {
    fn add(&mut self, other: Tally) {
        self.runs += other.runs;
        self.failures.extend(other.failures);
    }
}

/// One round: every case compiled on new engines and run through both
/// APIs, each with its own mix of extra runs.
fn soak_round(cases: &[corpus::Case], threads: usize, scratch: &Path) -> Result<Tally> {
    let shared = lina::Engine::new();
    let prepared = concurrency::parallel(cases.len(), threads, |index| {
        concurrency::prepare(index, &cases[index], &shared, scratch)
    })
    .into_iter()
    .collect::<Result<Vec<Prepared>>>()?;
    let engine = CEngine::new(&[])?;
    let tallies = concurrency::parallel(prepared.len(), threads, |index| {
        soak_case(&cases[index].id, &prepared[index], &engine)
    });
    let mut tally = Tally::default();
    for other in tallies {
        tally.add(other);
    }
    // Runs stopped while they run, on every thread at once.
    let stopped = concurrency::parallel(threads * 4, threads, |index| stopped_runs(index, &engine));
    for other in stopped {
        tally.add(other);
    }
    Ok(tally)
}

fn soak_case(id: &str, case: &Prepared, shared: &CEngine) -> Tally {
    let mut tally = Tally::default();
    let mut fail = |what: String| tally.failures.push(format!("{id}: {what}"));
    let rust = case.run();
    let outcome = corpus::judge(&case.expected, &rust, true);
    if !outcome.pass {
        fail(format!("the facade: {}", outcome.detail));
    }
    let mut runs = 1;
    let compiled = case.script.is_ok();
    let every = |n: usize, offset: usize| case.index % n == offset;
    if compiled && every(5, 0) {
        let cancel = Arc::new(AtomicBool::new(true));
        let run = case.run_with(|options| options.cancel = Some(cancel));
        // A run that fails anyway may fail before it checks the token.
        let stopped = String::from_utf8_lossy(&run.stderr).contains("LR011")
            || (rust.status != Some(0) && run.status != Some(0));
        if !stopped {
            fail("a cancelled run of the facade did not fail with LR011".to_owned());
        }
        runs += 1;
    }
    if compiled && every(5, 1) {
        // Ends at once or soon; either way its memory must come back.
        let _ = case.run_with(|options| options.limits.timeout = Some(Duration::from_micros(50)));
        runs += 1;
    }

    // The C ABI, on its own engine when the case has modules.
    let own;
    let engine = if case.roots.is_empty() {
        shared
    } else {
        match CEngine::new(&case.roots) {
            Ok(engine) => {
                own = engine;
                &own
            }
            Err(error) => {
                fail(format!("lina_engine_new: {error}"));
                return tally;
            }
        }
    };
    let name = case.path.file_name().map_or_else(
        || "script.lina".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let script = match engine.compile(&case.source, &name) {
        Ok(script) => script,
        // Relative imports resolve from the script's directory in the
        // facade only; any other compile error is the facade's too.
        Err(_) => {
            tally.runs += runs;
            return tally;
        }
    };
    let c_run = script.run(case, Extra::None);
    runs += 1;
    if let (Ok(c_out), Ok(_)) = (&c_run, &case.script)
        && rust.status == Some(0)
        && !script.native()
        && c_out != &rust.stdout
    {
        fail("the C ABI wrote another output than the facade".to_owned());
    }
    // `application/java` output is a native value through the C ABI, and
    // an error where the facade writes bytes.
    if c_run.is_ok() != (rust.status == Some(0)) && !script.native() {
        fail(format!(
            "the C ABI {} where the facade {}",
            if c_run.is_ok() { "succeeded" } else { "failed" },
            if rust.status == Some(0) {
                "succeeded"
            } else {
                "failed"
            }
        ));
    }
    if every(5, 2) {
        match script.run(case, Extra::Cancelled) {
            Err(code) if code == "LR011" || c_run.is_err() => {}
            other => fail(format!("a cancelled C run gave {other:?}")),
        }
        runs += 1;
    }
    if every(5, 3) {
        let _ = script.run(case, Extra::Deadline);
        runs += 1;
    }
    if every(7, 0) {
        match script.run(case, Extra::NullName) {
            Err(code) if code == "LI090" => {}
            other => fail(format!("a null input name gave {other:?}")),
        }
        runs += 1;
    }
    if every(11, 0)
        && let Ok(loaded) = script.reload(engine)
    {
        let loaded_run = loaded.run(case, Extra::None);
        runs += 1;
        if loaded_run.as_ref().ok() != c_run.as_ref().ok() {
            fail("a loaded program gave another result".to_owned());
        }
    }
    tally.runs += runs;
    tally
}

/// Runs of a script that loops until it is stopped: cancelled from another
/// thread or ended by a deadline, through both APIs.
fn stopped_runs(index: usize, engine: &CEngine) -> Tally {
    let mut tally = Tally {
        runs: 4,
        ..Tally::default()
    };
    let wait = Duration::from_millis(2 + (index % 5) as u64);
    let script = lina::Engine::new()
        .compile(SPIN)
        .expect("the loop compiles");
    let flag = Arc::new(AtomicBool::new(false));
    let options = lina::RunOptions {
        cancel: Some(flag.clone()),
        ..lina::RunOptions::default()
    };
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(wait);
            flag.store(true, Ordering::Relaxed);
        });
        script
            .run(lina::Inputs::new(), &options)
            .map_err(|error| error.code)
    });
    if !result.is_err_and(|code| code == "LR011") {
        tally
            .failures
            .push("a cancelled run of the facade did not stop with LR011".to_owned());
    }
    let mut options = lina::RunOptions::default();
    options.limits.timeout = Some(wait);
    if !script
        .run(lina::Inputs::new(), &options)
        .is_err_and(|error| error.code == "LR011")
    {
        tally
            .failures
            .push("a run of the facade did not stop at its deadline".to_owned());
    }
    let script = match engine.compile(SPIN, "spin.lina") {
        Ok(script) => script,
        Err(error) => {
            tally.failures.push(format!("the loop: {error}"));
            return tally;
        }
    };
    for extra in [Extra::CancelAfter(wait), Extra::Timeout(wait)] {
        match script.run_inputs(&[], extra) {
            Err(code) if code == "LR011" => {}
            other => tally
                .failures
                .push(format!("a stopped C run ({extra:?}) gave {other:?}")),
        }
    }
    tally
}

/// What a C run adds to a case's own options and inputs.
#[derive(Clone, Copy, Debug)]
enum Extra {
    None,
    /// A token raised before the run.
    Cancelled,
    /// A token raised from another thread after a while.
    CancelAfter(Duration),
    /// A deadline of one millisecond.
    Deadline,
    Timeout(Duration),
    /// The first input without a name: refused with `LI090`.
    NullName,
}

/// A `LinaEngine`.
struct CEngine(*mut LinaEngine);

// SAFETY: a `LinaEngine` compiles from many threads at once.
unsafe impl Send for CEngine {}
// SAFETY: as above.
unsafe impl Sync for CEngine {}

impl CEngine {
    fn new(roots: &[std::path::PathBuf]) -> Result<CEngine> {
        let roots = roots
            .iter()
            .map(|root| CString::new(root.to_string_lossy().as_bytes()))
            .collect::<Result<Vec<_>, _>>()?;
        let pointers: Vec<*const c_char> = roots.iter().map(|root| root.as_ptr()).collect();
        let mut error = ptr::null_mut();
        // SAFETY: `pointers.len()` NUL-terminated roots; `error` is writable.
        let engine = unsafe { lina_engine_new(pointers.as_ptr(), pointers.len(), &mut error) };
        if engine.is_null() {
            bail!("{}", take(error));
        }
        Ok(CEngine(engine))
    }

    fn compile(&self, source: &str, name: &str) -> Result<CScript, String> {
        let name = CString::new(name).map_err(|error| error.to_string())?;
        let mut error = ptr::null_mut();
        // SAFETY: a live engine and a valid source and name.
        let script = unsafe {
            lina_engine_compile(
                self.0,
                source.as_ptr(),
                source.len(),
                name.as_ptr(),
                std::ptr::null(),
                &mut error,
            )
        };
        if script.is_null() {
            return Err(take(error));
        }
        Ok(CScript(script))
    }
}

impl Drop for CEngine {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_new`, freed once.
        unsafe { lina_engine_free(self.0) };
    }
}

/// The code of a failed call's error, which it frees.
fn take(error: *mut LinaError) -> String {
    if error.is_null() {
        return "no error was set".to_owned();
    }
    // SAFETY: a live error, freed once.
    unsafe {
        let code = CStr::from_ptr(lina_error_code(error))
            .to_string_lossy()
            .into_owned();
        lina_error_free(error);
        code
    }
}

/// A `LinaScript`.
struct CScript(*mut LinaScript);

impl Drop for CScript {
    fn drop(&mut self) {
        // SAFETY: created by `lina_engine_compile` or `lina_engine_load`,
        // freed once.
        unsafe { lina_script_free(self.0) };
    }
}

unsafe extern "C" fn read_cursor(user: *mut c_void, buffer: *mut u8, capacity: usize) -> isize {
    // SAFETY: `user` is the cursor passed with the reader, `buffer` holds
    // `capacity` writable bytes.
    let (cursor, buffer) = unsafe {
        (
            &mut *user.cast::<std::io::Cursor<&[u8]>>(),
            std::slice::from_raw_parts_mut(buffer, capacity),
        )
    };
    cursor.read(buffer).map_or(-1, |read| read as isize)
}

unsafe extern "C" fn write_vec(user: *mut c_void, bytes: *const u8, len: usize) -> i32 {
    // SAFETY: `user` is the output passed with the writer, `bytes` holds
    // `len` readable bytes.
    unsafe { (*user.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, len)) };
    0
}

unsafe extern "C" fn drop_log(
    _level: i32,
    _prefix: *const c_char,
    _text: *const c_char,
    _user: *mut c_void,
) {
}

impl CScript {
    /// The script returns native values.
    fn native(&self) -> bool {
        // SAFETY: a live script; the type is a NUL-terminated string.
        let mime = unsafe { CStr::from_ptr(lina_script_output_media_type(self.0)) };
        lina::native::is_native_output(&mime.to_string_lossy())
    }

    /// Saves the program and loads it on `engine`.
    fn reload(&self, engine: &CEngine) -> Result<CScript, String> {
        let mut error = ptr::null_mut();
        // SAFETY: a live script and engine; the result is freed once.
        unsafe {
            let result = lina_script_serialize(self.0, &mut error);
            if result.is_null() {
                return Err(take(error));
            }
            let script = lina_engine_load(
                engine.0,
                lina_result_bytes(result),
                lina_result_len(result),
                &mut error,
            );
            lina_result_free(result);
            if script.is_null() {
                return Err(take(error));
            }
            Ok(CScript(script))
        }
    }

    /// Runs with the case's inputs, limits and payload stream.
    fn run(&self, case: &Prepared, extra: Extra) -> Result<Vec<u8>, String> {
        let params = lina::native::encode(&case.params).map_err(|error| error.to_string())?;
        let mut inputs: Vec<(CString, &[u8], Option<CString>)> = vec![(
            c"params".to_owned(),
            params.as_slice(),
            Some(CString::new(lina::native::VALUE_MEDIA_TYPE).expect("no NUL")),
        )];
        for (name, bytes, mime) in &case.inputs {
            inputs.push((
                CString::new(name.as_str()).map_err(|error| error.to_string())?,
                bytes.as_slice(),
                mime.map(|mime| CString::new(mime).expect("no NUL")),
            ));
        }
        let mut options = run_options(extra);
        let limits = &case.limits;
        let defaults = lina::Limits::default();
        let set = |value: usize, default: usize| if value == default { 0 } else { value as u64 };
        options.max_call_depth = set(limits.max_call_depth, defaults.max_call_depth);
        options.max_string_bytes = set(limits.max_string_bytes, defaults.max_string_bytes);
        options.max_collection_len = set(limits.max_collection_len, defaults.max_collection_len);
        options.max_json_depth = set(limits.max_json_depth, defaults.max_json_depth);
        if limits.max_steps != defaults.max_steps {
            options.max_steps = limits.max_steps;
        }
        if limits.max_output_bytes != defaults.max_output_bytes {
            options.max_output_bytes = limits.max_output_bytes;
        }
        if limits.max_memory_bytes != defaults.max_memory_bytes {
            options.max_memory_bytes = limits.max_memory_bytes;
        }
        if let Some(timeout) = limits.timeout
            && options.timeout_ms == 0
        {
            options.timeout_ms = timeout.as_millis().max(1) as u64;
        }
        let payload = case
            .stream
            .then(|| {
                inputs
                    .iter()
                    .position(|(name, ..)| name.as_bytes() == b"payload")
            })
            .flatten()
            .map(|at| inputs.remove(at));
        self.call(&inputs, payload.as_ref(), options, extra)
    }

    /// Runs with only `inputs`.
    fn run_inputs(
        &self,
        inputs: &[(CString, &[u8], Option<CString>)],
        extra: Extra,
    ) -> Result<Vec<u8>, String> {
        self.call(inputs, None, run_options(extra), extra)
    }

    fn call(
        &self,
        inputs: &[(CString, &[u8], Option<CString>)],
        payload: Option<&(CString, &[u8], Option<CString>)>,
        mut options: LinaRunOptions,
        extra: Extra,
    ) -> Result<Vec<u8>, String> {
        let mut inputs: Vec<LinaInput> = inputs
            .iter()
            .map(|(name, bytes, mime)| LinaInput {
                name: name.as_ptr(),
                bytes: bytes.as_ptr(),
                len: bytes.len(),
                mime: mime.as_ref().map_or(ptr::null(), |mime| mime.as_ptr()),
            })
            .collect();
        if let (Extra::NullName, Some(first)) = (extra, inputs.first_mut()) {
            first.name = ptr::null();
        }
        let cancel = Cancel(lina_cancel_new());
        if let Extra::Cancelled | Extra::CancelAfter(_) = extra {
            options.cancel = cancel.0;
        }
        if let Extra::Cancelled = extra {
            // SAFETY: a live token.
            unsafe { lina_cancel_cancel(cancel.0) };
        }
        std::thread::scope(|scope| {
            if let Extra::CancelAfter(wait) = extra {
                let cancel = &cancel;
                scope.spawn(move || {
                    std::thread::sleep(wait);
                    // SAFETY: a live token; it is freed after the scope.
                    unsafe { lina_cancel_cancel(cancel.0) };
                });
            }
            let mut error = ptr::null_mut();
            match payload {
                None => {
                    // SAFETY: a live script; inputs and options stay valid
                    // for the call; the result is freed once.
                    unsafe {
                        let result = lina_script_run(
                            self.0,
                            inputs.as_ptr(),
                            inputs.len(),
                            &options,
                            &mut error,
                        );
                        if result.is_null() {
                            return Err(take(error));
                        }
                        let len = lina_result_len(result);
                        let bytes = if len == 0 {
                            Vec::new()
                        } else {
                            std::slice::from_raw_parts(lina_result_bytes(result), len).to_vec()
                        };
                        lina_result_free(result);
                        Ok(bytes)
                    }
                }
                Some((name, bytes, mime)) => {
                    let mut cursor = std::io::Cursor::new(*bytes);
                    let reader = LinaReader {
                        name: name.as_ptr(),
                        read: Some(read_cursor),
                        user_data: (&mut cursor as *mut std::io::Cursor<&[u8]>).cast(),
                        mime: mime.as_ref().map_or(ptr::null(), |mime| mime.as_ptr()),
                    };
                    let mut out = Vec::<u8>::new();
                    // SAFETY: a live script; inputs, the reader, the output
                    // and options stay valid for the call.
                    let route = unsafe {
                        lina_script_run_stream(
                            self.0,
                            inputs.as_ptr(),
                            inputs.len(),
                            &reader,
                            1,
                            Some(write_vec),
                            (&mut out as *mut Vec<u8>).cast(),
                            &options,
                            &mut error,
                        )
                    };
                    if route < 0 {
                        return Err(take(error));
                    }
                    Ok(out)
                }
            }
        })
    }
}

/// Options with a log callback that drops what it gets, and `extra`'s
/// deadline.
fn run_options(extra: Extra) -> LinaRunOptions {
    let mut options = std::mem::MaybeUninit::<LinaRunOptions>::uninit();
    // SAFETY: `init` writes every field.
    let mut options = unsafe {
        lina_run_options_init(options.as_mut_ptr());
        options.assume_init()
    };
    options.log = Some(drop_log);
    match extra {
        Extra::Deadline => options.timeout_ms = 1,
        Extra::Timeout(wait) => options.timeout_ms = wait.as_millis().max(1) as u64,
        _ => {}
    }
    options
}

/// A `LinaCancel`.
struct Cancel(*mut LinaCancel);

// SAFETY: a `LinaCancel` may be raised from any thread.
unsafe impl Send for Cancel {}
// SAFETY: as above.
unsafe impl Sync for Cancel {}

impl Drop for Cancel {
    fn drop(&mut self) {
        // SAFETY: created by `lina_cancel_new`, freed once, after every run
        // and thread that used it.
        unsafe { lina_cancel_free(self.0) };
    }
}

/// The resident set size of this process, in bytes.
fn rss() -> Result<u64> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // glibc keeps freed memory in its arenas; give it back first, so
        // that the resident set counts what the process holds.
        // SAFETY: `malloc_trim` has no preconditions.
        unsafe { libc::malloc_trim(0) };
    }
    if cfg!(target_os = "linux") {
        let statm = std::fs::read_to_string("/proc/self/statm")?;
        let pages: u64 = statm
            .split_whitespace()
            .nth(1)
            .context("/proc/self/statm has no resident size")?
            .parse()?;
        // SAFETY: `sysconf` has no preconditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        return Ok(pages * page as u64);
    }
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .context("failed to run `ps`")?;
    let kib: u64 = String::from_utf8_lossy(&output.stdout).trim().parse()?;
    Ok(kib * 1024)
}
