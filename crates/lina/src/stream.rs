//! Record streaming: running a pipeline over `payload` one record at a
//! time, so memory stays flat however large the payload is.
//!
//! A script streams when its body is a pipeline over `payload`:
//!
//! - a head that selects an array: `payload` (a JSON array, NDJSON, CSV),
//!   `payload.a.b` (the JSON array at that path of objects) or
//!   `payload.a.*b` (the XML elements `b` in the first `a`);
//! - any number of `map`, `filter` and `flatMap` stages, whose functions
//!   may use the item's index (`$$`);
//! - optionally one terminal that reduces the items: `sizeOf`, `sum`,
//!   `avg`, `isEmpty`, `[0]`, `reduce`, `contains`, `joinBy`, `find`,
//!   `maxBy`, `minBy`, and from `lina::core::Arrays` `sumBy`, `countBy`,
//!   `firstWith`, `some` and `every`;
//! - for XML output, the body `{root: {record: pipeline}}`.
//!
//! Nothing else in the script may refer to `payload`. The plan compiles
//! the script a second time with the body replaced by the list of the
//! stage functions and the terminal's argument, evaluates that once per
//! run, and then feeds every record through
//! [`lina_runtime::stream::Stage`]s into a [`lina_runtime::stream::Fold`]
//! or a [`lina_formats::RecordWriter`]. Stages and folds do for each item
//! exactly what the builtins do for each item of an array, in the same
//! order and with the same indexes, and the record writer writes the bytes
//! the whole array would give, so a streamed run writes the output of the
//! materialized run. Two differences remain: an error in a later record
//! leaves the output of the earlier records written, and calls with side
//! effects (`log`, `random`) in different stages interleave per record
//! instead of per stage.
//!
//! The bytes read before the first record are kept. When the document has
//! no record at the head's path (it is not an array there, the path is
//! missing, or the document is malformed before the first record), the
//! run reads the rest and runs the script on the whole document instead,
//! which gives the materialized result or error by construction.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::Arc;

use lina_formats::{Format, Properties, RecordWriter};
use lina_runtime::stream::{Fold, FoldKind, Session, Stage, StageKind};
use lina_runtime::{ErrorKind, RunOptions, RuntimeError, Watch};
use lina_tree::{
    ArrayItem, Directive, Expr, ExprKind, KeyName, ObjectMember, Selector, SelectorModifier, Span,
};
use lina_value::{Number, Value};

use crate::bounds::{Bounded, Bounds, Cap};
use crate::io::{DEFAULT_OUTPUT, properties};
use crate::{Error, InputSource, Script, ScriptInner};

/// The records between two checks of the deadline and cancellation in the
/// streaming loop.
const CHECK_RECORDS: usize = 64;

/// What a streamed pipeline produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminal {
    /// The pipeline's items, written as a top-level array.
    Records,
    /// The items as repeated `record` elements in one `root` element:
    /// the body `{root: {record: pipeline}}` with XML output.
    XmlRecords { root: String, record: String },
    /// A function that reduces the items to one value.
    Fold(FoldKind),
}

impl Terminal {
    pub fn name(&self) -> &'static str {
        match self {
            Terminal::Records => "records",
            Terminal::XmlRecords { .. } => "xml records",
            Terminal::Fold(kind) => kind.name(),
        }
    }
}

/// How a script was run on a payload stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Record by record.
    Streamed,
    /// On the whole document.
    Materialized,
}

/// How a script runs over a streamed payload.
#[derive(Clone)]
pub struct StreamPlan {
    core: Arc<PlanCore>,
    /// The script itself, for documents that do not stream.
    full: Script,
}

/// A plan without its script, which the script caches.
pub(crate) struct PlanCore {
    /// The names the head selects below `payload`.
    path: Vec<String>,
    /// Whether the head's last selector is `.*name`.
    multi: bool,
    stages: Vec<(StageKind, Span)>,
    stage_names: Vec<&'static str>,
    terminal: Terminal,
    terminal_span: Span,
    /// The script with the body replaced by `[stage functions…, argument]`.
    functions: Script,
    /// The payload's declared media type and reader properties.
    input_mime: Option<String>,
    input_properties: Vec<(String, Value)>,
    output_mime: String,
    output_properties: Vec<(String, Value)>,
    /// The declared type of each record, from the payload's declared
    /// type (see [`record_contract`]).
    record_contract: Option<RecordContract>,
}

impl std::fmt::Debug for StreamPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamPlan")
            .field("path", &self.core.path)
            .field("stages", &self.core.stage_names)
            .field("terminal", &self.core.terminal)
            .field("output", &self.core.output_mime)
            .finish_non_exhaustive()
    }
}

impl StreamPlan {
    /// The stages, in order: `map`, `filter` or `flatMap`.
    pub fn stages(&self) -> &[&'static str] {
        &self.core.stage_names
    }

    pub fn terminal(&self) -> &Terminal {
        &self.core.terminal
    }

    /// The head as written: `payload`, `payload.items`, `payload.a.*b`.
    pub fn head(&self) -> String {
        let mut head = "payload".to_owned();
        for (index, name) in self.core.path.iter().enumerate() {
            head.push('.');
            if self.core.multi && index + 1 == self.core.path.len() {
                head.push('*');
            }
            head.push_str(name);
        }
        head
    }

    /// The output media type.
    pub fn output_mime(&self) -> &str {
        &self.core.output_mime
    }

    /// The payload's media type: the declared one, else `mime`.
    pub fn input_mime<'a>(&'a self, mime: Option<&'a str>) -> Option<&'a str> {
        self.core.input_mime.as_deref().or(mime)
    }

    /// Whether a payload of this media type streams with this head: a
    /// JSON array (at the head's path), NDJSON or CSV with the head
    /// `payload`, or XML with a head ending in `.*name`.
    pub fn accepts(&self, mime: Option<&str>) -> bool {
        self.input_mime(mime).is_some_and(|mime| {
            lina_formats::streams_at(mime, self.core.path.len(), self.core.multi)
        })
    }

    /// As [`StreamPlan::accepts`]; `prefix` is no longer needed, because a
    /// document that does not stream is run as a whole.
    pub fn accepts_payload(&self, mime: Option<&str>, _prefix: &[u8]) -> bool {
        self.accepts(mime)
    }

    /// Runs the script on the payload read from `reader` and writes the
    /// output to `out`, record by record when the document streams, else
    /// on the whole document. `inputs` are the script's other inputs. The
    /// output stops at the output size limit, having written the bytes
    /// before the one that crossed it, and at the run's deadline.
    pub fn run(
        &self,
        mime: Option<&str>,
        reader: impl Read,
        inputs: &dyn InputSource,
        mut out: impl Write,
        options: &RunOptions,
    ) -> Result<Route, Error> {
        let _run = crate::memory::enter_run(options)?;
        // The time limit started when the other inputs were read.
        let watch = Watch::new(options).until(inputs.deadline());
        let bounds = Bounds::new(Cap::Output(options.limits.max_output_bytes), watch.clone());
        let mut bounded = Bounded::new(&mut out, bounds);
        let routed = self.route(mime, reader, inputs, &mut bounded, options, &watch);
        // Writing stopped at a limit: the run fails with that limit's error,
        // not with the writer's.
        if let Some(error) = bounded.stopped() {
            return Err(self.full.runtime_error(error));
        }
        routed
    }

    fn route(
        &self,
        mime: Option<&str>,
        reader: impl Read,
        inputs: &dyn InputSource,
        mut out: &mut Bounded<'_>,
        options: &RunOptions,
        watch: &Watch,
    ) -> Result<Route, Error> {
        let mime = self
            .input_mime(mime)
            .ok_or_else(|| Error::format("the input `payload` has no media type"))?
            .to_owned();
        let tee = Tee::new(reader);
        let whole = |tee: Tee<_>| tee.into_bytes(&self.full, watch);
        if !self.accepts(Some(&mime)) {
            self.materialize(&mime, whole(tee)?, inputs, out, options, watch)?;
            return Ok(Route::Materialized);
        }
        let mut props = self
            .full
            .with_resources(properties(&self.core.input_properties));
        props.set_max_depth(options.limits.max_json_depth);
        if self.core.record_contract.is_some() {
            props.preserve_empty_xml();
        }
        // The record reader stops at the deadline and on cancellation as it
        // reads, also within a large record.
        let reading = Bounds::new(Cap::Output(u64::MAX), watch.clone());
        props.set_watch(reading.clone());
        let stopped = || {
            reading
                .stopped()
                .map(|error| self.full.runtime_error(error))
        };
        let mut records =
            match lina_formats::read_records_at(&mime, tee.clone(), &props, &self.core.path) {
                Ok(records) => records,
                Err(_) => {
                    if let Some(error) = stopped() {
                        return Err(error);
                    }
                    self.materialize(&mime, whole(tee)?, inputs, out, options, watch)?;
                    return Ok(Route::Materialized);
                }
            };
        let first = match records.next() {
            Some(Ok(first)) => first,
            // No record: run the script on the whole document, which gives
            // its result or the reader's error.
            _ => {
                drop(records);
                if let Some(error) = stopped() {
                    return Err(error);
                }
                self.materialize(&mime, whole(tee)?, inputs, out, options, watch)?;
                return Ok(Route::Materialized);
            }
        };
        tee.release();
        let records = std::iter::once(Ok(first)).chain(records);
        let bounds = out.bounds().clone();
        self.stream(&mime, records, &reading, inputs, &mut out, options, bounds)?;
        Ok(Route::Streamed)
    }

    /// Runs the pipeline over records, which `reading` stops at the
    /// deadline and on cancellation.
    #[allow(clippy::too_many_arguments)]
    fn stream(
        &self,
        mime: &str,
        records: impl Iterator<Item = lina_formats::Result<Value>>,
        reading: &Bounds,
        inputs: &dyn InputSource,
        out: &mut dyn Write,
        options: &RunOptions,
        bounds: Arc<Bounds>,
    ) -> Result<(), Error> {
        let watch = &bounds.watch().clone();
        let mut out = Some(out);
        let runtime = |error| self.full.runtime_error(error);
        // The output goes to one writer, made for the first record or at
        // the end; taking it twice is a bug.
        let taken = || {
            self.full.runtime_error(RuntimeError::new(
                ErrorKind::Internal,
                "the streaming output was taken twice",
            ))
        };
        let format = |index: usize, error: lina_formats::FormatError| {
            if let Some(stopped) = reading.stopped() {
                return self.full.runtime_error(stopped);
            }
            let message = lina_formats::input_error_message(mime, "payload", &error);
            let path = format!(
                "payload{}{}",
                lina_formats::index_segment(index),
                error.data_path.as_deref().unwrap_or_default()
            );
            Error::format(message).with_data_path(Some(path))
        };
        // Every declared input must be given, and the other inputs with a
        // declared type are checked first.
        self.full
            .check_given(&|name| name == "payload" || inputs.contains(name))?;
        self.full.check_types(inputs)?;
        let source = crate::formats::input_source(mime);
        let program = &self.core.functions.inner.program;
        let mut session = Session::new(program, options, inputs);
        let stages_value = session.run_main().map_err(runtime)?;
        let Some(functions) = stages_value.as_array() else {
            return Err(Error::format("the stage functions are not a list"));
        };
        let mut stages = Vec::with_capacity(self.core.stages.len());
        for ((kind, span), function) in self.core.stages.iter().zip(functions.iter()) {
            stages.push(Stage::new(*kind, function.clone(), *span).map_err(runtime)?);
        }
        let mut fold = match &self.core.terminal {
            Terminal::Fold(kind) => Some(
                Fold::new(
                    *kind,
                    functions.get(self.core.stages.len()).cloned(),
                    self.core.terminal_span,
                )
                .map_err(runtime)?,
            ),
            _ => None,
        };
        drop(stages_value);

        let output_props = self
            .full
            .with_resources(properties(&self.core.output_properties));
        // Each record's writer stops at the output's bounds as it grows.
        let mut record_props = output_props.clone();
        record_props.set_watch(bounds);
        let mut writer = None;
        let mut current = Vec::new();
        let mut next = Vec::new();
        for (index, record) in records.enumerate() {
            // A record can take long to run through the stages and the
            // writer while counting few steps, values or bytes towards
            // their checks.
            if index % CHECK_RECORDS == 0 {
                watch.check().map_err(runtime)?;
            }
            let record = record.map_err(|error| format(index, error))?;
            // Each record is read as its declared type, as the whole
            // document is when it is not streamed.
            let record = match &self.core.record_contract {
                Some(contract) => contract
                    .conform(record, source, index)
                    .map_err(|violation| crate::contract_error("payload", &violation))?,
                None => record,
            };
            let record = if self.core.multi {
                unwrap_entry(record)
            } else {
                record
            };
            current.clear();
            current.push(record);
            for stage in &mut stages {
                for item in current.drain(..) {
                    stage.feed(&mut session, item, &mut next).map_err(runtime)?;
                }
                std::mem::swap(&mut current, &mut next);
            }
            for item in current.drain(..) {
                match &mut fold {
                    Some(fold) => fold.feed(&mut session, item).map_err(runtime)?,
                    None => {
                        let writer = match &mut writer {
                            Some(writer) => writer,
                            None => writer.insert(
                                self.record_writer(&record_props, out.take().ok_or_else(taken)?)?,
                            ),
                        };
                        writer
                            .write(&item)
                            .map_err(|error| Error::output(error.to_string(), &error))?;
                    }
                }
            }
            if fold.as_ref().is_some_and(Fold::done) {
                break;
            }
        }
        let result = match fold {
            Some(fold) => fold.finish(&mut session).map_err(runtime)?,
            None => match writer {
                Some(writer) => {
                    writer
                        .finish()
                        .map_err(|error| Error::output(error.to_string(), &error))?;
                    return Ok(());
                }
                // No items: write what the body gives for an empty array.
                None => match &self.core.terminal {
                    Terminal::XmlRecords { root, record } => {
                        object1(root, object1(record, Value::array(Vec::new())))
                    }
                    _ => Value::array(Vec::new()),
                },
            },
        };
        drop(session);
        let out = out.ok_or_else(taken)?;
        self.full.write_bounded(
            &result,
            &self.core.output_mime,
            output_props,
            options,
            watch,
            &mut *out,
        )?;
        out.flush()
            .map_err(|error| Error::format(format!("cannot write the output: {error}")))
    }

    fn record_writer<W: Write>(
        &self,
        props: &Properties,
        out: W,
    ) -> Result<RecordWriter<W>, Error> {
        match &self.core.terminal {
            Terminal::XmlRecords { root, record } => RecordWriter::xml(props, root, record, out),
            _ => RecordWriter::new(&self.core.output_mime, props, out),
        }
        .map_err(|error| Error::format(error.to_string()))
    }

    /// Runs the script on the whole document.
    fn materialize(
        &self,
        mime: &str,
        bytes: Vec<u8>,
        inputs: &dyn InputSource,
        out: &mut dyn Write,
        options: &RunOptions,
        watch: &Watch,
    ) -> Result<(), Error> {
        let payload = self.full.read_input(
            "payload",
            &bytes,
            Some(mime),
            Properties::new(),
            options.limits.max_json_depth,
            watch,
        )?;
        drop(bytes);
        let payload = self.full.conform_input("payload", Some(mime), payload)?;
        let values = WithPayload { payload, inputs };
        let result = self.full.evaluate(&values, options)?;
        drop(values);
        self.full.write_bounded(
            &result,
            &self.core.output_mime,
            self.full
                .with_resources(properties(&self.core.output_properties)),
            options,
            watch,
            &mut *out,
        )?;
        out.flush()
            .map_err(|error| Error::format(format!("cannot write the output: {error}")))
    }
}

/// An XML record is a one-entry object; `.*name` gives its value with the
/// key's attributes.
fn unwrap_entry(record: Value) -> Value {
    match &record {
        Value::Object(object) => match object.entries().first() {
            Some((key, value)) => lina_runtime::stream::selected_item(key, value.clone()),
            None => Value::Null,
        },
        _ => record,
    }
}

fn object1(name: &str, value: Value) -> Value {
    Value::Object(lina_value::Object::from_entries(vec![(
        lina_value::Key::new(name),
        value,
    )]))
}

/// A reader that keeps what it reads until released, so a document that
/// turns out not to stream can still be read as a whole.
struct Tee<R> {
    shared: Rc<RefCell<TeeState<R>>>,
}

struct TeeState<R> {
    reader: R,
    kept: Option<Vec<u8>>,
}

impl<R> Clone for Tee<R> {
    fn clone(&self) -> Tee<R> {
        Tee {
            shared: self.shared.clone(),
        }
    }
}

impl<R: Read> Tee<R> {
    fn new(reader: R) -> Tee<R> {
        Tee {
            shared: Rc::new(RefCell::new(TeeState {
                reader,
                kept: Some(Vec::new()),
            })),
        }
    }

    /// Stops keeping the bytes read.
    fn release(&self) {
        self.shared.borrow_mut().kept = None;
    }

    /// The bytes kept and the rest of the input, read until `watch`
    /// fires.
    fn into_bytes(self, script: &Script, watch: &Watch) -> Result<Vec<u8>, Error> {
        let mut state = self.shared.borrow_mut();
        let kept = state.kept.take().unwrap_or_default();
        script.read_to_end("payload", &mut state.reader, kept, watch)
    }
}

impl<R: Read> Read for Tee<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut state = self.shared.borrow_mut();
        let read = state.reader.read(buf)?;
        if let Some(kept) = &mut state.kept {
            kept.extend_from_slice(&buf[..read]);
        }
        Ok(read)
    }
}

/// Whether a JSON document starts with an array, after an optional byte
/// order mark and whitespace.
pub fn json_starts_array(prefix: &[u8]) -> bool {
    let prefix = prefix.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(prefix);
    prefix
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'[')
}

impl Script {
    /// The streaming plan of this script, or why it has none. It is
    /// worked out once per script.
    pub fn stream_plan(&self) -> Result<StreamPlan, String> {
        let core = self
            .inner
            .plan
            .get_or_init(|| plan(self).map(Arc::new))
            .clone()?;
        Ok(StreamPlan {
            core,
            full: self.clone(),
        })
    }

    /// Whether the script asks for streaming: its `payload` input has the
    /// reader property `streaming=true`, or its output has the writer
    /// property `deferred=true`.
    pub fn requests_streaming(&self) -> bool {
        let truthy = |properties: &[(String, Value)], name: &str| {
            properties
                .iter()
                .any(|(key, value)| key == name && matches!(value.plain(), Value::Bool(true)))
        };
        self.inputs()
            .iter()
            .any(|input| input.name == "payload" && truthy(&input.properties, "streaming"))
            || self
                .output()
                .is_some_and(|output| truthy(&output.properties, "deferred"))
    }
}

/// A stage or terminal call found in the body.
struct Call<'e> {
    name: &'static str,
    callee: &'e Expr,
    function: &'e Expr,
    span: Span,
}

fn plan(script: &Script) -> Result<PlanCore, String> {
    let inner: &ScriptInner = &script.inner;
    let parsed = crate::parse(&inner.source);
    let mut module = parsed.module;
    inner
        .engine
        .resolve_schemas(&mut module)
        .map_err(|failure| failure.message)?;
    let body = module
        .body
        .take()
        .ok_or_else(|| "the module has no body".to_owned())?;

    let mut input_mime = None;
    let mut input_properties = Vec::new();
    let mut kept = Vec::new();
    for directive in module.directives.drain(..) {
        if let Directive::Input {
            name,
            mime,
            properties,
            ..
        } = &directive
            && name.name == "payload"
        {
            input_mime = mime.clone();
            input_properties = properties
                .iter()
                .map(|property| Ok((property.name.name.clone(), constant(&property.value)?)))
                .collect::<Result<Vec<_>, String>>()?;
            continue;
        }
        kept.push(directive);
    }
    module.directives = kept;

    let (output_mime, output_properties) = match inner.program.output() {
        Some(output) => (output.mime.clone(), output.properties.clone()),
        None => (DEFAULT_OUTPUT.to_owned(), Vec::new()),
    };
    let output_format = lina_formats::resolve_mime(&output_mime)
        .ok_or_else(|| format!("unknown output format `{output_mime}`"))?
        .format;

    // `{root: {record: pipeline}}` for XML output.
    let (body, xml) = match xml_wrapper(&body) {
        Some((root, record, pipeline)) if output_format == Format::Xml => {
            (pipeline, Some((root, record)))
        }
        _ => (&body, None),
    };
    let (fold, pipeline, terminal_call) = split_terminal(body)?;
    let terminal = match (fold, xml) {
        (Some(kind), None) => Terminal::Fold(kind),
        (None, Some((root, record))) => Terminal::XmlRecords { root, record },
        (None, None) => {
            if !matches!(output_format, Format::Json | Format::Ndjson | Format::Csv) {
                return Err(format!(
                    "records cannot be written one at a time as {output_mime}"
                ));
            }
            Terminal::Records
        }
        (Some(_), Some(_)) => return Err("a terminal inside an XML body".to_owned()),
    };

    let mut calls = Vec::new();
    let head = stages_of(pipeline, &mut calls)?;
    calls.reverse();
    let (path, multi) = head_path(head)?;

    // The names must mean the standard functions: evaluate them.
    let mut probe = calls
        .iter()
        .map(|call| call.callee.clone())
        .collect::<Vec<_>>();
    if let Some(call) = &terminal_call
        && fold != Some(FoldKind::First)
    {
        probe.push(call.callee.clone());
    }
    let probe_script = compile_body(inner, module.clone(), array(probe, body.span))?;
    let names = probe_script
        .evaluate(&HashMap::new(), &RunOptions::default())
        .map_err(|error| format!("the pipeline's functions cannot be resolved: {error}"))?;
    let names = names.as_array().unwrap_or_default();
    for (index, call) in calls.iter().enumerate() {
        let builtin = names
            .get(index)
            .and_then(lina_runtime::stream::builtin_name);
        if builtin != Some(("lina::Core", call.name)) {
            return Err(format!(
                "`{}` is not the standard `{}`",
                call.name, call.name
            ));
        }
    }
    if let (Terminal::Fold(kind), Some(call)) = (&terminal, &terminal_call)
        && *kind != FoldKind::First
    {
        let builtin = names
            .get(calls.len())
            .and_then(lina_runtime::stream::builtin_name);
        let found =
            builtin.and_then(|(module, name)| FoldKind::of_builtin(module, name, kind.arity()));
        if found != Some(*kind) {
            return Err(format!(
                "`{}` is not the standard `{}`",
                call.name, call.name
            ));
        }
    }

    // The program that gives the functions: `[f1, f2, …, argument]`.
    let mut functions = calls
        .iter()
        .map(|call| call.function.clone())
        .collect::<Vec<_>>();
    if let Some(call) = &terminal_call
        && fold.is_some_and(|kind| kind.arity() == 2)
    {
        functions.push(call.function.clone());
    }
    let functions = compile_body(inner, module, array(functions, body.span))?;
    if functions
        .inputs()
        .iter()
        .any(|input| input.name == "payload")
    {
        return Err("the script uses `payload` outside the pipeline".to_owned());
    }
    let record_contract = record_contract(inner, &path, multi)?;
    Ok(PlanCore {
        path,
        multi,
        stage_names: calls.iter().map(|call| call.name).collect(),
        stages: calls
            .iter()
            .map(|call| {
                (
                    StageKind::from_name(call.name).unwrap_or(StageKind::Map),
                    call.span,
                )
            })
            .collect(),
        terminal_span: terminal_call.as_ref().map_or(body.span, |call| call.span),
        terminal,
        functions,
        input_mime,
        input_properties,
        output_mime,
        output_properties,
        record_contract,
    })
}

fn compile_body(
    inner: &ScriptInner,
    mut module: lina_tree::Module,
    body: Expr,
) -> Result<Script, String> {
    module.body = Some(body);
    inner
        .engine
        .compile_module(module, &inner.source, &inner.name, &inner.identifier)
        .map_err(|error| format!("the pipeline's functions do not compile: {error}"))
}

fn array(items: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        ExprKind::Array(items.into_iter().map(ArrayItem::Value).collect()),
        span,
    )
}

/// `{root: {record: pipeline}}` with plain keys: `(root, record, pipeline)`.
fn xml_wrapper(body: &Expr) -> Option<(String, String, &Expr)> {
    fn single(expr: &Expr) -> Option<(String, &Expr)> {
        let ExprKind::Object(members) = &expr.kind else {
            return None;
        };
        let [
            ObjectMember::Field {
                key,
                value,
                condition: None,
            },
        ] = members.as_slice()
        else {
            return None;
        };
        let KeyName::Static(name) = &key.name else {
            return None;
        };
        (key.namespace.is_none() && key.attributes.is_empty()).then(|| (name.clone(), value))
    }
    let (root, inner) = single(body)?;
    let (record, pipeline) = single(inner)?;
    Some((root, record, pipeline))
}

/// The other inputs of a run, with the payload read.
struct WithPayload<'i> {
    payload: Value,
    inputs: &'i dyn InputSource,
}

impl InputSource for WithPayload<'_> {
    fn contains(&self, name: &str) -> bool {
        name == "payload" || self.inputs.contains(name)
    }

    fn input(&self, name: &str) -> Option<lina_runtime::Result<Value>> {
        match name {
            "payload" => Some(Ok(self.payload.clone())),
            _ => self.inputs.input(name),
        }
    }

    fn input_schema(&self, name: &str) -> Option<lina_value::Object> {
        match name {
            "payload" => None,
            _ => self.inputs.input_schema(name),
        }
    }

    fn deadline(&self) -> Option<std::time::Instant> {
        self.inputs.deadline()
    }
}

/// The declared type of each streamed record, and where the records are
/// in the payload, for messages.
pub(crate) struct RecordContract {
    ty: lina_value::Type,
    /// The path of the records in the payload: `.items`, `.orders.order`.
    prefix: String,
    /// For XML records (`.*name`): the record is the one-entry object
    /// `{name: …}`, checked against `{name: T}` so that the attributes
    /// on its key are checked too; this is the `.name` its messages
    /// start with.
    entry: Option<String>,
}

impl RecordContract {
    /// The record at `index` read as its declared type.
    fn conform(
        &self,
        record: Value,
        source: lina_runtime::contract::Source,
        index: usize,
    ) -> Result<Value, lina_runtime::contract::Violation> {
        lina_runtime::contract::conform(
            &record,
            &self.ty,
            source,
            Some(crate::formats::input_source),
        )
        .map_err(|mut violation| {
            let rest = match &self.entry {
                Some(entry) => violation
                    .path
                    .strip_prefix(entry.as_str())
                    .unwrap_or(&violation.path),
                None => &violation.path,
            };
            violation.path = format!(
                "{}{}{rest}",
                self.prefix,
                lina_formats::index_segment(index)
            );
            violation
        })
    }
}

/// The declared type of each record, from the declared type of `payload`.
/// For the head `payload` it is the item type of a declared array. For a
/// head with a path it is the type of the field the path ends at (the
/// item type of an array field). A streamed run checks only the records,
/// so a declared type that checks more than them (another field along the
/// path, optional ones too unless their type is `Any`, a closed object, a
/// count of items) does not stream.
fn record_contract(
    inner: &ScriptInner,
    path: &[String],
    multi: bool,
) -> Result<Option<RecordContract>, String> {
    use lina_value::{FieldType, ObjectType, Type};
    let Some(declared) = inner
        .program
        .inputs()
        .iter()
        .find(|input| input.name == "payload")
        .and_then(|input| input.ty.clone())
    else {
        return Ok(None);
    };
    let more = || "the declared type of `payload` checks more than the records".to_owned();
    let item_of = |ty: &Type| -> Result<Type, String> {
        if !ty.metadata().is_empty() {
            return Err(more());
        }
        match &*ty.resolved() {
            Type::Array(item) => Ok((**item).clone()),
            Type::Any => Ok(Type::Any),
            _ => Err("the declared type of `payload` has no array at the head".to_owned()),
        }
    };
    let Some((last, parents)) = path.split_last() else {
        return Ok(Some(RecordContract {
            ty: item_of(&declared)?,
            prefix: String::new(),
            entry: None,
        }));
    };
    let mut current: Type = (*declared).clone();
    let mut prefix = String::new();
    let mut found: Option<FieldType> = None;
    for (position, name) in parents.iter().chain(std::iter::once(last)).enumerate() {
        if !current.metadata().is_empty() {
            return Err(more());
        }
        let resolved = current.resolved().into_owned();
        let object = match resolved {
            Type::Any => return Ok(None),
            Type::Object(object) if !object.closed => object,
            _ => return Err(more()),
        };
        let mut field = None;
        for candidate in &object.fields {
            match candidate.name.as_deref() {
                Some(own) if own == name.as_str() => field = Some(candidate.clone()),
                // A streamed run reads only the records, so another field
                // may be left unread only when its type checks nothing.
                Some(_) if candidate.optional && checks_nothing(candidate) => {}
                _ => return Err(more()),
            }
        }
        let field = field.ok_or_else(more)?;
        let at_end = position == parents.len();
        if !at_end && !field.attributes.is_empty() {
            return Err(more());
        }
        if !at_end {
            prefix.push('.');
            prefix.push_str(name);
            current = field.value.clone();
        } else {
            found = Some(field);
        }
    }
    let field = found.ok_or_else(more)?;
    prefix.push('.');
    prefix.push_str(last);
    if !multi {
        if !field.attributes.is_empty() {
            return Err(more());
        }
        return Ok(Some(RecordContract {
            ty: item_of(&field.value)?,
            prefix,
            entry: None,
        }));
    }
    // `.*name`: the elements `name`, each against the item type of an
    // array field or the field's type.
    let item = match &*field.value.resolved() {
        Type::Array(_) => item_of(&field.value)?,
        _ => field.value.clone(),
    };
    let ty = Type::Object(ObjectType {
        fields: vec![FieldType {
            name: Some(last.as_str().into()),
            optional: false,
            repeated: false,
            value: item,
            namespace: None,
            attributes: field.attributes.clone(),
        }],
        closed: false,
        ordered: false,
    });
    Ok(Some(RecordContract {
        ty,
        prefix,
        entry: Some(format!(".{last}")),
    }))
}

/// Whether a field's declared type is met by any value, so that leaving
/// the field unread changes nothing: `Any`, without metadata or
/// attributes.
fn checks_nothing(field: &lina_value::FieldType) -> bool {
    field.attributes.is_empty()
        && field.value.metadata().is_empty()
        && matches!(&*field.value.resolved(), lina_value::Type::Any)
}

/// A property value written as a literal.
fn constant(expr: &Expr) -> Result<Value, String> {
    Ok(match &expr.kind {
        ExprKind::Bool(value) => Value::Bool(*value),
        ExprKind::Null => Value::Null,
        ExprKind::Number(text) => {
            Value::Number(Number::parse(text).ok_or_else(|| format!("invalid number `{text}`"))?)
        }
        ExprKind::String(parts) => match parts.as_slice() {
            [] => Value::string(String::new()),
            [lina_tree::StringPart::Text(text)] => Value::string(text.clone()),
            _ => return Err("an input property is not a constant".to_owned()),
        },
        _ => return Err("an input property is not a constant".to_owned()),
    })
}

/// A call of a plain name, prefix or infix: `(name, callee, args)`.
fn call(expr: &Expr) -> Option<(&str, &Expr, &[Expr])> {
    let ExprKind::Call { callee, args, .. } = &expr.kind else {
        return None;
    };
    let ExprKind::Name(name) = &callee.kind else {
        return None;
    };
    Some((name.name.as_str(), callee, args))
}

/// The fold names a terminal may have, with their arity.
fn fold_named(name: &str, args: usize) -> Option<(FoldKind, &'static str)> {
    let kind = match name {
        "sizeOf" => FoldKind::Size,
        "sum" => FoldKind::Sum,
        "avg" => FoldKind::Avg,
        "isEmpty" => FoldKind::IsEmpty,
        "maxBy" => FoldKind::MaxBy,
        "minBy" => FoldKind::MinBy,
        "reduce" => FoldKind::Reduce,
        "contains" => FoldKind::Contains,
        "joinBy" => FoldKind::JoinBy,
        "find" => FoldKind::Find,
        "sumBy" => FoldKind::SumBy,
        "countBy" => FoldKind::CountBy,
        "firstWith" => FoldKind::FirstWith,
        "some" => FoldKind::Some,
        "every" => FoldKind::Every,
        _ => return None,
    };
    (kind.arity() == args).then_some((kind, kind.name()))
}

/// Splits off a terminal: `(fold, pipeline, call)`.
fn split_terminal(body: &Expr) -> Result<(Option<FoldKind>, &Expr, Option<Call<'_>>), String> {
    // `pipeline[0]`
    if let ExprKind::Select {
        target,
        selector: Selector::Index(index),
        modifier: SelectorModifier::None,
    } = &body.kind
        && matches!(&index.kind, ExprKind::Number(text) if text == "0")
    {
        return Ok((
            Some(FoldKind::First),
            target,
            Some(Call {
                name: "[0]",
                callee: body,
                function: body,
                span: body.span,
            }),
        ));
    }
    if let Some((name, callee, args)) = call(body)
        && let Some((kind, name)) = fold_named(name, args.len())
    {
        return Ok((
            Some(kind),
            &args[0],
            Some(Call {
                name,
                callee,
                function: args.get(1).unwrap_or(&args[0]),
                span: body.span,
            }),
        ));
    }
    Ok((None, body, None))
}

/// Collects the stages from the last to the first and returns the head.
fn stages_of<'e>(expr: &'e Expr, calls: &mut Vec<Call<'e>>) -> Result<&'e Expr, String> {
    let Some((name, callee, [input, function])) = call(expr) else {
        return Ok(expr);
    };
    let Some(kind) = StageKind::from_name(name) else {
        return Ok(expr);
    };
    calls.push(Call {
        name: kind.name(),
        callee,
        function,
        span: expr.span,
    });
    stages_of(input, calls)
}

/// The names a head selects below `payload`, and whether the last selector
/// is `.*name`.
fn head_path(head: &Expr) -> Result<(Vec<String>, bool), String> {
    let mut path = Vec::new();
    let mut multi = false;
    let mut expr = head;
    loop {
        match &expr.kind {
            ExprKind::Name(name) if name.name == "payload" => break,
            ExprKind::Select {
                target,
                selector,
                modifier: SelectorModifier::None,
            } => {
                let (name, is_multi) = match selector {
                    Selector::Field(name) => (name, false),
                    Selector::MultiField(name) if path.is_empty() => (name, true),
                    _ => {
                        return Err("the pipeline does not start at a path of `payload`".to_owned());
                    }
                };
                if name.namespace.is_some() {
                    return Err("the pipeline's path has a namespace".to_owned());
                }
                multi |= is_multi;
                path.push(name.name.clone());
                expr = target;
            }
            _ => {
                return Err(
                    "the body is not a `map`, `filter` or `flatMap` pipeline over `payload`"
                        .to_owned(),
                );
            }
        }
    }
    path.reverse();
    Ok((path, multi))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, Inputs};

    fn plan_of(source: &str) -> Result<StreamPlan, String> {
        Engine::new().compile(source).unwrap().stream_plan()
    }

    /// A reader that returns at most a few bytes per call, so readers see
    /// their input split everywhere.
    struct Trickle<'a> {
        bytes: &'a [u8],
        step: usize,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.step = self.step % 5 + 1;
            let count = self.step.min(buf.len()).min(self.bytes.len());
            buf[..count].copy_from_slice(&self.bytes[..count]);
            self.bytes = &self.bytes[count..];
            Ok(count)
        }
    }

    /// Runs a script streamed and materialized and checks that the bytes,
    /// or the errors, agree.
    fn both(source: &str, mime: &str, payload: &str) -> (String, Route) {
        let script = Engine::new().compile(source).unwrap();
        let plan = script
            .stream_plan()
            .unwrap_or_else(|reason| panic!("{source}: {reason}"));
        let mut out = Vec::new();
        let options = RunOptions {
            random_seed: Some(7),
            ..RunOptions::default()
        };
        let trickle = Trickle {
            bytes: payload.as_bytes(),
            step: 0,
        };
        let streamed = plan
            .run(Some(mime), trickle, &HashMap::new(), &mut out, &options)
            .map(|route| (String::from_utf8(out).unwrap(), route))
            .map_err(|error| (error.code, error.message));
        let expected = script
            .run(
                Inputs::new().payload_bytes(payload.as_bytes(), mime),
                &options,
            )
            .map(|output| String::from_utf8(output.bytes).unwrap())
            .map_err(|error| (error.code, error.message));
        match (streamed, expected) {
            (Ok((streamed, route)), Ok(expected)) => {
                assert_eq!(streamed, expected, "{source} on {payload}");
                (streamed, route)
            }
            (Err(streamed), Err(expected)) => {
                assert_eq!(streamed, expected, "{source} on {payload}");
                (String::new(), Route::Materialized)
            }
            (streamed, expected) => {
                panic!("{source} on {payload}: streamed {streamed:?}, materialized {expected:?}")
            }
        }
    }

    #[test]
    fn plans_pipelines() {
        let plan =
            plan_of("%lina 0.1\n---\npayload filter ((x) -> x.a > 1) map ((x) -> x.a)").unwrap();
        assert_eq!(plan.stages(), ["filter", "map"]);
        assert_eq!(plan.terminal(), &Terminal::Records);
        let plan = plan_of("%lina 0.1\n---\npayload map $.id").unwrap();
        assert_eq!(plan.stages(), ["map"]);
        let plan = plan_of("%lina 0.1\n---\nsizeOf(payload filter ((x) -> x.ok))").unwrap();
        assert_eq!(plan.terminal(), &Terminal::Fold(FoldKind::Size));
        let plan = plan_of("%lina 0.1\n---\npayload.orders.items map $$").unwrap();
        assert_eq!(plan.head(), "payload.orders.items");
        let plan =
            plan_of("%lina 0.1\noutput application/xml\n---\n{rows: {row: payload.a.*b map $}}")
                .unwrap();
        assert_eq!(plan.head(), "payload.a.*b");
    }

    #[test]
    fn refuses_what_cannot_stream() {
        for source in [
            "%lina 0.1\n---\npayload orderBy $.a",
            "%lina 0.1\nvar n = sizeOf(payload)\n---\npayload map n",
            "%lina 0.1\n---\npayload map (x) -> sizeOf(payload)",
            "%lina 0.1\noutput application/xml\n---\npayload map (x) -> x",
            "%lina 0.1\n---\npayload..a map $",
        ] {
            assert!(plan_of(source).is_err(), "{source}");
        }
    }

    #[test]
    fn streams_the_same_bytes_as_a_run() {
        let payload = r#"[{"n": 1, "s": "a"}, {"n": 2, "s": "b"}, {"n": 3.50, "s": "c"}]"#;
        for source in [
            "%lina 0.1\noutput application/json\n---\npayload filter ($.n > 1) map {n: $.n * 2}",
            "%lina 0.1\noutput application/json\n---\npayload map {i: $$, n: $.n}",
            "%lina 0.1\noutput application/json\n---\npayload filter ($$ > 0) map (x, i) -> [i, x.s]",
            "%lina 0.1\noutput application/json indent=false\n---\npayload flatMap [$.n, $.s]",
            "%lina 0.1\noutput application/csv\n---\npayload map {s: $.s, n: $.n}",
            "%lina 0.1\noutput application/x-ndjson\n---\npayload map $.n",
            "%lina 0.1\noutput application/json\n---\npayload filter ($.n > 10)",
            "%lina 0.1\n---\nsizeOf(payload filter ($.n > 1.5))",
            "%lina 0.1\n---\nsum(payload map $.n)",
            "%lina 0.1\n---\navg(payload map $.n)",
            "%lina 0.1\n---\nisEmpty(payload filter ($.n > 5))",
            "%lina 0.1\n---\nisEmpty(payload)",
            "%lina 0.1\n---\n(payload filter ($.n > 1))[0]",
            "%lina 0.1\n---\n(payload filter ($.n > 9))[0]",
            "%lina 0.1\n---\npayload reduce ((item, acc = 0) -> acc + item.n)",
            "%lina 0.1\n---\n(payload map $.n) reduce ($ + $$)",
            "%lina 0.1\n---\n(payload map $.s) contains \"b\"",
            "%lina 0.1\n---\n(payload map $.s) joinBy \", \"",
            "%lina 0.1\n---\n(payload map $.s) find \"c\"",
            "%lina 0.1\n---\npayload maxBy $.n",
            "%lina 0.1\n---\npayload minBy (x) -> -x.n",
            "%lina 0.1\nimport * from lina::core::Arrays\n---\nsumBy(payload, (x) -> x.n)",
            "%lina 0.1\nimport * from lina::core::Arrays\n---\npayload countBy ($.n > 1)",
            "%lina 0.1\nimport * from lina::core::Arrays\n---\npayload firstWith ($.n > 1)",
            "%lina 0.1\nimport * from lina::core::Arrays\n---\npayload some ($.n > 2)",
            "%lina 0.1\nimport * from lina::core::Arrays\n---\npayload every ($.n > 2)",
            "%lina 0.1\nimport every from lina::core::Arrays\n---\npayload every ($.n > 0)",
        ] {
            let (_, route) = both(source, "application/json", payload);
            assert_eq!(route, Route::Streamed, "{source}");
        }
    }

    #[test]
    fn a_streamed_output_stops_at_the_output_limit() {
        let payload = format!(
            "[{}]",
            (0..500)
                .map(|n| format!(r#"{{"n": {n}}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        for (source, route) in [
            (
                "%lina 0.1\noutput application/json\n---\npayload map {n: $.n}",
                Route::Streamed,
            ),
            // A fold writes its result once, also within the limit.
            (
                "%lina 0.1\noutput application/json\n---\n(payload map $.n) reduce (n, acc = []) -> acc + n",
                Route::Streamed,
            ),
        ] {
            let plan = plan_of(source).unwrap();
            let mut out = Vec::new();
            let options = RunOptions {
                limits: lina_runtime::Limits {
                    max_output_bytes: 100,
                    ..lina_runtime::Limits::default()
                },
                ..RunOptions::default()
            };
            let error = plan
                .run(
                    Some("application/json"),
                    payload.as_bytes(),
                    &HashMap::new(),
                    &mut out,
                    &options,
                )
                .unwrap_err();
            assert_eq!(
                error.message, "the output exceeds the limit of 100 bytes (`max_output_bytes`)",
                "{source}"
            );
            assert!(out.len() <= 100, "{source}: {} bytes", out.len());
            let _ = route;
        }
    }

    /// A reader that raises `cancel` once it has given `after` bytes.
    struct Raising<'a> {
        bytes: &'a [u8],
        given: usize,
        after: usize,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Read for Raising<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let count = buf.len().min(self.bytes.len());
            buf[..count].copy_from_slice(&self.bytes[..count]);
            self.bytes = &self.bytes[count..];
            self.given += count;
            if self.given >= self.after {
                self.cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(count)
        }
    }

    /// A cancellation stops a streamed run soon after it is raised: in a
    /// long first or later record, among many small records, and while a
    /// document that does not stream is read whole.
    #[test]
    fn a_streamed_run_stops_soon_after_a_cancellation() {
        let long = "a".repeat(16 << 20);
        let small = vec![r#"{"n": 1}"#; 2 << 20].join(",");
        let plan = plan_of("%lina 0.1\noutput application/json\n---\npayload map $.n").unwrap();
        for payload in [
            format!(r#"[{{"text": "{long}"}}]"#),
            format!(r#"[{{"n": 1}}, {{"text": "{long}"}}]"#),
            format!("[{small}]"),
            format!(r#"{{"text": "{long}"}}"#),
        ] {
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut reader = Raising {
                bytes: payload.as_bytes(),
                given: 0,
                after: 1 << 20,
                cancel: cancel.clone(),
            };
            let options = RunOptions {
                cancel: Some(cancel),
                ..RunOptions::default()
            };
            let error = plan
                .run(
                    Some("application/json"),
                    &mut reader,
                    &HashMap::new(),
                    &mut Vec::new(),
                    &options,
                )
                .unwrap_err();
            assert_eq!(error.message, "the run was cancelled");
            assert!(
                reader.given < 4 << 20,
                "{} of {} bytes read",
                reader.given,
                payload.len()
            );
        }
    }

    #[test]
    fn a_single_record_without_an_order_fails_as_two_do() {
        for (source, payload) in [
            ("%lina 0.1\n---\npayload maxBy $.n", r#"[{"n": null}]"#),
            ("%lina 0.1\n---\npayload minBy $.n", r#"[{"n": [1]}]"#),
            (
                "%lina 0.1\n---\npayload maxBy $.n",
                r#"[{"n": null}, {"n": 4}]"#,
            ),
        ] {
            let (out, route) = both(source, "application/json", payload);
            assert_eq!((out.as_str(), route), ("", Route::Materialized), "{source}");
        }
    }

    #[test]
    fn documents_without_records_run_whole() {
        for (source, payload) in [
            ("%lina 0.1\n---\npayload map $", "[]"),
            ("%lina 0.1\n---\npayload map $", "{\"a\": 1}"),
            ("%lina 0.1\n---\npayload map $", "null"),
            ("%lina 0.1\n---\nsizeOf(payload)", "[]"),
            ("%lina 0.1\n---\npayload.items map $", "{\"other\": [1]}"),
            (
                "%lina 0.1\n---\npayload.items map $",
                "{\"items\": {\"a\": 1}}",
            ),
            ("%lina 0.1\n---\npayload.items map $", "[{\"items\": [1]}]"),
        ] {
            let (_, route) = both(source, "application/json", payload);
            assert_eq!(route, Route::Materialized, "{source} on {payload}");
        }
        let (out, route) = both(
            "%lina 0.1\noutput application/json indent=false\n---\npayload.a.items map $ + 1",
            "application/json",
            r#"{"x": [1, {"y": 2}], "a": {"items": [1, 2]}, "a": {"items": [5]}}"#,
        );
        assert_eq!((out.as_str(), route), ("[2,3]", Route::Streamed));
    }

    #[test]
    fn streams_xml_and_csv() {
        let xml = r#"<?xml version="1.0"?>
<root><skip><item id="0">no</item></skip><items><item id="1">a</item><other/><item id="2"><x>b</x></item></items><items><item id="3">c</item></items></root>"#;
        for source in [
            "%lina 0.1\noutput application/json\n---\npayload.root.items.*item map {id: $.@id, v: $}",
            "%lina 0.1\noutput application/xml\n---\n{out: {row: payload.root.items.*item map {id: $.@id}}}",
            "%lina 0.1\n---\nsizeOf(payload.root.items.*item)",
        ] {
            let (_, route) = both(source, "application/xml", xml);
            assert_eq!(route, Route::Streamed, "{source}");
        }
        let (_, route) = both(
            "%lina 0.1\noutput application/json\n---\npayload.root.missing.*item map $",
            "application/xml",
            xml,
        );
        assert_eq!(route, Route::Materialized);
        // Markup that a reader in pieces must not split.
        let tricky = "<?xml version='1.0' encoding='UTF-8'?>\r\n<!-- a > comment -->\n<r>\r\n<x a='1>2' b=\"&lt;&#x263A;\">\u{e9}t\u{e9} &amp; <![CDATA[<raw> ]]> <?pi x?>z</x>\n<y/><x>\u{1F600}</x><x a=\"\r\n2\"/></r>";
        for source in [
            "%lina 0.1\noutput application/json\n---\npayload.r.*x map {a: $.@a, b: $.@b, v: $}",
            "%lina 0.1\noutput application/lina\n---\npayload.r.*x reduce ((x, acc = []) -> acc + x)",
        ] {
            let (_, route) = both(source, "application/xml", tricky);
            assert_eq!(route, Route::Streamed, "{source}");
        }
        let csv = "a,b\n1,x\n2,y\n";
        let (_, route) = both(
            "%lina 0.1\noutput application/csv\n---\npayload map {b: $.b, a: $.a as Number + $$}",
            "application/csv",
            csv,
        );
        assert_eq!(route, Route::Streamed);
        let (_, route) = both("%lina 0.1\n---\npayload map $", "application/csv", "a,b\n");
        assert_eq!(route, Route::Materialized);
    }

    #[test]
    fn errors_after_the_first_record_keep_their_location() {
        let source = "%lina 0.1\noutput application/json\n---\npayload.r.*x map $";
        let plan = plan_of(source).unwrap();
        let xml = "<r>\n  <x>1</x>\n  <x>2</y>\n</r>";
        let mut out = Vec::new();
        let error = plan
            .run(
                Some("application/xml"),
                Trickle {
                    bytes: xml.as_bytes(),
                    step: 0,
                },
                &HashMap::new(),
                &mut out,
                &RunOptions::default(),
            )
            .unwrap_err();
        let whole = Engine::new()
            .compile(source)
            .unwrap()
            .run(
                Inputs::new().payload_bytes(xml.as_bytes(), "application/xml"),
                &RunOptions::default(),
            )
            .unwrap_err();
        assert_eq!(error.message, whole.message);
    }

    #[test]
    fn records_are_checked_against_the_declared_type() {
        let source = "%lina 0.1\ninput payload: Array<{n: Number}>\noutput application/json\n---\npayload map $.n";
        let (out, route) = both(source, "application/json", r#"[{"n": 1}, {"n": 2}]"#);
        assert_eq!(route, Route::Streamed, "{out}");
        both(source, "application/json", r#"[{"n": 1}, {"n": "x"}]"#);
    }

    #[test]
    fn detects_json_arrays() {
        assert!(json_starts_array(b"\xEF\xBB\xBF \n[1]"));
        assert!(!json_starts_array(b" {\"a\": 1}"));
        assert!(!json_starts_array(b""));
    }
}
