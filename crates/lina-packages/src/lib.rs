//! Lina packages: a project's `lina.toml` manifest, its `lina.lock`
//! lockfile, and fetching the dependencies it names.
//!
//! A dependency is a directory of Lina (`.lina`) modules at their module
//! paths: `org/acme/Strings.lina` is the module
//! `org::acme::Strings`. It comes from a local directory, a git repository
//! (fetched with the `git` command line), or a jar in a Maven repository. A git or Maven dependency may
//! ask for a version range (`^1.2`, see [`version`]); a dependency with its
//! own `lina.toml` brings its dependencies along. [`Project::fetch`]
//! resolves the whole graph, records the exact sources, versions and
//! SHA-256 checksums in `lina.lock`, and verifies the checksums already
//! recorded there. [`Project::module_roots`] gives the directories a module
//! loader should search, one root per dependency, without touching the
//! network.
//!
//! See `docs/packages.md`.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

mod fetch;
pub mod lock;
pub mod manifest;
mod resolve;
pub mod toml;
pub mod version;

pub use fetch::{FetchOptions, FetchReport, tree_checksum};
pub use lock::{LOCK_FILE, LOCK_VERSION, LockEntry, LockedSource, Lockfile};
pub use manifest::{
    Artifact, Coordinates, Dependency, GitReference, MANIFEST_FILE, Manifest, MavenVersion,
};
pub use version::{Version, VersionReq};

/// The directory, under the project, that fetched dependencies go to.
pub const CACHE_DIR: &str = ".lina/deps";

/// Why a manifest, a lockfile or a fetch failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}:{line}: {message}", path.display())]
    Manifest {
        path: PathBuf,
        line: usize,
        message: String,
    },
    #[error("{}:{line}: {message}", path.display())]
    Lock {
        path: PathBuf,
        line: usize,
        message: String,
    },
    #[error("{}: {message}", path.display())]
    Io { path: PathBuf, message: String },
    #[error("cannot fetch the dependency `{name}`: {message}")]
    Fetch { name: String, message: String },
    #[error(
        "the checksum of the dependency `{name}` does not match lina.lock: expected {expected}, got {actual}"
    )]
    ChecksumMismatch {
        name: String,
        expected: String,
        actual: String,
    },
    #[error("cannot resolve the dependency `{name}`: {message}")]
    Conflict { name: String, message: String },
    #[error("the dependencies form a cycle: {cycle}")]
    Cycle { cycle: String },
    #[error("lina.lock is out of date ({reason}) and --locked forbids changing it")]
    LockOutdated { reason: String },
    #[error("the dependency `{name}` is not fetched{reason}; run `lina fetch`")]
    NotFetched { name: String, reason: String },
}

impl Error {
    pub(crate) fn io(path: &Path, error: std::io::Error) -> Error {
        Error::Io {
            path: path.to_owned(),
            message: error.to_string(),
        }
    }
}

/// Writes a project file in its own directory and replaces it in one
/// rename. Readers see either the old file or the complete new one.
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(contents)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.permissions().readonly() => {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "expected a writable regular file",
            ));
        }
        Ok(meta) => temp.as_file().set_permissions(meta.permissions())?,
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

/// A directory with a `lina.toml`.
#[derive(Clone, Debug)]
pub struct Project {
    /// The manifest's directory.
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl Project {
    /// The project that `start` (a file or a directory) belongs to: the
    /// nearest `lina.toml` in it or above it. `None` when there is none.
    pub fn find(start: &Path) -> Result<Option<Project>, Error> {
        let start = std::path::absolute(start).map_err(|error| Error::io(start, error))?;
        let mut dir = if start.is_dir() {
            Some(start.as_path())
        } else {
            start.parent()
        };
        while let Some(current) = dir {
            if current.join(MANIFEST_FILE).is_file() {
                return Project::open(current).map(Some);
            }
            dir = current.parent();
        }
        Ok(None)
    }

    /// The project whose manifest is `dir/lina.toml`.
    pub fn open(dir: &Path) -> Result<Project, Error> {
        let manifest = Manifest::read(&dir.join(MANIFEST_FILE))?;
        Ok(Project {
            dir: dir.to_owned(),
            manifest,
        })
    }

    pub fn lock_path(&self) -> PathBuf {
        self.dir.join(LOCK_FILE)
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.dir.join(CACHE_DIR)
    }

    pub fn read_lock(&self) -> Result<Option<Lockfile>, Error> {
        Lockfile::read(&self.lock_path())
    }

    /// Fetches every dependency, verifies the checksums in `lina.lock` and
    /// writes the lockfile when it changed.
    pub fn fetch(&self, options: &FetchOptions) -> Result<FetchReport, Error> {
        fetch::fetch(self, options)
    }

    /// The module roots of the dependencies, from what [`Project::fetch`]
    /// left on disk: the root manifest's dependencies in their (sorted)
    /// order, then their dependencies breadth-first, as `lina.lock`
    /// records them. Git and Maven dependencies must have been fetched for
    /// the manifest as it is now.
    pub fn module_roots(&self) -> Result<Vec<PathBuf>, Error> {
        let lock = self.read_lock()?.unwrap_or_default();
        let mut roots = Vec::new();
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::new();
        for (name, dependency) in &self.manifest.dependencies {
            seen.insert(name.clone());
            let entry = lock
                .dependencies
                .get(name)
                .filter(|entry| fetch::entry_satisfies(entry, dependency));
            let root = match (dependency, entry) {
                (_, Some(entry)) => {
                    queue.push_back(name.clone());
                    fetch::root_of_entry(self, name, entry)
                }
                // A local directory needs no fetch, unless it has
                // dependencies of its own.
                (Dependency::Path { path }, None) => {
                    let root = self.dir.join(path);
                    if !root.is_dir() {
                        return Err(Error::Fetch {
                            name: name.clone(),
                            message: format!("{} is not a directory", root.display()),
                        });
                    }
                    let manifest = root.join(MANIFEST_FILE);
                    if manifest.is_file() && !Manifest::read(&manifest)?.dependencies.is_empty() {
                        return Err(Error::NotFetched {
                            name: name.clone(),
                            reason: " with its dependencies".to_owned(),
                        });
                    }
                    root
                }
                (_, None) => {
                    return Err(Error::NotFetched {
                        name: name.clone(),
                        reason: " for the manifest as it is now".to_owned(),
                    });
                }
            };
            roots.push(checked_root(name, &root)?);
        }
        while let Some(name) = queue.pop_front() {
            let Some(entry) = lock.dependencies.get(&name) else {
                continue;
            };
            for dependency in &entry.dependencies {
                if !seen.insert(dependency.clone()) {
                    continue;
                }
                let Some(transitive) = lock.dependencies.get(dependency) else {
                    return Err(Error::NotFetched {
                        name: dependency.clone(),
                        reason: format!(" (`{name}` needs it, but lina.lock has no entry)"),
                    });
                };
                let root = fetch::root_of_entry(self, dependency, transitive);
                roots.push(checked_root(dependency, &root)?);
                queue.push_back(dependency.clone());
            }
        }
        Ok(roots)
    }
}

/// `root`, canonical, when it is a directory.
fn checked_root(name: &str, root: &Path) -> Result<PathBuf, Error> {
    if !root.is_dir() {
        return Err(Error::NotFetched {
            name: name.to_owned(),
            reason: format!(" ({} is not a directory)", root.display()),
        });
    }
    root.canonicalize().map_err(|error| Error::io(root, error))
}
