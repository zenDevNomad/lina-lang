//! `xtask oracles`: differential tests of Lina against reference
//! implementations, run with the `lina` binary.
//!
//! Each area under `tests/oracles/<area>/` has an `oracle.py` (Python 3,
//! standard library only) that generates cases from a seed, runs them with
//! Lina, computes each expected result with a reference implementation
//! (Python's `decimal`, `zoneinfo`, `unicodedata`, ...) and prints one JSON
//! object per case on stdout:
//!
//! ```json
//! {"id": "add-0042", "kind": "add", "pass": false, "detail": "1.5 + 2 gave 3.4, expected 3.5"}
//! ```
//!
//! It is called as `python3 -I -B oracle.py --lina PATH --seed N --scratch DIR
//! [--count N]`, writes progress to stderr, and exits non-zero only when the
//! harness itself fails. Case ids must be stable for a given seed.
//!
//! The cases Lina fails today are listed with a reason in
//! `tests/oracles/<area>/known-failures.txt`, as `<case id> <reason>` or
//! `kind:<kind> <reason>` (any case of that kind may fail). With the default
//! seed the list is a ratchet: a failure that is not listed fails the run, and
//! so does a listed id or kind whose cases all pass. Another seed (`--seed N`
//! or `--seed random`) runs cases nobody has seen: an unlisted failure still
//! fails the run, but listed entries are not checked for passing.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

const ORACLES: &str = "tests/oracles";
const KNOWN_FAILURES: &str = "known-failures.txt";
const DEFAULT_SEED: u64 = 1;

#[derive(Deserialize)]
struct Outcome {
    id: String,
    kind: String,
    pass: bool,
    #[serde(default)]
    detail: String,
}

pub fn oracles(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut areas = Vec::new();
    let mut seed = DEFAULT_SEED;
    let mut count = None;
    let mut lina = None;
    let mut verbose = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--area" => areas.push(args.next().context("--area needs a value")?),
            "--seed" => {
                let value = args.next().context("--seed needs a value")?;
                seed = if value == "random" {
                    random_seed()
                } else {
                    value.parse().context("--seed needs a number or `random`")?
                };
            }
            "--count" => {
                count = Some(
                    args.next()
                        .context("--count needs a value")?
                        .parse::<u64>()?,
                )
            }
            "--lina" => lina = Some(PathBuf::from(args.next().context("--lina needs a path")?)),
            "--verbose" | "-v" => verbose = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    let root = crate::repo_root().join(ORACLES);
    let mut selected = Vec::new();
    for dir in sorted_dirs(&root)? {
        let name = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if dir.join("oracle.py").exists() && (areas.is_empty() || areas.contains(&name)) {
            selected.push((name, dir));
        }
    }
    if selected.is_empty() {
        if areas.is_empty() {
            bail!("no oracles under {ORACLES}/");
        }
        bail!("no oracle named {} under {ORACLES}/", areas.join(", "));
    }
    let lina = match lina {
        Some(path) => fs::canonicalize(&path).with_context(|| format!("{}", path.display()))?,
        None => crate::build_release_cli()?,
    };
    let ratchet = seed == DEFAULT_SEED;
    eprintln!(
        "xtask> oracles with seed {seed}{}",
        if ratchet {
            ""
        } else {
            " (unseen cases: listed failures are not checked for passing)"
        }
    );

    let mut broken = 0;
    for (area, dir) in selected {
        let outcomes = run_oracle(&area, &dir, &lina, seed, count)?;
        let known = known_failures(&dir, &outcomes)?;
        // Case ids belong to the default seed; under another seed only kinds apply.
        let is_known = |outcome: &Outcome| {
            (ratchet && known.contains_key(&outcome.id))
                || known.contains_key(&format!("kind:{}", outcome.kind))
        };

        let failed: Vec<&Outcome> = outcomes.iter().filter(|outcome| !outcome.pass).collect();
        let new: Vec<&&Outcome> = failed.iter().filter(|outcome| !is_known(outcome)).collect();
        let mut stale = Vec::new();
        if ratchet {
            for (entry, reason) in &known {
                let matching: Vec<&Outcome> = outcomes
                    .iter()
                    .filter(|outcome| match entry.strip_prefix("kind:") {
                        Some(kind) => outcome.kind == kind,
                        None => outcome.id == *entry,
                    })
                    .collect();
                if !matching.is_empty() && matching.iter().all(|outcome| outcome.pass) {
                    stale.push((entry, reason));
                }
            }
        }

        let mut kinds: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for outcome in &outcomes {
            let tally = kinds.entry(outcome.kind.as_str()).or_default();
            tally.0 += 1;
            if outcome.pass {
                tally.1 += 1;
            }
        }
        println!(
            "{area}: {} of {} cases pass; {} known failures listed",
            outcomes.len() - failed.len(),
            outcomes.len(),
            known.len()
        );
        if verbose {
            for (kind, (total, pass)) in &kinds {
                println!("  {kind:<32} {pass:>6} of {total:>6}");
            }
            for outcome in failed.iter().filter(|outcome| is_known(outcome)) {
                println!("  known {}: {}", outcome.id, outcome.detail);
            }
        }
        for outcome in &new {
            println!(
                "  FAIL {} [{}]: {}",
                outcome.id, outcome.kind, outcome.detail
            );
        }
        for (entry, reason) in &stale {
            println!(
                "  PASS {entry}: listed as failing ({reason}); remove it from {ORACLES}/{area}/{KNOWN_FAILURES}"
            );
        }
        broken += new.len() + stale.len();
    }
    if broken > 0 {
        bail!("{broken} oracle cases differ from the known failures (seed {seed})");
    }
    Ok(())
}

fn run_oracle(
    area: &str,
    dir: &Path,
    lina: &Path,
    seed: u64,
    count: Option<u64>,
) -> Result<Vec<Outcome>> {
    let scratch = std::env::temp_dir().join(format!("lina-oracle-{area}-{}", std::process::id()));
    fs::create_dir_all(&scratch)?;
    let mut command = Command::new("python3");
    command
        .args(["-I", "-B"])
        .arg(dir.join("oracle.py"))
        .arg("--lina")
        .arg(lina)
        .arg("--seed")
        .arg(seed.to_string())
        .arg("--scratch")
        .arg(&scratch);
    if let Some(count) = count {
        command.arg("--count").arg(count.to_string());
    }
    eprintln!("xtask> running the {area} oracle");
    let output = command
        .current_dir(crate::repo_root())
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .context("starting python3 (the oracles need Python 3.11 or newer)")?;
    let _ = fs::remove_dir_all(&scratch);
    if !output.status.success() {
        bail!("the {area} oracle failed with {}", output.status);
    }
    let mut outcomes = Vec::new();
    let mut ids = BTreeSet::new();
    for (number, line) in String::from_utf8(output.stdout)?.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let outcome: Outcome = serde_json::from_str(line)
            .with_context(|| format!("the {area} oracle's line {} is not a case", number + 1))?;
        if !ids.insert(outcome.id.clone()) {
            bail!("the {area} oracle reported `{}` twice", outcome.id);
        }
        outcomes.push(outcome);
    }
    if outcomes.is_empty() {
        bail!("the {area} oracle reported no cases");
    }
    Ok(outcomes)
}

/// `known-failures.txt`: one `<case id> <reason>` or `kind:<kind> <reason>`
/// per line; blank lines and lines starting with `#` are skipped.
fn known_failures(dir: &Path, outcomes: &[Outcome]) -> Result<BTreeMap<String, String>> {
    let path = dir.join(KNOWN_FAILURES);
    let mut known = BTreeMap::new();
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(known);
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (entry, reason) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if reason.trim().is_empty() {
            bail!("{}: `{entry}` needs a reason", path.display());
        }
        let exists = match entry.strip_prefix("kind:") {
            Some(kind) => outcomes.iter().any(|outcome| outcome.kind == kind),
            None => true,
        };
        if !exists {
            bail!("{}: no case has the kind in `{entry}`", path.display());
        }
        known.insert(entry.to_owned(), reason.trim().to_owned());
    }
    Ok(known)
}

fn sorted_dirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    dirs.retain(|path| path.is_dir());
    dirs.sort();
    Ok(dirs)
}

pub(crate) fn random_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    // Never the default seed, whose cases the known failures describe.
    u64::try_from(nanos % u128::from(u64::MAX)).unwrap_or(0) | 2
}
