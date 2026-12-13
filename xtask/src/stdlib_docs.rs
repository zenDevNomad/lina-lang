//! Generates the standard library reference from the builtin registry:
//! `docs/reference/stdlib.md`, one page with every module. The
//! documentation website (`website/`) builds its per-module pages from this
//! file (`npm run generate` in `website/`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

const REFERENCE: &str = "docs/reference/stdlib.md";

const GENERATED: &str = "Generated from the builtin registry by `cargo run -p xtask -- stdlib-docs`; do not edit by hand. Every example is run by the test suite (`crates/lina/tests/builtin_examples.rs`).";
const IMPORTS: &str = "Functions in `lina::Core` are available without an import. Other modules are imported with `import * from lina::core::Strings`, `import camelize from lina::core::Strings` or used qualified as `Strings::camelize`.";

type Modules = BTreeMap<&'static str, Vec<&'static lina_runtime::Builtin>>;

fn modules() -> Modules {
    let mut modules: Modules = BTreeMap::new();
    for builtin in lina_runtime::registry().iter() {
        modules.entry(builtin.module).or_default().push(builtin);
    }
    for builtins in modules.values_mut() {
        builtins.sort_by_key(|builtin| builtin.name);
    }
    modules
}

fn write_functions(out: &mut String, builtins: &[&lina_runtime::Builtin], heading: &str) {
    for builtin in builtins {
        let _ = write!(out, "\n{heading} `{}`\n\n", builtin.name);
        out.push_str("```lina\n");
        out.push_str(builtin.signature);
        out.push_str("\n```\n\n");
        out.push_str(builtin.doc);
        out.push('\n');
        if let Some(example) = builtin.example {
            let _ = write!(out, "\nExample: `{}`", example.code);
            if let Some(result) = example.result {
                let _ = write!(out, " gives `{result}`");
            }
            out.push_str(".\n");
        }
        let effects = if builtin.is_pure() {
            "none".to_owned()
        } else {
            builtin.effects.names().join(", ")
        };
        let streaming = match builtin.streaming {
            lina_runtime::Streaming::No => "no".to_owned(),
            lina_runtime::Streaming::Stage(kind) => format!("as a stage (`{}`)", kind.name()),
            lina_runtime::Streaming::Fold(_) => "as the end of a pipeline".to_owned(),
        };
        let _ = writeln!(
            out,
            "\nNull first argument: {}. Effects: {effects}. Streams: {streaming}.",
            builtin.null_policy().name()
        );
    }
}

/// The module's constants after its functions, each marked `Kind: constant.`
fn write_constants(out: &mut String, module: &str) {
    let mut constants: Vec<_> = lina_runtime::registry().module_constants(module).collect();
    constants.sort_by_key(|constant| constant.name);
    for constant in constants {
        let _ = write!(out, "\n### `{}`\n\n", constant.name);
        let _ = write!(out, "```lina\n{}: {}\n```\n\n", constant.name, constant.ty);
        out.push_str(constant.doc);
        out.push('\n');
        if let Some(example) = constant.example {
            let _ = write!(out, "\nExample: `{}`", example.code);
            if let Some(result) = example.result {
                let _ = write!(out, " gives `{result}`");
            }
            out.push_str(".\n");
        }
        out.push_str("\nKind: constant.\n");
    }
}

/// The single-page reference, `docs/reference/stdlib.md`.
pub fn render() -> String {
    let mut out = format!("# Standard library reference\n\n{GENERATED}\n\n{IMPORTS}\n");
    for (module, builtins) in modules() {
        let constants = lina_runtime::registry().module_constants(module).count();
        let _ = write!(out, "\n## `{module}`\n\n{} functions", builtins.len());
        if constants > 0 {
            let _ = write!(out, " and {constants} constants");
        }
        out.push_str(".\n");
        write_functions(&mut out, &builtins, "###");
        write_constants(&mut out, module);
    }
    out
}

/// Writes the reference, or with `--check` fails when it is out of date.
pub fn stdlib_docs(root: &Path, check: bool) -> Result<()> {
    let path = root.join(REFERENCE);
    let text = render();
    let current = fs::read_to_string(&path).ok();
    if check {
        if current.as_deref() != Some(text.as_str()) {
            bail!("out of date: {REFERENCE}; run `cargo run -p xtask -- stdlib-docs`");
        }
        return Ok(());
    }
    if current.as_deref() != Some(text.as_str()) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}
