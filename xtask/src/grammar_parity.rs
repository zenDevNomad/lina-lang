//! `xtask grammar-parity`: the tree-sitter grammar against Lina's parser.
//!
//! Every script is parsed by `lina-parser` and by the tree-sitter grammar
//! in `tree-sitter-lina/`, and the two must agree on whether it is valid
//! syntax. Lina accepts a script when its parser reports no errors but
//! `LC001`, a declaration made twice, which belongs to a later stage. Tree-sitter accepts a script when its tree has no
//! `ERROR` or `MISSING` node.
//!
//! The scripts are every `.lina` file in the repository (but the inputs of
//! the `application/lina` reader's tests, which are data), every sub-case of
//! the corpus's matrix files, scripts generated from a seed (subtrees of one
//! script spliced into another, and tokens deleted, repeated, swapped or
//! inserted), and the formatter's output of every script Lina accepts.
//!
//! A mismatch has one of three kinds: `rejects` (Lina accepts, tree-sitter
//! does not: a grammar bug), `accepts:<message>@<token>` (tree-sitter
//! accepts what Lina rejects with that message, its `found …` part cut, at
//! that kind of token), and
//! `formatter` (Lina rejects the formatter's output). The mismatches known
//! today are listed with a reason in `tree-sitter-lina/test/expected-failures.txt`,
//! as `<case id> <reason>` or `kind:<kind> <reason>` (`kind:accepts:<message>@*`
//! for the message at any token). With the default seed
//! and case count the list is a ratchet: an unlisted mismatch fails the run,
//! and so does a listed case that matches no mismatch (a listed kind may
//! match none: the generated scripts splice the repository's scripts, so a
//! new script changes which kinds they hit). Another seed runs
//! cases nobody has seen: an unlisted mismatch still fails the run, but
//! listed entries are not checked for staleness.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use lina_syntax::{SyntaxKind, TokenKind};
use sha2::{Digest, Sha256};

use crate::concurrency::{SplitMix, parallel};
use crate::corpus::{self, Script};

const KNOWN_FAILURES: &str = "tree-sitter-lina/test/expected-failures.txt";
const DEFAULT_SEED: u64 = 1;
const DEFAULT_CASES: usize = 5000;

/// One script to parse with both parsers.
struct Input {
    id: String,
    source: String,
}

/// What the two parsers made of a script that they disagree on.
struct Mismatch {
    id: String,
    kind: String,
    detail: String,
    source: String,
}

pub fn grammar_parity(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut seed = DEFAULT_SEED;
    let mut cases = DEFAULT_CASES;
    let mut verbose = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seed" => {
                let value = args.next().context("--seed needs a value")?;
                seed = if value == "random" {
                    crate::oracles::random_seed()
                } else {
                    value.parse().context("--seed needs a number or `random`")?
                };
            }
            "--cases" => {
                cases = args
                    .next()
                    .context("--cases needs a value")?
                    .parse()
                    .context("--cases needs a number")?
            }
            "--verbose" | "-v" => verbose = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    let ratchet = seed == DEFAULT_SEED && cases == DEFAULT_CASES;
    eprintln!(
        "xtask> grammar parity with seed {seed} and {cases} generated scripts{}",
        if ratchet {
            ""
        } else {
            " (unseen cases: listed mismatches are not checked for staleness)"
        }
    );

    let root = crate::repo_root();
    let mut inputs = repository_scripts(root)?;
    let files = inputs.len();
    for case in corpus::discover(&root.join(corpus::CORPUS))? {
        if let Script::Text(source) = case.script {
            inputs.push(Input {
                id: format!("{}/{}", corpus::CORPUS, case.id),
                source,
            });
        }
    }
    let matrix = inputs.len() - files;
    let accepted: BTreeMap<u64, &str> = inputs[..files]
        .iter()
        .filter(|input| lina_accepts(&input.source).is_ok())
        .map(|input| (fingerprint(&input.id), input.source.as_str()))
        .collect();
    if accepted.is_empty() {
        bail!("Lina accepts none of the repository's scripts");
    }
    let mut seeds = SplitMix(seed);
    let generated: Vec<Input> = (0..cases)
        .map(|_| {
            let source = generate(&accepted, &mut SplitMix(seeds.next()));
            Input {
                id: format!("gen-{:016x}", fingerprint(&source)),
                source,
            }
        })
        .collect();
    inputs.extend(generated);

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let results = parallel(inputs.len(), threads, |index| compare(&inputs[index]));
    let mut mismatches = Vec::new();
    let mut formatted = 0;
    for result in results {
        formatted += usize::from(result.formatted);
        mismatches.extend(result.mismatches);
    }
    let total = inputs.len() + formatted;

    let known = known_failures(&root.join(KNOWN_FAILURES))?;
    let is_known = |mismatch: &Mismatch| {
        known.contains_key(&mismatch.id)
            || known
                .keys()
                .any(|entry| kind_matches(entry, &mismatch.kind))
    };
    let new: Vec<&Mismatch> = mismatches.iter().filter(|m| !is_known(m)).collect();
    let mut stale = Vec::new();
    if ratchet {
        // A kind names a class of mismatch, which the generated scripts hit
        // or miss as their source scripts change: only case entries go
        // stale.
        for (entry, reason) in known
            .iter()
            .filter(|(entry, _)| !entry.starts_with("kind:"))
        {
            if !mismatches
                .iter()
                .any(|m| m.id == *entry || kind_matches(entry, &m.kind))
            {
                stale.push((entry, reason));
            }
        }
    }

    println!(
        "grammar-parity: {} of {total} scripts agree ({files} files, {matrix} matrix cases, \
         {cases} generated, {formatted} formatted); {} known mismatches listed",
        total - mismatches.len(),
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
        if verbose || mismatch.id.starts_with("gen-") {
            for line in mismatch.source.lines() {
                println!("    | {line}");
            }
        }
    }
    for (entry, reason) in &stale {
        println!(
            "  PASS {entry}: listed as a mismatch ({reason}); remove it from {KNOWN_FAILURES}"
        );
    }
    let broken = new.len() + stale.len();
    if broken > 0 {
        bail!("{broken} scripts differ from the known grammar mismatches (seed {seed})");
    }
    Ok(())
}

/// The inputs of the `application/lina` reader's tests: data, which the
/// reader reads by its own rules, not scripts.
const READER_FIXTURES: &str = "crates/lina-formats/tests/fixtures/";

/// The tracked and new `.lina` files of the working tree, but the reader's
/// test inputs.
fn repository_scripts(root: &Path) -> Result<Vec<Input>> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .args(["--", "*.lina"])
        .current_dir(root)
        .output()
        .context("running `git ls-files`")?;
    if !output.status.success() {
        bail!("`git ls-files` failed with {}", output.status);
    }
    let files: BTreeSet<String> = String::from_utf8(output.stdout)?
        .split('\0')
        .filter(|file| {
            !file.is_empty() && !file.starts_with(READER_FIXTURES) && root.join(file).is_file()
        })
        .map(str::to_owned)
        .collect();
    let mut inputs = Vec::new();
    for file in files {
        let bytes = fs::read(root.join(&file)).with_context(|| format!("reading {file}"))?;
        // A file that is not UTF-8 is no script.
        if let Ok(source) = String::from_utf8(bytes) {
            inputs.push(Input { id: file, source });
        }
    }
    Ok(inputs)
}

struct Compared {
    mismatches: Vec<Mismatch>,
    /// Whether the formatter changed the script, which made a second case.
    formatted: bool,
}

fn compare(input: &Input) -> Compared {
    let mut mismatches = Vec::new();
    let lina = lina_accepts(&input.source);
    mismatches.extend(judge(&input.id, &input.source, &lina));
    let mut formatted = false;
    if lina.is_ok()
        && let Ok(output) = lina_formatter::format_source(&input.source)
        && output != input.source
    {
        formatted = true;
        let id = format!("{}#fmt", input.id);
        match lina_accepts(&output) {
            Ok(()) => mismatches.extend(judge(&id, &output, &Ok(()))),
            Err(error) => mismatches.push(Mismatch {
                id,
                kind: "formatter".to_owned(),
                detail: format!("Lina rejects the formatter's output: {error}"),
                source: output,
            }),
        }
    }
    Compared {
        mismatches,
        formatted,
    }
}

/// The mismatch of a script that Lina accepts (`Ok`) or rejects with the
/// message, if tree-sitter disagrees.
fn judge(id: &str, source: &str, lina: &Result<(), Rejection>) -> Option<Mismatch> {
    let tree_sitter = tree_sitter_error(source);
    let (kind, detail) = match (lina, tree_sitter) {
        (Ok(()), Some(error)) => ("rejects".to_owned(), format!("tree-sitter: {error}")),
        (Err(error), None) => (
            format!("accepts:{}", error.kind),
            format!("Lina rejects it: {}", error.message),
        ),
        _ => return None,
    };
    Some(Mismatch {
        id: id.to_owned(),
        kind,
        detail,
        source: source.to_owned(),
    })
}

/// Lina's first syntax error in a script.
struct Rejection {
    /// The message, with its line and column.
    message: String,
    /// The message up to `, found`, and the kind of token it is at, with
    /// spaces as dashes: `expected-expression@end-of-file`.
    kind: String,
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// `Ok` when Lina's parser reports no syntax error, else the first one.
fn lina_accepts(source: &str) -> Result<(), Rejection> {
    let parsed = lina_parser::parse(source);
    let Some(diagnostic) = parsed.diagnostics.iter().find(|diagnostic| {
        matches!(diagnostic.severity, lina_diagnostics::Severity::Error)
            && diagnostic.code.as_deref() != Some("LC001")
    }) else {
        return Ok(());
    };
    let (line, column) = line_column(source, diagnostic.span.start);
    let token = lina_lexer::lex(source)
        .tokens
        .into_iter()
        .find(|token| token.span.end > diagnostic.span.start || token.kind == TokenKind::Eof)
        .map_or(TokenKind::Eof, |token| token.kind);
    let message = diagnostic
        .message
        .split(", found")
        .next()
        .unwrap_or_default();
    let kind = format!("{message}@{}", token.described());
    Err(Rejection {
        message: format!("{} at {line}:{column}", diagnostic.message),
        kind: kind.split_whitespace().collect::<Vec<_>>().join("-"),
    })
}

thread_local! {
    static TREE_SITTER: RefCell<tree_sitter::Parser> = RefCell::new({
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_lina::LANGUAGE.into())
            .expect("the grammar's ABI version matches the tree-sitter crate");
        parser
    });
}

/// The first `ERROR` or `MISSING` node of the script's tree-sitter tree,
/// described, or `None` when the tree has neither.
fn tree_sitter_error(source: &str) -> Option<String> {
    let tree = TREE_SITTER.with(|parser| parser.borrow_mut().parse(source, None))?;
    let root = tree.root_node();
    if !root.has_error() {
        return None;
    }
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.is_error() || node.is_missing() {
            let at = node.start_position();
            let what = if node.is_missing() {
                format!("missing `{}`", node.kind())
            } else {
                let text = &source[node.byte_range()];
                let text: String = text.chars().take(30).collect();
                format!("ERROR at `{}`", text.replace('\n', "\\n"))
            };
            return Some(format!("{what} at {}:{}", at.row + 1, at.column + 1));
        }
        // Into the subtree only where the error is.
        if node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Some("an error the tree does not locate".to_owned());
            }
        }
    }
}

fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |line| line.chars().count())
        + 1;
    (line, column)
}

/// Independent of the Rust compiler, the platform and file enumeration.
fn fingerprint(text: &str) -> u64 {
    let digest = Sha256::digest(text.as_bytes());
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(bytes)
}

/// Consistent hashing: adding a file changes only picks in its interval.
/// Each generated script also has its own random stream, so changing a
/// splice cannot affect the following scripts.
fn pick_script<'a>(pool: &BTreeMap<u64, &'a str>, point: u64) -> &'a str {
    pool.range(point..)
        .next()
        .or_else(|| pool.first_key_value())
        .expect("the accepted script pool is nonempty")
        .1
}

/// A subtree of one script replaced by a subtree of another, or one token
/// deleted, repeated, swapped with the next or inserted from another script.
fn generate(pool: &BTreeMap<u64, &str>, random: &mut SplitMix) -> String {
    let host = pick_script(pool, random.next());
    let donor = pick_script(pool, random.next());
    let mut pick = |len: usize| (random.next() % len.max(1) as u64) as usize;
    let host_nodes = nodes(host);
    let donor_nodes = nodes(donor);
    let host_tokens = tokens(host);
    let donor_tokens = tokens(donor);
    let splice =
        |at: (usize, usize), with: &str| format!("{}{with}{}", &host[..at.0], &host[at.1..]);
    let operation = pick(6);
    match operation {
        // A subtree of the same kind from the donor, or from the host.
        0 | 1 if !host_nodes.is_empty() => {
            let (kind, start, end) = host_nodes[pick(host_nodes.len())];
            let mut same = of_kind(&donor_nodes, donor, kind);
            if same.is_empty() {
                same = of_kind(&host_nodes, host, kind);
            }
            splice((start, end), same[pick(same.len())])
        }
        // An expression of any kind in place of another.
        2 => {
            let host_exprs: Vec<_> = host_nodes.iter().filter(|node| is_expr(node.0)).collect();
            let donor_exprs: Vec<_> = donor_nodes.iter().filter(|node| is_expr(node.0)).collect();
            if host_exprs.is_empty() || donor_exprs.is_empty() {
                return host.to_owned();
            }
            let &&(_, start, end) = &host_exprs[pick(host_exprs.len())];
            let &&(_, from, to) = &donor_exprs[pick(donor_exprs.len())];
            splice((start, end), &donor[from..to])
        }
        _ if host_tokens.is_empty() => host.to_owned(),
        3 => {
            let (start, end) = host_tokens[pick(host_tokens.len())];
            splice((start, end), "")
        }
        4 => {
            let (start, end) = host_tokens[pick(host_tokens.len())];
            let text = &host[start..end];
            splice((start, end), &format!("{text} {text}"))
        }
        _ if pick(2) == 0 && host_tokens.len() > 1 => {
            let index = pick(host_tokens.len() - 1);
            let (first, second) = (host_tokens[index], host_tokens[index + 1]);
            format!(
                "{}{}{}{}{}",
                &host[..first.0],
                &host[second.0..second.1],
                &host[first.1..second.0],
                &host[first.0..first.1],
                &host[second.1..]
            )
        }
        _ => {
            let at = host_tokens[pick(host_tokens.len())].0;
            let text = match donor_tokens.get(pick(donor_tokens.len())) {
                Some(&(start, end)) => &donor[start..end],
                None => "(",
            };
            splice((at, at), &format!("{text} "))
        }
    }
}

/// The texts of the nodes of one kind.
fn of_kind<'a>(
    nodes: &[(SyntaxKind, usize, usize)],
    source: &'a str,
    kind: SyntaxKind,
) -> Vec<&'a str> {
    nodes
        .iter()
        .filter(|node| node.0 == kind)
        .map(|node| &source[node.1..node.2])
        .collect()
}

fn is_expr(kind: SyntaxKind) -> bool {
    format!("{kind:?}").ends_with("Expr")
}

/// The nodes of a script's syntax tree below the file, by kind and byte
/// range.
fn nodes(source: &str) -> Vec<(SyntaxKind, usize, usize)> {
    lina_parser::parse_cst(source)
        .descendants()
        .filter(|node| !matches!(node.kind(), SyntaxKind::Root | SyntaxKind::SourceFile))
        .map(|node| {
            let range = node.text_range();
            (
                node.kind(),
                usize::from(range.start()),
                usize::from(range.end()),
            )
        })
        .filter(|(_, start, end)| start < end)
        .collect()
}

/// The byte ranges of a script's tokens other than spaces and comments.
fn tokens(source: &str) -> Vec<(usize, usize)> {
    lina_parser::parse_cst(source)
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| {
            !matches!(
                token.kind(),
                SyntaxKind::Whitespace
                    | SyntaxKind::Newline
                    | SyntaxKind::Comment
                    | SyntaxKind::Eof
            )
        })
        .map(|token| {
            let range = token.text_range();
            (usize::from(range.start()), usize::from(range.end()))
        })
        .filter(|(start, end)| start < end)
        .collect()
}

/// Whether the entry `kind:<kind>` names this kind; `@*` at its end matches
/// any token.
fn kind_matches(entry: &str, kind: &str) -> bool {
    let Some(listed) = entry.strip_prefix("kind:") else {
        return false;
    };
    match listed.strip_suffix("@*") {
        Some(message) => kind
            .strip_prefix(message)
            .is_some_and(|rest| rest.starts_with('@')),
        None => listed == kind,
    }
}

/// The known mismatches: one `<case id> <reason>` or `kind:<kind> <reason>`
/// per line; blank lines and lines starting with `#` are skipped.
pub(crate) fn known_failures(path: &Path) -> Result<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut known = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (entry, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if reason.trim().is_empty() {
            bail!("{}: `{entry}` needs a reason", path.display());
        }
        if known
            .insert(entry.to_owned(), reason.trim().to_owned())
            .is_some()
        {
            bail!("{}: `{entry}` is listed twice", path.display());
        }
    }
    Ok(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_script_changes_only_picks_that_use_it() {
        let pool = BTreeMap::from([(10, "a"), (20, "b"), (30, "c")]);
        let mut larger = pool.clone();
        larger.insert(15, "x");
        for point in 0..=40 {
            let new = pick_script(&larger, point);
            if new != "x" {
                assert_eq!(pick_script(&pool, point), new);
            }
        }
        assert_eq!(pick_script(&pool, u64::MAX), "a");
    }

    #[test]
    fn selector_and_operator_boundaries_agree() {
        for source in [
            r#"x.* joinBy ", ""#,
            r#"x.*@ joinBy ", ""#,
            r#"x.*ns#"some name""#,
            r#"x.*#name"#,
            "x.*ns# local",
            "x.ns# local",
            "x is String || x is Number",
            "x is String && x is String",
            "type T = Number |\n  String\n---\n1",
            "type T = Number /* a */ | String\n---\n1",
            "type T = Number | -1\n---\n1",
            "x is {-| a: Number |-}",
            "x is {| a: Number |}",
            "x as Number {format: \"#\"}",
            r#"x.@ns#id"#,
            r#"({a: 1} update { .a -> 2 }).a"#,
            r#"(x is String) as String"#,
            "x as Number as String",
            "x update 9",
            r#"["pear", "Apple"] minBy payload update { .order.total.@unit! -> "EUR" }"#,
            "x map y with { a: 2 }",
            "x f mapping(1)",
            "x f /map/",
            "x is [1]",
            "x is realType(1)",
            "x is /* kind */ T",
            "x is module.T",
            "x is m::Foo::T",
            "x is -1",
            "x is \"ok\"",
            "x is true",
            "x is foo",
            "x is\nString",
            "var a = 1 output application/json\n---\na",
            "x f (map(xs, g))",
            "x f -1",
            "{ (<T>(x: T): T -> x): 1 }",
            "x is Number < 1",
            "x is T < other",
            "x is T<1",
            "x is T < Number >",
            "x is Type<String> && y is Array<P<Number>>",
            "[String is Type<String>, Number is Type<String>, String is Type]",
            "(x is Number) ++ \"!\"",
            "x..^encoding",
            r#"x with "replacement""#,
            "x with 0",
            "o transform (key): value",
            "o transform name: value",
            "match (x) { result matches /a/ -> result, matches -> 1 }",
            "output text/plain encoding=\"a;b\"\n---\n\"a\"",
            // Formats are validated after syntax parsing.
            "%lina 0.1\noutput ) application/json\n---\n1",
            "\u{feff}1 + 2",
            r#"/a\/b/"#,
            "x with { a: 2 } ?? x",
        ] {
            assert!(lina_accepts(source).is_ok(), "Lina rejected {source}");
            assert!(
                tree_sitter_error(source).is_none(),
                "tree-sitter rejected {source}"
            );
        }
        for source in [
            "{a: 1} update { .a -> 2 }.a",
            "x is String as String",
            "[String is Type<String> Number is Type<String>, String is Type]",
            "x is String / 0",
            "x.*ns#\nmap",
            "x.ns#\nfoo",
            "x is Type\n{ a: 2 }",
            "x as Number\n{ a: 2 }",
            "type T = Number\n  | String\n---\n1",
            "type T = Number\n  & String\n---\n1",
            "x.. ^encoding",
            "x.. @id",
            "x with with (x)",
            "x f map ((a) -> a)",
            "x f groupBy ((v) -> v)",
            "x f flatMap ((v) -> v)",
            "x f filter ((v) -> true)",
            "x f orderBy ((v) -> v)",
            "x f /* nested */ map ((v) -> v)",
            "match (p) { o if o is is { id: Number } -> o, _ -> null }",
            "[null is Nothing as String]",
            "{a: x is Number as String}",
            "x == if (ok) true else false",
            "match (x) { _ -> 1 } ?? 0",
            "x update { .a -> 1 } as String",
            "do { export var a = 1 --- a }",
            "match (x) { matches matches /a/ -> true }",
            r#"" 7" Number as"#,
            "output application/json; charset=UTF-8\n---\n1",
            "1 + \u{feff}2",
            r#"/abc\/"#,
        ] {
            assert!(lina_accepts(source).is_err(), "Lina accepted {source}");
            assert!(
                tree_sitter_error(source).is_some(),
                "tree-sitter accepted {source}"
            );
        }
    }
}
