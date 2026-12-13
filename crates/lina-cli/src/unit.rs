//! `lina unit`: runs test scripts written with `lina::Test`.
//!
//! A test script is a `.lina` file (by convention `*.test.lina`) whose
//! result holds test records: `Test.test(name, () -> …)` returns
//! `{name, passed, message}`, and the result may be one record, an array
//! of them, or an object whose values are records or more arrays and
//! objects. Each record is reported as a test; a script that fails, or
//! holds no records, is reported as one failed test named after the file.
//! `--coverage` reports which lines of the modules the tests import ran.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Args;
use lina::Value;
use lina::coverage::{Coverage, ModuleCoverage, to_lcov};

use crate::cli::module_roots;
use crate::diagnostics::{Diagnostic, Exit, codes};
use crate::run::{ScriptSource, compile};

#[derive(Debug, Args)]
pub struct UnitArgs {
    /// Test scripts, or directories searched recursively for `*.test.lina`
    #[arg(value_name = "PATH", required = true)]
    pub paths: Vec<PathBuf>,
    /// Directories modules are imported from, as for `lina run`. Repeatable.
    #[arg(long = "path", value_name = "DIR[:DIR...]")]
    pub path: Vec<String>,
    /// Report the line coverage of the modules the tests import (not of
    /// the test scripts themselves)
    #[arg(long)]
    pub coverage: bool,
    /// Write the coverage as an LCOV tracefile (implies --coverage)
    #[arg(long, value_name = "FILE")]
    pub lcov: Option<PathBuf>,
    /// Write a JUnit XML report
    #[arg(long, value_name = "FILE")]
    pub junit: Option<PathBuf>,
    /// Print passing tests too
    #[arg(short = 'v', long)]
    pub verbose: bool,
}

/// One reported test.
struct Outcome {
    file: String,
    name: String,
    passed: bool,
    message: Option<String>,
    duration: Duration,
}

pub fn main(args: UnitArgs) -> Exit {
    let started = Instant::now();
    let mut files = Vec::new();
    let mut searched = HashSet::new();
    for path in &args.paths {
        if path.is_dir() {
            collect(path, &mut searched, &mut files);
        } else if path.is_file() {
            files.push(path.clone());
        } else {
            Diagnostic::cli(
                codes::INPUT,
                Exit::Input,
                format!("no such test script or directory: {}", path.display()),
            )
            .eprint(Default::default());
            return Exit::Input;
        }
    }
    files.sort();
    // A script named twice, or found under two of the paths, runs once.
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.canonicalize().unwrap_or_else(|_| file.clone())));
    if files.is_empty() {
        Diagnostic::cli(codes::INPUT, Exit::Input, "found no *.test.lina files")
            .eprint(Default::default());
        return Exit::Input;
    }
    let roots = module_roots(&args.path);
    let coverage = (args.coverage || args.lcov.is_some()).then(Coverage::new);
    let mut outcomes = Vec::new();
    for file in &files {
        run_file(file, &roots, coverage.as_ref(), &mut outcomes);
    }

    let failed = outcomes.iter().filter(|outcome| !outcome.passed).count();
    for outcome in &outcomes {
        if !outcome.passed {
            let message = outcome.message.as_deref().unwrap_or("failed");
            outln!("FAIL {} > {}: {message}", outcome.file, outcome.name);
        } else if args.verbose {
            outln!("ok   {} > {}", outcome.file, outcome.name);
        }
    }
    outln!(
        "{} in {}: {} passed, {failed} failed ({:.2}s)",
        counted(outcomes.len(), "test"),
        counted(files.len(), "file"),
        outcomes.len() - failed,
        started.elapsed().as_secs_f64()
    );

    let mut exit = if failed > 0 { Exit::Script } else { Exit::Ok };
    if let Some(coverage) = &coverage {
        let report: Vec<ModuleCoverage> = coverage
            .report()
            .into_iter()
            .filter(|module| !is_test_script(&module.module))
            .collect();
        print_coverage(&report);
        if let Some(lcov) = &args.lcov {
            let search = search_roots(&roots, &files);
            let text = to_lcov(&report, |module| {
                let file = module_file(module, &search)?;
                lcov_path(&file).or_else(|| {
                    eprintln!(
                        "warning: {} is left out of {}: LCOV cannot hold its path",
                        file.display(),
                        lcov.display()
                    );
                    None
                })
            });
            if let Err(error) = std::fs::write(lcov, text) {
                Diagnostic::cli(
                    codes::OUTPUT,
                    Exit::Input,
                    format!("cannot write {}: {error}", lcov.display()),
                )
                .eprint(Default::default());
                exit = Exit::Input;
            }
        }
    }
    if let Some(junit) = &args.junit
        && let Err(error) = std::fs::write(junit, junit_report(&outcomes, started.elapsed()))
    {
        Diagnostic::cli(
            codes::OUTPUT,
            Exit::Input,
            format!("cannot write {}: {error}", junit.display()),
        )
        .eprint(Default::default());
        exit = Exit::Input;
    }
    exit
}

fn is_test_script(name: &str) -> bool {
    name.ends_with(".test.lina")
}

/// The test scripts under `dir`. A directory reached twice, such as
/// through a link to a directory above it, is searched once.
fn collect(dir: &Path, searched: &mut HashSet<PathBuf>, files: &mut Vec<PathBuf>) {
    if !searched.insert(dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some(".git" | "node_modules" | ".lina")
            ) {
                collect(&path, searched, files);
            }
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_test_script)
        {
            files.push(path);
        }
    }
}

fn run_file(
    file: &Path,
    roots: &[PathBuf],
    coverage: Option<&Arc<Coverage>>,
    outcomes: &mut Vec<Outcome>,
) {
    let name = file.display().to_string();
    let started = Instant::now();
    let failed = |message: String, duration: Duration| Outcome {
        file: name.clone(),
        name: file
            .file_name()
            .map_or_else(|| name.clone(), |file| file.to_string_lossy().into_owned()),
        passed: false,
        message: Some(message),
        duration,
    };
    let script = match compile(&ScriptSource::File(file.to_path_buf()), roots) {
        Ok(script) => script,
        Err(diagnostic) => {
            outcomes.push(failed(diagnostic.message, started.elapsed()));
            return;
        }
    };
    let mut options = lina::RunOptions {
        time_zone: lina::system_time_zone(),
        host: Arc::new(lina::StandardHost::default()),
        ..lina::RunOptions::default()
    };
    if let Some(coverage) = coverage {
        coverage.add(&script);
        options.probe = Some(coverage.clone());
    }
    let inputs = std::collections::HashMap::<String, Value>::new();
    match script.evaluate(&inputs, &options) {
        Ok(value) => {
            let duration = started.elapsed();
            let mut found = Vec::new();
            records(&value, &mut found);
            if found.is_empty() {
                outcomes.push(failed(
                    "the script's result holds no test records; build them with lina::Test's test(name, () -> …)"
                        .to_owned(),
                    duration,
                ));
            }
            let share = duration / u32::try_from(found.len().max(1)).unwrap_or(u32::MAX);
            for (test, passed, message) in found {
                outcomes.push(Outcome {
                    file: name.clone(),
                    name: test,
                    passed,
                    message,
                    duration: share,
                });
            }
        }
        Err(error) => outcomes.push(failed(error.message, started.elapsed())),
    }
}

/// The test records in a script's result, in order. The result is walked
/// with an explicit stack, as a script can return a value of any depth.
fn records(value: &Value, found: &mut Vec<(String, bool, Option<String>)>) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value.plain() {
            Value::Array(items) => pending.extend(items.iter().rev()),
            Value::Object(object) => {
                let field = |name: &str| object.get(name).map(Value::plain);
                if let (Some(Value::String(name)), Some(Value::Bool(passed))) =
                    (field("name"), field("passed"))
                {
                    let message = match field("message") {
                        Some(Value::String(message)) => Some(message.to_string()),
                        _ => None,
                    };
                    found.push((name.to_string(), *passed, message));
                } else {
                    pending.extend(object.entries().iter().rev().map(|(_, value)| value));
                }
            }
            _ => {}
        }
    }
}

fn print_coverage(report: &[ModuleCoverage]) {
    let (covered, coverable) = report.iter().fold((0, 0), |(covered, coverable), module| {
        (covered + module.covered(), coverable + module.coverable())
    });
    if coverable == 0 {
        outln!("coverage: no lines outside the test scripts ran");
        return;
    }
    outln!(
        "coverage: {:.1}% of {coverable} lines",
        100.0 * covered as f64 / coverable as f64
    );
    for module in report {
        let uncovered: Vec<String> = module
            .lines
            .iter()
            .filter(|(_, hits)| **hits == 0)
            .map(|(line, _)| line.to_string())
            .collect();
        let missing = if uncovered.is_empty() {
            String::new()
        } else {
            format!("  not run: {}", uncovered.join(", "))
        };
        outln!(
            "  {}  {}/{}{missing}",
            module.module,
            module.covered(),
            module.coverable()
        );
    }
}

/// Where module files are looked for: the `--path` roots, then each test
/// script's directory.
fn search_roots(roots: &[PathBuf], files: &[PathBuf]) -> Vec<PathBuf> {
    let mut search = roots.to_vec();
    for file in files {
        if let Some(dir) = file.parent() {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            if !search.iter().any(|known| known == dir) {
                search.push(dir.to_path_buf());
            }
        }
    }
    search
}

/// The file of a module: a path that exists as it is, or `a::b::C` as
/// `a/b/C.lina` under a search root.
fn module_file(module: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if Path::new(module).is_file() {
        return Some(PathBuf::from(module));
    }
    // A file import, written relative to the script's directory.
    if let Some(file) = roots
        .iter()
        .map(|root| root.join(module))
        .find(|file| file.is_file())
    {
        return Some(file);
    }
    let relative: PathBuf = module.split("::").collect();
    roots.iter().find_map(|root| {
        let file = root.join(&relative).with_extension("lina");
        file.is_file().then_some(file)
    })
}

/// `file` as an LCOV `SF:` line holds it: UTF-8 without a line break.
fn lcov_path(file: &Path) -> Option<String> {
    file.to_str()
        .filter(|text| !text.contains(['\n', '\r']))
        .map(str::to_owned)
}

/// `text` as an XML attribute value: markup escaped, tabs and line breaks
/// as character references (a parser reads them as spaces otherwise), and
/// the characters XML 1.0 cannot hold, such as other control characters,
/// as U+FFFD, so that the report stays well-formed whatever a test is
/// named or fails with.
fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

fn junit_report(outcomes: &[Outcome], elapsed: Duration) -> String {
    let failures = outcomes.iter().filter(|outcome| !outcome.passed).count();
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<testsuites name=\"lina unit\" tests=\"{}\" failures=\"{failures}\" time=\"{:.3}\">",
        outcomes.len(),
        elapsed.as_secs_f64()
    );
    let mut files: Vec<&str> = outcomes
        .iter()
        .map(|outcome| outcome.file.as_str())
        .collect();
    files.dedup();
    for file in files {
        let items: Vec<&Outcome> = outcomes
            .iter()
            .filter(|outcome| outcome.file == file)
            .collect();
        let _ = writeln!(
            out,
            "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\">",
            xml_escape(file),
            items.len(),
            items.iter().filter(|outcome| !outcome.passed).count()
        );
        for outcome in items {
            let _ = write!(
                out,
                "    <testcase classname=\"{}\" name=\"{}\" time=\"{:.3}\"",
                xml_escape(file),
                xml_escape(&outcome.name),
                outcome.duration.as_secs_f64()
            );
            if outcome.passed {
                out.push_str("/>\n");
            } else {
                let message = xml_escape(outcome.message.as_deref().unwrap_or("failed"));
                let _ = writeln!(
                    out,
                    ">\n      <failure message=\"{message}\"/>\n    </testcase>"
                );
            }
        }
        out.push_str("  </testsuite>\n");
    }
    out.push_str("</testsuites>\n");
    out
}

/// `1 test`, `2 tests`.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_skips_dependencies_and_repository_data() {
        let dir = std::env::temp_dir().join(format!("lina-unit-discovery-{}", std::process::id()));
        for part in ["tests", ".git", "node_modules", ".lina/deps"] {
            std::fs::create_dir_all(dir.join(part)).unwrap();
            std::fs::write(dir.join(part).join("nested.test.lina"), "1").unwrap();
        }
        let mut files = Vec::new();
        collect(&dir, &mut HashSet::new(), &mut files);
        assert_eq!(files, [dir.join("tests/nested.test.lina")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lcov_paths_hold_no_line_breaks() {
        assert_eq!(
            lcov_path(Path::new("a/b.lina")).as_deref(),
            Some("a/b.lina")
        );
        assert_eq!(lcov_path(Path::new("a\nSF:b.lina")), None);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt as _;
            let path = Path::new(std::ffi::OsStr::from_bytes(b"\xff.lina"));
            assert_eq!(lcov_path(path), None);
        }
    }

    #[test]
    fn junit_reports_stay_well_formed_for_any_name_and_message() {
        let outcome = |name: &str, passed: bool, message: Option<&str>| Outcome {
            file: "odd \"dir\"/a&b.test.lina".to_owned(),
            name: name.to_owned(),
            passed,
            message: message.map(str::to_owned),
            duration: Duration::ZERO,
        };
        let report = junit_report(
            &[
                outcome("bell \u{7} <tag>", true, None),
                outcome("lines", false, Some("expected 1\n  but got\t2\u{0}")),
            ],
            Duration::ZERO,
        );
        assert!(
            report.contains("name=\"bell \u{fffd} &lt;tag&gt;\""),
            "{report}"
        );
        assert!(
            report.contains("message=\"expected 1&#10;  but got&#9;2\u{fffd}\""),
            "{report}"
        );
        assert!(
            report.contains("odd &quot;dir&quot;/a&amp;b.test.lina"),
            "{report}"
        );
        let parsed = lina_formats::read_input(
            "application/xml",
            report.as_bytes(),
            &lina_formats::Properties::new(),
        );
        assert!(parsed.is_ok(), "{report}");
    }
}
