//! `lina run`: runs a script.
//!
//! ```text
//! lina run [-f script.lina | SCRIPT] [-i name=file|-]... [--literal-input name=content]...
//!          [-p name=value]... [-o output] [--path dir[:dir]...]
//!          [--properties file.properties|file.yaml]...
//!          [--timeout 10s] [--max-steps N] [--max-depth N]
//!          [--diagnostics text|json]
//! ```
//!
//! Input formats come from the file extension (`.json`, `.xml`, `.csv`, …)
//! unless the script declares them with an `input` directive. Standard
//! input (`-i payload=-`) is JSON unless `--stdin-format` or an `input`
//! directive says otherwise.
//!
//! `--properties` supplies the values `prop()` and `props()` return. YAML
//! properties are flattened to dotted keys (`http.port`).
//!
//! Exit codes are documented in `docs/cli.md` and defined in
//! [`crate::diagnostics::Exit`].

// Diagnostics are returned rarely and carry a rendered excerpt; boxing
// them would only add dereferences.
#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lina::{Engine, Inputs, Key, LogSink, Object, RunOptions, StandardHost, Value};

use crate::cli::{LogFormat, RunArgs};
use crate::diagnostics::{Diagnostic, Exit, codes};

pub fn main(args: RunArgs) -> Exit {
    if args.watch {
        return crate::watch::main(args);
    }
    once(args, true)
}

/// Runs the script once. `ends` says that the process ends after the run,
/// which then leaves its values to the system ([`Inputs::leak`]).
pub(crate) fn once(args: RunArgs, ends: bool) -> Exit {
    let format = args.diagnostics.diagnostics;
    match run(args, ends) {
        Ok(()) => Exit::Ok,
        Err(diagnostic) => {
            diagnostic.eprint(format);
            diagnostic.exit
        }
    }
}

/// Where a script comes from.
pub(crate) enum ScriptSource {
    File(PathBuf),
    Text(String),
}

/// Where an input comes from.
#[derive(Clone, Debug)]
pub(crate) enum InputSource {
    File(PathBuf),
    Stdin,
    /// JSON text given on the command line (`-li`, `lina eval --payload`):
    /// always read as JSON, whatever format the script declares for the
    /// input.
    Literal(String),
}

/// One run of a script, independent of how it was asked for.
pub(crate) struct Job {
    pub script: ScriptSource,
    pub roots: Vec<PathBuf>,
    pub inputs: Vec<(String, InputSource)>,
    pub params: Vec<(String, String)>,
    pub properties: HashMap<String, String>,
    /// The media type of standard input when the script declares none.
    pub stdin_mime: Option<String>,
    pub log: LogSink,
    pub limits: lina::Limits,
    pub time_zone: lina::TimeZone,
    /// The directory `readUrl("file:…")` may read under.
    pub file_root: Option<PathBuf>,
    /// What scripts may ask of the host (`--privileges`, `--untrusted`).
    pub privileges: lina::Privileges,
}

impl Job {
    pub fn new(script: ScriptSource) -> Job {
        Job {
            script,
            roots: Vec::new(),
            inputs: Vec::new(),
            params: Vec::new(),
            properties: HashMap::new(),
            stdin_mime: None,
            log: LogSink::Stderr,
            limits: lina::Limits::default(),
            time_zone: system_time_zone(),
            file_root: None,
            privileges: lina::Privileges::default(),
        }
    }
}

/// Compiles a script for `job`, with its module roots.
pub(crate) fn compile(
    script: &ScriptSource,
    roots: &[PathBuf],
) -> Result<lina::Script, Diagnostic> {
    compile_measured(script, roots, true, None, None)
}

/// Compiles as [`compile`] does; with `timings`, measures the phases of
/// the compilation into them. With `limits`, the compilation stops at
/// their time and memory limits ([`Engine::within_limits`]), and the time
/// it took is taken from the time limit, which then is what the run has
/// left: `--timeout` covers compiling and running.
fn compile_measured(
    script: &ScriptSource,
    roots: &[PathBuf],
    discover_project: bool,
    timings: Option<&mut lina::CompileTimings>,
    limits: Option<&mut lina::Limits>,
) -> Result<lina::Script, Diagnostic> {
    let started = Instant::now();
    // A project manifest and lockfile can grant additional module roots.
    // For untrusted scripts only the script directory and --path apply.
    let project_roots;
    let roots = match script {
        ScriptSource::File(path) if discover_project => {
            project_roots = crate::fetch::with_project_roots(path, roots)
                .map_err(|message| Diagnostic::cli(codes::USAGE, Exit::Usage, message))?;
            &project_roots
        }
        _ => roots,
    };
    let compiled = compile_within(script, roots, timings, limits.as_deref());
    if let Some(limits) = limits {
        limits.timeout = limits
            .timeout
            .map(|timeout| timeout.saturating_sub(started.elapsed()));
    }
    compiled
}

fn compile_within(
    script: &ScriptSource,
    roots: &[PathBuf],
    timings: Option<&mut lina::CompileTimings>,
    limits: Option<&lina::Limits>,
) -> Result<lina::Script, Diagnostic> {
    let engine = if roots.is_empty() {
        Engine::new()
    } else {
        Engine::with_module_roots(roots.to_vec())
    };
    let engine = match limits {
        Some(limits) => engine.within_limits(limits),
        None => engine,
    };
    match script {
        ScriptSource::File(path) => match timings {
            Some(timings) => engine.compile_file_timed(path, timings),
            None => engine.compile_file(path),
        }
        .map_err(|error| {
            let source = std::fs::read_to_string(path).ok();
            Diagnostic::from_error(&error, source.as_deref())
        }),
        ScriptSource::Text(text) => match timings {
            Some(timings) => engine.compile_timed(text, timings),
            None => engine.compile(text),
        }
        .map_err(|error| Diagnostic::from_error(&error, Some(text))),
    }
}

/// `--trace`: phase timings and run metrics on stderr, one JSON object
/// per line. Does nothing when tracing is off.
struct Trace {
    started: Option<Instant>,
}

impl Trace {
    fn new(on: bool) -> Trace {
        Trace {
            started: on.then(Instant::now),
        }
    }

    fn on(&self) -> bool {
        self.started.is_some()
    }

    /// The time `body` takes, when tracing.
    fn time<T>(&self, body: impl FnOnce() -> T) -> (T, Duration) {
        match self.started {
            Some(_) => {
                let started = Instant::now();
                let result = body();
                (result, started.elapsed())
            }
            None => (body(), Duration::ZERO),
        }
    }

    fn emit(&self, event: serde_json::Value) {
        if self.on() {
            let _ = writeln!(std::io::stderr().lock(), "{event}");
        }
    }

    fn phase(&self, phase: &str, took: Duration) {
        self.emit(serde_json::json!({"event": "phase", "phase": phase, "ms": millis(took)}));
    }

    fn compiled(&self, timings: &lina::CompileTimings) {
        self.phase("parse", timings.parse);
        self.phase("check", timings.check);
        self.phase("compile", timings.compile);
    }

    /// The last line: what the run did, and the time of the whole command.
    fn stats(&self, stats: &lina::RunStats, streamed: bool, ok: bool) {
        let Some(started) = self.started else {
            return;
        };
        self.emit(serde_json::json!({
            "event": "stats",
            "ok": ok,
            "streamed": streamed,
            "steps": stats.steps,
            "peak_depth": stats.peak_depth,
            "allocations": stats.allocations,
            "allocated_bytes": stats.allocated_bytes,
            "run_ms": millis(stats.elapsed),
            "elapsed_ms": millis(started.elapsed()),
        }));
    }
}

/// A duration in milliseconds, to the microsecond.
fn millis(took: Duration) -> f64 {
    (took.as_secs_f64() * 1_000_000.0).round() / 1000.0
}

/// Compiles and runs a job and returns the written output.
pub(crate) fn execute(mut job: Job) -> Result<lina::Output, Diagnostic> {
    let script = compile_measured(&job.script, &job.roots, true, None, Some(&mut job.limits))?;
    let (inputs, options) = prepare(job)?;
    script
        .run(inputs, &options)
        .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))
}

/// The script after a round trip through its binary form, loaded by a
/// fresh engine (`lina run --via-bytes`).
fn round_trip(compiled: &lina::Script, roots: &[PathBuf]) -> Result<lina::Script, Diagnostic> {
    let failed = |error: lina::Error| Diagnostic::from_error(&error, None);
    let bytes = compiled.to_bytes().map_err(failed)?;
    let engine = if roots.is_empty() {
        Engine::new()
    } else {
        Engine::with_module_roots(roots.to_vec())
    };
    engine.load(&bytes).map_err(failed)
}

/// Refuses an input given twice, which would replace the first, and an
/// input named `params`, which `-p` gives.
pub(crate) fn check_input_names(inputs: &[(String, InputSource)]) -> Result<(), Diagnostic> {
    let mut seen = std::collections::HashSet::new();
    for (name, _) in inputs {
        let message = if name == "params" {
            "the input `params` holds the `-p` parameters; give the data another name".to_owned()
        } else if !seen.insert(name.as_str()) {
            format!("the input `{name}` is given twice")
        } else {
            continue;
        };
        return Err(Diagnostic::cli(codes::USAGE, Exit::Usage, message));
    }
    Ok(())
}

/// Reads a job's inputs and builds its run options.
pub(crate) fn prepare(job: Job) -> Result<(Inputs<'static>, RunOptions), Diagnostic> {
    if job
        .inputs
        .iter()
        .filter(|(_, source)| matches!(source, InputSource::Stdin))
        .count()
        > 1
    {
        return Err(Diagnostic::cli(
            codes::USAGE,
            Exit::Usage,
            "standard input (`-`) can be given to one input only",
        ));
    }
    let stdin_mime = match &job.stdin_mime {
        None => "application/json".to_owned(),
        Some(format) if format.contains('/') => format.clone(),
        Some(format) => lina::mime_for_extension(format.trim_start_matches('.'))
            .map(str::to_owned)
            .ok_or_else(|| {
                Diagnostic::cli(
                    codes::USAGE,
                    Exit::Usage,
                    format!("unknown format `{format}` for --stdin-format"),
                )
            })?,
    };

    let mut inputs = Inputs::new();
    for (name, source) in job.inputs {
        match source {
            InputSource::File(path) => {
                let cannot_read = |error: std::io::Error| {
                    Diagnostic::cli(
                        codes::INPUT,
                        Exit::Input,
                        format!("cannot read {}: {error}", path.display()),
                    )
                };
                let mime = path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .and_then(lina::mime_for_extension);
                // An open file lets a JSON input be parsed without holding
                // its bytes. A directory opens but cannot be read: reading
                // it gives the error it always gave.
                let file = std::fs::File::open(&path).map_err(cannot_read)?;
                if file.metadata().is_ok_and(|metadata| metadata.is_file()) {
                    inputs = inputs.file(name, file, mime);
                } else {
                    let bytes = std::fs::read(&path).map_err(cannot_read)?;
                    inputs = inputs.bytes(name, bytes, mime);
                }
            }
            InputSource::Stdin => {
                let mut bytes = Vec::new();
                std::io::stdin()
                    .lock()
                    .read_to_end(&mut bytes)
                    .map_err(|error| {
                        Diagnostic::cli(
                            codes::INPUT,
                            Exit::Input,
                            format!("cannot read standard input: {error}"),
                        )
                    })?;
                inputs = inputs.bytes(name, bytes, Some(stdin_mime.as_str()));
            }
            InputSource::Literal(content) => {
                let value = literal_value(&name, content, &job.limits)?;
                inputs = inputs.value(name, value);
            }
        }
    }
    // `params` is always an input, empty without `-p`.
    {
        let object = Object::from_entries(
            job.params
                .into_iter()
                .map(|(name, value)| (Key::new(name), Value::string(value)))
                .collect(),
        );
        inputs = inputs.value("params", Value::Object(object));
    }

    // The update keeps this compiling when the host gains fields.
    #[allow(clippy::needless_update)]
    let host = StandardHost {
        log: job.log,
        properties: job.properties,
        // `readUrl("classpath://…")` reads from the module path
        // (`--path`).
        classpath: job.roots.clone(),
        file_root: job.file_root,
        privileges: job.privileges,
        ..StandardHost::default()
    };
    let options = RunOptions {
        host: Arc::new(host),
        time_zone: job.time_zone,
        limits: job.limits,
        ..RunOptions::default()
    };
    Ok((inputs, options))
}

/// Reads `--properties` files into one map; later files win.
pub(crate) fn read_properties(paths: &[PathBuf]) -> Result<HashMap<String, String>, Diagnostic> {
    let mut properties = HashMap::new();
    for path in paths {
        let loaded = load_properties(path).map_err(|message| {
            Diagnostic::cli(
                codes::PROPERTIES,
                Exit::Input,
                message.trim_start_matches("error: ").to_owned(),
            )
        })?;
        properties.extend(loaded);
    }
    Ok(properties)
}

fn run(args: RunArgs, ends: bool) -> Result<(), Diagnostic> {
    let script = match (args.file, args.script) {
        (Some(path), _) => ScriptSource::File(path),
        (None, Some(text)) => ScriptSource::Text(text),
        (None, None) => {
            return Err(Diagnostic::cli(
                codes::USAGE,
                Exit::Usage,
                "no script given",
            ));
        }
    };
    let mut job = Job::new(script);
    job.roots = args.access.module_roots(&args.path);
    for (name, file) in args.inputs {
        let source = if file == "-" {
            InputSource::Stdin
        } else {
            InputSource::File(PathBuf::from(file))
        };
        job.inputs.push((name, source));
    }
    for (name, content) in args.literal_inputs {
        job.inputs.push((name, InputSource::Literal(content)));
    }
    check_input_names(&job.inputs)?;
    job.params = args.params;
    job.properties = read_properties(&args.properties)?;
    job.stdin_mime = args.stdin_format;
    job.limits = args.limits.limits();
    job.file_root = args.file_root.clone();
    job.privileges = args.access.privileges();
    if let Some(zone) = &args.time_zone {
        job.time_zone = lina::time_zone(zone)
            .map_err(|error| Diagnostic::from_error(&error, None).with_exit(Exit::Usage))?;
    }

    job.log = match args.log_format {
        LogFormat::Text => LogSink::Stderr,
        LogFormat::Json => LogSink::StderrJson,
    };

    let trace = Trace::new(args.trace);
    let mut timings = lina::CompileTimings::default();
    let compiled = compile_measured(
        &job.script,
        &job.roots,
        !args.access.untrusted,
        trace.on().then_some(&mut timings),
        Some(&mut job.limits),
    );
    trace.compiled(&timings);
    let mut script = compiled.inspect_err(|_| {
        trace.stats(&lina::RunStats::default(), false, false);
    })?;
    if args.via_bytes {
        script = round_trip(&script, &job.roots)?;
    }
    if let Some(plan) = stream_route(&script, &job, args.stream) {
        let result = run_streamed(&script, &plan, job, args.output.as_deref(), &trace);
        trace.stats(&lina::RunStats::default(), true, result.is_ok());
        return result;
    }
    let (prepared, prepare_time) = trace.time(|| prepare(job));
    let (inputs, options) = prepared.inspect_err(|_| {
        trace.phase("read", prepare_time);
        trace.stats(&lina::RunStats::default(), false, false);
    })?;
    let inputs = if ends { inputs.leak() } else { inputs };
    let mut out = DeferredOutput::new(args.output.as_deref());
    let mut stats = lina::RunStats::default();
    let ran = if trace.on() {
        script.run_to_with_stats(inputs, &mut out, &options, &mut stats)
    } else {
        script.run_to(inputs, &mut out, &options)
    };
    let (result, finish_time) = trace.time(|| match ran {
        Ok(_) => out.finish(),
        // A failure to write wins over the error the writer reported for it.
        Err(error) => Err(out
            .failure
            .take()
            .unwrap_or_else(|| Diagnostic::from_error(&error, Some(script.source())))),
    });
    trace.phase("read", prepare_time + stats.read);
    trace.phase("eval", stats.eval);
    trace.phase("write", stats.write + finish_time);
    trace.stats(&stats, false, result.is_ok());
    result
}

/// The media type of a payload read from `source`.
fn payload_mime(source: &InputSource, stdin_mime: Option<&str>) -> Option<String> {
    match source {
        InputSource::File(path) => path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(lina::mime_for_extension)
            .map(str::to_owned),
        InputSource::Stdin => Some(match stdin_mime {
            None => "application/json".to_owned(),
            Some(format) if format.contains('/') => format.to_owned(),
            Some(format) => lina::mime_for_extension(format.trim_start_matches('.'))?.to_owned(),
        }),
        InputSource::Literal(_) => None,
    }
}

/// The value of a literal input: its text read as JSON. Text that is not
/// JSON is an input error, also for an input the script declares in
/// another format, so a literal is never misread as CSV or XML.
fn literal_value(name: &str, content: String, limits: &lina::Limits) -> Result<Value, Diagnostic> {
    const JSON: &str = "application/json";
    let mut props = lina_formats::Properties::new();
    props.set_max_depth(limits.max_json_depth);
    lina_formats::read_input(JSON, content.as_bytes(), &props).map_err(|error| {
        let mut diagnostic = Diagnostic::cli(
            codes::INPUT,
            Exit::Input,
            format!(
                "{} (a literal input is always JSON)",
                lina_formats::input_error_message(JSON, name, &error)
            ),
        );
        diagnostic.data_path = error.data_path.map(|path| format!("{name}{path}"));
        diagnostic
    })
}

/// The streaming plan to run `job` with: when streaming is asked for (by
/// `--stream` or the script's `streaming=true`/`deferred=true`), the
/// script has a plan, and the payload is a file or standard input in a
/// format the plan reads record by record.
fn stream_route(script: &lina::Script, job: &Job, forced: bool) -> Option<lina::StreamPlan> {
    if !forced && !script.requests_streaming() {
        return None;
    }
    let (_, source) = job.inputs.iter().find(|(name, _)| name == "payload")?;
    let plan = script.stream_plan().ok()?;
    let mime = payload_mime(source, job.stdin_mime.as_deref());
    plan.accepts(mime.as_deref()).then_some(plan)
}

/// Runs `job` with its payload streamed through `plan`.
fn run_streamed(
    script: &lina::Script,
    plan: &lina::StreamPlan,
    mut job: Job,
    output: Option<&Path>,
    trace: &Trace,
) -> Result<(), Diagnostic> {
    let index = job
        .inputs
        .iter()
        .position(|(name, _)| name == "payload")
        .expect("checked by stream_route");
    let (_, source) = job.inputs.remove(index);
    let mime = payload_mime(&source, job.stdin_mime.as_deref());
    let (read, read_time) = trace.time(|| {
        let (inputs, options) = prepare(job)?;
        let values = script
            .read_inputs(inputs, &options)
            .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))?;
        Ok::<_, Diagnostic>((options, values))
    });
    trace.phase("read", read_time);
    let (options, values) = read?;
    let reader: Box<dyn Read> = match &source {
        InputSource::File(path) => Box::new(std::fs::File::open(path).map_err(|error| {
            Diagnostic::cli(
                codes::INPUT,
                Exit::Input,
                format!("cannot read {}: {error}", path.display()),
            )
        })?),
        _ => Box::new(std::io::stdin().lock()),
    };
    let reader = std::io::BufReader::with_capacity(64 * 1024, reader);
    let sink: Box<dyn std::io::Write> = match output {
        Some(path) if path != Path::new("-") => {
            Box::new(std::fs::File::create(path).map_err(|error| {
                Diagnostic::cli(
                    codes::OUTPUT,
                    Exit::Input,
                    format!("cannot write {}: {error}", path.display()),
                )
            })?)
        }
        _ => Box::new(std::io::stdout().lock()),
    };
    let sink = std::io::BufWriter::with_capacity(64 * 1024, sink);
    // Reading the payload, evaluating and writing are interleaved.
    let (ran, took) = trace.time(|| plan.run(mime.as_deref(), reader, &values, sink, &options));
    trace.phase("stream", took);
    ran.map(|_| ())
        .map_err(|error| Diagnostic::from_error(&error, Some(script.source())))
}

/// The output of `lina run`. The first [`DeferredOutput::HOLD`] bytes are
/// held back, so a run that fails while writing a small output leaves
/// stdout (or the `-o` file) untouched, as before output was streamed; a
/// larger output is passed on as it is written.
struct DeferredOutput<'p> {
    path: Option<&'p Path>,
    held: Vec<u8>,
    sink: Option<Box<dyn std::io::Write + 'p>>,
    /// How writing failed, reported instead of the writer's error.
    failure: Option<Diagnostic>,
}

impl<'p> DeferredOutput<'p> {
    const HOLD: usize = 1024 * 1024;

    fn new(path: Option<&'p Path>) -> DeferredOutput<'p> {
        DeferredOutput {
            path: path.filter(|path| *path != Path::new("-")),
            held: Vec::new(),
            sink: None,
            failure: None,
        }
    }

    fn fail(&mut self, error: std::io::Error) -> std::io::Error {
        let message = match self.path {
            Some(path) => format!("cannot write {}: {error}", path.display()),
            None => format!("cannot write the output: {error}"),
        };
        self.failure = Some(Diagnostic::cli(codes::OUTPUT, Exit::Input, message));
        error
    }

    /// Opens the destination and passes the held bytes on.
    fn open(&mut self) -> std::io::Result<()> {
        if self.sink.is_none() {
            let sink: Box<dyn std::io::Write> = match self.path {
                Some(path) => Box::new(std::io::BufWriter::new(
                    std::fs::File::create(path).map_err(|error| self.fail(error))?,
                )),
                None => Box::new(std::io::stdout().lock()),
            };
            self.sink = Some(sink);
        }
        let held = std::mem::take(&mut self.held);
        let result = match self.sink.as_mut() {
            Some(sink) => sink.write_all(&held),
            None => Ok(()),
        };
        result.map_err(|error| self.fail(error))
    }

    fn finish(mut self) -> Result<(), Diagnostic> {
        let result = self.open().and_then(|()| match self.sink.as_mut() {
            Some(sink) => sink.flush(),
            None => Ok(()),
        });
        match result {
            Ok(()) => Ok(()),
            Err(error) => {
                let error = self.fail(error);
                Err(self.failure.take().unwrap_or_else(|| {
                    Diagnostic::cli(codes::OUTPUT, Exit::Input, error.to_string())
                }))
            }
        }
    }
}

impl std::io::Write for DeferredOutput<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.sink.is_none() && self.held.len() + bytes.len() <= Self::HOLD {
            self.held.extend_from_slice(bytes);
            return Ok(bytes.len());
        }
        self.open()?;
        let result = match self.sink.as_mut() {
            Some(sink) => sink.write_all(bytes),
            None => Ok(()),
        };
        result.map_err(|error| self.fail(error))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn system_time_zone() -> lina_value::TimeZone {
    lina::system_time_zone()
}

/// Reads configuration properties: a Java `.properties` file, or YAML
/// (`.yaml`, `.yml`) flattened to dotted keys.
pub(crate) fn load_properties(path: &Path) -> Result<HashMap<String, String>, String> {
    lina::read_properties_file(path).map_err(|error| match error.kind {
        lina::ErrorClass::Io => format!("error: {}", error.message),
        _ => format!("error: cannot read {}: {}", path.display(), error.message),
    })
}
