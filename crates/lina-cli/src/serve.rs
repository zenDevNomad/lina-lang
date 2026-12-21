//! `lina serve`: a long-lived worker that compiles scripts once and runs
//! them many times, driven by length-prefixed JSON-RPC 2.0.
//!
//! Frames have a 4-byte big-endian length and carry UTF-8 JSON or raw
//! bytes during a streamed run. Requests are answered in order. The
//! methods are `compile`, `run_stream`, `run`, `release`, `serialize`, `load`, `version`
//! and `shutdown`; the protocol is documented in `docs/serve.md`.
//!
//! Standard output carries the protocol only: `log` output of scripts is
//! collected and returned with the run, and diagnostics of the worker itself
//! go to standard error. A panic inside Lina becomes an `LI099` error and
//! the worker keeps serving.

// Diagnostics are returned rarely; boxing them would only add dereferences.
#![allow(clippy::result_large_err)]

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use lina::{Engine, Inputs, LogLevel, LogSink, RunOptions, StandardHost, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::cli::ServeArgs;
use crate::diagnostics::{Diagnostic, DiagnosticFormat, Exit, codes};

/// The protocol version `version` reports. It changes when a method or a
/// message shape changes incompatibly.
pub const PROTOCOL_VERSION: u32 = 2;

/// Compiling and evaluating grow their own stacks as needed.
const STACK_SIZE: usize = 8 << 20;

#[cfg(unix)]
const MAX_CONNECTIONS: usize = 64;
#[cfg(unix)]
const SOCKET_TIMEOUT: Duration = Duration::from_secs(60);

/// The `log` output of one run: level, prefix and logged value.
type LogEntries = Arc<Mutex<Vec<(LogLevel, String, String)>>>;

/// JSON-RPC error codes.
pub mod rpc {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    /// The script failed to compile or to run; `data` holds the diagnostic.
    pub const SCRIPT_ERROR: i64 = 1;
}

/// `run` or `release` named a handle that is not (or no longer) compiled.
const CODE_UNKNOWN_HANDLE: &str = "LI092";
/// Lina panicked while handling a request.
const CODE_PANIC: &str = "LI099";
/// A request option could not be used, such as an unknown time zone.
const CODE_INVALID_OPTION: &str = "LI091";

/// Why a frame could not be read.
#[derive(Debug)]
pub enum FrameError {
    /// The stream ended inside a frame.
    Truncated,
    /// The announced length exceeds the limit.
    TooLarge {
        length: u64,
        limit: usize,
    },
    Io(io::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::Truncated => f.write_str("the stream ended inside a frame"),
            FrameError::TooLarge { length, limit } => write!(
                f,
                "a frame of {length} bytes exceeds the limit of {limit} bytes"
            ),
            FrameError::Io(error) => write!(f, "cannot read a frame: {error}"),
        }
    }
}

/// Reads one frame. `Ok(None)` is a clean end of stream before a frame.
pub fn read_frame(reader: &mut impl Read, limit: usize) -> Result<Option<Vec<u8>>, FrameError> {
    let mut header = [0u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(FrameError::Truncated),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(FrameError::Io(error)),
        }
    }
    let length = u64::from(u32::from_be_bytes(header));
    if usize::try_from(length).map_or(true, |length| length > limit) {
        return Err(FrameError::TooLarge { length, limit });
    }
    let mut body = Vec::with_capacity(usize::try_from(length.min(1 << 20)).unwrap_or(0));
    reader
        .take(length)
        .read_to_end(&mut body)
        .map_err(FrameError::Io)?;
    if (body.len() as u64) < length {
        return Err(FrameError::Truncated);
    }
    Ok(Some(body))
}

/// Writes one frame and flushes it.
pub fn write_frame(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    append_frame(writer, body)?;
    writer.flush()
}

fn append_frame(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let length = u32::try_from(body.len()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "a response is larger than 4 GiB",
        )
    })?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(body)
}

/// A JSON-RPC error.
#[derive(Debug, Serialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Json>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> RpcError {
        RpcError {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn with_data(mut self, data: Json) -> RpcError {
        self.data = Some(data);
        self
    }

    fn invalid_params(message: impl Into<String>) -> RpcError {
        RpcError::new(rpc::INVALID_PARAMS, message)
    }
}

/// Serialize the envelope and stream metadata directly. Only the methods
/// with dynamic result shapes need a JSON value tree.
#[derive(Serialize)]
struct Response {
    jsonrpc: &'static str,
    id: Json,
    #[serde(flatten)]
    body: ResponseBody,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum ResponseBody {
    Error(RpcError),
    Result(Json),
    #[serde(rename = "result")]
    Stream(StreamResult),
}

#[derive(Serialize)]
struct StreamResult {
    mime: String,
    streamed: bool,
    logs: Vec<Json>,
}

fn error_response(id: Json, error: RpcError) -> Response {
    Response {
        jsonrpc: "2.0",
        id,
        body: ResponseBody::Error(error),
    }
}

/// What handling one frame produced.
struct Reply {
    /// The response to send; `None` for notifications (requests without `id`).
    response: Option<Response>,
    /// Whether the worker should stop after sending the response.
    shutdown: bool,
}

/// Settings every run starts from; a request's options override them.
#[derive(Clone)]
pub struct Defaults {
    pub max_message_bytes: usize,
    pub limits: lina::Limits,
    pub privileges: lina::Privileges,
    pub time_zone: TimeZone,
    pub properties: HashMap<String, String>,
}

impl Default for Defaults {
    fn default() -> Defaults {
        Defaults {
            max_message_bytes: 256 << 20,
            limits: lina::Limits::default(),
            privileges: lina::Privileges::default(),
            time_zone: lina::system_time_zone(),
            properties: HashMap::new(),
        }
    }
}

/// The compiled programs and the engine that compiles them. Shared by all
/// connections of a socket server.
pub struct Server {
    engine: Engine,
    programs: Mutex<HashMap<String, lina::Script>>,
    next_handle: AtomicU64,
    defaults: Defaults,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompileParams {
    source: String,
    name: Option<String>,
    #[serde(default)]
    options: CompileOptions,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CompileOptions {
    timeout_ms: Option<u64>,
    max_memory_bytes: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandleParams {
    handle: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadParams {
    /// A compiled program from `serialize`, in base64.
    program: String,
}

// Keep the pre-read bounded independently of the configured frame limit.
const INLINE_BYTES: usize = 8192;

/// Chunk size used when streaming binary payloads in `run_stream`.
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunParams {
    handle: String,
    #[serde(default)]
    inputs: Vec<InputParam>,
    #[serde(default)]
    options: Option<RunOptionParams>,
}

/// Keep the last validated stream header per connection. Only the numeric
/// request id can vary. Each call still looks up its handle, applies limits
/// and consumes a fresh payload. Never retain extra inputs or properties.
struct StreamHeader {
    suffix: Vec<u8>,
    params: RunStreamParams,
}

impl StreamHeader {
    fn split(body: &[u8]) -> Option<(u64, &[u8])> {
        let rest = body.strip_prefix(br#"{"jsonrpc":"2.0","id":"#)?;
        let end = rest.iter().position(|b| !b.is_ascii_digit())?;
        let id = serde_json::from_slice(&rest[..end]).ok()?;
        Some((id, &rest[end..]))
    }
}

/// The common case can be decoded straight into its typed parameters.
/// Keep the general JSON-RPC parser for other methods, notifications,
/// non-integer ids and diagnostics (including recovery of stream framing).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StreamCall<'a> {
    jsonrpc: &'a str,
    id: u64,
    method: &'a str,
    params: RunStreamParams,
}

// Only one request lives on the stack at a time. Boxing the common
// variant would require a heap allocation on every streamed call.
#[allow(clippy::large_enum_variant)]
enum Call {
    Stream(Result<RunStreamParams, RpcError>),
    Other(String, Json),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunStreamParams {
    #[serde(default)]
    inline: bool,
    handle: String,
    payload_mime: Option<String>,
    #[serde(default)]
    inputs: Vec<InputParam>,
    #[serde(default)]
    options: Option<RunOptionParams>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputParam {
    name: String,
    data: String,
    mime: Option<String>,
}

#[derive(Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunOptionParams {
    timeout_ms: Option<u64>,
    max_steps: Option<u64>,
    max_call_depth: Option<u64>,
    max_string_bytes: Option<u64>,
    max_collection_len: Option<u64>,
    max_output_bytes: Option<u64>,
    max_json_depth: Option<u64>,
    max_memory_bytes: Option<u64>,
    time_zone: Option<String>,
    fixed_clock_ms: Option<i64>,
    random_seed: Option<u64>,
    properties: Option<serde_json::Map<String, Json>>,
}

fn params<T: for<'de> Deserialize<'de>>(params: Json) -> Result<T, RpcError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params)
        .map_err(|error| RpcError::invalid_params(format!("invalid params: {error}")))
}

fn saturating_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warn",
        LogLevel::Error => "error",
    }
}

fn kind_name(kind: lina::ErrorClass) -> &'static str {
    match kind {
        lina::ErrorClass::Io => "io",
        lina::ErrorClass::Syntax => "syntax",
        lina::ErrorClass::Compile => "compile",
        lina::ErrorClass::Runtime(_) => "runtime",
        lina::ErrorClass::Format => "format",
    }
}

/// A compile or run error of a script, with its diagnostic in `data`.
fn script_error(error: &lina::Error, source: Option<&str>) -> RpcError {
    RpcError::new(rpc::SCRIPT_ERROR, error.message.clone()).with_data(json!({
        "code": error.code,
        "kind": kind_name(error.kind),
        "message": error.message,
        // An error outside any module (an input or output format error)
        // has none, as `file` is null in `--diagnostics json`.
        "module": Some(error.module.as_str()).filter(|module| !module.is_empty()),
        "line": error.location.map(|location| location.line),
        "column": error.location.map(|location| location.column),
        "help": error.help,
        "data_path": error.data_path,
        "rendered": lina::render(error, source),
    }))
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned())
}

fn time_zone(name: &str) -> Result<TimeZone, RpcError> {
    if name.eq_ignore_ascii_case("system") {
        return Ok(lina::system_time_zone());
    }
    lina::time_zone(name).map_err(|error| {
        RpcError::invalid_params(error.message.clone())
            .with_data(json!({"code": CODE_INVALID_OPTION, "message": error.message}))
    })
}

impl Server {
    pub fn new(roots: Vec<PathBuf>, defaults: Defaults) -> Server {
        let engine = if roots.is_empty() {
            Engine::new()
        } else {
            Engine::with_module_roots(roots)
        };
        Server {
            engine,
            programs: Mutex::new(HashMap::new()),
            next_handle: AtomicU64::new(1),
            defaults,
        }
    }

    fn parse_request(
        body: &[u8],
        last: &mut Option<StreamHeader>,
    ) -> Result<(Option<Json>, Call), Reply> {
        // Serde also accepts positional arrays for structs. Only try an
        // object here, and bound the extra work on large compile requests.
        if body.len() <= 1024 && body.first() == Some(&b'{') {
            let split = StreamHeader::split(body);
            if let Some((id, suffix)) = split
                && let Some(previous) = last
                && previous.suffix == suffix
            {
                return Ok((Some(id.into()), Call::Stream(Ok(previous.params.clone()))));
            }
            if let Ok(StreamCall {
                jsonrpc: "2.0",
                id,
                method: "run_stream",
                params,
            }) = serde_json::from_slice(body)
            {
                if let Some((_, suffix)) = split
                    && params.inputs.is_empty()
                    && params
                        .options
                        .as_ref()
                        .is_none_or(|o| o.properties.is_none())
                {
                    *last = Some(StreamHeader {
                        suffix: suffix.to_vec(),
                        params: params.clone(),
                    });
                }
                return Ok((Some(id.into()), Call::Stream(Ok(params))));
            }
        }
        let reply = |response| {
            Err(Reply {
                response: Some(response),
                shutdown: false,
            })
        };
        let request: Json = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(error) => {
                return reply(error_response(
                    Json::Null,
                    RpcError::new(rpc::PARSE_ERROR, format!("invalid JSON: {error}")),
                ));
            }
        };
        let Json::Object(mut request) = request else {
            return reply(error_response(
                Json::Null,
                RpcError::new(
                    rpc::INVALID_REQUEST,
                    "a request must be a JSON object (batches are not supported)",
                ),
            ));
        };
        let id = request.remove("id");
        if let Some(id) = &id
            && !matches!(id, Json::Null | Json::String(_) | Json::Number(_))
        {
            return reply(error_response(
                Json::Null,
                RpcError::new(rpc::INVALID_REQUEST, "`id` must be a string or a number"),
            ));
        }
        let response_id = id.clone().unwrap_or(Json::Null);
        if request
            .get("jsonrpc")
            .is_some_and(|version| version != "2.0")
        {
            return reply(error_response(
                response_id,
                RpcError::new(rpc::INVALID_REQUEST, "`jsonrpc` must be \"2.0\""),
            ));
        }
        let Some(Json::String(method)) = request.remove("method") else {
            return reply(error_response(
                response_id,
                RpcError::new(rpc::INVALID_REQUEST, "`method` must be a string"),
            ));
        };
        let params = request.remove("params").unwrap_or(Json::Null);
        let call = if method == "run_stream" {
            Call::Stream(self::params(params))
        } else {
            Call::Other(method, params)
        };
        Ok((id, call))
    }

    #[cfg(test)]
    fn handle(&self, body: &[u8]) -> Reply {
        self.handle_io(
            body,
            &mut io::empty(),
            &mut io::sink(),
            &mut [0; INLINE_BYTES + 1],
            &mut None,
        )
        .unwrap()
    }

    fn chunk_limit(&self) -> usize {
        STREAM_CHUNK_BYTES.min(self.defaults.max_message_bytes)
    }

    fn handle_io(
        &self,
        body: &[u8],
        reader: &mut impl Read,
        writer: &mut impl Write,
        inline: &mut [u8; INLINE_BYTES + 1],
        last: &mut Option<StreamHeader>,
    ) -> io::Result<Reply> {
        let (id, call) = match Self::parse_request(body, last) {
            Ok(request) => request,
            Err(reply) => return Ok(reply),
        };
        let respond = id.is_some();
        let response_id = id.unwrap_or(Json::Null);
        let shutdown = matches!(&call, Call::Other(method, _) if method == "shutdown");
        let outcome = match call {
            Call::Stream(params) => {
                let mut input = ChunkedReader::new(reader, self.chunk_limit());
                let mut output = ChunkedWriter::new(respond.then_some(writer), self.chunk_limit());
                let result = catch_unwind(AssertUnwindSafe(|| {
                    let params = params?;
                    if params.inline {
                        // The client may write synchronously. Read through the zero
                        // frame before producing even the first byte of output.
                        let limit = INLINE_BYTES.min(self.chunk_limit());
                        let mut len = 0;
                        loop {
                            let n = input
                                .read(&mut inline[len..])
                                .map_err(|e| RpcError::invalid_params(e.to_string()))?;
                            if n == 0 {
                                break;
                            }
                            len += n;
                            if len > limit {
                                return Err(RpcError::invalid_params(
                                    "inline payload exceeds max_inline_bytes",
                                ));
                            }
                        }
                        // One final flush sends small data, EOF and response together.
                        output.defer_flush = true;
                        self.run_stream(params, &mut &inline[..len], &mut output)
                    } else {
                        self.run_stream(params, &mut input, &mut output)
                    }
                }));
                // Even an unknown handle or invalid params must consume exactly
                // this payload before the next request can be read.
                // Reuse the connection scratch space for the drain. A
                // complete inline request has already consumed EOF.
                while input.read(inline)? != 0 {}
                output.finish()?;
                result
            }
            Call::Other(method, params) => catch_unwind(AssertUnwindSafe(|| {
                if !matches!(params, Json::Null | Json::Object(_)) {
                    return Err(RpcError::invalid_params("`params` must be an object"));
                }
                self.dispatch(&method, params).map(ResponseBody::Result)
            })),
        }
        .unwrap_or_else(|payload| {
            let message = format!("Lina panicked: {}", panic_message(payload.as_ref()));
            Err(RpcError::new(rpc::INTERNAL_ERROR, message.clone())
                .with_data(json!({"code": CODE_PANIC, "kind": "internal", "message": message})))
        });
        let response = Response {
            jsonrpc: "2.0",
            id: response_id,
            body: outcome.unwrap_or_else(ResponseBody::Error),
        };
        if !respond {
            self.discard_handle(&response);
        }
        Ok(Reply {
            response: respond.then_some(response),
            shutdown,
        })
    }

    // Only compile and load create handles. If the caller never gets
    // the reply there is nobody to call `release`.
    fn discard_handle(&self, response: &Response) {
        if let ResponseBody::Result(result) = &response.body
            && let Some(handle) = result["handle"].as_str()
        {
            self.programs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(handle);
        }
    }

    fn dispatch(&self, method: &str, params: Json) -> Result<Json, RpcError> {
        match method {
            "compile" => self.compile(self::params(params)?),
            "run" => self.run(self::params(params)?),
            "release" => self.release(self::params(params)?),
            "serialize" => self.serialize(self::params(params)?),
            "load" => self.load(self::params(params)?),
            "version" => Ok(json!({
                "lina": env!("CARGO_PKG_VERSION"),
                "protocol": PROTOCOL_VERSION,
                "max_chunk_bytes": self.chunk_limit(),
                "max_inline_bytes": INLINE_BYTES.min(self.chunk_limit()),
            })),
            "shutdown" => Ok(Json::Null),
            other => Err(RpcError::new(
                rpc::METHOD_NOT_FOUND,
                format!("unknown method `{other}`"),
            )),
        }
    }

    fn compile(&self, params: CompileParams) -> Result<Json, RpcError> {
        let mut limits = self.defaults.limits.clone();
        if let Some(ms) = params.options.timeout_ms {
            limits.timeout = Some(Duration::from_millis(ms));
        }
        if let Some(bytes) = params.options.max_memory_bytes {
            limits.max_memory_bytes = bytes;
        }
        // Each request gets a fresh deadline and memory counter.
        let engine = self.engine.clone().within_limits(&limits);
        let compiled = match &params.name {
            Some(name) => engine.compile_named(&params.source, name),
            None => engine.compile(&params.source),
        };
        let script = compiled.map_err(|error| script_error(&error, Some(&params.source)))?;
        Ok(self.register(script))
    }

    /// The compiled program of a handle, in base64, for `load`.
    fn serialize(&self, params: HandleParams) -> Result<Json, RpcError> {
        let script = self.script(&params.handle)?;
        let bytes = script
            .to_bytes()
            .map_err(|error| script_error(&error, None))?;
        Ok(json!({"program": BASE64.encode(bytes)}))
    }

    /// Loads a program from `serialize`, without compiling.
    fn load(&self, params: LoadParams) -> Result<Json, RpcError> {
        let bytes = BASE64.decode(params.program.as_bytes()).map_err(|error| {
            RpcError::invalid_params(format!("`program` is not valid base64: {error}"))
        })?;
        let script = self
            .engine
            .load(&bytes)
            .map_err(|error| script_error(&error, None))?;
        Ok(self.register(script))
    }

    /// Keeps a script under a new handle and describes it.
    fn register(&self, script: lina::Script) -> Json {
        let inputs: Vec<Json> = script
            .inputs()
            .into_iter()
            .map(|input| json!({"name": input.name, "mime": input.mime}))
            .collect();
        let output = script.output().map(|output| json!({"mime": output.mime}));
        let requests_streaming = script.requests_streaming();
        let projection = script.projection_plan();
        let handle = format!("h{}", self.next_handle.fetch_add(1, Ordering::Relaxed));
        self.programs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(handle.clone(), script);
        let mut result = json!({"handle": handle, "inputs": inputs, "output": output, "requests_streaming": requests_streaming});
        if let Some(plan) = projection {
            result["projection_plan"] = json!(plan);
        }
        result
    }

    fn script(&self, handle: &str) -> Result<lina::Script, RpcError> {
        self.programs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(handle)
            .cloned()
            .ok_or_else(|| unknown_handle(handle))
    }

    fn release(&self, params: HandleParams) -> Result<Json, RpcError> {
        self.programs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&params.handle)
            .map(|_| json!({"released": true}))
            .ok_or_else(|| unknown_handle(&params.handle))
    }

    fn inputs<'a>(params: Vec<InputParam>, streamed_payload: bool) -> Result<Inputs<'a>, RpcError> {
        let mut inputs = Inputs::new();
        let mut names = std::collections::HashSet::new();
        if streamed_payload {
            names.insert("payload".to_owned());
        }
        for input in params {
            // A second input of the same name would replace the first.
            if !names.insert(input.name.clone()) {
                return Err(RpcError::invalid_params(format!(
                    "the input `{}` is given twice",
                    input.name
                )));
            }
            let bytes = BASE64.decode(input.data.as_bytes()).map_err(|error| {
                RpcError::invalid_params(format!(
                    "input `{}`: `data` is not valid base64: {error}",
                    input.name
                ))
            })?;
            inputs = inputs.bytes(input.name, bytes, input.mime.as_deref());
        }
        Ok(inputs)
    }

    fn run(&self, params: RunParams) -> Result<Json, RpcError> {
        let script = self.script(&params.handle)?;
        let inputs = Self::inputs(params.inputs, false)?;
        let logs: LogEntries = Arc::new(Mutex::new(Vec::new()));
        let options = self.run_options(&script, params.options.unwrap_or_default(), &logs, true)?;
        let result = script.run(inputs, &options);
        drop(options);
        let logs = collect_logs(&logs);
        match result {
            Ok(output) => Ok(json!({
                "output": BASE64.encode(&output.bytes),
                "mime": output.mime,
                "logs": logs,
            })),
            Err(error) => {
                let mut error = script_error(&error, Some(script.source()));
                if let Some(data) = &mut error.data {
                    data["logs"] = Json::Array(logs);
                }
                Err(error)
            }
        }
    }

    fn run_stream<R: Read, W: Write>(
        &self,
        params: RunStreamParams,
        payload_reader: &mut R,
        output_writer: &mut W,
    ) -> Result<ResponseBody, RpcError> {
        let script = self.script(&params.handle)?;
        let inputs = Self::inputs(params.inputs, true)?.reader(
            "payload",
            payload_reader,
            params.payload_mime.as_deref(),
        );
        let logs: LogEntries = Arc::new(Mutex::new(Vec::new()));
        let options =
            self.run_options(&script, params.options.unwrap_or_default(), &logs, false)?;
        let result = script.run_to(inputs, output_writer, &options);
        drop(options);
        let logs = collect_logs(&logs);
        match result {
            Ok(info) => Ok(ResponseBody::Stream(StreamResult {
                mime: info.mime,
                streamed: info.streamed,
                logs,
            })),
            Err(error) => {
                let mut error = script_error(&error, Some(script.source()));
                if let Some(data) = &mut error.data {
                    data["logs"] = Json::Array(logs);
                }
                Err(error)
            }
        }
    }

    fn run_options(
        &self,
        script: &lina::Script,
        options: RunOptionParams,
        logs: &LogEntries,
        clamp_output_for_frame: bool,
    ) -> Result<RunOptions, RpcError> {
        let mut limits = self.defaults.limits.clone();
        if let Some(timeout) = options.timeout_ms {
            limits.timeout = Some(Duration::from_millis(timeout));
        }
        if let Some(steps) = options.max_steps {
            limits.max_steps = steps;
        }
        if let Some(depth) = options.max_call_depth {
            limits.max_call_depth = saturating_usize(depth);
        }
        if let Some(size) = options.max_string_bytes {
            limits.max_string_bytes = saturating_usize(size);
        }
        if let Some(items) = options.max_collection_len {
            limits.max_collection_len = saturating_usize(items);
        }
        if let Some(size) = options.max_output_bytes {
            limits.max_output_bytes = size;
        }
        if let Some(depth) = options.max_json_depth {
            limits.max_json_depth = saturating_usize(depth);
        }
        if let Some(size) = options.max_memory_bytes {
            limits.max_memory_bytes = size;
        }
        // When the output travels in one JSON frame in base64, stop the writer
        // before collecting an output that could never fit.
        if clamp_output_for_frame {
            let max_raw_bytes = (self.defaults.max_message_bytes as u64 / 4).saturating_mul(3);
            limits.max_output_bytes = limits.max_output_bytes.min(max_raw_bytes);
        }
        let time_zone = match &options.time_zone {
            Some(name) => time_zone(name)?,
            None => self.defaults.time_zone.clone(),
        };
        let now = match options.fixed_clock_ms {
            Some(millis) => Some(
                jiff::Timestamp::from_millisecond(millis)
                    .map_err(|error| {
                        RpcError::invalid_params(format!("fixed_clock_ms: {error}")).with_data(
                            json!({"code": CODE_INVALID_OPTION, "message": error.to_string()}),
                        )
                    })?
                    .to_zoned(time_zone.clone()),
            ),
            None => None,
        };
        let mut properties = self.defaults.properties.clone();
        for (name, value) in options.properties.unwrap_or_default() {
            let text = match value {
                Json::String(text) => text,
                Json::Number(number) => number.to_string(),
                Json::Bool(flag) => flag.to_string(),
                _ => {
                    return Err(RpcError::invalid_params(format!(
                        "property `{name}` must be a string, number or boolean"
                    )));
                }
            };
            properties.insert(name, text);
        }
        // The update keeps this compiling when the host gains fields.
        #[allow(clippy::needless_update)]
        // `readUrl("classpath://…")` reads from the module roots.
        let host = StandardHost {
            log: LogSink::Memory(Arc::clone(logs)),
            privileges: self.defaults.privileges,
            properties,
            ..StandardHost::default()
        }
        .with_classpath_of(script);
        Ok(RunOptions {
            limits,
            now,
            time_zone,
            host: Arc::new(host),
            random_seed: options.random_seed,
            ..RunOptions::default()
        })
    }
}

fn collect_logs(logs: &LogEntries) -> Vec<Json> {
    std::mem::take(&mut *logs.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
        .into_iter()
        .map(|(level, prefix, text): (LogLevel, String, String)| {
            json!({
                "level": level_name(level),
                "prefix": prefix,
                "text": text,
            })
        })
        .collect()
}

fn unknown_handle(handle: &str) -> RpcError {
    let message = format!("unknown handle `{handle}`");
    RpcError::invalid_params(message.clone())
        .with_data(json!({"code": CODE_UNKNOWN_HANDLE, "message": message}))
}

/// How a stream of requests ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ending {
    /// The client closed its side between frames.
    Eof,
    /// A `shutdown` request was answered.
    Shutdown,
    /// A frame could not be read, or a response could not be written.
    Broken,
}

/// Collect a response up to the frame limit, including logs and the
/// overhead of JSON escaping. No part of a failed frame reaches the wire.
struct ResponseFrame {
    bytes: Vec<u8>,
    limit: usize,
}

impl ResponseFrame {
    fn encode(&mut self, response: &mut Response) -> serde_json::Result<()> {
        self.bytes.clear();
        let result = serde_json::to_writer(&mut *self, &response);
        // The optional compile/load hint must never cost the caller its handle.
        if result.is_err()
            && let ResponseBody::Result(Json::Object(fields)) = &mut response.body
            && fields.remove("projection_plan").is_some()
        {
            self.bytes.clear();
            return serde_json::to_writer(self, &response);
        }
        result
    }
}

impl Write for ResponseFrame {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.bytes.len() {
            return Err(io::Error::other("response exceeds the frame limit"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Reads a stream of 4-byte length-prefixed raw binary chunks ending with a
/// 0-length EOF frame.
struct ChunkedReader<'a, R: Read> {
    chunk: io::Take<&'a mut R>,
    limit: usize,
    eof: bool,
    failed: bool,
}

impl<'a, R: Read> ChunkedReader<'a, R> {
    fn new(inner: &'a mut R, limit: usize) -> Self {
        Self {
            chunk: inner.take(0),
            limit,
            eof: false,
            failed: false,
        }
    }
}

impl<R: Read> Read for ChunkedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.failed {
            return Err(io::Error::other("stream framing lost"));
        }
        if self.eof || buf.is_empty() {
            return Ok(0);
        }
        // A framing error is terminal, even if the script catches a read
        // error. The drain after execution must never parse a partial frame.
        self.failed = true;
        if self.chunk.limit() == 0 {
            let mut header = [0; 4];
            self.chunk.get_mut().read_exact(&mut header)?;
            let len = u64::from(u32::from_be_bytes(header));
            if len > self.limit as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "stream chunk of {len} bytes exceeds limit of {} bytes",
                        self.limit
                    ),
                ));
            }
            if len == 0 {
                self.eof = true;
                self.failed = false;
                return Ok(0);
            }
            self.chunk.set_limit(len);
        }
        loop {
            match self.chunk.read(buf) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "stream ended inside a chunk",
                    ));
                }
                Ok(n) => {
                    self.failed = false;
                    return Ok(n);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }
}

/// A notification consumes its payload but emits no frames, including EOF.
struct ChunkedWriter<'a, W: Write> {
    inner: Option<&'a mut W>,
    limit: usize,
    buf: Vec<u8>,
    failed: bool,
    defer_flush: bool,
}

impl<'a, W: Write> ChunkedWriter<'a, W> {
    fn new(inner: Option<&'a mut W>, limit: usize) -> Self {
        Self {
            inner,
            limit,
            // Small replies need only a fraction of a full 64 KiB chunk.
            // Grow on demand without changing the negotiated frame size.
            buf: Vec::with_capacity(limit.min(1024)),
            failed: false,
            defer_flush: false,
        }
    }

    fn finish(mut self) -> io::Result<()> {
        self.flush()?;
        if let Some(writer) = self.inner {
            if self.defer_flush {
                append_frame(writer, &[])?;
            } else {
                write_frame(writer, &[])?;
            }
        }
        Ok(())
    }
}

impl<W: Write> Write for ChunkedWriter<'_, W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.inner.is_none() {
            return Ok(data.len());
        }
        let count = data.len().min(self.limit.saturating_sub(self.buf.len()));
        self.buf.extend_from_slice(data.split_at(count).0);
        if self.buf.len() == self.limit {
            self.flush()?;
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("stream writer already failed"));
        }
        if let Some(writer) = &mut self.inner
            && !self.buf.is_empty()
        {
            self.failed = true;
            append_frame(*writer, &self.buf)?;
            if !self.defer_flush {
                writer.flush()?;
            }
            self.failed = false;
            self.buf.clear();
        }
        Ok(())
    }
}

/// Serves requests from `reader` until it ends, in order.
pub fn serve_stream(server: &Server, reader: &mut impl Read, writer: &mut impl Write) -> Ending {
    let limit = server.defaults.max_message_bytes;
    // Process requests serially and expose only the bytes read this time.
    // The extra byte detects oversized inline payloads before execution.
    let mut inline = [0; INLINE_BYTES + 1];
    let mut last = None;
    let mut frame = ResponseFrame {
        bytes: Vec::new(),
        limit,
    };
    loop {
        let body = match read_frame(reader, limit) {
            Ok(Some(body)) => body,
            Ok(None) => return Ending::Eof,
            Err(error) => {
                eprintln!("lina serve: {error}");
                let code = match error {
                    FrameError::TooLarge { .. } => rpc::INVALID_REQUEST,
                    _ => rpc::PARSE_ERROR,
                };
                let response = error_response(Json::Null, RpcError::new(code, error.to_string()));
                let _ = write_frame(writer, json!(response).to_string().as_bytes());
                return Ending::Broken;
            }
        };
        let reply = match server.handle_io(&body, reader, writer, &mut inline, &mut last) {
            Ok(reply) => reply,
            Err(error) => {
                eprintln!("lina serve: broken stream: {error}");
                return Ending::Broken;
            }
        };
        if let Some(mut response) = reply.response {
            if frame.encode(&mut response).is_err() {
                server.discard_handle(&response);
                let error = RpcError::new(
                    rpc::INTERNAL_ERROR,
                    format!("the response exceeds {limit} bytes"),
                );
                let error = error_response(response.id.clone(), error);
                frame.bytes = json!(error).to_string().into_bytes();
            }
            if let Err(error) = write_frame(writer, &frame.bytes) {
                server.discard_handle(&response);
                eprintln!("lina serve: cannot write a response: {error}");
                return Ending::Broken;
            }
            // Do not retain large results on long-lived connections.
            if frame.bytes.capacity() > STREAM_CHUNK_BYTES {
                frame.bytes = Vec::new();
            }
        }
        if reply.shutdown {
            return Ending::Shutdown;
        }
    }
}

pub fn main(args: ServeArgs) -> Exit {
    match start(args) {
        Ok(exit) => exit,
        Err(diagnostic) => {
            diagnostic.eprint(DiagnosticFormat::Text);
            diagnostic.exit
        }
    }
}

fn start(args: ServeArgs) -> Result<Exit, Diagnostic> {
    let mut defaults = Defaults {
        max_message_bytes: args.max_message_bytes.min(u32::MAX as usize),
        limits: args.limits.limits(),
        privileges: args.access.privileges(),
        properties: crate::run::read_properties(&args.properties)?,
        ..Defaults::default()
    };
    if let Some(zone) = &args.time_zone {
        defaults.time_zone = lina::time_zone(zone)
            .map_err(|error| Diagnostic::from_error(&error, None).with_exit(Exit::Usage))?;
    }
    let server = Arc::new(Server::new(args.access.module_roots(&args.path), defaults));
    match args.socket {
        Some(path) => serve_socket(server, path),
        None => {
            let worker = std::thread::Builder::new()
                .name("lina-serve".to_owned())
                .stack_size(STACK_SIZE)
                .spawn(move || {
                    let mut reader = io::stdin().lock();
                    let mut writer = io::BufWriter::new(io::stdout().lock());
                    serve_stream(&server, &mut reader, &mut writer)
                })
                .map_err(|error| io_failure(format!("cannot start the worker: {error}")))?;
            Ok(match worker.join() {
                Ok(Ending::Eof | Ending::Shutdown) => Exit::Ok,
                Ok(Ending::Broken) | Err(_) => Exit::Input,
            })
        }
    }
}

fn io_failure(message: String) -> Diagnostic {
    Diagnostic::cli(codes::INPUT, Exit::Input, message)
}

#[cfg(unix)]
fn serve_socket(server: Arc<Server>, path: PathBuf) -> Result<Exit, Diagnostic> {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    // Replace a stale socket, but never another kind of file.
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if !metadata.file_type().is_socket() {
            return Err(Diagnostic::cli(
                codes::USAGE,
                Exit::Usage,
                format!("{} exists and is not a socket", path.display()),
            ));
        }
        match UnixStream::connect(&path) {
            Ok(_) => return Err(io_failure(format!("{} is already in use", path.display()))),
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                std::fs::remove_file(&path).map_err(|error| {
                    io_failure(format!("cannot remove {}: {error}", path.display()))
                })?;
            }
            Err(error) => {
                return Err(io_failure(format!(
                    "cannot check {}: {error}",
                    path.display()
                )));
            }
        }
    }
    // Set the mode at creation, before another user could connect. This
    // runs before starting any connection threads.
    let old_mask = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o177));
    let listener = UnixListener::bind(&path);
    rustix::process::umask(old_mask);
    let listener = listener
        .map_err(|error| io_failure(format!("cannot listen on {}: {error}", path.display())))?;
    let path = Arc::new(path);
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("lina serve: cannot accept a connection: {error}");
                continue;
            }
        };
        // The listener owns one reference and each connection owns one.
        // Only this loop starts connections, so the count can only fall
        // between this check and the clone.
        if Arc::strong_count(&server) > MAX_CONNECTIONS {
            continue;
        }
        if let Err(error) = stream
            .set_read_timeout(Some(SOCKET_TIMEOUT))
            .and_then(|()| stream.set_write_timeout(Some(SOCKET_TIMEOUT)))
        {
            eprintln!("lina serve: cannot set connection timeouts: {error}");
            continue;
        }
        let server = Arc::clone(&server);
        let path = Arc::clone(&path);
        let spawned = std::thread::Builder::new()
            .name("lina-serve-connection".to_owned())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                let Ok(mut reader) = stream.try_clone() else {
                    return;
                };
                let mut writer = io::BufWriter::new(stream);
                if serve_stream(&server, &mut reader, &mut writer) == Ending::Shutdown {
                    let _ = std::fs::remove_file(path.as_path());
                    std::process::exit(0);
                }
            });
        if let Err(error) = spawned {
            eprintln!("lina serve: cannot start a connection thread: {error}");
        }
    }
    Ok(Exit::Ok)
}

#[cfg(not(unix))]
fn serve_socket(_server: Arc<Server>, _path: PathBuf) -> Result<Exit, Diagnostic> {
    Err(Diagnostic::cli(
        codes::USAGE,
        Exit::Usage,
        "--socket needs Unix domain sockets, which this platform lacks",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(body: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, body).unwrap();
        bytes
    }

    #[test]
    fn frames_round_trip() {
        let mut bytes = frame(b"{\"a\":1}");
        bytes.extend(frame(b""));
        assert_eq!(&bytes[..4], &[0, 0, 0, 7]);
        let mut reader = bytes.as_slice();
        assert_eq!(read_frame(&mut reader, 100).unwrap().unwrap(), b"{\"a\":1}");
        assert_eq!(read_frame(&mut reader, 100).unwrap().unwrap(), b"");
        assert!(read_frame(&mut reader, 100).unwrap().is_none());
    }

    #[test]
    fn rejects_truncated_and_oversized_frames() {
        let mut reader: &[u8] = &[0, 0];
        assert!(matches!(
            read_frame(&mut reader, 100),
            Err(FrameError::Truncated)
        ));
        let mut reader: &[u8] = &[0, 0, 0, 5, b'a'];
        assert!(matches!(
            read_frame(&mut reader, 100),
            Err(FrameError::Truncated)
        ));
        let mut reader: &[u8] = &[0, 0, 1, 0];
        assert!(matches!(
            read_frame(&mut reader, 100),
            Err(FrameError::TooLarge { length: 256, .. })
        ));
    }

    fn call(server: &Server, request: Json) -> Json {
        json!(
            server
                .handle(request.to_string().as_bytes())
                .response
                .unwrap()
        )
    }

    #[test]
    fn compile_and_load_share_the_resolved_projection() {
        let server = Server::new(Vec::new(), Defaults::default());
        let source = "%lina 0.1\ninput payload application/json streaming=true\noutput application/json indent=false\n---\n(payload filter ($.z >= 1.25 && $.ok == true)) map {n: sizeOf($.items), i: $$}";
        let compiled = call(
            &server,
            json!({"id":1, "method":"compile", "params":{"source":source}}),
        );
        let result = &compiled["result"];
        let plan = &result["projection_plan"];
        assert_eq!(plan["version"], 2, "{compiled}");
        assert_eq!(plan["input"], "Rows");
        assert_eq!(plan["indent"], false);
        assert_eq!(plan["fields"][0], json!({"name":"items", "size_only":true}));
        assert_eq!(
            plan["filters"][0]["And"][0]["Compare"],
            json!({
                "slot":2, "op":">=", "value":{"unscaled":125, "scale":2}
            })
        );
        assert_eq!(plan["output"]["Object"][1]["read"], "Index");
        let saved = call(
            &server,
            json!({"id":2, "method":"serialize", "params":{"handle":result["handle"]}}),
        );
        let loaded = call(
            &server,
            json!({"id":3, "method":"load", "params":saved["result"]}),
        );
        assert_eq!(loaded["result"]["projection_plan"], *plan);
    }

    #[test]
    fn document_projections_use_resolved_names_and_exact_integer_operands() {
        let server = Server::new(Vec::new(), Defaults::default());
        for (expression, input, output) in [
            (
                "payload + 7",
                "Number",
                json!({"Scalar":{"left":"Payload","op":"+","right":{"Integer":7}}}),
            ),
            (
                "{id:payload.id, cost:payload.qty * payload.price, count:sizeOf(payload.lines)}",
                "Object",
                json!({"Object":[
                    {"key":"id","read":{"Field":0}},
                    {"key":"cost","read":{"left":{"Field":1},"op":"*","right":{"Field":2}}},
                    {"key":"count","read":{"Size":3}}
                ]}),
            ),
        ] {
            let source =
                format!("%lina 0.1\noutput application/json indent=false\n---\n{expression}");
            let reply = call(
                &server,
                json!({"id":1,"method":"compile","params":{"source":source}}),
            );
            let result = &reply["result"];
            let plan = &result["projection_plan"];
            assert_eq!(plan["input"], input, "{reply}");
            assert_eq!(plan["version"], 2);
            assert_eq!(plan["output"], output);
            assert_eq!(plan["filters"], json!([]));
            let saved = call(
                &server,
                json!({"id":2,"method":"serialize","params":{"handle":result["handle"]}}),
            );
            let loaded = call(
                &server,
                json!({"id":3,"method":"load","params":saved["result"]}),
            );
            assert_eq!(loaded["result"]["projection_plan"], *plan);
        }
    }

    #[test]
    fn omits_unsafe_projections() {
        let server = Server::new(Vec::new(), Defaults::default());
        for body in [
            "output application/json skipNullOn=\"everywhere\"\n---\npayload map $.id",
            "output application/json writeAttributes=true\n---\npayload map $.id",
            "output application/json duplicateKeyAsArray=true\n---\npayload map $.id",
            "output application/json encoding=\"UTF-16\"\n---\npayload map $.id",
            "output application/csv\n---\npayload map {id: $.id}",
            "input payload application/csv\n---\npayload map $.id",
            "input payload: Array<Object>\n---\npayload map $.id",
            "input other application/json\n---\npayload map $.id",
            "---\npayload.items map $.id",
            "---\npayload map log($.id)",
            "---\npayload map $.id.^raw",
            "---\npayload map ($.id + other)",
            "input payload: Number\n---\npayload + 1",
            "input payload application/json streaming=true\n---\n{v:payload.v}",
            "output application/json skipNullOn=\"everywhere\"\n---\n{v:payload.v}",
            "output application/xml\n---\n{v:payload.v}",
            "var sizeOf = (a) -> 17\n---\n{n:sizeOf(payload.lines)}",
            "---\nsizeOf(payload.lines)",
            "---\n{v:log(payload.x)}",
            "---\n{x:payload.a.b}",
            "---\n{n:sizeOf(payload.a), v:payload.a}",
            "---\npayload + other",
            "---\npayload / 2",
            "---\npayload + 0.25",
            "---\npayload + 2147483648",
            "---\npayload.a * (payload.b + 1)",
            "---\npayload + payload.a",
        ] {
            let source = format!("%lina 0.1\n{body}");
            let reply = call(
                &server,
                json!({"id":1, "method":"compile", "params":{"source":source}}),
            );
            assert!(reply["result"]["handle"].is_string(), "{body}: {reply}");
            assert!(reply["result"].get("projection_plan").is_none(), "{body}");
        }
    }

    #[test]
    fn compiles_runs_and_releases() {
        let server = Server::new(Vec::new(), Defaults::default());
        let compiled = call(
            &server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "compile",
                   "params": {"source": "%lina 0.1\noutput application/json\n---\npayload.a + 1"}}),
        );
        let handle = compiled["result"]["handle"].clone();
        assert_eq!(compiled["result"]["output"]["mime"], "application/json");
        let ran = call(
            &server,
            json!({"id": 2, "method": "run", "params": {"handle": handle,
                   "inputs": [{"name": "payload", "data": BASE64.encode("{\"a\": 41}"),
                               "mime": "application/json"}]}}),
        );
        let output = BASE64
            .decode(ran["result"]["output"].as_str().unwrap())
            .unwrap();
        assert_eq!(output, b"42");
        let released = call(
            &server,
            json!({"id": 3, "method": "release", "params": {"handle": handle}}),
        );
        assert_eq!(released["result"]["released"], true);
        let again = call(
            &server,
            json!({"id": 4, "method": "release", "params": {"handle": handle}}),
        );
        assert_eq!(again["error"]["data"]["code"], CODE_UNKNOWN_HANDLE);
    }

    const FIVE_COLUMNS: &str = "payload map {a: $.a,b:$.b,c:$.c,d:$.d,e:$.e}";

    fn small_server() -> Server {
        Server::new(
            Vec::new(),
            Defaults {
                max_message_bytes: 512,
                ..Defaults::default()
            },
        )
    }

    fn assert_compact_handle(server: &Server, bytes: &[u8]) {
        let reply = serde_json::from_slice::<Json>(bytes).unwrap();
        let result = &reply["result"];
        assert!(result.get("projection_plan").is_none());
        let handle = result["handle"].as_str().expect("expected a handle");
        assert!(server.script(handle).unwrap().projection_plan().is_some());
    }

    #[test]
    fn compile_omits_oversized_projection() {
        let server = small_server();
        let request = json!({"id":1,"method":"compile","params":{"source":FIVE_COLUMNS}});
        let wire = frame(request.to_string().as_bytes());
        let mut out = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut wire.as_slice(), &mut out),
            Ending::Eof
        );
        assert_compact_handle(
            &server,
            &read_frame(&mut out.as_slice(), 512).unwrap().unwrap(),
        );
    }

    #[test]
    fn load_omits_oversized_projection() {
        let server = small_server();
        let compiled = call(
            &server,
            json!({"id":1,"method":"compile","params":{"source":FIVE_COLUMNS}}),
        );
        let saved = call(
            &server,
            json!({"id":2,"method":"serialize","params":{"handle":compiled["result"]["handle"]}}),
        );
        // The base64 program itself exceeds 512 bytes. Dispatch directly to
        // exercise the same bounded response writer without relaxing read_frame.
        let request = json!({"id":3,"method":"load","params":saved["result"]});
        let mut response = server
            .handle(request.to_string().as_bytes())
            .response
            .unwrap();
        assert!(json!(&response)["result"]["projection_plan"].is_object());
        let mut frame = ResponseFrame {
            bytes: Vec::new(),
            limit: server.defaults.max_message_bytes,
        };
        frame.encode(&mut response).unwrap();
        assert_compact_handle(&server, &frame.bytes);
    }

    #[test]
    fn no_unreachable_handles_after_notifications_or_oversize_responses() {
        let server = Server::new(
            Vec::new(),
            Defaults {
                max_message_bytes: 64,
                ..Defaults::default()
            },
        );
        let body = br#"{"method":"compile","params":{"source":"1"}}"#;
        assert!(server.handle(body).response.is_none());
        let mut bytes = Vec::new();
        write_frame(
            &mut bytes,
            br#"{"id":1,"method":"compile","params":{"source":"1"}}"#,
        )
        .unwrap();
        let mut output = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut bytes.as_slice(), &mut output),
            Ending::Eof
        );
        let reply = read_frame(&mut output.as_slice(), 1024).unwrap().unwrap();
        assert_eq!(
            serde_json::from_slice::<Json>(&reply).unwrap()["error"]["code"],
            rpc::INTERNAL_ERROR
        );
        assert!(server.programs.lock().unwrap().is_empty());
    }

    #[test]
    fn reports_protocol_errors() {
        let server = Server::new(Vec::new(), Defaults::default());
        let parse = json!(server.handle(b"{nope").response.unwrap());
        assert_eq!(parse["error"]["code"], rpc::PARSE_ERROR);
        assert_eq!(parse["id"], Json::Null);
        let batch = call(&server, json!([]));
        assert_eq!(batch["error"]["code"], rpc::INVALID_REQUEST);
        let unknown = call(&server, json!({"id": "x", "method": "nope"}));
        assert_eq!(unknown["error"]["code"], rpc::METHOD_NOT_FOUND);
        assert_eq!(unknown["id"], "x");
        let invalid = call(&server, json!({"id": 1, "method": "compile", "params": {}}));
        assert_eq!(invalid["error"]["code"], rpc::INVALID_PARAMS);
        let compiled = call(
            &server,
            json!({"id": 2, "method": "compile", "params": {"source": "payload"}}),
        );
        let input =
            json!({"name": "payload", "data": BASE64.encode("1"), "mime": "application/json"});
        let twice = call(
            &server,
            json!({"id": 3, "method": "run", "params": {
                "handle": compiled["result"]["handle"], "inputs": [input, input]}}),
        );
        assert_eq!(twice["error"]["code"], rpc::INVALID_PARAMS, "{twice}");
        let notification = server.handle(br#"{"method": "version"}"#);
        assert!(notification.response.is_none());
    }

    #[test]
    fn repeated_stream_headers_validate_the_id_and_all_options() {
        let mut last = None;
        let request = |id: &str, extra: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"method":"run_stream","params":{{"handle":"h1"{extra}}}}}"#
            )
        };
        for (id, steps) in [(9, 3), (10, 3), (u64::MAX, 4), (0, 3)] {
            let text = request(
                &id.to_string(),
                &format!(r#","options":{{"max_steps":{steps}}}"#),
            );
            let Ok((Some(actual), Call::Stream(Ok(params)))) =
                Server::parse_request(text.as_bytes(), &mut last)
            else {
                panic!("expected a stream request");
            };
            assert_eq!(actual, id);
            assert_eq!(params.options.unwrap().max_steps, Some(steps));
        }
        let options = r#","options":{"max_steps":3}"#;
        for invalid in ["01", "123x", ""] {
            let text = request(invalid, options);
            assert!(Server::parse_request(text.as_bytes(), &mut last).is_err());
        }
        for extra in [
            r#","inputs":[{"name":"user","data":"eA=="}]"#,
            r#","options":{"properties":{"user":"private"}}"#,
        ] {
            let mut empty = None;
            let text = request("1", extra);
            assert!(Server::parse_request(text.as_bytes(), &mut empty).is_ok());
            assert!(empty.is_none());
        }
    }

    #[test]
    fn stream_headers_keep_json_rpc_ids_and_recover_after_invalid_params() {
        let server = Server::new(Vec::new(), Defaults::default());
        let compiled = call(
            &server,
            json!({"method":"compile", "id":1,
                "params":{"source":"%lina 0.1\noutput text/plain\n---\npayload"}}),
        );
        let params = json!({"handle":compiled["result"]["handle"],"payload_mime":"text/plain","inline":true});
        let mut wire = Vec::new();
        for request in [
            json!({"jsonrpc":"2.0","method":"run_stream","params":params}),
            json!({"jsonrpc":"2.0","method":"run_stream","id":9,"params":{"handle":"h","bogus":1}}),
            json!({"jsonrpc":"2.0","method":"run_stream","id":u64::MAX,"params":params}),
            json!({"jsonrpc":"2.0","method":"run_stream","id":"abc","params":params}),
            json!({"method":"run_stream","id":null,"params":params}),
        ] {
            wire.extend(frame(request.to_string().as_bytes()));
            wire.extend(frame(b"abc"));
            wire.extend(frame(b""));
        }
        wire.extend(frame(br#"{"jsonrpc":"2.0","method":"version","id":42}"#));
        let mut out = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut wire.as_slice(), &mut out),
            Ending::Eof
        );
        let mut reader = out.as_slice();
        let mut next = || read_frame(&mut reader, 65536).unwrap().unwrap();
        // The notification produces no frames. The invalid request has an
        // empty payload and an error, then normal inline calls resume.
        assert!(next().is_empty());
        let error: Json = serde_json::from_slice(&next()).unwrap();
        assert_eq!(error["id"], 9);
        assert_eq!(error["error"]["code"], rpc::INVALID_PARAMS);
        for id in [json!(u64::MAX), json!("abc"), Json::Null] {
            assert_eq!(next(), b"abc");
            assert!(next().is_empty());
            let reply: Json = serde_json::from_slice(&next()).unwrap();
            assert_eq!(reply["id"], id);
            assert!(reply.get("result").is_some());
        }
        let version: Json = serde_json::from_slice(&next()).unwrap();
        assert_eq!(version["id"], 42);
        assert!(version.get("result").is_some());
        assert!(reader.is_empty());
    }

    #[test]
    fn run_stream_streams_and_recovers_after_errors() {
        let server = Server::new(Vec::new(), Defaults::default());
        let compiled = call(
            &server,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "compile",
                "params": {
                    "source": "%lina 0.1\ninput payload application/json streaming=true\noutput application/json indent=false\n---\n(payload filter $.ok) map { id: $.id }"
                }
            }),
        );
        assert_eq!(compiled["result"]["requests_streaming"], true);
        let handle = compiled["result"]["handle"].as_str().unwrap().to_owned();

        let mut wire = Vec::new();
        // 1. Valid streaming request split across two chunks
        write_frame(
            &mut wire,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "run_stream",
                "params": { "handle": handle, "payload_mime": "application/json" }
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        write_frame(&mut wire, br#"[{"id":1,"ok":true},{"id":2,"#).unwrap();
        write_frame(&mut wire, br#""ok":false},{"id":3,"ok":true}]"#).unwrap();
        write_frame(&mut wire, &[]).unwrap();

        // 2. Unknown handle error with unread input chunks (must drain cleanly!)
        write_frame(
            &mut wire,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "run_stream",
                "params": { "handle": "h999", "payload_mime": "application/json" }
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        write_frame(&mut wire, br#"[{"id":1}]"#).unwrap();
        write_frame(&mut wire, &[]).unwrap();

        // 3. Follow-up normal RPC request on the same stream must still work
        write_frame(
            &mut wire,
            json!({"jsonrpc": "2.0", "id": 4, "method": "version"})
                .to_string()
                .as_bytes(),
        )
        .unwrap();

        let mut out = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut wire.as_slice(), &mut out),
            Ending::Eof
        );

        let mut out_reader = out.as_slice();
        // Read streamed output chunks for request 2 until 0-len EOF
        let mut streamed_bytes = Vec::new();
        loop {
            let chunk = read_frame(&mut out_reader, 1 << 20).unwrap().unwrap();
            if chunk.is_empty() {
                break;
            }
            streamed_bytes.extend_from_slice(&chunk);
        }
        assert_eq!(streamed_bytes, br#"[{"id":1},{"id":3}]"#);
        let reply2: Json =
            serde_json::from_slice(&read_frame(&mut out_reader, 1 << 20).unwrap().unwrap())
                .unwrap();
        assert_eq!(reply2["id"], 2);
        assert_eq!(reply2["result"]["streamed"], true);
        assert_eq!(reply2["result"]["mime"], "application/json");

        // Request 3: empty output chunk EOF + JSON-RPC error
        assert!(
            read_frame(&mut out_reader, 1 << 20)
                .unwrap()
                .unwrap()
                .is_empty()
        );
        let reply3: Json =
            serde_json::from_slice(&read_frame(&mut out_reader, 1 << 20).unwrap().unwrap())
                .unwrap();
        assert_eq!(reply3["id"], 3);
        assert_eq!(reply3["error"]["data"]["code"], CODE_UNKNOWN_HANDLE);

        // Request 4: version still works in sync!
        let reply4: Json =
            serde_json::from_slice(&read_frame(&mut out_reader, 1 << 20).unwrap().unwrap())
                .unwrap();
        assert_eq!(reply4["id"], 4);
        assert_eq!(reply4["result"]["protocol"], PROTOCOL_VERSION);
    }

    #[test]
    fn stream_frames_obey_the_limit_and_keep_request_boundaries() {
        let server = Server::new(
            Vec::new(),
            Defaults {
                max_message_bytes: 512,
                ..Defaults::default()
            },
        );
        let compiled = call(
            &server,
            json!({"id": 1, "method":"compile", "params":{"source": "payload"}}),
        );
        let params =
            json!({"handle": compiled["result"]["handle"],"payload_mime": "application/json"});
        let mut wire = Vec::new();
        for request in [
            json!({"method":"run_stream","params":params}),
            json!({"method":"run_stream","id":2,"params":false}),
            json!({"method":"run_stream","id":3,"params":params}),
        ] {
            write_frame(&mut wire, request.to_string().as_bytes()).unwrap();
            write_frame(&mut wire, b"\"").unwrap();
            write_frame(&mut wire, &[b'x'; 512]).unwrap();
            write_frame(&mut wire, &[b'y'; 512]).unwrap();
            write_frame(&mut wire, b"\"").unwrap();
            write_frame(&mut wire, &[]).unwrap();
        }
        let mut out = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut wire.as_slice(), &mut out),
            Ending::Eof
        );
        let mut reader = out.as_slice();
        let mut next = || read_frame(&mut reader, 512).unwrap().unwrap();
        assert!(next().is_empty());
        let error: Json = serde_json::from_slice(&next()).unwrap();
        assert_eq!(error["id"], 2);
        assert_eq!(error["error"]["code"], rpc::INVALID_PARAMS);
        let mut bytes = Vec::new();
        loop {
            let part = next();
            if part.is_empty() {
                break;
            }
            bytes.extend_from_slice(&part);
        }
        assert_eq!(
            serde_json::from_slice::<String>(&bytes).unwrap(),
            "x".repeat(512) + &"y".repeat(512)
        );
        let result: Json = serde_json::from_slice(&next()).unwrap();
        assert_eq!(result["id"], 3);
        assert!(reader.is_empty());
    }

    #[test]
    fn inline_stream_bounds_apply_across_frames_and_preserve_the_next_request() {
        let server = Server::new(Vec::new(), Defaults::default());
        let compiled = call(
            &server,
            json!({"method":"compile", "id":1,
            "params":{"source":"%lina 0.1\noutput text/plain\n---\npayload"}}),
        );
        let params = json!({"handle":compiled["result"]["handle"],"payload_mime":"text/plain","inline":true});
        let mut wire = Vec::new();
        for len in [0, INLINE_BYTES, INLINE_BYTES + 1, 3] {
            write_frame(
                &mut wire,
                format!(
                    r#"{{"jsonrpc":"2.0","id":{len},"method":"run_stream","params":{params}}}"#
                )
                .as_bytes(),
            )
            .unwrap();
            for chunk in vec![b'x'; len].chunks(1000) {
                write_frame(&mut wire, chunk).unwrap();
            }
            write_frame(&mut wire, &[]).unwrap();
        }
        let mut out = Vec::new();
        assert_eq!(
            serve_stream(&server, &mut wire.as_slice(), &mut out),
            Ending::Eof
        );
        let mut reader = out.as_slice();
        let mut next = || read_frame(&mut reader, 65536).unwrap().unwrap();
        for len in [0, INLINE_BYTES, INLINE_BYTES + 1, 3] {
            let mut payload = Vec::new();
            loop {
                let part = next();
                if part.is_empty() {
                    break;
                }
                payload.extend(part);
            }
            let response: Json = serde_json::from_slice(&next()).unwrap();
            assert_eq!(response["id"], len);
            if len > INLINE_BYTES {
                assert!(payload.is_empty());
                assert_eq!(response["error"]["code"], rpc::INVALID_PARAMS);
            } else {
                assert!(response.get("result").is_some(), "{response}");
                assert_eq!(payload, vec![b'x'; len]);
            }
        }
        assert!(reader.is_empty());
    }

    #[test]
    fn broken_streams_are_never_reused() {
        let server = Server::new(Vec::new(), Defaults::default());
        let request = frame(br#"{"id":1,"method":"run_stream","params":{"handle":"missing"}}"#);
        for tail in [&b"\0\0"[..], b"\0\0\0\x05ab", b"\0\x01\0\x01"] {
            let wire = [request.as_slice(), tail].concat();
            assert_eq!(
                serve_stream(&server, &mut wire.as_slice(), &mut Vec::new()),
                Ending::Broken
            );
        }
    }
}
