//! Analysis: everything compiling a script finds, without running it.
//! `lina analyze` and the language server's Lina path use this.

use std::path::Path;
use std::sync::Arc;

use lina_tree::Span;

use crate::{Engine, Location, parse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// A problem found in a script.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    /// Byte offsets into the analyzed source.
    pub span: Option<Span>,
    pub location: Option<Location>,
    pub help: Option<String>,
}

impl Engine {
    /// Checks a script without running it: syntax, names, imports, external
    /// schemas and types. Returns the errors and the type checker's
    /// warnings of the script itself; a module it imports that has errors
    /// is reported at the import. `path` gives the directory relative
    /// imports and schemas are read from.
    pub fn analyze(&self, source: &str, path: Option<&Path>) -> Vec<Diagnostic> {
        lina_lower::with_stack(|| self.analyze_on_stack(source, path))
    }

    fn analyze_on_stack(&self, source: &str, path: Option<&Path>) -> Vec<Diagnostic> {
        let mut engine = self.clone();
        if let Some(dir) = path.and_then(Path::parent) {
            engine.loader = Arc::new(self.loader.with_base_dir(dir.to_path_buf()));
            engine.base_dir = Some(crate::loader::absolute_dir(dir));
        }
        let mut locations = crate::diagnostic::Locations::new(source);
        let mut at = |span: Span| Some(locations.at(span.start as usize));
        let parsed = parse(source);
        if !parsed.errors.is_empty() {
            return parsed
                .errors
                .into_iter()
                .map(|error| Diagnostic {
                    severity: Severity::Error,
                    code: error.code(),
                    location: at(error.span),
                    span: Some(error.span),
                    message: error.message,
                    help: error.help,
                })
                .collect();
        }
        let mut module = parsed.module;
        if let Err(failure) = engine.resolve_schemas(&mut module) {
            return vec![Diagnostic {
                severity: Severity::Error,
                code: "LC020",
                message: failure.message,
                span: Some(failure.span),
                location: at(failure.span),
                help: None,
            }];
        }
        let mut options = engine.options.clone();
        options.source = Some(Arc::new(lina_runtime::source::SourceText::new(
            source,
            "anonymous",
        )));
        match lina_runtime::compile(&module, &engine.loader.for_compilation(), &options) {
            Err(errors) => errors
                .into_iter()
                .map(|error| match error.import {
                    // An error in another file is reported at the import
                    // that leads to it, with the error itself as the help.
                    Some(import) => Diagnostic {
                        severity: Severity::Error,
                        code: "LC012",
                        location: at(import),
                        span: Some(import),
                        message: format!("the imported module `{}` has errors", error.module),
                        help: Some(format!("error[{}]: {}", error.code, error.message)),
                    },
                    None => Diagnostic {
                        severity: Severity::Error,
                        code: error.code,
                        location: at(error.span),
                        span: Some(error.span),
                        message: error.message,
                        help: error.help,
                    },
                })
                .collect(),
            Ok(program) => program
                .warnings()
                .iter()
                .filter(|warning| warning.module.is_empty() || warning.module == "main")
                .map(|warning| Diagnostic {
                    severity: Severity::Warning,
                    code: warning.code,
                    message: warning.message.clone(),
                    span: Some(warning.span),
                    location: at(warning.span),
                    help: warning.help.clone(),
                })
                .collect(),
        }
    }
}

/// The type of a value as Lina writes types: `Number`,
/// `Array<String | Null>`, `{id: Number, name: String}`. Scalars show their
/// kind, not their literal value. Parts nested more than 100 levels deep
/// show as `Any`. `lina repl` prints it for `:type`.
pub fn value_type(value: &crate::Value) -> String {
    lina_runtime::check::types::display(&shape(value, 0))
}

/// The deepest level [`value_type`] describes: types are walked
/// recursively, and a script can build values of any depth.
const MAX_SHAPE_DEPTH: usize = 100;

fn shape(value: &crate::Value, depth: usize) -> lina_value::Type {
    use lina_runtime::check::types;
    use lina_value::Type;
    if depth >= MAX_SHAPE_DEPTH {
        return Type::Any;
    }
    match value.plain() {
        crate::Value::Null => Type::Null,
        crate::Value::Bool(_) => Type::Boolean,
        crate::Value::Number(_) => Type::Number,
        crate::Value::String(_) => Type::String,
        crate::Value::Array(items) => Type::Array(Box::new(types::union(
            items.iter().map(|item| shape(item, depth + 1)),
        ))),
        crate::Value::Object(object) => Type::Object(lina_value::ObjectType {
            fields: object
                .iter()
                .map(|(key, value)| types::field(&key.name, shape(value, depth + 1), false))
                .collect(),
            closed: false,
            ordered: false,
        }),
        other => types::of_value(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_types_stop_at_100_levels() {
        let deep = (0..200_000).fold(crate::Value::from(1), |inner, _| {
            crate::Value::array(vec![inner])
        });
        let shown = value_type(&deep);
        assert!(
            shown.starts_with("Array<Array<") && shown.len() < 2_000,
            "{shown}"
        );
    }

    #[test]
    fn reports_errors_and_warnings() {
        let engine = Engine::new();
        let typed = engine.analyze(
            "%lina 0.1\ninput payload: { a?: Number }\n---\npayload.a + 1",
            None,
        );
        assert_eq!(typed.len(), 1, "{typed:?}");
        assert_eq!(typed[0].severity, Severity::Error);
        assert_eq!(typed[0].code, "LC017");
        let untyped = engine.analyze("%lina 0.1\n---\n\"a\" * 2", None);
        assert_eq!(untyped.len(), 1, "{untyped:?}");
        assert_eq!(untyped[0].severity, Severity::Warning);
        let syntax = engine.analyze("%lina 0.1\n---\n(", None);
        assert_eq!(syntax[0].code, "LP001");
        assert!(engine.analyze("%lina 0.1\n---\n1 + 1", None).is_empty());
    }

    #[test]
    fn describes_value_types() {
        let script = Engine::new()
            .compile("%lina 0.1\n---\n{a: [1, \"x\", null], b: |2024-01-01|}")
            .unwrap();
        let value = script
            .evaluate(
                &std::collections::HashMap::<String, crate::Value>::new(),
                &crate::RunOptions::default(),
            )
            .unwrap();
        assert_eq!(
            value_type(&value),
            "{a: Array<Number | String | Null>, b: Date}"
        );
    }
}
