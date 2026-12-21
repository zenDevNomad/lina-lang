//! Compiles syntax trees into resolved nodes.
//!
//! Names resolve, innermost first, to locals of the current function,
//! values captured from enclosing functions, module-level declarations,
//! imported names, the `lina::Core` prelude, and finally (when allowed) to
//! inputs supplied at run time.

// Allowed: indexes the compiler allocated (modules, functions, slots) and
// counters of their sizes.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lina_tree as tree;
use lina_tree::{Span, TypeKind};
use lina_value::{
    FieldType, FunctionType, Namespace, Number, ObjectType, ParamType, Str, Type, Value,
};

use crate::error::CompileError;
use crate::node::*;
use crate::registry::{BuiltinId, CORE, registry};
use crate::source::SourceText;

/// Supplies library modules that are not builtin, such as `mylib::Utils`
/// or a bundled module written in Lina.
pub trait ModuleLoader: Send + Sync {
    /// Returns the parsed module for a `::` path or a quoted file path, or
    /// `None` when no such module exists.
    fn load(&self, path: &tree::ModulePath) -> Result<Option<tree::Module>, LoadError>;

    /// Resolve a file import relative to its importer, including imports
    /// inside `do` blocks. The main script has no importer name. A loader
    /// that already accepts the spelling in the source returns `None`.
    fn relative_import(
        &self,
        _importer: Option<&str>,
        _path: &tree::ModulePath,
    ) -> Option<tree::ModulePath> {
        None
    }

    /// The text of the module `load` last returned for `path`, for probes
    /// (coverage, debuggers). `None` when the loader keeps no texts.
    fn source(&self, _path: &tree::ModulePath) -> Option<Arc<str>> {
        None
    }
}

/// Why a module could not be loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadError {
    pub message: String,
    /// Where in the module's own text the problem is, such as a syntax
    /// error; `None` reports it at the import.
    pub span: Option<Span>,
}

impl From<String> for LoadError {
    fn from(message: String) -> LoadError {
        LoadError {
            message,
            span: None,
        }
    }
}

/// A loader that knows no modules.
pub struct NoModules;

impl ModuleLoader for NoModules {
    fn load(&self, _path: &tree::ModulePath) -> Result<Option<tree::Module>, LoadError> {
        Ok(None)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CompileOptions {
    /// When set, only these names (plus declared `input`s) may be used as
    /// inputs; any other unknown name is a compile error. When unset, unknown
    /// names are inputs looked up at run time.
    pub inputs: Option<Vec<String>>,
    /// The main module's source text, for `location`, `locationString` and
    /// the locations a failed `try` reports.
    pub source: Option<Arc<SourceText>>,
    /// Type errors in untyped code are errors too, not
    /// warnings (`lina analyze --strict`).
    pub strict: bool,
    /// What the reader of an input's media type gives, when it has only
    /// text, and the format's name: a declared input type the reader can
    /// never give is a warning (`LC025`). `None` skips the check.
    pub input_shape: Option<InputShape>,
    /// Checks the format and properties of an `input` or `output`
    /// directive; a problem is a compile error (`LC002`). `None` skips the
    /// check.
    pub directive_check: Option<DirectiveCheck>,
    /// What ends the compilation before it is done: a deadline, a cancel
    /// flag or a memory limit. The compiler and the type checker check it
    /// as they work, and the compilation then fails with the watch's
    /// error (`LR011` or `LR010`): a script that `eval` compiles inside a
    /// run must not outlast the run, and a few lines of source can make
    /// the checker's work grow fast. `None` compiles to the end.
    pub watch: Option<crate::Watch>,
}

/// Checks an `input` (`output` false) or `output` directive's media type
/// and properties; `Some` is the problem (see
/// [`CompileOptions::directive_check`]).
pub type DirectiveCheck =
    fn(output: bool, mime: &str, properties: &[(String, Value)]) -> Option<String>;

/// The shape and name of the values a media type's reader gives, when the
/// format has only text (see [`CompileOptions::input_shape`]).
pub type InputShape = fn(&str) -> Option<(crate::contract::Shape, &'static str)>;

#[derive(Clone, Debug)]
pub struct OutputSpec {
    pub mime: String,
    pub properties: Vec<(String, Value)>,
}

#[derive(Clone, Debug)]
pub struct InputSpec {
    pub name: String,
    pub mime: Option<String>,
    pub properties: Vec<(String, Value)>,
    /// The declared type (`input payload: Order application/json`), which
    /// hosts check the value against before running.
    pub ty: Option<Arc<Type>>,
    /// How often the script may read the input: the references to it, a
    /// reference inside a function or lambda counting as two.
    pub uses: u32,
    /// Whether an `input` directive declares it; hosts must give a declared
    /// input. The others are names the script uses without declaring them.
    pub declared: bool,
}

#[derive(Debug)]
pub(crate) enum GlobalKind {
    Var(Arc<Template>),
    Input(Str),
}

#[derive(Debug)]
pub(crate) struct GlobalDef {
    pub name: Str,
    pub kind: GlobalKind,
}

#[derive(Debug, Default)]
pub(crate) struct Exports {
    pub vars: HashMap<String, u32>,
    pub funs: HashMap<String, u32>,
    pub types: HashMap<String, Arc<Type>>,
    pub namespaces: HashMap<String, Arc<Namespace>>,
    /// The values and types the module declares without `export`, which
    /// an importer may not use (`LC014`).
    pub private: HashSet<String>,
}

#[derive(Debug)]
pub(crate) struct CompiledModule {
    pub name: String,
    pub globals: Vec<GlobalDef>,
    pub functions: Vec<FunctionDef>,
    pub exports: Exports,
    pub main: Option<Arc<Template>>,
    /// Every `ns` the module declares, in the header or in `do` blocks, in
    /// source order.
    pub declared_namespaces: Vec<Arc<Namespace>>,
    /// The module's text, when the host gave it.
    pub source: Option<Arc<SourceText>>,
    /// The text of an imported module, for probes only: `location()` and
    /// errors keep reporting imported modules as before.
    pub probe_source: Option<Arc<SourceText>>,
    /// The declared types, which keep the targets of type references alive.
    #[allow(dead_code)]
    pub declared_types: Vec<Arc<Type>>,
}

/// A compiled program, ready to run any number of times, from any thread.
#[derive(Debug)]
pub struct Program {
    pub(crate) modules: Vec<CompiledModule>,
    pub(crate) main: ModuleIdx,
    pub(crate) output: Option<OutputSpec>,
    pub(crate) inputs: Vec<InputSpec>,
    pub(crate) reads_metadata: bool,
    pub(crate) warnings: Vec<CompileError>,
}

impl Program {
    pub fn output(&self) -> Option<&OutputSpec> {
        self.output.as_ref()
    }

    /// What the type checker found that does not stop the program: type
    /// errors in untyped Lina code. Each carries the module it is in.
    pub fn warnings(&self) -> &[CompileError] {
        &self.warnings
    }

    /// Declared inputs and the inputs the program refers to without declaring.
    pub fn inputs(&self) -> &[InputSpec] {
        &self.inputs
    }

    /// The source text of a module by name (`None` and `"main"` are the
    /// main module), when the host gave it.
    pub fn source_of(&self, module: Option<&str>) -> Option<&SourceText> {
        let index = match module {
            None | Some("main") => self.main as usize,
            Some(name) => self
                .modules
                .iter()
                .position(|candidate| candidate.name == name)?,
        };
        self.modules.get(index)?.source.as_deref()
    }

    /// The text of an imported module by name, when the loader kept it.
    pub fn module_text(&self, name: &str) -> Option<Arc<str>> {
        let module = self.modules.iter().find(|module| module.name == name)?;
        let source = module.source.as_ref().or(module.probe_source.as_ref())?;
        Some(Arc::from(source.text()))
    }

    /// The location string of a runtime error (`"\n5| …\n    ^^^"`), or
    /// `unknown location`.
    pub fn error_location(&self, error: &crate::RuntimeError) -> String {
        match (error.span, self.source_of(error.module.as_deref())) {
            (Some(span), Some(source)) => source.location_string(span),
            _ => "unknown location".to_owned(),
        }
    }

    /// The location value of a runtime error (see
    /// [`SourceText::location_value`]).
    pub fn error_location_value(&self, error: &crate::RuntimeError) -> Value {
        let source = self.source_of(error.module.as_deref());
        match (error.span, source) {
            (Some(span), Some(source)) => source.location_value(span),
            _ => crate::source::unknown_location(
                source.map_or("anonymous", |source| source.identifier()),
            ),
        }
    }

    /// The stack of a runtime error as `try` lists it, innermost
    /// first: `name (source:line:column)` with the position each frame had
    /// reached (the error, or the call into the next frame), ending with
    /// `main`. Frames without a known source are left out.
    pub fn error_stack(&self, error: &crate::RuntimeError) -> Vec<String> {
        let mut frames = Vec::new();
        let mut at = error.span.map(|span| (span, error.module.clone()));
        let mut push = |name: &str, at: &Option<(Span, Option<String>)>| {
            if let Some((span, module)) = at
                && let Some(source) = self.source_of(module.as_deref())
            {
                let position = source.position(span.start as usize);
                frames.push(format!(
                    "{name} ({}:{}:{})",
                    source.identifier(),
                    position.line,
                    position.column
                ));
            }
        };
        let main = &self.modules[self.main as usize].name;
        for frame in &error.trace {
            push(&frame.function, &at);
            if frame.function == "main" && frame.module == *main {
                return frames;
            }
            // The frame was called from its caller at `frame.span`.
            at = Some((frame.span, None));
        }
        push("main", &at);
        frames
    }

    /// Whether the program uses a `.^` selector, which can show the bytes
    /// an input was read from (`payload.^raw`); hosts keep them only then.
    pub fn reads_metadata(&self) -> bool {
        self.reads_metadata
    }

    /// The namespaces the main script declares (header and `do` blocks), in
    /// source order. `application/lina` output lists them in a `%lina 0.1`
    /// header.
    pub fn declared_namespaces(&self) -> &[Arc<Namespace>] {
        &self.modules[self.main as usize].declared_namespaces
    }
}

/// Compiles a main module and every module it imports.
pub fn compile(
    module: &tree::Module,
    loader: &dyn ModuleLoader,
    options: &CompileOptions,
) -> Result<Program, Vec<CompileError>> {
    compile_with(module, loader, options, None)
}

/// Compiles as [`compile`] does and measures the time the type checker
/// takes, in every module, into `check_time`. The rest of the call is
/// lowering, imports and their parsing. Only this variant reads the
/// clock, so `compile` also works where there is none.
pub fn compile_timed(
    module: &tree::Module,
    loader: &dyn ModuleLoader,
    options: &CompileOptions,
    check_time: &mut std::time::Duration,
) -> Result<Program, Vec<CompileError>> {
    compile_with(module, loader, options, Some(check_time))
}

fn compile_with(
    module: &tree::Module,
    loader: &dyn ModuleLoader,
    options: &CompileOptions,
    check_time: Option<&mut std::time::Duration>,
) -> Result<Program, Vec<CompileError>> {
    // The parser bounds the depth of trees; the passes here recurse over
    // them, so they get as much stack as `lina_parser::with_stack` gives.
    let watched = Watched::enter(options.watch.clone());
    let compiled =
        lina_parser::with_stack(|| compile_on_stack(module, loader, options, check_time));
    match watched.stopped() {
        Some(stopped) => Err(vec![CompileError::new(
            stopped.kind.code(),
            stopped.message,
            Span::default(),
        )]),
        None => compiled,
    }
}

// ---- the compilation's watch ----------------------------------------------

/// The units of work between two checks of the compilation's watch.
const CHECK_WORK: u32 = 4096;

/// The watch of the compilation on this thread ([`CompileOptions::watch`]).
struct Compiling {
    watch: crate::Watch,
    work: u32,
    stopped: Option<crate::RuntimeError>,
}

thread_local! {
    static COMPILING: std::cell::RefCell<Option<Compiling>> =
        const { std::cell::RefCell::new(None) };
}

/// A compilation's watch, installed on its thread while it compiles, and
/// the one of an enclosing compilation put back when it ends.
struct Watched {
    outer: Option<Compiling>,
    installed: bool,
}

impl Watched {
    fn enter(watch: Option<crate::Watch>) -> Watched {
        let Some(watch) = watch else {
            return Watched {
                outer: None,
                installed: false,
            };
        };
        let compiling = Compiling {
            watch,
            work: 0,
            stopped: None,
        };
        let outer = COMPILING
            .try_with(|cell| cell.replace(Some(compiling)))
            .ok()
            .flatten();
        Watched {
            outer,
            installed: true,
        }
    }

    /// Why the compilation stopped, if its watch stopped it.
    fn stopped(&self) -> Option<crate::RuntimeError> {
        if !self.installed {
            return None;
        }
        COMPILING
            .try_with(|cell| {
                cell.borrow_mut()
                    .as_mut()
                    .and_then(|compiling| compiling.stopped.take())
            })
            .ok()
            .flatten()
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if self.installed {
            let outer = self.outer.take();
            let _ = COMPILING.try_with(|cell| cell.replace(outer));
        }
    }
}

/// Counts one unit of the compiler's or the type checker's work and checks
/// the compilation's watch every 4,096 of them. Whether the compilation
/// must stop: the caller then returns at once with any result, and
/// [`compile`] fails with the watch's error.
pub(crate) fn compile_stops() -> bool {
    compile_stops_after(CHECK_WORK)
}

/// [`compile_stops`] for work whose one unit can be large, such as the
/// type of an expression, which can hold exponentially many parts: it
/// checks the watch every time.
pub(crate) fn compile_stops_now() -> bool {
    compile_stops_after(1)
}

fn compile_stops_after(every: u32) -> bool {
    COMPILING
        .try_with(|cell| {
            let mut cell = cell.borrow_mut();
            let Some(compiling) = cell.as_mut() else {
                return false;
            };
            if compiling.stopped.is_some() {
                return true;
            }
            compiling.work += 1;
            if compiling.work < every {
                return false;
            }
            compiling.work = 0;
            match compiling.watch.check() {
                Ok(()) => false,
                Err(error) => {
                    compiling.stopped = Some(error);
                    true
                }
            }
        })
        .unwrap_or(false)
}

fn compile_on_stack(
    module: &tree::Module,
    loader: &dyn ModuleLoader,
    options: &CompileOptions,
    check_time: Option<&mut std::time::Duration>,
) -> Result<Program, Vec<CompileError>> {
    let mut builder = ProgramBuilder {
        modules: Vec::new(),
        loading: HashMap::new(),
        generics: HashMap::new(),
        loader,
        options,
        reads_metadata: false,
        warnings: Vec::new(),
        check_time,
    };
    let main = builder.compile_module("main", module, true)?;
    let compiled = &builder.modules[main as usize].0;
    let output = compiled.1.clone();
    let inputs = compiled.2.clone();
    let reads_metadata = builder.reads_metadata;
    let warnings = std::mem::take(&mut builder.warnings);
    let modules = builder
        .modules
        .into_iter()
        .map(|((module, _, _), _)| module)
        .collect();
    Ok(Program {
        modules,
        main,
        output,
        inputs,
        reads_metadata,
        warnings,
    })
}

type ModuleEntry = ((CompiledModule, Option<OutputSpec>, Vec<InputSpec>), ());

use crate::check::types::{GenericParam, Generics};

struct ProgramBuilder<'a> {
    generics: Generics,
    modules: Vec<ModuleEntry>,
    /// Module key to index, for caching; `None` while compiling (cycle check).
    loading: HashMap<String, Option<ModuleIdx>>,
    loader: &'a dyn ModuleLoader,
    options: &'a CompileOptions,
    /// Whether any module uses a `.^` selector.
    reads_metadata: bool,
    /// Type checker warnings of every module.
    warnings: Vec<CompileError>,
    /// Where the type checker's time is summed, when it is measured.
    check_time: Option<&'a mut std::time::Duration>,
}

impl ProgramBuilder<'_> {
    fn compile_module(
        &mut self,
        name: &str,
        module: &tree::Module,
        is_main: bool,
    ) -> Result<ModuleIdx, Vec<CompileError>> {
        let index = self.modules.len() as ModuleIdx;
        // Reserve the slot so imports can refer to this module's index.
        self.modules.push((
            (
                CompiledModule {
                    name: name.to_owned(),
                    globals: Vec::new(),
                    functions: Vec::new(),
                    exports: Exports::default(),
                    main: None,
                    declared_namespaces: Vec::new(),
                    source: None,
                    probe_source: None,
                    declared_types: Vec::new(),
                },
                None,
                Vec::new(),
            ),
            (),
        ));
        let mut compiler = ModuleCompiler::new(self, index, is_main);
        compiler.compile(module);
        let ModuleCompiler {
            errors,
            globals,
            functions,
            exports,
            main,
            output,
            inputs,
            declared_namespaces,
            declared_type_arena,
            warnings,
            ..
        } = compiler;
        self.warnings
            .extend(warnings.into_iter().map(|mut warning| {
                warning.module = name.to_owned();
                warning
            }));
        if !errors.is_empty() {
            return Err(errors
                .into_iter()
                .map(|mut error| {
                    // Errors of an imported module keep its name.
                    if error.module.is_empty() {
                        error.module = name.to_owned();
                    }
                    error
                })
                .collect());
        }
        self.modules[index as usize] = (
            (
                CompiledModule {
                    name: name.to_owned(),
                    globals,
                    functions,
                    exports,
                    main,
                    declared_namespaces,
                    source: if is_main {
                        self.options.source.clone()
                    } else {
                        None
                    },
                    probe_source: None,
                    declared_types: declared_type_arena,
                },
                output,
                inputs,
            ),
            (),
        );
        Ok(index)
    }

    /// Loads and compiles a user module; `Ok(None)` when the loader has none.
    fn import(&mut self, path: &tree::ModulePath) -> Result<Option<ModuleIdx>, CompileError> {
        let key = path.display();
        match self.loading.get(&key) {
            Some(Some(index)) => return Ok(Some(*index)),
            Some(None) => {
                return Err(CompileError::new(
                    "LC010",
                    format!("the module `{key}` imports itself"),
                    path.span,
                ));
            }
            None => {}
        }
        let Some(module) = self
            .loader
            .load(path)
            .map_err(|failure| match failure.span {
                // A problem inside the module, such as a syntax error, is
                // reported where it is.
                Some(span) => {
                    let mut error = CompileError::new("LC011", failure.message, span);
                    error.module = key.clone();
                    error.import = Some(path.span);
                    error
                }
                None => CompileError::new("LC011", failure.message, path.span),
            })?
        else {
            return Ok(None);
        };
        self.loading.insert(key.clone(), None);
        let index = self
            .compile_module(&key, &module, false)
            .map_err(|errors| {
                let first = errors.into_iter().next();
                // A cycle is reported as itself.
                if let Some(cycle) = first.as_ref().filter(|error| error.code == "LC010") {
                    return CompileError::new("LC010", cycle.message.clone(), path.span);
                }
                // Any other error is reported in the module, where it is,
                // and remembers the import that leads to it.
                let mut error = first
                    .unwrap_or_else(|| CompileError::new("LC000", "compilation failed", path.span));
                error.import = Some(path.span);
                error
            })?;
        if let Some(text) = self.loader.source(path)
            && let Some(((compiled, _, _), _)) = self.modules.get_mut(index as usize)
        {
            compiled.probe_source = Some(Arc::new(SourceText::new(text, key.as_str())));
        }
        self.loading.insert(key, Some(index));
        Ok(Some(index))
    }
}

/// What a name refers to.
#[derive(Clone, Debug)]
enum Binding {
    Local(u32),
    /// A `fun` of a `do` block group stored in `slot`.
    LocalGroupFn {
        slot: u32,
        index: u32,
    },
}

struct Scope {
    names: HashMap<String, Binding>,
    /// Where the values of the scope's declarations come from, for
    /// `location`; parameters have none.
    locations: HashMap<String, StaticLocation>,
    level: usize,
}

/// Where a value was created, as far as the compiler can tell:
/// `location(x)` reports the expression that produced the value of `x`.
#[derive(Clone, Debug)]
enum StaticLocation {
    Span(Span),
    /// The root of an input, such as `payload`.
    Input(String),
    Unknown,
}

/// Where a function's captures are collected: its own list, or the shared
/// list of its declaration group.
#[derive(Clone, Copy)]
enum CaptureOwner {
    Own,
    Group(usize),
}

struct FnCtx {
    frame_size: u32,
    /// The name of each slot, for probes.
    names: Vec<Str>,
    captures: Vec<(CaptureKey, Node)>,
    owner: CaptureOwner,
    /// The frame slot of the group this function is a member of.
    group_slot: Option<u32>,
}

/// Identifies a captured binding: the function level it was declared at and
/// its binding there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum CaptureKey {
    Local(usize, u32),
    GroupFn(usize, u32, u32),
}

/// Something visible through an import.
#[derive(Clone, Debug)]
enum Imported {
    Builtin(BuiltinId),
    ModuleVar(ModuleIdx, u32),
    ModuleFn(ModuleIdx, u32),
    /// A constant of a builtin module, such as `lina::util::Math::PI`.
    Const(Value),
}

/// The values and module aliases a `do` block's imports bring into scope.
type BlockImports = (HashMap<String, Imported>, HashMap<String, ModuleRef>);

#[derive(Clone, Copy)]
struct InputSlot {
    global: u32,
    spec: usize,
}

/// A module alias: `import lina::core::Strings` makes `Strings::…` available.
#[derive(Clone, Debug)]
struct ModuleRef {
    builtin_module: Option<&'static str>,
    user_module: Option<ModuleIdx>,
}

struct ModuleCompiler<'b, 'a> {
    builder: &'b mut ProgramBuilder<'a>,
    module: ModuleIdx,
    is_main: bool,
    errors: Vec<CompileError>,
    globals: Vec<GlobalDef>,
    functions: Vec<FunctionDef>,
    exports: Exports,
    main: Option<Arc<Template>>,
    output: Option<OutputSpec>,
    inputs: Vec<InputSpec>,
    // Module-level names.
    global_vars: HashMap<String, u32>,
    global_funs: HashMap<String, u32>,
    types: HashMap<String, Arc<Type>>,
    namespaces: HashMap<String, Arc<Namespace>>,
    declared_namespaces: Vec<Arc<Namespace>>,
    imported: HashMap<String, Imported>,
    imported_types: HashMap<String, Arc<Type>>,
    /// The names the imports of the current header or `do` block have
    /// bound, values and types apart: when two imports bring the same
    /// name, the first one wins.
    import_claimed: (HashSet<String>, HashSet<String>),
    /// The module's `annotation` declarations, by name.
    declared_annotations: HashMap<String, DeclaredAnnotation>,
    /// Whether the module imports a module outside the standard library,
    /// which may declare annotations.
    imports_user_module: bool,
    /// The user modules imported with `import *`, to tell a name one of
    /// them declares without `export` from an input.
    star_modules: Vec<u32>,
    module_aliases: HashMap<String, ModuleRef>,
    /// The imports in scope in each `do` block that imports, by the span
    /// of its body, for the checker, which runs after the block is closed.
    block_imports: HashMap<Span, BlockImports>,
    input_globals: HashMap<String, InputSlot>,
    /// Types of the values after the reader has applied the contracts.
    input_types: HashMap<String, Arc<Type>>,
    /// Where the values of module-level `var`s and `fun`s come from.
    global_locations: HashMap<String, StaticLocation>,
    /// How many functions or lambdas enclose the code being compiled.
    repeatable: usize,
    // Function compilation state.
    scopes: Vec<Scope>,
    fns: Vec<FnCtx>,
    group_captures: Vec<Vec<(CaptureKey, Node)>>,
    /// Type parameters of the declaration being compiled (`fun f<T>`).
    type_scope: Vec<GenericParam>,
    /// Every type declared in the module or an enclosing `do` block.
    declared_types: HashMap<String, usize>,
    /// For each declared type on a cycle of aliases with nothing in
    /// between (`type A = B`, `type B = A | Number`), the names on that
    /// cycle. A reference to one of them in such a position stands for
    /// `Any`.
    alias_cycles: HashMap<String, Arc<HashSet<String>>>,
    /// While compiling a `type` declaration: the cycle it is on, if any.
    current_alias_cycle: Option<Arc<HashSet<String>>>,
    /// While compiling a `type` declaration: whether the type expression
    /// is inside an object, array, function or `Type<…>` type, which
    /// makes a self-reference a real recursive type.
    type_guarded: bool,
    /// Every type the module declares, in the header or in `do` blocks:
    /// the owners of what [`Type::Reference`]s point to.
    declared_type_arena: Vec<Arc<Type>>,
    /// References to declared types not compiled yet.
    type_references: HashMap<String, Arc<lina_value::TypeReference>>,
    /// The (required, total) parameter counts of each module-level `fun`.
    fun_param_counts: HashMap<String, Vec<(usize, usize)>>,
    /// The name of the `var` whose lambda is compiled next: a function
    /// declared as a `var` bound to a lambda is named after the `var`, in
    /// stack frames and messages.
    lambda_name: Option<String>,
    /// The compiled types of the module's type expressions, by span, for
    /// the type checker.
    type_cache: HashMap<Span, Arc<Type>>,
    warnings: Vec<CompileError>,
}

impl<'b, 'a> ModuleCompiler<'b, 'a> {
    fn new(
        builder: &'b mut ProgramBuilder<'a>,
        module: ModuleIdx,
        is_main: bool,
    ) -> ModuleCompiler<'b, 'a> {
        ModuleCompiler {
            builder,
            module,
            is_main,
            errors: Vec::new(),
            globals: Vec::new(),
            functions: Vec::new(),
            exports: Exports::default(),
            main: None,
            output: None,
            inputs: Vec::new(),
            global_vars: HashMap::new(),
            global_funs: HashMap::new(),
            types: HashMap::new(),
            namespaces: HashMap::new(),
            declared_namespaces: Vec::new(),
            imported: HashMap::new(),
            imported_types: HashMap::new(),
            import_claimed: Default::default(),
            declared_annotations: HashMap::new(),
            imports_user_module: false,
            star_modules: Vec::new(),
            module_aliases: HashMap::new(),
            block_imports: HashMap::new(),
            input_globals: HashMap::new(),
            input_types: HashMap::new(),
            global_locations: HashMap::new(),
            repeatable: 0,
            scopes: Vec::new(),
            fns: Vec::new(),
            group_captures: Vec::new(),
            type_scope: Vec::new(),
            declared_types: HashMap::new(),
            alias_cycles: HashMap::new(),
            current_alias_cycle: None,
            type_guarded: false,
            declared_type_arena: Vec::new(),
            type_references: HashMap::new(),
            fun_param_counts: HashMap::new(),
            lambda_name: None,
            type_cache: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        self.errors.push(CompileError::new(code, message, span));
    }

    fn compile(&mut self, module: &tree::Module) {
        let (errors, warnings) = crate::levels::check(module);
        self.errors.extend(errors);
        self.warnings.extend(warnings);
        // Pass 1: imports, namespaces and the names of every declaration, so
        // declarations can refer to each other in any order.
        for directive in &module.directives {
            match directive {
                tree::Directive::Import { items, path, span } => {
                    // A user module may declare annotations.
                    if !matches!(path.segments.first().map(String::as_str), Some("lina")) {
                        self.imports_user_module = true;
                    }
                    self.import(items, path, *span)
                }
                tree::Directive::Namespace { prefix, uri, .. } => {
                    if self.exports.namespaces.contains_key(&prefix.name) {
                        self.error(
                            "LC001",
                            format!("the namespace `{}` is declared more than once", prefix.name),
                            prefix.span,
                        );
                    }
                    let namespace = Arc::new(Namespace::new(prefix.name.as_str(), uri.as_str()));
                    self.exports
                        .namespaces
                        .insert(prefix.name.clone(), namespace.clone());
                    self.declared_namespaces.push(namespace.clone());
                    self.namespaces.insert(prefix.name.clone(), namespace);
                }
                tree::Directive::Var(var) => {
                    let slot = self.globals.len() as u32;
                    self.globals.push(GlobalDef {
                        name: var.name.name.as_str().into(),
                        kind: GlobalKind::Input(Str::from("")),
                    });
                    if self
                        .global_vars
                        .insert(var.name.name.clone(), slot)
                        .is_some()
                    {
                        self.error(
                            "LC001",
                            format!("`{}` is declared more than once", var.name.name),
                            var.name.span,
                        );
                    }
                    // Only exported declarations are visible to importers.
                    if var.exported {
                        self.exports.vars.insert(var.name.name.clone(), slot);
                    } else {
                        self.exports.private.insert(var.name.name.clone());
                    }
                }
                tree::Directive::Fun(fun) => {
                    let required = fun
                        .params
                        .iter()
                        .filter(|param| param.default.is_none())
                        .count();
                    self.fun_param_counts
                        .entry(fun.name.name.clone())
                        .or_default()
                        .push((required, fun.params.len()));
                    if !self.global_funs.contains_key(&fun.name.name) {
                        let index = self.functions.len() as u32;
                        self.functions.push(FunctionDef {
                            name: fun.name.name.as_str().into(),
                            overloads: Vec::new(),
                        });
                        self.global_funs.insert(fun.name.name.clone(), index);
                    }
                    // An overloaded function is exported when one of its
                    // declarations is.
                    if fun.exported {
                        let index = self.global_funs[&fun.name.name];
                        self.exports.funs.insert(fun.name.name.clone(), index);
                        self.exports.private.remove(&fun.name.name);
                    } else if !self.exports.funs.contains_key(&fun.name.name) {
                        self.exports.private.insert(fun.name.name.clone());
                    }
                }
                tree::Directive::Input {
                    name,
                    mime,
                    properties,
                    span,
                    ..
                } => {
                    if self.input_globals.contains_key(&name.name) {
                        self.error(
                            "LC001",
                            format!("the input `{}` is declared more than once", name.name),
                            name.span,
                        );
                    }
                    let properties = self.constant_properties(properties);
                    if let Some(mime) = mime {
                        self.check_directive(false, mime, &properties, *span);
                    }
                    self.register_input(InputSpec {
                        uses: 0,
                        name: name.name.clone(),
                        mime: mime.clone(),
                        properties,
                        ty: None,
                        declared: true,
                    });
                }
                tree::Directive::Output {
                    mime,
                    properties,
                    span,
                } => {
                    let properties = self.constant_properties(properties);
                    self.check_directive(true, mime, &properties, *span);
                    self.output = Some(OutputSpec {
                        mime: mime.clone(),
                        properties,
                    });
                }
                tree::Directive::Type(decl) => {
                    self.declared_types
                        .insert(decl.name.name.clone(), decl.type_params.len());
                }
                tree::Directive::Annotation {
                    name,
                    params,
                    annotations,
                    ..
                } => {
                    self.check_annotations(annotations, name, &["Annotation"], None);
                    for param in params {
                        self.check_annotations(
                            &param.annotations,
                            &param.name,
                            &["Parameter"],
                            None,
                        );
                    }
                    let declared = DeclaredAnnotation::new(params, annotations);
                    self.declared_annotations
                        .insert(name.name.clone(), declared);
                }
            }
        }
        // A `fun` may not take the name of a `var`.
        for directive in &module.directives {
            if let tree::Directive::Fun(fun) = directive
                && self.global_vars.contains_key(&fun.name.name)
            {
                self.error(
                    "LC001",
                    format!(
                        "`{}` is declared both as a function and as a variable",
                        fun.name.name
                    ),
                    fun.name.span,
                );
            }
        }
        // Types next, so values and functions can use them, each after the
        // types it is defined with (`type A = B.x` before `type B`).
        let mut declared_types = HashSet::new();
        for decl in dependency_order(&module.directives, &mut self.alias_cycles) {
            {
                if !declared_types.insert(decl.name.name.clone()) {
                    self.error(
                        "LC001",
                        format!("the type `{}` is declared more than once", decl.name.name),
                        decl.name.span,
                    );
                }
                let ty = self.compile_type_decl(decl);
                self.types.insert(decl.name.name.clone(), ty.clone());
                if decl.exported {
                    self.exports.types.insert(decl.name.name.clone(), ty);
                } else {
                    self.exports.private.insert(decl.name.name.clone());
                }
            }
        }
        for directive in &module.directives {
            if let tree::Directive::Input {
                name, ty: Some(ty), ..
            } = directive
            {
                let span = ty.span;
                let ty = self.compile_type(ty);
                if let Some(slot) = self.input_globals.get(&name.name) {
                    let input = &mut self.inputs[slot.spec];
                    let shape = input
                        .mime
                        .as_deref()
                        .zip(self.builder.options.input_shape)
                        .and_then(|(mime, shape_of)| shape_of(mime));
                    input.ty = Some(ty.clone());
                    let checked = match shape {
                        Some((
                            crate::contract::Shape::Markup | crate::contract::Shape::Pairs,
                            _,
                        )) => {
                            crate::contract::repeated_key_type(&ty, &mut self.declared_type_arena)
                        }
                        _ => ty.clone(),
                    };
                    self.input_types.insert(input.name.clone(), checked);
                    if let Some((shape, format)) = shape
                        && let Some(problem) = crate::contract::shape_problem(&ty, shape, format)
                    {
                        let mut warning = CompileError::new(
                            "LC025",
                            format!(
                                "the input `{}` can never have its declared type: {problem}",
                                name.name
                            ),
                            span,
                        );
                        warning.help = Some(format!(
                            "{format} values are text; declare text fields with a scalar type such as `String`, `Number`, `Boolean` or `Date`"
                        ));
                        self.warnings.push(warning);
                    }
                }
            }
        }
        // Pass 2: bodies.
        for directive in &module.directives {
            match directive {
                tree::Directive::Var(var) => {
                    let location = self.static_location(&var.value);
                    self.global_locations
                        .insert(var.name.name.clone(), location);
                    self.check_var_annotations(var);
                    self.type_scope = self.type_parameters(&var.type_params);
                    self.lambda_name = matches!(var.value.kind, tree::ExprKind::Lambda { .. })
                        .then(|| var.name.name.clone());
                    let mut template = self.compile_template(
                        Some(var.name.name.as_str()),
                        &[],
                        var.ty.as_ref(),
                        &var.value,
                        var.span,
                        None,
                    );
                    if let Some(template) = Arc::get_mut(&mut template) {
                        template.is_var = true;
                    }
                    self.type_scope.clear();
                    self.lambda_name = None;
                    let slot = self.global_vars[&var.name.name];
                    self.globals[slot as usize].kind = GlobalKind::Var(template);
                }
                tree::Directive::Fun(fun) => {
                    self.check_fun_annotations(fun);
                    let location = self.static_location(&fun.body);
                    self.global_locations
                        .insert(fun.name.name.clone(), location);
                    self.type_scope = self.type_parameters(&fun.type_params);
                    self.repeatable += 1;
                    let template = self.compile_template(
                        Some(fun.name.name.as_str()),
                        &fun.params,
                        fun.ret.as_ref(),
                        &fun.body,
                        fun.span,
                        None,
                    );
                    self.repeatable -= 1;
                    self.type_scope.clear();
                    let index = self.global_funs[&fun.name.name];
                    self.functions[index as usize].overloads.push(template);
                }
                _ => {}
            }
        }
        if let Some(body) = &module.body {
            self.main = Some(self.compile_template(Some("main"), &[], None, body, body.span, None));
        }
        self.type_check(module);
    }

    /// Runs the type checker (see [`crate::check`]) and sorts what it found
    /// into errors and warnings.
    fn type_check(&mut self, module: &tree::Module) {
        if !self.errors.is_empty() {
            return;
        }
        let started = self
            .builder
            .check_time
            .is_some()
            .then(std::time::Instant::now);
        let diagnostics = crate::check::check_module(module, &*self);
        if let (Some(started), Some(total)) = (started, self.builder.check_time.as_deref_mut()) {
            *total += started.elapsed();
        }
        let strict = self.builder.options.strict;
        for diagnostic in diagnostics {
            let error = CompileError::new(diagnostic.code, diagnostic.message, diagnostic.span);
            // An incomplete `match` is a warning even with `--strict`.
            if (diagnostic.typed || strict) && diagnostic.code != "LC023" {
                self.errors.push(error);
            } else {
                self.warnings.push(error);
            }
        }
    }

    /// Checks the annotations of a `fun`.
    fn check_fun_annotations(&mut self, fun: &tree::FunDecl) {
        self.check_annotations(&fun.annotations, &fun.name, &["Function"], Some(&fun.body));
    }

    /// Checks the annotations of a `var`; a `var` bound to a lambda may be
    /// tail recursive.
    fn check_var_annotations(&mut self, var: &tree::VarDecl) {
        let body = match &var.value.kind {
            tree::ExprKind::Lambda { body, .. } => Some(&**body),
            _ => None,
        };
        // A function is a `var` bound to a lambda, so an annotation for
        // functions or for variables fits it.
        let targets: &[&str] = if var.ty.is_none() && body.is_some() {
            &["Variable", "Function"]
        } else {
            &["Variable"]
        };
        self.check_annotations(&var.annotations, &var.name, targets, body);
    }

    /// The checks of annotations: the name must be an annotation of
    /// `lina::Core` or one the module declares, it takes its number of
    /// arguments and annotates only its targets, and `@TailRec` asks for a
    /// function whose calls of itself are all tail calls.
    fn check_annotations(
        &mut self,
        annotations: &[tree::Annotation],
        name: &tree::Ident,
        target: &[&str],
        body: Option<&tree::Expr>,
    ) {
        for annotation in annotations {
            let written = annotation.name.name.as_str();
            let Some(declared) = core_annotation(written)
                .or_else(|| self.declared_annotations.get(written).cloned())
            else {
                if !self.imports_user_module {
                    self.error(
                        "LC003",
                        format!("`@{written}` is not a known annotation"),
                        annotation.name.span,
                    );
                }
                continue;
            };
            if !self.check_declared_annotation(annotation, &declared, target) {
                continue;
            }
            if written == "TailRec" {
                let calls_itself =
                    body.is_some_and(|body| calls_outside_tail(body, &name.name, false));
                let outside_tail =
                    body.is_some_and(|body| calls_outside_tail(body, &name.name, true));
                if !calls_itself || outside_tail {
                    let problem = if calls_itself {
                        "calls itself outside a tail position"
                    } else {
                        "never calls itself"
                    };
                    self.error(
                        "LC016",
                        format!("`{}` is marked `@TailRec` but {problem}", name.name),
                        name.span,
                    );
                }
            }
        }
    }

    /// The checks of a use of a declared annotation: the number of
    /// arguments, counting the parameters with defaults as given, the
    /// argument names, and the targets `@AnnotationTarget` allows.
    fn check_declared_annotation(
        &mut self,
        annotation: &tree::Annotation,
        declared: &DeclaredAnnotation,
        target: &[&str],
    ) -> bool {
        for (name, _) in &annotation.args {
            let Some(name) = name else { continue };
            if !declared.params.iter().any(|(param, _)| *param == name.name) {
                let options: Vec<String> = declared
                    .params
                    .iter()
                    .map(|(param, _)| format!("`{param}`"))
                    .collect();
                self.error(
                    "LC002",
                    format!(
                        "`@{}` has no argument `{}`; its arguments are {}",
                        annotation.name.name,
                        name.name,
                        crate::message::listed(&options)
                    ),
                    name.span,
                );
                return false;
            }
        }
        // Positional arguments fill the parameters in order; named ones
        // fill their parameter. Every parameter without a default needs one.
        let positional = annotation
            .args
            .iter()
            .filter(|(name, _)| name.is_none())
            .count();
        let named: Vec<&str> = annotation
            .args
            .iter()
            .filter_map(|(name, _)| name.as_ref().map(|name| name.name.as_str()))
            .collect();
        let total = declared.params.len();
        let required = declared
            .params
            .iter()
            .filter(|(_, has_default)| !*has_default)
            .count();
        let covered = declared
            .params
            .iter()
            .enumerate()
            .all(|(index, (name, has_default))| {
                *has_default || index < positional || named.contains(&name.as_str())
            });
        let given = annotation.args.len();
        if given > total || !covered {
            let takes = if required == total {
                crate::message::plural(total, "argument")
            } else {
                format!("{required} to {total} arguments")
            };
            self.error(
                "LC002",
                format!(
                    "`@{}` takes {takes}, but was given {given}",
                    annotation.name.name
                ),
                annotation.span,
            );
            return false;
        }
        if let Some(targets) = &declared.targets
            && !targets
                .iter()
                .any(|allowed| target.contains(&allowed.as_str()))
        {
            let names = targets
                .iter()
                .map(|target| format!("`{target}`"))
                .collect::<Vec<_>>()
                .join(", ");
            self.error(
                "LC002",
                format!("`@{}` can only be used on {names}", annotation.name.name),
                annotation.span,
            );
            return false;
        }
        true
    }

    fn count_input_use(&mut self, slot: InputSlot) {
        let weight = if self.repeatable > 0 { 2 } else { 1 };
        let input = &mut self.inputs[slot.spec];
        input.uses = input.uses.saturating_add(weight);
    }

    fn register_input(&mut self, spec: InputSpec) -> InputSlot {
        if let Some(slot) = self.input_globals.get(&spec.name) {
            return *slot;
        }
        let slot = InputSlot {
            global: self.globals.len() as u32,
            spec: self.inputs.len(),
        };
        let name: Str = spec.name.as_str().into();
        self.globals.push(GlobalDef {
            name: name.clone(),
            kind: GlobalKind::Input(name),
        });
        self.input_globals.insert(spec.name.clone(), slot);
        self.inputs.push(spec);
        slot
    }

    /// The host's check of an `input` or `output` directive's format and
    /// properties (`LC002`).
    fn check_directive(
        &mut self,
        output: bool,
        mime: &str,
        properties: &[(String, Value)],
        span: Span,
    ) {
        if output && mime.trim().is_empty() {
            let mut error = CompileError::new("LC002", "`output` needs a format", span);
            error.help =
                Some("name one, such as `output application/json` or `output csv`".to_owned());
            self.errors.push(error);
            return;
        }
        if let Some(check) = self.builder.options.directive_check
            && let Some(problem) = check(output, mime, properties)
        {
            self.error("LC002", problem, span);
        }
    }

    fn constant_properties(&mut self, properties: &[tree::Property]) -> Vec<(String, Value)> {
        properties
            .iter()
            .filter_map(|property| match constant_value(&property.value) {
                Some(value) => Some((property.name.name.clone(), value)),
                None => {
                    self.error(
                        "LC002",
                        format!(
                            "the value of property `{}` must be a literal",
                            property.name.name
                        ),
                        property.value.span,
                    );
                    None
                }
            })
            .collect()
    }

    fn import(&mut self, items: &tree::ImportItems, written: &tree::ModulePath, span: Span) {
        let resolved = if written.is_file {
            let importer = (!self.is_main)
                .then(|| self.builder.modules[self.module as usize].0.0.name.as_str());
            self.builder.loader.relative_import(importer, written)
        } else {
            None
        };
        let path = resolved.as_ref().unwrap_or(written);
        let module_name = path.display();
        let registry = registry();
        let builtin_module = registry
            .modules()
            .into_iter()
            .find(|module| *module == module_name);
        // Builtin modules may also have parts written in Lina.
        let user_module = match self.builder.import(path) {
            Ok(module) => module,
            Err(error) => {
                self.errors.push(error);
                return;
            }
        };
        if builtin_module.is_none() && user_module.is_none() {
            let at = if path.span == Span::default() {
                span
            } else {
                path.span
            };
            self.errors.push(CompileError::new(
                "LC013",
                format!("there is no module `{module_name}`"),
                at,
            ));
            return;
        }
        let reference = ModuleRef {
            builtin_module,
            user_module,
        };
        match items {
            tree::ImportItems::Module { alias } => {
                let name = alias
                    .as_ref()
                    .map(|alias| alias.name.clone())
                    .or_else(|| path.segments.last().cloned())
                    .unwrap_or_default();
                self.module_aliases.insert(name, reference);
            }
            tree::ImportItems::All => {
                // Bound by an earlier import of this module, as a builtin
                // module may also have parts written in Lina.
                let mut own = (HashSet::new(), HashSet::new());
                if let Some(module) = builtin_module {
                    for name in registry.module_names(module) {
                        if let Some(id) = registry.lookup(module, name) {
                            self.bind_import(&mut own.0, name.to_owned(), Imported::Builtin(id));
                        }
                    }
                    for (name, ty) in builtin_module_types(module) {
                        self.bind_import_type(&mut own.1, name.to_owned(), Arc::new(ty));
                    }
                    for (name, value) in builtin_module_constants(module) {
                        self.bind_import(&mut own.0, name.to_owned(), Imported::Const(value));
                    }
                }
                if let Some(index) = user_module {
                    self.star_modules.push(index);
                    let exports = &self.builder.modules[index as usize].0.0.exports;
                    let vars: Vec<_> = exports.vars.iter().map(|(n, s)| (n.clone(), *s)).collect();
                    let funs: Vec<_> = exports.funs.iter().map(|(n, s)| (n.clone(), *s)).collect();
                    let types: Vec<_> = exports
                        .types
                        .iter()
                        .map(|(n, t)| (n.clone(), t.clone()))
                        .collect();
                    let namespaces: Vec<_> = exports
                        .namespaces
                        .iter()
                        .map(|(n, ns)| (n.clone(), ns.clone()))
                        .collect();
                    for (name, slot) in vars {
                        self.bind_import(&mut own.0, name, Imported::ModuleVar(index, slot));
                    }
                    for (name, fun) in funs {
                        self.bind_import(&mut own.0, name, Imported::ModuleFn(index, fun));
                    }
                    for (name, ty) in types {
                        self.bind_import_type(&mut own.1, name, ty);
                    }
                    for (name, namespace) in namespaces {
                        self.namespaces.entry(name).or_insert(namespace);
                    }
                }
                let alias = path.segments.last().cloned().unwrap_or_default();
                self.module_aliases.insert(alias, reference);
            }
            tree::ImportItems::Names(names) => {
                for (name, alias) in names {
                    let local = alias.as_ref().unwrap_or(name).name.clone();
                    match self.lookup_in_module(&reference, &name.name) {
                        Some(LookedUp::Value(imported)) => {
                            self.bind_import(&mut HashSet::new(), local, imported);
                        }
                        Some(LookedUp::Type(ty)) => {
                            self.bind_import_type(&mut HashSet::new(), local, ty);
                        }
                        None => {
                            let message = if self.is_private(&reference, &name.name) {
                                format!("module `{module_name}` does not export `{}`", name.name)
                            } else {
                                format!("module `{module_name}` has no `{}`", name.name)
                            };
                            self.error("LC014", message, name.span);
                        }
                    }
                }
            }
        }
    }

    /// Binds an imported value unless an earlier import has bound the
    /// name; `own` holds the names this import has bound so far, which it
    /// may bind again.
    fn bind_import(&mut self, own: &mut HashSet<String>, name: String, imported: Imported) {
        if own.contains(&name) || self.import_claimed.0.insert(name.clone()) {
            own.insert(name.clone());
            self.imported.insert(name, imported);
        }
    }

    fn bind_import_type(&mut self, own: &mut HashSet<String>, name: String, ty: Arc<Type>) {
        if own.contains(&name) || self.import_claimed.1.insert(name.clone()) {
            own.insert(name.clone());
            self.imported_types.insert(name, ty);
        }
    }

    fn lookup_in_module(&self, reference: &ModuleRef, name: &str) -> Option<LookedUp> {
        if let Some(index) = reference.user_module {
            let exports = &self.builder.modules[index as usize].0.0.exports;
            if let Some(fun) = exports.funs.get(name) {
                return Some(LookedUp::Value(Imported::ModuleFn(index, *fun)));
            }
            if let Some(slot) = exports.vars.get(name) {
                return Some(LookedUp::Value(Imported::ModuleVar(index, *slot)));
            }
            if let Some(ty) = exports.types.get(name) {
                return Some(LookedUp::Type(ty.clone()));
            }
        }
        if let Some(module) = reference.builtin_module
            && let Some(id) = registry().lookup(module, name)
        {
            return Some(LookedUp::Value(Imported::Builtin(id)));
        }
        if let Some(module) = reference.builtin_module
            && let Some((_, value)) = builtin_module_constants(module)
                .into_iter()
                .find(|(candidate, _)| *candidate == name)
        {
            return Some(LookedUp::Value(Imported::Const(value)));
        }
        if let Some(module) = reference.builtin_module
            && let Some((_, ty)) = builtin_module_types(module)
                .into_iter()
                .find(|(candidate, _)| *candidate == name)
        {
            return Some(LookedUp::Type(Arc::new(ty)));
        }
        None
    }

    // ---- functions and scopes ----

    fn level(&self) -> usize {
        self.fns.len() - 1
    }

    fn push_scope(&mut self) {
        let level = self.level();
        self.scopes.push(Scope {
            names: HashMap::new(),
            locations: HashMap::new(),
            level,
        });
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn alloc_slot(&mut self) -> u32 {
        let level = self.level();
        let slot = self.fns[level].frame_size;
        self.fns[level].frame_size += 1;
        self.fns[level].names.push(Str::default());
        slot
    }

    fn bind_local(&mut self, name: &str) -> u32 {
        let slot = self.alloc_slot();
        let level = self.level();
        if let Some(entry) = self.fns[level].names.get_mut(slot as usize) {
            *entry = name.into();
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.names.insert(name.to_owned(), Binding::Local(slot));
        }
        slot
    }

    fn compile_template(
        &mut self,
        name: Option<&str>,
        params: &[tree::Param],
        ret: Option<&tree::TypeExpr>,
        body: &tree::Expr,
        span: Span,
        group: Option<(usize, u32)>,
    ) -> Arc<Template> {
        let owner = match group {
            Some((group, _)) => CaptureOwner::Group(group),
            None => CaptureOwner::Own,
        };
        let (template, _) = self.compile_function(
            name,
            params,
            ret,
            body,
            span,
            owner,
            group.map(|(_, slot)| slot),
        );
        template
    }

    /// Compiles a function body; returns its template and the nodes that
    /// produce its own captures in the enclosing function. Parameters take
    /// the first frame slots. A default sees the parameters before it, and a
    /// parameter name may appear once.
    #[allow(clippy::too_many_arguments)]
    fn compile_function(
        &mut self,
        name: Option<&str>,
        params: &[tree::Param],
        ret: Option<&tree::TypeExpr>,
        body: &tree::Expr,
        span: Span,
        owner: CaptureOwner,
        group_slot: Option<u32>,
    ) -> (Arc<Template>, Vec<Node>) {
        self.fns.push(FnCtx {
            frame_size: 0,
            names: Vec::new(),
            captures: Vec::new(),
            owner,
            group_slot,
        });
        self.push_scope();
        let mut seen = std::collections::HashSet::new();
        for param in params {
            self.check_annotations(&param.annotations, &param.name, &["Parameter"], None);
            if !seen.insert(param.name.name.as_str()) {
                self.error(
                    "LC001",
                    format!(
                        "the parameter `{}` is declared more than once",
                        param.name.name
                    ),
                    param.name.span,
                );
            }
            let slot = self.alloc_slot();
            let level = self.level();
            if let Some(entry) = self.fns[level].names.get_mut(slot as usize) {
                *entry = param.name.name.as_str().into();
            }
        }
        // A default sees the parameters before it: `(a, b = a + 1) -> …`.
        // The call binds the parameters in order, so theirs are set.
        let mut param_defs = Vec::with_capacity(params.len());
        for (slot, param) in params.iter().enumerate() {
            param_defs.push(ParamDef {
                name: param.name.name.as_str().into(),
                ty: param.ty.as_ref().map(|ty| self.compile_type(ty)),
                default: param.default.as_ref().map(|default| self.expr(default)),
            });
            if let Some(scope) = self.scopes.last_mut() {
                scope
                    .names
                    .insert(param.name.name.clone(), Binding::Local(slot as u32));
            }
        }
        let ret = ret.map(|ty| self.compile_type(ty));
        let body = self.expr(body);
        self.pop_scope();
        let ctx = self.fns.pop().unwrap_or(FnCtx {
            frame_size: 0,
            names: Vec::new(),
            captures: Vec::new(),
            owner: CaptureOwner::Own,
            group_slot: None,
        });
        let template = Arc::new(Template {
            name: name.map(Str::from),
            module: self.module,
            params: param_defs,
            ret,
            checks_ret: true,
            is_var: false,
            frame_size: ctx.frame_size,
            body,
            span,
            locals: ctx.names,
        });
        let captures = ctx.captures.into_iter().map(|(_, node)| node).collect();
        (template, captures)
    }

    /// Compiles a lambda into a node that creates the closure.
    fn compile_lambda(
        &mut self,
        params: &[tree::Param],
        ret: Option<&tree::TypeExpr>,
        body: &tree::Expr,
        span: Span,
    ) -> Node {
        self.repeatable += 1;
        let name = self.lambda_name.take();
        let (template, captures) = self.compile_function(
            name.as_deref(),
            params,
            ret,
            body,
            span,
            CaptureOwner::Own,
            None,
        );
        self.repeatable -= 1;
        Node::Lambda { template, captures }
    }

    /// Resolves a scoped name to a node valid at the current function level.
    fn resolve_scoped(&mut self, name: &str) -> Option<Node> {
        let (binding, level) = self.scopes.iter().rev().find_map(|scope| {
            scope
                .names
                .get(name)
                .map(|binding| (binding.clone(), scope.level))
        })?;
        let current = self.level();
        // The node for the binding at its own level, and its capture key.
        let (mut node, key) = match &binding {
            Binding::Local(slot) => (Node::Local(*slot), CaptureKey::Local(level, *slot)),
            Binding::LocalGroupFn { slot, index } => (
                Node::LocalGroupFn {
                    slot: *slot,
                    index: *index,
                },
                CaptureKey::GroupFn(level, *slot, *index),
            ),
        };
        let mut from = level;
        // A member of the group reaches its siblings directly.
        if let Binding::LocalGroupFn { slot, index } = &binding
            && current > level
            && self.fns[level + 1].group_slot == Some(*slot)
        {
            node = Node::GroupFn(*index);
            from = level + 1;
        }
        for target in from + 1..=current {
            let capture = self.capture(target, key.clone(), node);
            node = Node::Capture(capture);
        }
        Some(node)
    }

    /// Adds (or finds) a capture in function `level`, sourced by `source`
    /// evaluated in the enclosing function.
    fn capture(&mut self, level: usize, key: CaptureKey, source: Node) -> u32 {
        let list = match self.fns[level].owner {
            CaptureOwner::Own => &mut self.fns[level].captures,
            CaptureOwner::Group(group) => &mut self.group_captures[group],
        };
        if let Some(position) = list.iter().position(|(existing, _)| *existing == key) {
            return position as u32;
        }
        list.push((key, source));
        (list.len() - 1) as u32
    }

    fn resolve_name(&mut self, ident: &tree::Ident) -> Node {
        let name = ident.name.as_str();
        if let Some(node) = self.resolve_scoped(name) {
            return node;
        }
        if let Some(slot) = self.global_vars.get(name) {
            return Node::Global {
                module: self.module,
                slot: *slot,
                span: ident.span,
            };
        }
        if let Some(index) = self.global_funs.get(name) {
            return Node::ModuleFn {
                module: self.module,
                index: *index,
            };
        }
        if let Some(slot) = self.input_globals.get(name).copied() {
            self.count_input_use(slot);
            return Node::Global {
                module: self.module,
                slot: slot.global,
                span: ident.span,
            };
        }
        if let Some(imported) = self.imported.get(name).cloned() {
            return imported_node(imported, ident.span);
        }
        if let Some(id) = registry().lookup(CORE, name) {
            return Node::Builtin(id);
        }
        if let Some(id) = crate::stdlib::prelude::prelude_lookup(name) {
            return Node::Builtin(id);
        }
        if let Some(ty) = self.named_type(name) {
            return Node::Const(Value::Type(ty));
        }
        // A declared `ns` prefix is a Namespace value.
        if let Some(namespace) = self.namespaces.get(name) {
            return Node::Const(Value::Namespace(namespace.clone()));
        }
        // Only the main script reads inputs: a free name in an imported
        // module is an error.
        // A name a star-imported module keeps private is no input.
        if let Some(index) = self.star_modules.iter().copied().find(|index| {
            self.builder.modules[*index as usize]
                .0
                .0
                .exports
                .private
                .contains(name)
        }) {
            let module = self.builder.modules[index as usize].0.0.name.clone();
            let message = format!("module `{module}` does not export `{name}`");
            self.error("LC014", message.clone(), ident.span);
            return Node::Fail {
                message,
                span: ident.span,
            };
        }
        // `$` outside an implicit lambda is never an input.
        let allowed = self.is_main
            && !name.starts_with('$')
            && match &self.builder.options.inputs {
                None => true,
                Some(inputs) => inputs.iter().any(|input| input == name),
            };
        if allowed {
            let slot = self.register_input(InputSpec {
                uses: 0,
                name: name.to_owned(),
                mime: None,
                properties: Vec::new(),
                ty: None,
                declared: false,
            });
            self.count_input_use(slot);
            return Node::Global {
                module: self.module,
                slot: slot.global,
                span: ident.span,
            };
        }
        let mut error = CompileError::new("LC003", format!("`{name}` is not defined"), ident.span);
        if name.starts_with('$') {
            error.help = Some(DOLLAR_HELP.to_owned());
        }
        self.errors.push(error);
        Node::Fail {
            message: format!("`{name}` is not defined"),
            span: ident.span,
        }
    }

    fn resolve_qualified(&mut self, path: &[tree::Ident], span: Span) -> Node {
        let Some((last, prefix)) = path.split_last() else {
            return Node::Fail {
                message: "empty name".to_owned(),
                span,
            };
        };
        let prefix_name = prefix
            .iter()
            .map(|ident| ident.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        let reference = match self.module_aliases.get(&prefix_name) {
            Some(reference) => Some(reference.clone()),
            None => {
                let module_path = tree::ModulePath {
                    segments: prefix.iter().map(|ident| ident.name.clone()).collect(),
                    is_file: false,
                    span,
                };
                let builtin_module = registry()
                    .modules()
                    .into_iter()
                    .find(|module| *module == module_path.display());
                let user_module = match self.builder.import(&module_path) {
                    Ok(module) => module,
                    Err(error) => {
                        self.errors.push(error);
                        None
                    }
                };
                (builtin_module.is_some() || user_module.is_some()).then_some(ModuleRef {
                    builtin_module,
                    user_module,
                })
            }
        };
        let found = reference
            .as_ref()
            .and_then(|reference| self.lookup_in_module(reference, &last.name));
        match found {
            Some(LookedUp::Value(imported)) => imported_node(imported, span),
            Some(LookedUp::Type(ty)) => Node::Const(Value::Type(ty)),
            None => {
                // A module that resolves but lacks the name is `LC014`,
                // however the module was named; a path that names no
                // module is an undefined name.
                let (code, message) = match &reference {
                    Some(reference) if self.is_private(reference, &last.name) => (
                        "LC014",
                        format!("module `{prefix_name}` does not export `{}`", last.name),
                    ),
                    Some(_) => (
                        "LC014",
                        format!("module `{prefix_name}` has no `{}`", last.name),
                    ),
                    None => (
                        "LC003",
                        format!("`{prefix_name}::{}` is not defined", last.name),
                    ),
                };
                self.error(code, message.clone(), span);
                Node::Fail { message, span }
            }
        }
    }

    /// Whether the user module of `reference` declares `name` without
    /// exporting it.
    fn is_private(&self, reference: &ModuleRef, name: &str) -> bool {
        reference.user_module.is_some_and(|index| {
            self.builder.modules[index as usize]
                .0
                .0
                .exports
                .private
                .contains(name)
        })
    }

    fn named_type(&self, name: &str) -> Option<Arc<Type>> {
        if let Some(ty) = self
            .types
            .get(name)
            .or_else(|| self.imported_types.get(name))
        {
            return Some(ty.clone());
        }
        builtin_type(name).map(Arc::new)
    }

    // ---- expressions ----

    fn exprs(&mut self, exprs: &[tree::Expr]) -> Vec<Node> {
        exprs.iter().map(|expr| self.expr(expr)).collect()
    }

    fn boxed(&mut self, expr: &tree::Expr) -> Box<Node> {
        Box::new(self.expr(expr))
    }

    pub(crate) fn expr(&mut self, expr: &tree::Expr) -> Node {
        if compile_stops() {
            return Node::Const(Value::Null);
        }
        let span = expr.span;
        match &expr.kind {
            tree::ExprKind::Null => Node::Const(Value::Null),
            // A block around the selection ends the chain of selections a
            // null result passes through (see `Interp::select`).
            tree::ExprKind::Group(inner) => match self.expr(inner) {
                node @ Node::Select { .. } => Node::Block {
                    steps: Vec::new(),
                    body: Box::new(node),
                },
                node => node,
            },
            tree::ExprKind::Bool(value) => Node::Const(Value::Bool(*value)),
            tree::ExprKind::Number(text) => match Number::parse(text) {
                Some(number) => Node::Const(Value::Number(number)),
                None => {
                    self.error("LC004", format!("invalid number `{text}`"), span);
                    Node::Fail {
                        message: format!("invalid number `{text}`"),
                        span,
                    }
                }
            },
            tree::ExprKind::String(parts) => self.string_parts(parts),
            tree::ExprKind::Temporal(text) => match crate::coerce::parse_temporal_literal(text) {
                Some(value) => Node::Const(value),
                None => {
                    let message = format!("invalid date or time literal `|{text}|`");
                    self.error("LC005", message.clone(), span);
                    Node::Fail { message, span }
                }
            },
            tree::ExprKind::Regex(source) => {
                match lina_value::RegexValue::new(&crate::coerce::translate_regex(source)) {
                    Ok(regex) => Node::Const(Value::Regex(Arc::new(lina_value::RegexValue {
                        source: source.as_str().into(),
                        regex: regex.regex,
                    }))),
                    Err(error) => {
                        let message = format!("invalid regular expression /{source}/: {error}");
                        self.error("LC006", message.clone(), span);
                        Node::Fail { message, span }
                    }
                }
            }
            tree::ExprKind::Name(ident) => self.resolve_name(ident),
            tree::ExprKind::Qualified { path } => self.resolve_qualified(path, span),
            tree::ExprKind::Array(items) => Node::Array(
                items
                    .iter()
                    .map(|item| match item {
                        tree::ArrayItem::Value(value) => ArrayNode::Value(self.expr(value)),
                        tree::ArrayItem::Conditional { value, condition } => {
                            ArrayNode::Conditional {
                                value: self.expr(value),
                                condition: self.expr(condition),
                            }
                        }
                    })
                    .collect(),
            ),
            tree::ExprKind::Object(members) => Node::Object(self.members(members)),
            tree::ExprKind::Unary { op, operand } => match op {
                tree::UnaryOp::Neg => Node::Neg(self.boxed(operand), span),
                tree::UnaryOp::Not => Node::Not(self.boxed(operand), span),
            },
            tree::ExprKind::Binary { op, left, right } => {
                let left = self.boxed(left);
                let right = self.boxed(right);
                match op {
                    tree::BinaryOp::And => Node::And(left, right, span),
                    tree::BinaryOp::Or => Node::Or(left, right, span),
                    tree::BinaryOp::Default => Node::Default(left, right),
                    op => self.fold(*op, left, right, span),
                }
            }
            tree::ExprKind::Call { callee, args, .. } => self.call(callee, args, span),
            tree::ExprKind::Lambda {
                type_params,
                params,
                ret,
                body,
            } => {
                let scope = self.type_scope.len();
                let declared = self.type_parameters(type_params);
                self.type_scope.extend(declared);
                let node = self.compile_lambda(params, ret.as_deref(), body, span);
                self.type_scope.truncate(scope);
                node
            }
            tree::ExprKind::If {
                condition,
                then,
                otherwise,
            } => Node::If {
                condition: self.boxed(condition),
                then: self.boxed(then),
                otherwise: self.boxed(otherwise),
                span,
            },
            tree::ExprKind::Match { value, cases } => {
                let value = self.boxed(value);
                let cases = cases
                    .iter()
                    .map(|case| {
                        self.push_scope();
                        let pattern = self.case_pattern(&case.pattern);
                        let body = self.expr(&case.body);
                        self.pop_scope();
                        CaseNode { pattern, body }
                    })
                    .collect();
                Node::Match { value, cases, span }
            }
            tree::ExprKind::Do { directives, body } => self.block(directives, body),
            tree::ExprKind::Select {
                target,
                selector,
                modifier,
            } => {
                self.check_literal_selection(target, selector, span);
                let target = self.boxed(target);
                let selector = self.selector(selector);
                Node::Select {
                    target,
                    selector,
                    modifier: *modifier,
                    span,
                }
            }
            tree::ExprKind::Update { target, cases } => {
                let target = self.boxed(target);
                let cases = cases.iter().map(|case| self.update_case(case)).collect();
                Node::Update {
                    target,
                    cases,
                    span,
                }
            }
            tree::ExprKind::As { value, ty, options } => Node::As {
                value: self.boxed(value),
                ty: self.compile_type(ty),
                options: options
                    .as_ref()
                    .map(|options| AsOptions::new(self.expr(options))),
                span,
            },
            tree::ExprKind::Is { value, ty } => Node::Is {
                value: self.boxed(value),
                ty: self.compile_type(ty),
            },
            tree::ExprKind::Metadata { value, metadata } => Node::Metadata {
                value: self.boxed(value),
                metadata: self.boxed(metadata),
                span,
            },
            tree::ExprKind::Type(ty) => Node::Const(Value::Type(self.compile_type(ty))),
            tree::ExprKind::With { target, updates } => Node::With {
                target: self.boxed(target),
                updates: updates
                    .iter()
                    .map(|(path, value)| {
                        (
                            path.iter()
                                .map(|segment| Str::from(segment.as_str()))
                                .collect(),
                            self.expr(value),
                        )
                    })
                    .collect(),
                span,
            },
            tree::ExprKind::Error => Node::Fail {
                message: "this expression could not be parsed".to_owned(),
                span,
            },
        }
    }

    /// The type checker rejects selections whose operands are the
    /// literal `null` (or, for `..`, any literal scalar), although a value that turns out null at run time is
    /// selected null-safely: `null..x` fails, `payload.missing..x` is null.
    fn check_literal_selection(
        &mut self,
        target: &tree::Expr,
        selector: &tree::Selector,
        span: Span,
    ) {
        let is_null = |expr: &tree::Expr| matches!(expr.kind, tree::ExprKind::Null);
        let message = match selector {
            tree::Selector::Descendants(_)
            | tree::Selector::DescendantsMulti(_)
            | tree::Selector::AllDescendants
                if is_null(target) =>
            {
                "cannot select descendants (`..`) of `null`".to_owned()
            }
            // A literal scalar has no descendants either.
            tree::Selector::Descendants(_)
            | tree::Selector::DescendantsMulti(_)
            | tree::Selector::AllDescendants
                if literal_scalar(target).is_some() =>
            {
                format!(
                    "cannot select descendants (`..`) of `{}`: it is not an Object or an Array",
                    literal_scalar(target).unwrap_or_default()
                )
            }
            tree::Selector::Filter(_) if is_null(target) => {
                "cannot filter (`[?( )]`) `null`".to_owned()
            }
            tree::Selector::Index(index) if is_null(index) => {
                "cannot select with the index `null`".to_owned()
            }
            _ => return,
        };
        self.error("LC015", message, span);
    }

    fn string_parts(&mut self, parts: &[tree::StringPart]) -> Node {
        match parts {
            [] => Node::Const(Value::string("")),
            [tree::StringPart::Text(text)] => Node::Const(Value::string(text.as_str())),
            parts => {
                let spans = parts
                    .iter()
                    .map(|part| match part {
                        tree::StringPart::Text(_) => Span::default(),
                        tree::StringPart::Interpolation(expr) => expr.span,
                    })
                    .collect();
                Node::Interpolate(
                    parts
                        .iter()
                        .map(|part| match part {
                            tree::StringPart::Text(text) => {
                                Node::Const(Value::string(text.as_str()))
                            }
                            tree::StringPart::Interpolation(expr) => self.expr(expr),
                        })
                        .collect(),
                    spans,
                )
            }
        }
    }

    /// An operator on two constants is evaluated now when it succeeds; an
    /// operator that fails is left for the run, where `default` and `try`
    /// catch it.
    ///
    /// Folding is bounded: operands whose text or bytes together exceed
    /// [`FOLD_MAX_BYTES`] are left for the run, where the run's limits
    /// apply. Numbers are bounded by their own digit limit.
    fn fold(&self, op: tree::BinaryOp, left: Box<Node>, right: Box<Node>, span: Span) -> Node {
        if let (Node::Const(a), Node::Const(b)) = (&*left, &*right)
            && fold_size(a).saturating_add(fold_size(b)) <= FOLD_MAX_BYTES
            && let Ok(value) = crate::ops::evaluate(op, a, b)
        {
            return Node::Const(value);
        }
        Node::Binary {
            op,
            left,
            right,
            span,
        }
    }

    fn call(&mut self, callee: &tree::Expr, args: &[tree::Expr], span: Span) -> Node {
        let callee = self.expr(callee);
        if let (Node::Builtin(id), [arg]) = (&callee, args) {
            let builtin = registry().get(*id);
            if builtin.module == crate::stdlib::runtime::MODULE
                && matches!(builtin.name, "location" | "locationString")
            {
                let location = self.static_location(arg);
                return Node::Const(self.location_value(location, builtin.name == "location"));
            }
        }
        // The text of input numbers (`1.50`) is kept in values that go
        // through `orderBy`, `groupBy` or `distinctBy`, which read their
        // collection whole, as if the script read the input twice.
        let materializes = matches!(&callee, Node::Builtin(id) if {
            let builtin = registry().get(*id);
            builtin.module == CORE && matches!(builtin.name, "orderBy" | "groupBy" | "distinctBy")
        });
        let args = match args.split_first() {
            Some((first, rest)) if materializes => {
                self.repeatable += 1;
                let first = self.expr(first);
                self.repeatable -= 1;
                let mut compiled = vec![first];
                compiled.extend(self.exprs(rest));
                compiled
            }
            _ => self.exprs(args),
        };
        match callee {
            Node::Builtin(id) => Node::CallBuiltin { id, args, span },
            Node::ModuleFn { module, index } => Node::CallModuleFn {
                module,
                index,
                args,
                span,
            },
            Node::GroupFn(index) => Node::CallGroupFn { index, args, span },
            Node::LocalGroupFn { slot, index } => Node::CallLocalGroupFn {
                slot,
                index,
                args,
                span,
            },
            callee => Node::Call {
                callee: Box::new(callee),
                args,
                span,
            },
        }
    }

    /// Where the value of `expr` is created (see [`StaticLocation`]).
    fn static_location(&self, expr: &tree::Expr) -> StaticLocation {
        match &expr.kind {
            tree::ExprKind::Null
            | tree::ExprKind::Bool(_)
            | tree::ExprKind::Number(_)
            | tree::ExprKind::String(_)
            | tree::ExprKind::Temporal(_)
            | tree::ExprKind::Regex(_)
            | tree::ExprKind::Array(_)
            | tree::ExprKind::Object(_)
            | tree::ExprKind::Lambda { .. }
            | tree::ExprKind::Unary { .. }
            | tree::ExprKind::Binary { .. } => StaticLocation::Span(expr.span),
            tree::ExprKind::Do { body, .. } => self.static_location(body),
            tree::ExprKind::Name(ident) => self.name_location(&ident.name),
            _ => StaticLocation::Unknown,
        }
    }

    fn name_location(&self, name: &str) -> StaticLocation {
        for scope in self.scopes.iter().rev() {
            if scope.names.contains_key(name) {
                return scope
                    .locations
                    .get(name)
                    .cloned()
                    .unwrap_or(StaticLocation::Unknown);
            }
        }
        if let Some(location) = self.global_locations.get(name) {
            return location.clone();
        }
        if self.global_vars.contains_key(name)
            || self.global_funs.contains_key(name)
            || self.imported.contains_key(name)
        {
            return StaticLocation::Unknown;
        }
        // Any other name that is not a builtin is an input.
        if self.input_globals.contains_key(name)
            || (registry().lookup(CORE, name).is_none() && !self.namespaces.contains_key(name))
        {
            return StaticLocation::Input(name.to_owned());
        }
        StaticLocation::Unknown
    }

    /// The value of `location(x)` (`full`) or `locationString(x)`.
    fn location_value(&self, location: StaticLocation, full: bool) -> Value {
        let source = self
            .builder
            .options
            .source
            .as_ref()
            .filter(|_| self.is_main);
        let identifier = source.map_or("anonymous", |source| source.identifier());
        match (location, source) {
            (StaticLocation::Span(span), Some(source)) => {
                if full {
                    source.location_value(span)
                } else {
                    Value::string(source.snippet(span))
                }
            }
            (StaticLocation::Input(name), _) => {
                if full {
                    let mut object = lina_value::ObjectBuilder::new();
                    object.push("locationString", Value::string(name.as_str()));
                    Value::object(object.build())
                } else {
                    Value::string(name)
                }
            }
            _ => {
                if full {
                    crate::source::unknown_location(identifier)
                } else {
                    Value::string("")
                }
            }
        }
    }

    fn members(&mut self, members: &[tree::ObjectMember]) -> Vec<MemberNode> {
        members
            .iter()
            .map(|member| match member {
                tree::ObjectMember::Field {
                    key,
                    value,
                    condition,
                } => MemberNode::Field {
                    key: self.key(key),
                    value: self.expr(value),
                    condition: condition.as_ref().map(|condition| self.expr(condition)),
                },
                tree::ObjectMember::Spread { value, condition } => MemberNode::Spread {
                    span: value.span,
                    value: self.expr(value),
                    condition: condition.as_ref().map(|condition| self.expr(condition)),
                },
            })
            .collect()
    }

    fn key(&mut self, key: &tree::KeyExpr) -> KeyNode {
        let name = match &key.name {
            tree::KeyName::Static(name) => KeyNameNode::Static(lina_value::Key::new(name.as_str())),
            tree::KeyName::Dynamic(expr) => KeyNameNode::Dynamic(self.expr(expr)),
            tree::KeyName::Interpolated(parts) => {
                let node = self.string_parts(parts);
                match &node {
                    Node::Const(Value::String(text)) => {
                        KeyNameNode::Static(lina_value::Key::new(text.clone()))
                    }
                    _ => KeyNameNode::Dynamic(node),
                }
            }
        };
        let namespace = key
            .namespace
            .as_ref()
            .and_then(|prefix| self.namespace(prefix));
        KeyNode {
            name,
            namespace,
            attributes: self.members(&key.attributes),
            span: key.span,
        }
    }

    fn namespace(&mut self, prefix: &tree::Ident) -> Option<Arc<Namespace>> {
        match self.namespaces.get(&prefix.name) {
            Some(namespace) => Some(namespace.clone()),
            None => {
                self.error(
                    "LC007",
                    format!("namespace `{}` is not declared", prefix.name),
                    prefix.span,
                );
                None
            }
        }
    }

    fn name_sel(&mut self, selector: &tree::NameSelector) -> NameSel {
        NameSel {
            name: selector.name.as_str().into(),
            namespace_uri: selector
                .namespace
                .as_ref()
                .and_then(|prefix| self.namespace(prefix))
                .map(|namespace| namespace.uri.clone()),
        }
    }

    fn selector(&mut self, selector: &tree::Selector) -> SelectorNode {
        match selector {
            tree::Selector::Field(name) => SelectorNode::Field(self.name_sel(name)),
            tree::Selector::MultiField(name) => SelectorNode::MultiField(self.name_sel(name)),
            tree::Selector::Descendants(name) => SelectorNode::Descendants(self.name_sel(name)),
            tree::Selector::DescendantsMulti(name) => {
                SelectorNode::DescendantsMulti(self.name_sel(name))
            }
            tree::Selector::AllValues => SelectorNode::AllValues,
            tree::Selector::AllDescendants => SelectorNode::AllDescendants,
            tree::Selector::Attribute(name) => {
                SelectorNode::Attribute(name.as_ref().map(|name| self.name_sel(name)))
            }
            tree::Selector::MultiAttribute(name) => {
                SelectorNode::MultiAttribute(name.as_ref().map(|name| self.name_sel(name)))
            }
            tree::Selector::KeyValue(name) => {
                SelectorNode::KeyValue(name.as_ref().map(|name| self.name_sel(name)))
            }
            tree::Selector::Namespace => SelectorNode::Namespace,
            tree::Selector::Metadata(name) => {
                self.builder.reads_metadata = true;
                SelectorNode::Metadata(name.as_ref().map(|name| Str::from(name.as_str())))
            }
            tree::Selector::Index(expr) => SelectorNode::Index(self.boxed(expr)),
            tree::Selector::MultiIndex(expr) => SelectorNode::MultiIndex(self.boxed(expr)),
            tree::Selector::AttributeIndex(expr) => SelectorNode::AttributeIndex(self.boxed(expr)),
            tree::Selector::KeyValueIndex(expr) => SelectorNode::KeyValueIndex(self.boxed(expr)),
            tree::Selector::Filter(condition) => {
                self.push_scope();
                let slot = self.bind_local("$");
                // `$$` is the index (arrays) or the key (objects).
                self.bind_local("$$");
                let condition = self.boxed(condition);
                self.pop_scope();
                SelectorNode::Filter { slot, condition }
            }
        }
    }

    /// A `match` case's pattern. A case that names no binding binds `$`:
    /// the value for `else`, literal and type cases, and the groups for a
    /// regex case (`else -> "got " ++ $`).
    fn case_pattern(&mut self, pattern: &tree::Pattern) -> PatternNode {
        match pattern {
            tree::Pattern::Literal {
                binding: None,
                value,
            } => {
                let value = self.expr(value);
                PatternNode::Literal {
                    slot: Some(self.bind_local("$")),
                    value,
                }
            }
            tree::Pattern::Type { binding: None, ty } => {
                let ty = self.compile_type(ty);
                PatternNode::Type {
                    slot: Some(self.bind_local("$")),
                    ty,
                }
            }
            tree::Pattern::Regex {
                binding: None,
                regex,
            } => {
                let regex = self.expr(regex);
                PatternNode::Regex {
                    slot: Some(self.bind_local("$")),
                    regex,
                }
            }
            tree::Pattern::Else => PatternNode::Bind(self.bind_local("$")),
            other => self.pattern(other),
        }
    }

    fn pattern(&mut self, pattern: &tree::Pattern) -> PatternNode {
        match pattern {
            tree::Pattern::Literal { binding, value } => {
                let value = self.expr(value);
                PatternNode::Literal {
                    slot: binding
                        .as_ref()
                        .map(|binding| self.bind_local(&binding.name)),
                    value,
                }
            }
            tree::Pattern::Type { binding, ty } => {
                let ty = self.compile_type(ty);
                PatternNode::Type {
                    slot: binding
                        .as_ref()
                        .map(|binding| self.bind_local(&binding.name)),
                    ty,
                }
            }
            tree::Pattern::Regex { binding, regex } => {
                let regex = self.expr(regex);
                PatternNode::Regex {
                    slot: binding
                        .as_ref()
                        .map(|binding| self.bind_local(&binding.name)),
                    regex,
                }
            }
            tree::Pattern::Guard { pattern, condition } => {
                let pattern = Box::new(self.pattern(pattern));
                PatternNode::Guard {
                    pattern,
                    condition: self.expr(condition),
                }
            }
            tree::Pattern::ArrayDestructure { head, tail } => PatternNode::ArrayHeadTail {
                head: self.bind_local(&head.name),
                tail: self.bind_local(&tail.name),
            },
            tree::Pattern::ObjectDestructure { key, value, tail } => PatternNode::ObjectHeadTail {
                key: self.bind_local(&key.name),
                value: self.bind_local(&value.name),
                tail: self.bind_local(&tail.name),
            },
            tree::Pattern::Array(items) => {
                PatternNode::Array(items.iter().map(|item| self.pattern(item)).collect())
            }
            tree::Pattern::Object(fields) => PatternNode::Object(
                fields
                    .iter()
                    .map(|(name, pattern)| (Str::from(name.as_str()), self.pattern(pattern)))
                    .collect(),
            ),
            tree::Pattern::Bind(ident) => PatternNode::Bind(self.bind_local(&ident.name)),
            tree::Pattern::Wildcard | tree::Pattern::Else => PatternNode::Wildcard,
        }
    }

    fn update_case(&mut self, case: &tree::UpdateCase) -> UpdateCaseNode {
        let path = case
            .path
            .iter()
            .map(|step| match step {
                tree::UpdatePathStep::Field(name) => UpdateStepNode::Field(self.name_sel(name)),
                tree::UpdatePathStep::Attribute(name) => {
                    UpdateStepNode::Attribute(self.name_sel(name))
                }
                tree::UpdatePathStep::Index(expr) => UpdateStepNode::Index(self.expr(expr)),
                tree::UpdatePathStep::All => UpdateStepNode::All,
                tree::UpdatePathStep::Filter(condition) => {
                    self.push_scope();
                    let slot = self.bind_local("$");
                    self.bind_local("$$");
                    let condition = self.expr(condition);
                    self.pop_scope();
                    UpdateStepNode::Filter { slot, condition }
                }
                tree::UpdatePathStep::MultiField(name) => {
                    UpdateStepNode::MultiField(self.name_sel(name))
                }
                tree::UpdatePathStep::Descendants(name) => {
                    self.error(
                        "LC008",
                        "descendant selectors cannot be used in update paths",
                        name.span,
                    );
                    UpdateStepNode::Field(self.name_sel(name))
                }
            })
            .collect();
        self.push_scope();
        let value_slot = match &case.binding {
            Some(binding) => self.bind_local(&binding.name),
            None => self.bind_local("$"),
        };
        // `$` is always available as the current value.
        if case.binding.is_some()
            && let Some(scope) = self.scopes.last_mut()
        {
            scope
                .names
                .insert("$".to_owned(), Binding::Local(value_slot));
        }
        let index_slot = case
            .index_binding
            .as_ref()
            .map(|binding| self.bind_local(&binding.name));
        let condition = case
            .condition
            .as_ref()
            .map(|condition| self.expr(condition));
        let value = self.expr(&case.value);
        self.pop_scope();
        UpdateCaseNode {
            path,
            create: case.create,
            value_slot,
            index_slot,
            condition,
            value,
        }
    }

    /// A `do` block. Its `var`s become frame slots evaluated in order; its
    /// `fun`s form one group whose shared captures are stored in a slot.
    fn block(&mut self, directives: &[tree::Directive], body: &tree::Expr) -> Node {
        let body_span = body.span;
        self.push_scope();
        let mut steps = Vec::new();
        let funs: Vec<&tree::FunDecl> = directives
            .iter()
            .filter_map(|directive| match directive {
                tree::Directive::Fun(fun) => Some(fun),
                _ => None,
            })
            .collect();
        // A block declares each `var` name once, and a `fun` may not take
        // the name of a `var`.
        let mut var_names = HashSet::new();
        for directive in directives {
            if let tree::Directive::Var(var) = directive
                && !var_names.insert(var.name.name.as_str())
            {
                self.error(
                    "LC001",
                    format!("`{}` is declared more than once", var.name.name),
                    var.name.span,
                );
            }
        }
        for directive in directives {
            match directive {
                tree::Directive::Var(var) => self.check_var_annotations(var),
                tree::Directive::Fun(fun) => self.check_fun_annotations(fun),
                _ => {}
            }
        }
        for fun in &funs {
            if var_names.contains(fun.name.name.as_str()) {
                self.error(
                    "LC001",
                    format!(
                        "`{}` is declared both as a function and as a variable",
                        fun.name.name
                    ),
                    fun.name.span,
                );
            }
        }
        let mut group_slot = None;
        if !funs.is_empty() {
            let slot = self.alloc_slot();
            group_slot = Some(slot);
            let mut seen = HashSet::with_capacity(funs.len());
            for (index, fun) in funs.iter().enumerate() {
                // The name of an overloaded `fun` refers to its first
                // definition, which dispatches over all of them.
                if !seen.insert(fun.name.name.as_str()) {
                    continue;
                }
                let location = self.static_location(&fun.body);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.locations.insert(fun.name.name.clone(), location);
                    scope.names.insert(
                        fun.name.name.clone(),
                        Binding::LocalGroupFn {
                            slot,
                            index: index as u32,
                        },
                    );
                }
            }
        }
        // Imports in the block (`do { import * from lina::core::Strings --- … }`)
        // are visible in the block only.
        let saved_imports = directives
            .iter()
            .any(|directive| matches!(directive, tree::Directive::Import { .. }))
            .then(|| {
                (
                    self.imported.clone(),
                    self.imported_types.clone(),
                    self.module_aliases.clone(),
                    // A block's imports shadow the outer ones.
                    std::mem::take(&mut self.import_claimed),
                )
            });
        for directive in directives {
            if let tree::Directive::Import { items, path, span } = directive {
                self.import(items, path, *span);
            }
        }
        // Local types and namespaces are visible in the whole block.
        let mut shadowed_types = Vec::new();
        for directive in directives {
            if let tree::Directive::Type(decl) = directive {
                let name = decl.name.name.clone();
                let previous = self
                    .declared_types
                    .insert(name.clone(), decl.type_params.len());
                shadowed_types.push((
                    name.clone(),
                    self.types.remove(&name),
                    previous,
                    self.alias_cycles.remove(&name),
                ));
            }
        }
        for directive in directives {
            if let tree::Directive::Namespace { prefix, uri, .. } = directive {
                let namespace = Arc::new(Namespace::new(prefix.name.as_str(), uri.as_str()));
                self.declared_namespaces.push(namespace.clone());
                self.namespaces.insert(prefix.name.clone(), namespace);
            }
        }
        for decl in dependency_order(directives, &mut self.alias_cycles) {
            let ty = self.compile_type_decl(decl);
            self.types.insert(decl.name.name.clone(), ty);
        }
        // Each function is compiled where it is declared, so that it sees the
        // `var`s before it and not those after it, and all functions of the
        // block. Before each `var` that follows functions, and at the end, a
        // group step makes the functions declared so far, with the captures
        // they have so far.
        let mut templates = Vec::with_capacity(funs.len());
        // Record which declarations and captures were visible at each
        // variable, then share one overload index across all group steps.
        let mut groups = Vec::new();
        let mut emitted = 0;
        let group_index = self.group_captures.len();
        if group_slot.is_some() {
            self.group_captures.push(Vec::new());
        }
        for directive in directives {
            match directive {
                tree::Directive::Var(var) => {
                    // The functions declared so far exist before this
                    // `var`, whose value may call them.
                    if templates.len() > emitted {
                        emitted = templates.len();
                        groups.push((
                            steps.len(),
                            templates.len(),
                            self.group_captures[group_index].len(),
                        ));
                    }
                    let location = self.static_location(&var.value);
                    self.lambda_name = matches!(var.value.kind, tree::ExprKind::Lambda { .. })
                        .then(|| var.name.name.clone());
                    let value = match &var.ty {
                        // A declared type is checked when the value is
                        // computed, as for a top-level `var`.
                        Some(ty) => {
                            let (mut template, captures) = self.compile_function(
                                Some(var.name.name.as_str()),
                                &[],
                                Some(ty),
                                &var.value,
                                var.span,
                                CaptureOwner::Own,
                                None,
                            );
                            if let Some(template) = Arc::get_mut(&mut template) {
                                template.is_var = true;
                            }
                            Node::Call {
                                callee: Box::new(Node::Lambda { template, captures }),
                                args: Vec::new(),
                                span: var.span,
                            }
                        }
                        None => self.expr(&var.value),
                    };
                    self.lambda_name = None;
                    let slot = self.bind_local(&var.name.name);
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.locations.insert(var.name.name.clone(), location);
                    }
                    steps.push(Step::Set { slot, value });
                }
                tree::Directive::Fun(fun) => {
                    let Some(slot) = group_slot else { continue };
                    let outer = self.type_scope.len();
                    let declared = self.type_parameters(&fun.type_params);
                    self.type_scope.extend(declared);
                    self.repeatable += 1;
                    let template = self.compile_template(
                        Some(fun.name.name.as_str()),
                        &fun.params,
                        fun.ret.as_ref(),
                        &fun.body,
                        fun.span,
                        Some((group_index, slot)),
                    );
                    self.repeatable -= 1;
                    self.type_scope.truncate(outer);
                    templates.push(template);
                }
                _ => {}
            }
        }
        if templates.len() > emitted {
            groups.push((
                steps.len(),
                templates.len(),
                self.group_captures[group_index].len(),
            ));
        }
        if let Some(slot) = group_slot {
            let sources = self.group_captures.pop().unwrap_or_default();
            let definition = GroupDef::new(templates);
            let mut variables = steps.into_iter();
            steps = Vec::with_capacity(variables.len() + groups.len());
            let mut previous = 0;
            for (position, visible, captured) in groups {
                steps.extend(variables.by_ref().take(position - previous));
                previous = position;
                let captures = sources
                    .iter()
                    .take(captured)
                    .map(|(_, source)| capture_source(source))
                    .collect();
                steps.push(Step::Group {
                    slot,
                    group: Arc::new(definition.prefix(visible)),
                    captures,
                });
            }
            steps.extend(variables);
        }
        let body = self.expr(body);
        for (name, previous, arity, cycle) in shadowed_types.into_iter().rev() {
            self.declared_types.remove(&name);
            self.alias_cycles.remove(&name);
            if let Some(arity) = arity {
                self.declared_types.insert(name.clone(), arity);
            }
            if let Some(cycle) = cycle {
                self.alias_cycles.insert(name.clone(), cycle);
            }
            match previous {
                Some(previous) => {
                    self.types.insert(name, previous);
                }
                None => {
                    self.types.remove(&name);
                }
            }
        }
        self.pop_scope();
        if let Some((imported, imported_types, module_aliases, claimed)) = saved_imports {
            self.block_imports.insert(
                body_span,
                (
                    std::mem::replace(&mut self.imported, imported),
                    std::mem::replace(&mut self.module_aliases, module_aliases),
                ),
            );
            self.imported_types = imported_types;
            self.import_claimed = claimed;
        }
        Node::Block {
            steps,
            body: Box::new(body),
        }
    }

    // ---- types ----

    fn type_parameters(&mut self, params: &[tree::TypeParam]) -> Vec<GenericParam> {
        let mut seen = HashSet::new();
        params
            .iter()
            .map(|param| {
                let name = param.name.name.as_str();
                if !seen.insert(name) {
                    self.error(
                        "LC001",
                        format!("duplicate type parameter `{name}`"),
                        param.name.span,
                    );
                }
                GenericParam {
                    name: name.into(),
                    bound: param.bound.as_ref().map(|ty| self.type_expr(ty, params)),
                }
            })
            .collect()
    }

    fn check_type_arity(&mut self, name: &str, span: Span, expected: usize, given: usize) -> bool {
        if expected == given {
            return true;
        }
        self.error(
            "LC017",
            format!(
                "`{name}` takes {}, but was given {given}",
                crate::message::plural(expected, "type argument")
            ),
            span,
        );
        false
    }

    /// Apply the type arguments in the caller's scope, including for an
    /// alias used in another declaration or imported from another module.
    fn apply_generic(
        &mut self,
        ty: &Arc<Type>,
        args: &[tree::TypeExpr],
        params: &[tree::TypeParam],
        span: Span,
    ) -> Type {
        use crate::check::types::{self, Bindings, Fit, Mode};

        let Some(declared) = self.builder.generics.get(&Arc::as_ptr(ty)).cloned() else {
            if !args.is_empty() {
                self.check_type_arity(&ty.name(), span, 0, args.len());
                return Type::Any;
            }
            return (**ty).clone();
        };
        if !self.check_type_arity(&ty.name(), span, declared.len(), args.len()) {
            return Type::Any;
        }
        let bindings: Bindings = declared
            .iter()
            .zip(args)
            .map(|(param, arg)| (param.name.clone(), self.type_expr(arg, params)))
            .collect();
        for (param, arg) in declared.iter().zip(args) {
            if let Some(bound) = &param.bound {
                let bound = types::substitute(bound, &bindings);
                let actual = &bindings[&param.name];
                if types::fits(actual, &bound, Mode::Exact) == Fit::No {
                    self.error(
                        "LC017",
                        format!(
                            "type argument `{}` for `{}` must fit `{}`",
                            types::display(actual),
                            param.name,
                            types::display(&bound)
                        ),
                        arg.span,
                    );
                }
            }
        }
        let Some((instance, targets)) =
            types::substitute_alias(ty, &bindings, &self.builder.generics)
        else {
            self.error(
                "LC017",
                format!(
                    "type `{}` expands to more than {} parts",
                    ty.name(),
                    types::MAX_TYPE_PARTS
                ),
                span,
            );
            return Type::Any;
        };
        if !params.is_empty() && !targets.is_empty() {
            // A wrapper like List<U> = Link<U> must also specialize the
            // recursive links when List itself is used with concrete U.
            let scope: Arc<[GenericParam]> = params
                .iter()
                .map(|param| GenericParam {
                    name: param.name.name.as_str().into(),
                    bound: None,
                })
                .collect();
            for target in &targets {
                self.builder
                    .generics
                    .insert(Arc::as_ptr(target), scope.clone());
            }
        }
        self.declared_type_arena.extend(targets);
        instance
    }

    fn compile_type_decl(&mut self, decl: &tree::TypeDecl) -> Arc<Type> {
        let params = self.type_parameters(&decl.type_params);
        let outer_cycle = std::mem::replace(
            &mut self.current_alias_cycle,
            self.alias_cycles.get(&decl.name.name).cloned(),
        );
        let outer_guarded = std::mem::replace(&mut self.type_guarded, false);
        let mut target = self.type_expr(&decl.ty, &decl.type_params);
        if let Some(pending) = self.type_references.get(&decl.name.name) {
            cut_unguarded_edges(&mut target, pending);
        }
        self.current_alias_cycle = outer_cycle;
        self.type_guarded = outer_guarded;
        let ty = Arc::new(Type::Named {
            name: decl.name.name.as_str().into(),
            target: Box::new(target),
        });
        if !params.is_empty() {
            self.builder
                .generics
                .insert(Arc::as_ptr(&ty), params.into());
        }
        if let Some(reference) = self.type_references.remove(&decl.name.name) {
            reference.set(&ty);
        }
        // References hold their targets weakly; the module owns them.
        self.declared_type_arena.push(ty.clone());
        ty
    }

    /// The reference to a type declared in this module: resolved now when
    /// the type is compiled, else when its declaration is.
    fn type_reference(&mut self, name: &str) -> Arc<lina_value::TypeReference> {
        if let Some(reference) = self.type_references.get(name) {
            return reference.clone();
        }
        let reference = Arc::new(lina_value::TypeReference::new(name));
        match self.types.get(name) {
            Some(ty) => reference.set(ty),
            None => {
                self.type_references
                    .insert(name.to_owned(), reference.clone());
            }
        }
        reference
    }

    /// `f` inside an object, array, function or `Type<…>` type.
    fn guarded<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.type_guarded, true);
        let result = f(self);
        self.type_guarded = outer;
        result
    }

    fn guarded_type_expr(&mut self, ty: &tree::TypeExpr, params: &[tree::TypeParam]) -> Type {
        self.guarded(|this| this.type_expr(ty, params))
    }

    fn field_type(&mut self, field: &tree::FieldTypeExpr, params: &[tree::TypeParam]) -> FieldType {
        FieldType {
            name: field.name.as_ref().map(|name| Str::from(name.as_str())),
            optional: field.optional,
            repeated: field.repeated,
            value: self.type_expr(&field.ty, params),
            namespace: field
                .namespace
                .as_ref()
                .and_then(|prefix| self.namespaces.get(&prefix.name).cloned()),
            attributes: field
                .attributes
                .iter()
                .map(|attribute| self.field_type(attribute, params))
                .collect(),
        }
    }

    fn compile_type(&mut self, ty: &tree::TypeExpr) -> Arc<Type> {
        let compiled = Arc::new(self.type_expr(ty, &[]));
        if ty.span != Span::default() {
            self.type_cache.insert(ty.span, compiled.clone());
        }
        compiled
    }

    fn type_expr(&mut self, ty: &tree::TypeExpr, params: &[tree::TypeParam]) -> Type {
        match &ty.kind {
            TypeKind::Named { path, args } => {
                if path.len() == 1 {
                    let name = path[0].name.as_str();
                    if params.iter().any(|param| param.name.name == name) {
                        self.check_type_arity(name, ty.span, 0, args.len());
                        return Type::Parameter(name.into());
                    }
                    if matches!(name, "Type" | "Array" | "Dictionary")
                        && args.len() > 1
                        && !self.declared_types.contains_key(name)
                    {
                        self.check_type_arity(name, ty.span, 1, args.len());
                        return Type::Any;
                    }
                    if name == "Array" {
                        let item = args
                            .first()
                            .map(|arg| self.guarded_type_expr(arg, params))
                            .unwrap_or(Type::Any);
                        return Type::Array(Box::new(item));
                    }
                    if name == "Type" {
                        let inner = args
                            .first()
                            .map(|arg| self.guarded_type_expr(arg, params))
                            .unwrap_or(Type::Any);
                        return Type::Type(Box::new(inner));
                    }
                    if name == "Dictionary"
                        && !self.declared_types.contains_key(name)
                        && let [arg] = args.as_slice()
                    {
                        return dictionary_type(self.type_expr(arg, params));
                    }
                    if let Some(param) = self
                        .type_scope
                        .iter()
                        .rev()
                        .find(|param| &*param.name == name)
                    {
                        let ty_param = Type::Parameter(name.into());
                        let result = match &param.bound {
                            Some(bound) => Type::Intersection(vec![ty_param, bound.clone()]),
                            None => ty_param,
                        };
                        self.check_type_arity(name, ty.span, 0, args.len());
                        return result;
                    }
                    // `type A = B` and `type B = A`: a cycle of aliases with
                    // nothing in between stands for `Any`.
                    if !self.type_guarded
                        && self
                            .current_alias_cycle
                            .as_ref()
                            .is_some_and(|cycle| cycle.contains(name))
                    {
                        return Type::Any;
                    }
                    if let Some(&arity) = self.declared_types.get(name) {
                        if !self.check_type_arity(name, ty.span, arity, args.len()) {
                            return Type::Any;
                        }
                        if args.is_empty() {
                            return Type::Reference(self.type_reference(name));
                        }
                        if !self.types.contains_key(name) {
                            // The recursive edge in Link<T> is resolved
                            // once its declaration has been compiled.
                            if args.len() != params.len() || !args.iter().zip(params).all(|(arg, param)| {
                                matches!(&arg.kind, TypeKind::Named { path, args }
                                    if args.is_empty() && path.len() == 1 && path[0].name == param.name.name)
                            }) {
                                self.error("LC017", "a recursive type must pass its parameters unchanged", ty.span);
                                return Type::Any;
                            }
                            return Type::Reference(self.type_reference(name));
                        }
                    }
                    if let Some(named) = self.named_type(name) {
                        return self.apply_generic(&named, args, params, ty.span);
                    }
                    self.error(
                        "LC003",
                        format!("the type `{name}` is not defined"),
                        path[0].span,
                    );
                    return Type::Any;
                }
                let module = path[..path.len() - 1]
                    .iter()
                    .map(|ident| ident.name.as_str())
                    .collect::<Vec<_>>()
                    .join("::");
                let name = &path[path.len() - 1].name;
                if let Some(reference) = self.module_aliases.get(&module).cloned()
                    && let Some(LookedUp::Type(named)) = self.lookup_in_module(&reference, name)
                {
                    return self.apply_generic(&named, args, params, ty.span);
                }
                if let Some(reference) = self.module_aliases.get(&module) {
                    let message = if self.is_private(reference, name) {
                        format!("module `{module}` does not export `{name}`")
                    } else {
                        format!("module `{module}` has no `{name}`")
                    };
                    self.error("LC014", message, path[path.len() - 1].span);
                    return Type::Any;
                }
                self.error(
                    "LC003",
                    format!("the type `{module}::{name}` is not defined"),
                    ty.span,
                );
                Type::Any
            }
            TypeKind::Object {
                fields,
                closed,
                ordered,
            } => Type::Object(ObjectType {
                fields: fields
                    .iter()
                    .map(|field| self.guarded(|this| this.field_type(field, params)))
                    .collect(),
                closed: *closed,
                ordered: *ordered,
            }),
            TypeKind::Union(members) => Type::Union(
                members
                    .iter()
                    .map(|member| self.type_expr(member, params))
                    .collect(),
            ),
            TypeKind::Intersection(members) => Type::Intersection(
                members
                    .iter()
                    .map(|member| self.type_expr(member, params))
                    .collect(),
            ),
            TypeKind::Literal(expr) => match (constant_value(expr), &expr.kind) {
                (Some(value), _) => Type::Literal(value),
                // A number too large to represent is that, in a type as in
                // an expression.
                (None, tree::ExprKind::Number(text)) => {
                    self.error("LC004", format!("invalid number `{text}`"), expr.span);
                    Type::Any
                }
                (None, _) => {
                    self.error("LC009", "literal types must be constants", expr.span);
                    Type::Any
                }
            },
            TypeKind::Function {
                params: fn_params,
                ret,
            } => Type::Function(FunctionType {
                params: fn_params
                    .iter()
                    .map(|(name, ty, optional)| ParamType {
                        name: name.as_ref().map(|name| Str::from(name.name.as_str())),
                        value: self.guarded_type_expr(ty, params),
                        optional: *optional,
                    })
                    .collect(),
                result: Some(Box::new(self.guarded_type_expr(ret, params))),
            }),
            TypeKind::Select {
                target: target_expr,
                field,
            } => {
                let target = self.type_expr(target_expr, params);
                // A type declared further down is not compiled yet.
                if matches!(&target, Type::Reference(reference) if reference.target().is_none()) {
                    return Type::Any;
                }
                match select_field_type(&target, field, &selected_type_text(target_expr, &target)) {
                    Ok(ty) => ty,
                    Err(message) => {
                        self.error("LC003", message, ty.span);
                        Type::Any
                    }
                }
            }
            TypeKind::WithMetadata { ty, metadata } => {
                let inner = self.type_expr(ty, params);
                match &constant_value(metadata) {
                    Some(Value::Object(metadata)) if !metadata.is_empty() => Type::WithMetadata {
                        ty: Box::new(inner),
                        metadata: metadata.clone(),
                    },
                    _ => inner,
                }
            }
        }
    }
}

/// The type of field `field` of `target`, a type selector `T.field`: the
/// field's type in an object type, the union of the members' field types
/// in a union, the first member that has the field in an intersection.
fn select_field_type(target: &Type, field: &str, shown: &str) -> Result<Type, String> {
    let not_found = || format!("the type `{shown}` has no field `{field}`");
    match &*target.resolved() {
        Type::Object(object) => object
            .fields
            .iter()
            .find(|candidate| candidate.name.as_deref() == Some(field))
            .map(|candidate| candidate.value.clone())
            .ok_or_else(not_found),
        Type::Union(members) => members
            .iter()
            .map(|member| select_field_type(member, field, shown))
            .collect::<Result<Vec<_>, _>>()
            .map(Type::Union)
            .map_err(|_| not_found()),
        Type::Intersection(members) => members
            .iter()
            .find_map(|member| select_field_type(member, field, shown).ok())
            .ok_or_else(not_found),
        // An unresolved type has already been reported.
        Type::Any => Ok(Type::Any),
        _ => Err(format!(
            "cannot select the field `{field}` of the type `{shown}`: it is not an object type"
        )),
    }
}

/// The target of a type selector as messages name it: `User.address`.
fn selected_type_text(target: &tree::TypeExpr, compiled: &Type) -> String {
    match &target.kind {
        TypeKind::Named { path, args } if args.is_empty() => path
            .iter()
            .map(|ident| ident.name.as_str())
            .collect::<Vec<_>>()
            .join("::"),
        TypeKind::Select {
            target: inner,
            field,
        } => {
            format!("{}.{field}", selected_type_text(inner, &Type::Any))
        }
        _ => compiled.name(),
    }
}

enum LookedUp {
    Value(Imported),
    Type(Arc<Type>),
}

fn imported_node(imported: Imported, span: Span) -> Node {
    match imported {
        Imported::Builtin(id) => Node::Builtin(id),
        Imported::ModuleVar(module, slot) => Node::Global { module, slot, span },
        Imported::ModuleFn(module, index) => Node::ModuleFn { module, index },
        Imported::Const(value) => Node::Const(value),
    }
}

/// The `type` declarations of a header or `do` block, each after the ones
/// it names, so a type selector (`type A = B.x`) sees the type it selects
/// from even when that is declared later. On a cycle, skip the back edge.
/// Blocks that declare a name twice keep their source order for diagnostics.
fn dependency_order<'a>(
    directives: &'a [tree::Directive],
    cycles: &mut HashMap<String, Arc<HashSet<String>>>,
) -> Vec<&'a tree::TypeDecl> {
    let decls: Vec<_> = directives
        .iter()
        .filter_map(|directive| match directive {
            tree::Directive::Type(decl) => Some(decl),
            _ => None,
        })
        .collect();
    if decls.is_empty() {
        return decls;
    }
    let indices: HashMap<_, _> = decls
        .iter()
        .enumerate()
        .map(|(i, decl)| (decl.name.name.as_str(), i))
        .collect();
    let mut dependencies = vec![Vec::new(); decls.len()];
    let mut aliases = vec![Vec::new(); decls.len()];
    let mut names = Vec::new();
    for (i, decl) in decls.iter().enumerate() {
        if indices[decl.name.name.as_str()] != i {
            continue;
        }
        type_names(&decl.ty, true, &mut names);
        for (name, unguarded) in names.drain(..) {
            if let Some(&j) = indices.get(name) {
                dependencies[i].push(j);
                if unguarded && !decl.type_params.iter().any(|p| p.name.name == name) {
                    aliases[i].push(j);
                }
            }
        }
    }
    if aliases.iter().any(|edges| !edges.is_empty()) {
        for component in alias_cycles(&aliases) {
            let names: Arc<HashSet<_>> = Arc::new(
                component
                    .iter()
                    .map(|&i| decls[i].name.name.clone())
                    .collect(),
            );
            for i in component {
                cycles.insert(decls[i].name.name.clone(), names.clone());
            }
        }
    }
    if indices.len() != decls.len() || dependencies.iter().all(Vec::is_empty) {
        return decls;
    }
    postorder(&dependencies)
        .into_iter()
        .map(|i| decls[i])
        .collect()
}

/// Depth-first finish order without growing the call stack on long aliases.
fn postorder(edges: &[Vec<usize>]) -> Vec<usize> {
    let mut visited = vec![false; edges.len()];
    let mut stack = Vec::new();
    let mut order = Vec::with_capacity(edges.len());
    for root in 0..edges.len() {
        if visited[root] {
            continue;
        }
        stack.push((root, false));
        while let Some((i, done)) = stack.pop() {
            if done {
                order.push(i);
            } else if !visited[i] {
                visited[i] = true;
                stack.push((i, true));
                stack.extend(edges[i].iter().rev().map(|&j| (j, false)));
            }
        }
    }
    order
}

/// Substitution can expose a cycle that the original syntax did not
/// contain, as in Id<T> = T and Loop = Id<Loop>. Apply the same rule as
/// for direct alias cycles, stopping at a type that consumes a value.
fn cut_unguarded_edges(ty: &mut Type, pending: &Arc<lina_value::TypeReference>) {
    fn reaches(
        ty: &Type,
        pending: &Arc<lina_value::TypeReference>,
        seen: &mut HashSet<*const Type>,
    ) -> bool {
        match ty {
            Type::Named { target, .. } | Type::WithMetadata { ty: target, .. } => {
                reaches(target, pending, seen)
            }
            Type::Union(parts) | Type::Intersection(parts) => {
                parts.iter().any(|part| reaches(part, pending, seen))
            }
            Type::Reference(reference) => {
                Arc::ptr_eq(reference, pending)
                    || reference.target().is_some_and(|target| {
                        seen.insert(Arc::as_ptr(&target))
                            && crate::stdlib::util::with_stack(|| reaches(&target, pending, seen))
                    })
            }
            _ => false,
        }
    }

    match ty {
        Type::Named { target, .. } | Type::WithMetadata { ty: target, .. } => {
            cut_unguarded_edges(target, pending)
        }
        Type::Union(parts) | Type::Intersection(parts) => parts
            .iter_mut()
            .for_each(|part| cut_unguarded_edges(part, pending)),
        Type::Reference(_) if reaches(ty, pending, &mut HashSet::new()) => *ty = Type::Any,
        _ => {}
    }
}

/// A self-edge or a nontrivial strongly connected component of aliases
/// denotes a cycle through no object, array, function or `Type<…>` type.
/// Kosaraju's two traversals avoid storing every reachable set.
fn alias_cycles(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut reverse = vec![Vec::new(); edges.len()];
    for (i, outgoing) in edges.iter().enumerate() {
        for &j in outgoing {
            reverse[j].push(i);
        }
    }
    let mut visited = vec![false; edges.len()];
    let mut stack = Vec::new();
    let mut cycles = Vec::new();
    let mut component = Vec::new();
    for root in postorder(edges).into_iter().rev() {
        if visited[root] {
            continue;
        }
        stack.push(root);
        while let Some(i) = stack.pop() {
            if !visited[i] {
                visited[i] = true;
                component.push(i);
                stack.extend_from_slice(&reverse[i]);
            }
        }
        if component.len() > 1 || edges[root].contains(&root) {
            cycles.push(std::mem::take(&mut component));
        } else {
            component.clear();
        }
    }
    cycles
}

/// Type names and whether an alias would follow them without consuming a value.
fn type_names<'a>(ty: &'a tree::TypeExpr, unguarded: bool, out: &mut Vec<(&'a str, bool)>) {
    match &ty.kind {
        TypeKind::Named { path, args } => {
            if let [name] = path.as_slice() {
                out.push((
                    &name.name,
                    unguarded && name.name != "Array" && name.name != "Type",
                ));
            }
            for arg in args {
                type_names(arg, false, out);
            }
        }
        TypeKind::Object { fields, .. } => {
            for field in fields {
                type_names(&field.ty, false, out);
                for attribute in &field.attributes {
                    type_names(&attribute.ty, false, out);
                }
            }
        }
        TypeKind::Union(members) | TypeKind::Intersection(members) => {
            for member in members {
                type_names(member, unguarded, out);
            }
        }
        TypeKind::Literal(_) => {}
        TypeKind::Function { params, ret } => {
            for (_, param, _) in params {
                type_names(param, false, out);
            }
            type_names(ret, false, out);
        }
        TypeKind::Select { target, .. } => type_names(target, unguarded, out),
        TypeKind::WithMetadata { ty, .. } => type_names(ty, unguarded, out),
    }
}

/// An `annotation` declaration: its parameters, each with whether it has a
/// default, and the targets its `@AnnotationTarget` allows (`None`: any).
#[derive(Clone, Debug)]
struct DeclaredAnnotation {
    params: Vec<(String, bool)>,
    targets: Option<Vec<String>>,
}

impl DeclaredAnnotation {
    fn new(params: &[tree::Param], annotations: &[tree::Annotation]) -> DeclaredAnnotation {
        let targets = annotations
            .iter()
            .find(|annotation| annotation.name.name == "AnnotationTarget")
            .and_then(|annotation| annotation.args.first())
            .and_then(|(_, value)| match &value.kind {
                tree::ExprKind::Array(items) => Some(
                    items
                        .iter()
                        .filter_map(|item| match item {
                            tree::ArrayItem::Value(item) => string_literal(item),
                            _ => None,
                        })
                        .collect(),
                ),
                _ => None,
            });
        DeclaredAnnotation {
            params: params
                .iter()
                .map(|param| (param.name.name.clone(), param.default.is_some()))
                .collect(),
            targets,
        }
    }
}

/// The text of a string literal without interpolation.
fn string_literal(expr: &tree::Expr) -> Option<String> {
    match &expr.kind {
        tree::ExprKind::String(parts) => match parts.as_slice() {
            [] => Some(String::new()),
            [tree::StringPart::Text(text)] => Some(text.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The help for a `$` that no implicit lambda binds.
pub const DOLLAR_HELP: &str = "`$`, `$$` and `$$$` are the parameters of an implicit lambda, as in `xs map $.name`; `find` and prefix calls such as `map(xs, …)` take a lambda instead: `xs find (x) -> x > 1`. In a string, write `\\$` for a literal dollar sign";

/// The annotations of `lina::Core`: the name and the parameters, each with
/// whether it has a default. They document a declaration; only `@TailRec`
/// adds a check. Any of them may annotate any declaration.
const CORE_ANNOTATIONS: &[(&str, &[(&str, bool)])] = &[
    ("AnnotationTarget", &[("targets", false)]),
    ("Deprecated", &[("since", false), ("replacement", true)]),
    ("Experimental", &[]),
    ("Since", &[("version", false)]),
    ("TailRec", &[]),
];

/// The annotation of `lina::Core` called `name`, as a declaration.
fn core_annotation(name: &str) -> Option<DeclaredAnnotation> {
    let (_, params) = CORE_ANNOTATIONS.iter().find(|(core, _)| *core == name)?;
    Some(DeclaredAnnotation {
        params: params
            .iter()
            .map(|(param, has_default)| ((*param).to_owned(), *has_default))
            .collect(),
        targets: None,
    })
}

/// True when `expr` calls `name` other than in tail position. Tail
/// positions are the body itself, `if` branches, `match` case
/// bodies and the body of a `do` block.
fn calls_outside_tail(expr: &tree::Expr, name: &str, tail: bool) -> bool {
    use tree::ExprKind as K;
    match &expr.kind {
        K::Call { callee, args, .. } => {
            let is_self = matches!(&callee.kind, K::Name(ident) if ident.name == name);
            (is_self && !tail)
                || calls_outside_tail(callee, name, false)
                || args.iter().any(|arg| calls_outside_tail(arg, name, false))
        }
        K::If {
            condition,
            then,
            otherwise,
        } => {
            calls_outside_tail(condition, name, false)
                || calls_outside_tail(then, name, tail)
                || calls_outside_tail(otherwise, name, tail)
        }
        K::Match { value, cases } => {
            calls_outside_tail(value, name, false)
                || cases
                    .iter()
                    .any(|case| calls_outside_tail(&case.body, name, tail))
        }
        K::Do { directives, body } => {
            directives.iter().any(|directive| match directive {
                tree::Directive::Var(var) => calls_outside_tail(&var.value, name, false),
                _ => false,
            }) || calls_outside_tail(body, name, tail)
        }
        // Lambdas run later; a call inside one is not a recursive step.
        K::Lambda { .. } => false,
        K::Array(items) => items.iter().any(|item| match item {
            tree::ArrayItem::Value(value) => calls_outside_tail(value, name, false),
            tree::ArrayItem::Conditional { value, condition } => {
                calls_outside_tail(value, name, false) || calls_outside_tail(condition, name, false)
            }
        }),
        K::Object(members) => members.iter().any(|member| match member {
            tree::ObjectMember::Field {
                value, condition, ..
            }
            | tree::ObjectMember::Spread { value, condition } => {
                calls_outside_tail(value, name, false)
                    || condition
                        .as_ref()
                        .is_some_and(|condition| calls_outside_tail(condition, name, false))
            }
        }),
        K::String(parts) => parts.iter().any(|part| match part {
            tree::StringPart::Interpolation(value) => calls_outside_tail(value, name, false),
            tree::StringPart::Text(_) => false,
        }),
        K::Unary { operand, .. } => calls_outside_tail(operand, name, false),
        K::Binary { left, right, .. } => {
            calls_outside_tail(left, name, false) || calls_outside_tail(right, name, false)
        }
        K::Select { target, .. } => calls_outside_tail(target, name, false),
        K::As { value, .. } | K::Is { value, .. } => calls_outside_tail(value, name, false),
        K::Metadata { value, metadata } => {
            calls_outside_tail(value, name, false) || calls_outside_tail(metadata, name, false)
        }
        K::Update { target, cases } => {
            calls_outside_tail(target, name, false)
                || cases
                    .iter()
                    .any(|case| calls_outside_tail(&case.value, name, false))
        }
        _ => false,
    }
}

/// The names a builtin module exports: its functions and constants, and
/// its types. Empty for a module that is not built in.
pub fn builtin_module_exports(module: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut values = crate::registry::registry().module_names(module);
    values.extend(
        builtin_module_constants(module)
            .into_iter()
            .map(|(name, _)| name),
    );
    let types = builtin_module_types(module)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    (values, types)
}

/// Values that builtin modules export besides functions.
fn builtin_module_constants(module: &str) -> Vec<(&'static str, Value)> {
    crate::registry::registry()
        .module_constants(module)
        .map(|constant| (constant.name, (constant.value)()))
        .collect()
}

/// Whether no overload of `builtin` returns a function.
pub fn never_returns_function(builtin: &crate::Builtin) -> bool {
    let signatures = builtin.signatures();
    !signatures.is_empty()
        && signatures.iter().all(|signature| {
            crate::check::types::members(&signature.result)
                .iter()
                .all(|member| {
                    !matches!(
                        &*member.resolved(),
                        Type::Function(_) | Type::Any | Type::Parameter(_)
                    )
                })
        })
}

/// Whether `expr` is never a function, whatever its operands are.
pub fn never_a_function(expr: &tree::Expr) -> bool {
    match &expr.kind {
        tree::ExprKind::Null
        | tree::ExprKind::Bool(_)
        | tree::ExprKind::Number(_)
        | tree::ExprKind::String(_)
        | tree::ExprKind::Temporal(_)
        | tree::ExprKind::Regex(_)
        | tree::ExprKind::Array(_)
        | tree::ExprKind::Object(_)
        | tree::ExprKind::Unary { .. }
        | tree::ExprKind::As { .. }
        | tree::ExprKind::Is { .. } => true,
        tree::ExprKind::Binary { op, .. } => !matches!(op, tree::BinaryOp::Default),
        tree::ExprKind::Group(inner) => never_a_function(inner),
        _ => false,
    }
}

/// The most bytes of text or binary data two constant operands may hold
/// for the compiler to fold them (see `Compiler::fold`).
pub(crate) const FOLD_MAX_BYTES: usize = 1 << 20;

/// What folding a constant may copy: the bytes of a string or binary, a
/// fixed cost for anything else.
fn fold_size(value: &Value) -> usize {
    match value.plain() {
        Value::String(text) | Value::Uri(text) => text.len(),
        Value::Binary(bytes) => bytes.len(),
        Value::Key(key) => key.name.len(),
        _ => 16,
    }
}

pub(crate) fn constant_value(expr: &tree::Expr) -> Option<Value> {
    match &expr.kind {
        tree::ExprKind::Null => Some(Value::Null),
        tree::ExprKind::Bool(value) => Some(Value::Bool(*value)),
        tree::ExprKind::Number(text) => Number::parse(text).map(Value::Number),
        tree::ExprKind::String(parts) => {
            let mut text = String::new();
            for part in parts {
                match part {
                    tree::StringPart::Text(part) => text.push_str(part),
                    tree::StringPart::Interpolation(_) => return None,
                }
            }
            Some(Value::string(text))
        }
        tree::ExprKind::Unary {
            op: tree::UnaryOp::Neg,
            operand,
        } => match &constant_value(operand)? {
            Value::Number(number) => Some(Value::Number(number.neg())),
            _ => None,
        },
        tree::ExprKind::Array(items) => items
            .iter()
            .map(|item| match item {
                tree::ArrayItem::Value(value) => constant_value(value),
                tree::ArrayItem::Conditional { .. } => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(Value::array),
        tree::ExprKind::Object(members) => members
            .iter()
            .map(|member| match member {
                tree::ObjectMember::Field {
                    key,
                    value,
                    condition: None,
                } if key.attributes.is_empty() && key.namespace.is_none() => match &key.name {
                    tree::KeyName::Static(name) => {
                        Some((lina_value::Key::new(name.as_str()), constant_value(value)?))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|entries| Value::Object(lina_value::Object::from_entries(entries))),
        tree::ExprKind::Temporal(text) => crate::coerce::parse_temporal_literal(text),
        _ => None,
    }
}

/// Types that builtin modules export, such as `lina::module::Mime::MimeType`.
pub(crate) fn builtin_module_types(module: &str) -> Vec<(&'static str, Type)> {
    let field = |name: &str, value: Type| FieldType {
        name: Some(name.into()),
        optional: false,
        repeated: false,
        value,
        namespace: None,
        attributes: Vec::new(),
    };
    match module {
        "lina::module::Mime" => vec![(
            "MimeType",
            Type::Named {
                name: "MimeType".into(),
                target: Box::new(Type::Object(ObjectType {
                    fields: vec![
                        field("type", Type::String),
                        field("subtype", Type::String),
                        // `toString` and `isHandledBy` take a media type
                        // without parameters as one with none.
                        FieldType {
                            optional: true,
                            ..field(
                                "parameters",
                                Type::Object(ObjectType {
                                    fields: vec![FieldType {
                                        name: None,
                                        optional: true,
                                        repeated: false,
                                        value: Type::String,
                                        namespace: None,
                                        attributes: Vec::new(),
                                    }]
                                    .into(),
                                    closed: false,
                                    ordered: false,
                                }),
                            )
                        },
                    ]
                    .into(),
                    closed: false,
                    ordered: false,
                })),
            },
        )],
        _ => Vec::new(),
    }
}

/// The builtin type names.
pub(crate) fn builtin_type(name: &str) -> Option<Type> {
    Some(match name {
        "Any" => Type::Any,
        "Nothing" => Type::Nothing,
        "Null" => Type::Null,
        "Boolean" => Type::Boolean,
        "Number" => Type::Number,
        "String" => Type::String,
        "Key" => Type::Key,
        "Object" => Type::Object(ObjectType::default()),
        "Array" => Type::Array(Box::new(Type::Any)),
        "Date" => Type::Date,
        "Time" => Type::Time,
        "LocalTime" => Type::LocalTime,
        "DateTime" => Type::DateTime,
        "LocalDateTime" => Type::LocalDateTime,
        "TimeZone" => Type::TimeZone,
        "Period" => Type::Period,
        "Binary" => Type::Binary,
        "Regex" => Type::Regex,
        "Range" => Type::Range,
        "Namespace" => Type::Namespace,
        "Uri" => Type::Uri,
        "Type" => Type::Type(Box::new(Type::Any)),
        // Any function; `(A) -> B` also gives the number of parameters.
        "Function" => Type::Function(FunctionType {
            params: Vec::new(),
            result: None,
        }),
        "SimpleType" => Type::Union(vec![
            Type::String,
            Type::Boolean,
            Type::Number,
            Type::DateTime,
            Type::LocalDateTime,
            Type::Date,
            Type::LocalTime,
            Type::Time,
            Type::TimeZone,
            Type::Period,
        ]),
        "CData" => Type::Named {
            name: "CData".into(),
            target: Box::new(Type::String),
        },
        "Dictionary" => dictionary_type(Type::Any),
        _ => return None,
    })
}

/// `Dictionary<T>` of `lina::Core`, `{ _?: T }`: objects whose values are
/// all `T`.
fn dictionary_type(value: Type) -> Type {
    Type::Named {
        name: "Dictionary".into(),
        target: Box::new(Type::Object(ObjectType {
            fields: vec![lina_value::FieldType {
                name: None,
                optional: true,
                repeated: false,
                value,
                namespace: None,
                attributes: Vec::new(),
            }]
            .into(),
            closed: false,
            ordered: false,
        })),
    }
}

impl ModuleCompiler<'_, '_> {
    /// The declared signatures of a function of another module, for the
    /// checker.
    fn module_fun_info(&self, module: ModuleIdx, index: u32) -> crate::check::NameInfo {
        let Some(function) = self
            .builder
            .modules
            .get(module as usize)
            .and_then(|entry| entry.0.0.functions.get(index as usize))
        else {
            return crate::check::NameInfo::Other;
        };
        let signatures: Vec<lina_value::FunctionType> = function
            .overloads
            .iter()
            .map(|overload| signature(overload))
            .collect();
        crate::check::NameInfo::ModuleFun(signatures.into())
    }

    /// A variable of another module: a function when it is bound to a
    /// lambda without a declared type (`export var twice = (n) -> n * 2`),
    /// so calls of it are checked as calls of a function.
    fn module_var_info(&self, module: ModuleIdx, slot: u32) -> crate::check::NameInfo {
        let global = self
            .builder
            .modules
            .get(module as usize)
            .and_then(|entry| entry.0.0.globals.get(slot as usize));
        match global.map(|global| &global.kind) {
            Some(GlobalKind::Var(template)) if template.ret.is_none() => match &template.body {
                Node::Lambda { template, .. } => {
                    crate::check::NameInfo::ModuleFun(vec![signature(template)].into())
                }
                _ => crate::check::NameInfo::Other,
            },
            _ => crate::check::NameInfo::Other,
        }
    }
}

impl crate::check::Resolver for ModuleCompiler<'_, '_> {
    fn resolve_global(&self, name: &str, block: Option<Span>) -> crate::check::NameInfo {
        use crate::check::NameInfo;
        if self.global_vars.contains_key(name) {
            return NameInfo::GlobalVar;
        }
        if self.global_funs.contains_key(name) {
            return NameInfo::GlobalFun;
        }
        if self.input_globals.contains_key(name) {
            return NameInfo::Input(self.input_types.get(name).cloned());
        }
        let imported = match block.and_then(|block| self.block_imports.get(&block)) {
            Some((imported, _)) => imported,
            None => &self.imported,
        };
        if let Some(imported) = imported.get(name) {
            return match imported {
                Imported::Builtin(id) => NameInfo::Builtin(*id),
                Imported::Const(value) => NameInfo::Const(value.clone()),
                Imported::ModuleFn(module, index) => self.module_fun_info(*module, *index),
                Imported::ModuleVar(module, slot) => self.module_var_info(*module, *slot),
            };
        }
        if let Some(id) = registry().lookup(CORE, name) {
            return NameInfo::Builtin(id);
        }
        if let Some(id) = crate::stdlib::prelude::prelude_lookup(name) {
            return NameInfo::Builtin(id);
        }
        if let Some(ty) = self.named_type(name) {
            return NameInfo::TypeValue(ty);
        }
        if self.namespaces.contains_key(name) {
            return NameInfo::Namespace;
        }
        NameInfo::Input(None)
    }

    fn resolve_qualified(
        &self,
        path: &[tree::Ident],
        block: Option<Span>,
    ) -> crate::check::NameInfo {
        use crate::check::NameInfo;
        let Some((last, prefix)) = path.split_last() else {
            return NameInfo::Other;
        };
        let prefix_name = prefix
            .iter()
            .map(|ident| ident.name.as_str())
            .collect::<Vec<_>>()
            .join("::");
        let aliases = match block.and_then(|block| self.block_imports.get(&block)) {
            Some((_, aliases)) => aliases,
            None => &self.module_aliases,
        };
        let reference = match aliases.get(&prefix_name) {
            Some(reference) => reference.clone(),
            None => {
                let module_path = tree::ModulePath {
                    segments: prefix.iter().map(|ident| ident.name.clone()).collect(),
                    is_file: false,
                    span: Span::default(),
                };
                let builtin_module = registry()
                    .modules()
                    .into_iter()
                    .find(|module| *module == module_path.display());
                ModuleRef {
                    builtin_module,
                    user_module: None,
                }
            }
        };
        match self.lookup_in_module(&reference, &last.name) {
            Some(LookedUp::Value(Imported::Builtin(id))) => NameInfo::Builtin(id),
            Some(LookedUp::Value(Imported::Const(value))) => NameInfo::Const(value),
            Some(LookedUp::Type(ty)) => NameInfo::TypeValue(ty),
            Some(LookedUp::Value(Imported::ModuleFn(module, index))) => {
                self.module_fun_info(module, index)
            }
            Some(LookedUp::Value(Imported::ModuleVar(module, slot))) => {
                self.module_var_info(module, slot)
            }
            _ => NameInfo::Other,
        }
    }

    fn type_of(&self, ty: &tree::TypeExpr) -> Type {
        self.type_cache
            .get(&ty.span)
            .map(|ty| (**ty).clone())
            .unwrap_or(Type::Any)
    }
}

/// The signature of a compiled function, as the checker sees it.
fn signature(template: &Template) -> lina_value::FunctionType {
    lina_value::FunctionType {
        params: template
            .params
            .iter()
            .map(|param| lina_value::ParamType {
                name: Some(param.name.as_ref().into()),
                value: param.ty.as_deref().cloned().unwrap_or(Type::Any),
                optional: param.default.is_some(),
            })
            .collect(),
        result: template.ret.as_deref().map(|ty| Box::new(ty.clone())),
    }
}

/// The static type of a literal scalar as messages write it:
/// `"text"`, `1`, `true`.
fn literal_scalar(expr: &tree::Expr) -> Option<String> {
    match &expr.kind {
        tree::ExprKind::Bool(value) => Some(value.to_string()),
        tree::ExprKind::Number(text) => Some(text.clone()),
        tree::ExprKind::String(parts) => match &parts[..] {
            [] => Some("\"\"".to_owned()),
            [tree::StringPart::Text(text)] => Some(format!("\"{text}\"")),
            _ => None,
        },
        _ => None,
    }
}

/// A copy of a capture's source. A capture reads a variable or a function
/// of an enclosing scope, so its source is one of these nodes
/// (`ModuleCompiler::resolve_scoped`).
fn capture_source(node: &Node) -> Node {
    match node {
        Node::Local(slot) => Node::Local(*slot),
        Node::Capture(index) => Node::Capture(*index),
        Node::GroupFn(index) => Node::GroupFn(*index),
        Node::LocalGroupFn { slot, index } => Node::LocalGroupFn {
            slot: *slot,
            index: *index,
        },
        other => unreachable!("a capture reads a variable, not {other:?}"),
    }
}

#[cfg(test)]
mod graph_tests {
    use super::{alias_cycles, postorder};

    #[test]
    fn alias_components_match_mutual_reachability() {
        // Every directed graph with up to four vertices, including
        // self-loops, branches and components connected by one-way edges.
        for n in 1..=4 {
            for mask in 0..(1_u32 << (n * n)) {
                let edges: Vec<Vec<usize>> = (0..n)
                    .map(|i| (0..n).filter(|&j| mask & (1 << (i * n + j)) != 0).collect())
                    .collect();
                let mut reachable = [[false; 4]; 4];
                for (i, row) in edges.iter().enumerate() {
                    for &j in row {
                        reachable[i][j] = true;
                    }
                }
                for k in 0..n {
                    for i in 0..n {
                        for j in 0..n {
                            reachable[i][j] |= reachable[i][k] && reachable[k][j];
                        }
                    }
                }
                let components = alias_cycles(&edges);
                for (i, row) in reachable.iter().enumerate().take(n) {
                    for (j, other) in reachable.iter().enumerate().take(n) {
                        assert_eq!(
                            components.iter().any(|c| c.contains(&i) && c.contains(&j)),
                            row[j] && other[i],
                            "{i} and {j} in {edges:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dependencies_keep_source_order_for_siblings_and_avoid_recursive_stack_growth() {
        assert_eq!(
            postorder(&[vec![1, 2], vec![2, 3], vec![], vec![], vec![0]]),
            [2, 3, 1, 0, 4]
        );
        let mut chain: Vec<_> = (1..=30_000).map(|i| vec![i]).collect();
        chain.push(Vec::new());
        assert!(postorder(&chain).into_iter().eq((0..chain.len()).rev()));
        assert!(alias_cycles(&chain).is_empty());
    }
}
