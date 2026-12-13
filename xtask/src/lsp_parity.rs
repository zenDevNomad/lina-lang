//! `xtask lsp-parity`: the language server's diagnostics against the CLI.
//!
//! Every corpus case is compiled as `lina check` compiles it (with
//! `--path modules` when the case has modules) and analyzed as the language
//! server analyzes an open document, in a workspace whose folder is the
//! case's `modules` directory when it has one. The two must agree: a script
//! that compiles gets no error from the server, and a script that does not
//! gets an error with the same code at the same start. An error in an
//! imported module is reported by the server at the import, as `LC012`.
//! Errors that only running the script finds are out of scope.
//!
//! The cases on which they disagree today are listed with a reason in
//! `tests/lsp-parity/known-mismatches.txt`, as `<case id> <reason>` or
//! `kind:<kind> <reason>`. The list is a ratchet: an unlisted mismatch fails
//! the run, and so does a listed entry that matches no mismatch.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use lina_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};

use crate::concurrency::parallel;
use crate::corpus::{self, Case, Script};

const KNOWN_FAILURES: &str = "tests/lsp-parity/known-mismatches.txt";

struct Mismatch {
    id: String,
    kind: String,
    detail: String,
}

pub fn lsp_parity(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut verbose = false;
    let mut filters = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--case" => filters.push(args.next().context("--case needs a value")?),
            "--verbose" | "-v" => verbose = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    if cfg!(debug_assertions) {
        // Two compilations of every corpus case: the compiler must be optimised.
        let mut command = vec!["run", "--release", "--locked", "-q", "-p", "xtask", "--"];
        command.push("lsp-parity");
        if verbose {
            command.push("-v");
        }
        for filter in &filters {
            command.extend(["--case", filter.as_str()]);
        }
        return crate::run(crate::repo_root(), "cargo", &command);
    }
    let root = crate::repo_root();
    let mut cases = corpus::discover(&root.join(corpus::CORPUS))?;
    cases.retain(|case| filters.is_empty() || filters.iter().any(|f| case.id.contains(f.as_str())));
    if cases.is_empty() {
        bail!("no corpus cases selected");
    }
    let scratch = std::env::temp_dir().join(format!("lina-lsp-parity-{}", std::process::id()));
    fs::create_dir_all(&scratch)?;
    let scratch = fs::canonicalize(&scratch)?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let results = parallel(cases.len(), threads, |index| {
        compare(&cases[index], &scratch)
    });
    let _ = fs::remove_dir_all(&scratch);
    let mut mismatches = Vec::new();
    for result in results {
        mismatches.extend(result?);
    }

    let known = crate::grammar_parity::known_failures(&root.join(KNOWN_FAILURES))?;
    let is_known = |mismatch: &Mismatch| {
        known.contains_key(&mismatch.id) || known.contains_key(&format!("kind:{}", mismatch.kind))
    };
    let new: Vec<&Mismatch> = mismatches.iter().filter(|m| !is_known(m)).collect();
    let stale: Vec<(&String, &String)> = if filters.is_empty() {
        known
            .iter()
            .filter(|(entry, _)| {
                !mismatches
                    .iter()
                    .any(|m| m.id == **entry || format!("kind:{}", m.kind) == **entry)
            })
            .collect()
    } else {
        Vec::new()
    };
    println!(
        "lsp-parity: {} of {} corpus cases agree; {} known mismatches listed",
        cases.len() - mismatches.len(),
        cases.len(),
        known.len()
    );
    if verbose {
        for mismatch in mismatches.iter().filter(|m| is_known(m)) {
            println!(
                "  known {} [{}]: {}",
                mismatch.id, mismatch.kind, mismatch.detail
            );
        }
    }
    for mismatch in &new {
        println!(
            "  FAIL {} [{}]: {}",
            mismatch.id, mismatch.kind, mismatch.detail
        );
    }
    for (entry, reason) in &stale {
        println!(
            "  PASS {entry}: listed as a mismatch ({reason}); remove it from {KNOWN_FAILURES}"
        );
    }
    let broken = new.len() + stale.len();
    if broken > 0 {
        bail!("{broken} corpus cases differ from the known mismatches of the language server");
    }
    Ok(())
}

/// The mismatch of one case, if the CLI and the server disagree.
fn compare(case: &Case, scratch: &Path) -> Result<Option<Mismatch>> {
    let (path, source, roots) = match &case.script {
        Script::Dir { dir, modules, .. } => {
            let path = fs::canonicalize(dir.join(corpus::SCRIPT))
                .with_context(|| format!("{}: {}", case.id, corpus::SCRIPT))?;
            let source = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
            let roots = if *modules {
                vec![path.with_file_name(corpus::MODULES)]
            } else {
                Vec::new()
            };
            (path, source, roots)
        }
        Script::Text(source) => (scratch.join(corpus::SCRIPT), source.clone(), Vec::new()),
    };
    // As `lina check [--path modules] script.lina` compiles it.
    let engine = if roots.is_empty() {
        lina::Engine::new()
    } else {
        lina::Engine::with_module_roots(roots.clone())
    };
    let cli = engine.compile_file_source(&path, &source).err();
    let errors: Vec<Diagnostic> = lina_lsp::document_diagnostics(&path, &source, &roots)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity == Some(DiagnosticSeverity::ERROR))
        .collect();
    let mismatch = |kind: String, detail: String| {
        Some(Mismatch {
            id: case.id.clone(),
            kind,
            detail,
        })
    };
    let Some(error) = cli else {
        return Ok(match errors.first() {
            Some(first) => mismatch(
                format!("server-only:{}", code(first)),
                format!(
                    "the CLI compiles it; the server reports {}",
                    describe(first)
                ),
            ),
            None => None,
        });
    };
    // An error in an imported module shows at the import.
    let (expected_code, expected_at) = if error.module_text.is_some() {
        ("LC012", None)
    } else {
        (
            error.code,
            error
                .span
                .map(|span| position(&source, span.start as usize)),
        )
    };
    let cli_error = format!(
        "the CLI reports {}{}",
        error.code,
        error
            .location
            .map(|at| format!(" at {}:{}", at.line, at.column))
            .unwrap_or_default()
    );
    let same_code: Vec<&Diagnostic> = errors.iter().filter(|d| code(d) == expected_code).collect();
    if same_code.is_empty() {
        let found = errors.first().map_or("no error".to_owned(), describe);
        return Ok(mismatch(
            format!("cli-only:{expected_code}"),
            format!("{cli_error}; the server reports {found}"),
        ));
    }
    if let Some(at) = expected_at
        && !same_code
            .iter()
            .any(|d| (d.range.start.line, d.range.start.character) == at)
    {
        return Ok(mismatch(
            format!("position:{expected_code}"),
            format!("{cli_error}; the server reports {}", describe(same_code[0])),
        ));
    }
    Ok(None)
}

fn code(diagnostic: &Diagnostic) -> &str {
    match &diagnostic.code {
        Some(NumberOrString::String(code)) => code,
        _ => "",
    }
}

fn describe(diagnostic: &Diagnostic) -> String {
    let start = diagnostic.range.start;
    let message = diagnostic.message.lines().next().unwrap_or_default();
    format!(
        "{} at {}:{}: {message}",
        code(diagnostic),
        start.line + 1,
        start.character + 1
    )
}

/// The LSP position of a byte offset: the line, and UTF-16 code units into
/// it.
fn position(source: &str, offset: usize) -> (u32, u32) {
    let before = &source[..offset.min(source.len())];
    let line = before.matches('\n').count();
    let column: usize = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .map(char::len_utf16)
        .sum();
    (line as u32, column as u32)
}
