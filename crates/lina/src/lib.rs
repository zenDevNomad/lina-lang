//! Lina: compile and run Lina transformation scripts.
//!
//! ```text
//! let engine = Engine::new();
//! let script = engine.compile("%lina 0.1\noutput application/json\n---\npayload.name")?;
//! let output = script.run(Inputs::new().payload_bytes(br#"{"name": "Ada"}"#, "application/json"))?;
//! ```
//!
//! An [`Engine`] decides which modules scripts can import. A compiled
//! [`Script`] is immutable and `Send + Sync`; run it any number of times,
//! from any thread, each run with its own limits and clock.

// Errors are returned rarely and carry a source excerpt; boxing them would
// only make hosts dereference.
#![allow(clippy::result_large_err)]
#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod analysis;
mod bounds;
pub mod coverage;
mod diagnostic;
mod formats;
mod io;
mod loader;
mod memory;
pub mod native;
mod nested;
mod properties;
mod resources;
mod sandbox;
mod schemas;
mod serial;
mod stream;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use analysis::{Diagnostic, Severity, value_type};
pub use diagnostic::{Location, render};
pub use io::{
    DEFAULT_OUTPUT, InputValues, Inputs, LogCallback, LogSink, Output, Privileges, RunInfo,
    RunStats, StandardHost, log_json_line, log_text, mime_for_extension,
};
pub use lina_runtime::AllocationCount;
pub use lina_runtime::cost;
pub use lina_runtime::probe::{Probe, ProbePoint};
pub use lina_runtime::stream::{FoldKind, ProjectionPlan, StageKind};
pub use lina_runtime::{
    ErrorKind, Host, InputSource, Limits, LogLevel, NoHost, Privilege, Result as RuntimeResult,
    RunOptions, RuntimeError,
};
pub use memory::{CountingAllocator, set_allocation_counter};

/// A value on one line in the Lina format, as error messages show values
/// (`{a: 1,b: "x"}`), cut to `max_chars` characters, the last of which is
/// then `…`: for debuggers and test reports. Only the start of a huge value
/// is written.
pub fn inline_value(value: &Value, max_chars: usize) -> String {
    lina_formats::literal::error_text(value, max_chars)
}
pub use lina_value::TimeZone;
pub use lina_value::{Cancellation, Key, Number, Object, Value};
pub use loader::{
    CallbackResolver, FileLoader, ModuleAllowList, ModuleResolver, ModuleSource, ResolvedModule,
    bundled_module_source, read_module_source,
};
pub use properties::{parse_properties, read_properties_file};
pub use serial::{CODE_INCOMPATIBLE, CODE_UNSERIALIZABLE};
pub use stream::{Route, StreamPlan, Terminal, json_starts_array};

use lina_runtime::{CompileOptions, ModuleLoader, Program};
use lina_tree::Span;

/// Compiles scripts. Holds the module loader and compile options.
#[derive(Clone)]
pub struct Engine {
    loader: Arc<loader::EngineLoader>,
    options: CompileOptions,
    /// The directory of the script being compiled, for its relative
    /// schema paths.
    base_dir: Option<PathBuf>,
    /// Where `readUrl("classpath://…")` reads from in the scripts this
    /// engine compiles (see [`StandardHost::with_classpath_of`]).
    classpath: Classpath,
}

type MemoryFiles = Arc<HashMap<String, Arc<[u8]>>>;

/// The classpath of an engine's scripts: its module roots, and the
/// in-memory files of an engine without a file system, by path
/// (`data/rates.json`).
#[derive(Clone, Default)]
pub(crate) struct Classpath {
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) files: MemoryFiles,
}

/// The compile options of a new engine: declared input types are checked
/// against what the readers of text formats give.
fn compile_options() -> CompileOptions {
    CompileOptions {
        input_shape: Some(formats::input_shape),
        directive_check: Some(formats::directive_check),
        ..CompileOptions::default()
    }
}

/// Error messages show argument values in the Lina format, on one line.
fn install_value_printer() {
    lina_runtime::set_value_printer(lina_formats::literal::error_text);
    lina_formats::set_number_formatter(|number, pattern, locale, mode| {
        let mode = lina_runtime::patterns::rounding_mode(mode).ok()?;
        lina_runtime::patterns::format_number_in(number, pattern, mode, locale).ok()
    });
}

impl Default for Engine {
    fn default() -> Engine {
        Engine::new()
    }
}

impl Engine {
    /// An engine that can import only the bundled standard library.
    pub fn new() -> Engine {
        install_value_printer();
        Engine {
            loader: Arc::new(loader::EngineLoader::new(None)),
            options: compile_options(),
            base_dir: None,
            classpath: Classpath::default(),
        }
    }

    /// An engine with an in-memory module root. A file `lib/Fees.lina`
    /// can be imported as `lib::Fees` or `"./lib/Fees.lina"`. Quoted paths
    /// and schema references are relative to the file that names them.
    /// The files also form the classpath for `readUrl` and format schemas.
    /// A leading `/` on the supplied file names is optional.
    pub fn with_modules<T: Into<Vec<u8>>>(files: impl IntoIterator<Item = (String, T)>) -> Engine {
        let mut engine = Self::new()
            .with_classpath_files(files.into_iter().map(|(name, data)| (name, data.into())));
        engine.loader = Arc::new(loader::EngineLoader::with_files(
            engine.classpath.files.clone(),
        ));
        engine
    }

    /// Allows imports of modules from files under `roots`. Paths that
    /// resolve outside every root are rejected.
    pub fn with_module_roots(roots: Vec<PathBuf>) -> Engine {
        install_value_printer();
        Engine {
            loader: Arc::new(loader::EngineLoader::new(Some(FileLoader::new(
                roots.clone(),
            )))),
            options: compile_options(),
            base_dir: None,
            classpath: Classpath {
                roots,
                files: Arc::default(),
            },
        }
    }

    /// Gives the engine's scripts these in-memory files as their classpath,
    /// for hosts without a file system: `readUrl("classpath://a/b.json")`
    /// reads the entry `a/b.json` (a leading `/` is optional) when no
    /// module root has the file.
    pub fn with_classpath_files(
        mut self,
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Engine {
        let files = files
            .into_iter()
            .map(|(path, bytes)| {
                let path = path.replace('\\', "/");
                let path = path.trim_start_matches("./").trim_start_matches('/');
                (path.to_owned(), Arc::from(bytes))
            })
            .collect();
        self.classpath.files = Arc::new(files);
        self
    }

    /// Also resolves imports through `resolver`, after the bundled
    /// standard library and before files: a host's own module store.
    /// Resolvers added later are asked after earlier ones.
    pub fn with_resolver(mut self, resolver: Arc<dyn ModuleResolver>) -> Engine {
        self.loader = Arc::new(self.loader.with_resolver(resolver));
        self
    }

    /// Lets scripts import only the modules `allowed` lists (the standard
    /// library is always allowed). Quoted file imports are refused too.
    pub fn with_allowed_modules(mut self, allowed: ModuleAllowList) -> Engine {
        self.loader = Arc::new(self.loader.with_allow_list(allowed));
        self
    }

    /// Compiles `source` as [`Engine::compile`] does, resolving its imports
    /// through `resolver` first (see [`Engine::with_resolver`]).
    pub fn compile_with(
        &self,
        source: &str,
        resolver: Arc<dyn ModuleResolver>,
    ) -> Result<Script, Error> {
        self.clone().with_resolver(resolver).compile(source)
    }

    /// Restricts the inputs scripts may refer to without declaring them.
    pub fn with_inputs(mut self, inputs: Vec<String>) -> Engine {
        self.options.inputs = Some(inputs);
        self
    }

    /// Reads modules from these texts instead of the files at their paths,
    /// as an editor does for unsaved documents.
    pub fn with_file_overrides(mut self, overrides: HashMap<PathBuf, String>) -> Engine {
        self.loader = Arc::new(self.loader.with_overrides(&overrides));
        self
    }

    /// Compiles within `limits`: a compilation stops at the time limit,
    /// which starts now, and at the memory limit, and fails with `LR011` or
    /// `LR010` as a run does. A few lines of source can make the type
    /// checker's work grow fast, so a host that compiles untrusted scripts
    /// bounds it; `lina run` compiles within its run's limits.
    pub fn within_limits(self, limits: &Limits) -> Engine {
        self.within_options(&RunOptions {
            limits: limits.clone(),
            ..RunOptions::default()
        })
    }

    /// Compiles with the time limit, memory limit and cancellation token
    /// from `options`. Other options apply only when running a script.
    pub fn within_options(self, options: &RunOptions) -> Engine {
        memory::measured();
        self.within(lina_runtime::Watch::new(options))
    }

    /// Compiles within `watch`, as [`Engine::within_limits`] does.
    pub(crate) fn within(mut self, watch: lina_runtime::Watch) -> Engine {
        self.options.watch = Some(watch);
        self
    }

    /// Makes type errors in untyped code errors instead of
    /// warnings.
    pub fn with_strict_types(mut self, strict: bool) -> Engine {
        self.options.strict = strict;
        self
    }

    /// Reads the external schemas of a Lina module (`schema Name from
    /// "./file"`) into its type declarations. Schema files must be in the
    /// script's directory or the module roots.
    pub(crate) fn resolve_schemas(
        &self,
        module: &mut lina_tree::Module,
    ) -> Result<(), schemas::SchemaFailure> {
        let has_schemas = module.directives.iter().any(|directive| {
            matches!(directive, lina_tree::Directive::Type(decl) if decl.source.is_some())
        });
        if !has_schemas {
            return Ok(());
        }
        // The empty path denotes the root of the in-memory file map.
        // Never pass that root to a file-system loader.
        let mut bases: Vec<std::path::PathBuf> = self.base_dir.iter().cloned().collect();
        bases.extend(self.loader.directories());
        if let Some(dir) = self.loader.memory_dir() {
            if !dir.as_os_str().is_empty() {
                bases.push(dir.to_path_buf());
            }
            bases.push(PathBuf::new());
        } else if bases.is_empty() {
            bases.push(std::env::current_dir().unwrap_or_default());
        }
        let loader = self.loader.clone();
        schemas::resolve(module, &bases, &|path| loader.read_file(path))
    }

    /// Compiles source text.
    pub fn compile(&self, source: &str) -> Result<Script, Error> {
        // A script given as text is called `anonymous` in locations.
        self.compile_identified(source, "main", "anonymous")
    }

    /// Compiles as [`Engine::compile`] does and measures its phases into
    /// `timings`, also when compilation fails.
    pub fn compile_timed(
        &self,
        source: &str,
        timings: &mut CompileTimings,
    ) -> Result<Script, Error> {
        self.compile_measured(source, "main", "anonymous", Some(timings))
    }

    /// Compiles a file.
    pub fn compile_file(&self, path: &Path) -> Result<Script, Error> {
        self.compile_file_measured(path, None)
    }

    /// Compiles as [`Engine::compile_file`] does and measures its phases
    /// into `timings` (reading the file counts as parsing), also when
    /// compilation fails.
    pub fn compile_file_timed(
        &self,
        path: &Path,
        timings: &mut CompileTimings,
    ) -> Result<Script, Error> {
        self.compile_file_measured(path, Some(timings))
    }

    fn compile_file_measured(
        &self,
        path: &Path,
        mut timings: Option<&mut CompileTimings>,
    ) -> Result<Script, Error> {
        let started = timings.is_some().then(std::time::Instant::now);
        let read = std::fs::read_to_string(path);
        if let (Some(started), Some(timings)) = (started, timings.as_deref_mut()) {
            timings.parse += started.elapsed();
        }
        let source = read.map_err(|error| Error {
            kind: ErrorClass::Io,
            code: "LI001",
            message: format!("cannot read {}: {error}", path.display()),
            span: None,
            location: None,
            module: path.display().to_string(),
            help: None,
            data_path: None,
            module_text: None,
        })?;
        self.compile_at(path, &source, timings)
    }

    /// Compiles `source` as if it were the contents of the file at `path`:
    /// relative imports and the source identifier come from `path`.
    pub fn compile_file_source(&self, path: &Path, source: &str) -> Result<Script, Error> {
        self.compile_at(path, source, None)
    }

    fn compile_at(
        &self,
        path: &Path,
        source: &str,
        timings: Option<&mut CompileTimings>,
    ) -> Result<Script, Error> {
        let mut engine = self.clone();
        if let Some(dir) = path.parent() {
            engine.loader = Arc::new(self.loader.with_base_dir(dir.to_path_buf()));
            engine.base_dir = Some(loader::absolute_dir(dir));
        }
        let identifier = path
            .file_name()
            .map(|name| lina_runtime::source::identifier_for(&name.to_string_lossy()))
            .unwrap_or_default();
        engine.compile_measured(source, &path.display().to_string(), &identifier, timings)
    }

    /// Compiles source text known by a name such as `orders.lina`.
    pub fn compile_named(&self, source: &str, name: &str) -> Result<Script, Error> {
        let identifier = lina_runtime::source::identifier_for(name);
        if let Some(loader) = self.loader.for_memory_script(name) {
            let mut engine = self.clone();
            engine.loader = Arc::new(loader);
            return engine.compile_identified(source, name, &identifier);
        }
        self.compile_identified(source, name, &identifier)
    }

    /// Compiles with `identifier` as the source identifier that locations
    /// report (`location(x).sourceIdentifier`, `try` stacks).
    fn compile_identified(
        &self,
        source: &str,
        name: &str,
        identifier: &str,
    ) -> Result<Script, Error> {
        self.compile_measured(source, name, identifier, None)
    }

    /// Compiles as `compile_identified` does; with `timings`, measures
    /// parsing (with schema resolution), type checking and the rest of
    /// compilation into them.
    fn compile_measured(
        &self,
        source: &str,
        name: &str,
        identifier: &str,
        timings: Option<&mut CompileTimings>,
    ) -> Result<Script, Error> {
        // The trees are dropped on this stack too.
        lina_lower::with_stack(|| self.compile_on_stack(source, name, identifier, timings))
    }

    fn compile_on_stack(
        &self,
        source: &str,
        name: &str,
        identifier: &str,
        mut timings: Option<&mut CompileTimings>,
    ) -> Result<Script, Error> {
        let started = timings.is_some().then(std::time::Instant::now);
        let parsed = parse(source);
        if let (Some(started), Some(timings)) = (started, timings.as_deref_mut()) {
            timings.parse += started.elapsed();
        }
        if let Some(error) = parsed.errors.first() {
            return Err(syntax_error(source, name, error));
        }
        let mut module = parsed.module;
        let started = timings.is_some().then(std::time::Instant::now);
        let resolved = self.resolve_schemas(&mut module);
        if let (Some(started), Some(timings)) = (started, timings.as_deref_mut()) {
            timings.parse += started.elapsed();
        }
        resolved.map_err(|failure| Error {
            kind: ErrorClass::Compile,
            code: "LC020",
            message: failure.message,
            span: Some(failure.span),
            location: Some(Location::of(source, failure.span.start as usize)),
            module: name.to_owned(),
            help: None,
            data_path: None,
            module_text: None,
        })?;
        self.compile_module_measured(module, source, name, identifier, timings)
    }

    /// Compiles an already-parsed module; `source` is the text its spans
    /// point into and `identifier` the source identifier locations report.
    pub(crate) fn compile_module(
        &self,
        module: lina_tree::Module,
        source: &str,
        name: &str,
        identifier: &str,
    ) -> Result<Script, Error> {
        self.compile_module_measured(module, source, name, identifier, None)
    }

    fn compile_module_measured(
        &self,
        module: lina_tree::Module,
        source: &str,
        name: &str,
        identifier: &str,
        timings: Option<&mut CompileTimings>,
    ) -> Result<Script, Error> {
        let mut options = self.options.clone();
        options.source = Some(Arc::new(lina_runtime::source::SourceText::new(
            source, identifier,
        )));
        let loader = self.loader.for_compilation();
        let compiled = match timings {
            None => lina_runtime::compile(&module, &loader, &options),
            Some(timings) => {
                let started = std::time::Instant::now();
                let mut check = std::time::Duration::ZERO;
                let compiled = lina_runtime::compile_timed(&module, &loader, &options, &mut check);
                timings.check += check;
                timings.compile += started.elapsed().saturating_sub(check);
                compiled
            }
        };
        let program = compiled.map_err(|errors| {
            let error = errors.into_iter().next().unwrap_or_else(|| {
                lina_runtime::CompileError::new("LC000", "compilation failed", Span::default())
            });
            let in_main = error.module.is_empty() || error.module == "main";
            // An error in an imported module is located in its text.
            let module_text = (!in_main)
                .then(|| loader.source(&module_key_path(&error.module)))
                .flatten();
            let text = module_text.as_deref().unwrap_or(source);
            // The compilation's watch stopped it: a limit, as in a run.
            let kind = if error.code == lina_runtime::ErrorKind::Limit.code() {
                ErrorClass::Runtime(lina_runtime::ErrorKind::Limit)
            } else if error.code == lina_runtime::ErrorKind::Cancelled.code() {
                ErrorClass::Runtime(lina_runtime::ErrorKind::Cancelled)
            } else {
                ErrorClass::Compile
            };
            Error {
                kind,
                code: error.code,
                location: (in_main || module_text.is_some())
                    .then(|| Location::of(text, error.span.start as usize)),
                span: Some(error.span),
                message: error.message,
                module: if in_main {
                    name.to_owned()
                } else {
                    error.module
                },
                help: error.help,
                data_path: None,
                module_text,
            }
        })?;
        Ok(Script {
            inner: Arc::new(ScriptInner {
                plan: std::sync::OnceLock::new(),
                program: Arc::new(program),
                source: source.to_owned(),
                name: name.to_owned(),
                identifier: identifier.to_owned(),
                engine: self.clone(),
            }),
        })
    }
}

/// The module path an imported module's name (`acme::Utils`, or a file
/// path) stands for, to look up its text: the loader keeps texts by the
/// displayed path.
fn module_key_path(name: &str) -> lina_tree::ModulePath {
    lina_tree::ModulePath {
        segments: vec![name.to_owned()],
        is_file: true,
        span: Span::default(),
    }
}

/// How long the phases of a compilation took (see
/// [`Engine::compile_timed`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompileTimings {
    /// Reading the script file, parsing it and resolving its external
    /// schemas.
    pub parse: std::time::Duration,
    /// The type checker, over the script and the modules it imports.
    pub check: std::time::Duration,
    /// Everything else: lowering to the runtime's program, and loading
    /// and parsing imported modules.
    pub compile: std::time::Duration,
}

/// Parses Lina source into the syntax tree.
pub fn parse(source: &str) -> lina_tree::Parsed {
    lina_lower::parse(source)
}

/// Lets compiling move to a stack of its own on the current thread (the
/// default), or keeps it on the thread's stack, and returns the previous
/// setting. Compiling recurses over the script's tree, and a stack of its
/// own makes room for the deepest script the parser accepts on any thread.
/// A host whose callbacks must run on the thread's own stack (a JVM calling
/// through its foreign function interface: module resolvers are called
/// while a script compiles) keeps compiling there; a script nested too
/// deeply for the stack that is left then fails with `LR010`. Running
/// grows the stack only when it runs low, either way.
pub fn set_pass_stack(enabled: bool) -> bool {
    lina_lower::set_pass_stack(enabled)
}

/// Checks the syntax of `source`, a script known by `name`: the first
/// syntax error, as compiling reports it (`LP001`, or a compile error the
/// front end finds). Nothing else is checked.
pub fn check_syntax(source: &str, name: &str) -> Result<(), Error> {
    match parse(source).errors.first() {
        Some(error) => Err(syntax_error(source, name, error)),
        None => Ok(()),
    }
}

fn syntax_error(source: &str, name: &str, error: &lina_tree::SyntaxError) -> Error {
    Error {
        kind: if error.code.is_some() {
            ErrorClass::Compile
        } else {
            ErrorClass::Syntax
        },
        code: error.code(),
        message: error.message.clone(),
        span: Some(error.span),
        location: Some(Location::of(source, error.span.start as usize)),
        module: name.to_owned(),
        help: error.help.clone(),
        data_path: None,
        module_text: None,
    }
}

/// A time zone by IANA name (`Europe/Berlin`) or offset (`+02:00`, `Z`).
pub fn time_zone(name: &str) -> Result<TimeZone, Error> {
    lina_value::temporal::parse_time_zone(name).ok_or_else(|| Error {
        kind: ErrorClass::Io,
        code: "LI091",
        message: format!("unknown time zone `{name}`"),
        span: None,
        location: None,
        module: String::new(),
        help: Some(
            "use an IANA name such as `Europe/Berlin` or an offset such as `+02:00`".to_owned(),
        ),
        data_path: None,
        module_text: None,
    })
}

/// The system's time zone, or UTC when it cannot be determined.
pub fn system_time_zone() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

struct ScriptInner {
    /// The streaming plan, worked out on first use.
    plan: std::sync::OnceLock<Result<Arc<stream::PlanCore>, String>>,
    program: Arc<Program>,
    source: String,
    name: String,
    /// The source identifier locations report.
    identifier: String,
    /// The engine that compiled the script, for its streaming plan.
    engine: Engine,
}

/// A compiled script.
#[derive(Clone)]
pub struct Script {
    inner: Arc<ScriptInner>,
}

/// An input of a script: its name and, when declared, its media type and
/// reader properties.
#[derive(Clone, Debug)]
pub struct InputFormat {
    pub name: String,
    pub mime: Option<String>,
    pub properties: Vec<(String, Value)>,
    /// How often the script may read the input (references, counting one
    /// inside a function or lambda as two).
    pub uses: u32,
}

/// The output directive of a script: media type and writer properties.
#[derive(Clone, Debug)]
pub struct OutputFormat {
    pub mime: String,
    pub properties: Vec<(String, Value)>,
}

impl Script {
    /// The loader for the resources the script's formats name (flat file
    /// schemas, Avro schemas, Protobuf descriptors): files in the
    /// script's directory and the module roots.
    pub(crate) fn resources(&self) -> Arc<dyn lina_formats::ResourceLoader> {
        Arc::new(Classpath {
            roots: self.inner.engine.loader.directories(),
            files: self.inner.engine.classpath.files.clone(),
        })
    }

    /// `props` with the script's resource loader.
    pub(crate) fn with_resources(
        &self,
        mut props: lina_formats::Properties,
    ) -> lina_formats::Properties {
        props.set_loader(self.resources());
        props
    }
}

impl Script {
    /// The classpath of the engine that compiled or loaded the script.
    pub(crate) fn classpath(&self) -> &Classpath {
        &self.inner.engine.classpath
    }

    pub fn source(&self) -> &str {
        &self.inner.source
    }

    /// The declared output format, if any.
    pub fn output(&self) -> Option<OutputFormat> {
        self.inner.program.output().map(|output| OutputFormat {
            mime: output.mime.clone(),
            properties: output.properties.clone(),
        })
    }

    /// Declared inputs, and inputs the script uses without declaring them.
    pub fn inputs(&self) -> Vec<InputFormat> {
        self.inner
            .program
            .inputs()
            .iter()
            .map(|input| InputFormat {
                name: input.name.clone(),
                mime: input.mime.clone(),
                properties: input.properties.clone(),
                uses: input.uses,
            })
            .collect()
    }

    /// Runs the script on its inputs (values, or the [`InputValues`] of
    /// [`Script::read_inputs`]) and returns the result value. Inputs with
    /// a declared type are checked first. User-defined function values
    /// belong to one run. Passing one to an independent run and calling
    /// it there fails with `LR001`.
    pub fn evaluate(&self, inputs: &dyn InputSource, options: &RunOptions) -> Result<Value, Error> {
        let _run = crate::memory::enter_run(options)?;
        self.check_inputs(inputs)?;
        lina_runtime::run(&self.inner.program, inputs, options)
            .map_err(|error| self.runtime_error(error))
    }

    /// Evaluates as [`Script::evaluate`] does and adds what the run did to
    /// `stats`: its steps, its deepest call nesting and the time it took
    /// (`eval`), also when it fails.
    pub fn evaluate_with_stats(
        &self,
        inputs: &dyn InputSource,
        options: &RunOptions,
        stats: &mut RunStats,
    ) -> Result<Value, Error> {
        let _run = crate::memory::enter_run(options)?;
        let started = std::time::Instant::now();
        let result = self.check_inputs(inputs).and_then(|()| {
            let mut counters = lina_runtime::EvalStats::default();
            let result =
                lina_runtime::run_with_stats(&self.inner.program, inputs, options, &mut counters);
            stats.steps = counters.steps;
            stats.peak_depth = counters.peak_depth;
            result.map_err(|error| self.runtime_error(error))
        });
        stats.eval += started.elapsed();
        result
    }

    /// Checks that every input an `input` directive declares is given
    /// (`LI007` names the first that is not), and every given input that
    /// has a declared type (`input payload: Order`) against it. Checking
    /// reads the inputs that have a declared type. Inputs read from bytes
    /// in a format that has only text (CSV, XML, …) are read as the
    /// declared type: the text `"7"` becomes the Number `7` where a Number
    /// is declared, and the run sees the converted value. Values given as
    /// values must already have the declared types.
    pub fn check_inputs(&self, inputs: &dyn InputSource) -> Result<(), Error> {
        self.check_given(&|name| inputs.contains(name))?;
        self.check_types(inputs)
    }

    /// Fails with `LI007` for the first input an `input` directive declares
    /// that `given` says the run does not give. Empty content is given: a
    /// host passes it to read an input as empty.
    pub(crate) fn check_given(&self, given: &dyn Fn(&str) -> bool) -> Result<(), Error> {
        match self
            .inner
            .program
            .inputs()
            .iter()
            .find(|input| input.declared && !given(&input.name))
        {
            Some(input) => Err(missing_input_error(&input.name, input.mime.as_deref())),
            None => Ok(()),
        }
    }

    /// Checks every given input that has a declared type against it (see
    /// [`Script::check_inputs`]).
    pub(crate) fn check_types(&self, inputs: &dyn InputSource) -> Result<(), Error> {
        for input in self.inner.program.inputs() {
            let Some(ty) = &input.ty else {
                continue;
            };
            match inputs.conform(&input.name, ty) {
                None | Some(Ok(())) => {}
                Some(Err(lina_runtime::ConformError::Read(error))) => {
                    return Err(self.runtime_error(error));
                }
                Some(Err(lina_runtime::ConformError::Violation(violation))) => {
                    return Err(contract_error(&input.name, &violation));
                }
            }
        }
        Ok(())
    }

    /// The value of the input `name`, read in the format `mime`, as its
    /// declared type reads it (see [`Script::check_inputs`]); the value
    /// itself when the input has no declared type.
    pub(crate) fn conform_input(
        &self,
        name: &str,
        mime: Option<&str>,
        value: Value,
    ) -> Result<Value, Error> {
        let declared = self
            .inner
            .program
            .inputs()
            .iter()
            .find(|input| input.name == name)
            .and_then(|input| input.ty.clone());
        let Some(ty) = declared else {
            return Ok(value);
        };
        let source = self.input_source(name, mime);
        lina_runtime::contract::conform(&value, &ty, source, Some(crate::formats::input_source))
            .map_err(|violation| contract_error(name, &violation))
    }

    /// Type checker warnings: type errors in untyped Lina code.
    pub fn warnings(&self) -> Vec<Warning> {
        let mut locations = diagnostic::Locations::new(&self.inner.source);
        self.inner
            .program
            .warnings()
            .iter()
            .map(|warning| {
                let in_main = warning.module.is_empty() || warning.module == "main";
                Warning {
                    code: warning.code,
                    message: warning.message.clone(),
                    span: warning.span,
                    location: in_main.then(|| locations.at(warning.span.start as usize)),
                    module: if in_main {
                        self.inner.name.clone()
                    } else {
                        warning.module.clone()
                    },
                }
            })
            .collect()
    }

    pub(crate) fn runtime_error(&self, error: lina_runtime::RuntimeError) -> Error {
        // An input that could not be read when the script first used it:
        // the same error as when inputs are read before the run.
        if error.kind == ErrorKind::Format
            && error.kind_label == Some(lina_runtime::kind::INPUT_READ_FAILED)
        {
            return Error::format(error.message).with_data_path(error.data_path.map(|path| *path));
        }
        let in_main = error
            .module
            .as_deref()
            .is_none_or(|module| module == "main");
        let help = self
            .keyword_spelling_help(&error)
            .or_else(|| error.help.as_deref().cloned());
        // An error in an imported module is located in its text.
        let module_text = match (&error.module, in_main) {
            (Some(module), false) => self.inner.program.module_text(module),
            _ => None,
        };
        Error {
            kind: ErrorClass::Runtime(error.kind),
            code: error.kind.code(),
            location: match (in_main, &module_text, error.span) {
                (true, _, Some(span)) => {
                    Some(Location::of(&self.inner.source, span.start as usize))
                }
                (false, Some(text), Some(span)) => Some(Location::of(text, span.start as usize)),
                _ => None,
            },
            span: error.span,
            message: error.message,
            module: if in_main {
                self.inner.name.clone()
            } else {
                error.module.unwrap_or_default()
            },
            help,
            data_path: error.data_path.map(|path| *path),
            module_text,
        }
    }

    /// A script that uses a keyword Lina does not have (`a and b`) refers
    /// to a name that does not exist; the help names the Lina spelling.
    fn keyword_spelling_help(&self, error: &lina_runtime::RuntimeError) -> Option<String> {
        if error.kind != ErrorKind::UnresolvedReference {
            return None;
        }
        let name = error.message.split('`').nth(1)?;
        if name == "match" {
            return None;
        }
        if name.starts_with('$') {
            return Some(lina_runtime::DOLLAR_HELP.to_owned());
        }
        lina_lower::keyword_spelling_help(name).map(str::to_owned)
    }
}

/// The error for an input that an `input` directive declares, in the
/// format `mime` when it names one, but that the run does not give.
pub(crate) fn missing_input_error(name: &str, mime: Option<&str>) -> Error {
    let message = match mime {
        Some(mime) => format!(
            "the input `{name}` is declared as {} (`{mime}`), but the run does not give it",
            lina_formats::format_name(mime)
        ),
        None => format!("the input `{name}` is declared, but the run does not give it"),
    };
    Error {
        kind: ErrorClass::Format,
        code: "LI007",
        message,
        span: None,
        location: None,
        module: String::new(),
        help: Some("give the input; to read it as empty, give it empty content".to_owned()),
        data_path: Some(name.to_owned()),
        module_text: None,
    }
}

/// The error for an input that does not meet its declared type.
pub(crate) fn contract_error(name: &str, violation: &lina_runtime::contract::Violation) -> Error {
    Error {
        kind: ErrorClass::Format,
        code: "LI006",
        message: format!("the input `{name}` failed input validation: {violation}"),
        span: None,
        location: None,
        module: String::new(),
        help: Some(violation.help.clone().unwrap_or_else(|| {
            "the value does not match the type its `input` directive declares".to_owned()
        })),
        data_path: Some(format!("{name}{}", violation.path)),
        module_text: None,
    }
}

/// Something the type checker found that does not stop the script.
#[derive(Clone, Debug)]
pub struct Warning {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub location: Option<Location>,
    pub module: String,
}

/// Which stage an error comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    Io,
    Syntax,
    Compile,
    Runtime(ErrorKind),
    Format,
}

/// An error with a stable code and, when known, a source location.
#[derive(Clone, Debug)]
pub struct Error {
    pub kind: ErrorClass,
    pub code: &'static str,
    pub message: String,
    pub span: Option<Span>,
    pub location: Option<Location>,
    pub module: String,
    pub help: Option<String>,
    /// Where in the input or output data the error happened, when known:
    /// the input's name, or `output` for the written result, followed by
    /// the path into the value, such as `payload.items[2].price` or
    /// `output.rows[0]`. Readers, writers and input validation set it;
    /// errors raised by expressions have none.
    pub data_path: Option<String>,
    /// The text of the imported module the error is in, for the excerpt;
    /// `None` when the error is in the main script or has no location.
    pub module_text: Option<Arc<str>>,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl Error {
    pub fn format(message: impl Into<String>) -> Error {
        Error {
            kind: ErrorClass::Format,
            code: ErrorKind::Format.code(),
            message: message.into(),
            span: None,
            location: None,
            module: String::new(),
            help: None,
            data_path: None,
            module_text: None,
        }
    }

    /// Sets where in the input or output data the error happened (see
    /// [`Error::data_path`]).
    pub fn with_data_path(mut self, path: Option<String>) -> Error {
        if path.is_some() {
            self.data_path = path;
        }
        self
    }

    /// A failure to read the input `name`: `message`, and the reader's
    /// data path under the input's name.
    pub(crate) fn input(
        name: &str,
        message: impl Into<String>,
        error: &lina_formats::FormatError,
    ) -> Error {
        Error::format(message)
            .with_data_path(error.data_path.as_ref().map(|path| format!("{name}{path}")))
    }

    /// A failure to write the output, with the writer's data path under
    /// `output`.
    pub(crate) fn output(message: impl Into<String>, error: &lina_formats::FormatError) -> Error {
        Error::format(message)
            .with_data_path(error.data_path.as_ref().map(|path| format!("output{path}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_and_runs_lina() {
        let engine = Engine::new();
        let script = engine
            .compile("%lina 0.1\n---\n[1, 2] map ((x) -> x + 1)")
            .unwrap();
        let result = script
            .evaluate(&HashMap::new(), &RunOptions::default())
            .unwrap();
        assert_eq!(format!("{result:?}"), "[2, 3]");
    }

    #[test]
    fn scripts_are_thread_safe() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Script>();
        assert_send_sync::<Engine>();
    }

    #[test]
    fn runs_report_steps_and_depth() {
        let engine = Engine::new();
        let script = engine
            .compile("%lina 0.1\nvar f = (n) -> if (n <= 0) 0 else f(n - 1) + 1\n---\nf(30)")
            .unwrap();
        let mut stats = RunStats::default();
        let output = script
            .run_with_stats(Inputs::new(), &RunOptions::default(), &mut stats)
            .unwrap();
        assert_eq!(output.bytes, b"30");
        assert!(stats.steps > 30, "{stats:?}");
        assert!(stats.peak_depth > 30, "{stats:?}");
        assert!(
            stats.elapsed >= stats.read + stats.eval + stats.write,
            "{stats:?}"
        );

        // Deeper recursion shows as a deeper peak.
        let shallow = engine
            .compile("%lina 0.1\nvar f = (n) -> if (n <= 0) 0 else f(n - 1) + 1\n---\nf(3)")
            .unwrap();
        let mut shallow_stats = RunStats::default();
        shallow
            .run_with_stats(Inputs::new(), &RunOptions::default(), &mut shallow_stats)
            .unwrap();
        assert!(shallow_stats.peak_depth < stats.peak_depth);
        assert!(shallow_stats.steps < stats.steps);
    }

    #[test]
    fn failed_runs_keep_their_stats() {
        let engine = Engine::new();
        let script = engine
            .compile("%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)")
            .unwrap();
        let options = RunOptions {
            limits: Limits {
                max_call_depth: 50,
                ..Limits::default()
            },
            ..RunOptions::default()
        };
        let mut stats = RunStats::default();
        let mut out = Vec::new();
        let error = script
            .run_to_with_stats(Inputs::new(), &mut out, &options, &mut stats)
            .unwrap_err();
        assert_eq!(error.code, "LR010");
        assert!(stats.peak_depth >= 50, "{stats:?}");
        assert!(stats.steps >= 50, "{stats:?}");
    }

    #[test]
    fn compilation_reports_its_phases() {
        let engine = Engine::new();
        let source = "%lina 0.1\nvar twice = (n: Number): Number -> n * 2\n---\ntwice(21)";
        let mut timings = CompileTimings::default();
        let script = engine.compile_timed(source, &mut timings).unwrap();
        assert!(timings.parse > std::time::Duration::ZERO, "{timings:?}");
        assert!(timings.check > std::time::Duration::ZERO, "{timings:?}");
        assert!(timings.compile > std::time::Duration::ZERO, "{timings:?}");
        let output = script.run(Inputs::new(), &RunOptions::default()).unwrap();
        assert_eq!(output.bytes, b"42");

        let mut timings = CompileTimings::default();
        assert!(
            engine
                .compile_timed("%lina 0.1\n---\npayload.", &mut timings)
                .is_err()
        );
        assert!(timings.parse > std::time::Duration::ZERO, "{timings:?}");
    }

    #[test]
    fn logs_as_json_lines() {
        let object = Value::Object(Object::from_entries(vec![(
            Key::new("a"),
            Value::string("x\"y"),
        )]));
        let (limits, watch) = (Limits::default(), lina_runtime::Watch::default());
        assert_eq!(
            log_json_line(LogLevel::Info, "got", &object, &limits, &watch).unwrap(),
            r#"{"event":"log","level":"info","prefix":"got","value":{"a":"x\"y"}}"#
        );
        assert_eq!(
            log_json_line(LogLevel::Warn, "", &lina_value::NULL, &limits, &watch).unwrap(),
            r#"{"event":"log","level":"warn","prefix":"","value":null}"#
        );
    }

    /// `[acc, acc]` doubled `levels` times: 2^levels leaves in memory of
    /// `levels` arrays.
    fn shared(levels: usize) -> Value {
        (0..levels).fold(Value::string("ab"), |acc, _| {
            Value::array(vec![acc.clone(), acc])
        })
    }

    #[test]
    fn logged_text_stays_within_the_run_limits() {
        let huge = shared(40);
        let limits = Limits {
            max_string_bytes: 1024,
            ..Limits::default()
        };
        let watch = lina_runtime::Watch::default();
        let error = log_text(&huge, &limits, &watch).unwrap_err();
        assert_eq!(error.code(), "LR010", "{error}");
        let error = log_json_line(LogLevel::Info, "", &huge, &limits, &watch).unwrap_err();
        assert_eq!(error.code(), "LR010", "{error}");
        let passed = lina_runtime::Watch {
            deadline: Some(std::time::Instant::now()),
            cancel: None,
            memory: None,
        };
        let error = log_text(&huge, &Limits::default(), &passed).unwrap_err();
        assert_eq!(error.code(), "LR011", "{error}");
        assert_eq!(
            log_text(&shared(1), &limits, &watch).unwrap(),
            "[\n  \"ab\",\n  \"ab\"\n]"
        );
    }

    #[test]
    fn a_log_past_a_limit_ends_the_run() {
        let script = Engine::new()
            .compile(
                "%lina 0.1\noutput application/json\n---\nsizeOf(log((1 to 40) reduce (i, acc = \"ab\") -> [acc, acc]))",
            )
            .unwrap();
        let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
        let options = RunOptions {
            limits: Limits {
                max_string_bytes: 4096,
                ..Limits::default()
            },
            host: Arc::new(StandardHost {
                log: LogSink::Memory(Arc::clone(&logs)),
                ..StandardHost::default()
            }),
            ..RunOptions::default()
        };
        let error = script.run(Inputs::new(), &options).unwrap_err();
        assert_eq!(error.code, "LR010", "{error:?}");
        assert!(logs.lock().unwrap().is_empty());
    }
}
