use std::{env, fs, path::Path, process};

use anyhow::Result;
use cli::Command;
use diagnostics::Exit;

/// `println!` for what a command prints on standard output. A standard
/// output that cannot be written, such as a pipe whose reader has gone,
/// ends the command with exit code 3, as an output `lina run` cannot
/// write does, instead of a panic.
macro_rules! outln {
    () => {
        $crate::print_line(format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::print_line(format_args!($($arg)*))
    };
}

mod check;
mod cli;
mod conformance;
mod dap;
mod diagnostics;

/// Counts each thread's allocations, for `--max-memory` and the run
/// metrics of `--trace`.
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;
mod eval_cmd;
mod fetch;
mod repl;
mod run;
mod serve;
mod unit;
mod watch;

fn main() -> process::ExitCode {
    let exit = match cli::parse(env::args().skip(1).collect()) {
        Ok(command) => execute(command).unwrap_or_else(|error| {
            eprintln!("{error}");
            Exit::Script
        }),
        Err(exit) => exit,
    };
    process::ExitCode::from(exit.code())
}

fn execute(command: Command) -> Result<Exit> {
    Ok(match command {
        Command::Run(args) => run::main(args),
        Command::Check(args) => check::main(args),
        Command::Serve(args) => serve::main(args),
        Command::Repl(args) => repl::main(args),
        Command::Unit(args) => unit::main(args),
        Command::Dap(args) => dap::main(args),
        Command::Test(args) => conformance::main(args)?,
        Command::Fetch(args) => fetch::main(args),
        Command::Eval(args) => eval_cmd::main(args),
        Command::StreamPlan { script, json } => eval_cmd::stream_plan_main(&script, json),
        Command::Fmt { file, check } => format_file(&file, check)?,
        Command::Analyze { file, strict } => analyze_file(&file, strict),
        Command::ParseCst { file } => {
            outln!("{:#?}", lina_parser::parse_cst(&read_script(&file)));
            Exit::Ok
        }
        Command::Parse { file } => {
            let source = checked_source(&file);
            outln!("{:#?}", lina_parser::parse(&source).module);
            Exit::Ok
        }
        Command::Lower { file } => {
            let source = checked_source(&file);
            outln!("{:#?}", lina_lower::parse(&source).module);
            Exit::Ok
        }
    })
}

fn format_file(path: &str, check: bool) -> Result<Exit> {
    let source = checked_source(path);
    let formatted = match lina_formatter::format_source(&source) {
        Ok(formatted) => formatted,
        // Extra parentheses can take a deep script past the nesting limit.
        Err(lina_formatter::FormatError::Unparsable(reason)) => {
            eprintln!(
                "warning: {path} is left as written: formatting it would not parse ({reason})"
            );
            return Ok(Exit::Ok);
        }
        Err(error) => return Err(error.into()),
    };
    if source == formatted {
        return Ok(Exit::Ok);
    }
    if check {
        eprintln!("{path} is not formatted");
        return Ok(Exit::Script);
    }
    if let Err(error) = fs::canonicalize(path)
        .and_then(|target| lina_packages::write_atomic(&target, formatted.as_bytes()))
    {
        diagnostics::Diagnostic::cli(
            diagnostics::codes::OUTPUT,
            Exit::Input,
            format!("cannot write {path}: {error}"),
        )
        .with_file(path)
        .eprint(diagnostics::DiagnosticFormat::Text);
        return Ok(Exit::Input);
    }
    Ok(Exit::Ok)
}

fn analyze_file(file: &str, strict: bool) -> Exit {
    let source = read_script(file);
    let path = Path::new(file);
    let diagnostics = analyze(path, &source, strict);
    for diagnostic in &diagnostics {
        eprintln!("{}", render_analysis(diagnostic, path, &source));
    }
    if diagnostics
        .iter()
        .any(|d| d.severity == lina::Severity::Error)
    {
        return Exit::Compile;
    }
    outln!("analysis ok");
    Exit::Ok
}

/// Writes one line on standard output for [`outln!`].
pub(crate) fn print_line(line: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    if let Err(error) = out.write_fmt(line).and_then(|()| out.write_all(b"\n")) {
        diagnostics::Diagnostic::cli(
            diagnostics::codes::OUTPUT,
            diagnostics::Exit::Input,
            format!("cannot write the output: {error}"),
        )
        .eprint(diagnostics::DiagnosticFormat::Text);
        process::exit(i32::from(diagnostics::Exit::Input.code()));
    }
}

/// Report the first syntax error with the same location and exit code as `lina check`.
fn checked_source(path: &str) -> String {
    let source = read_script(path);
    if let Err(error) = lina::check_syntax(&source, path) {
        let diagnostic = diagnostics::Diagnostic::from_error(&error, Some(&source));
        diagnostic.eprint(diagnostics::DiagnosticFormat::Text);
        process::exit(i32::from(diagnostic.exit.code()));
    }
    source
}

fn read_script(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| {
        diagnostics::Diagnostic::cli(
            diagnostics::codes::SCRIPT,
            diagnostics::Exit::Input,
            format!("cannot read {path}: {error}"),
        )
        .with_file(path)
        .eprint(diagnostics::DiagnosticFormat::Text);
        process::exit(i32::from(diagnostics::Exit::Input.code()));
    })
}

/// `lina analyze`: what compiling the script finds, without running it.
pub(crate) fn analyze(path: &Path, source: &str, strict: bool) -> Vec<lina::Diagnostic> {
    let mut roots = path
        .parent()
        .map(|dir| vec![dir.to_path_buf()])
        .unwrap_or_default();
    // A project's dependencies, when the script is in one; a broken
    // project shows up when the script is run or checked.
    if let Ok(with_project) = fetch::with_project_roots(path, &roots) {
        roots = with_project;
    }
    // A script declares its inputs other than `payload`.
    lina::Engine::with_module_roots(roots)
        .with_strict_types(strict)
        .with_inputs(vec!["payload".to_owned()])
        .analyze(source, Some(path))
}

fn render_analysis(diagnostic: &lina::Diagnostic, path: &Path, source: &str) -> String {
    let error = lina::Error {
        kind: lina::ErrorClass::Compile,
        code: diagnostic.code,
        message: diagnostic.message.clone(),
        span: diagnostic.span,
        location: diagnostic.location,
        module: path.display().to_string(),
        help: diagnostic.help.clone(),
        data_path: None,
        module_text: None,
    };
    let rendered = lina::render(&error, Some(source));
    match diagnostic.severity {
        lina::Severity::Error => rendered,
        lina::Severity::Warning => rendered.replacen("error[", "warning[", 1),
    }
}
