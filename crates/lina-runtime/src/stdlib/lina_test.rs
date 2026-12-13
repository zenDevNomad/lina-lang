//! `lina::Test`: assertions and named tests for test scripts that
//! `lina unit` runs (`*.test.lina`).
//!
//! An assertion returns `true` or fails with a catchable error whose
//! message starts with `assertion failed`. `test(name, () -> …)` runs its
//! body and returns `{name, passed, message}` instead of failing, so a
//! script can hold any number of tests: its result is an array (or object)
//! of these records, which the runner reports one by one.

use lina_tree::Span;
use lina_value::{ObjectBuilder, Value};

use crate::coerce;
use crate::error::{Result, RuntimeError};
use crate::eval::Interp;
use crate::ops::equals;
use crate::registry::RegistryBuilder;
use crate::stdlib::runtime::function_arg;
use crate::stdlib::util::{arg_at, expecting, text_arg};

pub(crate) const MODULE: &str = "lina::Test";

/// The prefix of every assertion's failure message.
pub const FAILURE_PREFIX: &str = "assertion failed";

pub(crate) fn register(r: &mut RegistryBuilder) {
    r.func(
        MODULE,
        "assert",
        1,
        2,
        "assert(condition: Boolean, message: String = \"\"): true",
        "Returns true when the condition holds, and fails with the message otherwise.",
        assert,
    )
    .example(r#"Test.assert(sizeOf([1, 2]) == 2)"#, r#"true"#);
    r.func(
        MODULE,
        "assertEquals",
        2,
        3,
        "assertEquals(actual: Any, expected: Any, message: String = \"\"): true",
        "Returns true when the values are equal as `==` compares them, and fails showing both otherwise. The message must be a String also when the assertion holds.",
        assert_equals,
    )
    .example(r#"Test.assertEquals(upper("ok"), "OK")"#, r#"true"#);
    r.func(
        MODULE,
        "assertNotEquals",
        2,
        3,
        "assertNotEquals(actual: Any, unexpected: Any, message: String = \"\"): true",
        "Returns true when the values differ, and fails otherwise. The message must be a String also when the assertion holds.",
        assert_not_equals,
    )
    .example(r#"Test.assertNotEquals(1, 2)"#, r#"true"#);
    r.func(
        MODULE,
        "assertFails",
        1,
        2,
        "assertFails(delegate: () -> Any, contains: String = \"\"): String",
        "Calls the function, which must fail with a message containing the text; returns the message. A function that needs arguments fails with `TypeMismatch` instead of being called.",
        assert_fails,
    )
    .example(
        r#"Test.assertFails(() -> 1 / 0, "zero")"#,
        r#""division by zero""#,
    );
    r.func(
        MODULE,
        "test",
        2,
        2,
        "test(name: String, body: () -> Any): {name: String, passed: Boolean, message: String | Null}",
        "Runs the body and reports it as a test: passed unless the body fails. A body that needs arguments fails with `TypeMismatch` instead of being reported as a failed test.",
        test,
    )
    .example(
        r#"Test.test("adds", () -> Test.assertEquals(1 + 1, 2))"#,
        r#"{name: "adds", passed: true, message: null}"#,
    );
}

fn failure(message: &str, detail: String) -> RuntimeError {
    if message.is_empty() {
        RuntimeError::user(format!("{FAILURE_PREFIX}: {detail}"))
    } else {
        RuntimeError::user(format!("{FAILURE_PREFIX}: {message}: {detail}"))
    }
}

fn message_arg(args: &[Value], index: usize) -> Result<String> {
    if args.len() > index {
        text_arg(args, index)
    } else {
        Ok(String::new())
    }
}

fn assert(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let message = message_arg(args, 1)?;
    match arg_at(args, 0).plain() {
        Value::Bool(true) => Ok(Value::Bool(true)),
        Value::Bool(false) => Err(if message.is_empty() {
            RuntimeError::user(FAILURE_PREFIX.to_owned())
        } else {
            RuntimeError::user(format!("{FAILURE_PREFIX}: {message}"))
        }),
        other => Err(expecting("Boolean", other)),
    }
}

/// The most characters of a value an assertion's message shows.
const SHOWN_CHARS: usize = 1000;

/// A value in an assertion's message, cut to [`SHOWN_CHARS`] characters.
fn shown(value: &Value) -> String {
    coerce::inline_text(value, SHOWN_CHARS)
}

fn assert_equals(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (actual, expected) = (arg_at(args, 0), arg_at(args, 1));
    // The message is checked also when the assertion holds.
    let message = message_arg(args, 2)?;
    if equals(actual, expected) {
        return Ok(Value::Bool(true));
    }
    Err(failure(
        &message,
        format!("expected {} but got {}", shown(expected), shown(actual)),
    ))
}

fn assert_not_equals(_interp: &mut Interp<'_>, args: &[Value], _span: Span) -> Result<Value> {
    let (actual, unexpected) = (arg_at(args, 0), arg_at(args, 1));
    let message = message_arg(args, 2)?;
    if !equals(actual, unexpected) {
        return Ok(Value::Bool(true));
    }
    Err(failure(
        &message,
        format!("expected a value other than {}", shown(unexpected)),
    ))
}

fn assert_fails(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let delegate = function_arg(args, 0, "() -> Any", 0)?;
    let contains = message_arg(args, 1)?;
    match interp.call(delegate, &[], span) {
        Ok(value) => Err(RuntimeError::user(format!(
            "{FAILURE_PREFIX}: expected a failure but got {}",
            shown(&value)
        ))),
        Err(error) if error.is_catchable() => {
            if error.message.contains(&contains) {
                Ok(Value::string(error.message))
            } else {
                Err(RuntimeError::user(format!(
                    "{FAILURE_PREFIX}: expected a failure containing {:?} but got {:?}",
                    contains, error.message
                )))
            }
        }
        Err(error) => Err(error),
    }
}

fn test(interp: &mut Interp<'_>, args: &[Value], span: Span) -> Result<Value> {
    let name = text_arg(args, 0)?;
    let body = function_arg(args, 1, "() -> Any", 0)?;
    let (passed, message) = match interp.call(body, &[], span) {
        Ok(_) => (true, Value::Null),
        // Limits and cancellation still end the run.
        Err(error) if error.is_catchable() => (false, Value::string(error.message)),
        Err(error) => return Err(error),
    };
    let mut record = ObjectBuilder::new();
    record.push("name", Value::string(name));
    record.push("passed", Value::Bool(passed));
    record.push("message", message);
    Ok(Value::object(record.build()))
}
