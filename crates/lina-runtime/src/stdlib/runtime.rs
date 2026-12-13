//! `lina::Runtime`: failing, catching failures, properties, the version and
//! waiting.
//!
//! `try` turns a catchable error into `{success: false, error: {kind,
//! message, location, stack}}`, where `kind` is the error kind name
//! for the error (see [`error_kind_label`]). Limits and cancellation are never
//! caught. `eval` and `run` execute other scripts through
//! [`crate::Host::run_script`], which hosts deny unless they grant it;
//! `dataFormatsDescriptor` and `props` list what the host provides.

use std::time::{Duration, Instant};

use lina_tree::Span;
use lina_value::{Object, ObjectBuilder, Value};

use crate::ctx::{LogLevel, ReaderInput, ScriptFailure, ScriptLog, ScriptRequest, ScriptValue};
use crate::error::{ErrorKind, Result, RuntimeError};
use crate::eval::Interp;
use crate::registry::Effects;
use crate::registry::RegistryBuilder;
use crate::stdlib::util::arg_at;
use crate::stdlib::util::{expecting, text_arg};

pub(crate) const MODULE: &str = "lina::Runtime";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "fail",
        0,
        1,
        "fail(message: String = \"\"): Nothing",
        "Fails with the message.",
        fail,
    )
    .example(
        r#"Runtime::try(() -> Runtime::fail("order not found")).success"#,
        r#"false"#,
    );
    r.func(
        MODULE,
        "failIf",
        2,
        3,
        "failIf(value: T, evaluator: (value: T) -> Boolean, message: String = \"the check failed\"): T",
        "Fails with the message when the evaluator returns true for the value; otherwise returns the value.",
        fail_if,
    ).example(r#"Runtime::failIf(3, (qty) -> qty < 0, "negative quantity")"#, r#"3"#);
    r.func(
        MODULE,
        "try",
        1,
        1,
        "try(delegate: () -> T): TryResult<T>",
        "Calls the function and returns `{success: true, result}`, or `{success: false, error}` when it fails.",
        try_call,
    ).example(r#"Runtime::try(() -> "42.50" as Number)"#, r#"{success: true, result: 42.5}"#);
    r.func(
        MODULE,
        "orElse",
        2,
        2,
        "orElse(previous: TryResult<T>, orElse: () -> R): T | R",
        "The result of a successful `try`; otherwise the fallback's value. The fallback must be a function without parameters, also when the `try` succeeded: `Runtime::orElse(r, 0)` fails with `TypeMismatch`, and `try(f) orElse 0` is a compile error (`LC024`): write `try(f) orElse () -> 0`.",
        or_else,
    )
    .example(
        r#"Runtime::orElse(Runtime::try(() -> "12a" as Number), () -> 0)"#,
        r#"0"#,
    );
    r.func(
        MODULE,
        "orElseTry",
        2,
        2,
        "orElseTry(previous: TryResult<T>, orElse: () -> R): TryResult<T | R>",
        "A successful `try` as it is; otherwise `try` of the fallback. The fallback must be a function without parameters, also when the `try` succeeded: `try(f) orElseTry 0` is a compile error (`LC024`).",
        or_else_try,
    )
    .example(
        r#"Runtime::orElseTry(Runtime::try(() -> "x" as Number), () -> 7)"#,
        r#"{success: true, result: 7}"#,
    );
    r.func(
        MODULE,
        "prop",
        1,
        1,
        "prop(propertyName: String): String | Null",
        "A property the host provides, or null.",
        prop,
    )
    .example_call(r#"Runtime::prop("app.region")"#)
    .effects(Effects::HOST);
    r.func(
        MODULE,
        "props",
        0,
        0,
        "props(): Object",
        "The properties the host lists.",
        props,
    )
    .example_call(r#"Runtime::props()"#)
    .effects(Effects::HOST);
    r.func(
        MODULE,
        "dataFormatsDescriptor",
        0,
        0,
        "dataFormatsDescriptor(): Array<DataFormatDescriptor>",
        "The data formats the host reads and writes, with their MIME types and properties.",
        data_formats_descriptor,
    )
    .example_call(r#"sizeOf(Runtime::dataFormatsDescriptor()) > 0"#)
    .effects(Effects::HOST);
    r.func(
        MODULE,
        "version",
        0,
        0,
        "version(): String",
        "The language level this release of Lina implements.",
        version,
    )
    .example_call(r#"Runtime::version()"#);
    r.func(
        MODULE,
        "wait",
        2,
        2,
        "wait(value: T, timeout: Number): T",
        "Returns the value after waiting the given milliseconds, a whole number not below zero (bounded by the run's time limit).",
        wait,
    )
    .example_call(r#"Runtime::wait("ready", 10)"#)
    .effects(Effects::WAIT);
    r.func(
        MODULE,
        "location",
        1,
        1,
        "location(value: Any): Location",
        "Where the value was created in the script: `{start, end, locationString, text, sourceIdentifier}`: `text` is what the function `locationString` gives, and the field `locationString` the line with carets under the value.",
        location,
    ).example_call(r#"Runtime::location("A1")"#);
    r.func(
        MODULE,
        "locationString",
        1,
        1,
        "locationString(value: Any): String",
        "The source line where the value was created, trimmed; for a value written over several lines, the first line, `...` and the last.",
        location_string,
    )
    .example_call(r#"Runtime::locationString([19.99, 5])"#);
    r.func(
        MODULE,
        "eval",
        2,
        5,
        "eval(fileToExecute: String, fs: Object, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult",
        "Evaluates another script. Functions passed through `inputValues` or returned in `result.value` keep the variables, types and inputs of the script that defined them. Requires a privilege the host grants. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.",
        eval_script,
    ).example_call(r#"Runtime::eval("main.lina", {"main.lina": "6 * 7"})"#).effects(Effects::HOST);
    r.func(
        MODULE,
        "run",
        2,
        5,
        "run(fileToExecute: String, fs: Object, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult",
        "Runs another script and writes its output. Requires a privilege the host grants. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.",
        run_script,
    ).example_call(r#"Runtime::run("main.lina", {"main.lina": "{total: 6 * 7}"})"#).effects(Effects::HOST);
    r.func(
        MODULE,
        "evalUrl",
        1,
        4,
        "evalUrl(url: String, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult",
        "Evaluates the script at a URL, as `readUrl` reads it. Requires the privileges the host grants for resources and execution. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.",
        eval_url,
    )
    .example_call(r#"Runtime::evalUrl("classpath://scripts/total.lina")"#)
    .effects(Effects::HOST);
    r.func(
        MODULE,
        "runUrl",
        1,
        4,
        "runUrl(url: String, readerInputs: Object | Null = {}, inputValues: Object | Null = {}, configuration: Object | Null = {}): TryResult",
        "Runs the script at a URL and writes its output, as `run` does. Requires the privileges the host grants for resources and execution. A null `readerInputs`, `inputValues` or `configuration` stands for `{}`. A reader input is `{value: Binary, mimeType: String, properties?: Object}`; `configuration.timeOut` bounds the script's run in whole milliseconds. Other fields fail.",
        run_url,
    )
    .example_call(r#"Runtime::runUrl("classpath://scripts/total.lina")"#)
    .effects(Effects::HOST);
}

fn fail(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let message = if args.is_empty() {
        String::new()
    } else {
        text_arg(args, 0)?
    };
    Err(RuntimeError::user(message))
}

fn fail_if(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let evaluator = function_arg(args, 1, "(value: T) -> Boolean", 1)?;
    let message = if args.len() > 2 {
        text_arg(args, 2)?
    } else {
        "the check failed".to_owned()
    };
    let verdict = interp.call(evaluator, std::slice::from_ref(arg_at(args, 0)), span)?;
    match verdict.plain() {
        Value::Bool(true) => Err(RuntimeError::user(message)),
        Value::Bool(false) => Ok(arg_at(args, 0).clone()),
        other => Err(expecting("Boolean", other)),
    }
}

fn try_call(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let delegate = function_arg(args, 0, "() -> T", 0)?;
    attempt(interp, delegate, span)
}

/// Calls a function without arguments and wraps its result or catchable
/// error. The caller has checked that the function takes no arguments: one
/// that needs some is a mistake in the script, not a failure to catch.
fn attempt(interp: &mut Interp<'_>, delegate: &Value, span: Span) -> Result<Value> {
    match interp.call(delegate, &[], span) {
        Ok(value) => success(interp, value),
        Err(error) if error.is_catchable() => Ok(failure(interp, &error)),
        Err(error) => Err(error),
    }
}

// The fallback is a function without parameters, checked also when a
// successful `try` skips it.
fn or_else(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let previous = try_result(arg_at(args, 0))?;
    let fallback = function_arg(args, 1, "() -> R", 0)?;
    if is_success(previous) {
        return Ok(previous.get("result").cloned().unwrap_or(Value::Null));
    }
    interp.call(fallback, &[], span)
}

fn or_else_try(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let previous = try_result(arg_at(args, 0))?;
    let fallback = function_arg(args, 1, "() -> R", 0)?;
    if is_success(previous) {
        return Ok(arg_at(args, 0).clone());
    }
    attempt(interp, fallback, span)
}

fn try_result(value: &Value) -> Result<&Object> {
    value
        .as_object()
        .filter(|object| {
            matches!(
                object.get("success").map(Value::plain),
                Some(Value::Bool(_))
            )
        })
        .ok_or_else(|| expecting("TryResult", value))
}

fn is_success(result: &Object) -> bool {
    matches!(
        result.get("success").map(Value::plain),
        Some(Value::Bool(true))
    )
}

/// A successful TryResult. `try` gives the result without the
/// metadata of its values (`"x" as String {f: 1}` becomes `"x"`).
fn success(interp: &mut Interp<'_>, value: Value) -> Result<Value> {
    let mut object = ObjectBuilder::new();
    object.push("success", Value::Bool(true));
    let result = without_metadata(interp, &value)?.unwrap_or(value);
    object.push("result", result);
    Ok(Value::object(object.build()))
}

/// The metadata `try` keeps: the schema a conversion gives its result
/// (`"2024-01-01" as Date {format: "yyyy-MM-dd"}`, a Binary's base).
const KEPT_BY_TRY: &[&str] = &["format", "locale", "base"];

/// The value with the metadata of it and its items and fields dropped,
/// or `None` when it has none. Key attributes and the metadata of
/// [`KEPT_BY_TRY`] stay. Each value counts as work, so the walk over a
/// value whose parts are shared stops at the run's deadline and memory
/// limit.
fn without_metadata(interp: &mut Interp<'_>, value: &Value) -> Result<Option<Value>> {
    interp.work(1u64)?;
    crate::stdlib::util::with_stack(|| without_metadata_at(interp, value))
}

fn without_metadata_at(interp: &mut Interp<'_>, value: &Value) -> Result<Option<Value>> {
    Ok(match value {
        Value::Annotated(annotated) => {
            let changed = without_metadata(interp, &annotated.value)?;
            let unchanged = changed.is_none();
            let inner = changed.unwrap_or_else(|| annotated.value.clone());
            let kept: Vec<_> = annotated
                .metadata
                .iter()
                .filter(|(key, _)| KEPT_BY_TRY.contains(&&*key.name))
                .cloned()
                .collect();
            if kept.len() == annotated.metadata.len() && annotated.raw.is_none() && unchanged {
                return Ok(None);
            }
            if annotated.attributes.is_none() && annotated.namespace.is_none() && kept.is_empty() {
                return Ok(Some(inner));
            }
            Some(Value::Annotated(std::sync::Arc::new(
                lina_value::Annotated {
                    value: inner,
                    metadata: Object::from_entries(kept),
                    attributes: annotated.attributes.clone(),
                    namespace: annotated.namespace.clone(),
                    raw: None,
                },
            )))
        }
        Value::Array(items) => {
            let changed = items
                .iter()
                .map(|item| without_metadata(interp, item))
                .collect::<Result<Vec<Option<Value>>>>()?;
            if changed.iter().all(Option::is_none) {
                return Ok(None);
            }
            Some(Value::array(
                changed
                    .into_iter()
                    .zip(items.iter())
                    .map(|(new, old)| new.unwrap_or_else(|| old.clone()))
                    .collect(),
            ))
        }
        Value::Object(object) => {
            let changed = object
                .iter()
                .map(|(_, value)| without_metadata(interp, value))
                .collect::<Result<Vec<Option<Value>>>>()?;
            if changed.iter().all(Option::is_none) {
                return Ok(None);
            }
            Some(Value::object(Object::from_entries(
                changed
                    .into_iter()
                    .zip(object.iter())
                    .map(|(new, (key, old))| (key.clone(), new.unwrap_or_else(|| old.clone())))
                    .collect(),
            )))
        }
        _ => None,
    })
}

fn failure(interp: &Interp<'_>, error: &RuntimeError) -> Value {
    let mut details = ObjectBuilder::new();
    details.push("kind", Value::string(error_kind_label(error)));
    details.push("message", Value::string(error.message.as_str()));
    details.push(
        "location",
        Value::string(interp.program().error_location(error)),
    );
    details.push(
        "stack",
        Value::array(
            interp
                .program()
                .error_stack(error)
                .into_iter()
                .map(Value::string)
                .collect(),
        ),
    );
    let mut object = ObjectBuilder::new();
    object.push("success", Value::Bool(false));
    object.push("error", Value::object(details.build()));
    Value::object(object.build())
}

/// The error kind name for an error, as `try` reports it in
/// `error.kind`: one of [`crate::error::kind`].
pub fn error_kind_label(error: &RuntimeError) -> &'static str {
    error.kind_name()
}

fn prop(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let name = text_arg(args, 0)?;
    interp
        .options()
        .host
        .check_privilege(crate::Privilege::Properties)?;
    Ok(interp
        .options()
        .host
        .property(&name)
        .map_or(Value::Null, Value::string))
}

fn props(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    let host = interp.options().host.clone();
    host.check_privilege(crate::Privilege::Properties)?;
    let properties = host.properties();
    Ok(Value::object(Object::from_entries(
        properties
            .into_iter()
            .map(|(name, value)| (lina_value::Key::new(name), Value::string(value)))
            .collect(),
    )))
}

fn data_formats_descriptor(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::array(interp.options().host.data_formats()))
}

fn version(_interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::string(crate::levels::CURRENT_LINA_LEVEL))
}

fn wait(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let Some(timeout) = arg_at(args, 1).as_number() else {
        return Err(expecting("Number", arg_at(args, 1)));
    };
    let millis = milliseconds(timeout, "timeout")?;
    let started =
        lina_value::clock::instant().ok_or_else(|| RuntimeError::no_clock("`Runtime::wait`"))?;
    // A wait too long for the clock waits for the deadline or a
    // cancellation.
    let mut end = started.checked_add(Duration::from_millis(millis));
    // A wait past the run's time limit ends at the limit and fails.
    if let Some(deadline) = interp.deadline() {
        let limit = deadline
            .checked_add(Duration::from_millis(1))
            .unwrap_or(deadline);
        end = Some(end.map_or(limit, |end| end.min(limit)));
    }
    loop {
        if let Some(cancel) = &interp.options().cancel
            && cancel.is_cancelled()
        {
            return Err(RuntimeError::new(
                ErrorKind::Cancelled,
                "the run was cancelled",
            ));
        }
        let now = Instant::now();
        let left = match end {
            Some(end) if now >= end => break,
            Some(end) => end.saturating_duration_since(now),
            None => Duration::MAX,
        };
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
    interp.check_interrupt()?;
    interp.tick(1)?;
    Ok(arg_at(args, 0).clone())
}

// Calls written as `location(x)` are resolved by the compiler from the
// argument expression. These run only when the functions are used as
// values, where nothing is known about the argument.
fn location(interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    let identifier = interp
        .source_of(None)
        .map_or("anonymous", |source| source.identifier())
        .to_owned();
    Ok(crate::source::unknown_location(&identifier))
}

fn location_string(_interp: &mut Interp<'_>, _args: &[Value], _span: Span) -> Result<Value> {
    Ok(Value::string(""))
}

/// A time in milliseconds: a whole number, not below zero.
fn milliseconds(number: &lina_value::Number, what: &str) -> Result<u64> {
    let millis = crate::stdlib::util::whole_number(number, what)?;
    u64::try_from(millis).map_err(|_| {
        crate::message::invalid_argument(format!("the {what} must not be negative, got {number}"))
    })
}

fn eval_script(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    execute(interp, args, false)
}

fn eval_url(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    execute_url(interp, args, false)
}

fn run_url(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    execute_url(interp, args, true)
}

/// `evalUrl` and `runUrl`: the script at the URL, read as `readUrl` reads
/// it, run as `eval` and `run` run a script of one file. The file keeps
/// the URL's last segment as its name.
fn execute_url(interp: &mut Interp<'_>, args: &[Value], write_output: bool) -> Result<Value> {
    let url = text_arg(args, 0)?;
    let host = interp.options().host.clone();
    host.check_privilege(crate::Privilege::Resource)?;
    host.check_privilege(crate::Privilege::Execution)?;
    let source = host.read_url(
        &url,
        Some("text/plain"),
        &Object::new(),
        &interp.options().limits,
        interp.watch(),
    )?;
    let Some(source) = source.as_str().map(str::to_owned) else {
        return Err(expecting("String", source.plain()));
    };
    let name = url
        .rsplit(['/', ':'])
        .find(|segment| !segment.is_empty())
        .unwrap_or("main.lina")
        .to_owned();
    let files = Value::object(Object::from_entries(vec![(
        lina_value::Key::new(name.as_str()),
        Value::string(source),
    )]));
    let mut forwarded = vec![Value::string(name), files];
    forwarded.extend(args.iter().skip(1).cloned());
    execute(interp, &forwarded, write_output)
}

fn run_script(interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    execute(interp, args, true)
}

/// `eval` and `run`: the host compiles and runs the script; the outcome
/// becomes `{success: true, result: {value, logs}}` (`run` adds `mimeType`
/// and `encoding`, and the value is the written Binary) or `{success:
/// false, error: {kind, message, location, stack, logs}}`.
fn execute(interp: &mut Interp<'_>, args: &[Value], write_output: bool) -> Result<Value> {
    let main = text_arg(args, 0)?;
    interp
        .options()
        .host
        .check_privilege(crate::Privilege::Execution)?;
    let files = match args.get(1).map(Value::plain) {
        Some(Value::Object(files)) => files
            .iter()
            .map(|(name, source)| match source.plain() {
                Value::String(text) => Ok((name.name.to_string(), text.to_string())),
                other => Err(expecting("String", other)),
            })
            .collect::<Result<Vec<_>>>()?,
        Some(other) => return Err(expecting("Dictionary<String>", other)),
        None => Vec::new(),
    };
    let reader_inputs = match args.get(2).map(Value::plain) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(inputs)) => inputs
            .iter()
            .map(|(name, input)| reader_input(&name.name, input))
            .collect::<Result<Vec<_>>>()?,
        Some(other) => return Err(expecting("Dictionary<ReaderInput>", other)),
    };
    let input_values = match args.get(3).map(Value::plain) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(values)) => values
            .iter()
            .map(|(name, value)| (name.name.to_string(), value.clone()))
            .collect(),
        Some(other) => return Err(expecting("Dictionary<Any>", other)),
    };
    // `configuration.timeOut` (milliseconds) bounds the script's run.
    let configuration = match args.get(4).map(Value::plain) {
        None | Some(Value::Null) => None,
        Some(Value::Object(configuration)) => Some(configuration),
        Some(other) => return Err(expecting("Object", other)),
    };
    let mut options = interp.options().clone();
    let timeout = match configuration {
        None => None,
        Some(configuration) => {
            // A misspelt `timeOut` would silently leave the script unbounded.
            crate::stdlib::util::only_known_fields(
                configuration,
                &["timeOut"],
                "a configuration",
                "field",
            )?;
            match configuration.get("timeOut").map(Value::plain) {
                None | Some(Value::Null) => None,
                Some(Value::Number(timeout)) => Some(milliseconds(timeout, "timeOut")?),
                Some(other) => return Err(expecting("Number", other)),
            }
        }
    };
    if let Some(timeout) = timeout {
        let timeout = Duration::from_millis(timeout);
        options.limits.timeout = Some(
            options
                .limits
                .timeout
                .map_or(timeout, |own| own.min(timeout)),
        );
    }
    if options.now.is_none() {
        options.now = interp.now().ok().cloned();
    }
    let watch = interp.watch().clone();
    let mut request = ScriptRequest {
        scope: interp.suspend(),
        main: &main,
        files,
        reader_inputs,
        input_values,
        write_output,
        options: &options,
        watch: &watch,
        counted: interp.counted(),
    };
    let host = interp.options().host.clone();
    let outcome = host.run_script(&mut request);
    interp.resume(request.scope)?;
    let outcome = outcome?;
    interp.count_script(outcome.counted);
    interp.tick(1)?;
    let logs = Value::array(
        outcome
            .logs
            .iter()
            .map(|log| log_value(log, &options))
            .collect::<Result<_>>()?,
    );
    let mut object = ObjectBuilder::new();
    match outcome.result {
        Ok(value) => {
            let mut result = ObjectBuilder::new();
            match value {
                ScriptValue::Value(value) => {
                    result.push("value", value);
                }
                ScriptValue::Written {
                    bytes,
                    mime,
                    encoding,
                } => {
                    result.push("value", Value::binary(bytes));
                    result.push("mimeType", Value::string(mime));
                    result.push("encoding", Value::string(encoding));
                }
            }
            result.push("logs", logs);
            object.push("success", Value::Bool(true));
            object.push("result", Value::object(result.build()));
        }
        Err(failure) => {
            let mut error = ObjectBuilder::new();
            match failure {
                ScriptFailure::Compile { message, location } => {
                    error.push("kind", Value::string(crate::error::kind::COMPILE_FAILED));
                    error.push("message", Value::string(message));
                    error.push("location", location);
                }
                ScriptFailure::Runtime {
                    error: cause,
                    location,
                    stack,
                } => {
                    error.push("kind", Value::string(error_kind_label(&cause)));
                    error.push("message", Value::string(cause.message.as_str()));
                    error.push("location", location);
                    error.push(
                        "stack",
                        Value::array(stack.into_iter().map(Value::string).collect()),
                    );
                }
            }
            error.push("logs", logs);
            object.push("success", Value::Bool(false));
            object.push("error", Value::object(error.build()));
        }
    }
    Ok(Value::object(object.build()))
}

/// A `readerInputs` entry: `{value: Binary, mimeType: String, properties?: Object}`.
fn reader_input(name: &str, input: &Value) -> Result<ReaderInput> {
    let Some(entry) = input.as_object() else {
        return Err(expecting("ReaderInput", input));
    };
    let bytes = match entry.get("value").map(Value::plain) {
        Some(Value::Binary(bytes)) => bytes.clone(),
        other => return Err(expecting("Binary", other.unwrap_or(&lina_value::NULL))),
    };
    let mime = match entry.get("mimeType").map(Value::plain) {
        Some(Value::String(mime)) => mime.to_string(),
        other => return Err(expecting("String", other.unwrap_or(&lina_value::NULL))),
    };
    let properties = match entry.get("properties").map(Value::plain) {
        None | Some(Value::Null) => Object::new(),
        Some(Value::Object(properties)) => properties.clone(),
        Some(other) => return Err(expecting("Object", other)),
    };
    crate::stdlib::util::only_known_fields(
        entry,
        &["value", "mimeType", "properties"],
        "a reader input",
        "field",
    )?;
    Ok(ReaderInput {
        name: name.to_owned(),
        bytes,
        mime,
        properties,
    })
}

fn log_value(log: &ScriptLog, options: &crate::RunOptions) -> Result<Value> {
    let level = match log.level {
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    };
    let at = log
        .at
        .ok_or_else(|| RuntimeError::no_clock("the timestamp of a log entry"))?;
    let timestamp = jiff::Timestamp::try_from(at)
        .map(|at| {
            at.to_zoned(options.time_zone.clone())
                .datetime()
                .to_string()
        })
        .unwrap_or_default();
    let mut object = ObjectBuilder::new();
    object.push("level", Value::string(level));
    object.push("timestamp", Value::string(timestamp));
    object.push("message", Value::string(log.message.as_str()));
    Ok(Value::object(object.build()))
}

/// A function argument, with a type error otherwise.
pub(crate) fn function_arg<'v>(
    args: &'v [Value],
    index: usize,
    expected: &str,
    count: usize,
) -> Result<&'v Value> {
    match args.get(index) {
        Some(value) if crate::stdlib::util::accepts_args(value, count) => Ok(value),
        found => Err(crate::message::mismatch(
            &format!("a function `{expected}`"),
            found.unwrap_or(&lina_value::NULL),
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::stdlib::util::{builtin_value, call_builtin};
    use crate::{Host, RunOptions};

    fn call(name: &str, args: &[Value]) -> Result<Value> {
        call_builtin(MODULE, name, args, &RunOptions::default())
    }

    fn field<'v>(value: &'v Value, path: &[&str]) -> Option<&'v Value> {
        path.iter()
            .try_fold(value, |value, name| value.as_object()?.get(name))
    }

    #[test]
    fn wait_takes_whole_milliseconds() {
        for (timeout, message) in [
            ("1.5", "the timeout must be a whole number, got 1.5"),
            ("-5", "the timeout must not be negative, got -5"),
        ] {
            let timeout = Value::Number(lina_value::Number::parse(timeout).unwrap());
            let error = call("wait", &[Value::Null, timeout]).unwrap_err();
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn fail_uses_the_message_or_nothing() {
        let error = call("fail", &[]).unwrap_err();
        assert_eq!((error.kind, error.message.as_str()), (ErrorKind::User, ""));
        let error = call("fail", &[Value::string("no consignee")]).unwrap_err();
        assert_eq!(error.message, "no consignee");
    }

    #[test]
    fn try_reports_success_and_failure() {
        let ok = call("try", &[builtin_value(MODULE, "version")]).unwrap();
        assert_eq!(format!("{ok:?}"), r#"{"success": true, "result": "0.1"}"#);
        let failed = call("try", &[builtin_value(MODULE, "fail")]).unwrap();
        assert_eq!(field(&failed, &["success"]), Some(&Value::Bool(false)));
        assert_eq!(
            field(&failed, &["error", "kind"]).and_then(Value::as_str),
            Some("UserFailure")
        );
        let keys: Vec<_> = field(&failed, &["error"])
            .and_then(Value::as_object)
            .map(|error| error.keys().map(|key| key.name.to_string()).collect())
            .unwrap_or_default();
        assert_eq!(keys, ["kind", "message", "location", "stack"]);
        let not_a_function = call("try", &[Value::from(5i64)]).unwrap_err();
        assert_eq!(
            not_a_function.message,
            "expected a function `() -> T`, got Number `5`"
        );
    }

    #[test]
    fn or_else_falls_back_only_on_failure() {
        let failed = call("try", &[builtin_value(MODULE, "fail")]).unwrap();
        let ok = call("try", &[builtin_value(MODULE, "version")]).unwrap();
        // `props()` of the default host is the empty object.
        let fallback = builtin_value(MODULE, "props");
        let empty = Value::object(Object::new());
        assert_eq!(
            call("orElse", &[failed.clone(), fallback.clone()]).unwrap(),
            empty
        );
        assert_eq!(
            call("orElse", &[ok.clone(), fallback.clone()]).unwrap(),
            Value::string("0.1")
        );
        let retried = call("orElseTry", &[failed, fallback.clone()]).unwrap();
        assert_eq!(field(&retried, &["result"]), Some(&empty));
        assert_eq!(call("orElseTry", &[ok.clone(), fallback]).unwrap(), ok);
    }

    #[test]
    fn or_else_takes_only_a_function_without_parameters() {
        let ok = call("try", &[builtin_value(MODULE, "version")]).unwrap();
        // Also when the successful `try` does not call it.
        for name in ["orElse", "orElseTry"] {
            for fallback in [
                Value::from(0i64),
                Value::Null,
                builtin_value(MODULE, "prop"),
            ] {
                let error = call(name, &[ok.clone(), fallback]).unwrap_err();
                assert_eq!(error_kind_label(&error), crate::error::kind::TYPE_MISMATCH);
            }
        }
    }

    #[test]
    fn error_kinds_have_names() {
        use crate::error::kind;
        let name = |kind| error_kind_label(&RuntimeError::new(kind, "x"));
        assert_eq!(name(ErrorKind::Type), kind::TYPE_MISMATCH);
        assert_eq!(name(ErrorKind::Coercion), kind::COERCION_FAILED);
        assert_eq!(name(ErrorKind::Arithmetic), kind::ARITHMETIC);
        let division = RuntimeError::from(lina_value::ArithmeticError::DivisionByZero);
        assert_eq!(error_kind_label(&division), kind::DIVISION_BY_ZERO);
        let number =
            crate::coerce::convert(&Value::string("x"), &lina_value::Type::Number).unwrap_err();
        assert_eq!(error_kind_label(&number), kind::INVALID_NUMBER);
        // Every class has a kind of its own code.
        for (label, code) in kind::ALL {
            assert!(!label.is_empty() && !code.is_empty());
        }
    }

    struct Properties;

    impl Host for Properties {
        fn property(&self, name: &str) -> Option<String> {
            (name == "region").then(|| "emea".to_owned())
        }
    }

    #[test]
    fn prop_reads_host_properties() {
        let options = RunOptions {
            host: Arc::new(Properties),
            ..RunOptions::default()
        };
        let found = call_builtin(MODULE, "prop", &[Value::string("region")], &options).unwrap();
        assert_eq!(found, Value::string("emea"));
        let missing = call_builtin(MODULE, "prop", &[Value::string("other")], &options).unwrap();
        assert!(missing.is_null());
    }

    #[test]
    fn wait_returns_its_value() {
        let value = Value::string("ready");
        assert_eq!(
            call("wait", &[value.clone(), Value::from(1i64)]).unwrap(),
            value
        );
    }

    #[test]
    fn eval_needs_a_privilege() {
        let files = Value::object(Object::new());
        let error = call("eval", &[Value::string("main.lina"), files]).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Permission);
    }
}
