//! `lina.lock`: what each dependency resolved to, with a checksum.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::Error;
use crate::toml::{self, Value};

/// The lockfile's file name.
pub const LOCK_FILE: &str = "lina.lock";

/// The lockfile format this crate reads and writes.
pub const LOCK_VERSION: i64 = 2;

/// A parsed `lina.lock`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lockfile {
    /// Entries by dependency name, sorted.
    pub dependencies: BTreeMap<String, LockEntry>,
}

/// One resolved dependency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockEntry {
    pub source: LockedSource,
    /// `sha256:` and the hex digest: of the jar for Maven dependencies, of
    /// the module files (see [`crate::tree_checksum`]) for the others.
    pub checksum: String,
    /// The version it resolved to: of the tag or the Maven version, when it
    /// reads as a semantic version.
    pub version: Option<String>,
    /// What the dependents asked for (`^1.2`, `tag:v1`, `1.0.0`), sorted.
    pub requirements: Vec<String>,
    /// The names of the dependencies its own `lina.toml` names, sorted.
    pub dependencies: Vec<String>,
    /// Whether the root manifest does not name it.
    pub transitive: bool,
    /// The dependencies that name it, sorted; the root project is not
    /// listed.
    pub required_by: Vec<String>,
}

impl LockEntry {
    /// An entry with only its source and checksum.
    pub fn new(source: LockedSource, checksum: String) -> LockEntry {
        LockEntry {
            source,
            checksum,
            version: None,
            requirements: Vec::new(),
            dependencies: Vec::new(),
            transitive: false,
            required_by: Vec::new(),
        }
    }
}

/// Where a dependency was fetched from, exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockedSource {
    Path {
        /// As the manifest writes it, with `/` separators.
        path: String,
    },
    Git {
        url: String,
        /// What was checked out: `default`, `rev:…`, `tag:…` or
        /// `branch:…`. A version requirement resolves to the `tag:…` it
        /// picked.
        reference: String,
        subdir: Option<String>,
        /// The full commit hash checked out.
        commit: String,
    },
    Maven {
        /// `group:artifact:version[:classifier]`, with the resolved version.
        coordinates: String,
        /// The jar's URL in the manifest's repository.
        url: String,
    },
}

/// A path as the lockfile writes it.
pub(crate) fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

impl Lockfile {
    /// Reads a lockfile; `None` when there is none.
    pub fn read(path: &Path) -> Result<Option<Lockfile>, Error> {
        match std::fs::read_to_string(path) {
            Ok(text) => Lockfile::parse(&text)
                .map(Some)
                .map_err(|(line, message)| Error::Lock {
                    path: path.to_owned(),
                    line,
                    message,
                }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Error::io(path, error)),
        }
    }

    pub fn parse(text: &str) -> Result<Lockfile, (usize, String)> {
        let root = toml::parse(text).map_err(|error| (error.line, error.message))?;
        match root.get("version") {
            Some((_, Value::Integer(LOCK_VERSION))) => {}
            Some((line, _)) => {
                return Err((
                    *line,
                    format!(
                        "unsupported lockfile version; this Lina writes version {LOCK_VERSION}"
                    ),
                ));
            }
            None => return Err((0, "the lockfile has no `version`".to_owned())),
        }
        let mut lock = Lockfile::default();
        for (key, (line, value)) in &root {
            match (key.as_str(), value) {
                ("version", _) => {}
                ("dependencies", Value::Table(table)) => {
                    for (name, (line, value)) in table {
                        let Value::Table(entry) = value else {
                            return Err((*line, format!("`{name}` is not a table")));
                        };
                        let text = |key: &str| -> Result<Option<String>, (usize, String)> {
                            match entry.get(key) {
                                None => Ok(None),
                                Some((_, Value::String(text))) => Ok(Some(text.clone())),
                                Some((line, _)) => {
                                    Err((*line, format!("`{key}` of `{name}` is not a string")))
                                }
                            }
                        };
                        let required = |key: &str| {
                            text(key)?.ok_or_else(|| (*line, format!("`{name}` has no `{key}`")))
                        };
                        let list = |key: &str| -> Result<Vec<String>, (usize, String)> {
                            match entry.get(key) {
                                None => Ok(Vec::new()),
                                Some((line, Value::Array(items))) => items
                                    .iter()
                                    .map(|item| match item {
                                        Value::String(text) => Ok(text.clone()),
                                        _ => Err((
                                            *line,
                                            format!(
                                                "`{key}` of `{name}` is not an array of strings"
                                            ),
                                        )),
                                    })
                                    .collect(),
                                Some((line, _)) => Err((
                                    *line,
                                    format!("`{key}` of `{name}` is not an array of strings"),
                                )),
                            }
                        };
                        let transitive = match entry.get("transitive") {
                            None => false,
                            Some((_, Value::Boolean(flag))) => *flag,
                            Some((line, _)) => {
                                return Err((
                                    *line,
                                    format!("`transitive` of `{name}` is not a boolean"),
                                ));
                            }
                        };
                        let source = match required("source")?.as_str() {
                            "path" => LockedSource::Path {
                                path: required("path")?,
                            },
                            "git" => LockedSource::Git {
                                url: required("git")?,
                                reference: required("reference")?,
                                subdir: text("subdir")?,
                                commit: required("commit")?,
                            },
                            "maven" => LockedSource::Maven {
                                coordinates: required("maven")?,
                                url: required("url")?,
                            },
                            other => {
                                return Err((
                                    *line,
                                    format!("unknown source `{other}` of `{name}`"),
                                ));
                            }
                        };
                        let checksum = required("checksum")?;
                        if !valid_checksum(&checksum) {
                            return Err((
                                entry["checksum"].0,
                                format!(
                                    "the checksum of `{name}` is not `sha256:` and 64 hex digits"
                                ),
                            ));
                        }
                        let entry = LockEntry {
                            source,
                            checksum,
                            version: text("version")?,
                            requirements: list("requirements")?,
                            dependencies: list("dependencies")?,
                            transitive,
                            required_by: list("required-by")?,
                        };
                        lock.dependencies.insert(name.clone(), entry);
                    }
                }
                _ => return Err((*line, format!("unexpected `{key}` in the lockfile"))),
            }
        }
        Ok(lock)
    }

    /// The lockfile's text, in version [`LOCK_VERSION`]; parsing it gives
    /// back the same lockfile.
    pub fn to_text(&self) -> String {
        let mut out = String::from("# Written by `lina fetch`. Do not edit.\n");
        let _ = writeln!(out, "version = {LOCK_VERSION}");
        for (name, entry) in &self.dependencies {
            let _ = writeln!(out, "\n[dependencies.{}]", toml::key(name));
            let mut field = |key: &str, value: &str| {
                let _ = writeln!(out, "{key} = {}", toml::quote(value));
            };
            match &entry.source {
                LockedSource::Path { path } => {
                    field("source", "path");
                    field("path", path);
                }
                LockedSource::Git {
                    url,
                    reference,
                    subdir,
                    commit,
                } => {
                    field("source", "git");
                    field("git", url);
                    field("reference", reference);
                    if let Some(subdir) = subdir {
                        field("subdir", subdir);
                    }
                    field("commit", commit);
                }
                LockedSource::Maven { coordinates, url } => {
                    field("source", "maven");
                    field("maven", coordinates);
                    field("url", url);
                }
            }
            if let Some(version) = &entry.version {
                field("version", version);
            }
            list(&mut out, "requirements", &entry.requirements);
            list(&mut out, "dependencies", &entry.dependencies);
            if entry.transitive {
                let _ = writeln!(out, "transitive = true");
            }
            list(&mut out, "required-by", &entry.required_by);
            let _ = writeln!(out, "checksum = {}", toml::quote(&entry.checksum));
        }
        out
    }
}

/// `key = ["a", "b"]`, or nothing for an empty list.
fn list(out: &mut String, key: &str, items: &[String]) {
    if !items.is_empty() {
        let items: Vec<String> = items.iter().map(|item| toml::quote(item)).collect();
        let _ = writeln!(out, "{key} = [{}]", items.join(", "));
    }
}

fn valid_checksum(checksum: &str) -> bool {
    checksum.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checksum(digit: char) -> String {
        format!("sha256:{}", digit.to_string().repeat(64))
    }

    #[test]
    fn round_trips() {
        let mut lock = Lockfile::default();
        lock.dependencies.insert(
            "local".into(),
            LockEntry::new(
                LockedSource::Path {
                    path: "../lib".into(),
                },
                checksum('a'),
            ),
        );
        lock.dependencies.insert(
            "strings".into(),
            LockEntry {
                version: Some("1.4.0".into()),
                requirements: vec!["^1.2".into(), "^1.3".into()],
                dependencies: vec!["with.dot".into()],
                ..LockEntry::new(
                    LockedSource::Git {
                        url: "https://example.com/s.git".into(),
                        reference: "tag:v1.4.0".into(),
                        subdir: Some("src".into()),
                        commit: "0123456789abcdef0123456789abcdef01234567".into(),
                    },
                    checksum('b'),
                )
            },
        );
        lock.dependencies.insert(
            "with.dot".into(),
            LockEntry {
                transitive: true,
                required_by: vec!["strings".into()],
                ..LockEntry::new(
                    LockedSource::Maven {
                        coordinates: "org.acme:lib:1.0".into(),
                        url: "https://repo/org/acme/lib/1.0/lib-1.0.jar".into(),
                    },
                    checksum('c'),
                )
            },
        );
        let text = lock.to_text();
        assert_eq!(Lockfile::parse(&text).unwrap(), lock);
        assert!(text.contains("version = 2\n"), "{text}");
        assert!(text.contains("[dependencies.\"with.dot\"]"), "{text}");
        assert!(
            text.contains("requirements = [\"^1.2\", \"^1.3\"]\ndependencies = [\"with.dot\"]"),
            "{text}"
        );
        assert!(
            text.contains("transitive = true\nrequired-by = [\"strings\"]"),
            "{text}"
        );
    }

    #[test]
    fn rejects_bad_lockfiles() {
        let cases = [
            ("", "no `version`"),
            ("version = 1", "unsupported lockfile version"),
            ("version = 3", "unsupported lockfile version"),
            (
                "version = 2\n[dependencies.a]\nsource = \"path\"\n",
                "has no `path`",
            ),
            (
                "version = 2\n[dependencies.a]\nsource = \"svn\"\nchecksum = \"x\"",
                "unknown source",
            ),
            (
                "version = 2\n[dependencies.a]\nsource = \"path\"\npath = \"x\"\nchecksum = \"md5:00\"",
                "not `sha256:`",
            ),
            (
                "version = 2\n[dependencies.a]\nsource = \"path\"\npath = \"x\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\ndependencies = [1]",
                "not an array of strings",
            ),
            (
                "version = 2\n[dependencies.a]\nsource = \"path\"\npath = \"x\"\nchecksum = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\ntransitive = \"yes\"",
                "not a boolean",
            ),
            ("version = 2\nextra = 1", "unexpected `extra`"),
        ];
        for (text, message) in cases {
            let (_, error) = Lockfile::parse(text).unwrap_err();
            assert!(error.contains(message), "{text}: {error}");
        }
    }
}
