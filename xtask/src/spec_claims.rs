//! `xtask spec-claims`: the claims of the specification against Lina.
//!
//! Every concrete claim of `docs/spec/*.md` is checked in one of three ways:
//!
//! - A corpus case in `tests/corpus/spec/`, which the corpus runs. Its
//!   `case.json` names the section by key (`"spec": "dyn.null.bang"`) and
//!   quotes the claim (`"claim": "…"`). Here the key must name a section,
//!   and the quote must be the section's text: its parts, separated by
//!   ` … `, must appear in the section in that order, whitespace aside. A
//!   claim that is reworded in the specification fails the check until its
//!   case is updated.
//! - An equivalence in `tests/spec/equivalences.txt`, one per line:
//!   `<key> <A> ≡ <B>`, where `⏎` stands for a line break. Both sides must
//!   parse and lower to the same tree, spans and the mark of a call written
//!   infix aside: `a ?? b map f ≡ (a ?? b) map f`.
//! - A claim that cannot be executed (prose about the implementation, the
//!   output of the command line that the corpus does not compare) is listed
//!   in `tests/spec/skipped.txt` with the reason, as blocks of a key line and
//!   indented `claim:` and `skip:` lines. The claim is checked as a case's is.
//!
//! `tests/spec/coverage.md` lists the three per section, in the order of the
//! specification. The check fails when it is out of date; `--write`
//! rewrites it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

const SPEC_FILES: [&str; 7] = [
    "README.md",
    "lexical.md",
    "syntax.md",
    "static.md",
    "dynamic.md",
    "formats.md",
    "errors.md",
];
const CASES: &str = "tests/corpus/spec";
const EQUIVALENCES: &str = "tests/spec/equivalences.txt";
const SKIPPED: &str = "tests/spec/skipped.txt";
const COVERAGE: &str = "tests/spec/coverage.md";

/// A numbered section of the specification.
struct Section {
    key: String,
    title: String,
    chapter: &'static str,
    /// The text up to the next heading, its whitespace runs collapsed.
    text: String,
}

/// A claim and how it is checked.
enum Check {
    Case(String),
    Equivalence(String, String),
    Skipped(String),
}

pub fn spec_claims(root: &Path, mut args: impl Iterator<Item = String>) -> Result<()> {
    let write = match args.next().as_deref() {
        None => false,
        Some("--write") => true,
        Some(other) => bail!("unknown option `{other}` (spec-claims takes `--write`)"),
    };
    let sections = sections(root)?;
    let mut problems = Vec::new();
    let mut claims: BTreeMap<String, Vec<(String, Check)>> = BTreeMap::new();
    let section = |key: &str, problems: &mut Vec<String>, at: &str| {
        let found = sections.iter().find(|section| section.key == key);
        if found.is_none() {
            problems.push(format!("{at}: no section has the key `{key}`"));
        }
        found
    };

    for dir in sorted_dirs(&root.join(CASES))? {
        let name = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let at = format!("{CASES}/{name}");
        let meta: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(dir.join("case.json"))
                .with_context(|| format!("{at}/case.json"))?,
        )
        .with_context(|| format!("{at}/case.json"))?;
        let (Some(key), Some(claim)) = (
            meta.get("spec").and_then(|value| value.as_str()),
            meta.get("claim").and_then(|value| value.as_str()),
        ) else {
            problems.push(format!("{at}: case.json needs `spec` and `claim`"));
            continue;
        };
        if let Some(section) = section(key, &mut problems, &at) {
            check_quote(section, claim, &at, &mut problems);
        }
        claims
            .entry(key.to_owned())
            .or_default()
            .push((claim.to_owned(), Check::Case(name)));
    }

    let text = fs::read_to_string(root.join(EQUIVALENCES)).context(EQUIVALENCES)?;
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("{EQUIVALENCES}:{}", number + 1);
        let Some((key, rest)) = line.split_once(' ') else {
            problems.push(format!("{at}: expected `<key> <A> ≡ <B>`"));
            continue;
        };
        let Some((left, right)) = rest.split_once('≡') else {
            problems.push(format!("{at}: expected `<key> <A> ≡ <B>`"));
            continue;
        };
        let (left, right) = (left.trim(), right.trim());
        section(key, &mut problems, &at);
        match (lowered(left), lowered(right)) {
            (Ok(a), Ok(b)) if a == b => {}
            (Ok(_), Ok(_)) => problems.push(format!(
                "{at}: `{left}` and `{right}` lower to different trees"
            )),
            (Err(error), _) | (_, Err(error)) => problems.push(format!("{at}: {error}")),
        }
        claims.entry(key.to_owned()).or_default().push((
            String::new(),
            Check::Equivalence(left.to_owned(), right.to_owned()),
        ));
    }

    let text = fs::read_to_string(root.join(SKIPPED)).context(SKIPPED)?;
    for (at, key, claim, reason) in skipped(&text)? {
        let at = format!("{SKIPPED}:{at}");
        if let Some(section) = section(&key, &mut problems, &at) {
            check_quote(section, &claim, &at, &mut problems);
        }
        claims
            .entry(key)
            .or_default()
            .push((claim, Check::Skipped(reason)));
    }

    let coverage = coverage(&sections, &claims);
    let path = root.join(COVERAGE);
    if write {
        fs::write(&path, &coverage).with_context(|| format!("writing {COVERAGE}"))?;
    } else if fs::read_to_string(&path).unwrap_or_default() != coverage {
        problems.push(format!(
            "{COVERAGE} is out of date: run `cargo run -p xtask -- spec-claims --write`"
        ));
    }

    for problem in &problems {
        eprintln!("{problem}");
    }
    let counted = |pick: fn(&Check) -> bool| {
        claims
            .values()
            .flatten()
            .filter(|(_, check)| pick(check))
            .count()
    };
    eprintln!(
        "spec claims: {} cases, {} equivalences, {} skipped",
        counted(|check| matches!(check, Check::Case(_))),
        counted(|check| matches!(check, Check::Equivalence(..))),
        counted(|check| matches!(check, Check::Skipped(_))),
    );
    if !problems.is_empty() {
        bail!(
            "{} problem(s) with the specification's claims",
            problems.len()
        );
    }
    Ok(())
}

/// The numbered sections of the specification, in its order.
fn sections(root: &Path) -> Result<Vec<Section>> {
    let mut sections: Vec<Section> = Vec::new();
    for file in SPEC_FILES {
        let path = root.join("docs/spec").join(file);
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading docs/spec/{file}"))?;
        let mut body = String::new();
        for line in text.lines().chain(["# end"]) {
            if line.starts_with('#') {
                if let Some(last) = sections.last_mut()
                    && last.text.is_empty()
                {
                    last.text = collapse(&body);
                }
                body.clear();
                if let Some((title, rest)) = line.split_once("<a id=\"")
                    && let Some((key, _)) = rest.split_once('"')
                {
                    sections.push(Section {
                        key: key.to_owned(),
                        title: title.trim_start_matches('#').trim().to_owned(),
                        chapter: file,
                        text: String::new(),
                    });
                }
            } else {
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    Ok(sections)
}

/// `text` with every whitespace run made one space.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Checks that the parts of `claim`, separated by ` … `, appear in the
/// section in order.
fn check_quote(section: &Section, claim: &str, at: &str, problems: &mut Vec<String>) {
    let mut from = 0;
    for part in claim.split(" … ") {
        let part = collapse(part);
        if part.is_empty() {
            continue;
        }
        match section.text[from..].find(&part) {
            Some(found) => from += found + part.len(),
            None => {
                problems.push(format!(
                    "{at}: the claim is not in section `{}`: {part}",
                    section.key
                ));
                return;
            }
        }
    }
}

/// The tree `source` lowers to, without spans and the infix mark.
fn lowered(source: &str) -> Result<String, String> {
    let source = source.replace('⏎', "\n");
    let parsed = lina_lower::parse(&source);
    if let Some(error) = parsed.errors.first() {
        return Err(format!("`{source}` does not parse: {}", error.message));
    }
    let tree = format!("{:#?}", parsed.module);
    Ok(tree
        .lines()
        .filter(|line| !is_span_or_infix(line.trim()))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// `span: 0..12,`, `version_span: None,` and `infix: true,`: how the
/// source was written, not what it means.
fn is_span_or_infix(line: &str) -> bool {
    if line == "infix: true," || line == "infix: false," {
        return true;
    }
    let Some((field, value)) = line.split_once(": ") else {
        return false;
    };
    let range = |value: &str| {
        value
            .split_once("..")
            .is_some_and(|(a, b)| is_digits(a) && is_digits(b))
    };
    field.ends_with("span")
        && value
            .strip_suffix(',')
            .is_some_and(|value| value == "None" || range(value))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The blocks of `skipped.txt`: line, key, claim and reason.
fn skipped(text: &str) -> Result<Vec<(usize, String, String, String)>> {
    let mut out = Vec::new();
    let mut current: Option<(usize, String, Option<String>, Option<String>)> = None;
    let mut finish = |current: &mut Option<(usize, String, Option<String>, Option<String>)>| {
        if let Some((line, key, claim, reason)) = current.take() {
            match (claim, reason) {
                (Some(claim), Some(reason)) => out.push((line, key, claim, reason)),
                _ => bail!("{SKIPPED}:{line}: `{key}` needs a `claim:` and a `skip:` line"),
            }
        }
        Ok(())
    };
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(claim) = line.trim_start().strip_prefix("claim: ")
            && line.starts_with(' ')
        {
            if let Some(current) = &mut current {
                current.2 = Some(claim.to_owned());
            }
        } else if let Some(reason) = line.trim_start().strip_prefix("skip: ")
            && line.starts_with(' ')
        {
            if let Some(current) = &mut current {
                current.3 = Some(reason.to_owned());
            }
        } else {
            finish(&mut current)?;
            current = Some((number + 1, line.trim().to_owned(), None, None));
        }
    }
    finish(&mut current)?;
    Ok(out)
}

/// Quotes come from docs/spec, while the report lives in tests/spec.
/// Keep Lina expressions in code spans verbatim, including calls like `fs[key](1, 2)`.
fn coverage_quote(claim: &str, chapter: &str) -> String {
    let mut out = String::with_capacity(claim.len());
    for (i, span) in claim.split_inclusive('`').enumerate() {
        if i % 2 == 1 || !span.contains("](") {
            out.push_str(span);
            continue;
        }
        let mut prose = span
            .replace("](../", "](../../docs/")
            .replace("](#", &format!("](../../docs/spec/{chapter}#"));
        for file in SPEC_FILES {
            prose = prose.replace(&format!("]({file}"), &format!("](../../docs/spec/{file}"));
        }
        out.push_str(&prose);
    }
    out
}

/// The text of `coverage.md`.
fn coverage(sections: &[Section], claims: &BTreeMap<String, Vec<(String, Check)>>) -> String {
    let mut out = String::from(
        "# Specification claims\n\n\
         Each entry names a [test case](../corpus/spec/), checks an \
         [equivalence](equivalences.txt), or [explains why the check is skipped](skipped.txt). \
         The website tests the examples marked `<!-- test -->` separately.\n\n\
         Regenerate this report with `cargo run -p xtask -- spec-claims --write`.\n\n",
    );
    out.push_str("| Chapter | Cases | Equivalences | Skipped |\n| --- | --- | --- | --- |\n");
    for chapter in SPEC_FILES {
        let checks: Vec<&Check> = sections
            .iter()
            .filter(|section| section.chapter == chapter)
            .flat_map(|section| claims.get(&section.key).into_iter().flatten())
            .map(|(_, check)| check)
            .collect();
        let count = |pick: fn(&Check) -> bool| checks.iter().filter(|check| pick(check)).count();
        let _ = writeln!(
            out,
            "| [`{chapter}`](../../docs/spec/{chapter}) | {} | {} | {} |",
            count(|check| matches!(check, Check::Case(_))),
            count(|check| matches!(check, Check::Equivalence(..))),
            count(|check| matches!(check, Check::Skipped(_))),
        );
    }
    for section in sections {
        let Some(list) = claims.get(&section.key) else {
            continue;
        };
        let _ = write!(out, "\n## {} (`{}`)\n\n", section.title, section.key);
        for (claim, check) in list {
            let claim = coverage_quote(claim, section.chapter);
            let _ = match check {
                Check::Case(name) => writeln!(out, "- `{name}`: {claim}"),
                Check::Equivalence(left, right) => {
                    writeln!(out, "- equivalence: `{left}` ≡ `{right}`")
                }
                Check::Skipped(reason) => writeln!(out, "- skipped: {claim} ({reason})"),
            };
        }
    }
    out
}

fn sorted_dirs(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
    let mut dirs: Vec<_> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    Ok(dirs)
}

#[test]
fn coverage_links_follow_the_quoted_chapter() {
    let claim = "[here](#dyn.null), [types](syntax.md#syntax.types), [errors](../error-codes.md), \
                 [site](https://example.org/), `fs[key](1, 2)`, `[x](#literal)`";
    assert_eq!(
        coverage_quote(claim, "dynamic.md"),
        "[here](../../docs/spec/dynamic.md#dyn.null), [types](../../docs/spec/syntax.md#syntax.types), \
         [errors](../../docs/error-codes.md), [site](https://example.org/), `fs[key](1, 2)`, `[x](#literal)`"
    );
}
