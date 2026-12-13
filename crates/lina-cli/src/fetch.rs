//! `lina fetch [DIR] [--locked] [--update]`: fetches the dependencies of
//! the project whose `lina.toml` is in DIR (default: the current directory)
//! or above it, and writes `lina.lock`. See `docs/packages.md`.
//!
//! Also the hook that gives `lina run`, `lina check` and the other
//! commands that compile a script file the module roots of its project's
//! dependencies.

use std::path::{Path, PathBuf};

use clap::Args;
use lina_packages::{FetchOptions, Project};

use crate::diagnostics::Exit;

#[derive(Debug, Args)]
pub struct FetchArgs {
    /// Find lina.toml in this directory or one of its parents
    #[arg(default_value = ".")]
    dir: PathBuf,
    /// Fail if lina.lock would change
    #[arg(long, conflicts_with = "update")]
    locked: bool,
    /// Resolve version ranges, git branches and tags again, ignoring lina.lock
    #[arg(long)]
    update: bool,
}

pub fn main(args: FetchArgs) -> Exit {
    let options = FetchOptions {
        locked: args.locked,
        update: args.update,
        ..FetchOptions::from_env()
    };
    let dir = args.dir;
    let project = match Project::find(&dir) {
        Ok(Some(project)) => project,
        Ok(None) => {
            eprintln!(
                "no lina.toml in {} or above it",
                std::path::absolute(&dir).unwrap_or(dir).display()
            );
            return Exit::Usage;
        }
        Err(error) => {
            eprintln!("{error}");
            return Exit::Script;
        }
    };
    match project.fetch(&options) {
        Ok(report) => {
            for (name, root) in &report.roots {
                let entry = report.lock.dependencies.get(name);
                let version = entry
                    .and_then(|entry| entry.version.as_deref())
                    .map(|version| format!(" {version}"))
                    .unwrap_or_default();
                let transitive = if entry.is_some_and(|entry| entry.transitive) {
                    " (transitive)"
                } else {
                    ""
                };
                outln!("fetched {name}{version}{transitive}: {}", root.display());
            }
            if report.lock_written {
                outln!("wrote {}", project.lock_path().display());
            }
            Exit::Ok
        }
        Err(error) => {
            eprintln!("{error}");
            Exit::Script
        }
    }
}

/// The module roots for compiling `script`: `roots` (from `--path`), plus
/// the dependencies of the project the script belongs to. When `roots` is
/// empty and the project has dependencies, the script's directory comes
/// first, so its own modules still resolve as without a project.
pub(crate) fn with_project_roots(script: &Path, roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let project = Project::find(script).map_err(|error| error.to_string())?;
    let Some(project) = project else {
        return Ok(roots.to_vec());
    };
    let dependencies = project.module_roots().map_err(|error| error.to_string())?;
    if dependencies.is_empty() {
        return Ok(roots.to_vec());
    }
    let mut all = roots.to_vec();
    if all.is_empty() {
        let dir = script.parent().unwrap_or(Path::new(""));
        all.push(if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir.to_path_buf()
        });
    }
    all.extend(dependencies);
    Ok(all)
}
