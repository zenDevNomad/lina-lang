//! Typed errors with stable codes.
//!
//! Compile errors stop a program from being built. Runtime errors are either
//! catchable (`try`, `default` and `orElse` handle them) or
//! fatal: exceeded limits and cancellation always end the run.

use std::fmt;

use lina_tree::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// A value of the wrong type for an operation or function.
    Type,
    /// `as` could not convert the value.
    Coercion,
    /// Division by zero, overflow, a non-finite result.
    Arithmetic,
    /// A name that is not declared, imported or provided as an input.
    UnresolvedReference,
    /// A selector with `!` found nothing, or an index was required.
    MissingValue,
    /// `fail`, `failIf` or a failed assertion.
    User,
    /// Reading or writing a data format failed.
    Format,
    /// A host resource (`readUrl`, an import) could not be loaded.
    Resource,
    /// A capability the host did not grant, such as environment access.
    Permission,
    /// A regular expression that needs backtracking gave up on an input:
    /// one search took more than [`lina_value::pattern::BACKTRACK_LIMIT`]
    /// steps.
    Backtracking,
    /// An execution limit was exceeded. Not catchable.
    Limit,
    /// The host cancelled the run or its deadline passed. Not catchable.
    Cancelled,
    /// A bug in Lina. Not catchable.
    Internal,
}

impl ErrorKind {
    /// The stable code reported to hosts and in diagnostics.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Type => "LR001",
            ErrorKind::Coercion => "LR002",
            ErrorKind::Arithmetic => "LR003",
            ErrorKind::UnresolvedReference => "LR004",
            ErrorKind::MissingValue => "LR005",
            ErrorKind::User => "LR006",
            ErrorKind::Format => "LR007",
            ErrorKind::Resource => "LR008",
            ErrorKind::Permission => "LR009",
            ErrorKind::Backtracking => "LR012",
            ErrorKind::Limit => "LR010",
            ErrorKind::Cancelled => "LR011",
            ErrorKind::Internal => "LR099",
        }
    }

    pub fn is_catchable(self) -> bool {
        !matches!(
            self,
            ErrorKind::Limit | ErrorKind::Cancelled | ErrorKind::Internal
        )
    }

    /// The kind name `try` reports for an error of this class when the code
    /// raising it set no more specific one (see [`kind`]).
    pub fn default_label(self) -> &'static str {
        match self {
            ErrorKind::Type => kind::TYPE_MISMATCH,
            ErrorKind::Coercion => kind::COERCION_FAILED,
            ErrorKind::Arithmetic => kind::ARITHMETIC,
            ErrorKind::UnresolvedReference => kind::UNRESOLVED_REFERENCE,
            ErrorKind::MissingValue => kind::MISSING_VALUE,
            ErrorKind::User => kind::USER_FAILURE,
            ErrorKind::Format => kind::INVALID_DATA,
            ErrorKind::Resource => kind::RESOURCE_UNAVAILABLE,
            ErrorKind::Permission => kind::PERMISSION_DENIED,
            ErrorKind::Backtracking => kind::BACKTRACK_LIMIT,
            ErrorKind::Limit => kind::LIMIT_EXCEEDED,
            ErrorKind::Cancelled => kind::CANCELLED,
            ErrorKind::Internal => kind::INTERNAL,
        }
    }
}

/// The error kinds scripts see: `try` reports one in `error.kind`. Each
/// belongs to one error code (`LR001`, ...); a code has several kinds where
/// scripts benefit from telling them apart. `docs/error-codes.md` lists
/// them.
pub mod kind {
    /// `LR001`: a value of the wrong type for an operator, function or
    /// declared type.
    pub const TYPE_MISMATCH: &str = "TypeMismatch";
    /// `LR001`: a function called with too few or too many arguments.
    pub const WRONG_ARGUMENT_COUNT: &str = "WrongArgumentCount";
    /// `LR001`: an argument of the right type with a value the function
    /// does not accept, such as an unknown algorithm or charset.
    pub const INVALID_ARGUMENT: &str = "InvalidArgument";
    /// `LR002`: `as` or an implicit conversion cannot convert the value.
    pub const COERCION_FAILED: &str = "CoercionFailed";
    /// `LR002`: a String that is not a number where a Number is needed.
    pub const INVALID_NUMBER: &str = "InvalidNumber";
    /// `LR002`: text that is not valid hexadecimal, Base64 or URL encoding.
    pub const INVALID_ENCODING: &str = "InvalidEncoding";
    /// `LR003`: division or remainder by zero.
    pub const DIVISION_BY_ZERO: &str = "DivisionByZero";
    /// `LR003`: any other arithmetic failure: overflow, a result that is
    /// not a finite number, a result that needs rounding.
    pub const ARITHMETIC: &str = "ArithmeticFailed";
    /// `LR004`: a name that is not declared.
    pub const UNRESOLVED_REFERENCE: &str = "UnresolvedReference";
    /// `LR005`: a required value is missing.
    pub const MISSING_VALUE: &str = "MissingValue";
    /// `LR006`: the script failed on purpose.
    pub const USER_FAILURE: &str = "UserFailure";
    /// `LR007`: reading or writing a data format failed.
    pub const INVALID_DATA: &str = "InvalidData";
    /// `LR007`: an input could not be read when the script first used it.
    pub const INPUT_READ_FAILED: &str = "InputReadFailed";
    /// `LR008`: a host resource could not be loaded.
    pub const RESOURCE_UNAVAILABLE: &str = "ResourceUnavailable";
    /// `LR009`: a capability the host does not grant.
    pub const PERMISSION_DENIED: &str = "PermissionDenied";
    /// `LR012`: a regular expression gave up after too much backtracking.
    pub const BACKTRACK_LIMIT: &str = "BacktrackLimit";
    /// `LR010`: an execution limit. Never caught.
    pub const LIMIT_EXCEEDED: &str = "LimitExceeded";
    /// `LR011`: the run was cancelled. Never caught.
    pub const CANCELLED: &str = "Cancelled";
    /// `LR099`: a bug in Lina. Never caught.
    pub const INTERNAL: &str = "Internal";
    /// A script run by `eval` or `run` did not compile (`LP` and `LC`
    /// codes); only their results report it.
    pub const COMPILE_FAILED: &str = "CompileFailed";

    /// Every kind with its code, in the order the documentation lists them.
    pub const ALL: &[(&str, &str)] = &[
        (TYPE_MISMATCH, "LR001"),
        (WRONG_ARGUMENT_COUNT, "LR001"),
        (INVALID_ARGUMENT, "LR001"),
        (COERCION_FAILED, "LR002"),
        (INVALID_NUMBER, "LR002"),
        (INVALID_ENCODING, "LR002"),
        (DIVISION_BY_ZERO, "LR003"),
        (ARITHMETIC, "LR003"),
        (UNRESOLVED_REFERENCE, "LR004"),
        (MISSING_VALUE, "LR005"),
        (USER_FAILURE, "LR006"),
        (INVALID_DATA, "LR007"),
        (INPUT_READ_FAILED, "LR007"),
        (RESOURCE_UNAVAILABLE, "LR008"),
        (PERMISSION_DENIED, "LR009"),
        (LIMIT_EXCEEDED, "LR010"),
        (CANCELLED, "LR011"),
        (BACKTRACK_LIMIT, "LR012"),
        (INTERNAL, "LR099"),
        (COMPILE_FAILED, "LP, LC"),
    ];
}

/// A frame of the call stack at the point an error was raised.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceFrame {
    pub function: String,
    pub module: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeError {
    pub kind: ErrorKind,
    pub message: String,
    pub span: Option<Span>,
    /// The module the span refers to, such as `main` or `lina::core::Strings`.
    pub module: Option<String>,
    pub trace: Vec<TraceFrame>,
    /// A more specific kind than the class's default (one of [`kind`]),
    /// when the code raising the error knows it; `try` reports it as
    /// `error.kind`.
    pub kind_label: Option<&'static str>,
    /// A hint at the fix, shown under the message.
    pub help: Option<Box<String>>,
    /// The error arose from a null operand or argument. `default` catches
    /// these and failed coercions, but no other errors.
    pub from_null: bool,
    /// An argument of the builtin being called has a type it does not take;
    /// the call reports it for the whole call.
    pub argument: bool,
    /// Where in the input or output data the error happened, when that is
    /// known: the input's name or `output`, then the path into the value
    /// (`payload.items[2].price`). Set by readers, writers and input
    /// validation, not by expressions.
    pub data_path: Option<Box<String>>,
}

impl RuntimeError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> RuntimeError {
        RuntimeError {
            kind,
            message: message.into(),
            span: None,
            module: None,
            trace: Vec::new(),
            kind_label: None,
            help: None,
            from_null: false,
            argument: false,
            data_path: None,
        }
    }

    /// Records where in the input or output data the error happened (see
    /// [`RuntimeError::data_path`]).
    pub fn with_data_path(mut self, path: Option<String>) -> RuntimeError {
        if path.is_some() {
            self.data_path = path.map(Box::new);
        }
        self
    }

    /// Marks the error as a builtin argument of the wrong type.
    pub fn for_argument(mut self) -> RuntimeError {
        self.argument = true;
        self
    }

    pub fn with_kind_label(mut self, kind: &'static str) -> RuntimeError {
        self.kind_label = Some(kind);
        self
    }

    /// The kind `try` reports for the error.
    pub fn kind_name(&self) -> &'static str {
        self.kind_label.unwrap_or(self.kind.default_label())
    }

    /// Adds a hint at the fix.
    pub fn with_help(mut self, help: impl Into<String>) -> RuntimeError {
        self.help = Some(Box::new(help.into()));
        self
    }

    /// Marks the error as caused by a null value when one of `values` is null.
    pub fn null_cause(mut self, values: &[&lina_value::Value]) -> RuntimeError {
        if values.iter().any(|value| value.is_null()) {
            self.from_null = true;
        }
        self
    }

    /// Whether `default` replaces the failed expression: a failed coercion
    /// or an operation on null. Division by zero, failed
    /// calls on non-null values and `fail` are not caught.
    pub fn is_defaultable(&self) -> bool {
        self.is_catchable() && (self.kind == ErrorKind::Coercion || self.from_null)
    }

    pub fn type_error(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::Type, message)
    }

    pub fn coercion(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::Coercion, message)
    }

    pub fn arithmetic(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::Arithmetic, message)
    }

    pub fn user(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::User, message)
    }

    pub fn limit(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::Limit, message)
    }

    /// A string would exceed the string size limit of `max` bytes.
    pub fn string_limit(max: usize) -> RuntimeError {
        RuntimeError::limit(format!("a string would exceed the limit of {max} bytes"))
    }

    /// A collection would exceed the limit of `max` items.
    pub fn items_limit(max: usize) -> RuntimeError {
        RuntimeError::limit(format!(
            "a collection would exceed the limit of {max} items"
        ))
    }

    /// The output would exceed the output size limit of `max` bytes.
    pub fn output_limit(max: u64) -> RuntimeError {
        RuntimeError::limit(format!(
            "the output exceeds the limit of {max} bytes (`max_output_bytes`)"
        ))
    }

    /// The run holds more than its memory limit of `max` bytes.
    pub fn memory_limit(max: u64) -> RuntimeError {
        RuntimeError::limit(format!(
            "the run exceeded its memory limit of {max} bytes (`max_memory_bytes`)"
        ))
    }

    /// An output that its writer builds as one string would exceed the
    /// string size limit of `max` bytes.
    pub fn whole_output_limit(max: usize) -> RuntimeError {
        RuntimeError::limit(format!(
            "the output would exceed the string size limit of {max} bytes (`max_string_bytes`)"
        ))
        .with_help("every writer but JSON builds its whole output as one string before writing it")
    }

    /// The error of `what` on a host without a clock
    /// ([`lina_value::clock`]): the capability is missing, `LR009`.
    pub fn no_clock(what: &str) -> RuntimeError {
        RuntimeError::new(
            ErrorKind::Permission,
            format!("{what} needs a clock, and this host has none"),
        )
        .with_help("the playground's engine cannot read the time; run the script on the command line or in an embedding host")
    }

    /// The error for a search of `regex` that exceeded the backtracking
    /// limit.
    pub fn backtracking(regex: &lina_value::RegexValue) -> RuntimeError {
        RuntimeError::new(
            ErrorKind::Backtracking,
            format!(
                "the regular expression /{}/ needs more than {} backtracking steps on this input",
                regex.source,
                lina_value::pattern::BACKTRACK_LIMIT
            ),
        )
    }

    pub fn internal(message: impl Into<String>) -> RuntimeError {
        RuntimeError::new(ErrorKind::Internal, message)
    }

    /// Attaches a span unless one is already set; the innermost location wins.
    pub fn at(mut self, span: Span) -> RuntimeError {
        if self.span.is_none() {
            self.span = Some(span);
        }
        self
    }

    pub fn in_module(mut self, module: &str) -> RuntimeError {
        if self.module.is_none() {
            self.module = Some(module.to_owned());
        }
        self
    }

    pub fn code(&self) -> &'static str {
        self.kind.code()
    }

    pub fn is_catchable(&self) -> bool {
        self.kind.is_catchable()
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

impl From<lina_value::ArithmeticError> for RuntimeError {
    fn from(error: lina_value::ArithmeticError) -> RuntimeError {
        match error {
            lina_value::ArithmeticError::DivisionByZero => {
                RuntimeError::arithmetic("division by zero").with_kind_label(kind::DIVISION_BY_ZERO)
            }
            other => RuntimeError::arithmetic(other.to_string()),
        }
    }
}

/// An error found while compiling a module.
#[derive(Clone, Debug, PartialEq)]
pub struct CompileError {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub module: String,
    pub help: Option<String>,
    /// For an error inside an imported module: the import of the
    /// compiled script that leads to that module.
    pub import: Option<Span>,
}

impl CompileError {
    pub fn new(code: &'static str, message: impl Into<String>, span: Span) -> CompileError {
        CompileError {
            code,
            message: message.into(),
            span,
            module: String::new(),
            help: None,
            import: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> CompileError {
        self.help = Some(help.into());
        self
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CompileError {}

pub type Result<T, E = RuntimeError> = std::result::Result<T, E>;
