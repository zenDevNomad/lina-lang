//! `xtask corpus`: runs the Lina corpus (`tests/corpus`) with the `lina`
//! binary.
//!
//! Every case must pass. The case layout is described in
//! `tests/corpus/README.md`.
//!
//! A case runs as `lina run -f script.lina -i name=file ... -p k=v ...
//! [--path modules]` in its directory, under `nice` and with at most three
//! runs at a time. An `expected.out` case passes when stdout is
//! byte-identical and the exit code zero; an `expected.err` case passes when
//! the run fails with the recorded error code (the first `error[CODE]:` line
//! on stderr) and the recorded first line of its message. Each case is
//! also compiled with `lina check`, and must give the warnings its
//! `expected.warn` records, code and first message line, and no others.
//! `--no-messages` compares the codes alone; `--record-messages` rewrites
//! the recorded message of every case that fails only on its message, and
//! `--record` the whole expectation of every failing case (review the
//! failures first).

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine;

pub(crate) const CORPUS: &str = "tests/corpus";
pub(crate) const SCRIPT: &str = "script.lina";
const EXPECTED_OUT: &str = "expected.out";
const EXPECTED_ERR: &str = "expected.err";
const EXPECTED_WARN: &str = "expected.warn";
const CASE_META: &str = "case.json";
const MATRIX: &str = "matrix.json";
pub(crate) const MODULES: &str = "modules";
/// The most runs at a time: the corpus shares the machine with other work.
const MAX_JOBS: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(30);
/// The environment every run gets: month names, decimal separators and the
/// default time zone must not depend on the machine.
const PINNED_ENV: [(&str, &str); 3] = [
    ("LANG", "en_US.UTF-8"),
    ("LC_ALL", "en_US.UTF-8"),
    ("TZ", "UTC"),
];

#[derive(Clone, Debug)]
pub(crate) enum Expected {
    Out(Vec<u8>),
    /// The error code (`None`: any error) and Lina's first message line.
    Err {
        code: Option<String>,
        message: Option<String>,
    },
}

#[derive(Debug)]
pub(crate) enum Script {
    /// A case directory holding `script.lina` and its inputs.
    Dir {
        dir: PathBuf,
        inputs: Vec<(String, String)>,
        params: Vec<(String, String)>,
        /// Limit flags of `lina run` (`--max-items=1000`, `--timeout=1s`,
        /// `--stream`).
        flags: Vec<String>,
        modules: bool,
    },
    /// A matrix sub-case: the script text alone.
    Text(String),
}

#[derive(Debug)]
pub(crate) struct Case {
    pub(crate) id: String,
    pub(crate) area: String,
    pub(crate) script: Script,
    pub(crate) expected: Expected,
    /// The warnings `lina check` must give, in order.
    pub(crate) warnings: Vec<Warning>,
}

/// A warning of the static checker: its code and first message line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Warning {
    pub(crate) code: String,
    pub(crate) message: String,
}

#[derive(Debug)]
pub(crate) struct Outcome {
    pub(crate) pass: bool,
    pub(crate) detail: String,
    pub(crate) diff: Vec<String>,
    /// The message Lina gave, when the case failed on its message alone.
    message: Option<String>,
    /// What the run gave, when the case failed and the run finished.
    actual: Option<Actual>,
    /// The warnings `lina check` gave, when they are not the expected ones.
    warnings: Option<Vec<Warning>>,
}

/// The result of a run: its output, or its error code and message.
#[derive(Debug)]
enum Actual {
    Out(Vec<u8>),
    Err(Option<String>, String),
}

struct Options {
    areas: Vec<String>,
    filters: Vec<String>,
    messages: bool,
    record: bool,
    record_all: bool,
    verbose: bool,
    jobs: usize,
    lina: Option<PathBuf>,
}

pub fn corpus(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut options = Options {
        areas: Vec::new(),
        filters: Vec::new(),
        messages: true,
        record: false,
        record_all: false,
        verbose: false,
        jobs: MAX_JOBS,
        lina: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--area" => options
                .areas
                .push(args.next().context("--area needs a value")?),
            "--case" => options
                .filters
                .push(args.next().context("--case needs a value")?),
            "--messages" => options.messages = true,
            "--no-messages" => options.messages = false,
            "--record-messages" => {
                options.messages = true;
                options.record = true;
            }
            "--record" => {
                options.messages = true;
                options.record_all = true;
            }
            "--verbose" | "-v" => options.verbose = true,
            "--jobs" | "-j" => {
                let jobs: usize = args.next().context("--jobs needs a value")?.parse()?;
                options.jobs = jobs.clamp(1, MAX_JOBS);
            }
            "--lina" => {
                options.lina = Some(PathBuf::from(args.next().context("--lina needs a path")?))
            }
            other => bail!("unknown option `{other}`"),
        }
    }
    let root = crate::repo_root();
    let lina = match &options.lina {
        Some(path) => fs::canonicalize(path).with_context(|| format!("{}", path.display()))?,
        None => crate::build_release_cli()?,
    };
    let corpus = root.join(CORPUS);
    let mut cases = discover(&corpus)?;
    cases.retain(|case| {
        (options.areas.is_empty() || options.areas.contains(&case.area))
            && (options.filters.is_empty()
                || options
                    .filters
                    .iter()
                    .any(|text| case.id.contains(text.as_str())))
    });
    if cases.is_empty() {
        bail!("no corpus cases selected");
    }
    eprintln!(
        "xtask> running {} corpus cases with {} ({} at a time)",
        cases.len(),
        lina.display(),
        options.jobs
    );
    let mut outcomes = run_all(&lina, &cases, &options)?;
    if options.record {
        let recorded = record_messages(&corpus, &cases, &mut outcomes)?;
        eprintln!("xtask> recorded {recorded} new messages");
    }
    if options.record_all {
        let recorded = record_results(&corpus, &cases, &mut outcomes)?;
        eprintln!("xtask> recorded {recorded} new results");
    }

    #[derive(Default)]
    struct Tally {
        total: usize,
        pass: usize,
        fail: usize,
    }
    let mut areas: BTreeMap<&str, Tally> = BTreeMap::new();
    let mut failures = Vec::new();
    for (case, outcome) in cases.iter().zip(&outcomes) {
        let tally = areas.entry(case.area.as_str()).or_default();
        tally.total += 1;
        if outcome.pass {
            tally.pass += 1;
        } else {
            tally.fail += 1;
            failures.push((case, outcome));
        }
    }
    let width = areas
        .keys()
        .map(|area| area.len())
        .max()
        .unwrap_or(4)
        .max(4);
    println!(
        "{:<width$} {:>7} {:>7} {:>7}",
        "area", "total", "pass", "fail"
    );
    let mut all = Tally::default();
    for (area, tally) in &areas {
        println!(
            "{area:<width$} {:>7} {:>7} {:>7}",
            tally.total, tally.pass, tally.fail
        );
        all.total += tally.total;
        all.pass += tally.pass;
        all.fail += tally.fail;
    }
    println!(
        "{:<width$} {:>7} {:>7} {:>7}",
        "all", all.total, all.pass, all.fail
    );
    if !failures.is_empty() {
        println!("\nfailures ({}):", failures.len());
        for (case, outcome) in &failures {
            println!("  {}: {}", case.id, outcome.detail);
            if options.verbose {
                for line in &outcome.diff {
                    println!("      {line}");
                }
            }
        }
    }
    if !failures.is_empty() {
        bail!("{} corpus cases failed", failures.len());
    }
    eprintln!("xtask> corpus: {} cases pass", all.pass);
    Ok(())
}

fn sorted_dirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with('.') || name == "tools")
        })
        .collect();
    dirs.sort();
    Ok(dirs)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn discover(corpus: &Path) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    for area_dir in sorted_dirs(corpus)? {
        let area = file_name(&area_dir);
        for dir in sorted_dirs(&area_dir)? {
            let name = file_name(&dir);
            if dir.join(MATRIX).is_file() {
                load_matrix(&area, &name, &dir.join(MATRIX), &mut cases)?;
            } else if dir.join(SCRIPT).is_file() {
                cases.push(load_case(&area, &name, &dir)?);
            } else {
                bail!("{} has neither {SCRIPT} nor {MATRIX}", dir.display());
            }
        }
    }
    Ok(cases)
}

/// Rewrites the recorded message of each case that failed on its message
/// alone, and counts it as passing. Returns the number rewritten.
fn record_messages(corpus: &Path, cases: &[Case], outcomes: &mut [Outcome]) -> Result<usize> {
    let mut matrices: BTreeMap<PathBuf, Vec<(String, String)>> = BTreeMap::new();
    let mut count = 0;
    for (case, outcome) in cases.iter().zip(outcomes.iter_mut()) {
        let Some(message) = outcome.message.take() else {
            continue;
        };
        match &case.script {
            Script::Dir { dir, .. } => {
                let path = dir.join(EXPECTED_ERR);
                let text = fs::read_to_string(&path)?;
                let code = text.lines().next().unwrap_or("*").trim().to_owned();
                fs::write(&path, format!("{code}\n{message}\n"))?;
            }
            Script::Text(_) => {
                let (group, sub) = case
                    .id
                    .rsplit_once('/')
                    .context("a matrix case id has a group")?;
                matrices
                    .entry(corpus.join(group).join(MATRIX))
                    .or_default()
                    .push((sub.to_owned(), message));
            }
        }
        // Warnings that differ are re-recorded only by `--record`.
        outcome.pass = outcome.warnings.is_none();
        count += 1;
    }
    for (path, messages) in matrices {
        let text = fs::read_to_string(&path)?;
        let mut doc: serde_json::Value = serde_json::from_str(&text)?;
        let entries = doc
            .get_mut("cases")
            .and_then(|cases| cases.as_array_mut())
            .with_context(|| format!("{} has no cases", path.display()))?;
        for (sub, message) in messages {
            let entry = entries
                .iter_mut()
                .find(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(sub.as_str()))
                .and_then(|entry| entry.get_mut("err"))
                .with_context(|| format!("{} has no error case {sub}", path.display()))?;
            entry["message"] = serde_json::Value::String(message);
        }
        let mut out = serde_json::to_string_pretty(&doc)?;
        out.push('\n');
        fs::write(&path, out)?;
    }
    Ok(count)
}

/// Rewrites the expectation of each failing case with the result its run
/// gave, and counts it as passing. Returns the number rewritten.
fn record_results(corpus: &Path, cases: &[Case], outcomes: &mut [Outcome]) -> Result<usize> {
    let mut matrices: BTreeMap<PathBuf, Vec<(String, serde_json::Value)>> = BTreeMap::new();
    let mut count = 0;
    for (case, outcome) in cases.iter().zip(outcomes.iter_mut()) {
        if outcome.pass {
            continue;
        }
        if let Some(warnings) = outcome.warnings.take() {
            record_warnings(corpus, case, warnings, &mut matrices)?;
            if outcome.actual.is_none() {
                outcome.pass = true;
                count += 1;
                continue;
            }
        }
        let Some(actual) = outcome.actual.take() else {
            continue;
        };
        match &case.script {
            Script::Dir { dir, .. } => {
                let (out, err) = (dir.join(EXPECTED_OUT), dir.join(EXPECTED_ERR));
                match actual {
                    Actual::Out(bytes) => {
                        fs::write(&out, bytes)?;
                        if err.exists() {
                            fs::remove_file(&err)?;
                        }
                    }
                    Actual::Err(code, message) => {
                        let code = code.unwrap_or_else(|| "*".to_owned());
                        fs::write(&err, format!("{code}\n{message}\n"))?;
                        if out.exists() {
                            fs::remove_file(&out)?;
                        }
                    }
                }
            }
            Script::Text(_) => {
                let (group, sub) = case
                    .id
                    .rsplit_once('/')
                    .context("a matrix case id has a group")?;
                let expectation = match actual {
                    Actual::Out(bytes) => match String::from_utf8(bytes) {
                        Ok(text) => serde_json::json!({ "out": text }),
                        Err(error) => serde_json::json!({
                            "out_b64": base64::engine::general_purpose::STANDARD
                                .encode(error.into_bytes())
                        }),
                    },
                    Actual::Err(code, message) => serde_json::json!({
                        "err": {"code": code.unwrap_or_else(|| "*".to_owned()), "message": message}
                    }),
                };
                matrices
                    .entry(corpus.join(group).join(MATRIX))
                    .or_default()
                    .push((sub.to_owned(), expectation));
            }
        }
        outcome.pass = true;
        count += 1;
    }
    for (path, expectations) in matrices {
        let text = fs::read_to_string(&path)?;
        let mut doc: serde_json::Value = serde_json::from_str(&text)?;
        let entries = doc
            .get_mut("cases")
            .and_then(|cases| cases.as_array_mut())
            .with_context(|| format!("{} has no cases", path.display()))?;
        for (sub, expectation) in expectations {
            let entry = entries
                .iter_mut()
                .find(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(sub.as_str()))
                .and_then(|entry| entry.as_object_mut())
                .with_context(|| format!("{} has no case {sub}", path.display()))?;
            if expectation.get("warn").is_some() {
                entry.remove("warn");
            } else {
                for key in ["out", "out_b64", "err"] {
                    entry.remove(key);
                }
            }
            if let Some(fields) = expectation.as_object() {
                for (key, value) in fields {
                    if !value.is_null() {
                        entry.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        let mut out = serde_json::to_string_pretty(&doc)?;
        out.push('\n');
        fs::write(&path, out)?;
    }
    Ok(count)
}

/// Rewrites the warnings a case expects: its `expected.warn`, removed when
/// there are none, or the `warn` list of a matrix sub-case, which is queued
/// in `matrices`.
fn record_warnings(
    corpus: &Path,
    case: &Case,
    warnings: Vec<Warning>,
    matrices: &mut BTreeMap<PathBuf, Vec<(String, serde_json::Value)>>,
) -> Result<()> {
    match &case.script {
        Script::Dir { dir, .. } => {
            let path = dir.join(EXPECTED_WARN);
            if warnings.is_empty() {
                if path.exists() {
                    fs::remove_file(&path)?;
                }
            } else {
                let text: String = warnings
                    .iter()
                    .map(|warning| format!("{} {}\n", warning.code, warning.message))
                    .collect();
                fs::write(&path, text)?;
            }
        }
        Script::Text(_) => {
            let (group, sub) = case
                .id
                .rsplit_once('/')
                .context("a matrix case id has a group")?;
            let list: Vec<serde_json::Value> = warnings
                .iter()
                .map(
                    |warning| serde_json::json!({"code": warning.code, "message": warning.message}),
                )
                .collect();
            // `null` removes the list.
            let value = if list.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::Value::Array(list)
            };
            matrices
                .entry(corpus.join(group).join(MATRIX))
                .or_default()
                .push((sub.to_owned(), serde_json::json!({ "warn": value })));
        }
    }
    Ok(())
}

/// `expected.warn`: one warning per line, its code and first message line.
fn parse_warnings(id: &str, text: &str) -> Result<Vec<Warning>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (code, message) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
            if !code.starts_with('L') || code.len() != 5 {
                bail!("{id}/{EXPECTED_WARN}: `{line}` does not start with a warning code");
            }
            Ok(Warning {
                code: code.to_owned(),
                message: message.trim().to_owned(),
            })
        })
        .collect()
}

fn parse_err(text: &str) -> Expected {
    let mut lines = text.lines();
    let code = lines.next().map(str::trim).unwrap_or("*");
    let message = lines.next().map(str::trim).filter(|line| !line.is_empty());
    Expected::Err {
        code: (code != "*" && !code.is_empty()).then(|| code.to_owned()),
        message: message.map(str::to_owned),
    }
}

/// Area and case names are lowercase kebab-case.
fn kebab(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn load_case(area: &str, name: &str, dir: &Path) -> Result<Case> {
    let id = format!("{area}/{name}");
    if !kebab(area) || !kebab(name) {
        bail!("{id}: area and case names are lowercase kebab-case");
    }
    let meta: serde_json::Value = match fs::read_to_string(dir.join(CASE_META)) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("{id}/{CASE_META}"))?,
        Err(_) => serde_json::Value::Null,
    };
    if let Some(object) = meta.as_object()
        && let Some(key) = object.keys().find(|key| {
            !["tags", "notes", "params", "flags", "spec", "claim"].contains(&key.as_str())
        })
    {
        bail!(
            "{id}/{CASE_META}: unknown key `{key}` (tags, notes, params, flags, spec and claim are allowed)"
        );
    }
    let flags = match meta.get("flags") {
        None => Vec::new(),
        Some(flags) => flags
            .as_array()
            .and_then(|flags| {
                flags
                    .iter()
                    .map(|flag| flag.as_str().filter(|flag| is_limit_flag(flag)))
                    .map(|flag| flag.map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
            .with_context(|| {
                format!(
                    "{id}/{CASE_META}: `flags` is a list of limit flags (`--max-…=N`, `--timeout=…`, `--stream`)"
                )
            })?,
    };
    let params = meta
        .get("params")
        .and_then(|params| params.as_object())
        .map(|params| {
            params
                .iter()
                .map(|(key, value)| {
                    let value = value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_owned);
                    (key.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default();
    let out = dir.join(EXPECTED_OUT);
    let err = dir.join(EXPECTED_ERR);
    let expected = match (out.is_file(), err.is_file()) {
        (true, false) => Expected::Out(fs::read(&out)?),
        (false, true) => parse_err(&fs::read_to_string(&err)?),
        _ => bail!("{id} needs exactly one of {EXPECTED_OUT} and {EXPECTED_ERR}"),
    };
    let warnings = match fs::read_to_string(dir.join(EXPECTED_WARN)) {
        Ok(text) => parse_warnings(&id, &text)?,
        Err(_) => Vec::new(),
    };
    let mut files: Vec<String> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .map(|path| file_name(&path))
        .filter(|name| {
            !name.starts_with('.')
                && ![SCRIPT, EXPECTED_OUT, EXPECTED_ERR, EXPECTED_WARN, CASE_META]
                    .contains(&name.as_str())
        })
        .collect();
    files.sort();
    let inputs = files
        .into_iter()
        .map(|file| {
            let input = file.split('.').next().unwrap_or(&file).to_owned();
            (input, file)
        })
        .collect();
    Ok(Case {
        id,
        area: area.to_owned(),
        script: Script::Dir {
            dir: dir.to_path_buf(),
            inputs,
            params,
            flags,
            modules: dir.join(MODULES).is_dir(),
        },
        expected,
        warnings,
    })
}

/// The flags a case may pass to `lina run`: its limits and `--stream`.
fn is_limit_flag(flag: &str) -> bool {
    flag == "--stream"
        || [
            "--max-depth=",
            "--max-steps=",
            "--max-string-size=",
            "--max-items=",
            "--max-output-size=",
            "--max-json-depth=",
            "--max-memory=",
            "--timeout=",
        ]
        .iter()
        .any(|prefix| flag.starts_with(prefix))
}

fn load_matrix(area: &str, group: &str, path: &Path, cases: &mut Vec<Case>) -> Result<()> {
    let text = fs::read_to_string(path)?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).with_context(|| format!("{}", path.display()))?;
    let entries = doc
        .get("cases")
        .and_then(|cases| cases.as_array())
        .with_context(|| format!("{} has no cases", path.display()))?;
    for entry in entries {
        let field = |key: &str| entry.get(key).and_then(|value| value.as_str());
        let sub = field("id").context("a matrix sub-case without an id")?;
        let id = format!("{area}/{group}/{sub}");
        let script = field("script")
            .with_context(|| format!("{id} has no script"))?
            .to_owned();
        let expected = if let Some(out) = field("out") {
            Expected::Out(out.as_bytes().to_vec())
        } else if let Some(out) = field("out_b64") {
            Expected::Out(base64::engine::general_purpose::STANDARD.decode(out)?)
        } else if let Some(err) = entry.get("err") {
            let code = err.get("code").and_then(|code| code.as_str());
            Expected::Err {
                code: code.filter(|code| *code != "*").map(str::to_owned),
                message: err
                    .get("message")
                    .and_then(|message| message.as_str())
                    .map(str::to_owned),
            }
        } else {
            bail!("{id} has no expectation");
        };
        let warnings = match entry.get("warn") {
            None => Vec::new(),
            Some(list) => list
                .as_array()
                .and_then(|list| {
                    list.iter()
                        .map(|warning| {
                            Some(Warning {
                                code: warning.get("code")?.as_str()?.to_owned(),
                                message: warning.get("message")?.as_str()?.to_owned(),
                            })
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .with_context(|| format!("{id}: `warn` is a list of {{code, message}}"))?,
        };
        cases.push(Case {
            id,
            area: area.to_owned(),
            script: Script::Text(script),
            expected,
            warnings,
        });
    }
    Ok(())
}

fn run_all(lina: &Path, cases: &[Case], options: &Options) -> Result<Vec<Outcome>> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Outcome>>> = cases.iter().map(|_| Mutex::new(None)).collect();
    let scratch = std::env::temp_dir().join(format!("lina-corpus-{}", std::process::id()));
    let result = std::thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for worker in 0..options.jobs {
            let dir = scratch.join(worker.to_string());
            let (next, slots) = (&next, &slots);
            workers.push(scope.spawn(move || -> Result<()> {
                fs::create_dir_all(&dir)?;
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(index) else {
                        return Ok(());
                    };
                    let outcome = run_case(lina, case, &dir, options.messages)?;
                    *slots[index].lock().expect("a worker panicked") = Some(outcome);
                }
            }));
        }
        for worker in workers {
            worker.join().expect("a corpus worker panicked")?;
        }
        Ok(())
    });
    let _ = fs::remove_dir_all(&scratch);
    result?;
    Ok(slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .expect("a worker panicked")
                .expect("every case ran")
        })
        .collect())
}

pub(crate) struct Run {
    pub(crate) status: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

fn run_case(lina: &Path, case: &Case, scratch: &Path, messages: bool) -> Result<Outcome> {
    let mut args: Vec<String> = vec!["run".into(), "-f".into(), SCRIPT.into()];
    let mut check: Vec<String> = vec!["check".into(), "--quiet".into()];
    let cwd = match &case.script {
        Script::Dir {
            dir,
            inputs,
            params,
            flags,
            modules,
        } => {
            args.extend(flags.iter().cloned());
            for (name, file) in inputs {
                args.push("-i".into());
                args.push(format!("{name}={file}"));
            }
            for (key, value) in params {
                args.push("-p".into());
                args.push(format!("{key}={value}"));
            }
            if *modules {
                for list in [&mut args, &mut check] {
                    list.push("--path".into());
                    list.push(MODULES.into());
                }
            }
            dir.clone()
        }
        Script::Text(text) => {
            fs::write(scratch.join(SCRIPT), text)?;
            scratch.to_path_buf()
        }
    };
    let run = spawn(lina, &args, &cwd)?;
    let outcome = judge(&case.expected, &run, messages);
    check.push(SCRIPT.into());
    let checked = spawn(lina, &check, &cwd)?;
    Ok(judge_warnings(outcome, &case.warnings, &checked, messages))
}

/// The warnings `lina check` printed: `file:line:column: warning[CODE]:
/// message` lines, ANSI colours removed.
fn warnings_of(stderr: &[u8]) -> Vec<Warning> {
    String::from_utf8_lossy(stderr)
        .lines()
        .filter_map(|raw| {
            let line = strip_ansi(raw);
            let (_, rest) = line.split_once("warning[")?;
            let (code, message) = rest.split_once("]:")?;
            Some(Warning {
                code: code.to_owned(),
                message: message.trim().to_owned(),
            })
        })
        .collect()
}

/// Adds the warnings to the outcome of a case's run: a case that gives
/// other warnings than it records fails.
fn judge_warnings(
    mut outcome: Outcome,
    expected: &[Warning],
    checked: &Run,
    messages: bool,
) -> Outcome {
    if checked.status.is_none() {
        outcome.pass = false;
        outcome.detail = format!("`lina check` gave no result after {}s", TIMEOUT.as_secs());
        return outcome;
    }
    if !outcome.pass && outcome.actual.is_none() {
        // The run itself gave no result.
        return outcome;
    }
    let actual = warnings_of(&checked.stderr);
    let same = actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(actual, expected)| {
            actual.code == expected.code && (!messages || actual.message == expected.message)
        });
    if same {
        return outcome;
    }
    let show = |warnings: &[Warning]| {
        if warnings.is_empty() {
            "none".to_owned()
        } else {
            warnings
                .iter()
                .map(|warning| format!("{} {}", warning.code, warning.message))
                .collect::<Vec<_>>()
                .join("; ")
        }
    };
    if outcome.pass {
        outcome.pass = false;
        outcome.detail = format!(
            "the warnings differ: expected {}, got {}",
            show(expected),
            show(&actual)
        );
    } else {
        outcome.detail = format!("{}; and the warnings differ", outcome.detail);
    }
    outcome.warnings = Some(actual);
    outcome
}

pub(crate) fn spawn(lina: &Path, args: &[String], cwd: &Path) -> Result<Run> {
    let mut command = if cfg!(unix) {
        let mut command = Command::new("nice");
        command.args(["-n", "15"]).arg(lina);
        command
    } else {
        Command::new(lina)
    };
    command
        .args(args)
        .current_dir(cwd)
        .envs(PINNED_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .with_context(|| format!("starting {}", lina.display()))?;
    let mut stdout = child.stdout.take().context("no stdout")?;
    let mut stderr = child.stderr.take().context("no stderr")?;
    let out_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let err_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        bytes
    });
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        let _ = sender.send(child.wait());
    });
    let status = match receiver.recv_timeout(TIMEOUT) {
        Ok(status) => status?.code(),
        Err(_) => {
            kill(pid);
            let _ = receiver.recv();
            None
        }
    };
    let _ = waiter.join();
    Ok(Run {
        status,
        stdout: out_reader.join().unwrap_or_default(),
        stderr: err_reader.join().unwrap_or_default(),
    })
}

#[cfg(unix)]
fn kill(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: `kill` takes plain integers; a stale pid at worst fails.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill(_pid: u32) {}

/// The code and message of the first `error[CODE]: message` line on
/// stderr, ANSI colours removed.
pub(crate) fn first_error(stderr: &[u8]) -> (Option<String>, String) {
    let text = String::from_utf8_lossy(stderr);
    let mut first_line = None;
    for raw in text.lines() {
        let line = strip_ansi(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("error[")
            && let Some((code, message)) = rest.split_once("]:")
        {
            return (Some(code.to_owned()), message.trim().to_owned());
        }
        first_line.get_or_insert_with(|| line.to_owned());
    }
    (None, first_line.unwrap_or_default())
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn judge(expected: &Expected, run: &Run, messages: bool) -> Outcome {
    let Some(status) = run.status else {
        return Outcome {
            pass: false,
            detail: format!("no result after {}s", TIMEOUT.as_secs()),
            diff: Vec::new(),
            message: None,
            actual: None,
            warnings: None,
        };
    };
    let actual = || {
        if status == 0 {
            Actual::Out(run.stdout.clone())
        } else {
            let (code, message) = first_error(&run.stderr);
            Actual::Err(code, message)
        }
    };
    let fail = |detail: String, diff: Vec<String>| Outcome {
        pass: false,
        detail,
        diff,
        message: None,
        actual: Some(actual()),
        warnings: None,
    };
    let pass = Outcome {
        pass: true,
        detail: String::new(),
        diff: Vec::new(),
        message: None,
        actual: None,
        warnings: None,
    };
    match expected {
        Expected::Out(want) => {
            if status != 0 {
                let (code, message) = first_error(&run.stderr);
                fail(
                    format!(
                        "expected output, got error[{}]: {message}",
                        code.as_deref().unwrap_or("?")
                    ),
                    Vec::new(),
                )
            } else if &run.stdout != want {
                fail("the output differs".into(), diff(want, &run.stdout))
            } else {
                pass
            }
        }
        Expected::Err { code, message } => {
            if status == 0 {
                let preview: String = String::from_utf8_lossy(&run.stdout)
                    .chars()
                    .take(120)
                    .collect();
                return fail(
                    format!(
                        "expected error[{}], got output: {}",
                        code.as_deref().unwrap_or("*"),
                        preview.replace('\n', "\\n")
                    ),
                    Vec::new(),
                );
            }
            let (actual_code, actual_message) = first_error(&run.stderr);
            if let Some(code) = code
                && actual_code.as_deref() != Some(code.as_str())
            {
                return fail(
                    format!(
                        "expected error[{code}], got error[{}]: {actual_message}",
                        actual_code.as_deref().unwrap_or("?")
                    ),
                    Vec::new(),
                );
            }
            if messages
                && let Some(message) = message
                && *message != actual_message
            {
                return Outcome {
                    message: Some(actual_message.clone()),
                    ..fail(
                        format!(
                            "the message differs: expected `{message}`, got `{actual_message}`"
                        ),
                        Vec::new(),
                    )
                };
            }
            pass
        }
    }
}

fn diff(expected: &[u8], actual: &[u8]) -> Vec<String> {
    let expected = String::from_utf8_lossy(expected);
    let actual = String::from_utf8_lossy(actual);
    let text = similar::TextDiff::from_lines(expected.as_ref(), actual.as_ref())
        .unified_diff()
        .context_radius(1)
        .header("expected", "actual")
        .to_string();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if lines.is_empty() {
        lines.push(format!(
            "(differs only in trailing bytes: expected {} bytes, got {})",
            expected.len(),
            actual.len()
        ));
    }
    if lines.len() > 14 {
        lines.truncate(14);
        lines.push("...".into());
    }
    lines
}
