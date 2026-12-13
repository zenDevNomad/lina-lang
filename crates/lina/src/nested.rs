//! `lina::Runtime::eval` and `run` for the standard host: a nested engine
//! compiles the given in-memory files and runs the script with the
//! caller's limits, clock and time zone. The nested script gets the same
//! host capabilities as its caller: its host is the calling run's host
//! (a C ABI host with its property callback, say), with its log output
//! captured.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lina_formats::Properties;
use lina_runtime::source::{SourceText, identifier_for, unknown_location};
use lina_runtime::{
    ErrorKind, Host, Limits, LogLevel, RunOptions, RuntimeError, ScriptFailure, ScriptLog,
    ScriptOutcome, ScriptRequest, ScriptValue, Watch,
};
use lina_value::{Object, Value};

use crate::bounds::{Bounds, Cap, WriteError, write_within};
use crate::io::{DEFAULT_SCRIPT_OUTPUT, log_text, properties};
use crate::{Engine, Error};

pub(crate) fn run_script(request: &mut ScriptRequest<'_>) -> lina_runtime::Result<ScriptOutcome> {
    let files: HashMap<String, String> = request.files.iter().cloned().collect();
    let source = find_file(&files, request.main)
        .ok_or_else(|| {
            RuntimeError::new(
                ErrorKind::Resource,
                format!("cannot find the script `{}`", request.main),
            )
        })?
        .to_owned();
    let logs: Arc<Mutex<Vec<ScriptLog>>> = Arc::new(Mutex::new(Vec::new()));
    let mut counted = request.counted;
    let result = compile_and_run(request, files, &source, &logs, &mut counted);
    let logs = logs
        .lock()
        .map(|mut logs| std::mem::take(&mut *logs))
        .unwrap_or_default();
    Ok(ScriptOutcome {
        result: result?,
        logs,
        counted,
    })
}

/// A file by name, with or without a leading `/`.
fn find_file<'f>(files: &'f HashMap<String, String>, name: &str) -> Option<&'f str> {
    let bare = name.trim_start_matches('/');
    files
        .get(name)
        .or_else(|| files.get(bare))
        .or_else(|| files.get(&format!("/{bare}")))
        .map(String::as_str)
}

type Outcome = Result<ScriptValue, ScriptFailure>;

fn compile_and_run(
    request: &mut ScriptRequest<'_>,
    files: HashMap<String, String>,
    source: &str,
    logs: &Arc<Mutex<Vec<ScriptLog>>>,
    counted: &mut lina_runtime::EvalStats,
) -> lina_runtime::Result<Outcome> {
    // The script's own time limit starts now, and it ends with the run
    // that started it; so does its compilation, within the run's memory
    // limit.
    let watch = Watch::new(request.options).until(request.watch.deadline);
    // Module paths may be given with or without a leading `/`.
    let engine = Engine::with_modules(files).within(watch.clone());
    let script = match engine.compile_named(source, request.main) {
        Ok(script) => script,
        // The deadline, a cancellation or the memory limit ends the
        // caller's run too.
        Err(Error {
            kind: crate::ErrorClass::Runtime(kind),
            message,
            ..
        }) => return Err(RuntimeError::new(kind, message)),
        Err(error) => return Ok(Err(compile_failure(&error, source, request.main))),
    };
    let mut values = HashMap::new();
    for input in &request.reader_inputs {
        let props = crate::io::object_properties(&input.properties);
        let depth = request.options.limits.max_json_depth;
        let read = script
            .read_input(
                &input.name,
                &input.bytes,
                Some(&input.mime),
                props,
                depth,
                &watch,
            )
            .and_then(|value| script.conform_input(&input.name, Some(&input.mime), value));
        match read {
            Ok(value) => {
                values.insert(input.name.clone(), value);
            }
            // The deadline or a cancellation ends the caller's run too.
            Err(Error {
                kind: crate::ErrorClass::Runtime(kind),
                message,
                ..
            }) => return Err(RuntimeError::new(kind, message)),
            Err(error) => {
                return Ok(Err(ScriptFailure::Runtime {
                    error: RuntimeError::new(ErrorKind::Format, error.message),
                    location: unknown_location(&identifier_for(request.main)),
                    stack: Vec::new(),
                }));
            }
        }
    }
    // Reader inputs have already been checked in their own formats.
    // In-memory values must meet their declarations without conversion.
    let supplied: HashMap<_, _> = request.input_values.iter().cloned().collect();
    if let Err(error) = script.check_types(&supplied) {
        return Ok(Err(ScriptFailure::Runtime {
            error: RuntimeError::new(ErrorKind::Format, error.message),
            location: unknown_location(&identifier_for(request.main)),
            stack: Vec::new(),
        }));
    }
    values.extend(supplied);
    let nested = NestedHost {
        caller: Arc::clone(&request.options.host),
        logs: Arc::clone(logs),
    };
    let options = RunOptions {
        limits: request.options.limits.clone(),
        now: request.options.now.clone(),
        time_zone: request.options.time_zone.clone(),
        cancel: request.options.cancel.clone(),
        host: Arc::new(nested),
        random_seed: request.options.random_seed,
        // A nested script's expressions are not the caller's.
        probe: None,
    };
    // A declared input must be given, as in every run; the failure is
    // reported as a failed input read is.
    if let Err(error) = script.check_given(&|name| values.contains_key(name)) {
        return Ok(Err(ScriptFailure::Runtime {
            error: RuntimeError::new(ErrorKind::Format, error.message),
            location: unknown_location(&identifier_for(request.main)),
            stack: Vec::new(),
        }));
    }
    let program = &script.inner.program;
    let values = Inputs {
        values,
        deadline: watch.deadline,
    };
    // The script shares the caller's step and call depth limits.
    let (result, after) = request.evaluate(program.clone(), Arc::new(values), &options);
    *counted = after;
    let value = match result {
        Ok(value) => value,
        Err(error) if !error.is_catchable() => return Err(error),
        Err(error) => {
            return Ok(Err(ScriptFailure::Runtime {
                location: program.error_location_value(&error),
                stack: program.error_stack(&error),
                error,
            }));
        }
    };
    if !request.write_output {
        return Ok(Ok(ScriptValue::Value(value)));
    }
    let (mime, props) = match script.output() {
        Some(output) => (output.mime, properties(&output.properties)),
        None => (DEFAULT_SCRIPT_OUTPUT.to_owned(), Properties::new()),
    };
    let encoding = match props.string("encoding") {
        Ok(Some(name)) => name.to_owned(),
        _ => "UTF-8".to_owned(),
    };
    // The written output becomes a value of the caller: a string, within
    // the string size limit.
    let bounds = Bounds::new(Cap::String(options.limits.max_string_bytes), watch);
    let mut bytes = Vec::new();
    match write_within(&bounds, props, &mut bytes, |props, out| {
        script.write_output(&value, &mime, props, out)
    }) {
        Ok(()) => Ok(Ok(ScriptValue::Written {
            bytes,
            mime,
            encoding,
        })),
        Err(WriteError::Stopped(error)) => Err(error),
        Err(WriteError::Format(error)) => Ok(Err(ScriptFailure::Runtime {
            error: RuntimeError::new(ErrorKind::Format, error.to_string()),
            location: unknown_location(&identifier_for(request.main)),
            stack: Vec::new(),
        })),
    }
}

/// The host of a nested script: the calling run's host, whose
/// capabilities it has, with the log captured into the outcome.
struct NestedHost {
    caller: Arc<dyn Host>,
    logs: Arc<Mutex<Vec<ScriptLog>>>,
}

impl Host for NestedHost {
    fn check_privilege(&self, privilege: lina_runtime::Privilege) -> lina_runtime::Result<()> {
        self.caller.check_privilege(privilege)
    }

    fn read(
        &self,
        content: &Value,
        mime: &str,
        props: &Object,
        limits: &Limits,
        watch: &Watch,
    ) -> lina_runtime::Result<Value> {
        self.caller.read(content, mime, props, limits, watch)
    }

    fn write(
        &self,
        value: &Value,
        mime: &str,
        props: &Object,
        limits: &Limits,
        watch: &Watch,
    ) -> lina_runtime::Result<Value> {
        self.caller.write(value, mime, props, limits, watch)
    }

    fn read_url(
        &self,
        url: &str,
        mime: Option<&str>,
        props: &Object,
        limits: &Limits,
        watch: &Watch,
    ) -> lina_runtime::Result<Value> {
        self.caller.read_url(url, mime, props, limits, watch)
    }

    fn log(
        &self,
        level: LogLevel,
        prefix: &str,
        value: &Value,
        limits: &Limits,
        watch: &Watch,
    ) -> lina_runtime::Result<()> {
        let text = log_text(value, limits, watch)?;
        let message = if prefix.is_empty() {
            text
        } else {
            format!("{prefix} - {text}")
        };
        if let Ok(mut logs) = self.logs.lock() {
            logs.push(ScriptLog {
                level,
                message,
                at: lina_value::clock::now(),
            });
        }
        Ok(())
    }

    fn property(&self, name: &str) -> Option<String> {
        self.caller.property(name)
    }

    fn env_var(&self, name: &str) -> lina_runtime::Result<Option<String>> {
        self.caller.env_var(name)
    }

    fn properties(&self) -> Vec<(String, String)> {
        self.caller.properties()
    }

    fn env_vars(&self) -> lina_runtime::Result<Vec<(String, String)>> {
        self.caller.env_vars()
    }

    fn data_formats(&self) -> Vec<Value> {
        self.caller.data_formats()
    }

    fn run_script(&self, request: &mut ScriptRequest<'_>) -> lina_runtime::Result<ScriptOutcome> {
        self.caller.run_script(request)
    }
}

/// The inputs of a nested script, which must end by its deadline.
struct Inputs {
    values: HashMap<String, lina_value::Value>,
    deadline: Option<std::time::Instant>,
}

impl lina_runtime::InputSource for Inputs {
    fn input(&self, name: &str) -> Option<lina_runtime::Result<lina_value::Value>> {
        lina_runtime::InputSource::input(&self.values, name)
    }

    fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn deadline(&self) -> Option<std::time::Instant> {
        self.deadline
    }
}

fn compile_failure(error: &Error, source: &str, main: &str) -> ScriptFailure {
    let identifier = identifier_for(main);
    let location = match error.span {
        Some(span) if error.module == main => {
            SourceText::new(source, identifier.as_str()).location_value(span)
        }
        _ => unknown_location(&identifier),
    };
    ScriptFailure::Compile {
        message: error.message.clone(),
        location,
    }
}
