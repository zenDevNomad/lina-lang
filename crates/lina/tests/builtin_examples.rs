//! Every builtin in the registry declares an example, every example
//! compiles, and an example that records its result gives it byte for
//! byte, as `output application/lina indent=""` prints it.

use std::sync::Arc;

use lina::{Engine, Inputs, RunOptions, StandardHost};

fn script(module: &str, code: &str) -> String {
    if lina_runtime::is_lina_module(module) {
        // The prelude's `lina::Prelude` needs no import; other `lina::`
        // modules are imported under their last segment (`Test.assert`).
        let import = match module.rsplit("::").next() {
            Some(alias) if module != "lina::Prelude" => {
                format!("import {alias} from \"{module}\"\n")
            }
            _ => String::new(),
        };
        return format!("%lina 0.1\n{import}output application/lina indent=\"\"\n---\n{code}\n");
    }
    let import = if module == lina_runtime::CORE {
        String::new()
    } else {
        format!("import {module}\n")
    };
    format!("%lina 0.1\n{import}output application/lina indent=\"\"\n---\n{code}\n")
}

#[test]
fn every_builtin_has_an_example() {
    let registry = lina_runtime::registry();
    let missing: Vec<String> = registry
        .iter()
        .filter(|builtin| builtin.example.is_none())
        .map(|builtin| format!("{builtin:?}"))
        .chain(
            registry
                .constants()
                .filter(|constant| constant.example.is_none())
                .map(|constant| format!("{constant:?}")),
        )
        .collect();
    assert!(missing.is_empty(), "no example: {}", missing.join(", "));
}

#[test]
fn examples_give_their_results() {
    let engine = Engine::new();
    let mut failures = Vec::new();
    let registry = lina_runtime::registry();
    // Functions and module constants (`Math::PI`) alike.
    let examples = registry
        .iter()
        .map(|builtin| (format!("{builtin:?}"), builtin.module, builtin.example))
        .chain(
            registry
                .constants()
                .map(|constant| (format!("{constant:?}"), constant.module, constant.example)),
        );
    for (builtin, module, example) in examples {
        let Some(example) = example else {
            continue;
        };
        let source = script(module, example.code);
        let script = match engine.compile(&source) {
            Ok(script) => script,
            Err(error) => {
                failures.push(format!(
                    "{builtin}: {} does not compile: {error}",
                    example.code
                ));
                continue;
            }
        };
        // The results of most impure builtins vary, and so does
        // `version`'s between releases: those examples record none.
        let Some(expected) = example.result else {
            continue;
        };
        let options = RunOptions {
            host: Arc::new(StandardHost::default()),
            ..RunOptions::default()
        };
        match script.run(Inputs::new(), &options) {
            Ok(output) => {
                let actual = String::from_utf8_lossy(&output.bytes);
                if actual.trim_end() != expected {
                    failures.push(format!(
                        "{builtin}: {}\n  expected: {expected}\n  actual:   {actual}",
                        example.code
                    ));
                }
            }
            Err(error) => failures.push(format!("{builtin}: {} fails: {error}", example.code)),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
