//! `lina dap`: a Debug Adapter Protocol server on stdio for `lina run`.
//!
//! It runs one script per session and supports what a first debugger
//! needs: line breakpoints in the script and the modules it imports,
//! continue, step over, step in, step out and pause, a call stack, and the
//! named local values of the innermost frame (objects and arrays expand).
//! The script runs on its own thread with a [`lina::Probe`] that stops it
//! by blocking until the client resumes it.
//!
//! `launch` takes `program` (the script), optional `inputs` (input name to
//! file; the media type comes from the extension), `path` (module
//! directories, as `--path`) and `stopOnEntry`. The run starts at
//! `configurationDone`; its output goes to the client as an `output`
//! event, and the session ends with `terminated` and `exited`.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use clap::Args;
use lina::{ProbePoint, Value};
use serde_json::{Value as Json, json};

use crate::diagnostics::Exit;
use crate::run::{ScriptSource, compile};

/// The most characters of a variable's value the debugger shows; its
/// members are variables of their own.
const VALUE_CHARS: usize = 1000;

#[derive(Debug, Args)]
pub struct DapArgs {}

/// Where a run is stopped or stepping from.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Position {
    module: String,
    line: usize,
    depth: usize,
    /// The call the position is in: each call of a function is a new one.
    call: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Pause,
    StepIn,
    Next,
    StepOut,
}

/// One entry of the call stack: the function and where it is.
#[derive(Clone, Debug)]
struct Frame {
    function: String,
    module: String,
    line: usize,
    column: usize,
    call: u64,
}

/// What the client sees while the run is stopped.
#[derive(Default)]
struct Snapshot {
    frames: Vec<Frame>,
    /// Variable containers by reference - 1: the locals, then expanded
    /// values.
    containers: Vec<Vec<(String, Value)>>,
}

#[derive(Default)]
struct State {
    /// Breakpoint lines by module name.
    breakpoints: HashMap<String, BTreeSet<usize>>,
    mode: Option<Mode>,
    /// Where the run last stopped, for stepping.
    stopped_at: Option<Position>,
    /// The call stack by depth, updated at each probe point; a depth with
    /// no probe point yet (a builtin calling back) has none.
    stack: Vec<Option<Frame>>,
    /// Set while the run waits for the client.
    paused: bool,
    snapshot: Snapshot,
    /// Ends the session: the run is cancelled and never stops again.
    ended: bool,
    /// Each module's file, for stack frames.
    files: HashMap<String, PathBuf>,
}

struct Shared {
    state: Mutex<State>,
    resumed: Condvar,
    out: Mutex<Output>,
    cancel: Arc<AtomicBool>,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn event(&self, event: &str, body: Json) {
        self.out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .event(event, body);
    }
}

/// The adapter's messages to the client, numbered.
struct Output {
    seq: u64,
    writer: Box<dyn Write + Send>,
}

impl Output {
    fn send(&mut self, mut message: Json) {
        self.seq += 1;
        message["seq"] = self.seq.into();
        let text = message.to_string();
        let _ = write!(self.writer, "Content-Length: {}\r\n\r\n{text}", text.len());
        let _ = self.writer.flush();
    }

    fn event(&mut self, event: &str, body: Json) {
        self.send(json!({"type": "event", "event": event, "body": body}));
    }

    fn respond(&mut self, request: &Json, success: bool, body: Json, message: Option<String>) {
        let mut response = json!({
            "type": "response",
            "request_seq": request["seq"],
            "command": request["command"],
            "success": success,
            "body": body,
        });
        if let Some(message) = message {
            response["message"] = message.into();
        }
        self.send(response);
    }
}

/// The probe: decides where to stop and blocks the run there.
struct Debugger {
    shared: Arc<Shared>,
}

impl lina::Probe for Debugger {
    fn enter(&self, point: &ProbePoint<'_>) {
        let Some((line, column)) = point.line_column() else {
            return;
        };
        let here = Position {
            module: point.module.to_owned(),
            line,
            depth: point.depth,
            call: point.call,
        };
        let mut state = self.shared.lock();
        if state.ended {
            return;
        }
        let frame = Frame {
            function: point.function().unwrap_or("main").to_owned(),
            module: here.module.clone(),
            line,
            column,
            call: here.call,
        };
        if state.stack.len() <= here.depth {
            state.stack.resize(here.depth + 1, None);
        }
        state.stack.truncate(here.depth + 1);
        // The run arrives on a line when its frame was somewhere else or is
        // a new call; a breakpoint stops once per arrival.
        let mut arrived = true;
        if let Some(slot) = state.stack.get_mut(here.depth) {
            arrived = slot.as_ref().is_none_or(|before| {
                before.call != frame.call
                    || before.line != frame.line
                    || before.module != frame.module
            });
            *slot = Some(frame);
        }
        let reason = should_stop(&state, &here, arrived);
        let Some(reason) = reason else {
            return;
        };
        // Stop: take a snapshot, tell the client, and wait.
        let locals = point
            .locals()
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.clone()))
            .collect();
        state.snapshot = Snapshot {
            frames: state.stack.iter().rev().flatten().cloned().collect(),
            containers: vec![locals],
        };
        state.stopped_at = Some(here);
        state.paused = true;
        state.mode = None;
        drop(state);
        self.shared.event(
            "stopped",
            json!({"reason": reason, "threadId": 1, "allThreadsStopped": true}),
        );
        let mut state = self.shared.lock();
        while state.paused && !state.ended {
            state = self
                .shared
                .resumed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Why the run should stop at `here`, if it should.
fn should_stop(state: &State, here: &Position, arrived: bool) -> Option<&'static str> {
    let from = state.stopped_at.as_ref();
    let moved = from.is_none_or(|from| {
        from.line != here.line || from.module != here.module || from.call != here.call
    });
    match state.mode {
        Some(Mode::Pause) => return Some("pause"),
        Some(Mode::StepIn) if moved || from.is_some_and(|from| from.depth != here.depth) => {
            return Some("step");
        }
        Some(Mode::Next)
            if from.is_none_or(|from| {
                here.depth < from.depth || (here.depth == from.depth && moved)
            }) =>
        {
            return Some("step");
        }
        Some(Mode::StepOut) if from.is_none_or(|from| here.depth < from.depth) => {
            return Some("step");
        }
        _ => {}
    }
    let on_breakpoint = state
        .breakpoints
        .get(&here.module)
        .is_some_and(|lines| lines.contains(&here.line));
    (on_breakpoint && arrived).then_some("breakpoint")
}

/// A compiled script waiting for `configurationDone`.
struct Launch {
    script: lina::Script,
    inputs: Vec<(String, Vec<u8>, Option<String>)>,
    /// The module directories, which are also the classpath of
    /// `readUrl("classpath://…")`, as `--path` is for `lina run`.
    roots: Vec<PathBuf>,
    /// Each module's file, canonical, by module name.
    files: HashMap<String, PathBuf>,
    /// The lines each module can stop on.
    lines: HashMap<String, BTreeSet<usize>>,
}

pub fn main(_args: DapArgs) -> Exit {
    let shared = Arc::new(Shared {
        state: Mutex::new(State::default()),
        resumed: Condvar::new(),
        out: Mutex::new(Output {
            seq: 0,
            writer: Box::new(io::stdout()),
        }),
        cancel: Arc::new(AtomicBool::new(false)),
    });
    serve(BufReader::new(io::stdin()), &shared);
    Exit::Ok
}

/// Reads requests until `disconnect` or the end of the input.
fn serve(mut input: impl BufRead, shared: &Arc<Shared>) {
    let mut launch: Option<Launch> = None;
    let mut pending: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    let mut runner: Option<std::thread::JoinHandle<()>> = None;
    while let Some(request) = read_message(&mut input) {
        let command = request["command"].as_str().unwrap_or_default().to_owned();
        let args = &request["arguments"];
        let respond = |success: bool, body: Json, message: Option<String>| {
            shared
                .out
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .respond(&request, success, body, message);
        };
        match command.as_str() {
            "initialize" => {
                respond(
                    true,
                    json!({
                        "supportsConfigurationDoneRequest": true,
                        "supportsTerminateRequest": true,
                    }),
                    None,
                );
                shared.event("initialized", json!({}));
            }
            "launch" => match prepare(args) {
                Ok(prepared) => {
                    if args["stopOnEntry"].as_bool() == Some(true) {
                        shared.lock().mode = Some(Mode::StepIn);
                    }
                    // Breakpoints that came before the launch.
                    for (file, lines) in pending.drain() {
                        set_breakpoints(shared, &prepared, &file, &lines);
                    }
                    launch = Some(prepared);
                    respond(true, json!({}), None);
                }
                Err(message) => respond(false, json!({}), Some(message)),
            },
            "setBreakpoints" => {
                let file = PathBuf::from(args["source"]["path"].as_str().unwrap_or_default());
                let lines: Vec<usize> = args["breakpoints"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item["line"].as_u64())
                            .map(|line| line as usize)
                            .collect()
                    })
                    .unwrap_or_default();
                let verified = match &launch {
                    Some(prepared) => set_breakpoints(shared, prepared, &file, &lines),
                    None => {
                        pending.insert(file, lines.clone());
                        lines.iter().map(|line| (*line, true)).collect()
                    }
                };
                let breakpoints: Vec<Json> = verified
                    .iter()
                    .map(|(line, ok)| json!({"verified": ok, "line": line}))
                    .collect();
                respond(true, json!({"breakpoints": breakpoints}), None);
            }
            "configurationDone" => {
                respond(true, json!({}), None);
                if let Some(prepared) = launch.take() {
                    runner = Some(start(shared.clone(), prepared));
                }
            }
            "threads" => respond(true, json!({"threads": [{"id": 1, "name": "main"}]}), None),
            "stackTrace" => {
                let state = shared.lock();
                let frames: Vec<Json> = state
                    .snapshot
                    .frames
                    .iter()
                    .enumerate()
                    .map(|(id, frame)| {
                        json!({
                            "id": id,
                            "name": frame.function,
                            "line": frame.line,
                            "column": frame.column,
                            "source": {"name": frame.module, "path": source_path(&state, frame)},
                        })
                    })
                    .collect();
                let total = frames.len();
                drop(state);
                respond(
                    true,
                    json!({"stackFrames": frames, "totalFrames": total}),
                    None,
                );
            }
            "scopes" => {
                // Only the innermost frame's values are kept.
                let scopes = if args["frameId"].as_u64() == Some(0) {
                    json!([{"name": "Locals", "variablesReference": 1, "expensive": false}])
                } else {
                    json!([])
                };
                respond(true, json!({"scopes": scopes}), None);
            }
            "variables" => {
                let reference = args["variablesReference"].as_u64().unwrap_or(0) as usize;
                let variables = variables(shared, reference);
                respond(true, json!({"variables": variables}), None);
            }
            "continue" | "next" | "stepIn" | "stepOut" => {
                let mode = match command.as_str() {
                    "next" => Some(Mode::Next),
                    "stepIn" => Some(Mode::StepIn),
                    "stepOut" => Some(Mode::StepOut),
                    _ => None,
                };
                let body = if command == "continue" {
                    json!({"allThreadsContinued": true})
                } else {
                    json!({})
                };
                // A resumed program can hit the next breakpoint immediately.
                // Acknowledge the request before waking its thread.
                respond(true, body, None);
                resume(shared, mode);
            }
            "pause" => {
                shared.lock().mode = Some(Mode::Pause);
                respond(true, json!({}), None);
            }
            "disconnect" | "terminate" => {
                end(shared);
                respond(true, json!({}), None);
                if command == "disconnect" {
                    break;
                }
            }
            other => respond(
                false,
                json!({}),
                Some(format!("`{other}` is not supported")),
            ),
        }
    }
    end(shared);
    if let Some(runner) = runner {
        let _ = runner.join();
    }
}

fn resume(shared: &Shared, mode: Option<Mode>) {
    let mut state = shared.lock();
    state.mode = mode;
    state.paused = false;
    shared.resumed.notify_all();
}

/// Ends the session: cancels the run and releases a stopped one.
fn end(shared: &Shared) {
    shared.cancel.store(true, Ordering::Relaxed);
    let mut state = shared.lock();
    state.ended = true;
    state.paused = false;
    shared.resumed.notify_all();
}

/// Compiles the script of a `launch` request and reads its inputs.
fn prepare(args: &Json) -> Result<Launch, String> {
    let program = args["program"]
        .as_str()
        .ok_or("launch needs `program`, the script to debug")?;
    let program = PathBuf::from(program);
    let paths: Vec<String> = args["path"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let roots = crate::cli::module_roots(&paths);
    let script = compile(&ScriptSource::File(program.clone()), &roots)
        .map_err(|diagnostic| diagnostic.render(Default::default()))?;
    let mut inputs = Vec::new();
    if let Some(map) = args["inputs"].as_object() {
        for (name, file) in map {
            let file = PathBuf::from(file.as_str().ok_or("each input names a file")?);
            let bytes = std::fs::read(&file)
                .map_err(|error| format!("cannot read the input {}: {error}", file.display()))?;
            let mime = file
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(lina::mime_for_extension)
                .map(str::to_owned);
            inputs.push((name.clone(), bytes, mime));
        }
    }
    let program_dir = match program.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let mut search = roots.clone();
    search.push(program_dir.clone());
    let mut files = HashMap::new();
    let mut lines = HashMap::new();
    for module in script.probe_modules() {
        let file = if module.is_main {
            Some(program.clone())
        } else {
            module_file(&module.name, &program_dir, &search)
        };
        if let Some(file) = file {
            files.insert(module.name.clone(), file.canonicalize().unwrap_or(file));
        }
        lines.insert(module.name, module.lines);
    }
    Ok(Launch {
        script,
        inputs,
        roots,
        files,
        lines,
    })
}

/// The file of an imported module: a file import (`./x.lina`, or
/// `../lib/x.lina` for one outside) relative to the script's directory,
/// another relative to a search directory, or `a::b::C` as `a/b/C.lina`
/// under one.
fn module_file(module: &str, program_dir: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if module.starts_with("./") || module.starts_with("../") {
        let file = program_dir.join(module);
        return file.is_file().then_some(file);
    }
    let relative: PathBuf = module.split("::").collect();
    roots.iter().find_map(|root| {
        let direct = root.join(module);
        if direct.is_file() {
            return Some(direct);
        }
        let file = root.join(&relative).with_extension("lina");
        file.is_file().then_some(file)
    })
}

/// Sets the breakpoints of one file; returns each line and whether a run
/// can stop there.
fn set_breakpoints(
    shared: &Shared,
    launch: &Launch,
    file: &Path,
    lines: &[usize],
) -> Vec<(usize, bool)> {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let module = launch
        .files
        .iter()
        .find(|(_, path)| **path == file)
        .map(|(module, _)| module.clone());
    let Some(module) = module else {
        return lines.iter().map(|line| (*line, false)).collect();
    };
    let stoppable = launch.lines.get(&module);
    let verified: Vec<(usize, bool)> = lines
        .iter()
        .map(|line| (*line, stoppable.is_some_and(|known| known.contains(line))))
        .collect();
    shared.lock().breakpoints.insert(
        module,
        verified
            .iter()
            .filter(|(_, ok)| *ok)
            .map(|(line, _)| *line)
            .collect(),
    );
    verified
}

/// Runs the script on its own thread and reports its output.
fn start(shared: Arc<Shared>, launch: Launch) -> std::thread::JoinHandle<()> {
    shared.lock().files = launch.files.clone();
    std::thread::spawn(move || {
        let mut inputs = lina::Inputs::new();
        for (name, bytes, mime) in launch.inputs {
            inputs = inputs.bytes(name, bytes, mime.as_deref());
        }
        // As `lina run` runs the script.
        let host = lina::StandardHost {
            classpath: launch.roots,
            ..lina::StandardHost::default()
        };
        let options = lina::RunOptions {
            host: Arc::new(host),
            time_zone: lina::system_time_zone(),
            cancel: Some(shared.cancel.clone()),
            probe: Some(Arc::new(Debugger {
                shared: shared.clone(),
            })),
            ..lina::RunOptions::default()
        };
        let (output, category, code) = match launch.script.run(inputs, &options) {
            Ok(output) => (
                String::from_utf8_lossy(&output.bytes).into_owned(),
                "stdout",
                0,
            ),
            Err(error) => (
                lina::render(&error, Some(launch.script.source())),
                "stderr",
                1,
            ),
        };
        let mut output = output;
        if !output.ends_with('\n') {
            output.push('\n');
        }
        shared.event("output", json!({"category": category, "output": output}));
        shared.event("exited", json!({"exitCode": code}));
        shared.event("terminated", json!({}));
    })
}

fn source_path(state: &State, frame: &Frame) -> Option<String> {
    state
        .files
        .get(&frame.module)
        .map(|path| path.display().to_string())
}

/// The variables of a container; objects and arrays get a reference to
/// their own container, made on first expansion.
fn variables(shared: &Shared, reference: usize) -> Vec<Json> {
    let mut state = shared.lock();
    let Some(items) = reference
        .checked_sub(1)
        .and_then(|index| state.snapshot.containers.get(index))
        .cloned()
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, value) in items {
        let children: Option<Vec<(String, Value)>> = match value.plain() {
            Value::Array(items) if !items.is_empty() => Some(
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| (format!("[{index}]"), item.clone()))
                    .collect(),
            ),
            Value::Object(object) if !object.is_empty() => Some(
                object
                    .iter()
                    .map(|(key, item)| (key.name.to_string(), item.clone()))
                    .collect(),
            ),
            _ => None,
        };
        let child_reference = match children {
            Some(children) => {
                state.snapshot.containers.push(children);
                state.snapshot.containers.len()
            }
            None => 0,
        };
        out.push(json!({
            "name": name,
            "value": lina::inline_value(&value, VALUE_CHARS),
            "variablesReference": child_reference,
        }));
    }
    out
}

/// One framed message (`Content-Length: n\r\n\r\n` and n bytes of JSON),
/// or `None` at the end of the input.
fn read_message(input: &mut impl BufRead) -> Option<Json> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    // The buffer grows with the bytes that arrive, not with the length a
    // header claims.
    let length = length?;
    let mut body = Vec::new();
    input
        .take(u64::try_from(length).ok()?)
        .read_to_end(&mut body)
        .ok()?;
    if body.len() < length {
        return None;
    }
    serde_json::from_slice(&body).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_framed_messages_without_trusting_their_length() {
        let mut input: &[u8] = b"Content-Length: 2\r\n\r\n{}";
        assert_eq!(read_message(&mut input), Some(json!({})));
        // A length no client sends ends the session instead of the process.
        let mut input: &[u8] = b"Content-Length: 1000000000000000\r\n\r\n{}";
        assert_eq!(read_message(&mut input), None);
    }
}
