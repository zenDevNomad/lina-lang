//! The facade under concurrency: one compiled script run from many threads
//! at once, each run with its own inputs, limits, deadline and
//! cancellation, and an engine shared by compilations on many threads.
//! Every run must give what the same run gives alone.

// Errors are the facade's, returned rarely.
#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use lina::{
    CallbackResolver, Engine, Error, ErrorClass, ErrorKind, Inputs, Limits, LogSink,
    ModuleResolver, RunOptions, RunStats, Script, StandardHost,
};

const THREADS: usize = 16;

/// How long a cancelled or timed-out run may go on: release builds stop
/// within milliseconds; the bound leaves room for a debug build on a
/// loaded machine.
/// `LINA_TEST_SLACK` multiplies it, for builds that run many times slower
/// (ThreadSanitizer).
fn prompt_bound() -> Duration {
    let slack: u32 = std::env::var("LINA_TEST_SLACK")
        .ok()
        .and_then(|slack| slack.parse().ok())
        .unwrap_or(1);
    Duration::from_millis(750) * slack
}

/// The tests of this file run at once, but
/// [`stopped_runs_end_within_the_bound_on_every_path`], [`deadlines_hold_under_contention`] and
/// [`cancellation_at_random_moments_ends_runs_promptly`] measure runs alone
/// on the machine: the others, many of which run 16 threads, would hold
/// their runs up for hundreds of milliseconds (a debug build on 4 vCPUs,
/// and a release build reading 64 MiB on 8). Every other test shares this
/// lock, and the timing tests hold it alone.
static TURNS: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// A test that runs alone among this file's tests.
fn alone() -> std::sync::RwLockWriteGuard<'static, ()> {
    TURNS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A test that may run with the others.
fn together() -> std::sync::RwLockReadGuard<'static, ()> {
    TURNS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The tests that run the large phases take turns: each holds inputs of up
/// to 64 MiB on many threads, and run together on a 4-vCPU, 8 GB machine
/// they would stall one another for seconds.
fn heavy() -> (
    std::sync::RwLockReadGuard<'static, ()>,
    std::sync::MutexGuard<'static, ()>,
) {
    static HEAVY: Mutex<()> = Mutex::new(());
    let together = together();
    let heavy = HEAVY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    (together, heavy)
}

/// A small seeded generator, so a failing interleaving can be told apart.
struct SplitMix(u64);

impl SplitMix {
    fn seeded() -> SplitMix {
        let seed = std::env::var("LINA_STRESS_SEED")
            .ok()
            .and_then(|seed| seed.parse().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |since| since.as_nanos() as u64)
            });
        eprintln!("LINA_STRESS_SEED={seed}");
        SplitMix(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn compile(source: &str) -> Script {
    Engine::new().compile(source).unwrap()
}

/// What a run gave, comparable across runs: the output, or the error's
/// code and message.
fn outcome(result: Result<lina::Output, Error>) -> Result<String, (String, String)> {
    result
        .map(|output| String::from_utf8(output.bytes).unwrap())
        .map_err(|error| (error.code.to_owned(), error.message))
}

fn json_payload(text: &str) -> Inputs<'_> {
    Inputs::new().bytes("payload", text.as_bytes(), Some("application/json"))
}

fn with_limits(limits: Limits) -> RunOptions {
    RunOptions {
        limits,
        ..RunOptions::default()
    }
}

/// Runs `f(thread)` on `threads` threads that start together.
fn on_threads<T: Send>(threads: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let barrier = Barrier::new(threads);
    std::thread::scope(|scope| {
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

fn assert_cancelled(error: &Error, message: &str) {
    assert_eq!(
        error.kind,
        ErrorClass::Runtime(ErrorKind::Cancelled),
        "{error:?}"
    );
    assert_eq!(error.code, "LR011");
    assert_eq!(error.message, message);
}

/// Many threads run one script at once, each with its own inputs and
/// limits; every run gives what it gives alone, and counts the same steps.
#[test]
fn one_script_runs_on_many_threads_with_their_own_inputs_and_limits() {
    let _turn = together();
    let script = compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         { n: payload.n, squares: (1 to payload.n) map ((i) -> i * i), \
           total: (1 to payload.n) reduce ((i, acc = 0) -> acc + i), \
           names: payload.names map upper($) }",
    );
    // The limits of run `i`: a collection limit some inputs exceed, a step
    // limit others exceed, or none.
    let limits = |i: usize| match i % 3 {
        0 => Limits::default(),
        1 => Limits {
            max_collection_len: 120,
            ..Limits::default()
        },
        _ => Limits {
            max_steps: 400,
            ..Limits::default()
        },
    };
    let payload = |i: usize| {
        let n = 50 + (i * 7) % 150;
        format!(r#"{{"n": {n}, "names": ["ada", "grace", "run {i}"]}}"#)
    };
    let alone = |i: usize| {
        let mut stats = RunStats::default();
        let result = script.run_with_stats(
            json_payload(&payload(i)),
            &with_limits(limits(i)),
            &mut stats,
        );
        (outcome(result), stats.steps)
    };
    let expected: Vec<_> = (0..60).map(alone).collect();
    // Each kind of result occurs.
    assert!(expected.iter().any(|(result, _)| result.is_ok()));
    assert!(
        expected
            .iter()
            .any(|(result, _)| matches!(result, Err((code, message)) if code == "LR010" && message.contains("items")))
    );
    assert!(expected.iter().any(
        |(result, _)| matches!(result, Err((_, message)) if message.contains("evaluation steps"))
    ));
    on_threads(THREADS, |thread| {
        for round in 0..40 {
            let i = (thread * 13 + round * 7) % expected.len();
            assert_eq!(alone(i), expected[i], "run {i} on thread {thread}");
        }
    });
}

/// An engine shared by many threads compiles each script as it compiles
/// it alone; scripts it compiled run on threads it never saw.
#[test]
fn one_engine_compiles_on_many_threads() {
    let _turn = together();
    let engine = Engine::new().with_resolver(Arc::new(CallbackResolver(|path: &str| {
        let n: usize = path.strip_prefix("acme::M")?.parse().ok()?;
        Some(format!(
            "%lina 0.1\nexport var f = (x) -> x * {n}\nexport var name = \"m{n}\""
        ))
    })));
    let source = |i: usize| {
        format!(
            "%lina 0.1\nimport * from acme::M{}\noutput application/json indent=false\n---\n\
             {{ value: f({i}), name: name }}",
            i % 10
        )
    };
    let expected = |i: usize| format!(r#"{{"value":{},"name":"m{}"}}"#, i * (i % 10), i % 10);
    let scripts: Vec<Vec<Script>> = on_threads(THREADS, |thread| {
        (0..30)
            .map(|round| engine.compile(&source(thread * 30 + round)).unwrap())
            .collect()
    });
    let scripts: Vec<(usize, Script)> = scripts.into_iter().flatten().enumerate().collect();
    on_threads(THREADS, |thread| {
        for (i, script) in scripts.iter().skip(thread).step_by(THREADS) {
            let output = script.run(Inputs::new(), &RunOptions::default()).unwrap();
            assert_eq!(String::from_utf8(output.bytes).unwrap(), expected(*i));
        }
    });
}

/// The resolver of `acme::Fails` whose text has `blank` empty lines before
/// the function that fails, and imports `acme::Inner`, which `inner`
/// resolves.
fn failing_store(
    blank: usize,
    inner: impl Fn() + Send + Sync + 'static,
) -> Arc<dyn ModuleResolver> {
    Arc::new(CallbackResolver(move |path: &str| match path {
        "acme::Fails" => Some(format!(
            "%lina 0.1\nimport * from acme::Inner\n{}export var g = (x) ->\n  x + one",
            "\n".repeat(blank)
        )),
        "acme::Inner" => {
            inner();
            Some("%lina 0.1\nexport var one = \"a\"".to_owned())
        }
        _ => None,
    }))
}

const FAILS: &str = "%lina 0.1\nimport * from acme::Fails\n---\ng(1)";

/// Where a run of `script` fails: the module and its line.
fn failure_line(script: &Script) -> (String, usize) {
    let error = script
        .run(Inputs::new(), &RunOptions::default())
        .unwrap_err();
    (error.module, error.location.unwrap().line)
}

/// Two compilations with one engine that import the same module name, with
/// different texts, each keep their own text: an error in the module is
/// located in the text it was compiled from. Here the second compilation
/// runs while the first loads the module, from inside its resolver.
#[test]
fn compilations_keep_their_own_module_texts() {
    let _turn = together();
    let engine = Engine::new();
    let nested = engine.clone();
    let compiled_inside = Arc::new(Mutex::new(None));
    let slot = compiled_inside.clone();
    let outer = failing_store(0, move || {
        let script = nested.compile_with(FAILS, failing_store(5, || {})).unwrap();
        *slot.lock().unwrap() = Some(script);
    });
    let first = engine.compile_with(FAILS, outer).unwrap();
    let second = compiled_inside.lock().unwrap().take().unwrap();
    assert_eq!(failure_line(&first), ("acme::Fails".to_owned(), 4));
    assert_eq!(failure_line(&second), ("acme::Fails".to_owned(), 9));

    // And the same from threads that compile at once.
    on_threads(THREADS, |thread| {
        for round in 0..20 {
            let blank = (thread + round) % 4;
            let script = engine
                .compile_with(FAILS, failing_store(blank, || {}))
                .unwrap();
            assert_eq!(failure_line(&script).1, 4 + blank, "thread {thread}");
        }
    });
}

/// A script that runs for a long time in each phase of a run, the input
/// it needs, and what it gives when it finishes.
struct Phase {
    name: &'static str,
    script: Script,
    payload: Arc<Vec<u8>>,
    mime: &'static str,
    /// The payload comes from a reader and the run streams it.
    stream: bool,
    /// The output of a run that is not stopped.
    expected: Written,
    /// How long a run takes when it is not stopped.
    took: Duration,
}

impl Phase {
    fn run(&self, options: &RunOptions) -> Result<Written, Error> {
        let mut out = Digest::default();
        let inputs = if self.stream {
            Inputs::new().reader("payload", &self.payload[..], Some(self.mime))
        } else {
            Inputs::new().bytes("payload", &self.payload[..], Some(self.mime))
        };
        let info = self.script.run_to(inputs, &mut out, options)?;
        assert_eq!(info.streamed, self.stream, "{}", self.name);
        Ok(Written {
            len: out.len,
            hash: out.hasher.finish(),
        })
    }
}

/// What a run wrote: its length and a hash of its bytes. A long run can
/// write gigabytes, too many to keep for every thread.
#[derive(Debug, PartialEq, Eq)]
struct Written {
    len: u64,
    hash: u64,
}

/// A destination that hashes the bytes written to it instead of keeping
/// them.
#[derive(Default)]
struct Digest {
    len: u64,
    hasher: DefaultHasher,
}

impl Write for Digest {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.hasher.write(bytes);
        self.len += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A JSON array of `records` objects.
fn records(records: usize) -> Vec<u8> {
    let mut text = String::from("[");
    for i in 0..records {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            r#"{{"id":{i},"name":"record {i}","tags":["a","b","c"],"price":{}.5}}"#,
            i % 100
        ));
    }
    text.push(']');
    text.into_bytes()
}

/// The phases, each sized to run for about a second when it is not
/// stopped, or to read [`MAX_PAYLOAD`], worked out once for every test.
fn phases() -> &'static [Phase] {
    static PHASES: std::sync::OnceLock<Vec<Phase>> = std::sync::OnceLock::new();
    PHASES.get_or_init(|| sized_phases(Duration::from_secs(1)))
}

/// The size past which a phase's input stops growing. A release build
/// reads records into about five times their size in values, at hundreds
/// of megabytes a second: inputs sized by time alone would take gigabytes
/// on the threads that read them at once.
const MAX_PAYLOAD: usize = 64 << 20;

/// How long a stopped run of `phase` may go on: a small part of a whole
/// run, and at most [`prompt_bound`].
fn prompt(phase: &Phase) -> Duration {
    prompt_bound().min(phase.took / 3)
}

/// `source` run on `payload(size)` in `mime`, with the size doubled until
/// a run takes `at_least` or the payload reaches `max_payload` bytes.
fn sized_phase(
    name: &'static str,
    source: &str,
    payload: &dyn Fn(usize) -> Vec<u8>,
    mime: &'static str,
    stream: bool,
    at_least: Duration,
    max_payload: usize,
) -> Phase {
    let script = compile(source);
    let mut size = 1;
    let mut last: Option<Phase> = None;
    loop {
        let payload = Arc::new(payload(size));
        // A payload that stops growing ends the sizing.
        if let Some(last) = last.take_if(|last| last.payload == payload) {
            return last;
        }
        let mut phase = Phase {
            name,
            script: script.clone(),
            payload,
            mime,
            stream,
            expected: Written { len: 0, hash: 0 },
            took: Duration::ZERO,
        };
        let started = Instant::now();
        phase.expected = phase.run(&RunOptions::default()).unwrap();
        phase.took = started.elapsed();
        if phase.took >= at_least || phase.payload.len() >= max_payload || size >= 1 << 20 {
            // The first run of a size pays for memory the process had not
            // touched yet: the faster of two runs is the run's time.
            let again = Instant::now();
            assert_eq!(phase.run(&RunOptions::default()).unwrap(), phase.expected);
            phase.took = phase.took.min(again.elapsed());
            return phase;
        }
        last = Some(phase);
        size *= 2;
    }
}

fn sized_phases(at_least: Duration) -> Vec<Phase> {
    let phase = |name, source: &str, payload: &dyn Fn(usize) -> Vec<u8>, mime, stream| {
        sized_phase(name, source, payload, mime, stream, at_least, MAX_PAYLOAD)
    };
    vec![
        // Reading: parsing a large input is most of the run.
        phase(
            "reading",
            "%lina 0.1\noutput application/json\n---\nsizeOf(payload)",
            &|size| records(size * 64),
            "application/json",
            false,
        ),
        // Evaluating.
        phase(
            "evaluating",
            "%lina 0.1\noutput application/json\n---\n(1 to payload.n) reduce ((i, acc = 0) -> acc + (i % 7))",
            &|size| format!(r#"{{"n": {}}}"#, size * 20_000).into_bytes(),
            "application/json",
            false,
        ),
        // Writing: a small value with shared parts that is huge as text.
        phase(
            "writing",
            "%lina 0.1\noutput application/json\n---\n(1 to payload.levels) reduce ((i, acc = \"ab\") -> [acc, acc])",
            &|size| format!(r#"{{"levels": {}}}"#, size.ilog2() + 8).into_bytes(),
            "application/json",
            false,
        ),
        // Streaming: records read, mapped and written one at a time.
        phase(
            "streaming",
            "%lina 0.1\noutput application/json\n---\npayload map { id: $.id, label: upper($.name) ++ \"!\" }",
            &|size| records(size * 64),
            "application/json",
            true,
        ),
    ]
}

/// Cancellation from another thread at a random moment of each phase ends
/// the run promptly with `LR011`, and leaves the script usable; runs of
/// the same script on other threads, cancelled or not, are unaffected.
#[test]
fn cancellation_at_random_moments_ends_runs_promptly() {
    let _alone = alone();
    let mut random = SplitMix::seeded();
    for phase in phases() {
        let seeds: Vec<u64> = (0..4).map(|_| random.next()).collect();
        let latencies = on_threads(4, |thread| {
            let mut random = SplitMix(seeds[thread]);
            let mut worst = Duration::ZERO;
            for round in 0..6 {
                let cancel = Arc::new(AtomicBool::new(false));
                let options = RunOptions {
                    cancel: Some(cancel.clone()),
                    ..RunOptions::default()
                };
                // Every other run on thread 0 is not cancelled: it must
                // finish as if alone.
                if thread == 0 && round % 2 == 0 {
                    assert_eq!(
                        phase.run(&options).unwrap(),
                        phase.expected,
                        "{}",
                        phase.name
                    );
                    continue;
                }
                let delay =
                    Duration::from_micros(random.below(phase.took.as_micros() as u64 * 3 / 4) + 1);
                let (result, cancelled_at) = std::thread::scope(|scope| {
                    let canceller = scope.spawn(|| {
                        std::thread::sleep(delay);
                        cancel.store(true, Ordering::Relaxed);
                        Instant::now()
                    });
                    let result = phase.run(&options);
                    let ended = Instant::now();
                    let cancelled_at = canceller.join().unwrap();
                    (result, ended.saturating_duration_since(cancelled_at))
                });
                match result {
                    Ok(out) => assert_eq!(out, phase.expected, "{}", phase.name),
                    Err(error) => assert_cancelled(&error, "the run was cancelled"),
                }
                worst = worst.max(cancelled_at);
            }
            worst
        });
        let worst = latencies.into_iter().max().unwrap();
        assert!(
            worst < prompt(phase),
            "{}: a cancelled run went on for {worst:?} (a run takes {:?})",
            phase.name,
            phase.took
        );
        // The script still runs as before.
        assert_eq!(
            phase.run(&RunOptions::default()).unwrap(),
            phase.expected,
            "{}",
            phase.name
        );
    }
}

/// A run whose token was raised before it started does not start, and a
/// token lowered again lets the next run finish.
#[test]
fn a_raised_token_stops_every_run_that_shares_it() {
    let _turn = together();
    let script = compile(
        "%lina 0.1\noutput application/json\n---\n(1 to 100000000) reduce ((i, acc = 0) -> acc + i)",
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let options = RunOptions {
        cancel: Some(cancel.clone()),
        ..RunOptions::default()
    };
    let started = AtomicUsize::new(0);
    let results = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    started.fetch_add(1, Ordering::SeqCst);
                    script.run(Inputs::new(), &options)
                })
            })
            .collect();
        while started.load(Ordering::SeqCst) < THREADS {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(20));
        let raised = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        let results: Vec<_> = runs.into_iter().map(|run| run.join().unwrap()).collect();
        assert!(raised.elapsed() < prompt_bound(), "{:?}", raised.elapsed());
        results
    });
    for result in results {
        assert_cancelled(&result.unwrap_err(), "the run was cancelled");
    }
    let error = script.run(Inputs::new(), &options).unwrap_err();
    assert_cancelled(&error, "the run was cancelled");
    cancel.store(false, Ordering::Relaxed);
    let quick = compile(
        "%lina 0.1\noutput application/json\n---\n(1 to 10) reduce ((i, acc = 0) -> acc + i)",
    );
    assert_eq!(
        outcome(quick.run(Inputs::new(), &options)),
        Ok("55".to_owned())
    );
}

/// Deadlines hold under contention: many runs with a time limit, in every
/// phase, stop soon after it with `LR011`, while runs without one on the
/// same script finish.
#[test]
fn deadlines_hold_under_contention() {
    // The 16 workers supply the contention. Unrelated tests can otherwise
    // stall them long enough to measure the scheduler instead of the deadline.
    let _turn = alone();
    let timeout = Duration::from_millis(60);
    for phase in phases() {
        on_threads(THREADS, |thread| {
            if thread % 4 == 3 {
                assert_eq!(
                    phase.run(&RunOptions::default()).unwrap(),
                    phase.expected,
                    "{}",
                    phase.name
                );
                return;
            }
            let options = with_limits(Limits {
                timeout: Some(timeout),
                ..Limits::default()
            });
            let started = Instant::now();
            let error = phase.run(&options).unwrap_err();
            let took = started.elapsed();
            assert_cancelled(&error, "the run exceeded its time limit");
            assert!(
                took < timeout + prompt(phase),
                "{}: a run with a {timeout:?} limit took {took:?}",
                phase.name
            );
        });
    }
}

/// The step, collection, string and output limits stop concurrent runs
/// exactly where they stop a run alone.
#[test]
fn limits_hold_under_contention() {
    let _turn = together();
    let script = compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         { items: (1 to payload.n) map ((i) -> i), text: (1 to payload.n) reduce ((i, acc = \"\") -> acc ++ \"x\") }",
    );
    let cases: Vec<(Limits, &str)> = vec![
        (
            Limits {
                max_steps: 1000,
                ..Limits::default()
            },
            "evaluation steps",
        ),
        (
            Limits {
                max_collection_len: 500,
                ..Limits::default()
            },
            "items",
        ),
        (
            Limits {
                max_string_bytes: 300,
                ..Limits::default()
            },
            "300 bytes",
        ),
        (
            Limits {
                max_output_bytes: 1000,
                ..Limits::default()
            },
            "max_output_bytes",
        ),
    ];
    let payload = r#"{"n": 2000}"#;
    let alone: Vec<_> = cases
        .iter()
        .map(|(limits, _)| outcome(script.run(json_payload(payload), &with_limits(limits.clone()))))
        .collect();
    for ((_, words), result) in cases.iter().zip(&alone) {
        let (code, message) = result.clone().unwrap_err();
        assert_eq!(code, "LR010");
        assert!(message.contains(words), "{message}");
    }
    on_threads(THREADS, |thread| {
        for round in 0..20 {
            let i = (thread + round) % cases.len();
            let result =
                outcome(script.run(json_payload(payload), &with_limits(cases[i].0.clone())));
            assert_eq!(result, alone[i]);
        }
    });
}

/// A host callback that panics in one run unwinds out of that run only:
/// the script, its engine and the runs on other threads are unaffected.
#[test]
fn a_panic_in_one_run_leaves_the_others_unaffected() {
    let _turn = together();
    let script = compile(
        "%lina 0.1\noutput application/json indent=false\n---\n\
         (1 to 2000) map ((i) -> if (i == 1000) log(\"at\", i) else i)",
    );
    let expected: String = format!(
        "[{}]",
        (1..=2000)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let panicking = RunOptions {
        host: Arc::new(StandardHost {
            log: LogSink::Callback(Arc::new(|_, _, _| panic!("the host's log failed"))),
            ..StandardHost::default()
        }),
        ..RunOptions::default()
    };
    let quiet = RunOptions {
        host: Arc::new(StandardHost {
            log: LogSink::None,
            ..StandardHost::default()
        }),
        ..RunOptions::default()
    };
    let panics = AtomicUsize::new(0);
    on_threads(THREADS, |thread| {
        for _ in 0..10 {
            if thread % 2 == 0 {
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    script.run(Inputs::new(), &panicking)
                }));
                assert!(run.is_err(), "the log callback panics");
                panics.fetch_add(1, Ordering::Relaxed);
            } else {
                assert_eq!(
                    outcome(script.run(Inputs::new(), &quiet)),
                    Ok(expected.clone())
                );
            }
        }
    });
    assert_eq!(panics.load(Ordering::Relaxed), THREADS / 2 * 10);
    assert_eq!(outcome(script.run(Inputs::new(), &quiet)), Ok(expected));

    // A resolver that panics while one thread compiles leaves the engine
    // compiling on the others.
    let engine = Engine::new().with_resolver(Arc::new(CallbackResolver(|path: &str| match path {
        "acme::Panics" => panic!("the host's module store failed"),
        "acme::Fine" => Some("%lina 0.1\nexport var x = 42".to_owned()),
        _ => None,
    })));
    on_threads(THREADS, |thread| {
        for _ in 0..10 {
            if thread % 2 == 0 {
                let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.compile("%lina 0.1\nimport * from acme::Panics\n---\n1")
                }));
                assert!(compiled.is_err());
            } else {
                let script = engine
                    .compile("%lina 0.1\nimport * from acme::Fine\n---\nx")
                    .unwrap();
                assert_eq!(
                    outcome(script.run(Inputs::new(), &quiet)),
                    Ok("42".to_owned())
                );
            }
        }
    });
}

/// The streaming plan, worked out on first use, is worked out once for
/// threads that first stream a script at the same moment, and every run
/// streams.
#[test]
fn threads_that_first_stream_a_script_at_once_share_its_plan() {
    let _turn = together();
    for _ in 0..20 {
        let script = compile(
            "%lina 0.1\noutput application/json indent=false\n---\npayload map ($.n * vars.k)",
        );
        let outputs = on_threads(8, |thread| {
            let payload = format!(r#"[{{"n": 1}}, {{"n": {thread}}}]"#);
            let vars = format!(r#"{{"k": {}}}"#, thread + 1);
            let mut out = Vec::new();
            let info = script
                .run_to(
                    Inputs::new()
                        .reader("payload", payload.as_bytes(), Some("application/json"))
                        .bytes("vars", vars.as_bytes(), Some("application/json")),
                    &mut out,
                    &RunOptions::default(),
                )
                .unwrap();
            assert!(info.streamed);
            String::from_utf8(out).unwrap()
        });
        for (thread, out) in outputs.iter().enumerate() {
            assert_eq!(*out, format!("[{},{}]", thread + 1, thread * (thread + 1)));
        }
    }
}

/// `random`, `uuid` and `now` follow each run's own seed and clock.
#[test]
fn seeds_and_clocks_are_per_run() {
    let _turn = together();
    let script = compile(
        "%lina 0.1\noutput application/json indent=false\n---\n{ r: random(), id: uuid(), now: now() }",
    );
    let options = |seed: u64| RunOptions {
        random_seed: Some(seed),
        now: Some(
            jiff::Timestamp::from_second(1_700_000_000 + seed as i64)
                .unwrap()
                .to_zoned(jiff::tz::TimeZone::UTC),
        ),
        ..RunOptions::default()
    };
    let expected: HashMap<u64, _> = (0..8)
        .map(|seed| (seed, outcome(script.run(Inputs::new(), &options(seed)))))
        .collect();
    on_threads(THREADS, |thread| {
        for round in 0..50 {
            let seed = ((thread + round) % 8) as u64;
            assert_eq!(
                outcome(script.run(Inputs::new(), &options(seed))),
                expected[&seed]
            );
        }
    });
}

/// A script that `lina::Runtime.eval` starts ends at the deadline of the
/// run that started it, not a full time limit later.
#[test]
fn a_nested_script_ends_with_the_run_that_started_it() {
    let _turn = together();
    let spin = |n: u64| format!("(1 to {n}) reduce ((i, acc = 0) -> acc + (i % 7))");
    // A spin that takes about a second alone.
    let mut n = 100_000;
    let took = loop {
        let script = compile(&format!(
            "%lina 0.1\noutput application/json\n---\n{}",
            spin(n)
        ));
        let started = Instant::now();
        script.run(Inputs::new(), &RunOptions::default()).unwrap();
        let took = started.elapsed();
        if took >= Duration::from_secs(1) {
            break took;
        }
        n *= 2;
    };
    let script = compile(&format!(
        "%lina 0.1\noutput application/json\nimport Runtime from \"lina::Runtime\"\n---\n\
         {{ first: {}, then: Runtime.eval(\"main.lina\", {{ \"main.lina\": \"{}\" }}) }}",
        spin(n),
        spin(1_000_000_000)
    ));
    let timeout = took * 3 / 2;
    let started = Instant::now();
    let options = RunOptions {
        limits: Limits {
            timeout: Some(timeout),
            ..Limits::default()
        },
        host: Arc::new(StandardHost {
            log: LogSink::None,
            ..StandardHost::default()
        }),
        ..RunOptions::default()
    };
    let error = script.run(Inputs::new(), &options).unwrap_err();
    let elapsed = started.elapsed();
    assert_cancelled(&error, "the run exceeded its time limit");
    assert!(
        elapsed < timeout + took / 2,
        "a run with a {timeout:?} limit took {elapsed:?}"
    );
}

/// The time spent reading the inputs counts towards the run's time limit,
/// and a run whose token is raised while it reads stops reading.
#[test]
fn reading_counts_towards_the_time_limit() {
    let _heavy = heavy();
    let phase = &phases()[0];
    assert_eq!(phase.name, "reading");
    let script = compile(
        "%lina 0.1\noutput application/json\n---\n\
         { n: sizeOf(payload), spin: (1 to 1000000000) reduce ((i, acc = 0) -> acc + i) }",
    );
    let timeout = phase.took / 2;
    let started = Instant::now();
    let error = script
        .run(
            Inputs::new().bytes("payload", &phase.payload[..], Some(phase.mime)),
            &with_limits(Limits {
                timeout: Some(timeout),
                ..Limits::default()
            }),
        )
        .unwrap_err();
    assert_cancelled(&error, "the run exceeded its time limit");
    assert!(
        started.elapsed() < timeout + prompt(phase),
        "a run with a {timeout:?} limit took {:?}",
        started.elapsed()
    );
}

/// How long after its deadline or cancellation a run alone may go on
/// before the host has its `LR011`: the 50 ms the spec gives for release
/// builds ([4.10](docs/spec/dynamic.md)), and 250 ms in debug builds,
/// whose code runs many times slower. `LINA_TEST_SLACK` multiplies it.
fn late_bound() -> Duration {
    let slack: u32 = std::env::var("LINA_TEST_SLACK")
        .ok()
        .and_then(|slack| slack.parse().ok())
        .unwrap_or(1);
    let bound = if cfg!(debug_assertions) { 250 } else { 50 };
    Duration::from_millis(bound) * slack
}

/// The time to copy a string of [`MAX_LATE_PAYLOAD`] bytes into memory the
/// process has not used yet, on this machine: the fastest of three. A
/// phase that makes a long string, from its input or by a builtin, copies
/// it once more when the string becomes a value, in one pass a stop waits
/// for (the spec gives its cost), so the bound of such a phase is that
/// much longer.
fn string_copy() -> Duration {
    static COPY: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();
    *COPY.get_or_init(|| {
        let text = "x".repeat(MAX_LATE_PAYLOAD);
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let copy: Arc<str> = Arc::from(text.as_str());
                let took = started.elapsed();
                drop(copy);
                took
            })
            .min()
            .unwrap_or_default()
    })
}

/// How long a phase may go on past its stop besides [`late_bound`]: a
/// phase whose input is a long text also waits for one copy of a string,
/// and a YAML plain or block scalar for the parser's last pass.
fn allowance(phase: &Phase) -> Duration {
    let copy = if phase.payload.len() > 1 << 20 {
        string_copy()
    } else {
        Duration::ZERO
    };
    copy.max(parser_tail(phase))
}

/// How long the YAML parser may go on past a stop: it checks a plain or
/// block scalar it has read whole for characters YAML does not allow, in
/// one pass a stop waits for (the spec gives its cost). In a release build
/// the pass takes up to half of the run that reads the scalar. In a debug
/// build it takes about as long as the rest of the run: the parser is
/// generic over its input, so the pass is compiled, unoptimised, as part
/// of Lina.
fn parser_tail(phase: &Phase) -> Duration {
    match phase.name {
        "a YAML plain scalar" | "a YAML block scalar" if cfg!(debug_assertions) => phase.took,
        "a YAML plain scalar" | "a YAML block scalar" => phase.took / 2,
        _ => Duration::ZERO,
    }
}

/// The size past which the input of a [`late_phases`] case stops
/// growing: the 64 MiB the bound covers.
const MAX_LATE_PAYLOAD: usize = 64 << 20;

/// The most items an array a [`late_phases`] case builds has: the 2
/// million the bound covers, as the array's items are copied once more
/// when it is complete.
const MAX_ITEMS: usize = 2_000_000;

/// Text of `len` bytes: words with spaces, punctuation and letters
/// outside ASCII, a Greek capital sigma among them.
fn words(len: usize) -> String {
    const WORDS: &str = "Lorem ipsum dolor sit amet, ÉLAN 42; ΟΔΟΣ straße ";
    let mut text = WORDS.repeat(len / WORDS.len() + 1);
    let mut end = len.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// The paths where a run used to go on long past its deadline: one long
/// scalar in every reader, one builtin call on a large argument, and the
/// freeing of millions of values. Each is sized to run for half a second
/// when it is not stopped, or to read [`MAX_LATE_PAYLOAD`].
fn late_phases() -> Vec<Phase> {
    let at_least = Duration::from_millis(500);
    let phase = |name, source: &str, payload: &dyn Fn(usize) -> Vec<u8>, mime, stream| {
        sized_phase(
            name,
            &format!("%lina 0.1\noutput application/json\n---\n{source}"),
            payload,
            mime,
            stream,
            at_least,
            MAX_LATE_PAYLOAD,
        )
    };
    let text = |size: usize| words(size * 256);
    let json_text = |size: usize| format!(r#"{{"text": "{}"}}"#, text(size)).into_bytes();
    // Text of at most `max` bytes, for the builtins that make an item of
    // every few bytes: the arrays they build stay within MAX_ITEMS.
    let json_text_up_to = |max: usize| move |size: usize| json_text(size.min(max / 256));
    // `n` up to `max`, for the builtins that build arrays of `n` items.
    let count_up_to =
        |max: usize| move |size: usize| format!(r#"{{"n": {}}}"#, (size * 4).min(max)).into_bytes();
    let count = count_up_to(MAX_ITEMS);
    vec![
        // Readers: one long scalar.
        phase(
            "a JSON string",
            "sizeOf(payload.text)",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "an NDJSON string",
            "sizeOf(payload[0].text)",
            &|size| [json_text(size), b"\n".to_vec()].concat(),
            "application/x-ndjson",
            false,
        ),
        phase(
            "a streamed NDJSON string",
            "payload map sizeOf($.text)",
            &|size| [json_text(size), b"\n".to_vec()].concat(),
            "application/x-ndjson",
            true,
        ),
        phase(
            "a YAML plain scalar",
            "sizeOf(payload.text)",
            &|size| format!("text: {}\n", text(size)).into_bytes(),
            "application/yaml",
            false,
        ),
        phase(
            "a YAML quoted scalar",
            "sizeOf(payload.text)",
            &|size| format!("text: \"{}\"\n", text(size)).into_bytes(),
            "application/yaml",
            false,
        ),
        phase(
            "a YAML block scalar",
            "sizeOf(payload.text)",
            &|size| format!("text: |\n  {}\n", text(size)).into_bytes(),
            "application/yaml",
            false,
        ),
        phase(
            "an XML text",
            "sizeOf(payload.a)",
            &|size| format!("<a>{}</a>", text(size)).into_bytes(),
            "application/xml",
            false,
        ),
        phase(
            "a CSV field",
            "sizeOf(payload[0].text)",
            &|size| format!("text\n\"{}\"\n", text(size)).into_bytes(),
            "application/csv",
            false,
        ),
        phase(
            "a Lina string",
            "sizeOf(payload.text)",
            &|size| format!("{{text: \"{}\"}}", text(size)).into_bytes(),
            "application/lina",
            false,
        ),
        phase(
            "a multipart part",
            "sizeOf(payload.parts.p.content)",
            &|size| {
                format!(
                    "--b\r\nContent-Disposition: form-data; name=\"p\"\r\nContent-Type: text/plain\r\n\r\n{}\r\n--b--\r\n",
                    text(size)
                )
                .into_bytes()
            },
            "multipart/form-data; boundary=b",
            false,
        ),
        // Builtins: one call on a large argument.
        phase(
            "upper",
            "sizeOf(upper(payload.text))",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "lower",
            "sizeOf(lower(payload.text))",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "capitalize",
            "sizeOf(lina::core::Strings::capitalize(payload.text))",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "replace with a regex",
            "sizeOf(payload.text replace /o/ with \"0\")",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "replace with a regex that does not match",
            "sizeOf(payload.text replace /q+z/ with \"\")",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "replace with text",
            "sizeOf(payload.text replace \"o\" with \"0\")",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "scan",
            "sizeOf(payload.text scan /\\w+/)",
            &json_text_up_to(12 << 20),
            "application/json",
            false,
        ),
        phase(
            "find",
            "sizeOf(payload.text find \"o\")",
            &json_text_up_to(24 << 20),
            "application/json",
            false,
        ),
        phase(
            "words",
            "sizeOf(lina::core::Strings::words(payload.text))",
            &json_text_up_to(12 << 20),
            "application/json",
            false,
        ),
        phase(
            "reverse",
            "sizeOf(lina::core::Strings::reverse(payload.text))",
            &json_text,
            "application/json",
            false,
        ),
        phase(
            "toBase64",
            "sizeOf(lina::core::Binaries::toBase64(payload.text as Binary))",
            // Text whose Base64 stays within 64 MiB.
            &json_text_up_to(48 << 20),
            "application/json",
            false,
        ),
        phase(
            "splitBy",
            "sizeOf(payload.text splitBy \" \")",
            &json_text_up_to(12 << 20),
            "application/json",
            false,
        ),
        phase(
            "orderBy",
            "sizeOf(((1 to payload.n) map ((i) -> (i * 7919) mod 1000003)) orderBy $)",
            &count,
            "application/json",
            false,
        ),
        phase(
            "joinBy",
            "sizeOf(((1 to payload.n) map ((i) -> \"ab\")) joinBy \",\")",
            &count,
            "application/json",
            false,
        ),
        phase(
            "flatten",
            "sizeOf(flatten((1 to payload.n) map [$, $]))",
            &count_up_to(MAX_ITEMS / 2),
            "application/json",
            false,
        ),
        phase(
            "groupBy",
            "sizeOf(((1 to payload.n) map ((i) -> \"k$(i mod 1000)\")) groupBy $)",
            &count,
            "application/json",
            false,
        ),
        phase(
            "distinctBy",
            "sizeOf(((1 to payload.n) map ((i) -> i mod 1000)) distinctBy $)",
            &count,
            "application/json",
            false,
        ),
        phase(
            "++",
            "do { var a = (1 to payload.n) map $ --- sizeOf(a ++ a ++ a ++ a) }",
            &count_up_to(MAX_ITEMS / 4),
            "application/json",
            false,
        ),
        // Freeing: millions of values read and built, stopped while they
        // are held.
        phase(
            "freeing",
            "sizeOf(payload map { id: $.id, tags: $.tags })",
            &|size| records(size * 16),
            "application/json",
            false,
        ),
    ]
}

/// A run stopped by its deadline or its cancellation alone on the
/// machine, in any of [`late_phases`], gives its `LR011` within
/// [`late_bound`]: the reader, the builtin or the freeing it is in at the
/// time stops too. A phase past the bound is measured once more and fails
/// only when it is past it again, as a machine shared with other work can
/// hold up a thread for a while at any time.
#[test]
fn stopped_runs_end_within_the_bound_on_every_path() {
    let _alone = alone();
    let mut random = SplitMix::seeded();
    let mut failures = Vec::new();
    eprintln!(
        "a copy of {} MiB takes {:?}",
        MAX_LATE_PAYLOAD >> 20,
        string_copy()
    );
    for phase in late_phases() {
        let bound = late_bound() + allowance(&phase);
        let first = latest_stop(&phase, &mut random);
        let worst = if first < bound {
            first
        } else {
            first.min(latest_stop(&phase, &mut random))
        };
        eprintln!(
            "{}: {} bytes, a run takes {:?}, a stopped run went on for at most {worst:?}",
            phase.name,
            phase.payload.len(),
            phase.took
        );
        if worst >= bound {
            failures.push(format!(
                "{}: {first:?}, then {worst:?}, past {bound:?}",
                phase.name
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "stopped runs went on past {:?} and their allowance (a copy of {} MiB takes {:?}): {failures:?}",
        late_bound(),
        MAX_LATE_PAYLOAD >> 20,
        string_copy()
    );
}

/// The longest a run of `phase` went on past its stop, over four runs
/// stopped by their deadline and four cancelled, at random moments.
fn latest_stop(phase: &Phase, random: &mut SplitMix) -> Duration {
    let mut worst = Duration::ZERO;
    for round in 0..8 {
        let at = Duration::from_micros(
            phase.took.as_micros() as u64 / 8 + random.below(phase.took.as_micros() as u64 * 3 / 4),
        );
        let (result, late) = if round % 2 == 0 {
            let options = with_limits(Limits {
                timeout: Some(at),
                ..Limits::default()
            });
            let started = Instant::now();
            let result = phase.run(&options);
            (result, started.elapsed().saturating_sub(at))
        } else {
            let cancel = Arc::new(AtomicBool::new(false));
            let options = RunOptions {
                cancel: Some(cancel.clone()),
                ..RunOptions::default()
            };
            std::thread::scope(|scope| {
                let canceller = scope.spawn(|| {
                    std::thread::sleep(at);
                    cancel.store(true, Ordering::Relaxed);
                    Instant::now()
                });
                let result = phase.run(&options);
                let ended = Instant::now();
                let cancelled_at = canceller.join().unwrap();
                (result, ended.saturating_duration_since(cancelled_at))
            })
        };
        match result {
            Ok(out) => assert_eq!(out, phase.expected, "{}", phase.name),
            Err(error) => assert_eq!(error.code, "LR011", "{}: {error:?}", phase.name),
        }
        worst = worst.max(late);
    }
    worst
}
