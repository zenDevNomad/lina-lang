//! Checks that the error code reference lists every code the
//! sources define, and no code they do not.
//!
//! Codes are string literals of the form `"LP001"`, `"LC013"`, `"LR010"` or
//! `"LI003"` in `crates/*/src`. Any other literal that looks like an error
//! code, one or two capital letters and three or four digits (`"E1000"`),
//! is reported too: it can only be a code missing from the reference. The reference is `docs/error-codes.md`,
//! from which the website's error code page is generated; a code is listed
//! when a table row starts with it in backticks.
//!
//! It also checks the error kinds: the names of `kind::ALL` in
//! `crates/lina-runtime/src/error.rs` against the rows of the kinds table.
//!
//! And it checks that every documented code is tested. A code is covered
//! when a corpus case produces it (its `expected.err`, the `err` of a
//! matrix sub-case, or an `expected.warn` or matrix `warn` list), or when
//! `tests/error-codes.txt` names it, one code per line:
//!
//! ```text
//! LI004 crates/lina-cli/tests/cli.rs::host_errors_carry_their_codes the output is a host path
//! LR099 never a bug in the evaluator
//! ```
//!
//! A test named there must exist in that file and mention the code. `never`
//! marks a code that only a bug in Lina produces. A code the corpus
//! produces must not be listed too, so the list only holds what the corpus
//! cannot show.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const REFERENCE: &str = "docs/error-codes.md";
const KINDS_SOURCE: &str = "crates/lina-runtime/src/error.rs";
const TESTED_ELSEWHERE: &str = "tests/error-codes.txt";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// Every literal in `text` that looks like an error code: `"LP001"`, and
/// also `"E1000"` or `"XY123"`, one or two capital letters and three or
/// four digits.
fn codes_in(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut codes = Vec::new();
    for start in 0..bytes.len() {
        if bytes[start] != b'"' || (start > 0 && bytes[start - 1].is_ascii_alphanumeric()) {
            continue;
        }
        let rest = &bytes[start + 1..];
        let letters = rest
            .iter()
            .take_while(|byte| byte.is_ascii_uppercase())
            .count();
        let digits = rest[letters..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if (1..=2).contains(&letters)
            && (3..=4).contains(&digits)
            && rest.get(letters + digits) == Some(&b'"')
        {
            codes.push(String::from_utf8_lossy(&rest[..letters + digits]).into_owned());
        }
    }
    codes
}

/// Codes defined in the sources, with the first file that uses each.
pub fn source_codes(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("crates"))? {
        let src = entry?.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files)?;
        }
    }
    files.sort();
    let mut codes = BTreeMap::new();
    for file in files {
        let text = fs::read_to_string(&file)?;
        for code in codes_in(&text) {
            codes
                .entry(code)
                .or_insert_with(|| file.strip_prefix(root).unwrap_or(&file).to_path_buf());
        }
    }
    Ok(codes)
}

fn listed_codes(reference: &str) -> BTreeSet<String> {
    reference
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|rest| rest.split('`').next())
        .filter(|code| code.len() == 5 && code.starts_with('L'))
        .map(str::to_owned)
        .collect()
}

/// The kind names of the `kind` module: the string constants between
/// `pub mod kind` and its `ALL` list.
fn source_kinds(source: &str) -> BTreeSet<String> {
    let Some(start) = source.find("pub mod kind {") else {
        return BTreeSet::new();
    };
    let body = &source[start..];
    let body = &body[..body.find("pub const ALL").unwrap_or(body.len())];
    body.lines()
        .filter_map(|line| line.trim().strip_prefix("pub const "))
        .filter_map(|rest| rest.split('"').nth(1))
        .map(str::to_owned)
        .collect()
}

/// Kind names listed as table rows: `| `Name` | ...` with a PascalCase name.
fn listed_kinds(reference: &str) -> BTreeSet<String> {
    reference
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|rest| rest.split('`').next())
        .filter(|name| {
            name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric())
                && name.chars().any(|c| c.is_ascii_lowercase())
        })
        .map(str::to_owned)
        .collect()
}

/// The codes the corpus cases produce: the first line of every
/// `expected.err`, the code of every line of an `expected.warn`, and the
/// `err` and `warn` codes of matrix sub-cases.
fn corpus_codes(root: &Path) -> Result<BTreeSet<String>> {
    fn walk(dir: &Path, codes: &mut BTreeSet<String>) -> Result<()> {
        for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if path.is_dir() {
                walk(&path, codes)?;
            } else if name == "expected.err" {
                let text = fs::read_to_string(&path)?;
                codes.extend(text.lines().next().map(|line| line.trim().to_owned()));
            } else if name == "expected.warn" {
                let text = fs::read_to_string(&path)?;
                codes.extend(
                    text.lines()
                        .filter_map(|line| line.split_whitespace().next())
                        .map(str::to_owned),
                );
            } else if name == "matrix.json" {
                let text = fs::read_to_string(&path)?;
                let doc: serde_json::Value =
                    serde_json::from_str(&text).with_context(|| format!("{}", path.display()))?;
                for case in doc["cases"].as_array().into_iter().flatten() {
                    codes.extend(case["err"]["code"].as_str().map(str::to_owned));
                    for warning in case["warn"].as_array().into_iter().flatten() {
                        codes.extend(warning["code"].as_str().map(str::to_owned));
                    }
                }
            }
        }
        Ok(())
    }
    let mut codes = BTreeSet::new();
    walk(&root.join(crate::corpus::CORPUS), &mut codes)?;
    Ok(codes)
}

/// The body of the function `name` in `source`: from its `fn` line to the
/// closing brace at the same indentation.
fn function_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("fn {name}(");
    let start = source.find(&pattern)?;
    let line_start = source[..start].rfind('\n').map_or(0, |at| at + 1);
    let indent = &source[line_start..start];
    let indent = &indent[..indent.len() - indent.trim_start().len()];
    let close = format!("\n{indent}}}\n");
    let end = source[start..]
        .find(&close)
        .map_or(source.len(), |at| start + at + close.len());
    Some(&source[start..end])
}

/// Checks `tests/error-codes.txt` and that every listed code is covered.
/// Returns the problems found.
fn check_coverage(root: &Path, listed: &BTreeSet<String>) -> Result<Vec<String>> {
    let corpus = corpus_codes(root)?;
    let text = fs::read_to_string(root.join(TESTED_ELSEWHERE))
        .with_context(|| format!("reading {TESTED_ELSEWHERE}"))?;
    let mut problems = Vec::new();
    let mut elsewhere = BTreeSet::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("{TESTED_ELSEWHERE}:{}", number + 1);
        let mut words = line.splitn(3, char::is_whitespace);
        let (code, test, reason) = (
            words.next().unwrap_or(""),
            words.next().unwrap_or(""),
            words.next().unwrap_or("").trim(),
        );
        if !listed.contains(code) {
            problems.push(format!("{at}: `{code}` is not a documented code"));
            continue;
        }
        if !elsewhere.insert(code.to_owned()) {
            problems.push(format!("{at}: `{code}` is listed twice"));
        }
        if corpus.contains(code) {
            problems.push(format!(
                "{at}: a corpus case produces `{code}`; remove its line"
            ));
        }
        if reason.is_empty() {
            problems.push(format!("{at}: `{code}` needs a reason"));
        }
        if test == "never" {
            continue;
        }
        let Some((file, name)) = test.split_once("::") else {
            problems.push(format!(
                "{at}: `{test}` is neither `never` nor `<path>::<test>`"
            ));
            continue;
        };
        let Ok(source) = fs::read_to_string(root.join(file)) else {
            problems.push(format!("{at}: there is no file `{file}`"));
            continue;
        };
        match function_body(&source, name) {
            None => problems.push(format!("{at}: `{file}` has no test `{name}`")),
            Some(body) if !body.contains(code) => {
                problems.push(format!("{at}: the test `{name}` does not mention `{code}`"))
            }
            Some(_) => {}
        }
    }
    for code in listed {
        if !corpus.contains(code) && !elsewhere.contains(code) {
            problems.push(format!(
                "`{code}`: no corpus case produces it, and {TESTED_ELSEWHERE} does not list it"
            ));
        }
    }
    eprintln!(
        "xtask> error codes: {} produced by corpus cases, {} tested elsewhere",
        listed.iter().filter(|code| corpus.contains(*code)).count(),
        elsewhere.len()
    );
    Ok(problems)
}

pub fn error_codes(root: &Path) -> Result<()> {
    let source = fs::read_to_string(root.join(KINDS_SOURCE))
        .with_context(|| format!("reading {KINDS_SOURCE}"))?;
    let kinds = source_kinds(&source);
    let defined = source_codes(root)?;
    let reference =
        fs::read_to_string(root.join(REFERENCE)).with_context(|| format!("reading {REFERENCE}"))?;
    let listed = listed_codes(&reference);
    let missing: Vec<String> = defined
        .iter()
        .filter(|(code, _)| !listed.contains(*code))
        .map(|(code, file)| format!("{code} (used in {})", file.display()))
        .collect();
    let unknown: Vec<&String> = listed
        .iter()
        .filter(|code| !defined.contains_key(*code))
        .collect();
    eprintln!(
        "xtask> error codes: {} defined, {} listed in {REFERENCE}",
        defined.len(),
        listed.len()
    );
    // The never-caught kinds are named in the text, not in the table.
    let never_caught = ["LimitExceeded", "Cancelled", "Internal"];
    let listed_kinds = listed_kinds(&reference);
    let undocumented_kinds: Vec<&String> = kinds
        .iter()
        .filter(|kind| !listed_kinds.contains(*kind) && !never_caught.contains(&kind.as_str()))
        .collect();
    let unknown_kinds: Vec<&String> = listed_kinds
        .iter()
        .filter(|kind| !kinds.contains(*kind))
        .collect();
    for kind in &undocumented_kinds {
        eprintln!("xtask>   kind not documented: {kind}");
    }
    for kind in &unknown_kinds {
        eprintln!("xtask>   kind documented but not defined: {kind}");
    }
    if kinds.is_empty() {
        bail!("{KINDS_SOURCE} defines no error kinds");
    }
    if !missing.is_empty()
        || !unknown.is_empty()
        || !undocumented_kinds.is_empty()
        || !unknown_kinds.is_empty()
    {
        for code in &missing {
            eprintln!("xtask>   not documented: {code}");
        }
        for code in &unknown {
            eprintln!("xtask>   documented but not defined: {code}");
        }
        bail!("{REFERENCE} is out of date");
    }
    let problems = check_coverage(root, &listed)?;
    if !problems.is_empty() {
        for problem in &problems {
            eprintln!("xtask>   {problem}");
        }
        bail!("{} documented error codes are not tested", problems.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_code_literals() {
        assert_eq!(
            codes_in(r#"code: "LR010", x = "LQ001" "LI0x9" "LC013" "E1000" "abc" "UTF8""#),
            vec!["LR010", "LQ001", "LC013", "E1000"]
        );
        assert_eq!(
            listed_codes("| `LP001` | syntax |\n| Code | x |\n- `LR002` text\n"),
            BTreeSet::from(["LP001".to_owned()])
        );
        assert_eq!(
            source_kinds(
                "pub mod kind {\n    pub const A: &str = \"TypeMismatch\";\n    pub const ALL: &[(&str, &str)] = &[(A, \"x\")];\n}"
            ),
            BTreeSet::from(["TypeMismatch".to_owned()])
        );
        assert_eq!(
            listed_kinds("| `TypeMismatch` | `LR001` | x |\n| `LR001` | type |\n"),
            BTreeSet::from(["TypeMismatch".to_owned()])
        );
    }

    #[test]
    fn finds_function_bodies() {
        let source = "#[test]\nfn a() {\n    x(\"LI003\");\n}\n\nmod m {\n    fn b() {\n        y();\n    }\n}\n";
        assert_eq!(
            function_body(source, "a"),
            Some("fn a() {\n    x(\"LI003\");\n}\n")
        );
        assert_eq!(
            function_body(source, "b"),
            Some("fn b() {\n        y();\n    }\n")
        );
        assert_eq!(function_body(source, "c"), None);
    }
}
