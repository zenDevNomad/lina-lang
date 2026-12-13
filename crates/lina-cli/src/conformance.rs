//! `lina test`: the Lina conformance suite in
//! `tests/conformance/cli`.
//!
//! Each `<name>.case.yaml` names a module, its inputs and the expected
//! result. `eval` cases run exactly as `lina eval` runs them, on the same
//! engine as `lina run`; cases that stream are run materialized as well and
//! must give the same result. `analyze` cases run the Lina type checker.
//! A case with `known_gap: <issue>` (such as `GH-12`) is expected to fail until
//! the issue is fixed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Result, anyhow};
use clap::Args;
use serde::de;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::diagnostics::Exit;
use crate::eval_cmd::{self, Route};
use crate::run::InputSource;

#[derive(Debug, Args)]
pub struct TestArgs {
    /// Case file or directory. Defaults to tests/conformance/cli here or in a parent directory.
    path: Option<PathBuf>,
    /// Run only cases with this tag. Repeatable.
    #[arg(long = "tag", value_name = "NAME")]
    tags: Vec<String>,
    /// List matching cases without running them
    #[arg(long)]
    list: bool,
    /// Print the report or case list as JSON
    #[arg(long)]
    json: bool,
    /// Stop at the first failing case
    #[arg(long)]
    fail_fast: bool,
    /// Rewrite expected outputs of failing cases
    #[arg(long)]
    update: bool,
}

pub fn main(args: TestArgs) -> Result<Exit> {
    let path = match args.path {
        Some(path) => path,
        None => find_conformance_dir().ok_or_else(|| {
            anyhow!(
                "no tests/conformance/cli in the current directory or above it; pass a case file or directory"
            )
        })?,
    };
    let cases = cli_conformance_cases(&path)?;
    let cases = filter_conformance_cases(cases, &args.tags)?;

    if args.list {
        if args.json {
            let inventory = build_conformance_inventory(&cases)?;
            outln!("{}", serde_json::to_string_pretty(&inventory)?);
        } else {
            for case in &cases {
                outln!("{}", case.display());
            }
        }
        return Ok(Exit::Ok);
    }
    let report = run_conformance_cases(&cases, args.fail_fast, !args.json, args.update)?;
    if args.json {
        outln!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        outln!(
            "conformance: {} passed, {} known gaps, {} failed, {} total",
            report.passed,
            report.known_gaps,
            report.failed,
            report.total
        );
    }
    Ok(if report.failed > 0 {
        Exit::Script
    } else {
        Exit::Ok
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FixtureCommand {
    Eval,
    Analyze,
}

#[derive(Debug, Deserialize)]
struct ConformanceCase {
    command: FixtureCommand,
    module: String,
    #[serde(default)]
    payload: Option<FixtureValueSource>,
    #[serde(default)]
    inputs: BTreeMap<String, FixtureValueSource>,
    expect: FixtureExpectation,
    #[serde(default)]
    tags: Vec<String>,
    covers: Vec<String>,
    /// The issue, such as `GH-12`, that keeps this case from passing yet.
    /// The expectation is the intended behaviour; the runner reports the case
    /// as a known gap while it fails and as a failure once it passes.
    #[serde(default)]
    known_gap: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FixtureValueSource {
    file: Option<String>,
    json: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
struct FixtureExpectation {
    json: Option<String>,
    text: Option<String>,
    error_contains: Option<String>,
}

#[derive(Debug, Serialize)]
struct ConformanceCaseResult {
    case: String,
    tags: Vec<String>,
    status: &'static str,
    error: Option<String>,
    duration_ms: u128,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct ConformanceBucketSummary {
    total: usize,
    passed: usize,
    failed: usize,
}

#[derive(Debug, Default, Serialize)]
struct ConformanceReport {
    passed: usize,
    known_gaps: usize,
    failed: usize,
    total: usize,
    by_tag: BTreeMap<String, ConformanceBucketSummary>,
    by_cover: BTreeMap<String, ConformanceBucketSummary>,
    by_command: BTreeMap<String, ConformanceBucketSummary>,
    results: Vec<ConformanceCaseResult>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct ConformanceInventoryCase {
    case: String,
    module: String,
    command: String,
    tags: Vec<String>,
    covers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    known_gap: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct ConformanceInventory {
    total: usize,
    by_tag: BTreeMap<String, usize>,
    by_cover: BTreeMap<String, usize>,
    by_command: BTreeMap<String, usize>,
    cases: Vec<ConformanceInventoryCase>,
}

const KNOWN_CONFORMANCE_TAGS: &[&str] = &[
    "access",
    "analysis",
    "coercions",
    "collections",
    "contract",
    "csv",
    "decimal",
    "duration",
    "enterprise",
    "formats",
    "formatting",
    "higher-order",
    "inputs",
    "narrowing",
    "numeric",
    "object",
    "objects",
    "output",
    "predicates",
    "regression",
    "selectors",
    "shaping",
    "stdlib",
    "streaming",
    "strings",
    "temporal",
    "transforms",
    "xml",
];

const KNOWN_CONFORMANCE_COVERS: &[&str] = &[
    "analysis",
    "collections",
    "contracts",
    "coercions",
    "formats",
    "numeric",
    "objects",
    "output",
    "selectors",
    "streaming",
    "strings",
    "temporal",
    "transforms",
    "xml",
];

/// The suite's directory relative to a checkout's root.
const CONFORMANCE_DIR: &str = "tests/conformance/cli";

/// `tests/conformance/cli` in the current directory or the nearest
/// directory above it that has one: `lina test` without a path runs the
/// suite of the checkout it is started in. Nothing is compiled in.
fn find_conformance_dir() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    // Relative to the current directory, so reports show short paths.
    cwd.ancestors()
        .enumerate()
        .find(|(_, dir)| dir.join(CONFORMANCE_DIR).is_dir())
        .map(|(up, _)| {
            let mut path: PathBuf = std::iter::repeat_n("..", up).collect();
            path.push(CONFORMANCE_DIR);
            path
        })
}

/// The checkout the suite belongs to, for relative paths in reports.
fn repo_root() -> PathBuf {
    find_conformance_dir()
        .and_then(|dir| dir.ancestors().nth(3).map(Path::to_path_buf))
        .unwrap_or_default()
}

fn display_repo_relative_path(path: &Path) -> String {
    let root = repo_root();
    let root = root.canonicalize().unwrap_or(root);
    let absolute = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    absolute
        .strip_prefix(&root)
        .map(|relative| relative.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

/// The repository's suite, for the tests of this module.
#[cfg(test)]
fn default_cli_conformance_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(CONFORMANCE_DIR)
}

fn cli_conformance_cases(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }

    let mut cases = fs::read_dir(path)?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            (name.ends_with(".case.yaml")).then_some(path)
        })
        .collect::<Vec<_>>();
    cases.sort();
    Ok(cases)
}

fn load_conformance_case(path: &Path) -> Result<ConformanceCase> {
    let case: ConformanceCase = serde_saphyr::from_str(&fs::read_to_string(path)?)?;
    validate_conformance_case_metadata(path, &case)?;
    Ok(case)
}

fn fixture_command_name(command: &FixtureCommand) -> &'static str {
    match command {
        FixtureCommand::Eval => "eval",
        FixtureCommand::Analyze => "analyze",
    }
}

fn validate_conformance_case_metadata(path: &Path, case: &ConformanceCase) -> Result<()> {
    validate_sorted_known_unique_metadata(path, "tag", &case.tags, KNOWN_CONFORMANCE_TAGS)?;

    if case.covers.is_empty() {
        return Err(anyhow!(
            "conformance case {} must declare at least one coverage bucket",
            display_repo_relative_path(path),
        ));
    }

    validate_sorted_known_unique_metadata(
        path,
        "coverage bucket",
        &case.covers,
        KNOWN_CONFORMANCE_COVERS,
    )?;

    if let Some(issue) = &case.known_gap {
        let is_issue_ref = issue.split_once('-').is_some_and(|(area, number)| {
            !area.is_empty()
                && area.chars().all(|ch| ch.is_ascii_uppercase())
                && !number.is_empty()
                && number.chars().all(|ch| ch.is_ascii_digit())
        });
        if !is_issue_ref {
            return Err(anyhow!(
                "conformance case {} has known_gap `{issue}`; expected an issue reference such as `GH-12`",
                display_repo_relative_path(path),
            ));
        }
    }

    Ok(())
}

fn validate_sorted_known_unique_metadata(
    path: &Path,
    label: &str,
    values: &[String],
    known_values: &[&str],
) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut sorted = values.to_vec();
    sorted.sort();

    if values != sorted {
        return Err(anyhow!(
            "conformance case {} has unsorted {}s {:?}; expected {:?}",
            display_repo_relative_path(path),
            label,
            values,
            sorted
        ));
    }

    for value in values {
        if !seen.insert(value) {
            return Err(anyhow!(
                "conformance case {} repeats {} {:?}",
                display_repo_relative_path(path),
                label,
                value
            ));
        }
        if !known_values.contains(&value.as_str()) {
            return Err(anyhow!(
                "conformance case {} uses unknown {} {:?}",
                display_repo_relative_path(path),
                label,
                value
            ));
        }
    }

    Ok(())
}

fn build_conformance_inventory(cases: &[PathBuf]) -> Result<ConformanceInventory> {
    let mut inventory = ConformanceInventory::default();

    for case_path in cases {
        let case = load_conformance_case(case_path)?;
        inventory.total += 1;
        *inventory
            .by_command
            .entry(fixture_command_name(&case.command).to_owned())
            .or_default() += 1;
        for tag in &case.tags {
            *inventory.by_tag.entry(tag.clone()).or_default() += 1;
        }
        for cover in &case.covers {
            *inventory.by_cover.entry(cover.clone()).or_default() += 1;
        }
        inventory.cases.push(ConformanceInventoryCase {
            case: display_repo_relative_path(case_path),
            module: case.module,
            command: fixture_command_name(&case.command).to_owned(),
            tags: case.tags,
            covers: case.covers,
            known_gap: case.known_gap,
        });
    }

    Ok(inventory)
}

fn filter_conformance_cases(cases: Vec<PathBuf>, tags: &[String]) -> Result<Vec<PathBuf>> {
    if tags.is_empty() {
        return Ok(cases);
    }

    let mut filtered = Vec::new();
    for case_path in cases {
        let case = load_conformance_case(&case_path)?;
        if tags
            .iter()
            .all(|tag| case.tags.iter().any(|case_tag| case_tag == tag))
        {
            filtered.push(case_path);
        }
    }
    Ok(filtered)
}

fn fixture_value_source_to_input(
    source: FixtureValueSource,
    base_dir: &Path,
) -> Result<InputSource> {
    Ok(match (source.file, source.json) {
        (Some(file), None) => InputSource::File(base_dir.join(file)),
        (None, Some(json)) => InputSource::Literal(serde_json::to_string(&json)?),
        _ => {
            return Err(anyhow!(
                "fixture inputs must declare exactly one of `file` or `json`"
            ));
        }
    })
}

/// The errors and warnings `lina analyze` reports, as `code: message`.
fn collect_analysis_diagnostics(path: &Path) -> Vec<String> {
    match fs::read_to_string(path) {
        Ok(source) => crate::analyze(path, &source, false)
            .into_iter()
            .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
            .collect(),
        Err(error) => vec![format!("cannot read {}: {error}", path.display())],
    }
}

fn run_conformance_cases(
    cases: &[PathBuf],
    fail_fast: bool,
    emit_logs: bool,
    update: bool,
) -> Result<ConformanceReport> {
    let mut report = ConformanceReport::default();

    for case_path in cases {
        let case = load_conformance_case(case_path)?;
        let case_dir = case_path.parent().expect("case file should have a parent");
        let module_path = case_dir.join(&case.module);
        let command_name = fixture_command_name(&case.command).to_owned();
        let tags = case.tags.clone();
        let covers = case.covers.clone();
        let label = format!(
            "{} [{}]",
            case_path.display(),
            if tags.is_empty() {
                "untagged".to_owned()
            } else {
                tags.join(",")
            }
        );
        let started = Instant::now();
        let known_gap = case.known_gap.clone();
        let outcome = run_conformance_case(case, case_dir, &module_path, update);

        if let (Some(issue), Err(err)) = (&known_gap, &outcome) {
            report.known_gaps += 1;
            report.total += 1;
            report.results.push(ConformanceCaseResult {
                case: display_repo_relative_path(case_path),
                tags,
                status: "known-gap",
                error: Some(err.to_string()),
                duration_ms: started.elapsed().as_millis(),
            });
            if emit_logs {
                outln!("gap  {label} ({issue})");
            }
            continue;
        }
        let outcome = match (&known_gap, outcome) {
            (Some(issue), Ok(())) => Err(anyhow!(
                "the case now passes; remove `known_gap: {issue}` and close the issue if this was its last case"
            )),
            (_, outcome) => outcome,
        };

        match outcome {
            Ok(()) => {
                report.passed += 1;
                report.total += 1;
                let command_summary = report.by_command.entry(command_name).or_default();
                command_summary.total += 1;
                command_summary.passed += 1;
                for tag in &tags {
                    let summary = report.by_tag.entry(tag.clone()).or_default();
                    summary.total += 1;
                    summary.passed += 1;
                }
                for cover in &covers {
                    let summary = report.by_cover.entry(cover.clone()).or_default();
                    summary.total += 1;
                    summary.passed += 1;
                }
                report.results.push(ConformanceCaseResult {
                    case: display_repo_relative_path(case_path),
                    tags: tags.clone(),
                    status: "passed",
                    error: None,
                    duration_ms: started.elapsed().as_millis(),
                });
                if emit_logs {
                    outln!("ok   {label}");
                }
            }
            Err(err) => {
                report.failed += 1;
                report.total += 1;
                let command_summary = report.by_command.entry(command_name).or_default();
                command_summary.total += 1;
                command_summary.failed += 1;
                for tag in &tags {
                    let summary = report.by_tag.entry(tag.clone()).or_default();
                    summary.total += 1;
                    summary.failed += 1;
                }
                for cover in &covers {
                    let summary = report.by_cover.entry(cover.clone()).or_default();
                    summary.total += 1;
                    summary.failed += 1;
                }
                report.results.push(ConformanceCaseResult {
                    case: display_repo_relative_path(case_path),
                    tags,
                    status: "failed",
                    error: Some(err.to_string()),
                    duration_ms: started.elapsed().as_millis(),
                });
                if emit_logs {
                    eprintln!("fail {label}");
                    eprintln!("{err}");
                }
                if fail_fast {
                    break;
                }
            }
        }
    }

    Ok(report)
}

fn run_conformance_case(
    case: ConformanceCase,
    case_dir: &Path,
    module_path: &Path,
    update: bool,
) -> Result<()> {
    match case.command {
        FixtureCommand::Eval => {
            let payload = case
                .payload
                .map(|source| fixture_value_source_to_input(source, case_dir))
                .transpose()?;
            let inputs = case
                .inputs
                .into_iter()
                .map(|(name, source)| Ok((name, fixture_value_source_to_input(source, case_dir)?)))
                .collect::<Result<Vec<_>>>()?;

            // Exactly what `lina eval` runs: the streaming path when it applies.
            let outcome = eval_cmd::eval_to_bytes(module_path, payload.clone(), inputs.clone());
            let streamed = matches!(outcome, Ok((_, Route::Streamed)));
            let path_label = match &outcome {
                Ok((_, Route::Streamed)) => "streaming path",
                Ok((_, Route::Materialized)) => "materialized path",
                Err(_) => "`lina eval`",
            };
            let outcome = outcome
                .map(|(bytes, _)| bytes)
                .map_err(|(_, diagnostic)| anyhow!("{}", diagnostic.message));
            let mut checked = check_eval_expectation(&case.expect, case_dir, &outcome);
            if checked.is_err() && update && case.known_gap.is_none() {
                update_expectation(&case.expect, case_dir, &outcome)?;
                checked = check_eval_expectation(&case.expect, case_dir, &outcome);
            }
            checked.map_err(|err| anyhow!("{path_label}: {err}"))?;

            // Streamed cases must give the same result materialized.
            if streamed {
                let materialized = eval_cmd::eval_materialized(module_path, payload, inputs)
                    .map_err(|diagnostic| anyhow!("{}", diagnostic.message));
                check_eval_expectation(&case.expect, case_dir, &materialized)
                    .map_err(|err| anyhow!("materialized path: {err}"))?;
            }
            Ok(())
        }
        FixtureCommand::Analyze => {
            let diagnostics = collect_analysis_diagnostics(module_path);
            if let Some(expected_error) = case.expect.error_contains {
                if diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.contains(&expected_error))
                {
                    Ok(())
                } else {
                    Err(anyhow!(
                        "expected analysis error containing {:?}, got {:?}",
                        expected_error,
                        diagnostics
                    ))
                }
            } else if diagnostics.is_empty() {
                Ok(())
            } else {
                Err(anyhow!("expected clean analysis, got {diagnostics:?}"))
            }
        }
    }
}

/// `lina test --update`: rewrites the expected output file of a failing
/// case from the engine's output. Expected errors are left alone.
fn update_expectation(
    expect: &FixtureExpectation,
    case_dir: &Path,
    outcome: &Result<Vec<u8>>,
) -> Result<()> {
    let Ok(bytes) = outcome else {
        return Ok(());
    };
    if expect.error_contains.is_some() {
        return Ok(());
    }
    if let Some(path) = expect.json.as_ref().or(expect.text.as_ref()) {
        let mut text = std::str::from_utf8(bytes)
            .map_err(|error| anyhow!("cannot update {path}: the output is not UTF-8 ({error})"))?
            .to_owned();
        if expect.json.is_some() {
            canonical_json(&text)
                .map_err(|error| anyhow!("cannot update {path}: invalid JSON ({error})"))?;
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        lina_packages::write_atomic(&case_dir.join(path), text.as_bytes())?;
    }
    Ok(())
}

/// Checks one run's printed output, or its error, against the expectation of
/// a conformance case.
fn check_eval_expectation(
    expect: &FixtureExpectation,
    case_dir: &Path,
    outcome: &Result<Vec<u8>>,
) -> Result<()> {
    if let Some(expected_error) = &expect.error_contains {
        let err = match outcome {
            Ok(_) => {
                return Err(anyhow!(
                    "expected an error containing {expected_error:?}, but evaluation succeeded"
                ));
            }
            Err(err) => err.to_string(),
        };
        if !err.contains(expected_error.as_str()) {
            return Err(anyhow!(
                "expected error containing {:?}, got {:?}",
                expected_error,
                err
            ));
        }
        return Ok(());
    }

    let actual = match outcome {
        Ok(bytes) => String::from_utf8(bytes.clone())?,
        Err(err) => return Err(anyhow!("{err}")),
    };
    if let Some(expected_json_path) = &expect.json {
        let expected = canonical_json(&fs::read_to_string(case_dir.join(expected_json_path))?)
            .map_err(|err| anyhow!("invalid expected JSON in {expected_json_path}: {err}"))?;
        let actual = canonical_json(&actual)
            .map_err(|err| anyhow!("output is not a JSON document ({err}): {actual:?}"))?;
        if actual != expected {
            return Err(anyhow!("expected JSON {expected}, got {actual}"));
        }
        Ok(())
    } else if let Some(expected_text_path) = &expect.text {
        let expected = fs::read_to_string(case_dir.join(expected_text_path))?;
        if actual.trim() != expected.trim() {
            return Err(anyhow!(
                "expected text output {:?}, got {:?}",
                expected.trim(),
                actual.trim()
            ));
        }
        Ok(())
    } else {
        Err(anyhow!("fixture must declare an expected result"))
    }
}

/// Valid JSON with the whitespace between tokens removed. Comparing these
/// strings is sensitive to key order and to the exact text of numbers, so
/// `1` and `1.0` differ, and long numbers are not rounded through `f64`.
fn canonical_json(text: &str) -> Result<String> {
    serde_json::from_str::<de::IgnoredAny>(text)?;
    let mut compact = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
        if in_string {
            compact.push(ch);
            match ch {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if ch == '"' {
            in_string = true;
            compact.push(ch);
        } else if !ch.is_whitespace() {
            compact.push(ch);
        }
    }
    Ok(compact)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{
        ConformanceInventory, build_conformance_inventory, cli_conformance_cases,
        default_cli_conformance_dir, load_conformance_case, run_conformance_cases,
    };

    #[test]
    fn invalid_outputs_never_replace_expectations() {
        let dir = std::env::temp_dir().join(format!("lina-expect-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("out.json");
        fs::write(&file, "42\n").unwrap();
        let expect = super::FixtureExpectation {
            json: Some("out.json".to_owned()),
            text: None,
            error_contains: None,
        };
        for invalid in [vec![0xff], b"{broken".to_vec()] {
            assert!(super::update_expectation(&expect, &dir, &Ok(invalid)).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), "42\n");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cli_conformance_fixtures() {
        let cases = cli_conformance_cases(&default_cli_conformance_dir()).unwrap();
        let summary = run_conformance_cases(&cases, false, false, false).unwrap();
        let failures: Vec<_> = summary
            .results
            .iter()
            .filter(|result| result.status == "failed")
            .map(|result| format!("{}: {}", result.case, result.error.as_deref().unwrap_or("")))
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(summary.passed + summary.known_gaps, summary.total);
        assert!(summary.by_tag.contains_key("strings"));
        assert!(summary.by_cover.contains_key("strings"));
        assert!(summary.by_command.contains_key("eval"));
        assert!(summary.by_command.contains_key("analyze"));
    }

    #[test]
    fn known_gap_cases_fail_once_they_pass() {
        let dir = std::env::temp_dir().join(format!("lina-known-gap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("one.lina"), "---\n1 + 1\n").unwrap();
        for (name, expected) in [("still_open", "3"), ("fixed", "2")] {
            fs::write(dir.join(format!("{name}.expected.json")), expected).unwrap();
            fs::write(
                dir.join(format!("{name}.case.yaml")),
                format!(
                    "command: eval\nmodule: one.lina\nexpect:\n  json: {name}.expected.json\ntags:\n- numeric\ncovers:\n- numeric\nknown_gap: GH-12\n"
                ),
            )
            .unwrap();
        }

        let cases = cli_conformance_cases(&dir).unwrap();
        let report = run_conformance_cases(&cases, false, false, false).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!((report.known_gaps, report.failed), (1, 1));
        let fixed = report
            .results
            .iter()
            .find(|result| result.case.contains("fixed"))
            .unwrap();
        assert!(
            fixed
                .error
                .as_deref()
                .unwrap()
                .contains("remove `known_gap: GH-12`")
        );
    }

    #[test]
    fn loads_and_filters_single_conformance_case() {
        let path = default_cli_conformance_dir().join("numeric_builtins_eval.case.yaml");
        let cases = cli_conformance_cases(&path).unwrap();
        assert_eq!(cases, vec![path.clone()]);
        let case = load_conformance_case(&path).unwrap();
        assert!(case.tags.iter().any(|tag| tag == "numeric"));
        assert!(case.covers.iter().any(|cover| cover == "numeric"));
    }

    #[test]
    fn builds_conformance_inventory_with_tag_and_command_counts() {
        let cases = cli_conformance_cases(&default_cli_conformance_dir()).unwrap();
        let inventory = build_conformance_inventory(&cases).unwrap();
        assert_eq!(inventory.total, cases.len());
        assert!(inventory.by_tag.get("strings").copied().unwrap_or_default() > 0);
        assert!(
            inventory
                .by_cover
                .get("strings")
                .copied()
                .unwrap_or_default()
                > 0
        );
        assert!(
            inventory
                .by_command
                .get("eval")
                .copied()
                .unwrap_or_default()
                > 0
        );
        assert!(
            inventory
                .by_command
                .get("analyze")
                .copied()
                .unwrap_or_default()
                > 0
        );
        assert_eq!(inventory.cases.len(), inventory.total);
    }

    #[test]
    fn conformance_inventory_snapshot_is_current() {
        let cases = cli_conformance_cases(&default_cli_conformance_dir()).unwrap();
        let inventory = build_conformance_inventory(&cases).unwrap();
        let snapshot_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/inventory.json");
        let snapshot: ConformanceInventory =
            serde_json::from_str(&fs::read_to_string(snapshot_path).unwrap()).unwrap();
        assert_eq!(inventory, snapshot);
    }
}
