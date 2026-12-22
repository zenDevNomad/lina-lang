//! Lina for WebAssembly, the engine of the playground (`playground/`).
//!
//! The module has no imports and exports a byte-buffer ABI, so any
//! WebAssembly host can drive it without generated bindings:
//!
//! - `lina_alloc(len) -> ptr` and `lina_free(ptr, len)` manage buffers in
//!   the module's memory;
//! - `lina_run(ptr, len) -> ptr` takes a JSON request (UTF-8) and returns a
//!   pointer to a JSON response, whose length `lina_result_len()` gives.
//!   The response stays valid until the next call.
//!
//! The request and response are described by [`Request`] and
//! [`Response`]; `playground/lina.js` wraps them in `run(script, inputs)`.
//! [`run_json`] is the same entry point for Rust callers and tests.
//!
//! The host passes the time (`now`) and a random seed, because
//! `wasm32-unknown-unknown` has no clock or entropy. Functions that read
//! the clock themselves (`lina::util::Timer`, `Runtime::wait`, the log
//! timestamps of `Runtime::eval` and `run`) fail with `LR009`, which names
//! the missing clock, and so does writing multipart without a `boundary`
//! (`LR007`). The engine has no time limit.

use std::cell::RefCell;

/// Counts the allocations of runs, so that they can be given a memory
/// limit (`maxMemoryBytes`).
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// What to run.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Request {
    /// The script text.
    pub script: String,
    /// The script's name in locations and errors, such as `orders.lina`
    /// (source identifier `orders`); without one the script is `anonymous`,
    /// as in the other hosts.
    pub name: Option<String>,
    pub inputs: Vec<RequestInput>,
    /// Files in this request's module root and classpath. Names are relative
    /// paths, and content is either text or base64. MIME types are ignored.
    pub files: Vec<RequestInput>,
    /// Milliseconds since the Unix epoch, the value of `now()`.
    pub now: Option<i64>,
    /// The seed of `random` and `uuid`.
    pub seed: Option<u64>,
    /// Most evaluation steps. A direct request has no default limit.
    /// The playground's JavaScript wrapper supplies 50,000,000 steps.
    pub max_steps: Option<u64>,
    /// Deepest nesting of function calls; 500 when absent.
    pub max_call_depth: Option<usize>,
    /// Longest string a run may build, in bytes; Lina's default when absent.
    pub max_string_bytes: Option<usize>,
    /// Most items an array or object may hold; Lina's default when absent.
    pub max_collection_len: Option<usize>,
    /// Most bytes the output may have; unlimited when absent.
    pub max_output_bytes: Option<u64>,
    /// Deepest nesting the JSON reader accepts; 1000 when absent.
    pub max_json_depth: Option<usize>,
    /// Most heap bytes the run may hold; unlimited when absent.
    pub max_memory_bytes: Option<u64>,
}

/// One input: text, or bytes in base64.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RequestInput {
    pub name: String,
    /// The media type; without one, the script's `input` directive gives
    /// it, as for a file with an unknown extension on the command line.
    pub mime: Option<String>,
    pub text: Option<String>,
    pub base64: Option<String>,
}

impl RequestInput {
    fn bytes(&self, kind: &str) -> Result<Vec<u8>, Box<ResponseError>> {
        match &self.base64 {
            Some(data) => base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|error| {
                    let message =
                        format!("the {kind} `{}` is not valid base64: {error}", self.name);
                    Box::new(ResponseError {
                        code: "LI003".to_owned(),
                        rendered: message.clone(),
                        message,
                        ..ResponseError::default()
                    })
                }),
            None => Ok(self.text.as_deref().unwrap_or_default().as_bytes().to_vec()),
        }
    }
}

/// The result of a run.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub ok: bool,
    /// The output as text (lossy for binary output).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The output in base64 when it is not valid UTF-8.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ResponseError>,
    /// Type checker warnings and `log` output, rendered.
    pub warnings: Vec<String>,
    pub logs: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseError {
    pub code: String,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    /// Exclusive end of the source range, in the same 1-based scalar
    /// coordinates as `line` and `column`.
    pub end_line: Option<usize>,
    pub end_column: Option<usize>,
    /// Imported module containing the range. Absent for the main script.
    pub module: Option<String>,
    /// The message with its location and a source excerpt.
    pub rendered: String,
}

/// Runs a JSON [`Request`] and returns a JSON [`Response`].
pub fn run_json(request: &str) -> String {
    let response = match serde_json::from_str::<Request>(request) {
        Ok(request) => run(&request),
        Err(error) => Response {
            error: Some(ResponseError {
                code: "LI002".to_owned(),
                message: format!("invalid request: {error}"),
                rendered: format!("invalid request: {error}"),
                ..ResponseError::default()
            }),
            ..Response::default()
        },
    };
    serde_json::to_string(&response).unwrap_or_else(|_| r#"{"ok":false}"#.to_owned())
}

fn failure(error: &lina::Error, source: &str) -> ResponseError {
    let text = error.module_text.as_deref().unwrap_or(source);
    let end = error
        .span
        .map(|span| lina::Location::of(text, span.end as usize));
    ResponseError {
        code: error.code.to_owned(),
        message: error.message.clone(),
        line: error.location.map(|location| location.line),
        column: error.location.map(|location| location.column),
        end_line: end.map(|location| location.line),
        end_column: end.map(|location| location.column),
        module: error.module_text.as_ref().map(|_| error.module.clone()),
        rendered: lina::render(error, Some(source)),
    }
}

/// Runs a request.
pub fn run(request: &Request) -> Response {
    let source = request.script.as_str();
    let mut files = Vec::with_capacity(request.files.len());
    for file in &request.files {
        match file.bytes("file") {
            Ok(data) => files.push((file.name.clone(), data)),
            Err(error) => {
                return Response {
                    error: Some(*error),
                    ..Response::default()
                };
            }
        }
    }
    let engine = lina::Engine::with_modules(files);
    let compiled = match &request.name {
        Some(name) => engine.compile_named(source, name),
        None => engine.compile(source),
    };
    let script = match compiled {
        Ok(script) => script,
        Err(error) => {
            return Response {
                error: Some(failure(&error, source)),
                ..Response::default()
            };
        }
    };
    let warnings = script
        .warnings()
        .iter()
        .map(|warning| match warning.location {
            Some(at) => format!(
                "warning[{}]: {} ({}:{})",
                warning.code, warning.message, at.line, at.column
            ),
            None => format!("warning[{}]: {}", warning.code, warning.message),
        })
        .collect();
    let mut inputs = lina::Inputs::new();
    for input in &request.inputs {
        let bytes = match input.bytes("input") {
            Ok(data) => data,
            Err(error) => {
                return Response {
                    error: Some(*error),
                    warnings,
                    ..Response::default()
                };
            }
        };
        inputs = inputs.bytes(input.name.clone(), bytes, input.mime.as_deref());
    }
    let logged = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let host = lina::StandardHost {
        log: lina::LogSink::Memory(logged.clone()),
        ..lina::StandardHost::default()
    }
    .with_classpath_of(&script);
    let now_ms = request.now.unwrap_or(0);
    let now = jiff::Timestamp::from_millisecond(now_ms)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_zoned(lina::TimeZone::UTC);
    let mut limits = lina::Limits {
        // WebAssembly stacks are small; deep recursion fails cleanly.
        max_call_depth: 500,
        ..lina::Limits::default()
    };
    // A limit of 0 means the default, as on every host.
    if let Some(steps) = request.max_steps.filter(|limit| *limit != 0) {
        limits.max_steps = steps;
    }
    if let Some(depth) = request.max_call_depth.filter(|limit| *limit != 0) {
        limits.max_call_depth = depth;
    }
    if let Some(bytes) = request.max_string_bytes.filter(|limit| *limit != 0) {
        limits.max_string_bytes = bytes;
    }
    if let Some(len) = request.max_collection_len.filter(|limit| *limit != 0) {
        limits.max_collection_len = len;
    }
    if let Some(bytes) = request.max_output_bytes.filter(|limit| *limit != 0) {
        limits.max_output_bytes = bytes;
    }
    if let Some(depth) = request.max_json_depth.filter(|limit| *limit != 0) {
        limits.max_json_depth = depth;
    }
    if let Some(bytes) = request.max_memory_bytes.filter(|limit| *limit != 0) {
        limits.max_memory_bytes = bytes;
    }
    let options = lina::RunOptions {
        host: std::sync::Arc::new(host),
        now: Some(now),
        random_seed: Some(request.seed.unwrap_or(now_ms as u64)),
        limits,
        ..lina::RunOptions::default()
    };
    let result = script.run(inputs, &options);
    let logs = logged
        .lock()
        .map(|entries| {
            entries
                .iter()
                .map(|(_, prefix, text)| {
                    if prefix.is_empty() {
                        text.clone()
                    } else {
                        format!("{prefix} - {text}")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    match result {
        Ok(output) => {
            let (text, base64) = match String::from_utf8(output.bytes) {
                Ok(text) => (text, None),
                Err(error) => {
                    let bytes = error.into_bytes();
                    (
                        String::from_utf8_lossy(&bytes).into_owned(),
                        Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
                    )
                }
            };
            Response {
                ok: true,
                output: Some(text),
                output_base64: base64,
                mime: Some(output.mime),
                warnings,
                logs,
                ..Response::default()
            }
        }
        Err(error) => Response {
            error: Some(failure(&error, source)),
            warnings,
            logs,
            ..Response::default()
        },
    }
}

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Allocates `len` bytes for the host to write a request into.
#[unsafe(no_mangle)]
pub extern "C" fn lina_alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len.max(1));
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

/// Frees a buffer from [`lina_alloc`].
///
/// # Safety
///
/// `ptr` and `len` must come from one [`lina_alloc`] call, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller passes a buffer from `lina_alloc(len)`.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

/// Runs the JSON request in `ptr[..len]`; returns the response's address.
///
/// # Safety
///
/// `ptr[..len]` must be readable memory, such as a buffer from
/// [`lina_alloc`]; `ptr` may be null when `len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lina_run(ptr: *const u8, len: usize) -> *const u8 {
    let bytes: &[u8] = if len == 0 {
        &[]
    } else {
        // SAFETY: the caller passes `len` readable bytes at `ptr`.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    };
    let response = run_json(&String::from_utf8_lossy(bytes));
    RESULT.with(|result| {
        let mut result = result.borrow_mut();
        *result = response.into_bytes();
        result.as_ptr()
    })
}

/// The length of the last response of [`lina_run`].
#[unsafe(no_mangle)]
pub extern "C" fn lina_result_len() -> usize {
    RESULT.with(|result| result.borrow().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_value(request: serde_json::Value) -> serde_json::Value {
        serde_json::from_str(&run_json(&request.to_string())).unwrap()
    }

    #[test]
    fn runs_a_script_with_inputs() {
        let response = run_value(serde_json::json!({
            "script": "%lina 0.1\noutput application/json\n---\npayload map ($ * 2)",
            "inputs": [{"name": "payload", "text": "[1, 2]", "mime": "application/json"}],
        }));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["output"], "[\n  2,\n  4\n]");
        assert_eq!(response["mime"], "application/json");
    }

    #[test]
    fn runs_a_lina_script_and_collects_logs() {
        let response = run_value(serde_json::json!({
            "script": "%lina 0.1\n---\nlog(\"x\", 1 + 1)",
            "now": 0,
        }));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["output"], "2");
        assert_eq!(response["logs"][0], "x - 2");
    }

    #[test]
    fn reports_errors_with_codes_and_locations() {
        let response = run_value(serde_json::json!({"script": "%lina 0.1\n---\n1 +"}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "LP001");
        let response = run_value(serde_json::json!({"script": "%lina 0.1\n---\n1 / 0"}));
        assert_eq!(response["error"]["code"], "LR003");
        assert_eq!(response["error"]["line"], 3);
        let response = run_value(serde_json::json!({"script": 1}));
        assert_eq!(response["error"]["code"], "LI002");
    }

    #[test]
    fn expression_range_counts_unicode_scalars_and_includes_the_whole_expression() {
        let response = run_value(serde_json::json!({
            "script": "input p: { id: String }\n---\n[\"🦊\", p.id / 1000]"
        }));
        let error = &response["error"];
        assert_eq!(error["code"], "LC017");
        assert_eq!(error["line"], 3);
        assert_eq!(error["column"], 7);
        assert_eq!(error["endLine"], 3);
        assert_eq!(error["endColumn"], 18);
        assert!(error["module"].is_null());
    }

    #[test]
    fn names_the_script() {
        let script = "%lina 0.1\noutput application/json\nimport Runtime from \"lina::Runtime\"\n---\nRuntime.location(1).sourceIdentifier";
        let named = run_value(serde_json::json!({"script": script, "name": "script.lina"}));
        assert_eq!(named["output"], "\"script\"", "{named}");
        let anonymous = run_value(serde_json::json!({"script": script}));
        assert_eq!(anonymous["output"], "\"anonymous\"", "{anonymous}");
    }

    #[test]
    fn caller_files_are_private_to_one_request() {
        let script = "import * from \"./lib/Costs.lina\"\noutput application/json\n---\nfee + readUrl('classpath://data/amount.json')";
        let response = run_value(serde_json::json!({
            "script": script,
            "files": [
                {"name": "lib/Costs.lina", "text": "export var fee = 2"},
                {"name": "data/amount.json", "base64": "NDA="}
            ],
        }));
        assert_eq!(response["output"], "42", "{response}");
        let other = run_value(serde_json::json!({"script": script}));
        assert_eq!(other["error"]["code"], "LC013", "{other}");
        let invalid = run_value(serde_json::json!({
            "script": "1", "files": [{"name": "bad", "base64": "!"}]
        }));
        assert_eq!(invalid["error"]["code"], "LI003", "{invalid}");
    }

    #[test]
    fn zero_limits_mean_the_defaults() {
        let response = run_value(serde_json::json!({
            "script": "%lina 0.1\noutput application/json\n---\n(1 to 3) map ($ * 2)",
            "maxSteps": 0,
            "maxCallDepth": 0,
            "maxStringBytes": 0,
            "maxCollectionLen": 0,
            "maxOutputBytes": 0,
            "maxJsonDepth": 0,
            "maxMemoryBytes": 0,
        }));
        assert_eq!(response["ok"], true, "{response}");
        assert_eq!(response["output"], "[\n  2,\n  4,\n  6\n]");
    }

    #[test]
    fn uses_the_given_time() {
        let response = run_value(serde_json::json!({
            "script": "%lina 0.1\noutput application/json\n---\nnow() as String",
            "now": 86_400_000,
        }));
        assert_eq!(response["output"], "\"1970-01-02T00:00:00Z\"", "{response}");
    }

    #[test]
    fn abi_round_trip() {
        let request = br#"{"script":"1 + 2"}"#;
        let buffer = lina_alloc(request.len());
        // SAFETY: the buffer holds `request.len()` bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(request.as_ptr(), buffer, request.len());
            let result = lina_run(buffer, request.len());
            let text = std::slice::from_raw_parts(result, lina_result_len());
            assert!(
                std::str::from_utf8(text)
                    .unwrap()
                    .contains("\"output\":\"3\"")
            );
            lina_free(buffer, request.len());
        }
    }

    #[test]
    fn an_empty_request_may_be_null() {
        // SAFETY: a null pointer with length 0.
        let text = unsafe {
            let result = lina_run(std::ptr::null(), 0);
            std::str::from_utf8(std::slice::from_raw_parts(result, lina_result_len()))
                .unwrap()
                .to_owned()
        };
        assert!(text.contains("\"ok\":false"), "{text}");
        // SAFETY: freeing null does nothing.
        unsafe { lina_free(std::ptr::null_mut(), 0) };
    }
}
