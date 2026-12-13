//! What a host controls about a run: limits, the clock, cancellation and
//! the capabilities behind `read`, `write`, `readUrl`, `log` and `p`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use lina_value::{Object, TimeZone, Value, Zoned};

use crate::error::{ErrorKind, Result, RuntimeError};
use crate::memory::{MemoryLimit, RunScope};

/// Resource limits for one run. Exceeding any of them ends the run with an
/// [`ErrorKind::Limit`] error that scripts cannot catch.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Nested function calls, counting recursion.
    pub max_call_depth: usize,
    /// Evaluation steps: function calls and items processed by builtins.
    pub max_steps: u64,
    /// The longest string a builtin may build, in bytes.
    pub max_string_bytes: usize,
    /// The most items an array or object may hold.
    pub max_collection_len: usize,
    /// Wall-clock time for the run.
    pub timeout: Option<Duration>,
    /// The most bytes the run may write as its output. Exceeding it ends
    /// the run with `LR010`; a streamed run has written the bytes before
    /// the one that crossed the limit.
    pub max_output_bytes: u64,
    /// The deepest nesting of arrays and objects the JSON reader accepts,
    /// for inputs and `read`.
    pub max_json_depth: usize,
    /// The most heap bytes the run may hold: what its thread allocated
    /// since the run started and did not free (see [`crate::memory`]).
    /// Exceeding it ends the run with `LR010`. Counted only when the host
    /// installed an allocation counter; `u64::MAX` is unlimited.
    pub max_memory_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_call_depth: 10_000,
            max_steps: u64::MAX,
            max_string_bytes: 256 * 1024 * 1024,
            max_collection_len: 100_000_000,
            timeout: None,
            max_output_bytes: u64::MAX,
            max_json_depth: 1000,
            max_memory_bytes: u64::MAX,
        }
    }
}

/// What ends a run before it is done: its deadline, the host's cancel
/// flag and its memory limit. The interpreter, the readers, and the
/// writers of `write` and of the output, check it as they work.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub deadline: Option<Instant>,
    pub cancel: Option<Arc<dyn lina_value::Cancellation>>,
    pub memory: Option<MemoryLimit>,
}

impl Watch {
    /// The watch of a run that starts now. The clock is read only for a
    /// time limit: `wasm32-unknown-unknown` has none.
    pub fn new(options: &RunOptions) -> Watch {
        Watch {
            deadline: options
                .limits
                .timeout
                .and_then(|timeout| Instant::now().checked_add(timeout)),
            cancel: options.cancel.clone(),
            memory: MemoryLimit::new(options.limits.max_memory_bytes),
        }
    }

    /// The scope of a run with this watch ([`RunScope`]): the memory the
    /// run holds is counted from here, drops check the deadline and the
    /// cancel flag, and a stopped run's values are dropped on another
    /// thread ([`lina_value::DropScope`]).
    pub fn scope(&self) -> RunScope {
        RunScope::enter(lina_value::DropScope::enter(
            self.deadline,
            self.cancel.clone(),
        ))
    }

    /// The watch that also ends at `deadline`, when that comes first.
    pub fn until(mut self, deadline: Option<Instant>) -> Watch {
        if let Some(deadline) = deadline {
            self.deadline = Some(self.deadline.map_or(deadline, |own| own.min(deadline)));
        }
        self
    }

    /// Fails with `LR011` once the host cancelled the run or its deadline
    /// passed, and with `LR010` once it holds more memory than its limit.
    /// The values the run then drops are dropped on another thread
    /// ([`lina_value::DropScope`]).
    pub fn check(&self) -> Result<()> {
        if let Some(cancel) = &self.cancel
            && cancel.is_cancelled()
        {
            lina_value::stopping();
            return Err(RuntimeError::new(
                ErrorKind::Cancelled,
                "the run was cancelled",
            ));
        }
        if let Some(deadline) = self.deadline
            && Instant::now() > deadline
        {
            lina_value::stopping();
            return Err(RuntimeError::new(
                ErrorKind::Cancelled,
                "the run exceeded its time limit",
            ));
        }
        if let Some(memory) = &self.memory {
            memory.check()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// The privileges a script may ask of its host. A host grants them (see
/// [`Host::check_privilege`]); `lina run --privileges` lists them by these
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Privilege {
    /// `envVar`, `envVars`.
    Environment,
    /// `readUrl`, `evalUrl`, `runUrl`.
    Resource,
    /// `eval`, `run`, `evalUrl`, `runUrl`.
    Execution,
    /// `prop`, `props`.
    Properties,
}

impl Privilege {
    pub const ALL: [Privilege; 4] = [
        Privilege::Environment,
        Privilege::Resource,
        Privilege::Execution,
        Privilege::Properties,
    ];

    /// The name of the privilege: `Environment`, ….
    pub fn name(self) -> &'static str {
        match self {
            Privilege::Environment => "Environment",
            Privilege::Resource => "Resource",
            Privilege::Execution => "Execution",
            Privilege::Properties => "Properties",
        }
    }

    /// The privilege of a name, ignoring ASCII case.
    pub fn from_name(name: &str) -> Option<Privilege> {
        Privilege::ALL
            .into_iter()
            .find(|privilege| privilege.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The error of a call that needs a privilege the host withholds.
    pub fn denied(self) -> RuntimeError {
        RuntimeError::new(
            ErrorKind::Permission,
            format!("this run does not have the privilege `{}`", self.name()),
        )
        .with_help(format!(
            "the host grants privileges; on the command line, pass `--privileges {}`",
            self.name()
        ))
    }
}

/// Capabilities the runtime needs from its host. Every method has a
/// conservative default, so a host only implements what it grants.
pub trait Host: Send + Sync {
    /// Whether the run may use `privilege`: an `Err` (usually
    /// [`Privilege::denied`]) fails the call that needs it. The default
    /// grants every privilege; the methods that do the work still refuse
    /// what the host does not provide.
    fn check_privilege(&self, _privilege: Privilege) -> Result<()> {
        Ok(())
    }

    /// `read(content, mime, properties)`: parse text or binary content
    /// within the run's limits, as inputs are read: the reader takes
    /// `limits.max_json_depth`, and stops with `LR010` or `LR011` when
    /// `watch` fires (its memory limit, deadline or cancellation).
    fn read(
        &self,
        _content: &Value,
        mime: &str,
        _properties: &Object,
        _limits: &Limits,
        _watch: &Watch,
    ) -> Result<Value> {
        Err(RuntimeError::new(
            ErrorKind::Format,
            format!("no reader is available for `{mime}`"),
        ))
    }

    /// `write(value, mime, properties)`: returns a String or Binary. The
    /// text is a string, so the writer stops with `LR010` once it would
    /// exceed `limits.max_string_bytes`, and with `LR011` when `watch`
    /// fires.
    fn write(
        &self,
        _value: &Value,
        mime: &str,
        _properties: &Object,
        _limits: &Limits,
        _watch: &Watch,
    ) -> Result<Value> {
        Err(RuntimeError::new(
            ErrorKind::Format,
            format!("no writer is available for `{mime}`"),
        ))
    }

    /// `readUrl(url, mime, properties)`, read within the run's limits and
    /// watch as [`Host::read`] reads.
    fn read_url(
        &self,
        url: &str,
        _mime: Option<&str>,
        _properties: &Object,
        _limits: &Limits,
        _watch: &Watch,
    ) -> Result<Value> {
        Err(RuntimeError::new(
            ErrorKind::Permission,
            format!("reading `{url}` is not allowed"),
        ))
    }

    /// `log(prefix, value)` and the `log*` family. A host that shows the
    /// value writes it within the run's limits, as [`Host::write`] does: a
    /// value whose parts are shared can be exponentially larger as text
    /// than in memory. The writer stops with `LR010` once the text would
    /// exceed `limits.max_string_bytes`, and with `LR011` when `watch`
    /// fires; the error ends the run.
    fn log(
        &self,
        _level: LogLevel,
        _prefix: &str,
        _value: &Value,
        _limits: &Limits,
        _watch: &Watch,
    ) -> Result<()> {
        Ok(())
    }

    /// `p(name)` and `Runtime::prop(name)`.
    fn property(&self, _name: &str) -> Option<String> {
        None
    }

    /// `envVar(name)`; denied unless the host grants it.
    fn env_var(&self, name: &str) -> Result<Option<String>> {
        Err(RuntimeError::new(
            ErrorKind::Permission,
            format!("reading the environment variable `{name}` is not allowed"),
        ))
    }

    /// `props()`: the properties `property` can find, by name.
    fn properties(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// `envVars()`: every environment variable; denied unless the host
    /// grants environment access.
    fn env_vars(&self) -> Result<Vec<(String, String)>> {
        Err(RuntimeError::new(
            ErrorKind::Permission,
            "reading the environment variables is not allowed",
        ))
    }

    /// `dataFormatsDescriptor()`: the data formats the host reads and
    /// writes, each `{name, binary, defaultEncoding, extensions,
    /// defaultMimeType, acceptedMimeTypes, readerProperties,
    /// writerProperties}`.
    fn data_formats(&self) -> Vec<Value> {
        Vec::new()
    }

    /// `lina::Runtime::eval` and `run`: compile and run another script from
    /// an in-memory set of files. Denied unless the host grants it. An `Err`
    /// fails the calling script; failures of the script itself are part of
    /// the outcome.
    fn run_script(&self, request: &mut ScriptRequest<'_>) -> Result<ScriptOutcome> {
        let what = if request.write_output { "run" } else { "eval" };
        Err(RuntimeError::new(
            ErrorKind::Permission,
            format!("running scripts with `{what}` is not allowed by the host"),
        ))
    }
}

/// A script for [`Host::run_script`].
pub struct ScriptRequest<'a> {
    pub(crate) scope: crate::eval::ScriptScope<'a>,
    /// The file to run, one of `files`.
    pub main: &'a str,
    /// File names (`main.lina`, `/lib/Fees.lina`) and their text. A module
    /// `a::b::C` is the file `/a/b/C.lina`.
    pub files: Vec<(String, String)>,
    /// Inputs given as bytes in a data format.
    pub reader_inputs: Vec<ReaderInput>,
    /// Inputs given as values.
    pub input_values: Vec<(String, Value)>,
    /// `run`: write the result in the script's output format (by default
    /// `application/lina`); `eval` returns the value.
    pub write_output: bool,
    /// The calling run's options: the script inherits its limits, clock,
    /// time zone and cancellation. Its time limit starts with the script.
    pub options: &'a RunOptions,
    /// The calling run's deadline and cancellation, which end the script
    /// too: a script cannot outlive the run that started it.
    pub watch: &'a Watch,
    /// The calling run's evaluation steps so far, and in `peak_depth` the
    /// call depth of the call that starts the script. The script counts on
    /// from them ([`Self::evaluate`]), so it shares the caller's
    /// step and call depth limits.
    pub counted: crate::EvalStats,
}

/// An input of a [`ScriptRequest`] given as bytes.
pub struct ReaderInput {
    pub name: String,
    pub bytes: Arc<[u8]>,
    pub mime: String,
    pub properties: Object,
}

/// What a script run by [`Host::run_script`] produced, and what it logged.
pub struct ScriptOutcome {
    pub result: std::result::Result<ScriptValue, ScriptFailure>,
    pub logs: Vec<ScriptLog>,
    /// The caller's steps and call depth counted on with the script's:
    /// the steps the caller has taken once the script is done, and the
    /// deepest call nesting reached.
    pub counted: crate::EvalStats,
}

/// The result of a script that succeeded.
pub enum ScriptValue {
    /// `eval`: the result before writing.
    Value(Value),
    /// `run`: the written output.
    Written {
        bytes: Vec<u8>,
        mime: String,
        encoding: String,
    },
}

/// Why a script failed.
pub enum ScriptFailure {
    /// It did not compile. `location` is a location value (see
    /// [`crate::source::SourceText::location_value`]).
    Compile { message: String, location: Value },
    /// It failed while running: the error, its location value and its
    /// stack frames (`name (source:line:column)`).
    Runtime {
        error: RuntimeError,
        location: Value,
        stack: Vec<String>,
    },
}

/// A value the script logged.
pub struct ScriptLog {
    pub level: LogLevel,
    /// `prefix - value` or the value, as the log prints it.
    pub message: String,
    /// When it was logged; `None` on a host without a clock, where the
    /// logs cannot be given with their timestamps.
    pub at: Option<SystemTime>,
}

/// A host that grants nothing.
#[derive(Debug, Default)]
pub struct NoHost;

impl Host for NoHost {}

#[derive(Clone)]
pub struct RunOptions {
    pub limits: Limits,
    /// The value of `now()` for the whole run. `None` reads the system clock
    /// once when the run starts.
    pub now: Option<Zoned>,
    /// The zone used by `now()` and by conversions that need one.
    pub time_zone: TimeZone,
    pub cancel: Option<Arc<dyn lina_value::Cancellation>>,
    pub host: Arc<dyn Host>,
    /// Seed for `random`, `randomInt` and `uuid`; `None` uses system entropy.
    pub random_seed: Option<u64>,
    /// Told about each expression the run evaluates (coverage, debuggers).
    pub probe: Option<Arc<dyn crate::probe::Probe>>,
}

impl Default for RunOptions {
    fn default() -> RunOptions {
        RunOptions {
            limits: Limits::default(),
            now: None,
            time_zone: TimeZone::UTC,
            cancel: None,
            host: Arc::new(NoHost),
            random_seed: None,
            probe: None,
        }
    }
}

impl std::fmt::Debug for RunOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunOptions")
            .field("limits", &self.limits)
            .field("now", &self.now)
            .field("time_zone", &self.time_zone)
            .field("random_seed", &self.random_seed)
            .finish_non_exhaustive()
    }
}
