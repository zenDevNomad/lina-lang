//! Values far deeper than any reader allows, as a script builds them:
//! every operation that walks a value either works at any depth or fails
//! with a documented error, and none overflows the stack, also on a host
//! thread with a small stack (dynamic.md 4.10).

#![allow(clippy::result_large_err)]

use std::collections::HashMap;

use lina::{Engine, Inputs, RunOptions, Value};

/// Deeper than any recursive walk survives.
const DEPTH: usize = 200_000;

/// An array nested `DEPTH` levels deep, with `1` innermost.
fn arrays() -> String {
    format!("(1 to {DEPTH}) reduce (i, acc = [1]) -> [acc]")
}

/// An object nested `DEPTH` levels deep under `a`.
fn objects() -> String {
    format!("(1 to {DEPTH}) reduce (i, acc = 1) -> {{a: acc}}")
}

/// Runs `test` on a thread with a 512 KiB stack, as a host might.
fn on_small_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

fn evaluate(script: &str) -> Result<Value, lina::Error> {
    let script = Engine::new()
        .compile(&format!("%lina 0.1\n{script}"))
        .unwrap_or_else(|error| panic!("{script}: {error:?}"));
    script.evaluate(&HashMap::new(), &RunOptions::default())
}

fn assert_gives(script: &str, expected: &str) {
    match evaluate(script) {
        Ok(value) => assert_eq!(format!("{value:?}"), expected, "{script}"),
        Err(error) => panic!("{script}: {error:?}"),
    }
}

#[test]
fn deep_values_drop() {
    on_small_stack(|| {
        assert_gives(&format!("---\nsizeOf({})", arrays()), "1");
        assert_gives(&format!("---\nsizeOf({})", objects()), "1");
        // In metadata, in key attributes and in closures.
        assert_gives(
            &format!("---\nsizeOf((1 to {DEPTH}) reduce (i, acc = [1]) -> [acc] <~ {{m: acc}})"),
            "1",
        );
        assert_gives(
            &format!("---\nsizeOf((1 to {DEPTH}) reduce (i, acc = 1) -> {{a @(x: acc): 1}})"),
            "1",
        );
        assert_gives(
            &format!("---\n((1 to {DEPTH}) reduce (i, acc = () -> 0) -> () -> acc) is Function"),
            "true",
        );
    });
}

#[test]
fn deep_values_compare() {
    on_small_stack(|| {
        for build in [arrays(), objects()] {
            let both = format!("var a = {build}\nvar b = {build}\n---\n");
            assert_gives(&format!("{both}a == b"), "true");
            assert_gives(&format!("{both}a == [b]"), "false");
            assert_gives(&format!("{both}a ~= b"), "true");
            assert_gives(&format!("{both}sizeOf([a, b] distinctBy $)"), "1");
            assert_gives(&format!("{both}[a] contains b"), "true");
        }
    });
}

#[test]
fn deep_values_walk() {
    on_small_stack(|| {
        let a = format!("var a = {}\n", arrays());
        assert_gives(&format!("{a}---\nsizeOf(flatten(a))"), "1");
        assert_gives(
            &format!("type T = Array<T> | Number\n{a}---\na is T"),
            "true",
        );
        assert_gives(
            &format!("import {{ try }} from \"lina::Runtime\"\n{a}---\ntry(() -> a).success"),
            "true",
        );
        // `with` maps over the nested arrays down to the number, where it
        // cannot set a field.
        assert_gives(
            &format!(
                "import {{ try }} from \"lina::Runtime\"\n{a}---\ntry(() -> a with {{ b: 1 }}).success"
            ),
            "false",
        );
        let o = format!("var o = {}\n", objects());
        assert_gives(&format!("{o}---\nsizeOf(deepMerge(o, o))"), "1");
        // `diff` stops at the call depth limit or compares to the end.
        let diff = evaluate(&format!(
            "import {{ diff }} from \"lina::util::Diff\"\n{a}var b = {}\n---\ndiff(a, b).matches",
            arrays()
        ));
        if let Err(error) = diff {
            assert_eq!(error.code, "LR010", "{error:?}");
        }
    });
}

#[test]
fn deep_values_fail_to_write() {
    on_small_stack(|| {
        let error =
            evaluate(&format!("---\nwrite({}, \"application/json\")", arrays())).unwrap_err();
        assert_eq!(error.code, "LR007", "{error:?}");
        for (mime, value) in [
            ("application/json", arrays()),
            ("application/lina", arrays()),
            ("application/yaml", arrays()),
            ("application/xml", format!("{{root: {}}}", objects())),
        ] {
            let script = Engine::new()
                .compile(&format!("%lina 0.1\noutput {mime}\n---\n{value}"))
                .unwrap();
            let error = script
                .run(Inputs::new(), &RunOptions::default())
                .unwrap_err();
            assert_eq!(error.code, "LR007", "{mime}: {error:?}");
            assert!(
                error.message.contains("nested more than 1000 levels deep"),
                "{mime}: {}",
                error.message
            );
        }
    });
}
