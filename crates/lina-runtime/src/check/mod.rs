//! Static type checking of Lina's syntax tree.
//!
//! The compiler runs the checker on every module it compiles. Type errors in
//! typed code (code whose types come from declared types) are compile
//! errors; the others are warnings, which a host reads with
//! [`crate::Program::warnings`].

pub(crate) mod infer;
pub mod record;
pub mod signature;
pub mod types;

use std::sync::Arc;

use lina_tree as tree;
use lina_tree::Span;
use lina_value::{Type, Value};

use crate::registry::BuiltinId;

/// Something the checker found.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    /// The types involved come from declarations.
    pub typed: bool,
}

/// What a name refers to outside the local scopes the checker tracks.
#[derive(Clone, Debug)]
pub(crate) enum NameInfo {
    Builtin(BuiltinId),
    GlobalVar,
    GlobalFun,
    /// An input, with its declared type.
    Input(Option<Arc<Type>>),
    Const(Value),
    TypeValue(Arc<Type>),
    Namespace,
    /// A function of another module, with the signatures of its overloads.
    ModuleFun(Arc<[lina_value::FunctionType]>),
    /// Something the checker knows nothing about, such as a variable of
    /// another module.
    Other,
}

/// The compiler's view of a module, as the checker needs it.
pub(crate) trait Resolver {
    /// A name that is not a local of the code being checked; `block` is the
    /// body of the innermost `do` block that imports, whose imports win.
    fn resolve_global(&self, name: &str, block: Option<tree::Span>) -> NameInfo;
    fn resolve_qualified(&self, path: &[tree::Ident], block: Option<tree::Span>) -> NameInfo;
    /// The compiled type of a type expression of the module; `Any` when the
    /// compiler did not compile it.
    fn type_of(&self, ty: &tree::TypeExpr) -> Type;
}

/// Checks a module and returns what the checker found.
pub(crate) fn check_module(module: &tree::Module, resolver: &dyn Resolver) -> Vec<Diagnostic> {
    let mut checker = infer::Checker::new(module, resolver);
    checker.check();
    checker.diagnostics
}

#[cfg(test)]
mod tests;
