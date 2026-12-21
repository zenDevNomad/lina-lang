//! Recording the types the checker infers, for editors: hover, member
//! completion and inlay hints read the static type of an expression by its
//! span.
//!
//! Recording is off unless [`record_types`] runs; then every checker run on
//! the current thread notes the type of each expression it infers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lina_tree as tree;
use lina_tree::Span;
use lina_value::Type;

/// The types one checker run inferred for the expressions of one module.
#[derive(Clone, Debug)]
pub struct InferredTypes {
    /// The span of the module, `0..len` of its source.
    pub module_span: Span,
    /// The static type of each expression, by span. Where expressions share
    /// a span, the outermost wins.
    pub exprs: HashMap<Span, Type>,
    /// The declared types that `Type::Reference`s in `exprs` point to, kept
    /// alive so the references still resolve once the program is gone.
    keep_alive: Vec<Arc<Type>>,
}

impl InferredTypes {
    /// The type of the expression with exactly this span.
    pub fn at(&self, span: Span) -> Option<&Type> {
        self.exprs.get(&span)
    }
}

struct Run {
    module: usize,
    types: InferredTypes,
    seen: HashSet<usize>,
}

thread_local! {
    static RECORDING: RefCell<Option<Vec<Run>>> = const { RefCell::new(None) };
}

/// Runs `f`, which compiles one or more modules, and returns what it
/// returned with the types the checker inferred in each module it checked,
/// in the order they were checked. The main module of a compilation is
/// checked last, after the modules it imports.
pub fn record_types<T>(f: impl FnOnce() -> T) -> (T, Vec<InferredTypes>) {
    /// Puts the outer recording back, also when `f` panics: a thread that
    /// goes on (a pool's worker) must not keep recording every check.
    struct Restore(Option<Vec<Run>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let outer = self.0.take();
            let _ = RECORDING.try_with(|recording| *recording.borrow_mut() = outer);
        }
    }
    let restore = Restore(RECORDING.with(|recording| recording.borrow_mut().replace(Vec::new())));
    let value = f();
    let runs = RECORDING.with(|recording| recording.borrow_mut().take().unwrap_or_default());
    drop(restore);
    (value, runs.into_iter().map(|run| run.types).collect())
}

/// Notes the type of an expression of `module`; `quiet` checks (types
/// computed a second time) do not replace a type already noted.
pub(crate) fn note(module: &tree::Module, span: Span, ty: &Type, quiet: bool) {
    RECORDING.with(|recording| {
        let mut recording = recording.borrow_mut();
        let Some(runs) = recording.as_mut() else {
            return;
        };
        let key = std::ptr::from_ref(module) as usize;
        if runs.last().is_none_or(|run| run.module != key) {
            runs.push(Run {
                module: key,
                types: InferredTypes {
                    module_span: module.span,
                    exprs: HashMap::new(),
                    keep_alive: Vec::new(),
                },
                seen: HashSet::new(),
            });
        }
        let Some(run) = runs.last_mut() else {
            return;
        };
        if quiet && run.types.exprs.contains_key(&span) {
            return;
        }
        keep_references(ty, run, 0);
        run.types.exprs.insert(span, ty.clone());
    });
}

/// Keeps the targets of the references in `ty` alive, once each.
fn keep_references(ty: &Type, run: &mut Run, depth: usize) {
    if depth > 32 {
        return;
    }
    let walk = |inner: &Type, run: &mut Run| keep_references(inner, run, depth.saturating_add(1));
    match ty {
        Type::Reference(reference) => {
            let Some(target) = reference.target() else {
                return;
            };
            if run.seen.insert(Arc::as_ptr(&target) as usize) {
                run.types.keep_alive.push(Arc::clone(&target));
                keep_references(&target, run, 0);
            }
        }
        Type::Object(object) => {
            for field in object.fields.iter() {
                walk(&field.value, run);
                for attribute in &field.attributes {
                    walk(&attribute.value, run);
                }
            }
        }
        Type::Array(item) | Type::Type(item) => walk(item, run),
        Type::Named { target, .. } => walk(target, run),
        Type::WithMetadata { ty, .. } => walk(ty, run),
        Type::Union(members) | Type::Intersection(members) => {
            for member in members {
                walk(member, run);
            }
        }
        Type::Function(function) => {
            for param in &function.params {
                walk(&param.value, run);
            }
            if let Some(result) = &function.result {
                walk(result, run);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_recording_ends_the_recording() {
        let panicked = std::panic::catch_unwind(|| record_types(|| panic!("a check failed")));
        assert!(panicked.is_err());
        assert!(RECORDING.with(|recording| recording.borrow().is_none()));
        // Nested recordings still nest.
        let ((), outer) = record_types(|| {
            let ((), inner) = record_types(|| ());
            assert!(inner.is_empty());
            assert!(RECORDING.with(|recording| recording.borrow().is_some()));
        });
        assert!(outer.is_empty());
        assert!(RECORDING.with(|recording| recording.borrow().is_none()));
    }
}
