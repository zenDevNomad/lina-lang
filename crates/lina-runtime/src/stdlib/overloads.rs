//! Diagnostics use the same declarations as the type checker and editor.

use crate::registry::{Builtin, CORE, registry};

pub(super) fn lookup(module: &str, name: &str) -> Option<&'static Builtin> {
    let registry = registry();
    registry.lookup(module, name).map(|id| registry.get(id))
}

/// Operators and selectors can report a call without a module. Prefer core
/// and avoid suggesting one module's parameters for an ambiguous name.
pub(super) fn unqualified(name: &str) -> Option<&'static Builtin> {
    lookup(CORE, name).or_else(|| {
        let mut matches = registry().iter().filter(|builtin| builtin.name == name);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    })
}

/// Keep the order of the declaration. Several generic signatures can
/// collapse to the same list once element types are omitted.
pub(super) fn parameters(builtin: &Builtin) -> Option<String> {
    let mut lists = Vec::new();
    for signature in builtin.signatures() {
        let params = signature
            .params
            .iter()
            .map(|param| {
                let name = param.ty.name();
                if param.optional {
                    format!("{name}?")
                } else {
                    name
                }
            })
            .collect::<Vec<_>>();
        let list = format!("({})", params.join(", "));
        if !lists.contains(&list) {
            lists.push(list);
        }
    }
    (!lists.is_empty()).then(|| lists.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_modules_with_the_same_function_name() {
        assert!(unqualified("divideBy").is_none());
        let arrays = lookup("lina::core::Arrays", "divideBy").unwrap();
        let objects = lookup("lina::core::Objects", "divideBy").unwrap();
        assert_eq!(
            parameters(arrays).as_deref(),
            Some("(Array, Number)\n(Null, Any)")
        );
        assert_eq!(parameters(objects).as_deref(), Some("(Object, Number)"));
    }

    #[test]
    fn reports_optional_parameters_and_callbacks_from_the_registry() {
        let pad = lookup("lina::core::Strings", "leftPad").unwrap();
        assert!(
            parameters(pad)
                .unwrap()
                .contains("(String, Number, String?)")
        );
        assert!(
            parameters(unqualified("map").unwrap())
                .unwrap()
                .contains("(Array, Function)")
        );
    }
}
