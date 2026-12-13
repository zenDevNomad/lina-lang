//! Lina errors as the Python exceptions of `lina._errors`.

use lina::{ErrorClass, ErrorKind};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::convert::Unconvertible;

/// The exception class for an error: by its stage, and for runtime errors
/// by its code.
fn class_name(error: &lina::Error) -> &'static str {
    match error.kind {
        ErrorClass::Syntax => "LinaSyntaxError",
        ErrorClass::Compile => "LinaCompileError",
        ErrorClass::Format => "LinaFormatError",
        ErrorClass::Io => "LinaError",
        ErrorClass::Runtime(ErrorKind::Limit) => "LinaLimitError",
        ErrorClass::Runtime(ErrorKind::Cancelled) => "LinaTimeoutError",
        ErrorClass::Runtime(_) => "LinaRuntimeError",
    }
}

fn kind_name(class: ErrorClass) -> &'static str {
    match class {
        ErrorClass::Io => "io",
        ErrorClass::Syntax => "syntax",
        ErrorClass::Compile => "compile",
        ErrorClass::Runtime(_) => "runtime",
        ErrorClass::Format => "format",
    }
}

/// The Python exception for a Lina error. `source` is the text the
/// error's location points into, for the rendered diagnostic.
pub fn lina_error(py: Python<'_>, error: &lina::Error, source: Option<&str>) -> PyErr {
    match build(py, error, source) {
        Ok(error) => error,
        Err(failure) => failure,
    }
}

fn build(py: Python<'_>, error: &lina::Error, source: Option<&str>) -> PyResult<PyErr> {
    let errors = py.import("lina._errors")?;
    let class = errors.getattr(class_name(error))?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("code", error.code)?;
    kwargs.set_item("kind", kind_name(error.kind))?;
    kwargs.set_item("line", error.location.map(|location| location.line))?;
    kwargs.set_item("column", error.location.map(|location| location.column))?;
    kwargs.set_item("module", error.module.as_str())?;
    kwargs.set_item("help", error.help.as_deref())?;
    kwargs.set_item("data_path", error.data_path.as_deref())?;
    kwargs.set_item("rendered", lina::render(error, source))?;
    let exception = class.call((error.message.as_str(),), Some(&kwargs))?;
    Ok(PyErr::from_value(exception))
}

/// The error for a result with no Python form (a function or a type).
pub fn unconvertible(py: Python<'_>, why: Unconvertible) -> PyErr {
    let error = lina::Error {
        kind: ErrorClass::Format,
        code: ErrorKind::Format.code(),
        message: why.0,
        span: None,
        location: None,
        module: String::new(),
        help: None,
        data_path: None,
        module_text: None,
    };
    lina_error(py, &error, None)
}
