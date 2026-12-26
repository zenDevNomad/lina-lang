//! The Lina runtime: compiles a syntax tree into a [`Program`] and runs
//! it.
//!
//! A `Program` is immutable and `Send + Sync`: compile once, run many
//! times from any thread. Each run gets its own [`RunOptions`] with limits,
//! a fixed clock, a cancellation flag and the host's capabilities.

#![deny(clippy::unwrap_used, clippy::expect_used)]
// Overflow and out-of-bounds panics are denied too. Modules where most
// arithmetic is on lengths and offsets the code just computed allow them
// with their reason at the top of the module.
#![deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing
    )
)]

mod accumulate;
pub mod check;
mod coerce;
mod compile;
pub mod contract;
pub mod cost;
mod ctx;
mod error;
mod eval;
pub mod grow;
mod inputs;
pub mod levels;
mod lookup;
pub mod memory;
pub mod message;
mod node;
mod ops;
pub mod patterns;
pub mod probe;
mod registry;
mod select;
pub mod serial;
pub mod source;
pub mod stdlib;
pub mod stream;
mod typecheck;
mod update;

pub use coerce::{FormatOptions, describe, set_value_printer, to_string};
pub use compile::{
    CompileOptions, DOLLAR_HELP, DirectiveCheck, InputShape, InputSpec, LoadError, ModuleLoader,
    NoModules, OutputSpec, Program, builtin_module_exports, compile, compile_timed,
    never_a_function, never_returns_function,
};
pub use ctx::Privilege;
pub use ctx::{
    Host, Limits, LogLevel, NoHost, ReaderInput, RunOptions, ScriptFailure, ScriptLog,
    ScriptOutcome, ScriptRequest, ScriptValue, Watch,
};
pub use error::{CompileError, ErrorKind, Result, RuntimeError, TraceFrame, kind};
pub use eval::{Interp, expected, number_arg, string_arg};
pub use inputs::{ConformError, InputSource};
pub use memory::{
    AllocationCount, MemoryLimit, RunScope, allocation_count, set_allocation_counter,
};
pub use registry::{
    Builtin, BuiltinFn, CORE, Constant, Effects, Example, NativeClosure, NativeFn, NullPolicy,
    Registry, RegistryBuilder, Streaming, registry,
};
pub use stdlib::prelude::PRELUDE as LINA_PRELUDE;
pub use stdlib::prelude::is_lina_module;
pub use typecheck::conforms;

pub use lina_value::Value;

/// Runs a compiled program with the given inputs (`payload`, `vars`, …).
pub fn run(program: &Program, inputs: &dyn InputSource, options: &RunOptions) -> Result<Value> {
    let _scope = run_scope(inputs, options);
    let mut interp = eval::Interp::new(program, options, inputs);
    // The header's variables are evaluated, in order, before the
    // body: a failing one fails the script even under `try` or `default`.
    interp.force_main_vars()?;
    interp.run_main()
}

/// The scope of a run on this thread ([`Watch::scope`]), entered by every
/// run, also one a host starts without the `lina` crate: walks over values
/// stop at the run's deadline and cancellation only inside it
/// ([`lina_value::WalkBudget`]). It nests in a scope the host entered.
fn run_scope(inputs: &dyn InputSource, options: &RunOptions) -> RunScope {
    Watch::new(options).until(inputs.deadline()).scope()
}

/// What one run did, from the interpreter's own counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvalStats {
    /// Evaluation steps: function calls and items processed by builtins,
    /// the quantity [`Limits::max_steps`] bounds.
    pub steps: u64,
    /// The deepest nesting of function calls reached, the quantity
    /// [`Limits::max_call_depth`] bounds.
    pub peak_depth: usize,
}

impl ScriptRequest<'_> {
    /// Evaluate a compiled script with the caller's counters and function
    /// bindings. The returned counters include failed calls.
    pub fn evaluate(
        &mut self,
        program: std::sync::Arc<Program>,
        inputs: std::sync::Arc<dyn InputSource + Send>,
        options: &RunOptions,
    ) -> (Result<Value>, EvalStats) {
        let _scope = run_scope(&*inputs, options);
        let mut interp = eval::Interp::new(&program, options, &*inputs).counting_from(self.counted);
        interp.origin = std::sync::Arc::new(eval::ScriptOrigin::Evaluated {
            program: program.clone(),
            inputs: inputs.clone(),
        });
        let result = interp.evaluate(&mut self.scope, self.write_output);
        (result, interp.stats())
    }
}

/// Runs as [`run`] does and stores what the run did in `stats`, also when
/// it fails.
pub fn run_with_stats(
    program: &Program,
    inputs: &dyn InputSource,
    options: &RunOptions,
    stats: &mut EvalStats,
) -> Result<Value> {
    let _scope = run_scope(inputs, options);
    let mut interp = eval::Interp::new(program, options, inputs);
    let result = interp.force_main_vars().and_then(|()| interp.run_main());
    *stats = interp.stats();
    result
}

#[cfg(test)]
mod tests;
