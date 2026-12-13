//! Share the source revision shown by `lina --version` and `lina-lsp --version`.
//!
//! `LINA_GIT_COMMIT` overrides the lookup (builds from a source archive have
//! no `.git`). Without either, the version line omits the commit.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn main() {
    println!("cargo:rerun-if-env-changed=LINA_GIT_COMMIT");
    // Cargo resolves this path from each package's manifest directory.
    println!("cargo:rerun-if-changed=../version.rs");
    let commit = match std::env::var("LINA_GIT_COMMIT") {
        Ok(commit) if !commit.trim().is_empty() => Some(commit.trim().to_owned()),
        _ => {
            // Rebuild when HEAD moves: HEAD itself and the branch it names.
            for name in ["HEAD", "packed-refs"] {
                if let Some(path) = git(&["rev-parse", "--git-path", name]) {
                    println!("cargo:rerun-if-changed={path}");
                }
            }
            if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
                && let Some(path) = git(&["rev-parse", "--git-path", &reference])
            {
                println!("cargo:rerun-if-changed={path}");
            }
            git(&["rev-parse", "HEAD"])
        }
    };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let line = match &commit {
        Some(commit) => {
            let short: String = commit.chars().take(12).collect();
            format!("{version} (commit {short})")
        }
        None => version,
    };
    println!("cargo:rustc-env=LINA_VERSION_LINE={line}");
}
