//! The Python binding of Lina: compile Lina scripts and run
//! them in-process, on bytes in data formats or on Python values.
//!
//! This is the extension module `lina._lina`; the `lina` package
//! re-exports it, defines the exception classes (`lina._errors`) and
//! carries the type stubs.

// Errors from the facade carry a source excerpt; boxing them would only
// make this binding dereference.
#![allow(clippy::result_large_err)]

mod convert;
mod errors;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use lina::{Inputs, LogLevel, LogSink, RunOptions, StandardHost, Value};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBytes, PyDict, PyString, PyTuple};

use crate::errors::lina_error;

/// Counts each thread's allocations, so that runs can be given a memory
/// limit (`max_memory_bytes`).
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;

/// Media types whose result is a Python value rather than bytes:
/// `application/java` and Lina's native value type.
fn is_native_output(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    base.eq_ignore_ascii_case("application/java")
        || base.eq_ignore_ascii_case("application/vnd.lina.value")
}

/// Whether a media type's data is binary (Excel, Avro, Protobuf,
/// `application/octet-stream`, multipart) rather than text.
fn is_binary(mime: &str) -> bool {
    lina_formats::resolve_mime(mime).is_some_and(|info| info.format.is_binary())
}

/// The `charset` parameter of a media type.
fn charset(mime: &str) -> Option<String> {
    mime.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"').to_owned())
    })
}

/// Compiles scripts. Holds the module roots imports may read. Thread-safe.
#[pyclass(name = "Engine", module = "lina", frozen)]
struct PyEngine {
    engine: lina::Engine,
}

#[pymethods]
impl PyEngine {
    #[new]
    #[pyo3(signature = (module_roots = None))]
    fn new(module_roots: Option<Vec<PathBuf>>) -> PyEngine {
        PyEngine {
            engine: engine(module_roots),
        }
    }

    /// Compiles Lina source text; `name` names the script in errors.
    #[pyo3(signature = (source, *, name = None, timeout = None, max_memory_bytes = None))]
    fn compile(
        &self,
        py: Python<'_>,
        source: &str,
        name: Option<&str>,
        timeout: Option<f64>,
        max_memory_bytes: Option<u64>,
    ) -> PyResult<PyScript> {
        compile_with(py, &self.engine, source, name, timeout, max_memory_bytes)
    }

    /// Loads a script written by `Script.to_bytes()`, without compiling.
    fn load(&self, py: Python<'_>, data: &[u8]) -> PyResult<PyScript> {
        let script = py
            .detach(|| self.engine.load(data))
            .map_err(|error| lina_error(py, &error, None))?;
        Ok(PyScript::new(script))
    }

    fn __repr__(&self) -> &'static str {
        "<lina.Engine>"
    }
}

fn engine(module_roots: Option<Vec<PathBuf>>) -> lina::Engine {
    match module_roots {
        Some(roots) if !roots.is_empty() => lina::Engine::with_module_roots(roots),
        _ => lina::Engine::new(),
    }
}

/// The engine of `lina.compile` and `lina.load` without options.
fn default_engine() -> &'static lina::Engine {
    static ENGINE: OnceLock<lina::Engine> = OnceLock::new();
    ENGINE.get_or_init(lina::Engine::new)
}

fn compile_with(
    py: Python<'_>,
    engine: &lina::Engine,
    source: &str,
    name: Option<&str>,
    timeout: Option<f64>,
    max_memory_bytes: Option<u64>,
) -> PyResult<PyScript> {
    let engine = engine
        .clone()
        .within_limits(&budget(max_memory_bytes, timeout)?);
    let compiled = py.detach(|| match name {
        Some(name) => engine.compile_named(source, name),
        None => engine.compile(source),
    });
    let script = compiled.map_err(|error| lina_error(py, &error, Some(source)))?;
    Ok(PyScript::new(script))
}

/// An input before the run: a value, or bytes in a data format.
enum Pending {
    Value(Value),
    Bytes(Vec<u8>, Option<String>),
}

/// The inputs mapping: `(data, mime)` tuples are bytes in a format,
/// everything else a native value.
fn pending_inputs(inputs: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<(String, Pending)>> {
    let Some(inputs) = inputs.filter(|inputs| !inputs.is_none()) else {
        return Ok(Vec::new());
    };
    let items: Vec<(Bound<'_, PyAny>, Bound<'_, PyAny>)> = match inputs.cast::<PyDict>() {
        Ok(dict) => dict.iter().collect(),
        Err(_) => inputs
            .call_method0("items")
            .map_err(|_| PyTypeError::new_err("`inputs` must be a mapping of names to inputs"))?
            .try_iter()?
            .map(|pair| pair.and_then(|pair| pair.extract()))
            .collect::<PyResult<_>>()?,
    };
    let mut pending = Vec::with_capacity(items.len());
    for (name, input) in items {
        let name: String = name
            .extract()
            .map_err(|_| PyTypeError::new_err("input names must be str"))?;
        let data = match input.cast::<PyTuple>() {
            Ok(tuple) => {
                if tuple.len() != 2 {
                    return Err(PyTypeError::new_err(format!(
                        "the input `{name}` is a tuple; a tuple input is (data, mime), pass a list for an array"
                    )));
                }
                let data = convert::bytes_of(&tuple.get_item(0)?)?;
                let mime: Option<String> = tuple.get_item(1)?.extract().map_err(|_| {
                    PyTypeError::new_err(format!(
                        "the media type of the input `{name}` must be a str or None"
                    ))
                })?;
                Pending::Bytes(data, mime)
            }
            Err(_) => Pending::Value(convert::to_value(&input)?),
        };
        pending.push((name, data));
    }
    Ok(pending)
}

fn into_inputs(pending: Vec<(String, Pending)>) -> Inputs<'static> {
    pending
        .into_iter()
        .fold(Inputs::new(), |inputs, (name, data)| match data {
            Pending::Value(value) => inputs.value(name, value),
            Pending::Bytes(bytes, mime) => inputs.bytes(name, bytes, mime.as_deref()),
        })
}

/// Lets a run stop when asked from another thread. Pass it as `cancel=`;
/// a cancelled run raises `LinaTimeoutError` (`LR011`).
#[pyclass(name = "Cancellation", module = "lina", frozen)]
struct PyCancellation {
    flag: Arc<AtomicBool>,
}

#[pymethods]
impl PyCancellation {
    #[new]
    fn new() -> PyCancellation {
        PyCancellation {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Asks every run using this cancellation to stop.
    fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    /// Clears the request, so the cancellation can be used again.
    fn reset(&self) {
        self.flag.store(false, Ordering::Relaxed);
    }

    #[getter]
    fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    fn __repr__(&self) -> String {
        format!("<lina.Cancellation cancelled={}>", self.cancelled())
    }
}

/// A period of years, months and days (`|P1Y2M3D|`). Durations
/// (`|PT1H|`) are `datetime.timedelta`.
#[pyclass(name = "Period", module = "lina", frozen, eq, hash)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyPeriod {
    #[pyo3(get)]
    years: i32,
    #[pyo3(get)]
    months: i32,
    #[pyo3(get)]
    days: i32,
}

#[pymethods]
impl PyPeriod {
    #[new]
    #[pyo3(signature = (years = 0, months = 0, days = 0))]
    fn new(years: i32, months: i32, days: i32) -> PyPeriod {
        PyPeriod {
            years,
            months,
            days,
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "lina.Period(years={}, months={}, days={})",
            self.years, self.months, self.days
        )
    }
}

/// The logger `log` output goes to when the run has no `log` callable.
static LOGGER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

fn log_sink(log: Option<Py<PyAny>>) -> LogSink {
    LogSink::Callback(Arc::new(move |level, prefix, text| {
        Python::attach(|py| {
            let outcome = match &log {
                Some(log) => {
                    let name = match level {
                        LogLevel::Debug => "debug",
                        LogLevel::Info => "info",
                        LogLevel::Warn => "warn",
                        LogLevel::Error => "error",
                    };
                    log.call1(py, (name, prefix, text)).map(drop)
                }
                None => python_logger(py).and_then(|logger| {
                    let number = match level {
                        LogLevel::Debug => 10,
                        LogLevel::Info => 20,
                        LogLevel::Warn => 30,
                        LogLevel::Error => 40,
                    };
                    let message = if prefix.is_empty() {
                        text.to_owned()
                    } else {
                        format!("{prefix} - {text}")
                    };
                    logger.call_method1("log", (number, message)).map(drop)
                }),
            };
            // A failing logger must not end the run.
            if let Err(error) = outcome {
                error.write_unraisable(py, None);
            }
        });
    }))
}

fn python_logger(py: Python<'_>) -> PyResult<&Bound<'_, PyAny>> {
    LOGGER
        .get_or_try_init(py, || {
            Ok(py
                .import("logging")?
                .call_method1("getLogger", ("lina.script",))?
                .unbind())
        })
        .map(|logger| logger.bind(py))
}

fn budget(max_memory_bytes: Option<u64>, timeout: Option<f64>) -> PyResult<lina::Limits> {
    let mut limits = lina::Limits::default();
    let max_memory_bytes = max_memory_bytes.filter(|limit| *limit != 0);
    let timeout = timeout.filter(|seconds| *seconds != 0.0);
    if let Some(bytes) = max_memory_bytes {
        limits.max_memory_bytes = bytes;
    }
    if let Some(seconds) = timeout {
        limits.timeout = Some(Duration::try_from_secs_f64(seconds).map_err(|_| {
            PyValueError::new_err(format!(
                "`timeout` must be a non-negative number of seconds, not {seconds}"
            ))
        })?);
    }
    Ok(limits)
}

/// The options of a run, as the keyword arguments of `run` and `evaluate`.
#[allow(clippy::too_many_arguments)]
fn run_options(
    py: Python<'_>,
    script: &lina::Script,
    untrusted: bool,
    max_call_depth: Option<usize>,
    max_steps: Option<u64>,
    max_string_bytes: Option<usize>,
    max_collection_len: Option<usize>,
    max_output_bytes: Option<u64>,
    max_json_depth: Option<usize>,
    max_memory_bytes: Option<u64>,
    timeout: Option<f64>,
    time_zone: Option<&Bound<'_, PyAny>>,
    now: Option<&Bound<'_, PyAny>>,
    random_seed: Option<u64>,
    properties: Option<&Bound<'_, PyAny>>,
    log: Option<Py<PyAny>>,
    cancel: Option<&Bound<'_, PyCancellation>>,
) -> PyResult<RunOptions> {
    let mut options = RunOptions {
        limits: budget(max_memory_bytes, timeout)?,
        ..RunOptions::default()
    };
    let limits = &mut options.limits;
    // 0 means Lina's default, as on every host.
    let max_call_depth = max_call_depth.filter(|limit| *limit != 0);
    let max_steps = max_steps.filter(|limit| *limit != 0);
    let max_string_bytes = max_string_bytes.filter(|limit| *limit != 0);
    let max_collection_len = max_collection_len.filter(|limit| *limit != 0);
    let max_output_bytes = max_output_bytes.filter(|limit| *limit != 0);
    let max_json_depth = max_json_depth.filter(|limit| *limit != 0);
    if let Some(depth) = max_call_depth {
        limits.max_call_depth = depth;
    }
    if let Some(steps) = max_steps {
        limits.max_steps = steps;
    }
    if let Some(bytes) = max_string_bytes {
        limits.max_string_bytes = bytes;
    }
    if let Some(len) = max_collection_len {
        limits.max_collection_len = len;
    }
    if let Some(bytes) = max_output_bytes {
        limits.max_output_bytes = bytes;
    }
    if let Some(depth) = max_json_depth {
        limits.max_json_depth = depth;
    }
    if let Some(zone) = time_zone.filter(|zone| !zone.is_none()) {
        options.time_zone = match zone.cast::<PyString>() {
            Ok(name) => {
                let name = name.to_cow()?;
                if name.eq_ignore_ascii_case("system") {
                    lina::system_time_zone()
                } else {
                    lina::time_zone(&name).map_err(|error| lina_error(py, &error, None))?
                }
            }
            Err(_) => convert::zone_from(zone)?,
        };
    }
    if let Some(now) = now.filter(|now| !now.is_none()) {
        options.now = Some(convert::zoned_of(now, &options.time_zone)?);
    }
    options.random_seed = random_seed;
    // `readUrl("classpath://…")` reads from the engine's module roots.
    let mut host = StandardHost {
        log: log_sink(log),
        privileges: if untrusted {
            lina::Privileges::none()
        } else {
            lina::Privileges::default()
        },
        ..StandardHost::default()
    }
    .with_classpath_of(script);
    if let Some(properties) = properties.filter(|properties| !properties.is_none()) {
        host.properties = string_map(properties)?;
    }
    options.host = Arc::new(host);
    options.cancel = cancel.map(|cancel| cancel.get().flag.clone() as Arc<dyn lina::Cancellation>);
    Ok(options)
}

/// A mapping as names and texts; values that are not `str` become their
/// `str()`.
fn string_map(mapping: &Bound<'_, PyAny>) -> PyResult<HashMap<String, String>> {
    let mut map = HashMap::new();
    let items = mapping
        .call_method0("items")
        .map_err(|_| PyTypeError::new_err("`properties` must be a mapping of str to str"))?;
    for pair in items.try_iter()? {
        let (name, value): (Bound<'_, PyAny>, Bound<'_, PyAny>) = pair?.extract()?;
        map.insert(
            name.str()?.to_cow()?.into_owned(),
            value.str()?.to_cow()?.into_owned(),
        );
    }
    Ok(map)
}

/// What a run produced: bytes in the output format, or a value.
enum Produced {
    Bytes(lina::Output),
    Value(Value),
}

/// A compiled script. Immutable and thread-safe: run it any number of
/// times, from any number of threads at once.
#[pyclass(name = "Script", module = "lina", frozen)]
struct PyScript {
    script: lina::Script,
}

impl PyScript {
    fn new(script: lina::Script) -> PyScript {
        PyScript { script }
    }

    fn media_type(&self) -> String {
        self.script
            .output()
            .map_or_else(|| lina::DEFAULT_OUTPUT.to_owned(), |output| output.mime)
    }

    /// The text encoding of the output: the `encoding` writer property,
    /// else the media type's `charset`.
    fn encoding(&self, mime: &str) -> Option<String> {
        let declared = self.script.output().and_then(|output| {
            output
                .properties
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("encoding"))
                .and_then(|(_, value)| match value.plain() {
                    Value::String(text) => Some(text.to_string()),
                    _ => None,
                })
        });
        declared.or_else(|| charset(mime))
    }

    fn error(&self, py: Python<'_>, error: &lina::Error) -> PyErr {
        lina_error(py, error, Some(self.script.source()))
    }
}

#[pymethods]
impl PyScript {
    /// Runs the script and returns its output as a `Result`.
    #[pyo3(signature = (
        inputs = None,
        *,
        untrusted = false,
        max_call_depth = None,
        max_steps = None,
        max_string_bytes = None,
        max_collection_len = None,
        max_output_bytes = None,
        max_json_depth = None,
        max_memory_bytes = None,
        timeout = None,
        time_zone = None,
        now = None,
        random_seed = None,
        properties = None,
        log = None,
        cancel = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        py: Python<'_>,
        inputs: Option<&Bound<'_, PyAny>>,
        untrusted: bool,
        max_call_depth: Option<usize>,
        max_steps: Option<u64>,
        max_string_bytes: Option<usize>,
        max_collection_len: Option<usize>,
        max_output_bytes: Option<u64>,
        max_json_depth: Option<usize>,
        max_memory_bytes: Option<u64>,
        timeout: Option<f64>,
        time_zone: Option<&Bound<'_, PyAny>>,
        now: Option<&Bound<'_, PyAny>>,
        random_seed: Option<u64>,
        properties: Option<&Bound<'_, PyAny>>,
        log: Option<Py<PyAny>>,
        cancel: Option<&Bound<'_, PyCancellation>>,
    ) -> PyResult<PyRunResult> {
        let options = run_options(
            py,
            &self.script,
            untrusted,
            max_call_depth,
            max_steps,
            max_string_bytes,
            max_collection_len,
            max_output_bytes,
            max_json_depth,
            max_memory_bytes,
            timeout,
            time_zone,
            now,
            random_seed,
            properties,
            log,
            cancel,
        )?;
        let pending = pending_inputs(inputs)?;
        let mime = self.media_type();
        let native = is_native_output(&mime);
        let script = &self.script;
        let produced = py
            .detach(|| {
                let inputs = into_inputs(pending);
                if native {
                    let values = script.read_inputs(inputs, &options)?;
                    script.evaluate(&values, &options).map(Produced::Value)
                } else {
                    script.run(inputs, &options).map(Produced::Bytes)
                }
            })
            .map_err(|error| self.error(py, &error))?;
        Ok(match produced {
            Produced::Value(value) => PyRunResult {
                mime,
                data: None,
                value: Some(convert::to_python(py, &value)?.unbind()),
                encoding: None,
            },
            Produced::Bytes(output) => {
                let encoding = self.encoding(&output.mime);
                PyRunResult {
                    data: Some(PyBytes::new(py, &output.bytes).unbind()),
                    mime: output.mime,
                    value: None,
                    encoding,
                }
            }
        })
    }

    /// Runs the script and returns its result as a Python value, whatever
    /// its `output` directive says.
    #[pyo3(signature = (
        inputs = None,
        *,
        untrusted = false,
        max_call_depth = None,
        max_steps = None,
        max_string_bytes = None,
        max_collection_len = None,
        max_output_bytes = None,
        max_json_depth = None,
        max_memory_bytes = None,
        timeout = None,
        time_zone = None,
        now = None,
        random_seed = None,
        properties = None,
        log = None,
        cancel = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn evaluate<'py>(
        &self,
        py: Python<'py>,
        inputs: Option<&Bound<'py, PyAny>>,
        untrusted: bool,
        max_call_depth: Option<usize>,
        max_steps: Option<u64>,
        max_string_bytes: Option<usize>,
        max_collection_len: Option<usize>,
        max_output_bytes: Option<u64>,
        max_json_depth: Option<usize>,
        max_memory_bytes: Option<u64>,
        timeout: Option<f64>,
        time_zone: Option<&Bound<'py, PyAny>>,
        now: Option<&Bound<'py, PyAny>>,
        random_seed: Option<u64>,
        properties: Option<&Bound<'py, PyAny>>,
        log: Option<Py<PyAny>>,
        cancel: Option<&Bound<'py, PyCancellation>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = run_options(
            py,
            &self.script,
            untrusted,
            max_call_depth,
            max_steps,
            max_string_bytes,
            max_collection_len,
            max_output_bytes,
            max_json_depth,
            max_memory_bytes,
            timeout,
            time_zone,
            now,
            random_seed,
            properties,
            log,
            cancel,
        )?;
        let pending = pending_inputs(inputs)?;
        let script = &self.script;
        let value = py
            .detach(|| {
                let values = script.read_inputs(into_inputs(pending), &options)?;
                script.evaluate(&values, &options)
            })
            .map_err(|error| self.error(py, &error))?;
        convert::to_python(py, &value)
    }

    /// The compiled script in binary form, for `Engine.load`.
    fn to_bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = self
            .script
            .to_bytes()
            .map_err(|error| self.error(py, &error))?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// The media type the script writes: its `output` directive, else
    /// `application/json`.
    #[getter]
    fn output_media_type(&self) -> String {
        self.media_type()
    }

    /// Whether `run` returns a value (`output application/java`) rather
    /// than bytes.
    #[getter]
    fn writes_value(&self) -> bool {
        is_native_output(&self.media_type())
    }

    /// The inputs the script declares or uses, with their declared media
    /// types (`None` when undeclared).
    #[getter]
    fn inputs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);
        for input in self.script.inputs() {
            dict.set_item(input.name, input.mime)?;
        }
        Ok(dict)
    }

    #[getter]
    fn source(&self) -> &str {
        self.script.source()
    }

    fn __repr__(&self) -> String {
        format!("<lina.Script output={:?}>", self.media_type())
    }
}

/// The output of `Script.run`.
#[pyclass(name = "Result", module = "lina", frozen)]
struct PyRunResult {
    /// The media type of the output, such as `application/json`.
    #[pyo3(get)]
    mime: String,
    data: Option<Py<PyBytes>>,
    value: Option<Py<PyAny>>,
    encoding: Option<String>,
}

impl PyRunResult {
    fn data<'py>(&self, py: Python<'py>) -> PyResult<&Bound<'py, PyBytes>> {
        self.data.as_ref().map(|data| data.bind(py)).ok_or_else(|| {
            PyValueError::new_err(format!(
                "the script writes {}, a value: use Result.value",
                self.mime
            ))
        })
    }
}

#[pymethods]
impl PyRunResult {
    /// The output bytes.
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.data(py).cloned()
    }

    /// The output decoded as text: with the output's `encoding` or
    /// `charset`, else UTF-8. Binary formats have no text.
    #[getter]
    fn text<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let data = self.data(py)?;
        if is_binary(&self.mime) {
            return Err(PyValueError::new_err(format!(
                "{} is a binary format: use Result.bytes",
                self.mime
            )));
        }
        data.call_method1("decode", (self.encoding.as_deref().unwrap_or("utf-8"),))
    }

    /// The result as a Python value, for a script that writes
    /// `application/java`; else `None`.
    #[getter]
    fn value<'py>(&self, py: Python<'py>) -> Option<Bound<'py, PyAny>> {
        self.value.as_ref().map(|value| value.bind(py).clone())
    }

    /// Whether the output is a value rather than bytes.
    #[getter]
    fn is_value(&self) -> bool {
        self.value.is_some()
    }

    /// Whether the output is in a binary format (Excel, Avro, Protobuf,
    /// octet stream, multipart).
    #[getter]
    fn is_binary(&self) -> bool {
        self.data.is_some() && is_binary(&self.mime)
    }

    fn __bytes__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.bytes(py)
    }

    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(self.data(py)?.as_bytes().len())
    }

    fn __str__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        if self.data.is_some() && !is_binary(&self.mime) {
            return self.text(py);
        }
        Ok(PyString::new(py, &self.__repr__(py)?).into_any())
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(match &self.data {
            Some(data) => format!(
                "<lina.Result mime={:?} bytes={}>",
                self.mime,
                data.bind(py).as_bytes().len()
            ),
            None => format!("<lina.Result mime={:?} value>", self.mime),
        })
    }
}

/// Compiles source text with a new engine, or the default one.
#[pyfunction]
#[pyo3(signature = (source, *, name = None, module_roots = None, timeout = None, max_memory_bytes = None))]
fn compile(
    py: Python<'_>,
    source: &str,
    name: Option<&str>,
    module_roots: Option<Vec<PathBuf>>,
    timeout: Option<f64>,
    max_memory_bytes: Option<u64>,
) -> PyResult<PyScript> {
    let custom;
    let engine = if module_roots.is_some() {
        custom = engine(module_roots);
        &custom
    } else {
        default_engine()
    };
    compile_with(py, engine, source, name, timeout, max_memory_bytes)
}

/// Loads a script written by `Script.to_bytes()`.
#[pyfunction]
fn load(py: Python<'_>, data: &[u8]) -> PyResult<PyScript> {
    let script = py
        .detach(|| default_engine().load(data))
        .map_err(|error| lina_error(py, &error, None))?;
    Ok(PyScript::new(script))
}

#[pymodule]
fn _lina(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_class::<PyEngine>()?;
    module.add_class::<PyScript>()?;
    module.add_class::<PyRunResult>()?;
    module.add_class::<PyPeriod>()?;
    module.add_class::<PyCancellation>()?;
    module.add_function(wrap_pyfunction!(compile, module)?)?;
    module.add_function(wrap_pyfunction!(load, module)?)?;
    Ok(())
}
