//! The one registry of builtin functions and module constants.
//!
//! Every builtin is declared once, with its module, its arity, a
//! signature and documentation for tooling, its effects, how it streams,
//! how it takes `null`, an example, and its implementation. The compiler,
//! the evaluator, the stream planner, the LSP and the
//! reference documentation all read this registry, so adding a builtin
//! touches one place.

use std::collections::HashMap;
use std::sync::OnceLock;

use lina_tree::Span;
use lina_value::{Callable, Function, Value};

use crate::check::signature::Signature;
use crate::error::Result;
use crate::eval::Interp;

/// A builtin implementation. It receives evaluated arguments; it reports
/// errors without a span, and the evaluator attaches the call's span.
pub type BuiltinFn = fn(&mut Interp<'_>, &[Value], Span) -> Result<Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuiltinId(pub(crate) u32);

pub struct Builtin {
    pub name: &'static str,
    /// `lina::Core`, `lina::core::Strings`, …
    pub module: &'static str,
    pub min_args: usize,
    pub max_args: usize,
    /// The overloads, one per line, for hover and documentation:
    /// `upper(text: String): String`.
    pub signature: &'static str,
    pub doc: &'static str,
    pub imp: BuiltinFn,
    /// What the builtin does besides computing its result from its
    /// arguments; [`Effects::NONE`] for a pure function.
    pub effects: Effects,
    /// Whether the stream planner can run the builtin record by record.
    pub streaming: Streaming,
    /// A call that shows what the builtin does, with its result.
    pub example: Option<Example>,
    /// How the builtin takes a `null` first argument, when it says so
    /// itself rather than through its signature (see [`Builtin::null_policy`]).
    pub(crate) declared_nulls: Option<NullPolicy>,
    /// The overloads of `signature`, parsed when first needed.
    pub(crate) overloads: OnceLock<Vec<Signature>>,
    /// See [`Builtin::callback_params`].
    callback_params: OnceLock<Vec<Option<usize>>>,
}

/// What a builtin does besides computing its result, as a set of flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Effects(u8);

impl Effects {
    /// A pure function: the same arguments always give the same result.
    pub const NONE: Effects = Effects(0);
    /// Reads the clock (`now`, `Timer` functions).
    pub const CLOCK: Effects = Effects(1);
    /// Draws random numbers (`random`, `uuid`).
    pub const RANDOM: Effects = Effects(1 << 1);
    /// Asks the host: properties, environment variables, URLs, flows,
    /// other scripts.
    pub const HOST: Effects = Effects(1 << 2);
    /// Writes to the host's log.
    pub const LOG: Effects = Effects(1 << 3);
    /// Blocks the run for a while (`wait`).
    pub const WAIT: Effects = Effects(1 << 4);

    pub fn contains(self, other: Effects) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_pure(self) -> bool {
        self == Effects::NONE
    }

    /// The names of the flags, for documentation: `clock`, `random`,
    /// `host`, `log`, `wait`.
    pub fn names(self) -> Vec<&'static str> {
        [
            (Effects::CLOCK, "clock"),
            (Effects::RANDOM, "random"),
            (Effects::HOST, "host"),
            (Effects::LOG, "log"),
            (Effects::WAIT, "wait"),
        ]
        .into_iter()
        .filter(|(flag, _)| self.contains(*flag))
        .map(|(_, name)| name)
        .collect()
    }
}

impl std::ops::BitOr for Effects {
    type Output = Effects;

    fn bitor(self, other: Effects) -> Effects {
        Effects(self.0 | other.0)
    }
}

/// How a builtin can run over a streamed collection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Streaming {
    /// Only over a whole value.
    #[default]
    No,
    /// As a stage: each item in, any number of items out (`map`, `filter`).
    Stage(crate::stream::StageKind),
    /// As the end of a pipeline that folds the items into one value (`sum`).
    Fold(crate::stream::FoldKind),
}

/// How a builtin takes `null` as its first argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NullPolicy {
    /// Returns `null`: `upper(null)` is `null`.
    Propagates,
    /// Takes `null` as a value like any other: `isEmpty(null)` is `true`.
    Accepts,
    /// Fails: `sqrt(null)` is an error, which `default` catches.
    Fails,
    /// Takes no arguments.
    NoArguments,
}

impl NullPolicy {
    pub fn name(self) -> &'static str {
        match self {
            NullPolicy::Propagates => "propagates",
            NullPolicy::Accepts => "accepts",
            NullPolicy::Fails => "fails",
            NullPolicy::NoArguments => "none",
        }
    }
}

/// An example call of a builtin and its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    /// A Lina expression; functions outside `lina::Core` are called
    /// qualified (`Strings::camelize("order_id")`).
    pub code: &'static str,
    /// The result as `output application/lina` prints it on one line, or
    /// `None` for a builtin whose result depends on its effects.
    pub result: Option<&'static str>,
}

impl Builtin {
    /// The machine-readable overloads of the signature text, as the type
    /// checker uses them.
    pub fn signatures(&self) -> &[Signature] {
        self.overloads
            .get_or_init(|| crate::check::signature::parse_signatures(self.signature, self.module))
    }

    /// For each parameter, the number of parameters of the function it
    /// takes, when every overload with that parameter declares a function
    /// type for it (the largest, if they differ); `None` for a parameter
    /// that takes other values too.
    pub(crate) fn callback_params(&self) -> &[Option<usize>] {
        self.callback_params.get_or_init(|| {
            let signatures = self.signatures();
            let count = signatures
                .iter()
                .map(|signature| signature.params.len())
                .max()
                .unwrap_or(0);
            (0..count)
                .map(|position| {
                    let mut most: Option<usize> = None;
                    for signature in signatures {
                        let Some(param) = signature.params.get(position) else {
                            continue;
                        };
                        match &*param.ty.resolved() {
                            lina_value::Type::Function(function) => {
                                most = Some(most.unwrap_or(0).max(function.params.len()));
                            }
                            _ => return None,
                        }
                    }
                    most
                })
                .collect()
        })
    }

    pub fn is_pure(&self) -> bool {
        self.effects.is_pure()
    }

    /// How the builtin takes `null` as its first argument. A builtin that
    /// does not declare it follows its signature: an overload for a
    /// `Null` first argument that returns `Null` propagates it, one that
    /// returns something else accepts it, and so does a first parameter
    /// of type `Any`; otherwise `null` fails.
    pub fn null_policy(&self) -> NullPolicy {
        if let Some(policy) = self.declared_nulls {
            return policy;
        }
        if self.max_args == 0 {
            return NullPolicy::NoArguments;
        }
        use crate::check::types;
        let mut accepts = false;
        for signature in self.signatures() {
            let Some(first) = signature.params.first() else {
                continue;
            };
            let explicit = types::members(&first.ty).iter().any(types::is_null);
            if explicit {
                return if types::is_null(&signature.result) {
                    NullPolicy::Propagates
                } else {
                    NullPolicy::Accepts
                };
            }
            accepts |= types::accepts_null(&first.ty);
        }
        if accepts {
            NullPolicy::Accepts
        } else {
            NullPolicy::Fails
        }
    }

    /// A declaration such as `take(array: Null, n: Any): Null` needs no
    /// further argument checks. A typed callback or count still needs its
    /// normal validation even when the first argument is null.
    pub(crate) fn returns_null_for_any_tail(&self, arity: usize) -> bool {
        use lina_value::Type;
        self.signatures().iter().any(|sig| {
            let Some((first, rest)) = sig.params.split_first() else {
                return false;
            };
            !rest.is_empty()
                && (sig.required()..=sig.params.len()).contains(&arity)
                && matches!(first.ty, Type::Null)
                && matches!(sig.result, Type::Null)
                && rest.iter().all(|param| matches!(param.ty, Type::Any))
        })
    }

    /// Declares the builtin's effects.
    pub(crate) fn effects(&mut self, effects: Effects) -> &mut Builtin {
        self.effects = effects;
        self
    }

    /// Declares how the builtin streams.
    pub(crate) fn streams(&mut self, streaming: Streaming) -> &mut Builtin {
        self.streaming = streaming;
        self
    }

    /// Declares how the builtin takes `null` where its signature does not
    /// say it (see [`Builtin::null_policy`]).
    pub(crate) fn nulls(&mut self, policy: NullPolicy) -> &mut Builtin {
        self.declared_nulls = Some(policy);
        self
    }

    /// Adds an example and its result.
    pub(crate) fn example(&mut self, code: &'static str, result: &'static str) -> &mut Builtin {
        self.example = Some(Example {
            code,
            result: Some(result),
        });
        self
    }

    /// Adds an example whose result depends on the builtin's effects.
    pub(crate) fn example_call(&mut self, code: &'static str) -> &mut Builtin {
        self.example = Some(Example { code, result: None });
        self
    }
}

impl std::fmt::Debug for Builtin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}::{}", self.module, self.name)
    }
}

/// A value a builtin module exports besides its functions (`Math::PI`).
pub struct Constant {
    pub name: &'static str,
    pub module: &'static str,
    /// The type, for hover and documentation: `Number`.
    pub ty: &'static str,
    pub doc: &'static str,
    pub value: fn() -> Value,
    /// An expression that uses the constant, with its result.
    pub example: Option<Example>,
}

impl Constant {
    /// Adds an example and its result.
    pub(crate) fn example(&mut self, code: &'static str, result: &'static str) -> &mut Constant {
        self.example = Some(Example {
            code,
            result: Some(result),
        });
        self
    }
}

impl std::fmt::Debug for Constant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}::{}", self.module, self.name)
    }
}

/// The module whose functions are visible without an import.
pub const CORE: &str = "lina::Core";

pub struct Registry {
    builtins: Vec<Builtin>,
    modules: HashMap<&'static str, HashMap<&'static str, BuiltinId>>,
    constants: Vec<Constant>,
}

impl Registry {
    // Ids come only from this registry, which never removes a builtin.
    #[allow(clippy::indexing_slicing)]
    pub fn get(&self, id: BuiltinId) -> &Builtin {
        &self.builtins[id.0 as usize]
    }

    pub fn lookup(&self, module: &str, name: &str) -> Option<BuiltinId> {
        self.modules.get(module)?.get(name).copied()
    }

    pub fn has_module(&self, module: &str) -> bool {
        self.modules.contains_key(module)
    }

    pub fn module_names(&self, module: &str) -> Vec<&'static str> {
        let mut names: Vec<_> = self
            .modules
            .get(module)
            .map(|names| names.keys().copied().collect())
            .unwrap_or_default();
        names.sort_unstable();
        names
    }

    pub fn modules(&self) -> Vec<&'static str> {
        let mut modules: Vec<_> = self.modules.keys().copied().collect();
        modules.sort_unstable();
        modules
    }

    pub fn iter(&self) -> impl Iterator<Item = &Builtin> {
        self.builtins.iter()
    }

    /// The module constants, in declaration order.
    pub fn constants(&self) -> impl Iterator<Item = &Constant> {
        self.constants.iter()
    }

    /// The constants of `module`, in declaration order.
    pub fn module_constants<'r>(&'r self, module: &'r str) -> impl Iterator<Item = &'r Constant> {
        self.constants
            .iter()
            .filter(move |constant| constant.module == module)
    }

    pub fn function_value(&self, id: BuiltinId) -> Value {
        Value::Function(Function::new(BuiltinValue {
            id,
            name: self.get(id).name,
            min_args: self.get(id).min_args,
            max_args: self.get(id).max_args,
        }))
    }
}

#[derive(Default)]
pub struct RegistryBuilder {
    builtins: Vec<Builtin>,
    constants: Vec<Constant>,
}

impl RegistryBuilder {
    /// Declares a builtin. The result declares the rest: its effects, how
    /// it streams, how it takes `null` and its example.
    #[allow(clippy::too_many_arguments)]
    pub fn func(
        &mut self,
        module: &'static str,
        name: &'static str,
        min_args: usize,
        max_args: usize,
        signature: &'static str,
        doc: &'static str,
        imp: BuiltinFn,
    ) -> &mut Builtin {
        self.builtins.push(Builtin {
            name,
            module,
            min_args,
            max_args,
            signature,
            doc,
            imp,
            effects: Effects::NONE,
            streaming: Streaming::No,
            example: None,
            declared_nulls: None,
            overloads: OnceLock::new(),
            callback_params: OnceLock::new(),
        });
        match self.builtins.last_mut() {
            Some(builtin) => builtin,
            None => unreachable!("a builtin was just pushed"),
        }
    }

    /// Declares a module constant. The result declares its example.
    pub fn constant(
        &mut self,
        module: &'static str,
        name: &'static str,
        ty: &'static str,
        doc: &'static str,
        value: fn() -> Value,
    ) -> &mut Constant {
        self.constants.push(Constant {
            name,
            module,
            ty,
            doc,
            value,
            example: None,
        });
        match self.constants.last_mut() {
            Some(constant) => constant,
            None => unreachable!("a constant was just pushed"),
        }
    }

    /// The builtin `module::name` declared so far, to declare more of it.
    pub(crate) fn get_mut(&mut self, module: &str, name: &str) -> Option<&mut Builtin> {
        self.builtins
            .iter_mut()
            .find(|builtin| builtin.module == module && builtin.name == name)
    }

    fn build(self) -> Registry {
        let mut modules: HashMap<&'static str, HashMap<&'static str, BuiltinId>> = HashMap::new();
        for (index, builtin) in self.builtins.iter().enumerate() {
            let previous = modules
                .entry(builtin.module)
                .or_default()
                .insert(builtin.name, BuiltinId(index as u32));
            debug_assert!(previous.is_none(), "duplicate builtin {builtin:?}");
        }
        Registry {
            builtins: self.builtins,
            modules,
            constants: self.constants,
        }
    }
}

pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut builder = RegistryBuilder::default();
        crate::stdlib::register_all(&mut builder);
        builder.build()
    })
}

/// A builtin used as a value, for example `payload map upper`.
#[derive(Debug)]
pub(crate) struct BuiltinValue {
    pub id: BuiltinId,
    pub name: &'static str,
    pub min_args: usize,
    pub max_args: usize,
}

impl Callable for BuiltinValue {
    fn name(&self) -> Option<&str> {
        Some(self.name)
    }

    fn arity(&self) -> usize {
        self.max_args
    }

    fn min_arity(&self) -> usize {
        self.min_args
    }

    /// The parameters of the builtin's first longest overload, `name:Type`.
    fn printed_params(&self) -> Option<String> {
        let signature = registry()
            .get(self.id)
            .signatures()
            .iter()
            .rev()
            .max_by_key(|signature| signature.params.len())?;
        Some(
            signature
                .params
                .iter()
                .map(|param| format!("{}:{}", param.name, crate::check::types::display(&param.ty)))
                .collect::<Vec<_>>()
                .join(", "),
        )
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn hash_identity(&self, state: &mut dyn std::hash::Hasher) {
        state.write_u32(self.id.0);
    }

    fn same(&self, other: &dyn Callable) -> bool {
        other
            .as_any()
            .downcast_ref::<BuiltinValue>()
            .is_some_and(|other| other.id == self.id)
    }
}

/// A function implemented in Rust that captured values, such as the
/// function `replace` returns for `with` to complete.
pub type NativeFn = fn(&mut Interp<'_>, &[Value], &[Value], Span) -> Result<Value>;

#[derive(Debug)]
pub struct NativeClosure {
    pub name: &'static str,
    pub arity: usize,
    pub captured: Vec<Value>,
    pub imp: NativeFnPtr,
}

/// A wrapper so the function pointer can be debug-printed.
#[derive(Clone, Copy)]
pub struct NativeFnPtr(pub NativeFn);

impl std::fmt::Debug for NativeFnPtr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<native>")
    }
}

impl NativeClosure {
    pub fn value(name: &'static str, arity: usize, captured: Vec<Value>, imp: NativeFn) -> Value {
        Value::Function(Function::new(NativeClosure {
            name,
            arity,
            captured,
            imp: NativeFnPtr(imp),
        }))
    }
}

impl Callable for NativeClosure {
    fn name(&self) -> Option<&str> {
        Some(self.name)
    }

    fn for_each_value_mut(&mut self, f: &mut dyn FnMut(&mut Value)) {
        self.captured.iter_mut().for_each(f);
    }

    fn arity(&self) -> usize {
        self.arity
    }

    /// The function `replace(text, matcher)`, `mask(value, field)` and
    /// `update(value, field)` return, as the Lina writer prints it.
    fn printed_params(&self) -> Option<String> {
        match self.name {
            // `replace(null, ...)` is the null overload: `(f) -> null`.
            "replace" if self.captured.first().is_some_and(Value::is_null) => {
                Some("f:Any".to_owned())
            }
            "replace" => Some("rhs:Function".to_owned()),
            "mask" | "update" => Some("newValueProvider:Function".to_owned()),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls every pure one-argument builtin with `null` and compares
    /// what happens with its null policy.
    #[test]
    fn null_policies_match_what_builtins_do() {
        let mut mismatches = Vec::new();
        for builtin in registry().iter() {
            if !builtin.is_pure() || builtin.min_args != 1 {
                continue;
            }
            let result = crate::stdlib::util::call_builtin(
                builtin.module,
                builtin.name,
                &[Value::Null],
                &crate::RunOptions::default(),
            );
            let policy = builtin.null_policy();
            let fits = match (policy, &result) {
                (NullPolicy::Propagates, Ok(value)) => value.is_null(),
                (NullPolicy::Accepts, Ok(_)) | (NullPolicy::Fails, Err(_)) => true,
                _ => false,
            };
            if !fits {
                mismatches.push(format!("{builtin:?}: {} but {result:?}", policy.name()));
            }
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }

    #[test]
    fn null_shortcut_requires_an_unconstrained_tail_and_matching_arity() {
        let lookup = |module, name| registry().get(registry().lookup(module, name).unwrap());
        let take = lookup("lina::core::Arrays", "take");
        assert!(take.returns_null_for_any_tail(2));
        assert!(!take.returns_null_for_any_tail(1));
        assert!(!lookup(CORE, "map").returns_null_for_any_tail(2));
        assert!(lookup("lina::core::Strings", "leftPad").returns_null_for_any_tail(2));
    }

    #[test]
    fn declarations_reach_the_registry() {
        let lookup = |module, name| registry().get(registry().lookup(module, name).unwrap());
        assert!(lookup(CORE, "upper").is_pure());
        assert!(lookup(CORE, "random").effects.contains(Effects::RANDOM));
        assert_eq!(lookup(CORE, "upper").null_policy(), NullPolicy::Propagates);
        assert_eq!(lookup(CORE, "now").null_policy(), NullPolicy::NoArguments);
        assert_eq!(
            lookup(CORE, "map").streaming,
            Streaming::Stage(crate::stream::StageKind::Map)
        );
        assert_eq!(lookup(CORE, "upper").streaming, Streaming::No);
    }
}
