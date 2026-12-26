//! Running scripts on bytes: reading inputs and writing the output in their
//! data formats, and the host capabilities behind `read`, `write` and `log`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use lina_formats::Properties;
use lina_runtime::{ErrorKind, Host, LogLevel, RunOptions, RuntimeError};
use lina_value::{Object, Value};

use crate::bounds::{Bounds, Cap, WriteError, write_within};
use crate::sandbox::{self, Denied};
use crate::{Error, ErrorClass, Script};

/// The media type a script writes when it has no `output` directive.
pub const DEFAULT_OUTPUT: &str = "application/json";

/// The media type `lina::Runtime::run` writes when the script has no `output`
/// directive.
pub(crate) const DEFAULT_SCRIPT_OUTPUT: &str = "application/lina";

/// The MIME type conventionally used for a file extension, such as
/// `application/xml` for `.xml`.
pub fn mime_for_extension(extension: &str) -> Option<&'static str> {
    let extension = extension.to_ascii_lowercase();
    lina_formats::formats()
        .iter()
        .find(|info| info.extensions.contains(&extension.as_str()))
        .map(|info| info.mime)
}

enum InputData<'a> {
    Value(Value),
    Bytes {
        bytes: Cow<'a, [u8]>,
        mime: Option<String>,
    },
    Reader {
        reader: Box<dyn Read + 'a>,
        mime: Option<String>,
    },
    File {
        file: std::fs::File,
        mime: Option<String>,
    },
}

/// The inputs of a run, by name (`payload`, `vars`, …). Byte inputs may be
/// borrowed for the duration of the run, so hosts need not copy them.
#[derive(Default)]
pub struct Inputs<'a> {
    inputs: Vec<(String, InputData<'a>)>,
    leak: bool,
}

impl<'a> Inputs<'a> {
    pub fn new() -> Inputs<'a> {
        Inputs::default()
    }

    /// Leaves the run's values allocated, for a process that ends after the
    /// run: the system takes back a large input at once, and freeing it
    /// value by value takes a noticeable part of the run. The input is
    /// still freed before the output is written where that keeps the peak
    /// memory down: under a memory limit, and for a format whose output is
    /// built in memory.
    pub fn leak(mut self) -> Inputs<'a> {
        self.leak = true;
        self
    }

    /// An input that is already a value.
    pub fn value(mut self, name: impl Into<String>, value: Value) -> Inputs<'a> {
        self.inputs.push((name.into(), InputData::Value(value)));
        self
    }

    /// An input given as bytes in a data format, owned (`Vec<u8>`) or
    /// borrowed (`&[u8]`). Without a MIME type, the script's `input`
    /// directive must declare one.
    pub fn bytes(
        mut self,
        name: impl Into<String>,
        bytes: impl Into<Cow<'a, [u8]>>,
        mime: Option<&str>,
    ) -> Inputs<'a> {
        self.inputs.push((
            name.into(),
            InputData::Bytes {
                bytes: bytes.into(),
                mime: mime.map(str::to_owned),
            },
        ));
        self
    }

    /// Shorthand for the `payload` input.
    pub fn payload_bytes(self, bytes: &'a [u8], mime: &str) -> Inputs<'a> {
        self.bytes("payload", bytes, Some(mime))
    }

    /// An input read from a stream. [`Script::run_to`] reads a `payload`
    /// given this way record by record when the script streams (see
    /// [`Script::stream_plan`]); every other input, and [`Script::run`],
    /// read the whole stream first.
    pub fn reader(
        mut self,
        name: impl Into<String>,
        reader: impl Read + 'a,
        mime: Option<&str>,
    ) -> Inputs<'a> {
        self.inputs.push((
            name.into(),
            InputData::Reader {
                reader: Box::new(reader),
                mime: mime.map(str::to_owned),
            },
        ));
        self
    }
}

impl Inputs<'_> {
    /// An input read from an open file. A JSON input that the script reads
    /// in full is parsed from the file without holding its bytes; other
    /// inputs are read as [`Inputs::bytes`] would hold them.
    pub fn file(
        mut self,
        name: impl Into<String>,
        file: std::fs::File,
        mime: Option<&str>,
    ) -> Self {
        self.inputs.push((
            name.into(),
            InputData::File {
                file,
                mime: mime.map(str::to_owned),
            },
        ));
        self
    }
}

/// How [`Script::run_to`] ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunInfo {
    /// The media type of the output.
    pub mime: String,
    /// Whether the payload was read record by record.
    pub streamed: bool,
}

/// What a run did and how long its phases took (see
/// [`Script::run_with_stats`]).
///
/// `steps` and `peak_depth` come from the interpreter's counters, the
/// quantities [`lina_runtime::Limits::max_steps`] and `max_call_depth`
/// bound. A run whose payload was streamed record by record reports its
/// timings only: `eval` then covers reading the payload, evaluating and
/// writing, interleaved, and the counters stay 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStats {
    /// Evaluation steps: function calls and items processed by builtins.
    pub steps: u64,
    /// The deepest nesting of function calls reached.
    pub peak_depth: usize,
    /// Gathering the inputs. Byte inputs are parsed when the script first
    /// uses them, which counts in `eval`.
    pub read: std::time::Duration,
    /// Evaluating the script.
    pub eval: std::time::Duration,
    /// Writing the output in its format.
    pub write: std::time::Duration,
    /// The whole run.
    pub elapsed: std::time::Duration,
    /// Heap allocations the run made on its thread, and the bytes they
    /// asked for (a reallocation counts as one allocation of its new size).
    /// Counted only when [`crate::CountingAllocator`] is the global
    /// allocator or the host installed a counter with
    /// [`crate::set_allocation_counter`]; 0 otherwise.
    pub allocations: u64,
    pub allocated_bytes: u64,
}

fn allocations_now() -> Option<(u64, u64)> {
    crate::memory::measured();
    lina_runtime::allocation_count().map(|count| (count.allocations, count.allocated_bytes))
}

/// Records the allocations `body` makes into `stats`.
fn counted<T>(stats: &mut RunStats, body: impl FnOnce(&mut RunStats) -> T) -> T {
    let before = allocations_now();
    let result = body(stats);
    if let (Some((count, bytes)), Some((count_after, bytes_after))) = (before, allocations_now()) {
        stats.allocations = count_after.saturating_sub(count);
        stats.allocated_bytes = bytes_after.saturating_sub(bytes);
    }
    result
}

/// Adds the time `body` takes to the duration `field` picks, when there
/// are stats to record into.
fn timed<T>(
    stats: &mut Option<&mut RunStats>,
    field: fn(&mut RunStats) -> &mut std::time::Duration,
    body: impl FnOnce(&mut Option<&mut RunStats>) -> T,
) -> T {
    let started = stats.is_some().then(std::time::Instant::now);
    let result = body(stats);
    if let (Some(started), Some(stats)) = (started, stats.as_deref_mut()) {
        *field(stats) += started.elapsed();
    }
    result
}

/// The result of a run, written in the script's output format.
#[derive(Clone, Debug)]
pub struct Output {
    pub bytes: Vec<u8>,
    pub mime: String,
}

pub(crate) fn properties(entries: &[(String, Value)]) -> Properties {
    let mut properties = Properties::new();
    for (name, value) in entries {
        properties.push(name.clone(), value.clone());
    }
    properties
}

pub(crate) fn object_properties(object: &Object) -> Properties {
    let mut properties = Properties::new();
    for (key, value) in object.iter() {
        properties.push(key.name.to_string(), value.clone());
    }
    properties
}

impl Script {
    /// Runs the script and writes the output to `out`. A `payload` given
    /// with [`Inputs::reader`] is streamed when the script's plan reads
    /// its format record by record; then the output is written as it is
    /// produced, so an error in a later record leaves the earlier output
    /// written. Otherwise the script runs as [`Script::run`] does.
    pub fn run_to(
        &self,
        inputs: Inputs<'_>,
        out: impl Write,
        options: &RunOptions,
    ) -> Result<RunInfo, Error> {
        let _run = crate::memory::enter_run(options)?;
        self.run_to_measured(inputs, out, options, None)
    }

    /// Runs as [`Script::run_to`] does and records what the run did in
    /// `stats`, also when it fails.
    pub fn run_to_with_stats(
        &self,
        inputs: Inputs<'_>,
        out: impl Write,
        options: &RunOptions,
        stats: &mut RunStats,
    ) -> Result<RunInfo, Error> {
        let _run = crate::memory::enter_run(options)?;
        *stats = RunStats::default();
        counted(stats, |stats| {
            timed(
                &mut Some(stats),
                |stats| &mut stats.elapsed,
                |stats| self.run_to_measured(inputs, out, options, stats.as_deref_mut()),
            )
        })
    }

    fn run_to_measured(
        &self,
        mut inputs: Inputs<'_>,
        mut out: impl Write,
        options: &RunOptions,
        stats: Option<&mut RunStats>,
    ) -> Result<RunInfo, Error> {
        let mut stats = stats;
        let payload = inputs
            .inputs
            .iter()
            .position(|(name, data)| name == "payload" && matches!(data, InputData::Reader { .. }));
        if let Some(index) = payload
            && let Ok(plan) = self.stream_plan()
        {
            let streams = match &inputs.inputs[index].1 {
                InputData::Reader { mime, .. } => plan.accepts(mime.as_deref()),
                _ => false,
            };
            if streams {
                let (_, data) = inputs.inputs.remove(index);
                let InputData::Reader { reader, mime } = data else {
                    unreachable!("checked above")
                };
                let values = timed(
                    &mut stats,
                    |stats| &mut stats.read,
                    |_| self.read_inputs(inputs, options),
                )?;
                let route = timed(
                    &mut stats,
                    |stats| &mut stats.eval,
                    |_| plan.run(mime.as_deref(), reader, &values, &mut out, options),
                )?;
                return Ok(RunInfo {
                    mime: plan.output_mime().to_owned(),
                    streamed: route == crate::Route::Streamed,
                });
            }
        }
        let mime = self.run_writing(inputs, options, &mut out, stats.as_deref_mut())?;
        timed(&mut stats, |stats| &mut stats.write, |_| out.flush())
            .map_err(|error| Error::format(format!("cannot write the output: {error}")))?;
        Ok(RunInfo {
            mime,
            streamed: false,
        })
    }

    /// Reads the inputs, runs the script and writes the result.
    pub fn run(&self, inputs: Inputs<'_>, options: &RunOptions) -> Result<Output, Error> {
        let _run = crate::memory::enter_run(options)?;
        let mut bytes = Vec::new();
        let mime = self.run_writing(inputs, options, &mut bytes, None)?;
        Ok(Output { bytes, mime })
    }

    /// Runs as [`Script::run`] does and records what the run did in
    /// `stats`, also when it fails.
    pub fn run_with_stats(
        &self,
        inputs: Inputs<'_>,
        options: &RunOptions,
        stats: &mut RunStats,
    ) -> Result<Output, Error> {
        let _run = crate::memory::enter_run(options)?;
        *stats = RunStats::default();
        counted(stats, |stats| {
            timed(
                &mut Some(stats),
                |stats| &mut stats.elapsed,
                |stats| {
                    let mut bytes = Vec::new();
                    let mime =
                        self.run_writing(inputs, options, &mut bytes, stats.as_deref_mut())?;
                    Ok(Output { bytes, mime })
                },
            )
        })
    }

    /// Runs the script as [`Script::run`] does, but writes the output to
    /// `out` as it is produced instead of returning it, so a large JSON
    /// result is never held in memory as text. Returns the output's media
    /// type. When writing fails part way, `out` has received part of the
    /// output.
    fn run_writing(
        &self,
        inputs: Inputs<'_>,
        options: &RunOptions,
        out: &mut dyn std::io::Write,
        mut stats: Option<&mut RunStats>,
    ) -> Result<String, Error> {
        let leak = inputs.leak;
        let values = timed(
            &mut stats,
            |stats| &mut stats.read,
            |_| self.read_inputs(inputs, options),
        )?;
        // Writing an output that shares structure (`[acc, acc]` in a
        // `reduce`) can take far longer than building it: the run's time
        // limit, which started when its inputs were read, and cancellation
        // also cover the writer.
        let watch = values.watch.clone();
        let result = match stats.as_deref_mut() {
            Some(stats) => self.evaluate_with_stats(&values, options, stats),
            None => self.evaluate(&values, options),
        }?;
        let (mime, props) = self.output_format();
        if leak
            && options.limits.max_memory_bytes == u64::MAX
            && lina_formats::writes_as_it_goes(&mime, &props)
        {
            std::mem::forget(values);
        } else {
            drop(values);
        }
        let written = timed(
            &mut stats,
            |stats| &mut stats.write,
            |_| self.write_bounded(&result, &mime, props, options, &watch, out),
        );
        if leak {
            std::mem::forget(result);
        }
        written.map(|()| mime)
    }

    /// The media type and writer properties of the script's output.
    fn output_format(&self) -> (String, Properties) {
        match self.output() {
            Some(output) => {
                let props = self.with_resources(properties(&output.properties));
                (output.mime, props)
            }
            None => (DEFAULT_OUTPUT.to_owned(), Properties::new()),
        }
    }

    /// Writes a result in `mime` to `out`, within the output limits of
    /// `options` and the run's `watch` ([`Cap::output`]).
    pub(crate) fn write_bounded(
        &self,
        result: &Value,
        mime: &str,
        props: Properties,
        options: &RunOptions,
        watch: &lina_runtime::Watch,
        out: &mut dyn std::io::Write,
    ) -> Result<(), Error> {
        let bounds = Bounds::new(Cap::output(mime, &props, &options.limits), watch.clone());
        write_within(&bounds, props, out, |props, out| {
            self.write_output(result, mime, props, out)
        })
        .map_err(|error| match error {
            WriteError::Stopped(error) => self.runtime_error(error),
            WriteError::Format(error) => Error::output(error.to_string(), &error),
        })
    }

    /// Gathers the inputs of a run with `options`, as [`Script::run`]
    /// does, and starts the run's time limit: pass them to
    /// [`Script::evaluate`] with the same options. Inputs given as values
    /// are used as they are. Byte inputs, and streams once read to their
    /// end, are read in their formats when the script first uses them: an
    /// input the script never uses is never parsed, and a malformed one
    /// fails the run (with `LR007`, as a format error) only when its value
    /// is used. Its `.^mediaType`, `.^encoding` and `.^raw` need no
    /// parsing. Inputs with a declared type are read when the run starts,
    /// to check them first. Reading follows the JSON depth limit of
    /// `options`, and stops with `LR011` at the run's deadline and on
    /// cancellation.
    pub fn read_inputs<'a>(
        &self,
        inputs: Inputs<'a>,
        options: &RunOptions,
    ) -> Result<InputValues<'a>, Error> {
        let watch = lina_runtime::Watch::new(options);
        let mut values = HashMap::new();
        for (name, data) in inputs.inputs {
            let slot = match data {
                InputData::Value(value) => InputSlot::Value(value),
                InputData::Bytes { bytes, mime } => InputSlot::deferred(bytes, mime),
                InputData::Reader { mut reader, mime } => {
                    let bytes = self.read_to_end(&name, &mut reader, Vec::new(), &watch)?;
                    InputSlot::deferred(Cow::Owned(bytes), mime)
                }
                InputData::File { mut file, mime } => {
                    if self.parses_from_stream(&name, mime.as_deref()) {
                        InputSlot::Deferred {
                            mime,
                            state: Mutex::new(Deferred::File(file)),
                        }
                    } else {
                        let bytes = self.read_to_end(&name, &mut file, Vec::new(), &watch)?;
                        InputSlot::deferred(Cow::Owned(bytes), mime)
                    }
                }
            };
            values.insert(name, slot);
        }
        Ok(InputValues {
            script: self.clone(),
            values,
            max_json_depth: options.limits.max_json_depth,
            watch,
        })
    }

    /// `bytes` followed by the rest of the input `name` from `reader`, read
    /// in chunks between which the run's deadline and cancellation are
    /// checked.
    pub(crate) fn read_to_end(
        &self,
        name: &str,
        reader: &mut dyn Read,
        mut bytes: Vec<u8>,
        watch: &lina_runtime::Watch,
    ) -> Result<Vec<u8>, Error> {
        const CHUNK: u64 = 1 << 20;
        loop {
            watch.check().map_err(|error| self.runtime_error(error))?;
            let read = reader
                .take(CHUNK)
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    Error::format(format!("cannot read the input `{name}`: {error}"))
                })?;
            if read == 0 {
                return Ok(bytes);
            }
        }
    }

    /// The media type and reader properties of an input given as bytes. An
    /// `input` directive's media type wins over `mime`; its reader
    /// properties come before `extra`.
    fn input_format(
        &self,
        name: &str,
        mime: Option<&str>,
        extra: Properties,
    ) -> Result<(String, Properties), Error> {
        let declaration = self
            .inner
            .program
            .inputs()
            .iter()
            .find(|input| input.name == name);
        let mime = declaration
            .and_then(|input| input.mime.clone())
            .or(mime.map(str::to_owned))
            .ok_or_else(|| {
                Error::format(format!(
                    "the input `{name}` has no media type; declare it with an `input` directive"
                ))
            })?;
        let mut props = properties(
            declaration
                .map(|input| &input.properties[..])
                .unwrap_or(&[]),
        );
        if declaration.is_some_and(|input| input.ty.is_some()) {
            props.preserve_empty_xml();
        }
        for (key, value) in extra.iter() {
            props.push(key.to_owned(), value.clone());
        }
        Ok((mime, self.with_resources(props)))
    }

    /// Where the values of the input `name`, given in `mime`, come from,
    /// for its declared type: an `input` directive's media type wins.
    pub(crate) fn input_source(
        &self,
        name: &str,
        mime: Option<&str>,
    ) -> lina_runtime::contract::Source {
        let declared = self
            .inner
            .program
            .inputs()
            .iter()
            .find(|input| input.name == name)
            .and_then(|input| input.mime.clone());
        match declared.as_deref().or(mime) {
            Some(mime) => crate::formats::input_source(mime),
            None => lina_runtime::contract::Source::Typed,
        }
    }

    /// Whether an input given as a file is parsed from it: in a format
    /// that reads from a stream, by a script that does not read `.^raw`,
    /// which needs the bytes.
    fn parses_from_stream(&self, name: &str, mime: Option<&str>) -> bool {
        !self.inner.program.reads_metadata()
            && self
                .input_format(name, mime, Properties::new())
                .is_ok_and(|(mime, _)| {
                    lina_formats::resolve_mime(&mime)
                        .is_some_and(|info| info.format == lina_formats::Format::Json)
                })
    }

    /// Reads an input from a file as [`Script::read_input`] reads its
    /// bytes; only for the inputs [`Script::parses_from_stream`] accepts.
    fn read_input_from(
        &self,
        name: &str,
        reader: &mut dyn Read,
        mime: Option<&str>,
        max_json_depth: usize,
        watch: &lina_runtime::Watch,
    ) -> Result<Value, Error> {
        let (mime, mut props) = self.input_format(name, mime, Properties::new())?;
        props.set_max_depth(max_json_depth);
        let bounds = Bounds::new(Cap::Output(u64::MAX), watch.clone());
        props.set_watch(bounds.clone());
        let value = lina_formats::read_input_from(&mime, reader, &props)
            .unwrap_or_else(|| Err(lina_formats::FormatError::new("not a streamed format")))
            .map_err(|error| match bounds.stopped() {
                Some(stopped) => self.runtime_error(stopped),
                None => Error::input(
                    name,
                    lina_formats::input_error_message(&mime, name, &error),
                    &error,
                ),
            })?;
        Ok(match lina_formats::input_schema(&mime, &props) {
            Ok(schema) => attach_schema(value, schema),
            Err(_) => value,
        })
    }

    /// The metadata of an input that needs no parsing: `raw` (when the
    /// script reads metadata), `encoding` and `mediaType`.
    fn input_schema(&self, name: &str, bytes: &[u8], mime: Option<&str>) -> Option<Object> {
        let (mime, props) = self.input_format(name, mime, Properties::new()).ok()?;
        let schema = lina_formats::input_schema(&mime, &props).ok()?;
        if !self.inner.program.reads_metadata() {
            return Some(schema);
        }
        let mut entries = vec![(lina_value::Key::new("raw"), Value::Binary(Arc::from(bytes)))];
        entries.extend(schema.into_entries());
        Some(Object::from_entries(entries))
    }

    /// Reads an input given as bytes. An `input` directive's media type wins
    /// over `mime`; its reader properties come before `extra`. The reader
    /// stops with `LR011` when `watch` fires.
    pub(crate) fn read_input(
        &self,
        name: &str,
        bytes: &[u8],
        mime: Option<&str>,
        extra: Properties,
        max_json_depth: usize,
        watch: &lina_runtime::Watch,
    ) -> Result<Value, Error> {
        let (mime, mut props) = self.input_format(name, mime, extra)?;
        props.set_max_depth(max_json_depth);
        let bounds = Bounds::new(Cap::Output(u64::MAX), watch.clone());
        props.set_watch(bounds.clone());
        let value = lina_formats::read_input(&mime, bytes, &props).map_err(|error| match bounds
            .stopped()
        {
            Some(stopped) => self.runtime_error(stopped),
            None => Error::input(
                name,
                lina_formats::input_error_message(&mime, name, &error),
                &error,
            ),
        })?;
        let value = match lina_formats::input_schema(&mime, &props) {
            Ok(schema) => attach_schema(value, schema),
            Err(_) => value,
        };
        // `.^raw` shows the bytes; keep them only for a script that can look.
        Ok(if self.inner.program.reads_metadata() {
            value.with_raw(Arc::from(bytes))
        } else {
            value
        })
    }

    /// Writes the result in the output format. `application/lina` output
    /// lists the namespaces the script declares in a header.
    pub(crate) fn write_output(
        &self,
        result: &Value,
        mime: &str,
        props: &Properties,
        out: &mut dyn std::io::Write,
    ) -> lina_formats::Result<()> {
        let namespaces = self.inner.program.declared_namespaces();
        let is_lina_format = lina_formats::resolve_mime(mime)
            .is_some_and(|info| info.format == lina_formats::Format::Lina);
        if is_lina_format && !namespaces.is_empty() {
            let declared: Vec<(&str, &str)> = namespaces
                .iter()
                .map(|namespace| (&*namespace.prefix, &*namespace.uri))
                .collect();
            let bytes = lina_formats::literal::write_script_output(result, props, &declared)?;
            return out.write_all(&bytes).map_err(|error| {
                lina_formats::FormatError::new(format!("cannot write the output: {error}"))
            });
        }
        lina_formats::write_to(result, mime, props, out)
    }
}

/// The inputs of a run, from [`Script::read_inputs`]: values, and byte
/// inputs that are read in their formats when the run first uses them.
/// Pass them to [`Script::evaluate`].
pub struct InputValues<'a> {
    script: Script,
    values: HashMap<String, InputSlot<'a>>,
    /// The JSON reader's depth limit for the inputs read later.
    max_json_depth: usize,
    /// The run's deadline, from when the inputs were read, and its
    /// cancellation: they stop the readers too.
    pub(crate) watch: lina_runtime::Watch,
}

enum InputSlot<'a> {
    Value(Value),
    Deferred {
        mime: Option<String>,
        state: Mutex<Deferred<'a>>,
    },
}

enum Deferred<'a> {
    Unread(Cow<'a, [u8]>),
    /// A file, parsed from the stream when first used.
    File(std::fs::File),
    Read(Value),
    /// The input cannot be read; its metadata that needs no parsing stays
    /// available.
    Failed {
        error: Error,
        schema: Option<Object>,
    },
}

impl<'a> InputSlot<'a> {
    fn deferred(bytes: Cow<'a, [u8]>, mime: Option<String>) -> InputSlot<'a> {
        InputSlot::Deferred {
            mime,
            state: Mutex::new(Deferred::Unread(bytes)),
        }
    }
}

impl InputValues<'_> {
    /// The value of an input, read now if it was not read yet. `None`
    /// when there is no such input.
    pub fn get(&self, name: &str) -> Option<Result<Value, Error>> {
        Some(match self.values.get(name)? {
            InputSlot::Value(value) => Ok(value.clone()),
            InputSlot::Deferred { mime, state } => {
                let mut state = state.lock().unwrap_or_else(|poison| poison.into_inner());
                let (depth, watch) = (self.max_json_depth, &self.watch);
                if let Deferred::File(file) = &mut *state {
                    let mime = mime.as_deref();
                    *state = match self.script.read_input_from(name, file, mime, depth, watch) {
                        Ok(value) => Deferred::Read(value),
                        Err(error) => Deferred::Failed {
                            schema: self.script.input_schema(name, &[], mime),
                            error,
                        },
                    };
                }
                if let Deferred::Unread(bytes) = &*state {
                    let mime = mime.as_deref();
                    let read =
                        self.script
                            .read_input(name, bytes, mime, Properties::new(), depth, watch);
                    *state = match read {
                        // The bytes are not needed once read.
                        Ok(value) => Deferred::Read(value),
                        // Stopped by the deadline or cancellation: the
                        // bytes stay, unread.
                        Err(error) if matches!(error.kind, ErrorClass::Runtime(_)) => {
                            return Some(Err(error));
                        }
                        Err(error) => Deferred::Failed {
                            schema: self.script.input_schema(name, bytes, mime),
                            error,
                        },
                    };
                }
                match &*state {
                    Deferred::Read(value) => Ok(value.clone()),
                    Deferred::Failed { error, .. } => Err(error.clone()),
                    Deferred::Unread(_) | Deferred::File(_) => unreachable!("read above"),
                }
            }
        })
    }

    /// Whether there is an input of this name.
    pub fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// The names of the inputs.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// Adds an input that is already a value, or replaces one.
    pub fn insert(&mut self, name: impl Into<String>, value: Value) {
        self.values.insert(name.into(), InputSlot::Value(value));
    }

    /// Reads every input now and returns their values.
    pub fn into_values(self) -> Result<HashMap<String, Value>, Error> {
        let mut values = HashMap::with_capacity(self.values.len());
        for name in self.values.keys() {
            if let Some(value) = self.get(name) {
                values.insert(name.clone(), value?);
            }
        }
        Ok(values)
    }
}

impl lina_runtime::InputSource for InputValues<'_> {
    fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn input(&self, name: &str) -> Option<lina_runtime::Result<Value>> {
        self.get(name).map(|read| {
            read.map_err(|error| match error.kind {
                // The deadline or a cancellation stopped the reader: the
                // run ends with it.
                ErrorClass::Runtime(kind) => RuntimeError::new(kind, error.message),
                _ => RuntimeError::new(ErrorKind::Format, error.message)
                    // `Script::runtime_error` turns it back into the
                    // format error the input gives when read before the run.
                    .with_kind_label(lina_runtime::kind::INPUT_READ_FAILED)
                    .with_data_path(error.data_path),
            })
        })
    }

    fn deadline(&self) -> Option<std::time::Instant> {
        self.watch.deadline
    }

    fn conform(
        &self,
        name: &str,
        ty: &lina_value::Type,
    ) -> Option<Result<(), lina_runtime::ConformError>> {
        use lina_runtime::ConformError;
        let InputSlot::Deferred { mime, state } = self.values.get(name)? else {
            // A value from the host must have the declared type.
            let value = self.get(name)?.ok()?;
            return Some(
                lina_runtime::contract::validate(&value, ty).map_err(ConformError::Violation),
            );
        };
        let value = match lina_runtime::InputSource::input(self, name)? {
            Ok(value) => value,
            Err(error) => return Some(Err(ConformError::Read(error))),
        };
        let source = self.script.input_source(name, mime.as_deref());
        Some(
            match lina_runtime::contract::conform(
                &value,
                ty,
                source,
                Some(crate::formats::input_source),
            ) {
                Ok(converted) => {
                    let mut state = state.lock().unwrap_or_else(|poison| poison.into_inner());
                    *state = Deferred::Read(converted);
                    Ok(())
                }
                Err(violation) => Err(ConformError::Violation(violation)),
            },
        )
    }

    fn input_schema(&self, name: &str) -> Option<Object> {
        let InputSlot::Deferred { mime, state } = self.values.get(name)? else {
            return None;
        };
        let state = state.lock().unwrap_or_else(|poison| poison.into_inner());
        match &*state {
            Deferred::Unread(bytes) => self.script.input_schema(name, bytes, mime.as_deref()),
            // Only scripts that do not read `.^raw` keep a file unread.
            Deferred::File(_) => self.script.input_schema(name, &[], mime.as_deref()),
            Deferred::Read(_) => None,
            Deferred::Failed { schema, .. } => schema.clone(),
        }
    }
}

/// Adds the input schema (encoding, media type) to a value's metadata. The
/// schema comes first and the value's own metadata keys
/// follow and win.
fn attach_schema(value: Value, schema: Object) -> Value {
    let own = value.metadata().cloned();
    let mut entries = schema.into_entries();
    if let Some(own) = own {
        for (key, item) in own.iter() {
            entries.retain(|(existing, _)| existing.name != key.name);
            entries.push((key.clone(), item.clone()));
        }
    }
    value.with_metadata(Object::from_entries(entries))
}

/// Receives `log` output: the level, the prefix and the logged value's
/// text ([`log_text`]).
pub type LogCallback = Arc<dyn Fn(LogLevel, &str, &str) + Send + Sync>;

/// The privileges a [`StandardHost`] grants, by name
/// ([`Privilege`](lina_runtime::Privilege)). By default it grants
/// `Resource`, `Execution` and `Properties`, and not `Environment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Privileges {
    pub environment: bool,
    pub resource: bool,
    pub execution: bool,
    pub properties: bool,
}

impl Default for Privileges {
    fn default() -> Privileges {
        Privileges {
            environment: false,
            resource: true,
            execution: true,
            properties: true,
        }
    }
}

impl Privileges {
    pub fn all() -> Privileges {
        Privileges {
            environment: true,
            resource: true,
            execution: true,
            properties: true,
        }
    }

    pub fn none() -> Privileges {
        Privileges {
            environment: false,
            resource: false,
            execution: false,
            properties: false,
        }
    }

    /// The privileges a comma-separated list names (`Environment,Resource`),
    /// as `lina run --privileges` takes them: names match ignoring ASCII
    /// case; names that are no privilege grant nothing.
    pub fn parse(list: &str) -> Privileges {
        let mut granted = Privileges::none();
        for name in list.split(',') {
            match lina_runtime::Privilege::from_name(name) {
                Some(lina_runtime::Privilege::Environment) => granted.environment = true,
                Some(lina_runtime::Privilege::Resource) => granted.resource = true,
                Some(lina_runtime::Privilege::Execution) => granted.execution = true,
                Some(lina_runtime::Privilege::Properties) => granted.properties = true,
                None => {}
            }
        }
        granted
    }

    pub fn grants(&self, privilege: lina_runtime::Privilege) -> bool {
        match privilege {
            lina_runtime::Privilege::Environment => self.environment,
            lina_runtime::Privilege::Resource => self.resource,
            lina_runtime::Privilege::Execution => self.execution,
            lina_runtime::Privilege::Properties => self.properties,
        }
    }
}

/// The most characters shown of a logged value that has no Lina text.
const LOG_PREVIEW_CHARS: usize = 1000;

/// The text of a logged value: the value in the `application/lina`
/// format. It is a string, written within the run's string size limit,
/// deadline and cancellation, as `write` writes: a value whose parts are
/// shared (`[acc, acc]` built in a `reduce`) can be exponentially larger as
/// text than in memory. The error (`LR010`, `LR011`) ends the run. A value
/// that has no Lina text, a function or a value nested more than 1000
/// levels deep, is shown as error messages show values, cut to 1000
/// characters.
pub fn log_text(
    value: &Value,
    limits: &lina_runtime::Limits,
    watch: &lina_runtime::Watch,
) -> lina_runtime::Result<String> {
    match write_string(value, "application/lina", Properties::new(), limits, watch)? {
        Some(text) => Ok(text),
        None => Ok(lina_formats::literal::error_text(value, LOG_PREVIEW_CHARS)),
    }
}

/// `value` written in `mime` as a string within `limits` and `watch`, or
/// `None` when the writer cannot write it.
fn write_string(
    value: &Value,
    mime: &str,
    props: Properties,
    limits: &lina_runtime::Limits,
    watch: &lina_runtime::Watch,
) -> lina_runtime::Result<Option<String>> {
    let bounds = Bounds::new(Cap::String(limits.max_string_bytes), watch.clone());
    let mut bytes = Vec::new();
    match write_within(&bounds, props, &mut bytes, |props, out| {
        lina_formats::write_to(value, mime, props, out)
    }) {
        Ok(()) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(WriteError::Stopped(error)) => Err(error),
        Err(WriteError::Format(_)) => Ok(None),
    }
}

/// A logged value as one line of JSON, without the line break:
/// `{"event":"log","level":"info","prefix":"…","value":…}`, written within
/// the run's limits as [`log_text`] is. The value is written as JSON; one
/// that has no JSON form (a function) is given as its [`log_text`].
pub fn log_json_line(
    level: LogLevel,
    prefix: &str,
    value: &Value,
    limits: &lina_runtime::Limits,
    watch: &lina_runtime::Watch,
) -> lina_runtime::Result<String> {
    let level = match level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warn",
        LogLevel::Error => "error",
    };
    let line = |value: Value| {
        let entry = Object::from_entries(vec![
            (lina_value::Key::new("event"), Value::string("log")),
            (lina_value::Key::new("level"), Value::string(level)),
            (lina_value::Key::new("prefix"), Value::string(prefix)),
            (lina_value::Key::new("value"), value),
        ]);
        let mut props = Properties::new();
        props.push("indent", Value::Bool(false));
        write_string(
            &Value::Object(entry),
            "application/json",
            props,
            limits,
            watch,
        )
    };
    match line(value.clone())? {
        Some(line) => Ok(line),
        None => Ok(line(Value::string(log_text(value, limits, watch)?))?.unwrap_or_default()),
    }
}

/// Where `log` output goes.
#[derive(Clone)]
pub enum LogSink {
    /// Discard log output.
    None,
    /// Write `prefix - value` lines to standard error.
    Stderr,
    /// Write one JSON object per logged value to standard error (see
    /// [`log_json_line`]).
    StderrJson,
    /// Collect `(level, prefix, text)` in memory, for tests and hosts; the
    /// text is the value's [`log_text`].
    Memory(Arc<Mutex<Vec<(LogLevel, String, String)>>>),
    /// Call a host function for every logged value.
    Callback(LogCallback),
}

/// The standard host: data formats through `lina-formats`, logging to a
/// sink, `p(name)` and `props()` from a property map, `eval`/`run` of
/// in-memory scripts. It
/// grants no network access, environment access only with the
/// `Environment` privilege, and reads files only through
/// `readUrl("classpath://…")` under [`Self::classpath`] and
/// `readUrl("file:…")` under [`Self::file_root`].
#[derive(Clone)]
pub struct StandardHost {
    pub log: LogSink,
    pub properties: HashMap<String, String>,
    /// Whether `lina::Runtime::eval` and `run` may compile and run other
    /// scripts. Allowed by default; the
    /// scripts see only the files they are given and the same capabilities
    /// as their caller, and share its limits. Embedders that run untrusted
    /// scripts may turn it off.
    pub allow_scripts: bool,
    /// Directories `readUrl("classpath://a/b.json")` reads `a/b.json` from,
    /// the first that has it, as `lina run` reads them from `--path`.
    /// Empty by default: no file access. [`StandardHost::with_classpath_of`]
    /// sets the module roots of a script's engine.
    pub classpath: Vec<std::path::PathBuf>,
    /// In-memory files `readUrl("classpath://…")` reads when no directory
    /// of [`Self::classpath`] has the file, by path (`a/b.json`): the
    /// classpath of an engine without a file system
    /// ([`crate::Engine::with_classpath_files`]).
    pub classpath_files: Arc<HashMap<String, Arc<[u8]>>>,
    /// The directory `readUrl("file:…")` may read under. `None` by
    /// default: `file:` URLs are refused. A relative path is resolved
    /// against it; every path is read inside it by the rules of
    /// `crate::sandbox` (no `..` out of it, only relative links that stay
    /// inside it, only regular files).
    pub file_root: Option<std::path::PathBuf>,
    /// What scripts may ask for, by privilege name: a call that needs a
    /// privilege not granted fails with `LR009`, which names the privilege.
    pub privileges: Privileges,
}

impl Default for StandardHost {
    fn default() -> StandardHost {
        StandardHost {
            log: LogSink::Stderr,
            properties: HashMap::new(),
            allow_scripts: true,
            classpath: Vec::new(),
            classpath_files: Arc::default(),
            file_root: None,
            privileges: Privileges::default(),
        }
    }
}

impl StandardHost {
    /// The host with the classpath of `script`'s engine: its module roots
    /// and in-memory classpath files. Every embedding host reads
    /// `readUrl("classpath://…")` from the module roots its API takes, as
    /// `lina run` reads it from `--path`.
    pub fn with_classpath_of(mut self, script: &Script) -> StandardHost {
        let classpath = script.classpath();
        self.classpath = classpath.roots.clone();
        self.classpath_files = classpath.files.clone();
        self
    }

    /// Reader or writer properties from a `read`, `readUrl` or `write`
    /// call within the run's limits, with the classpath as the place
    /// resources are loaded from.
    fn host_properties_within(
        &self,
        properties: &Object,
        limits: &lina_runtime::Limits,
    ) -> Properties {
        let mut props = self.classpath_properties(properties);
        props.set_max_depth(limits.max_json_depth);
        props
    }

    /// Reads the content of `read` and `readUrl` as an input is read: within
    /// the run's JSON nesting limit, and stopped by its watch (memory
    /// limit, deadline, cancellation) as the reader goes.
    fn read_within(
        &self,
        properties: &Object,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
        read: impl FnOnce(&Properties) -> lina_formats::Result<Value>,
    ) -> Result<Value, ReadError> {
        let mut props = self.host_properties_within(properties, limits);
        let bounds = Bounds::new(Cap::Output(u64::MAX), watch.clone());
        props.set_watch(bounds.clone());
        read(&props).map_err(|error| match bounds.stopped() {
            Some(stopped) => ReadError::Stopped(stopped),
            None => ReadError::Format(error),
        })
    }

    /// The properties with the classpath as their resource loader. The
    /// classpath is a resource: without the `Resource` privilege a script
    /// reads none of it, also not through a schema property of `read` or
    /// `write` (`schemaPath`), whose errors would show the file's text.
    fn classpath_properties(&self, properties: &Object) -> Properties {
        let props = object_properties(properties);
        if Host::check_privilege(self, lina_runtime::Privilege::Resource).is_err() {
            return props;
        }
        props.with_loader(Arc::new(crate::Classpath {
            roots: self.classpath.clone(),
            files: self.classpath_files.clone(),
        }))
    }

    /// The file a `file:` URL names inside [`StandardHost::file_root`]
    /// (`file:///abs/path`, `file://localhost/abs/path`, `file:/abs/path`
    /// or `file:relative/path`, percent-decoded), and its bytes, read
    /// within the root ([`crate::sandbox`]). `Err` explains a refusal.
    fn sandboxed_file(
        &self,
        url: &str,
        watch: &lina_runtime::Watch,
    ) -> Result<(std::path::PathBuf, Vec<u8>), RuntimeError> {
        let denied = |why: &str| {
            RuntimeError::new(
                ErrorKind::Permission,
                format!("reading `{url}` is not allowed: {why}"),
            )
        };
        let Some(root) = &self.file_root else {
            return Err(denied("the host grants no file access"));
        };
        let rest = url
            .get(5..)
            .filter(|_| {
                url.get(..5)
                    .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
            })
            .ok_or_else(|| denied("not a file URL"))?;
        let path = match rest.strip_prefix("//") {
            Some(authority) => {
                let (host, path) =
                    authority.split_at(authority.find('/').unwrap_or(authority.len()));
                if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                    return Err(denied("only local files can be read"));
                }
                path
            }
            None => rest,
        };
        let decoded = percent_decode(path).ok_or_else(|| denied("the path is not valid UTF-8"))?;
        let root =
            std::path::absolute(root).map_err(|_| denied("the file root is not a directory"))?;
        let dirs = [root];
        let outside = || denied("the file is outside the allowed directory");
        let (dir, relative) =
            sandbox::locate(&dirs, &dirs[0].join(&decoded)).ok_or_else(outside)?;
        let missing = || {
            RuntimeError::new(
                ErrorKind::Resource,
                format!("cannot find the file `{decoded}`"),
            )
        };
        let mut stopped = None;
        let read = sandbox::read_checked(dir, &relative, None, &mut checking(watch, &mut stopped));
        if let Some(stopped) = stopped {
            return Err(stopped);
        }
        match read {
            Ok(bytes) => Ok((relative, bytes)),
            Err(Denied::Outside) => Err(outside()),
            Err(Denied::Missing | Denied::TooLarge(_)) => Err(missing()),
            Err(Denied::Unreadable(error)) => Err(unreadable(url, &error)),
        }
    }

    /// The bytes of the file a `classpath://` URL names, and its path:
    /// from the first classpath directory that has it, else from the
    /// in-memory classpath files. A path with `..`, a root or a prefix, or
    /// one that leads out of its directory through a link, is refused.
    fn classpath_file(
        &self,
        url: &str,
        watch: &lina_runtime::Watch,
    ) -> Result<(std::path::PathBuf, Vec<u8>), RuntimeError> {
        let path = url
            .strip_prefix("classpath://")
            .or_else(|| url.strip_prefix("classpath:"))
            .unwrap_or(url)
            .trim_start_matches('/');
        let refused = || {
            RuntimeError::new(
                ErrorKind::Permission,
                format!("reading `{url}` is not allowed: the path leaves the classpath"),
            )
        };
        let relative = std::path::Path::new(path);
        if !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(refused());
        }
        let missing = || {
            RuntimeError::new(
                ErrorKind::Resource,
                format!("cannot find the resource `{path}`"),
            )
        };
        if path.is_empty() {
            return Err(missing());
        }
        for root in &self.classpath {
            let mut stopped = None;
            let read =
                sandbox::read_checked(root, relative, None, &mut checking(watch, &mut stopped));
            if let Some(stopped) = stopped {
                return Err(stopped);
            }
            match read {
                Ok(bytes) => return Ok((relative.to_path_buf(), bytes)),
                Err(Denied::Missing | Denied::TooLarge(_)) => continue,
                Err(Denied::Outside) => return Err(refused()),
                Err(Denied::Unreadable(error)) => return Err(unreadable(url, &error)),
            }
        }
        let bytes = self
            .classpath_files
            .get(path.replace('\\', "/").as_str())
            .ok_or_else(missing)?;
        Ok((relative.to_path_buf(), bytes.to_vec()))
    }
}

/// The check [`sandbox::read_checked`] calls as `readUrl` reads a file:
/// the run's watch, whose error it keeps in `stopped`.
fn checking<'w>(
    watch: &'w lina_runtime::Watch,
    stopped: &'w mut Option<RuntimeError>,
) -> impl FnMut() -> std::io::Result<()> + 'w {
    move || {
        watch.check().map_err(|error| {
            let message = error.message.clone();
            *stopped = Some(error);
            std::io::Error::other(message)
        })
    }
}

/// A file `readUrl` found but cannot read.
fn unreadable(url: &str, error: &std::io::Error) -> RuntimeError {
    RuntimeError::new(ErrorKind::Resource, format!("cannot read `{url}`: {error}"))
}

/// `%XX` escapes decoded; `None` when the result is not UTF-8 or an
/// escape is malformed.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            let hex = text.get(index.saturating_add(1)..index.saturating_add(3))?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index = index.saturating_add(3);
        } else {
            out.push(byte);
            index = index.saturating_add(1);
        }
    }
    String::from_utf8(out).ok()
}

fn format_error(error: lina_formats::FormatError) -> RuntimeError {
    RuntimeError::new(ErrorKind::Format, error.to_string())
}

/// How `read` or `readUrl` failed.
enum ReadError {
    /// The run's watch stopped the reader: `LR010` or `LR011`.
    Stopped(RuntimeError),
    /// The reader failed.
    Format(lina_formats::FormatError),
}

impl ReadError {
    fn into_runtime(self) -> RuntimeError {
        match self {
            ReadError::Stopped(error) => error,
            ReadError::Format(error) => format_error(error),
        }
    }
}

impl Host for StandardHost {
    fn check_privilege(&self, privilege: lina_runtime::Privilege) -> lina_runtime::Result<()> {
        if self.privileges.grants(privilege) {
            Ok(())
        } else {
            Err(privilege.denied())
        }
    }

    fn env_var(&self, name: &str) -> lina_runtime::Result<Option<String>> {
        self.check_privilege(lina_runtime::Privilege::Environment)?;
        Ok(std::env::var(name).ok())
    }

    fn env_vars(&self) -> lina_runtime::Result<Vec<(String, String)>> {
        self.check_privilege(lina_runtime::Privilege::Environment)?;
        let mut variables: Vec<(String, String)> = std::env::vars().collect();
        variables.sort();
        Ok(variables)
    }

    fn read(
        &self,
        content: &Value,
        mime: &str,
        properties: &Object,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        // The format is checked before the content.
        lina_formats::check_mime(mime).map_err(format_error)?;
        let result = match content.plain() {
            Value::String(text) => self.read_within(properties, limits, watch, |props| {
                lina_formats::read_text(mime, text, props)
            }),
            Value::Binary(bytes) => self.read_within(properties, limits, watch, |props| {
                lina_formats::read(mime, bytes, props)
            }),
            other => {
                return Err(RuntimeError::type_error(format!(
                    "`read` expects a String or a Binary, got {}",
                    lina_runtime::message::described(other)
                )));
            }
        };
        result.map_err(|error| match (error, content.plain()) {
            // The message names the text and the format first.
            (ReadError::Format(error), Value::String(text)) => RuntimeError::new(
                ErrorKind::Format,
                format!(
                    "cannot read `{}` as {}: {error}",
                    lina_runtime::message::cut(text),
                    lina_formats::format_name(mime)
                ),
            ),
            (error, _) => error.into_runtime(),
        })
    }

    fn write(
        &self,
        value: &Value,
        mime: &str,
        properties: &Object,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        // The text is a string: it stops at the string size limit.
        let bounds = Bounds::new(Cap::String(limits.max_string_bytes), watch.clone());
        let mut bytes = Vec::new();
        let props = self.host_properties_within(properties, limits);
        let binary = lina_formats::writes_binary(mime, &props).map_err(format_error)?;
        write_within(&bounds, props, &mut bytes, |props, out| {
            lina_formats::write_to(value, mime, props, out)
        })
        .map_err(|error| match error {
            WriteError::Stopped(error) => error,
            WriteError::Format(error) => format_error(error),
        })?;
        if binary {
            return Ok(Value::binary(bytes));
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Value::string(text)),
            Err(error) => Ok(Value::binary(error.into_bytes())),
        }
    }

    fn read_url(
        &self,
        url: &str,
        mime: Option<&str>,
        properties: &Object,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        let denied = || {
            RuntimeError::new(
                ErrorKind::Permission,
                format!("reading `{url}` is not allowed"),
            )
        };
        let (file, bytes) = if url
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        {
            self.sandboxed_file(url, watch)?
        } else {
            if (self.classpath.is_empty() && self.classpath_files.is_empty())
                || !url.starts_with("classpath:")
            {
                return Err(denied());
            }
            self.classpath_file(url, watch)?
        };
        let mime = mime
            .or_else(|| {
                file.extension()
                    .and_then(|extension| extension.to_str())
                    .and_then(mime_for_extension)
            })
            .unwrap_or("text/plain");
        self.read_within(properties, limits, watch, |props| {
            lina_formats::read(mime, &bytes, props)
        })
        .map_err(ReadError::into_runtime)
    }

    fn log(
        &self,
        level: LogLevel,
        prefix: &str,
        value: &Value,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<()> {
        match &self.log {
            LogSink::None => {}
            LogSink::Callback(callback) => {
                callback(level, prefix, &log_text(value, limits, watch)?)
            }
            LogSink::Stderr => {
                let text = log_text(value, limits, watch)?;
                let mut stderr = std::io::stderr().lock();
                let _ = if prefix.is_empty() {
                    writeln!(stderr, "{text}")
                } else {
                    writeln!(stderr, "{prefix} - {text}")
                };
            }
            LogSink::StderrJson => {
                let line = log_json_line(level, prefix, value, limits, watch)?;
                let _ = writeln!(std::io::stderr().lock(), "{line}");
            }
            LogSink::Memory(entries) => {
                let text = log_text(value, limits, watch)?;
                if let Ok(mut entries) = entries.lock() {
                    entries.push((level, prefix.to_owned(), text));
                }
            }
        }
        Ok(())
    }

    fn property(&self, name: &str) -> Option<String> {
        self.properties.get(name).cloned()
    }

    fn properties(&self) -> Vec<(String, String)> {
        let mut properties: Vec<(String, String)> = self
            .properties
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        properties.sort();
        properties
    }

    fn data_formats(&self) -> Vec<Value> {
        crate::formats::descriptors()
    }

    fn run_script(
        &self,
        request: &mut lina_runtime::ScriptRequest<'_>,
    ) -> lina_runtime::Result<lina_runtime::ScriptOutcome> {
        if !self.allow_scripts {
            let what = if request.write_output { "run" } else { "eval" };
            return Err(RuntimeError::new(
                ErrorKind::Permission,
                format!("running scripts with `{what}` is not allowed by the host"),
            ));
        }
        crate::nested::run_script(request)
    }
}
