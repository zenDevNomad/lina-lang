//! `lina.toml`: the project manifest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::toml::{self, Table, Value};
use crate::version::VersionReq;

/// The manifest's file name.
pub const MANIFEST_FILE: &str = "lina.toml";

/// The Maven repository used when a dependency names none.
pub const MAVEN_CENTRAL: &str = "https://repo1.maven.org/maven2";

/// A parsed `lina.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// Dependencies by name, sorted.
    pub dependencies: BTreeMap<String, Dependency>,
}

/// Where a dependency comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependency {
    /// A directory, relative to the manifest's directory.
    Path { path: PathBuf },
    Git {
        url: String,
        reference: GitReference,
        /// The directory inside the repository that holds the modules.
        subdir: Option<String>,
    },
    /// A jar from a Maven repository.
    Maven {
        artifact: Artifact,
        version: MavenVersion,
        repository: String,
    },
}

/// The version of a Maven dependency the manifest asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MavenVersion {
    /// Exactly this version, as Maven writes it.
    Exact(String),
    /// The highest version in the repository's `maven-metadata.xml` that
    /// satisfies the requirement.
    Range(VersionReq),
}

impl std::fmt::Display for MavenVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MavenVersion::Exact(version) => f.write_str(version),
            MavenVersion::Range(requirement) => write!(f, "{requirement}"),
        }
    }
}

/// `group:artifact`, with an optional classifier: a Maven artifact
/// without its version.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Artifact {
    pub group: String,
    pub artifact: String,
    pub classifier: Option<String>,
}

impl Artifact {
    /// The coordinates of `version` of the artifact.
    pub fn at(&self, version: &str) -> Coordinates {
        Coordinates {
            group: self.group.clone(),
            artifact: self.artifact.clone(),
            version: version.to_owned(),
            classifier: self.classifier.clone(),
        }
    }

    /// The path of the artifact's `maven-metadata.xml` in a repository.
    pub fn metadata_path(&self) -> String {
        format!(
            "{}/{}/maven-metadata.xml",
            self.group.replace('.', "/"),
            self.artifact
        )
    }
}

impl std::fmt::Display for Artifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.group, self.artifact)?;
        if let Some(classifier) = &self.classifier {
            write!(f, " (classifier {classifier})")?;
        }
        Ok(())
    }
}

/// The revision of a git dependency the manifest asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitReference {
    /// The remote's default branch.
    Default,
    Rev(String),
    Tag(String),
    Branch(String),
    /// The highest tag (`vX.Y.Z` or `X.Y.Z`) that satisfies the
    /// requirement.
    Version(VersionReq),
}

impl GitReference {
    /// The text recorded in the lockfile: `rev:…`, `tag:…`, `branch:…` or
    /// `default`.
    pub fn to_lock(&self) -> String {
        match self {
            GitReference::Default => "default".to_owned(),
            GitReference::Rev(rev) => format!("rev:{rev}"),
            GitReference::Tag(tag) => format!("tag:{tag}"),
            GitReference::Branch(branch) => format!("branch:{branch}"),
            GitReference::Version(requirement) => format!("version:{requirement}"),
        }
    }
}

/// `group:artifact:version`, with an optional fourth part, the classifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coordinates {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub classifier: Option<String>,
}

/// Whether `part` may be one part of Maven coordinates.
pub(crate) fn valid_coordinate_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The parts of `text` split at `:`, each checked.
fn coordinate_parts(text: &str) -> Result<Vec<&str>, String> {
    let parts: Vec<&str> = text.split(':').collect();
    for part in &parts {
        if !valid_coordinate_part(part) {
            return Err(format!(
                "`{part}` in `{text}` is not a valid Maven coordinate part"
            ));
        }
    }
    Ok(parts)
}

impl Coordinates {
    pub fn parse(text: &str) -> Result<Coordinates, String> {
        let parts: Vec<&str> = text.split(':').collect();
        if !(3..=4).contains(&parts.len()) {
            return Err(format!(
                "`{text}` is not `group:artifact:version` or `group:artifact:version:classifier`"
            ));
        }
        let parts = coordinate_parts(text)?;
        Ok(Coordinates {
            group: parts[0].to_owned(),
            artifact: parts[1].to_owned(),
            version: parts[2].to_owned(),
            classifier: parts.get(3).map(|part| (*part).to_owned()),
        })
    }

    /// The artifact without its version.
    pub fn artifact(&self) -> Artifact {
        Artifact {
            group: self.group.clone(),
            artifact: self.artifact.clone(),
            classifier: self.classifier.clone(),
        }
    }

    /// The jar's path inside a repository, such as
    /// `org/acme/strings/1.0/strings-1.0.jar`.
    pub fn jar_path(&self) -> String {
        let classifier = self
            .classifier
            .as_ref()
            .map(|classifier| format!("-{classifier}"))
            .unwrap_or_default();
        format!(
            "{}/{artifact}/{version}/{artifact}-{version}{classifier}.jar",
            self.group.replace('.', "/"),
            artifact = self.artifact,
            version = self.version,
        )
    }
}

impl std::fmt::Display for Coordinates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.artifact, self.version)?;
        if let Some(classifier) = &self.classifier {
            write!(f, ":{classifier}")?;
        }
        Ok(())
    }
}

/// Whether `name` may name a dependency: it becomes a directory name.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

impl Manifest {
    /// Reads and parses a manifest file.
    pub fn read(path: &Path) -> Result<Manifest, Error> {
        let text = std::fs::read_to_string(path).map_err(|error| Error::io(path, error))?;
        Manifest::parse(&text).map_err(|(line, message)| Error::Manifest {
            path: path.to_owned(),
            line,
            message,
        })
    }

    /// Parses manifest text. Errors carry their line (0 when unknown).
    pub fn parse(text: &str) -> Result<Manifest, (usize, String)> {
        let root = toml::parse(text).map_err(|error| (error.line, error.message))?;
        for (key, (line, _)) in &root {
            if key != "package" && key != "dependencies" {
                return Err((*line, format!("unknown section `{key}`")));
            }
        }
        let package = match root.get("package") {
            Some((_, Value::Table(table))) => table,
            Some((line, other)) => {
                return Err((
                    *line,
                    format!("`package` is {}, not a table", other.type_name()),
                ));
            }
            None => return Err((0, "the manifest has no `[package]` table".to_owned())),
        };
        let fields = Fields {
            table: package,
            at: "package",
            line: root["package"].0,
        };
        fields.only(&["name", "version"])?;
        let name = fields.required("name")?;
        if !valid_name(&name) {
            return Err((
                fields.line("name"),
                format!("`{name}` is not a valid package name (letters, digits, `_`, `-`, `.`)"),
            ));
        }
        let version = fields.required("version")?;
        let mut dependencies = BTreeMap::new();
        match root.get("dependencies") {
            None => {}
            Some((_, Value::Table(table))) => {
                for (name, (line, value)) in table {
                    if !valid_name(name) {
                        return Err((
                            *line,
                            format!(
                                "`{name}` is not a valid dependency name (letters, digits, `_`, `-`, `.`)"
                            ),
                        ));
                    }
                    let Value::Table(spec) = value else {
                        return Err((
                            *line,
                            format!(
                                "the dependency `{name}` is {}; write a table such as `{{ path = \"../lib\" }}`",
                                value.type_name()
                            ),
                        ));
                    };
                    let fields = Fields {
                        table: spec,
                        at: name,
                        line: *line,
                    };
                    let dependency = dependency(&fields)?;
                    dependencies.insert(name.clone(), dependency);
                }
            }
            Some((line, other)) => {
                return Err((
                    *line,
                    format!("`dependencies` is {}, not a table", other.type_name()),
                ));
            }
        }
        Ok(Manifest {
            name,
            version,
            dependencies,
        })
    }
}

fn dependency(fields: &Fields<'_>) -> Result<Dependency, (usize, String)> {
    let name = fields.at;
    let line = fields.line;
    let sources: Vec<&str> = ["path", "git", "maven"]
        .into_iter()
        .filter(|key| fields.table.contains_key(*key))
        .collect();
    match sources.as_slice() {
        ["path"] => {
            fields.only(&["path", "subdir"])?;
            let mut path = PathBuf::from(fields.required("path")?);
            if let Some(subdir) = fields.optional("subdir")? {
                path = path.join(relative_subdir(&subdir).map_err(|message| (line, message))?);
            }
            Ok(Dependency::Path { path })
        }
        ["git"] => {
            fields.only(&["git", "rev", "tag", "branch", "version", "subdir"])?;
            let url = fields.required("git")?;
            if url.starts_with('-') {
                return Err((line, format!("`{url}` is not a git URL")));
            }
            let refs: Vec<(&str, String)> = ["rev", "tag", "branch", "version"]
                .into_iter()
                .filter_map(|key| fields.optional(key).transpose().map(|value| (key, value)))
                .map(|(key, value)| value.map(|value| (key, value)))
                .collect::<Result<_, _>>()?;
            let reference = match refs.as_slice() {
                [] => GitReference::Default,
                [(kind, value)] => {
                    if value.is_empty() || value.starts_with('-') {
                        return Err((
                            fields.line(kind),
                            format!("`{value}` is not a valid `{kind}`"),
                        ));
                    }
                    match *kind {
                        "rev" => GitReference::Rev(value.clone()),
                        "tag" => GitReference::Tag(value.clone()),
                        "version" => GitReference::Version(
                            VersionReq::parse(value)
                                .map_err(|message| (fields.line(kind), message))?,
                        ),
                        _ => GitReference::Branch(value.clone()),
                    }
                }
                _ => {
                    return Err((
                        line,
                        format!(
                            "the dependency `{name}` gives more than one of `rev`, `tag`, `branch` and `version`"
                        ),
                    ));
                }
            };
            let subdir = fields
                .optional("subdir")?
                .map(|subdir| {
                    relative_subdir(&subdir)
                        .map(|_| subdir.trim_matches('/').to_owned())
                        .map_err(|message| (line, message))
                })
                .transpose()?;
            Ok(Dependency::Git {
                url,
                reference,
                subdir,
            })
        }
        ["maven"] => {
            fields.only(&["maven", "version", "classifier", "repository"])?;
            let (artifact, version) = maven_artifact(fields)?;
            let repository = fields
                .optional("repository")?
                .unwrap_or_else(|| MAVEN_CENTRAL.to_owned());
            let supported = ["https://", "http://", "file://"]
                .iter()
                .any(|scheme| repository.starts_with(scheme));
            if !supported {
                return Err((
                    fields.line("repository"),
                    format!(
                        "the repository `{repository}` is not an `https://`, `http://` or `file://` URL"
                    ),
                ));
            }
            Ok(Dependency::Maven {
                artifact,
                version,
                repository: repository.trim_end_matches('/').to_owned(),
            })
        }
        [] => Err((
            line,
            format!("the dependency `{name}` needs one of `path`, `git` or `maven`"),
        )),
        _ => Err((
            line,
            format!("the dependency `{name}` gives more than one of `path`, `git` and `maven`"),
        )),
    }
}

/// `maven = "group:artifact:version[:classifier]"`, or `maven =
/// "group:artifact"` with `version` (a Maven version, or a requirement
/// when it starts with an operator or has a comma) and an optional
/// `classifier`.
fn maven_artifact(fields: &Fields<'_>) -> Result<(Artifact, MavenVersion), (usize, String)> {
    let text = fields.required("maven")?;
    let at = fields.line("maven");
    let parts = coordinate_parts(&text).map_err(|message| (at, message))?;
    if parts.len() != 2 {
        for key in ["version", "classifier"] {
            if fields.table.contains_key(key) {
                return Err((
                    fields.line(key),
                    format!(
                        "`{text}` gives the version in `maven`; write `maven = \"group:artifact\"` to use `{key}`"
                    ),
                ));
            }
        }
        let coordinates = Coordinates::parse(&text).map_err(|message| (at, message))?;
        let version = MavenVersion::Exact(coordinates.version.clone());
        return Ok((coordinates.artifact(), version));
    }
    let Some(version) = fields.optional("version")? else {
        return Err((
            at,
            format!(
                "`{text}` has no version; add `version = \"^1.0\"` or write `group:artifact:version`"
            ),
        ));
    };
    let classifier = fields.optional("classifier")?;
    if let Some(classifier) = &classifier
        && !valid_coordinate_part(classifier)
    {
        return Err((
            fields.line("classifier"),
            format!("`{classifier}` is not a valid Maven classifier"),
        ));
    }
    let trimmed = version.trim();
    let is_range = trimmed.contains(',') || trimmed.starts_with(['^', '~', '=', '>', '<', '*']);
    let version = if is_range {
        MavenVersion::Range(
            VersionReq::parse(trimmed).map_err(|message| (fields.line("version"), message))?,
        )
    } else if valid_coordinate_part(trimmed) {
        MavenVersion::Exact(trimmed.to_owned())
    } else {
        return Err((
            fields.line("version"),
            format!("`{version}` is neither a Maven version nor a version requirement"),
        ));
    };
    Ok((
        Artifact {
            group: parts[0].to_owned(),
            artifact: parts[1].to_owned(),
            classifier,
        },
        version,
    ))
}

/// A `subdir` must stay inside the dependency.
fn relative_subdir(subdir: &str) -> Result<PathBuf, String> {
    let path = Path::new(subdir.trim_matches('/'));
    let inside = path
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)));
    if inside && !subdir.is_empty() {
        Ok(path.to_owned())
    } else {
        Err(format!(
            "the subdir `{subdir}` must be a relative path inside the dependency"
        ))
    }
}

/// The keys of one table, read with errors that name the table.
struct Fields<'a> {
    table: &'a Table,
    at: &'a str,
    /// The line of the table itself.
    line: usize,
}

impl Fields<'_> {
    fn line(&self, key: &str) -> usize {
        self.table
            .get(key)
            .map(|(line, _)| *line)
            .unwrap_or(self.line)
    }

    fn only(&self, keys: &[&str]) -> Result<(), (usize, String)> {
        for (key, (line, _)) in self.table {
            if !keys.contains(&key.as_str()) {
                return Err((
                    *line,
                    format!(
                        "unknown key `{key}` in `{}`; expected {}",
                        self.at,
                        keys.iter()
                            .map(|key| format!("`{key}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
        Ok(())
    }

    fn optional(&self, key: &str) -> Result<Option<String>, (usize, String)> {
        match self.table.get(key) {
            None => Ok(None),
            Some((_, Value::String(text))) => Ok(Some(text.clone())),
            Some((line, other)) => Err((
                *line,
                format!(
                    "`{key}` in `{}` is {}, not a string",
                    self.at,
                    other.type_name()
                ),
            )),
        }
    }

    fn required(&self, key: &str) -> Result<String, (usize, String)> {
        self.optional(key)?
            .ok_or_else(|| (self.line, format!("`{}` has no `{key}`", self.at)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_kind_of_dependency() {
        let manifest = Manifest::parse(
            r#"
[package]
name = "orders"
version = "1.2.0"

[dependencies]
local = { path = "../lib" }
strings = { git = "https://example.com/strings.git", tag = "v1" }
dates = { git = "https://example.com/dates.git", rev = "abc123", subdir = "src/main/resources" }
acme = { maven = "org.acme:acme-lib:1.0.0:lina-library", repository = "file:///tmp/repo/" }

[dependencies.central]
maven = "org.acme:other:2.0"
"#,
        )
        .unwrap();
        assert_eq!(manifest.name, "orders");
        assert_eq!(manifest.version, "1.2.0");
        assert_eq!(
            manifest.dependencies["local"],
            Dependency::Path {
                path: PathBuf::from("../lib")
            }
        );
        assert_eq!(
            manifest.dependencies["strings"],
            Dependency::Git {
                url: "https://example.com/strings.git".into(),
                reference: GitReference::Tag("v1".into()),
                subdir: None,
            }
        );
        let Dependency::Git { subdir, .. } = &manifest.dependencies["dates"] else {
            panic!()
        };
        assert_eq!(subdir.as_deref(), Some("src/main/resources"));
        let Dependency::Maven {
            artifact,
            version: MavenVersion::Exact(version),
            repository,
        } = &manifest.dependencies["acme"]
        else {
            panic!()
        };
        assert_eq!(repository, "file:///tmp/repo");
        assert_eq!(
            artifact.at(version).jar_path(),
            "org/acme/acme-lib/1.0.0/acme-lib-1.0.0-lina-library.jar"
        );
        let Dependency::Maven { repository, .. } = &manifest.dependencies["central"] else {
            panic!()
        };
        assert_eq!(repository, MAVEN_CENTRAL);
    }

    #[test]
    fn parses_version_ranges() {
        let manifest = Manifest::parse(
            r#"
[package]
name = "orders"
version = "1.0.0"

[dependencies]
strings = { git = "https://example.com/strings.git", version = "^1.2" }
acme = { maven = "org.acme:acme-lib", version = ">=1.0, <2.0", classifier = "lina-library" }
exact = { maven = "org.acme:exact", version = "1.0" }
"#,
        )
        .unwrap();
        let Dependency::Git {
            reference: GitReference::Version(requirement),
            ..
        } = &manifest.dependencies["strings"]
        else {
            panic!()
        };
        assert_eq!(requirement.as_str(), "^1.2");
        let Dependency::Maven {
            artifact,
            version: MavenVersion::Range(requirement),
            ..
        } = &manifest.dependencies["acme"]
        else {
            panic!()
        };
        assert_eq!(artifact.classifier.as_deref(), Some("lina-library"));
        assert_eq!(
            artifact.metadata_path(),
            "org/acme/acme-lib/maven-metadata.xml"
        );
        assert_eq!(
            artifact.at("1.4.0").jar_path(),
            "org/acme/acme-lib/1.4.0/acme-lib-1.4.0-lina-library.jar"
        );
        assert!(requirement.matches(&crate::version::Version::parse("1.9.0").unwrap()));
        // A bare Maven version is that exact version, not a range.
        assert_eq!(
            manifest.dependencies["exact"],
            Dependency::Maven {
                artifact: Artifact {
                    group: "org.acme".into(),
                    artifact: "exact".into(),
                    classifier: None,
                },
                version: MavenVersion::Exact("1.0".into()),
                repository: MAVEN_CENTRAL.into(),
            }
        );
    }

    #[test]
    fn reports_manifest_errors() {
        let package = "[package]\nname = \"p\"\nversion = \"1\"\n";
        let cases: Vec<(String, usize, &str)> = vec![
            ("".into(), 0, "no `[package]`"),
            ("[package]\nname = \"p\"\n".into(), 1, "has no `version`"),
            (
                "[package]\nname = \"a/b\"\nversion = \"1\"".into(),
                2,
                "not a valid package name",
            ),
            (
                "[package]\nname = 1\nversion = \"1\"".into(),
                2,
                "not a string",
            ),
            ("[project]\n".into(), 1, "unknown section"),
            (
                format!("{package}[dependencies]\nx = \"1.0\""),
                5,
                "write a table",
            ),
            (
                format!("{package}[dependencies]\nx = {{ }}"),
                5,
                "needs one of",
            ),
            (
                format!("{package}[dependencies]\nx = {{ path = \"a\", git = \"b\" }}"),
                5,
                "more than one of `path`",
            ),
            (
                format!("{package}[dependencies]\nx = {{ git = \"b\", tag = \"t\", rev = \"r\" }}"),
                5,
                "more than one of `rev`",
            ),
            (
                format!("{package}[dependencies]\nx = {{ maven = \"a\" }}"),
                5,
                "not `group:artifact",
            ),
            (
                format!("{package}[dependencies]\nx = {{ maven = \"a:b\" }}"),
                5,
                "has no version",
            ),
            (
                format!("{package}[dependencies]\nx = {{ maven = \"a:b:1\", version = \"^1\" }}"),
                5,
                "gives the version in `maven`",
            ),
            (
                format!(
                    "{package}[dependencies]\nx = {{ maven = \"a:b:1\", classifier = \"lina-library\" }}"
                ),
                5,
                "to use `classifier`",
            ),
            (
                format!("{package}[dependencies]\nx = {{ maven = \"a:b\", version = \"^1.x\" }}"),
                5,
                "not a version requirement",
            ),
            (
                format!("{package}[dependencies]\nx = {{ maven = \"a:b\", version = \"1 0\" }}"),
                5,
                "neither a Maven version",
            ),
            (
                format!("{package}[dependencies]\nx = {{ git = \"u\", version = \"latest\" }}"),
                5,
                "not a version requirement",
            ),
            (
                format!(
                    "{package}[dependencies]\nx = {{ git = \"u\", version = \"^1\", tag = \"v1\" }}"
                ),
                5,
                "more than one of `rev`, `tag`, `branch` and `version`",
            ),
            (
                format!(
                    "{package}[dependencies]\nx = {{ maven = \"a:b:1\", repository = \"ftp://x\" }}"
                ),
                5,
                "is not an `https://`",
            ),
            (
                format!("{package}[dependencies]\nx = {{ path = \"a\", version = \"1\" }}"),
                5,
                "unknown key `version`",
            ),
            (
                format!("{package}[dependencies]\n\"../x\" = {{ path = \"a\" }}"),
                5,
                "not a valid dependency name",
            ),
            (
                format!("{package}[dependencies]\nx = {{ git = \"u\", subdir = \"../up\" }}"),
                5,
                "must be a relative path",
            ),
            (
                format!("{package}[dependencies]\nx = {{ git = \"--upload-pack=x\" }}"),
                5,
                "not a git URL",
            ),
            (format!("{package}oops"), 4, "expected `=`"),
        ];
        for (text, line, message) in cases {
            let (at, error) = Manifest::parse(&text).unwrap_err();
            assert!(error.contains(message), "{text}: {error}");
            assert_eq!(at, line, "{text}: {error}");
        }
    }
}
