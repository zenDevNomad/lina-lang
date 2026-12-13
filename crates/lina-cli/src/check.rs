//! `lina check <file>...`: compiles scripts without running them.
//!
//! Prints one diagnostic per file that fails and, unless `--quiet`, an `ok`
//! line per file that compiles. The exit code is the most severe one among
//! the files: 4 for a compile error, 3 for a file that cannot be read.

use crate::cli::{CheckArgs, module_roots};
use crate::diagnostics::{Diagnostic, DiagnosticFormat, Exit, Level, sarif_log};
use crate::run::{ScriptSource, compile};

pub fn main(args: CheckArgs) -> Exit {
    let format = args.diagnostics.diagnostics;
    let roots = module_roots(&args.path);
    let mut exit = Exit::Ok;
    let mut failed = 0;
    let mut sarif = Vec::new();
    for file in &args.files {
        match compile(&ScriptSource::File(file.clone()), &roots) {
            Ok(script) => {
                if args.cost {
                    print_cost(file, &script);
                }
                if format != DiagnosticFormat::Text {
                    let name = file.display().to_string();
                    for warning in script.warnings() {
                        let mut diagnostic =
                            Diagnostic::cli(warning.code, Exit::Ok, warning.message.clone());
                        diagnostic.file = Some(name.clone());
                        diagnostic.line = warning.location.map(|at| at.line);
                        diagnostic.column = warning.location.map(|at| at.column);
                        if format == DiagnosticFormat::Json {
                            eprintln!("{}", diagnostic.to_json_at(Level::Warning));
                        } else {
                            sarif.push(diagnostic.to_sarif_at(Level::Warning));
                        }
                    }
                } else {
                    // Type errors in untyped Lina code do not fail the check.
                    for warning in script.warnings() {
                        let location = warning
                            .location
                            .map(|at| format!("{}:{}:{}: ", file.display(), at.line, at.column))
                            .unwrap_or_default();
                        eprintln!("{location}warning[{}]: {}", warning.code, warning.message);
                    }
                }
                if !args.quiet && format == DiagnosticFormat::Text {
                    outln!("ok: {}", file.display());
                }
            }
            Err(diagnostic) => {
                failed += 1;
                if format == DiagnosticFormat::Sarif {
                    sarif.push(diagnostic.to_sarif());
                } else {
                    diagnostic.eprint(format);
                }
                if severity(diagnostic.exit) > severity(exit) {
                    exit = diagnostic.exit;
                }
            }
        }
    }
    if format == DiagnosticFormat::Sarif {
        outln!("{}", sarif_log(sarif));
    }
    if format == DiagnosticFormat::Text && args.files.len() > 1 && !args.quiet {
        eprintln!("checked {} files: {} with errors", args.files.len(), failed);
    }
    exit
}

/// `--cost`: the estimate on one line, with where its worst part is.
fn print_cost(file: &std::path::Path, script: &lina::Script) {
    let estimate = script.estimate_cost();
    let mut line = format!("cost: {}: {}", file.display(), estimate.growth.display());
    if let lina::cost::Growth::Unbounded { function } = &estimate.growth {
        line.push_str(&format!(" ({function} calls itself)"));
    }
    if let Some((module, span)) = &estimate.site
        && let Some((at, column)) = script.line_column(module, *span)
    {
        let place = if module == script.main_module() {
            file.display().to_string()
        } else {
            module.clone()
        };
        line.push_str(&format!(", worst at {place}:{at}:{column}"));
    }
    outln!("{line}");
}

fn severity(exit: Exit) -> u8 {
    match exit {
        Exit::Ok => 0,
        Exit::Script => 1,
        Exit::Input => 2,
        Exit::Compile => 3,
        Exit::Usage => 4,
    }
}
