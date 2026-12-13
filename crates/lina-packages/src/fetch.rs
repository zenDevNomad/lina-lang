//! Fetching dependencies: local directories, git repositories (with the
//! `git` command line) and Maven jars (from the local repository, a
//! `file://` repository, or over HTTP with the `curl` command line), with
//! the dependencies their own `lina.toml` names.
//!
//! Resolution runs in rounds: every name the graph reaches is resolved
//! against all its requests (see [`crate::resolve::choose`]) and fetched
//! when its resolution changed; a fetched dependency's manifest adds its
//! requests to the next round. It stops when a round changes nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::lock::{LockEntry, LockedSource, Lockfile, path_text};
use crate::manifest::{
    Artifact, Coordinates, Dependency, GitReference, MANIFEST_FILE, Manifest, MavenVersion,
    valid_coordinate_part,
};
use crate::resolve::{Want, choose, find_cycle};
use crate::version::Version;
use crate::{CACHE_DIR, Error, Project};

/// The largest module file extracted from a jar.
const MAX_MODULE_BYTES: u64 = 16 << 20;
/// The largest jar download and the most bytes extracted from one jar.
const MAX_JAR_BYTES: u64 = 256 << 20;
/// Resolution rounds before giving up on a graph that keeps changing.
const MAX_ROUNDS: usize = 32;

/// How [`Project::fetch`] behaves.
#[derive(Clone, Debug, Default)]
pub struct FetchOptions {
    /// Fail instead of changing `lina.lock`.
    pub locked: bool,
    /// Resolve every dependency again, ignoring the versions, commits and
    /// checksums in `lina.lock` (version ranges move to the highest
    /// matching version, git branches and tags to their current commit).
    pub update: bool,
    /// A local Maven repository (`~/.m2/repository`) searched before the
    /// dependency's repository.
    pub maven_local: Option<PathBuf>,
}

impl FetchOptions {
    /// The options of the command line: the local Maven repository is
    /// `$LINA_MAVEN_LOCAL`, or `~/.m2/repository`.
    pub fn from_env() -> FetchOptions {
        let maven_local = std::env::var_os("LINA_MAVEN_LOCAL")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".m2/repository"))
            });
        FetchOptions {
            maven_local,
            ..FetchOptions::default()
        }
    }
}

/// What a fetch did.
#[derive(Clone, Debug)]
pub struct FetchReport {
    /// The lockfile as it is now.
    pub lock: Lockfile,
    /// Whether `lina.lock` was written.
    pub lock_written: bool,
    /// The module root of each dependency, by name: the root manifest's
    /// dependencies first, then the transitive ones breadth-first.
    pub roots: Vec<(String, PathBuf)>,
}

pub(crate) fn fetch(project: &Project, options: &FetchOptions) -> Result<FetchReport, Error> {
    // Keep a stable lock across replacement of lina.lock and changes to
    // .lina/deps. Closing this file releases the lock, also after a crash.
    let state = project.dir.join(".lina");
    std::fs::create_dir_all(&state).map_err(|error| Error::io(&state, error))?;
    let guard = state.join("fetch.lock");
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&guard)
        .map_err(|error| Error::io(&guard, error))?;
    file.lock().map_err(|error| Error::io(&guard, error))?;

    let lock_path = project.lock_path();
    let old = project.read_lock()?;
    let previous = match (&old, options.update) {
        (Some(old), false) => old.clone(),
        _ => Lockfile::default(),
    };
    let direct = &project.manifest.dependencies;
    if options.locked {
        if old.is_none() && !direct.is_empty() {
            return Err(Error::LockOutdated {
                reason: "there is no lina.lock".to_owned(),
            });
        }
        for (name, dependency) in direct {
            let current = previous
                .dependencies
                .get(name)
                .is_some_and(|entry| entry_satisfies(entry, dependency));
            if !current {
                return Err(Error::LockOutdated {
                    reason: format!("`{name}` is not locked as the manifest writes it"),
                });
            }
        }
    }
    let graph = resolve_graph(project, &previous, options)?;
    let mut lock = Lockfile::default();
    let mut roots = Vec::new();
    for name in &graph.order {
        let node = &graph.nodes[name];
        let required_by: BTreeSet<String> = graph.requests[name]
            .iter()
            .filter_map(|request| request.by.clone())
            .collect();
        let entry = LockEntry {
            requirements: node.requirements.clone(),
            dependencies: node.dependencies.keys().cloned().collect(),
            transitive: !direct.contains_key(name),
            required_by: required_by.into_iter().collect(),
            ..node.entry.clone()
        };
        lock.dependencies.insert(name.clone(), entry);
        roots.push((name.clone(), node.root.clone()));
    }
    let changed = match &old {
        None => !direct.is_empty(),
        Some(old) => *old != lock,
    };
    if changed && options.locked {
        return Err(Error::LockOutdated {
            reason: lock_difference(old.as_ref(), &lock),
        });
    }
    if changed {
        crate::write_atomic(&lock_path, lock.to_text().as_bytes())
            .map_err(|error| Error::io(&lock_path, error))?;
    }
    Ok(FetchReport {
        lock,
        lock_written: changed,
        roots,
    })
}

/// Why `new` differs from `old`, for `--locked`.
fn lock_difference(old: Option<&Lockfile>, new: &Lockfile) -> String {
    let Some(old) = old else {
        return "there is no lina.lock".to_owned();
    };
    for (name, entry) in &new.dependencies {
        match old.dependencies.get(name) {
            None => return format!("`{name}` is not in lina.lock"),
            Some(locked) if locked != entry => return format!("`{name}` resolves differently"),
            Some(_) => {}
        }
    }
    if let Some(name) = old
        .dependencies
        .keys()
        .find(|name| !new.dependencies.contains_key(*name))
    {
        return format!("`{name}` is no longer a dependency");
    }
    "its format is older".to_owned()
}

/// One package's request for a dependency.
#[derive(Clone, Debug)]
struct Request {
    /// The dependency that asks; `None` for the root manifest.
    by: Option<String>,
    dependency: Dependency,
    /// The directory of the asking manifest.
    base: PathBuf,
    /// That directory as the lockfile writes paths: relative to the
    /// project (empty for the root manifest).
    base_text: PathBuf,
    /// For a git or Maven dependency's manifest: its path dependencies
    /// must stay inside this (canonical) directory.
    inside: Option<PathBuf>,
}

/// What to fetch for a dependency.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Plan {
    Path {
        /// As the lockfile writes it.
        text: String,
        /// Canonical.
        dir: PathBuf,
    },
    Git {
        url: String,
        subdir: Option<String>,
        /// Never [`GitReference::Version`]: a range resolves to a tag.
        reference: GitReference,
        /// The locked commit to check out, if the lock has this reference.
        commit: Option<String>,
    },
    Maven {
        coordinates: Coordinates,
        repository: String,
    },
}

struct Resolved {
    plan: Plan,
    version: Option<String>,
    requirements: Vec<String>,
}

/// A fetched dependency.
struct Node {
    plan: Plan,
    /// Source, checksum and version.
    entry: LockEntry,
    requirements: Vec<String>,
    root: PathBuf,
    /// What its own `lina.toml` names.
    dependencies: BTreeMap<String, Dependency>,
    base_text: PathBuf,
    inside: Option<PathBuf>,
}

struct Graph {
    /// Breadth-first from the root manifest.
    order: Vec<String>,
    requests: BTreeMap<String, Vec<Request>>,
    nodes: BTreeMap<String, Node>,
}

/// Tags and Maven versions, listed once per fetch.
#[derive(Default)]
struct Listings {
    tags: HashMap<String, Vec<(String, Version)>>,
    maven: HashMap<String, Vec<String>>,
}

fn resolve_graph(
    project: &Project,
    previous: &Lockfile,
    options: &FetchOptions,
) -> Result<Graph, Error> {
    let project_dir = project
        .dir
        .canonicalize()
        .map_err(|error| Error::io(&project.dir, error))?;
    let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
    let mut listings = Listings::default();
    for _ in 0..MAX_ROUNDS {
        let (order, requests) = gather(project, &nodes);
        let mut changed = false;
        let mut first_error = None;
        for name in &order {
            let wanted = &requests[name];
            let resolved = match resolve_one(
                project,
                &project_dir,
                name,
                wanted,
                previous.dependencies.get(name),
                options,
                &mut listings,
            ) {
                Ok(resolved) => resolved,
                Err(error) => {
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            if let Some(node) = nodes.get_mut(name)
                && node.plan == resolved.plan
            {
                node.requirements = resolved.requirements;
                continue;
            }
            let node = fetch_node(
                project,
                name,
                resolved,
                previous.dependencies.get(name),
                options,
            )?;
            nodes.insert(name.clone(), node);
            changed = true;
        }
        nodes.retain(|name, _| requests.contains_key(name));
        if changed {
            continue;
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        let edges: BTreeMap<String, Vec<String>> = nodes
            .iter()
            .map(|(name, node)| (name.clone(), node.dependencies.keys().cloned().collect()))
            .collect();
        let start: Vec<String> = project.manifest.dependencies.keys().cloned().collect();
        if let Some(cycle) = find_cycle(&start, &edges) {
            return Err(Error::Cycle {
                cycle: cycle.join(" -> "),
            });
        }
        return Ok(Graph {
            order,
            requests,
            nodes,
        });
    }
    Err(Error::Conflict {
        name: project.manifest.name.clone(),
        message: format!("the dependency graph did not settle after {MAX_ROUNDS} rounds"),
    })
}

/// The names the graph reaches, breadth-first from the root manifest, and
/// every request for each, from the fetched nodes.
fn gather(
    project: &Project,
    nodes: &BTreeMap<String, Node>,
) -> (Vec<String>, BTreeMap<String, Vec<Request>>) {
    let mut order = Vec::new();
    let mut requests: BTreeMap<String, Vec<Request>> = BTreeMap::new();
    let mut queue = VecDeque::new();
    let mut add =
        |name: &String, request: Request, order: &mut Vec<String>, queue: &mut VecDeque<String>| {
            if !requests.contains_key(name) {
                order.push(name.clone());
                queue.push_back(name.clone());
            }
            requests.entry(name.clone()).or_default().push(request);
        };
    for (name, dependency) in &project.manifest.dependencies {
        let request = Request {
            by: None,
            dependency: dependency.clone(),
            base: project.dir.clone(),
            base_text: PathBuf::new(),
            inside: None,
        };
        add(name, request, &mut order, &mut queue);
    }
    while let Some(name) = queue.pop_front() {
        let Some(node) = nodes.get(&name) else {
            continue;
        };
        for (dependency_name, dependency) in &node.dependencies {
            let request = Request {
                by: Some(name.clone()),
                dependency: dependency.clone(),
                base: node.root.clone(),
                base_text: node.base_text.clone(),
                inside: node.inside.clone(),
            };
            add(dependency_name, request, &mut order, &mut queue);
        }
    }
    (order, requests)
}

/// Who made a request, for messages.
fn requester(project: &Project, request: &Request) -> String {
    match &request.by {
        None => format!("the project `{}`", project.manifest.name),
        Some(name) => format!("`{name}`"),
    }
}

/// What makes two requests name the same package.
#[derive(PartialEq)]
enum Identity {
    Path(PathBuf),
    Git(String, Option<String>),
    Maven(Artifact),
}

impl std::fmt::Display for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Identity::Path(dir) => write!(f, "the directory {}", dir.display()),
            Identity::Git(url, None) => write!(f, "the git repository {url}"),
            Identity::Git(url, Some(subdir)) => {
                write!(f, "`{subdir}` of the git repository {url}")
            }
            Identity::Maven(artifact) => write!(f, "the Maven artifact {artifact}"),
        }
    }
}

fn identity(
    project: &Project,
    project_dir: &Path,
    name: &str,
    request: &Request,
) -> Result<Identity, Error> {
    Ok(match &request.dependency {
        Dependency::Path { path } => {
            let dir = request.base.join(path);
            let failed = |message: String| Error::Fetch {
                name: name.to_owned(),
                message,
            };
            let canonical = dir
                .canonicalize()
                .ok()
                .filter(|dir| dir.is_dir())
                .ok_or_else(|| failed(format!("{} is not a directory", dir.display())))?;
            if let Some(inside) = &request.inside
                && !canonical.starts_with(inside)
            {
                return Err(failed(format!(
                    "the path `{}` in {} leaves that dependency",
                    path.display(),
                    requester(project, request)
                )));
            }
            if canonical == project_dir {
                return Err(Error::Cycle {
                    cycle: format!(
                        "{} -> {name} (the project itself)",
                        request.by.as_deref().unwrap_or(&project.manifest.name)
                    ),
                });
            }
            Identity::Path(canonical)
        }
        Dependency::Git { url, subdir, .. } => Identity::Git(url.clone(), subdir.clone()),
        Dependency::Maven { artifact, .. } => Identity::Maven(artifact.clone()),
    })
}

/// Resolves `name` against every request for it.
fn resolve_one(
    project: &Project,
    project_dir: &Path,
    name: &str,
    requests: &[Request],
    locked: Option<&LockEntry>,
    options: &FetchOptions,
    listings: &mut Listings,
) -> Result<Resolved, Error> {
    let conflict = |message: String| Error::Conflict {
        name: name.to_owned(),
        message,
    };
    let first = &requests[0];
    let first_identity = identity(project, project_dir, name, first)?;
    for request in &requests[1..] {
        let other = identity(project, project_dir, name, request)?;
        if other != first_identity {
            return Err(conflict(format!(
                "{} requires {first_identity}, but {} requires {other}",
                requester(project, first),
                requester(project, request)
            )));
        }
    }
    match (&first.dependency, first_identity) {
        (Dependency::Path { path }, Identity::Path(dir)) => Ok(Resolved {
            plan: Plan::Path {
                text: path_text(&first.base_text.join(path)),
                dir,
            },
            version: None,
            requirements: Vec::new(),
        }),
        (Dependency::Git { url, subdir, .. }, _) => {
            let wants: Vec<(String, Want<GitReference>)> = requests
                .iter()
                .filter_map(|request| {
                    let Dependency::Git { reference, .. } = &request.dependency else {
                        return None;
                    };
                    let want = match reference {
                        GitReference::Version(requirement) => Want::Range(requirement.clone()),
                        pin => Want::Pin {
                            pin: pin.clone(),
                            label: pin.to_lock(),
                            version: match pin {
                                GitReference::Tag(tag) => Version::parse_tag(tag),
                                _ => None,
                            },
                        },
                    };
                    Some((requester(project, request), want))
                })
                .collect();
            let locked_git = locked.and_then(|entry| match &entry.source {
                LockedSource::Git {
                    url: locked_url,
                    subdir: locked_subdir,
                    reference,
                    ..
                } if locked_url == url && locked_subdir == subdir => Some(reference.as_str()),
                _ => None,
            });
            let locked_tag = locked_git
                .and_then(|reference| reference.strip_prefix("tag:"))
                .and_then(|tag| {
                    Some((GitReference::Tag(tag.to_owned()), Version::parse_tag(tag)?))
                });
            let (reference, version) = choose(&wants, locked_tag, || {
                git_tags(url, listings).map(|tags| {
                    tags.into_iter()
                        .map(|(tag, version)| (GitReference::Tag(tag), version))
                        .collect()
                })
            })
            .map_err(conflict)?;
            let commit = match locked {
                Some(LockEntry {
                    source:
                        LockedSource::Git {
                            reference: locked_reference,
                            commit,
                            ..
                        },
                    ..
                }) if locked_git.is_some() && *locked_reference == reference.to_lock() => {
                    Some(commit.clone())
                }
                _ => None,
            };
            Ok(Resolved {
                plan: Plan::Git {
                    url: url.clone(),
                    subdir: subdir.clone(),
                    reference,
                    commit,
                },
                version: version.map(|version| version.to_string()),
                requirements: requirements(&wants),
            })
        }
        (
            Dependency::Maven {
                artifact,
                repository,
                ..
            },
            _,
        ) => {
            let wants: Vec<(String, Want<String>)> = requests
                .iter()
                .filter_map(|request| {
                    let Dependency::Maven { version, .. } = &request.dependency else {
                        return None;
                    };
                    let want = match version {
                        MavenVersion::Range(requirement) => Want::Range(requirement.clone()),
                        MavenVersion::Exact(version) => Want::Pin {
                            pin: version.clone(),
                            label: version.clone(),
                            version: Version::parse_maven(version),
                        },
                    };
                    Some((requester(project, request), want))
                })
                .collect();
            let locked_version = locked.and_then(|entry| match &entry.source {
                LockedSource::Maven { coordinates, url } => {
                    let coordinates = Coordinates::parse(coordinates).ok()?;
                    let same = coordinates.artifact() == *artifact
                        && *url == format!("{repository}/{}", coordinates.jar_path());
                    let version = Version::parse_maven(&coordinates.version)?;
                    same.then_some((coordinates.version, version))
                }
                _ => None,
            });
            let (version, _) = choose(&wants, locked_version, || {
                maven_versions(project, artifact, repository, options, listings).map(|versions| {
                    versions
                        .into_iter()
                        .filter_map(|text| Version::parse_maven(&text).map(|v| (text, v)))
                        .collect()
                })
            })
            .map_err(conflict)?;
            Ok(Resolved {
                plan: Plan::Maven {
                    coordinates: artifact.at(&version),
                    repository: repository.clone(),
                },
                version: Some(version),
                requirements: requirements(&wants),
            })
        }
        // A path request always has a path identity.
        (Dependency::Path { .. }, _) => Err(conflict("inconsistent path request".to_owned())),
    }
}

fn requirements<P>(wants: &[(String, Want<P>)]) -> Vec<String> {
    let labels: BTreeSet<String> = wants.iter().map(|(_, want)| want.label()).collect();
    labels.into_iter().collect()
}

/// The lock entry, if it still records `plan`'s source.
fn lock_matches<'a>(locked: Option<&'a LockEntry>, plan: &Plan) -> Option<&'a LockEntry> {
    locked.filter(|entry| match (&entry.source, plan) {
        (LockedSource::Path { path }, Plan::Path { text, .. }) => path == text,
        (
            LockedSource::Git {
                url,
                reference,
                subdir,
                ..
            },
            Plan::Git {
                url: wanted_url,
                subdir: wanted_subdir,
                reference: wanted,
                ..
            },
        ) => url == wanted_url && subdir == wanted_subdir && *reference == wanted.to_lock(),
        (
            LockedSource::Maven { coordinates, url },
            Plan::Maven {
                coordinates: wanted,
                repository,
            },
        ) => {
            *coordinates == wanted.to_string()
                && *url == format!("{repository}/{}", wanted.jar_path())
        }
        _ => false,
    })
}

/// Whether a lock entry was resolved from `dependency` as a manifest now
/// writes it: the same source, and a version that satisfies its
/// requirement.
pub(crate) fn entry_satisfies(entry: &LockEntry, dependency: &Dependency) -> bool {
    match (&entry.source, dependency) {
        (LockedSource::Path { path }, Dependency::Path { path: wanted }) => {
            *path == path_text(wanted)
        }
        (
            LockedSource::Git {
                url,
                reference,
                subdir,
                ..
            },
            Dependency::Git {
                url: wanted_url,
                reference: wanted_reference,
                subdir: wanted_subdir,
            },
        ) => {
            url == wanted_url
                && subdir == wanted_subdir
                && match wanted_reference {
                    GitReference::Version(requirement) => reference
                        .strip_prefix("tag:")
                        .and_then(Version::parse_tag)
                        .is_some_and(|version| requirement.matches(&version)),
                    pin => *reference == pin.to_lock(),
                }
        }
        (
            LockedSource::Maven { coordinates, url },
            Dependency::Maven {
                artifact,
                version,
                repository,
            },
        ) => {
            let Ok(coordinates) = Coordinates::parse(coordinates) else {
                return false;
            };
            coordinates.artifact() == *artifact
                && *url == format!("{repository}/{}", coordinates.jar_path())
                && match version {
                    MavenVersion::Exact(version) => coordinates.version == *version,
                    MavenVersion::Range(requirement) => Version::parse_maven(&coordinates.version)
                        .is_some_and(|version| requirement.matches(&version)),
                }
        }
        _ => false,
    }
}

/// Where a locked dependency's modules are.
pub(crate) fn root_of_entry(project: &Project, name: &str, entry: &LockEntry) -> PathBuf {
    match &entry.source {
        LockedSource::Path { path } => project.dir.join(path),
        LockedSource::Git { subdir, .. } => {
            let checkout = project.cache_dir().join(name);
            match subdir {
                Some(subdir) => checkout.join(subdir),
                None => checkout,
            }
        }
        LockedSource::Maven { .. } => project.cache_dir().join(name),
    }
}

fn fetch_node(
    project: &Project,
    name: &str,
    resolved: Resolved,
    locked: Option<&LockEntry>,
    options: &FetchOptions,
) -> Result<Node, Error> {
    let failed = |message: String| Error::Fetch {
        name: name.to_owned(),
        message,
    };
    let locked = lock_matches(locked, &resolved.plan);
    let cache = project.cache_dir().join(name);
    let (source, root, checksum, base_text, inside) = match &resolved.plan {
        Plan::Path { text, dir } => {
            let checksum = tree_checksum(dir).map_err(|error| Error::io(dir, error))?;
            let source = LockedSource::Path { path: text.clone() };
            (source, dir.clone(), checksum, PathBuf::from(text), None)
        }
        Plan::Git {
            url,
            subdir,
            reference,
            commit,
        } => {
            let commit = git_checkout(url, reference, commit.as_deref(), &cache).map_err(failed)?;
            let mut root = cache.clone();
            let mut base_text = Path::new(CACHE_DIR).join(name);
            if let Some(subdir) = subdir {
                root = root.join(subdir);
                base_text = base_text.join(subdir);
            }
            if !root.is_dir() {
                return Err(failed(format!(
                    "the repository has no directory `{}`",
                    subdir.as_deref().unwrap_or_default()
                )));
            }
            let checksum = tree_checksum(&root).map_err(|error| Error::io(&root, error))?;
            let source = LockedSource::Git {
                url: url.clone(),
                reference: reference.to_lock(),
                subdir: subdir.clone(),
                commit,
            };
            (source, root, checksum, base_text, Some(cache.clone()))
        }
        Plan::Maven {
            coordinates,
            repository,
        } => {
            let url = format!("{repository}/{}", coordinates.jar_path());
            let bytes = maven_jar(project, coordinates, &url, options).map_err(failed)?;
            let checksum = sha256(&bytes);
            if let Some(locked) = locked
                && locked.checksum != checksum
            {
                return Err(Error::ChecksumMismatch {
                    name: name.to_owned(),
                    expected: locked.checksum.clone(),
                    actual: checksum,
                });
            }
            extract_jar(&bytes, &cache).map_err(failed)?;
            let source = LockedSource::Maven {
                coordinates: coordinates.to_string(),
                url,
            };
            let base_text = Path::new(CACHE_DIR).join(name);
            (
                source,
                cache.clone(),
                checksum,
                base_text,
                Some(cache.clone()),
            )
        }
    };
    if let Some(locked) = locked
        && locked.checksum != checksum
    {
        // A local directory may change; a pinned commit or a jar may not.
        let pinned = !matches!(resolved.plan, Plan::Path { .. });
        if pinned || options.locked {
            return Err(Error::ChecksumMismatch {
                name: name.to_owned(),
                expected: locked.checksum.clone(),
                actual: checksum,
            });
        }
    }
    let manifest_path = root.join(MANIFEST_FILE);
    let dependencies = if manifest_path.is_file() {
        Manifest::read(&manifest_path)?.dependencies
    } else {
        BTreeMap::new()
    };
    let inside = inside
        .map(|dir| dir.canonicalize().map_err(|error| Error::io(&dir, error)))
        .transpose()?;
    Ok(Node {
        plan: resolved.plan,
        entry: LockEntry {
            version: resolved.version,
            ..LockEntry::new(source, checksum)
        },
        requirements: resolved.requirements,
        root,
        dependencies,
        base_text,
        inside,
    })
}

fn sha256(bytes: &[u8]) -> String {
    checksum_text(&Sha256::digest(bytes))
}

fn checksum_text(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::from("sha256:");
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The checksum of a directory of modules: SHA-256 over its `.lina`
/// files in the order of their relative paths, each as the path
/// (with `/`), a NUL byte, its length (8 bytes, little-endian) and its
/// bytes. Hidden entries (`.git`) and symbolic links are skipped, so the
/// checksum is the same wherever and however the files were fetched.
pub fn tree_checksum(root: &Path) -> std::io::Result<String> {
    let mut files = Vec::new();
    collect_modules(root, root, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        let bytes = std::fs::read(&path)?;
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(checksum_text(&hasher.finalize()))
}

fn collect_modules(
    root: &Path,
    dir: &Path,
    files: &mut Vec<(String, PathBuf)>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_modules(root, &path, files)?;
        } else if kind.is_file() && is_module(&path) {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            files.push((path_text(relative), path));
        }
    }
    Ok(())
}

fn is_module(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "lina")
}

fn run(command: &mut Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| format!("cannot run `{program}`: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "`{program}` failed ({}): {}",
            output.status,
            stderr.trim()
        ))
    }
}

/// The tags of a repository that read as semantic versions (`vX.Y.Z`,
/// `X.Y.Z`), listed with `git ls-remote` once per fetch.
fn git_tags(url: &str, listings: &mut Listings) -> Result<Vec<(String, Version)>, String> {
    if let Some(tags) = listings.tags.get(url) {
        return Ok(tags.clone());
    }
    let output = run(Command::new("git")
        .args(["ls-remote", "--tags", "--refs"])
        .arg(url))
    .map_err(|error| format!("cannot list the tags of {url}: {error}"))?;
    let tags: Vec<(String, Version)> = output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, reference)| reference.strip_prefix("refs/tags/"))
        .filter_map(|tag| Version::parse_tag(tag).map(|version| (tag.to_owned(), version)))
        .collect();
    listings.tags.insert(url.to_owned(), tags.clone());
    Ok(tags)
}

/// Checks out `commit`, or what `reference` names, into `dest`; returns
/// the full commit hash.
fn git_checkout(
    url: &str,
    reference: &GitReference,
    commit: Option<&str>,
    dest: &Path,
) -> Result<String, String> {
    let git = |dir: &Path| {
        let mut command = Command::new("git");
        command.arg("-C").arg(dir);
        command
    };
    // A checkout of the locked commit is reused.
    if let Some(commit) = commit
        && dest.join(".git").exists()
        && run(git(dest).args(["rev-parse", "HEAD"])).ok().as_deref() == Some(commit)
    {
        return Ok(commit.to_owned());
    }
    let wanted = match (commit, reference) {
        (Some(commit), _) => commit.to_owned(),
        (None, GitReference::Default) => "HEAD".to_owned(),
        (None, GitReference::Rev(rev)) => rev.clone(),
        (None, GitReference::Tag(tag)) => format!("refs/tags/{tag}"),
        (None, GitReference::Branch(branch)) => format!("refs/remotes/origin/{branch}"),
        (None, GitReference::Version(requirement)) => {
            return Err(format!("the version `{requirement}` was not resolved"));
        }
    };
    remove_dir(dest)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    run(Command::new("git")
        .args(["clone", "--quiet", "--no-checkout", "--"])
        .arg(url)
        .arg(dest))?;
    let resolved = run(git(dest)
        .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
        .arg(format!("{wanted}^{{commit}}")))
    .map_err(|_| format!("the repository {url} has no commit `{wanted}`"))?;
    run(git(dest)
        .args(["checkout", "--quiet", "--detach"])
        .arg(&resolved))?;
    Ok(resolved)
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove {}: {error}", dir.display())),
    }
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let failed = |error| format!("cannot read {}: {error}", path.display());
    let file = std::fs::File::open(path).map_err(failed)?;
    let too_large = || format!("{} exceeds {limit} bytes", path.display());
    if file.metadata().map_err(failed)?.len() > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Bound the download in curl and check the actual file length as well,
/// including for local repositories and transfers without a known size.
fn read_url(project: &Project, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    if let Some(path) = url.strip_prefix("file://") {
        return read_file(Path::new(path), limit);
    }
    let cache = project.cache_dir();
    std::fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
    let download = tempfile::NamedTempFile::new_in(cache).map_err(|error| error.to_string())?;
    run(Command::new("curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            protocols(url),
            "--max-filesize",
            &limit.to_string(),
            "--output",
        ])
        .arg(download.path())
        .arg("--")
        .arg(url))
    .map_err(|error| format!("cannot download {url}: {error}"))?;
    read_file(download.path(), limit)
}

/// The protocols `curl` may use for `url`, redirects included: an
/// `https://` URL never continues over plain HTTP.
fn protocols(url: &str) -> &'static str {
    if url.starts_with("https://") {
        "=https"
    } else {
        "=https,http"
    }
}

/// The bytes of a dependency's jar: from the local Maven repository when
/// it has the jar, else from the repository URL.
fn maven_jar(
    project: &Project,
    coordinates: &Coordinates,
    url: &str,
    options: &FetchOptions,
) -> Result<Vec<u8>, String> {
    if let Some(local) = &options.maven_local {
        let jar = local.join(coordinates.jar_path());
        if jar.is_file() {
            return read_file(&jar, MAX_JAR_BYTES);
        }
    }
    read_url(project, url, MAX_JAR_BYTES)
}

/// The versions in an artifact's `maven-metadata.xml`: the local Maven
/// repository's (`maven-metadata.xml`, else `maven-metadata-local.xml`)
/// when it has one, else the repository's. Listed once per fetch.
fn maven_versions(
    project: &Project,
    artifact: &Artifact,
    repository: &str,
    options: &FetchOptions,
    listings: &mut Listings,
) -> Result<Vec<String>, String> {
    let url = format!("{repository}/{}", artifact.metadata_path());
    if let Some(versions) = listings.maven.get(&url) {
        return Ok(versions.clone());
    }
    let local = options.maven_local.as_ref().and_then(|local| {
        let dir = local.join(artifact.metadata_path());
        let dir = dir.parent()?;
        ["maven-metadata.xml", "maven-metadata-local.xml"]
            .into_iter()
            .map(|file| dir.join(file))
            .find(|path| path.is_file())
    });
    let (bytes, from) = match local {
        Some(path) => (
            read_file(&path, MAX_MODULE_BYTES)?,
            path.display().to_string(),
        ),
        None => (read_url(project, &url, MAX_MODULE_BYTES)?, url.clone()),
    };
    let xml = std::str::from_utf8(&bytes).map_err(|error| format!("{from}: {error}"))?;
    let versions = metadata_versions(xml).map_err(|message| format!("{from}: {message}"))?;
    listings.maven.insert(url, versions.clone());
    Ok(versions)
}

/// The `<version>` elements inside `<versions>` of a `maven-metadata.xml`.
fn metadata_versions(xml: &str) -> Result<Vec<String>, String> {
    let (Some(start), Some(end)) = (xml.find("<versions>"), xml.find("</versions>")) else {
        return Err("no <versions> element".to_owned());
    };
    if end < start {
        return Err("no <versions> element".to_owned());
    }
    let mut rest = &xml[start + "<versions>".len()..end];
    let mut versions = Vec::new();
    while let Some(open) = rest.find("<version>") {
        let after = &rest[open + "<version>".len()..];
        let Some(close) = after.find("</version>") else {
            return Err("an unclosed <version> element".to_owned());
        };
        let version = after[..close].trim();
        if valid_coordinate_part(version) {
            versions.push(version.to_owned());
        }
        rest = &after[close + "</version>".len()..];
    }
    Ok(versions)
}

/// Extracts the `.lina` entries of a jar outside `META-INF/`,
/// and a `lina.toml` at its root, into `dest`, replacing what was there.
fn extract_jar(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| format!("not a jar: {error}"))?;
    remove_dir(dest)?;
    std::fs::create_dir_all(dest).map_err(|error| error.to_string())?;
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("not a jar: {error}"))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let manifest = relative == Path::new(MANIFEST_FILE);
        if relative.starts_with("META-INF") || !(is_module(&relative) || manifest) {
            continue;
        }
        let mut content = Vec::new();
        (&mut entry)
            .take(MAX_MODULE_BYTES + 1)
            .read_to_end(&mut content)
            .map_err(|error| format!("cannot read {} in the jar: {error}", relative.display()))?;
        if content.len() as u64 > MAX_MODULE_BYTES {
            return Err(format!(
                "{} in the jar is larger than {MAX_MODULE_BYTES} bytes",
                relative.display()
            ));
        }
        total += content.len() as u64;
        if total > MAX_JAR_BYTES {
            return Err(format!("the jar's modules exceed {MAX_JAR_BYTES} bytes"));
        }
        let target = dest.join(&relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&target, content)
            .map_err(|error| format!("cannot write {}: {error}", target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_downloads_never_redirect_to_http() {
        assert_eq!(protocols("https://repo.example/a.jar"), "=https");
        assert_eq!(protocols("http://repo.example/a.jar"), "=https,http");
    }

    #[test]
    fn reads_maven_metadata() {
        let xml = "<?xml version=\"1.0\"?>\n<metadata>\n  <groupId>org.acme</groupId>\n  \
                   <version>9.9</version>\n  <versioning>\n    <latest>1.2.0</latest>\n    \
                   <versions>\n      <version>1.0.0</version>\n      <version> 1.2.0 </version>\n      \
                   <version>bad version</version>\n    </versions>\n  </versioning>\n</metadata>\n";
        assert_eq!(metadata_versions(xml).unwrap(), vec!["1.0.0", "1.2.0"]);
        assert!(metadata_versions("<metadata/>").is_err());
        assert!(metadata_versions("<versions><version>1</versions>").is_err());
    }
}
