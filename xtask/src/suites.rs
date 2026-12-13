//! `xtask suites`: runs Lina's readers against public conformance suites
//! for the formats they read, with the `lina` binary.
//!
//! Each suite is pinned to a commit or release and checked by SHA-256. It
//! is downloaded into `target/suites/` on first use, with `curl` and `tar`.
//! A case reads one document as `payload` and writes it as JSON (or, to
//! compare with the XML suite's canonical output, as XML):
//!
//! - a document the suite marks valid must be read, and give the value the
//!   suite records (when it records one);
//! - a document the suite marks invalid must fail with an error code;
//! - any other document must be read or fail with an error code.
//!
//! A run that panics, ends on a signal or runs past the time limit fails
//! whatever the case. Every case must pass except those listed, with a
//! reason, in `tests/suites/<suite>.txt`. A listed case that passes fails
//! the run too, so the list can only shrink.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::corpus::{self, Run};

const KNOWN_FAILURES: &str = "tests/suites";
const MAX_JOBS: usize = 3;
const SCRIPT: &str = "%lina 0.1\noutput application/json\n---\npayload\n";
/// `supportDtd=true` applies the internal subset where a document has one
/// and changes nothing where it has none; see [`xml_cases`].
const XML_SCRIPT: &str = "%lina 0.1\n\
    input payload application/xml supportDtd=true\n\
    output application/json\n---\npayload\n";
/// Writes what the reader read back as XML, to compare with the canonical
/// output: `nullValueOn="empty"` keeps whitespace-only text, `escapeCR`
/// keeps carriage returns, and `{(payload)}` drops the `docType` metadata
/// so that no `<!DOCTYPE>` is written.
const XML_CANONICAL_SCRIPT: &str = "%lina 0.1\n\
    input payload application/xml supportDtd=true, nullValueOn=\"empty\"\n\
    output application/xml writeDeclaration=false, indent=false, escapeCR=true\n\
    ---\n{(payload)}\n";
/// The CSV reader's defaults: a header row, `,` and `"`, no escape.
const CSV_SCRIPT: &str = "%lina 0.1\n\
    input payload application/csv\n\
    output application/json\n---\npayload\n";

#[derive(Clone, Copy)]
enum Kind {
    Json,
    Yaml,
    Xml,
    Csv,
}

struct Suite {
    name: &'static str,
    url: &'static str,
    sha256: &'static str,
    kind: Kind,
}

const SUITES: [Suite; 4] = [
    Suite {
        name: "json-test-suite",
        url: "https://github.com/nst/JSONTestSuite/archive/1ef36fa01286573e846ac449e8683f8833c5b26a.tar.gz",
        sha256: "32ab2fb37cc26679dbd9164dbb7053bcef10134643d53cb0cef45de7680dcdcc",
        kind: Kind::Json,
    },
    Suite {
        name: "yaml-test-suite",
        // The `data-2022-01-17` release.
        url: "https://github.com/yaml/yaml-test-suite/archive/6e6c296ae9c9d2d5c4134b4b64d01b29ac19ff6f.tar.gz",
        sha256: "cc4a08f9ccc1cb2e66f32b3f1192bf1f07b3175682bbb715bf709bafa70322d4",
        kind: Kind::Yaml,
    },
    Suite {
        name: "xml-conformance",
        // The W3C XML Conformance Test Suite, release 2013-09-23, the newest.
        url: "https://www.w3.org/XML/Test/xmlts20130923.tar.gz",
        sha256: "9b61db9f5dbffa545f4b8d78422167083a8568c59bd1129f94138f936cf6fc1f",
        kind: Kind::Xml,
    },
    Suite {
        name: "csv-spectrum",
        url: "https://github.com/max-mapper/csv-spectrum/archive/d30e80f8b99d2eecb3778f1d7b9ed1cb425502ec.tar.gz",
        sha256: "5b8ddb407b11fc44cf363041a5372c003adc801f13078a279ba726e81850a7ed",
        kind: Kind::Csv,
    },
];

enum Expect {
    /// Read the document; when the suite records its value, give it.
    Valid(Option<Value>),
    /// Read the document and give exactly this value, keys in this order.
    Exact(Value),
    /// Read the document, and write back as XML the elements, attributes
    /// and text of this canonical XML document.
    Canonical(String),
    Invalid,
    /// Read the document or fail with an error code.
    Either,
}

struct Case {
    id: String,
    input: PathBuf,
    script: &'static str,
    expect: Expect,
}

pub fn suites(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut names = Vec::new();
    let mut lina = None;
    let mut verbose = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--suite" => names.push(args.next().context("--suite needs a value")?),
            "--lina" => lina = Some(PathBuf::from(args.next().context("--lina needs a path")?)),
            "--verbose" | "-v" => verbose = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    let selected: Vec<&Suite> = SUITES
        .iter()
        .filter(|suite| {
            names.is_empty() || names.iter().any(|name| suite.name.contains(name.as_str()))
        })
        .collect();
    if selected.is_empty() {
        let known: Vec<_> = SUITES.iter().map(|suite| suite.name).collect();
        bail!("no suite selected; the suites are {}", known.join(", "));
    }
    let lina = match lina {
        Some(path) => fs::canonicalize(&path).with_context(|| format!("{}", path.display()))?,
        None => crate::build_release_cli()?,
    };

    let mut broken = 0;
    for suite in selected {
        let root = fetch(suite)?;
        let cases = match suite.kind {
            Kind::Json => json_cases(&root)?,
            Kind::Yaml => yaml_cases(&root)?,
            Kind::Xml => xml_cases(&root)?,
            Kind::Csv => csv_cases(&root)?,
        };
        let known = known_failures(suite, &cases)?;
        eprintln!(
            "xtask> running {} {} cases with {} ({MAX_JOBS} at a time)",
            cases.len(),
            suite.name,
            lina.display()
        );
        let failures = run_all(&lina, &cases)?;

        let mut new = Vec::new();
        let mut fixed = Vec::new();
        for (case, failure) in cases.iter().zip(&failures) {
            match (failure, known.get(&case.id)) {
                (Some(detail), None) => new.push((&case.id, detail)),
                (None, Some(reason)) => fixed.push((&case.id, reason)),
                (Some(detail), Some(reason)) if verbose => {
                    println!("  known {}: {detail} ({reason})", case.id)
                }
                _ => {}
            }
        }
        let failed = failures.iter().filter(|failure| failure.is_some()).count();
        println!(
            "{}: {} of {} cases pass; {} known failures",
            suite.name,
            cases.len() - failed,
            cases.len(),
            known.len()
        );
        for (id, detail) in &new {
            println!("  FAIL {id}: {detail}");
        }
        for (id, reason) in &fixed {
            println!(
                "  PASS {id}: listed as failing ({reason}); remove it from {KNOWN_FAILURES}/{}.txt",
                suite.name
            );
        }
        broken += new.len() + fixed.len();
    }
    if broken > 0 {
        bail!("{broken} suite cases differ from {KNOWN_FAILURES}/");
    }
    Ok(())
}

/// Downloads and unpacks a suite once, and returns its directory.
fn fetch(suite: &Suite) -> Result<PathBuf> {
    let base = crate::target_dir().join("suites");
    let dir = base.join(format!("{}-{}", suite.name, &suite.sha256[..12]));
    if dir.join(".complete").exists() {
        return Ok(dir);
    }
    fs::create_dir_all(&base)?;
    let archive = base.join(format!("{}.tar.gz", suite.name));
    eprintln!("xtask> downloading {}", suite.url);
    crate::run(
        &base,
        "curl",
        &[
            "-fsSL",
            "--retry",
            "3",
            "-o",
            path_str(&archive)?,
            suite.url,
        ],
    )?;
    let digest: String = Sha256::digest(fs::read(&archive)?)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if digest != suite.sha256 {
        let _ = fs::remove_file(&archive);
        bail!(
            "{} has SHA-256 {digest}, not the pinned {}",
            suite.url,
            suite.sha256
        );
    }
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    crate::run(
        &dir,
        "tar",
        &["-xzf", path_str(&archive)?, "--strip-components=1"],
    )?;
    fs::remove_file(&archive)?;
    fs::write(dir.join(".complete"), suite.url)?;
    Ok(dir)
}

fn path_str(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not UTF-8", path.display()))
}

/// JSONTestSuite: `test_parsing/{y,n,i}_*.json` must be read, must be
/// refused, or may be either.
fn json_cases(root: &Path) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    for entry in sorted_entries(&root.join("test_parsing"))? {
        let id = file_name(&entry);
        let expect = match id.split_once('_').map(|(prefix, _)| prefix) {
            // A valid document whose value serde_json cannot hold is still
            // checked for being read.
            Some("y") => Expect::Valid(serde_json::from_slice(&fs::read(&entry)?).ok()),
            Some("n") => Expect::Invalid,
            Some("i") => Expect::Either,
            _ => continue,
        };
        cases.push(Case {
            id,
            input: entry,
            script: SCRIPT,
            expect,
        });
    }
    Ok(cases)
}

/// yaml-test-suite: one directory per case (or per sub-case) holding
/// `in.yaml`, and `error` when the stream is invalid or `in.json` with its
/// documents. Lina reads an empty stream as `null` and several documents
/// as an array. A valid stream without `in.json` has no JSON form, such as
/// one with a collection as a mapping key. The `name/` and `tags/` trees
/// link back to the cases and are skipped.
fn yaml_cases(root: &Path) -> Result<Vec<Case>> {
    let mut dirs = Vec::new();
    for entry in case_dirs(root)? {
        if entry.join("in.yaml").exists() {
            dirs.push((file_name(&entry), entry));
        } else {
            for sub in case_dirs(&entry)? {
                if sub.join("in.yaml").exists() {
                    dirs.push((format!("{}/{}", file_name(&entry), file_name(&sub)), sub));
                }
            }
        }
    }
    let mut cases = Vec::new();
    for (id, dir) in dirs {
        let json = dir.join("in.json");
        let expect = if dir.join("error").exists() {
            Expect::Invalid
        } else if json.exists() {
            let text = fs::read_to_string(&json)?;
            let mut documents = serde_json::Deserializer::from_str(&text)
                .into_iter::<Value>()
                .collect::<Result<Vec<_>, _>>()
                .with_context(|| format!("reading {}", json.display()))?;
            Expect::Valid(Some(match documents.len() {
                0 => Value::Null,
                1 => documents.remove(0),
                _ => Value::Array(documents),
            }))
        } else {
            Expect::Either
        };
        cases.push(Case {
            id,
            input: dir.join("in.yaml"),
            script: SCRIPT,
            expect,
        });
    }
    Ok(cases)
}

/// XML tests whose outcome a rule of Lina's decides.
const XML_LINA_RULES: [&str; 3] = [
    // XML 1.0 §4.3.3 makes an encoding declaration that differs from the
    // byte order mark an error; in Lina the byte order mark wins over the
    // declaration (formats.md §5.3.2, "Encoding").
    // A UTF-8 BOM and `iso-8859-1`; a UTF-16 BOM and `utf-8`.
    "hst-lhs-007",
    "hst-lhs-008",
    // XML 1.0 §4.1 (WFC: Entity Declared) makes an undeclared entity only
    // a validity error once the internal subset references a parameter
    // entity. Lina refuses a reference it has no replacement text for
    // rather than drop it from the text, which is what reading would mean
    // (formats.md §5.3.2, "DTD"; design-principles.md, predictable
    // semantics).
    "rmt-e3e-13",
];

/// W3C XML Conformance Test Suite: `xmlconf.xml` includes, as external
/// entities, the files that list the tests; each `TEST` names a document
/// (`URI`, relative to its file) and its `TYPE`. Only the tests of XML 1.0
/// Fifth Edition and Namespaces in XML 1.0 are cases:
///
/// - a test of the XML 1.1 or Namespaces 1.1 recommendation, of `VERSION`
///   1.1 only, or of an `EDITION` other than the fifth (whose outcome the
///   fifth edition changed, mostly the characters allowed in names) is left
///   out.
///
/// Each case is read with `supportDtd=true`, which applies the internal
/// subset where the document has one (formats.md §5.3.2, "DTD") and
/// changes nothing where it has none. It also expands every internal
/// entity, so a document that is not well-formed only in an entity's
/// replacement text (XML 1.0 §4.3.2) is refused too. The cases are judged
/// by Lina's documented rules:
///
/// - `not-wf`: the document is not well-formed (XML 1.0 §2.1) or not
///   namespace-well-formed (Namespaces §7), so it must be refused.
/// - `valid` and `invalid`: the document is well-formed. Lina does not
///   validate, so it must read both (XML 1.0 §5.1 for non-validating
///   processors). When the test gives an `OUTPUT`, its canonical form, the
///   value read is written back as XML and must have the same elements,
///   attributes and text ([`same_xml`]).
/// - `error`: the processor may report the error or not (XML 1.0 §1.2,
///   "error"), so either outcome passes.
/// - `ENTITIES` other than `none`: the outcome depends on an external
///   entity or the external DTD subset. Lina never reads them and refuses
///   references to external entities (formats.md §5.1.10 and §5.3.2,
///   "DTD"), and a non-validating processor need not read them (XML 1.0
///   §5.1), so either outcome passes.
/// - `NAMESPACE="no"`: the test is for a processor that does not implement
///   namespaces. Lina reads elements and attributes with their namespaces
///   (formats.md §5.3.2, "Document model"), so either outcome passes.
/// - The tests in [`XML_LINA_RULES`], whose outcome a rule of Lina's
///   decides: either outcome passes.
fn xml_cases(root: &Path) -> Result<Vec<Case>> {
    let main = fs::read_to_string(root.join("xmlconf.xml"))?;
    let (subset, body) = main
        .split_once("<TESTSUITE")
        .context("xmlconf.xml has no TESTSUITE")?;
    let mut files = BTreeMap::new();
    for declaration in subset.split("<!ENTITY").skip(1) {
        let mut words = declaration.split_whitespace();
        if let (Some(name), Some("SYSTEM"), Some(path)) = (words.next(), words.next(), words.next())
        {
            files.insert(name, path.trim_end_matches('>').trim_matches('"'));
        }
    }
    let mut cases = Vec::new();
    for reference in body.split('&').skip(1) {
        let name = reference.split(';').next().unwrap_or_default();
        let file = root.join(files.get(name).with_context(|| {
            format!("xmlconf.xml includes `&{name};`, which it does not declare")
        })?);
        let dir = file.parent().context("a test list has no directory")?;
        let text = fs::read_to_string(&file)?;
        // An included file is a list of tests, not always with one root.
        let text = match text.strip_prefix("<?xml") {
            Some(rest) => rest.split_once("?>").map_or("", |(_, rest)| rest),
            None => &text,
        };
        let list = format!("<TESTCASES>{text}</TESTCASES>");
        let list = roxmltree::Document::parse(&list)
            .with_context(|| format!("reading {}", file.display()))?;
        for test in list.descendants().filter(|node| node.has_tag_name("TEST")) {
            let attribute = |name| test.attribute(name);
            let id = attribute("ID").context("a test has no ID")?;
            let has = |name, value| {
                attribute(name).is_some_and(|tokens: &str| {
                    tokens.split_whitespace().any(|token| token == value)
                })
            };
            if matches!(attribute("RECOMMENDATION"), Some("XML1.1" | "NS1.1"))
                || attribute("VERSION").is_some() && !has("VERSION", "1.0")
                || attribute("EDITION").is_some() && !has("EDITION", "5")
            {
                continue;
            }
            let input = dir.join(attribute("URI").context("a test has no URI")?);
            let either = attribute("NAMESPACE") == Some("no")
                || attribute("ENTITIES").is_some_and(|entities| entities != "none")
                || XML_LINA_RULES.contains(&id);
            let (script, expect) = match attribute("TYPE") {
                _ if either => (XML_SCRIPT, Expect::Either),
                Some("error") => (XML_SCRIPT, Expect::Either),
                Some("not-wf") => (XML_SCRIPT, Expect::Invalid),
                Some("valid" | "invalid") => match attribute("OUTPUT") {
                    Some(output) => (
                        XML_CANONICAL_SCRIPT,
                        Expect::Canonical(fs::read_to_string(dir.join(output))?),
                    ),
                    None => (XML_SCRIPT, Expect::Valid(None)),
                },
                other => bail!("test {id} has the type {other:?}"),
            };
            cases.push(Case {
                id: id.to_owned(),
                input,
                script,
                expect,
            });
        }
    }
    Ok(cases)
}

/// csv-spectrum: each `csvs/<name>.csv`, read with a header row, must give
/// the records in `json/<name>.json`, every value a String (formats.md
/// §5.4.2).
fn csv_cases(root: &Path) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    for entry in sorted_entries(&root.join("csvs"))? {
        let id = file_name(&entry);
        let Some(name) = id.strip_suffix(".csv") else {
            continue;
        };
        let json = root.join("json").join(format!("{name}.json"));
        let expected: Value = serde_json::from_slice(&fs::read(&json)?)
            .with_context(|| format!("reading {}", json.display()))?;
        let expect = match name {
            // The suite's JSON is wrong here: one object instead of an array
            // of records, and a phone number the CSV does not hold.
            "location_coordinates" => Expect::Valid(None),
            _ => Expect::Exact(expected),
        };
        cases.push(Case {
            id: name.to_owned(),
            input: entry,
            script: CSV_SCRIPT,
            expect,
        });
    }
    Ok(cases)
}

/// The directories in a directory, symbolic links left out.
fn case_dirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in sorted_entries(dir)? {
        if fs::symlink_metadata(&entry)?.is_dir() {
            dirs.push(entry);
        }
    }
    Ok(dirs)
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    Ok(entries)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `tests/suites/<suite>.txt`: one `<case id> <reason>` per line; blank
/// lines and lines starting with `#` are skipped.
fn known_failures(suite: &Suite, cases: &[Case]) -> Result<BTreeMap<String, String>> {
    let path = crate::repo_root()
        .join(KNOWN_FAILURES)
        .join(format!("{}.txt", suite.name));
    let mut known = BTreeMap::new();
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(known);
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (id, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let reason = reason.trim();
        if reason.is_empty() {
            bail!("{}: `{id}` needs a reason", path.display());
        }
        if !cases.iter().any(|case| case.id == id) {
            bail!("{}: `{id}` is not a case of {}", path.display(), suite.name);
        }
        known.insert(id.to_owned(), reason.to_owned());
    }
    Ok(known)
}

/// Runs every case and returns, per case, why it failed.
fn run_all(lina: &Path, cases: &[Case]) -> Result<Vec<Option<String>>> {
    let scratch = std::env::temp_dir().join(format!("lina-suites-{}", std::process::id()));
    fs::create_dir_all(&scratch)?;
    let mut scripts = BTreeMap::new();
    for case in cases {
        if !scripts.contains_key(case.script) {
            let path = scratch.join(format!("read{}.lina", scripts.len()));
            fs::write(&path, case.script)?;
            scripts.insert(case.script, path_str(&path)?.to_owned());
        }
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<String>>> = cases.iter().map(|_| Mutex::new(None)).collect();
    let result = std::thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = (0..MAX_JOBS)
            .map(|_| {
                let (next, slots, scripts, scratch) = (&next, &slots, &scripts, &scratch);
                scope.spawn(move || -> Result<()> {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(case) = cases.get(index) else {
                            return Ok(());
                        };
                        let args = [
                            "run".to_owned(),
                            "-f".to_owned(),
                            scripts[case.script].clone(),
                            "-i".to_owned(),
                            format!("payload={}", path_str(&case.input)?),
                        ];
                        let run = corpus::spawn(lina, &args, scratch)?;
                        *slots[index].lock().expect("a worker panicked") =
                            judge(&case.expect, &run);
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("a suite worker panicked")?;
        }
        Ok(())
    });
    let _ = fs::remove_dir_all(&scratch);
    result?;
    Ok(slots
        .into_iter()
        .map(|slot| slot.into_inner().expect("a worker panicked"))
        .collect())
}

/// Why a run does not meet the expectation, or `None` when it does.
fn judge(expect: &Expect, run: &Run) -> Option<String> {
    let stderr = String::from_utf8_lossy(&run.stderr);
    let Some(status) = run.status else {
        return Some("did not finish: timed out or ended on a signal".to_owned());
    };
    if stderr.contains("panicked") {
        return Some(format!(
            "panicked: {}",
            stderr.lines().next().unwrap_or_default()
        ));
    }
    let (code, message) = corpus::first_error(&run.stderr);
    match (expect, status) {
        (Expect::Valid(expected), 0) => {
            let expected = expected.as_ref()?;
            match serde_json::from_slice::<Value>(&run.stdout) {
                Ok(actual) if same(&actual, expected) => None,
                Ok(actual) => Some(format!(
                    "read {} instead of {}",
                    clip(&actual.to_string()),
                    clip(&expected.to_string())
                )),
                Err(error) => Some(format!("wrote output that is not JSON: {error}")),
            }
        }
        (Expect::Exact(expected), 0) => match serde_json::from_slice::<Value>(&run.stdout) {
            Ok(actual) if exact(&actual, expected) => None,
            Ok(actual) => Some(format!(
                "read {} instead of {}",
                clip(&actual.to_string()),
                clip(&expected.to_string())
            )),
            Err(error) => Some(format!("wrote output that is not JSON: {error}")),
        },
        (Expect::Canonical(expected), 0) => {
            same_xml(expected, &String::from_utf8_lossy(&run.stdout))
        }
        (Expect::Valid(_) | Expect::Exact(_) | Expect::Canonical(_), _) => {
            Some(format!("refused a valid document: {message}"))
        }
        (Expect::Invalid, 0) => Some("read an invalid document".to_owned()),
        (Expect::Either, 0) => None,
        (Expect::Invalid | Expect::Either, _) if code.is_none() => {
            Some(format!("failed without an error code: {message}"))
        }
        (Expect::Invalid | Expect::Either, _) => None,
    }
}

/// Equality of JSON values, numbers compared by value (`100` and `1E2`
/// are the same number) and objects regardless of key order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_i128(), y.as_i128()) {
            (Some(x), Some(y)) => x == y,
            _ => x.as_f64() == y.as_f64(),
        },
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

/// Why the XML Lina wrote differs from a canonical XML document, or `None`
/// when both have the same elements (by namespace and local name), the
/// same attributes in any order (namespace declarations aside) and the same
/// text. Lina's XML model has elements, attributes and text only
/// (formats.md §5.3.2, "Document model"), so comments and processing
/// instructions are left out; adjacent text and CDATA sections are one text.
fn same_xml(expected: &str, actual: &str) -> Option<String> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let expected = match roxmltree::Document::parse_with_options(expected, options) {
        Ok(document) => document,
        Err(error) => return Some(format!("the canonical output is not XML: {error}")),
    };
    let actual = match roxmltree::Document::parse_with_options(actual, options) {
        Ok(document) => document,
        Err(error) => return Some(format!("wrote XML that does not parse: {error}")),
    };
    element_diff(expected.root_element(), actual.root_element(), "")
}

fn element_diff(expected: roxmltree::Node, actual: roxmltree::Node, path: &str) -> Option<String> {
    let path = format!("{path}/{}", expected.tag_name().name());
    if expected.tag_name() != actual.tag_name() {
        return Some(format!(
            "{path}: read the element {:?} instead",
            actual.tag_name()
        ));
    }
    let attributes = |node: roxmltree::Node| {
        let mut attributes: Vec<_> = node
            .attributes()
            .map(|attribute| {
                let namespace = attribute.namespace().map(str::to_owned);
                (
                    namespace,
                    attribute.name().to_owned(),
                    attribute.value().to_owned(),
                )
            })
            .collect();
        attributes.sort();
        attributes
    };
    let (want, got) = (attributes(expected), attributes(actual));
    if want != got {
        return Some(format!(
            "{path}: read the attributes {got:?} instead of {want:?}"
        ));
    }
    let (want, got) = (content(expected), content(actual));
    for (want, got) in want.iter().zip(&got) {
        match (want, got) {
            (Content::Element(want), Content::Element(got)) => {
                if let Some(diff) = element_diff(*want, *got, &path) {
                    return Some(diff);
                }
            }
            (Content::Text(want), Content::Text(got)) if want == got => {}
            _ => {
                return Some(format!(
                    "{path}: read {} instead of {}",
                    got.describe(),
                    want.describe()
                ));
            }
        }
    }
    match want.len().cmp(&got.len()) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Less => {
            Some(format!("{path}: read {} more", got[want.len()].describe()))
        }
        std::cmp::Ordering::Greater => Some(format!(
            "{path}: read nothing instead of {}",
            want[got.len()].describe()
        )),
    }
}

enum Content<'a, 'input> {
    Element(roxmltree::Node<'a, 'input>),
    Text(String),
}

impl Content<'_, '_> {
    fn describe(&self) -> String {
        match self {
            Content::Element(node) => format!("the element <{}>", node.tag_name().name()),
            Content::Text(text) => format!("the text {}", clip(&format!("{text:?}"))),
        }
    }
}

/// The child elements and text of an element, adjacent text joined.
fn content<'a, 'input>(node: roxmltree::Node<'a, 'input>) -> Vec<Content<'a, 'input>> {
    let mut content = Vec::new();
    for child in node.children() {
        if child.is_element() {
            content.push(Content::Element(child));
        } else if let Some(text) = child.text().filter(|_| child.is_text()) {
            match content.last_mut() {
                Some(Content::Text(last)) => last.push_str(text),
                _ => content.push(Content::Text(text.to_owned())),
            }
        }
    }
    content
}

/// Equality of JSON values with object keys in the same order.
fn exact(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| exact(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((k, x), (l, y))| k == l && exact(x, y))
        }
        _ => a == b,
    }
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(80) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
