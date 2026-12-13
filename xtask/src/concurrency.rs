//! `xtask concurrency`: runs the Lina corpus (`tests/corpus`) in this
//! process, through the `lina` facade, from a pool of threads at once.
//!
//! Every case is compiled once, its script shared by every run of it, and
//! run `--runs` times (at least 8, the default). The runs are dealt out in
//! small groups of cases, shuffled within each group, so the runs of one
//! case overlap on different threads while each thread mixes runs of
//! different cases. Cases without modules share one engine. Every run is
//! judged as `xtask corpus` judges the CLI's: it must give exactly its
//! `expected.out` or `expected.err`.
//!
//! A case runs as `lina run -f script.lina` runs it in its directory: its
//! inputs as bytes with the media type of their extension, `params` as an
//! input, `modules/` as the module root and the classpath, the limits its
//! flags set, logging that writes every logged value, and, for `--stream`
//! or a script that asks for streaming, `payload` from a stream. A matrix
//! case runs with no inputs from an empty directory.
//!
//! The command runs in a release build: from a debug build of xtask it
//! starts `cargo run --release` with the same arguments.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::corpus::{self, Case, Expected, Run, Script};

/// The fewest runs of each case.
const MIN_RUNS: usize = 8;
/// Cases whose runs are shuffled together: with the runs of each case, a
/// group fills the pool a few times over.
const GROUP_CASES: usize = 4;
/// A run that takes longer than this has hung: the command fails.
const HUNG: Duration = Duration::from_secs(120);

struct Options {
    areas: Vec<String>,
    filters: Vec<String>,
    runs: usize,
    threads: usize,
    seed: u64,
}

pub fn concurrency(args: impl Iterator<Item = String>) -> Result<()> {
    let args: Vec<String> = args.collect();
    if cfg!(debug_assertions) {
        // Hundreds of thousands of runs: the interpreter must be optimised.
        let mut command = vec!["run", "--release", "--locked", "-q", "-p", "xtask", "--"];
        command.push("concurrency");
        command.extend(args.iter().map(String::as_str));
        return crate::run(crate::repo_root(), "cargo", &command);
    }
    let mut options = Options {
        areas: Vec::new(),
        filters: Vec::new(),
        runs: MIN_RUNS,
        threads: std::thread::available_parallelism().map_or(4, |n| n.get() * 2),
        seed: 1,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().with_context(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--area" => options.areas.push(value("--area")?),
            "--case" => options.filters.push(value("--case")?),
            "--runs" => options.runs = value("--runs")?.parse::<usize>()?.max(MIN_RUNS),
            "--threads" => options.threads = value("--threads")?.parse::<usize>()?.max(2),
            "--seed" => options.seed = value("--seed")?.parse()?,
            other => bail!("unknown option `{other}`"),
        }
    }
    let root = crate::repo_root();
    let mut cases = corpus::discover(&root.join(corpus::CORPUS))?;
    cases.retain(|case| {
        (options.areas.is_empty() || options.areas.contains(&case.area))
            && (options.filters.is_empty()
                || options
                    .filters
                    .iter()
                    .any(|text| case.id.contains(text.as_str())))
    });
    if cases.is_empty() {
        bail!("no corpus cases selected");
    }
    let scratch = std::env::temp_dir().join(format!("lina-concurrency-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let result = run(&cases, &options, &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn run(cases: &[Case], options: &Options, scratch: &Path) -> Result<()> {
    let started = Instant::now();
    let shared = lina::Engine::new();
    let prepared = parallel(cases.len(), options.threads, |index| {
        prepare(index, &cases[index], &shared, scratch)
    })
    .into_iter()
    .collect::<Result<Vec<Prepared>>>()?;
    eprintln!(
        "xtask> compiled {} corpus cases in {:.1}s; running each {} times on {} threads",
        prepared.len(),
        started.elapsed().as_secs_f64(),
        options.runs,
        options.threads
    );
    let work = schedule(prepared.len(), options.runs, options.seed);
    let failures = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let done = AtomicBool::new(false);
    // What each thread runs, and since when (milliseconds after `started`,
    // plus one; zero when idle), for the watchdog.
    let running: Vec<(AtomicUsize, AtomicU64)> = (0..options.threads)
        .map(|_| (AtomicUsize::new(0), AtomicU64::new(0)))
        .collect();
    let since = |instant: Instant| instant.duration_since(started).as_millis() as u64 + 1;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..options.threads)
            .map(|thread| {
                let (work, prepared, failures, next, running) =
                    (&work, &prepared, &failures, &next, &running);
                std::thread::Builder::new()
                    .name(format!("concurrency-{thread}"))
                    .spawn_scoped(scope, move || {
                        loop {
                            let Some(&case) = work.get(next.fetch_add(1, Ordering::Relaxed)) else {
                                return;
                            };
                            let case = &prepared[case];
                            running[thread].0.store(case.index, Ordering::Relaxed);
                            running[thread]
                                .1
                                .store(since(Instant::now()), Ordering::Relaxed);
                            let outcome = corpus::judge(&case.expected, &case.run(), true);
                            running[thread].1.store(0, Ordering::Relaxed);
                            if !outcome.pass {
                                let mut failures =
                                    failures.lock().unwrap_or_else(|poison| poison.into_inner());
                                failures.push((case.index, outcome.detail, outcome.diff));
                            }
                        }
                    })
                    .expect("cannot start a thread")
            })
            .collect();
        // The watchdog: progress, and a run that hangs fails the command
        // (a thread cannot be stopped).
        let watchdog = scope.spawn(|| {
            let mut reported = Instant::now();
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                let now = since(Instant::now());
                for (case, from) in &running {
                    let from = from.load(Ordering::Relaxed);
                    if from != 0 && now.saturating_sub(from) > HUNG.as_millis() as u64 {
                        let id = &cases[case.load(Ordering::Relaxed)].id;
                        eprintln!("xtask> a run of {id} gave no result in {}s", HUNG.as_secs());
                        std::process::exit(1);
                    }
                }
                if reported.elapsed() > Duration::from_secs(15) {
                    reported = Instant::now();
                    let finished = next.load(Ordering::Relaxed).min(work.len());
                    eprintln!("xtask> {finished} of {} runs started", work.len());
                }
            }
        });
        for worker in workers {
            if worker.join().is_err() {
                // A panic in a run: the facade must never panic.
                failures
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .push((usize::MAX, "a run panicked".to_owned(), Vec::new()));
            }
        }
        done.store(true, Ordering::Relaxed);
        let _ = watchdog.join();
    });
    let mut failures = failures
        .into_inner()
        .unwrap_or_else(|poison| poison.into_inner());
    failures.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let total_failed = failures.len();
    failures.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    for (index, detail, diff) in &failures {
        let id = cases.get(*index).map_or("?", |case| case.id.as_str());
        println!("  {id}: {detail}");
        for line in diff {
            println!("      {line}");
        }
    }
    if total_failed > 0 {
        bail!(
            "{total_failed} of {} concurrent runs failed ({} distinct failures)",
            work.len(),
            failures.len()
        );
    }
    eprintln!(
        "xtask> concurrency: {} runs of {} cases pass in {:.1}s",
        work.len(),
        cases.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// A case compiled and ready to run any number of times.
pub(crate) struct Prepared {
    pub(crate) index: usize,
    pub(crate) expected: Expected,
    /// The source and the path it is compiled as.
    pub(crate) source: String,
    pub(crate) path: PathBuf,
    /// The compiled script, or what compiling it gave when it failed.
    pub(crate) script: Result<lina::Script, String>,
    /// Name, bytes and media type of each input.
    pub(crate) inputs: Vec<(String, Vec<u8>, Option<&'static str>)>,
    pub(crate) params: lina::Value,
    pub(crate) limits: lina::Limits,
    /// `payload` comes from a stream.
    pub(crate) stream: bool,
    /// The module root, also the classpath.
    pub(crate) roots: Vec<PathBuf>,
}

pub(crate) fn prepare(
    index: usize,
    case: &Case,
    shared: &lina::Engine,
    scratch: &Path,
) -> Result<Prepared> {
    let (dir, source, inputs, params, flags, roots) = match &case.script {
        Script::Dir {
            dir,
            inputs,
            params,
            flags,
            modules,
        } => {
            let source = std::fs::read_to_string(dir.join(corpus::SCRIPT))
                .with_context(|| format!("reading {}", dir.display()))?;
            let inputs = inputs
                .iter()
                .map(|(name, file)| {
                    let bytes = std::fs::read(dir.join(file))
                        .with_context(|| format!("{}: reading {file}", case.id))?;
                    let mime = Path::new(file)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .and_then(lina::mime_for_extension);
                    Ok((name.clone(), bytes, mime))
                })
                .collect::<Result<Vec<_>>>()?;
            let roots = if *modules {
                vec![dir.join(corpus::MODULES)]
            } else {
                Vec::new()
            };
            (
                dir.as_path(),
                source,
                inputs,
                params.clone(),
                flags.clone(),
                roots,
            )
        }
        Script::Text(source) => (
            scratch,
            source.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
    };
    let engine = if roots.is_empty() {
        shared.clone()
    } else {
        lina::Engine::with_module_roots(roots.clone())
    };
    let path = dir.join(corpus::SCRIPT);
    let script = engine
        .compile_file_source(&path, &source)
        .map_err(|error| lina::render(&error, Some(&source)));
    let params = lina::Value::Object(lina::Object::from_entries(
        params
            .into_iter()
            .map(|(name, value)| (lina::Key::new(name), lina::Value::string(value)))
            .collect(),
    ));
    let stream = flags.iter().any(|flag| flag == "--stream")
        || script
            .as_ref()
            .is_ok_and(|script| script.requests_streaming());
    Ok(Prepared {
        index,
        expected: case.expected.clone(),
        source,
        path,
        script,
        inputs,
        params,
        limits: limits(&flags).with_context(|| format!("{}: flags", case.id))?,
        stream,
        roots,
    })
}

impl Prepared {
    /// One run, as the CLI's exit code, standard output and standard error.
    pub(crate) fn run(&self) -> Run {
        self.run_with(|_| {})
    }

    /// One run as [`Prepared::run`], with options that `adjust` changes.
    pub(crate) fn run_with(&self, adjust: impl FnOnce(&mut lina::RunOptions)) -> Run {
        let script = match &self.script {
            Ok(script) => script,
            Err(rendered) => return failed(rendered.clone()),
        };
        let mut inputs = lina::Inputs::new();
        for (name, bytes, mime) in &self.inputs {
            inputs = if self.stream && name == "payload" {
                inputs.reader(name.as_str(), Cursor::new(bytes.as_slice()), *mime)
            } else {
                inputs.bytes(name.as_str(), bytes.as_slice(), *mime)
            };
        }
        let inputs = inputs.value("params", self.params.clone());
        // What a script logs is written, within the run's limits, and
        // dropped.
        let host = lina::StandardHost {
            log: lina::LogSink::Callback(Arc::new(|_, _, _| {})),
            classpath: self.roots.clone(),
            ..lina::StandardHost::default()
        };
        let mut options = lina::RunOptions {
            host: Arc::new(host),
            limits: self.limits.clone(),
            ..lina::RunOptions::default()
        };
        adjust(&mut options);
        let mut out = Vec::new();
        match script.run_to(inputs, &mut out, &options) {
            Ok(_) => Run {
                status: Some(0),
                stdout: out,
                stderr: Vec::new(),
            },
            Err(error) => failed(lina::render(&error, Some(script.source()))),
        }
    }
}

pub(crate) fn failed(rendered: String) -> Run {
    Run {
        status: Some(1),
        stdout: Vec::new(),
        stderr: rendered.into_bytes(),
    }
}

/// The limits a case's flags set, as `lina run` sets them.
fn limits(flags: &[String]) -> Result<lina::Limits> {
    let mut limits = lina::Limits::default();
    for (name, value) in crate::hosts::limits(flags)? {
        let value = value.as_u64().context("a limit is a whole number")?;
        let size = usize::try_from(value).unwrap_or(usize::MAX);
        match name.as_str() {
            "maxCallDepth" => limits.max_call_depth = size,
            "maxSteps" => limits.max_steps = value,
            "maxStringBytes" => limits.max_string_bytes = size,
            "maxCollectionLen" => limits.max_collection_len = size,
            "maxOutputBytes" => limits.max_output_bytes = value,
            "maxJsonDepth" => limits.max_json_depth = size,
            "maxMemoryBytes" => limits.max_memory_bytes = value,
            "timeoutMs" => limits.timeout = Some(Duration::from_millis(value)),
            other => bail!("unknown limit `{other}`"),
        }
    }
    Ok(limits)
}

/// The order of the runs: `runs` of each case, in groups of
/// [`GROUP_CASES`] cases, each group shuffled.
fn schedule(cases: usize, runs: usize, seed: u64) -> Vec<usize> {
    let mut random = SplitMix(seed);
    let mut order: Vec<usize> = (0..cases).collect();
    random.shuffle(&mut order);
    let mut work = Vec::with_capacity(cases * runs);
    for group in order.chunks(GROUP_CASES) {
        let start = work.len();
        for &case in group {
            work.extend(std::iter::repeat_n(case, runs));
        }
        random.shuffle(&mut work[start..]);
    }
    work
}

/// `f(index)` for every index below `len`, on `threads` threads.
pub(crate) fn parallel<T: Send>(
    len: usize,
    threads: usize,
    f: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<T>>> = (0..len).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= len {
                        return;
                    }
                    let value = f(index);
                    *slots[index]
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner()) = Some(value);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(|poison| poison.into_inner())
                .expect("every index ran")
        })
        .collect()
}

/// A small seeded generator, so a failing order can be run again.
pub(crate) struct SplitMix(pub(crate) u64);

impl SplitMix {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}
