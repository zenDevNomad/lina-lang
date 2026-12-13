//! The native half of Lina's Node.js binding.
//!
//! `index.js` is the public API. It hands this module inputs as buffers,
//! native values in Lina's value encoding (`lina::native`), and turns the
//! errors thrown here into `LinaError`s (see [`error`]).

// Errors carry a rendered source excerpt; boxing them would only add
// dereferences.
#![allow(clippy::result_large_err)]

mod error;
use lina::native as value;

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Task};
use napi_derive::napi;

use error::Failure;

/// Counts each thread's allocations, so that runs can be given a memory
/// limit (`maxMemoryBytes`).
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;

/// How an engine compiles scripts.
#[napi(object)]
pub struct EngineOptions {
    /// Directories modules are imported from (`import a::B` reads `a/B.lina`).
    pub module_roots: Option<Vec<String>>,
    /// Type errors in untyped code are errors, not warnings.
    pub strict_types: Option<bool>,
}

/// How one script is compiled.
#[derive(Default)]
#[napi(object)]
pub struct CompileOptions {
    pub max_memory_bytes: Option<f64>,
    pub timeout_ms: Option<f64>,
    /// The script's name in errors, such as `orders.lina`.
    pub name: Option<String>,
}

/// An input of a run: bytes in a data format, or a native value in Lina's
/// value encoding when `value` is set.
#[napi(object)]
pub struct NativeInput {
    pub name: String,
    pub data: Buffer,
    pub mime: Option<String>,
    pub value: Option<bool>,
}

/// Limits, clock and host settings of a run. Limits of 0 mean the default.
#[napi(object)]
pub struct RunOptions {
    pub untrusted: Option<bool>,
    pub max_call_depth: Option<f64>,
    pub max_steps: Option<f64>,
    pub max_string_bytes: Option<f64>,
    pub max_collection_len: Option<f64>,
    pub max_output_bytes: Option<f64>,
    pub max_json_depth: Option<f64>,
    pub max_memory_bytes: Option<f64>,
    pub timeout_ms: Option<f64>,
    /// An IANA name, an offset such as `+02:00`, `UTC` or `system`.
    pub time_zone: Option<String>,
    /// `now()` fixed to these epoch milliseconds.
    pub now_ms: Option<f64>,
    /// A `u64` in decimal: the seed of `random`, `randomInt` and `uuid`.
    pub random_seed: Option<String>,
    /// The answers of `p(name)`.
    pub properties: Option<HashMap<String, String>>,
    /// Where `log` output goes: `none` (the default), `stderr` or `collect`
    /// (into the result's `logs`).
    pub log: Option<String>,
}

/// A value the script logged.
#[napi(object)]
#[derive(Clone)]
pub struct LogEntry {
    /// `debug`, `info`, `warn` or `error`.
    pub level: String,
    pub prefix: String,
    /// The value in Lina's literal format.
    pub text: String,
}

/// The result of a run: output bytes, or a native value in Lina's value
/// encoding when `native` is set.
#[napi(object)]
pub struct RunResult {
    pub bytes: Buffer,
    pub mime: String,
    pub native: bool,
    pub logs: Vec<LogEntry>,
}

/// An input a script declares or uses.
#[napi(object)]
pub struct InputInfo {
    pub name: String,
    /// The media type the `input` directive declares.
    pub mime: Option<String>,
}

/// A flag that stops runs that were given it, from any thread.
#[napi(js_name = "NativeCancellation")]
pub struct Cancellation {
    flag: Arc<AtomicBool>,
}

#[napi]
impl Cancellation {
    #[napi(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Cancellation {
        Cancellation {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    #[napi]
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    #[napi]
    pub fn reset(&self) {
        self.flag.store(false, Ordering::Relaxed);
    }

    #[napi(getter)]
    pub fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
}

/// Compiles scripts with a set of module roots and compile options.
#[napi(js_name = "NativeEngine")]
pub struct Engine {
    inner: lina::Engine,
}

#[napi]
impl Engine {
    #[napi(constructor)]
    pub fn new(options: Option<EngineOptions>) -> Engine {
        let options = options.unwrap_or(EngineOptions {
            module_roots: None,
            strict_types: None,
        });
        let engine = match options.module_roots {
            Some(roots) if !roots.is_empty() => {
                lina::Engine::with_module_roots(roots.into_iter().map(PathBuf::from).collect())
            }
            _ => lina::Engine::new(),
        };
        Engine {
            inner: engine.with_strict_types(options.strict_types.unwrap_or(false)),
        }
    }

    #[napi]
    pub fn compile(&self, source: String, options: Option<CompileOptions>) -> napi::Result<Script> {
        let options = options.unwrap_or_default();
        let limits = budget(options.max_memory_bytes, options.timeout_ms)?;
        let engine = self.inner.clone().within_limits(&limits);
        let compiled = guard(|| match options.name.as_deref() {
            Some(name) => engine.compile_named(&source, name),
            None => engine.compile(&source),
        })?;
        compiled
            .map(|inner| Script { inner })
            .map_err(|error| Failure::from_lina(&error, Some(&source)).into())
    }

    /// Loads a script from the bytes of `Script.toBytes`.
    #[napi]
    pub fn load(&self, bytes: Buffer) -> napi::Result<Script> {
        guard(|| self.inner.load(&bytes))?
            .map(|inner| Script { inner })
            .map_err(|error| Failure::from_lina(&error, None).into())
    }
}

/// A compiled script. Immutable; runs may overlap on the thread pool.
#[napi(js_name = "NativeScript")]
pub struct Script {
    inner: lina::Script,
}

#[napi]
impl Script {
    /// The media type the script writes, such as `application/json`.
    #[napi(getter)]
    pub fn output_media_type(&self) -> String {
        self.inner
            .output()
            .map_or_else(|| lina::DEFAULT_OUTPUT.to_owned(), |output| output.mime)
    }

    #[napi(getter)]
    pub fn source(&self) -> String {
        self.inner.source().to_owned()
    }

    /// Declared inputs, and inputs the script uses without declaring them.
    #[napi(getter)]
    pub fn inputs(&self) -> Vec<InputInfo> {
        self.inner
            .inputs()
            .into_iter()
            .map(|input| InputInfo {
                name: input.name,
                mime: input.mime,
            })
            .collect()
    }

    /// The compiled script in binary form, for `Engine.load`.
    #[napi]
    pub fn to_bytes(&self) -> napi::Result<Buffer> {
        guard(|| self.inner.to_bytes())?
            .map(Buffer::from)
            .map_err(|error| Failure::from_lina(&error, None).into())
    }

    /// Runs the script and returns its output; a script that writes
    /// `application/java` returns a native value.
    #[napi]
    pub fn run(
        &self,
        inputs: Vec<NativeInput>,
        options: Option<RunOptions>,
        cancel: Option<&Cancellation>,
    ) -> napi::Result<RunResult> {
        let job = Job::new(&self.inner, inputs, options, cancel, false)?;
        Ok(job.execute()?.into_result())
    }

    /// Runs the script and returns its result as a native value.
    #[napi]
    pub fn evaluate(
        &self,
        inputs: Vec<NativeInput>,
        options: Option<RunOptions>,
        cancel: Option<&Cancellation>,
    ) -> napi::Result<RunResult> {
        let job = Job::new(&self.inner, inputs, options, cancel, true)?;
        Ok(job.execute()?.into_result())
    }

    /// `run` on the libuv thread pool.
    #[napi(ts_return_type = "Promise<RunResult>")]
    pub fn run_async(
        &self,
        inputs: Vec<NativeInput>,
        options: Option<RunOptions>,
        cancel: Option<&Cancellation>,
    ) -> napi::Result<AsyncTask<Job>> {
        Ok(AsyncTask::new(Job::new(
            &self.inner,
            inputs,
            options,
            cancel,
            false,
        )?))
    }

    /// `evaluate` on the libuv thread pool.
    #[napi(ts_return_type = "Promise<RunResult>")]
    pub fn evaluate_async(
        &self,
        inputs: Vec<NativeInput>,
        options: Option<RunOptions>,
        cancel: Option<&Cancellation>,
    ) -> napi::Result<AsyncTask<Job>> {
        Ok(AsyncTask::new(Job::new(
            &self.inner,
            inputs,
            options,
            cancel,
            true,
        )?))
    }
}

/// An input copied out of JavaScript, so a run can use it on any thread.
struct OwnedInput {
    name: String,
    data: Vec<u8>,
    mime: Option<String>,
    value: bool,
}

type LogBuffer = Arc<Mutex<Vec<(lina::LogLevel, String, String)>>>;

/// A run, ready to execute on the calling thread or the thread pool.
pub struct Job {
    script: lina::Script,
    inputs: Vec<OwnedInput>,
    options: lina::RunOptions,
    logs: Option<LogBuffer>,
    /// Return the result as a native value whatever the output directive.
    evaluate: bool,
}

/// What a run produced.
pub struct Outcome {
    bytes: Vec<u8>,
    mime: String,
    native: bool,
    logs: Vec<LogEntry>,
}

impl Outcome {
    fn into_result(self) -> RunResult {
        RunResult {
            bytes: Buffer::from(self.bytes),
            mime: self.mime,
            native: self.native,
            logs: self.logs,
        }
    }
}

impl Job {
    fn new(
        script: &lina::Script,
        inputs: Vec<NativeInput>,
        options: Option<RunOptions>,
        cancel: Option<&Cancellation>,
        evaluate: bool,
    ) -> Result<Job, Failure> {
        let (mut options, logs) = run_options(script, options)?;
        options.cancel = cancel.map(|cancel| cancel.flag.clone() as Arc<dyn lina::Cancellation>);
        let inputs = inputs
            .into_iter()
            .map(|input| OwnedInput {
                name: input.name,
                data: input.data.to_vec(),
                mime: input.mime,
                value: input.value.unwrap_or(false),
            })
            .collect();
        Ok(Job {
            script: script.clone(),
            inputs,
            options,
            logs,
            evaluate,
        })
    }

    fn execute(&self) -> Result<Outcome, Failure> {
        let outcome = guard(|| self.execute_unguarded());
        let logs = self.take_logs();
        match outcome {
            Ok(Ok(mut outcome)) => {
                outcome.logs = logs;
                Ok(outcome)
            }
            Ok(Err(failure)) | Err(failure) => Err(failure.with_logs(logs)),
        }
    }

    fn execute_unguarded(&self) -> Result<Outcome, Failure> {
        let script = &self.script;
        let fail = |error: lina::Error| Failure::from_lina(&error, Some(script.source()));
        let mut inputs = lina::Inputs::new();
        for input in &self.inputs {
            if input.value {
                let decoded = value::decode(&input.data).map_err(|message| {
                    fail(lina::Error::format(format!(
                        "cannot read the input `{}`: {message}",
                        input.name
                    )))
                })?;
                inputs = inputs.value(input.name.as_str(), decoded);
            } else {
                inputs = inputs.bytes(input.name.as_str(), &input.data[..], input.mime.as_deref());
            }
        }
        let mime = script
            .output()
            .map_or_else(|| lina::DEFAULT_OUTPUT.to_owned(), |output| output.mime);
        if self.evaluate || value::is_native_output(&mime) {
            let values = script.read_inputs(inputs, &self.options).map_err(fail)?;
            let result = script.evaluate(&values, &self.options).map_err(fail)?;
            drop(values);
            let bytes = value::encode(&result).map_err(|message| {
                fail(lina::Error::format(format!(
                    "cannot return the result: {message}"
                )))
            })?;
            return Ok(Outcome {
                bytes,
                mime,
                native: true,
                logs: Vec::new(),
            });
        }
        let output = script.run(inputs, &self.options).map_err(fail)?;
        Ok(Outcome {
            bytes: output.bytes,
            mime: output.mime,
            native: false,
            logs: Vec::new(),
        })
    }

    fn take_logs(&self) -> Vec<LogEntry> {
        let Some(buffer) = &self.logs else {
            return Vec::new();
        };
        let entries = match buffer.lock() {
            Ok(mut entries) => std::mem::take(&mut *entries),
            Err(_) => return Vec::new(),
        };
        entries
            .into_iter()
            .map(|(level, prefix, text)| LogEntry {
                level: match level {
                    lina::LogLevel::Debug => "debug",
                    lina::LogLevel::Info => "info",
                    lina::LogLevel::Warn => "warn",
                    lina::LogLevel::Error => "error",
                }
                .to_owned(),
                prefix,
                text,
            })
            .collect()
    }
}

impl Task for Job {
    type Output = Outcome;
    type JsValue = RunResult;

    fn compute(&mut self) -> napi::Result<Outcome> {
        Ok(self.execute()?)
    }

    fn resolve(&mut self, _env: Env, outcome: Outcome) -> napi::Result<RunResult> {
        Ok(outcome.into_result())
    }
}

/// Runs `body`, turning a panic into an `LI099` failure.
fn guard<T>(body: impl FnOnce() -> T) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(body)).map_err(|payload| Failure::panic(payload.as_ref()))
}

/// The facade's run options of a run of `script` and, for
/// `log: "collect"`, the log buffer.
fn run_options(
    script: &lina::Script,
    options: Option<RunOptions>,
) -> Result<(lina::RunOptions, Option<LogBuffer>), Failure> {
    let mut run = lina::RunOptions::default();
    // `readUrl("classpath://…")` reads from the engine's module roots.
    let mut host = lina::StandardHost {
        log: lina::LogSink::None,
        ..lina::StandardHost::default()
    }
    .with_classpath_of(script);
    let mut logs = None;
    if let Some(options) = options {
        if options.untrusted.unwrap_or(false) {
            host.privileges = lina::Privileges::none();
        }
        run.limits = budget(options.max_memory_bytes, options.timeout_ms)?;
        let limits = &mut run.limits;
        if let Some(depth) = limit(options.max_call_depth, "maxCallDepth")? {
            limits.max_call_depth = saturating_usize(depth);
        }
        if let Some(steps) = limit(options.max_steps, "maxSteps")? {
            limits.max_steps = steps;
        }
        if let Some(bytes) = limit(options.max_string_bytes, "maxStringBytes")? {
            limits.max_string_bytes = saturating_usize(bytes);
        }
        if let Some(len) = limit(options.max_collection_len, "maxCollectionLen")? {
            limits.max_collection_len = saturating_usize(len);
        }
        if let Some(bytes) = limit(options.max_output_bytes, "maxOutputBytes")? {
            limits.max_output_bytes = bytes;
        }
        if let Some(depth) = limit(options.max_json_depth, "maxJsonDepth")? {
            limits.max_json_depth = saturating_usize(depth);
        }
        if let Some(zone) = &options.time_zone {
            run.time_zone = if zone.eq_ignore_ascii_case("system") {
                lina::system_time_zone()
            } else {
                lina::time_zone(zone).map_err(|error| Failure::from_lina(&error, None))?
            };
        }
        if let Some(ms) = options.now_ms {
            if !ms.is_finite() {
                return Err(Failure::argument("LI091", "now is not a valid time"));
            }
            let timestamp = jiff::Timestamp::from_millisecond(ms.floor() as i64)
                .map_err(|error| Failure::argument("LI091", format!("now: {error}")))?;
            run.now = Some(timestamp.to_zoned(run.time_zone.clone()));
        }
        if let Some(seed) = &options.random_seed {
            run.random_seed = Some(seed.parse::<u64>().map_err(|_| {
                Failure::argument(
                    "LI091",
                    format!("randomSeed `{seed}` is not an integer from 0 to 2^64 - 1"),
                )
            })?);
        }
        if let Some(properties) = options.properties {
            host.properties = properties;
        }
        match options.log.as_deref() {
            None | Some("none") => {}
            Some("stderr") => host.log = lina::LogSink::Stderr,
            Some("collect") => {
                let buffer = LogBuffer::default();
                host.log = lina::LogSink::Memory(Arc::clone(&buffer));
                logs = Some(buffer);
            }
            Some(other) => {
                return Err(Failure::argument(
                    "LI091",
                    format!("unknown log `{other}`; use `none`, `stderr` or `collect`"),
                ));
            }
        }
    }
    run.host = Arc::new(host);
    Ok((run, logs))
}

fn budget(max_memory_bytes: Option<f64>, timeout_ms: Option<f64>) -> Result<lina::Limits, Failure> {
    let mut limits = lina::Limits::default();
    if let Some(bytes) = limit(max_memory_bytes, "maxMemoryBytes")? {
        limits.max_memory_bytes = bytes;
    }
    if let Some(ms) = limit(timeout_ms, "timeoutMs")? {
        limits.timeout = Some(Duration::from_millis(ms));
    }
    Ok(limits)
}

/// A limit option: `None` and 0 keep the default; others must be whole
/// numbers from 1 to 2^53.
fn limit(value: Option<f64>, name: &str) -> Result<Option<u64>, Failure> {
    const MAX_SAFE: f64 = 9_007_199_254_740_992.0;
    match value {
        None => Ok(None),
        Some(0.0) => Ok(None),
        Some(number) if number.is_finite() && number > 0.0 && number.fract() == 0.0 => {
            Ok(Some(number.min(MAX_SAFE) as u64))
        }
        Some(number) => Err(Failure::argument(
            "LI091",
            format!("{name} must be a whole number of at least 0, not {number}"),
        )),
    }
}

fn saturating_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
