# Packages

A Lina project is a directory with a `lina.toml` manifest. The manifest names the project and the libraries of Lina (`.lina`) modules it depends on. `lina fetch` fetches them, and the libraries they depend on, and records what it fetched in `lina.lock`; scripts in the project then import their modules like any other module.

## The manifest

```toml
[package]
name = "orders"
version = "1.0.0"

[dependencies]
# A directory, relative to lina.toml.
common = { path = "../common" }
# A git repository: the highest tag that satisfies a version requirement,
# or exactly a tag, a commit (`rev`), a branch, or the default branch.
strings = { git = "https://github.com/acme/lina-strings.git", version = "^1.2" }
dates = { git = "https://github.com/acme/lina-dates.git", rev = "4f2a9c1", subdir = "src/main/resources" }
# A jar in a Maven repository (Maven Central unless `repository` says otherwise),
# either with the version in the coordinates...
acme = { maven = "org.acme:acme-lib:1.0.0:lina-library", repository = "https://maven.acme.example/releases" }
# ...or as `group:artifact` with a `version` (exact or a requirement) and a `classifier`.
money = { maven = "org.acme:money", version = ">=2.1, <3.0", classifier = "lina-library" }

[dependencies.local-jar]
maven = "org.acme:other:2.0.0"
repository = "file:///opt/maven-mirror"
```

A dependency is a directory of modules at their module paths: `org/acme/Strings.lina` is the module `org::acme::Strings`. `subdir` (for `path` and `git`) names the directory inside the dependency that holds them. Dependency names may use letters, digits, `_`, `-` and `.`; each becomes a directory under `.lina/deps/`.

The keys of a dependency:

| Source | Keys |
| --- | --- |
| `path` | `path`, `subdir` |
| `git` | `git`, at most one of `version`, `tag`, `rev`, `branch`; `subdir` |
| `maven` | `maven = "group:artifact:version[:classifier]"`, or `maven = "group:artifact"` with `version` and an optional `classifier`; `repository` |

A Maven `version` that starts with `^`, `~`, `=`, `>`, `<` or `*`, or contains a comma, is a requirement; any other is the exact Maven version (`1.0`, `2.1.0-RC1`).

The manifest is read with a strict subset of TOML: tables, inline tables, strings, integers, booleans and single-line arrays. Dotted keys, multi-line strings, dates, floats and arrays of tables are errors, as are unknown sections and keys. Errors give the line.

## Versions and requirements

Versions are semantic versions, `MAJOR.MINOR.PATCH` with an optional `-PRE` (pre-release) and `+BUILD` (ignored). Git tags named `vX.Y.Z` or `X.Y.Z` are versions; other tags are ignored by requirements. Maven versions with one to three numeric parts read as versions with the missing parts 0 (`1.0` is `1.0.0`), and a `-qualifier` makes them pre-releases (`1.0-SNAPSHOT`).

A requirement is `*` or comparators joined by commas, all of which must hold:

| Requirement | Means |
| --- | --- |
| `1.2.3`, `=1.2.3` | exactly 1.2.3; `=1.2` is any 1.2.x, `=1` any 1.x |
| `^1.2.3` | `>=1.2.3, <2.0.0`; `^0.2.3` is `>=0.2.3, <0.3.0`, `^0.0.3` is `=0.0.3` |
| `^1.2`, `^1` | `>=1.2.0, <2.0.0`, `>=1.0.0, <2.0.0`; `^0` is `<1.0.0` |
| `~1.2.3` | `>=1.2.3, <1.3.0`; `~1.2` is `=1.2`, `~1` is `=1` |
| `>`, `>=`, `<`, `<=` | with a full or partial version: `>1.2` is `>=1.3.0`, `<=1.2` is `<1.3.0` |
| `*` | any release |

A pre-release matches only a requirement that names a pre-release of the same `MAJOR.MINOR.PATCH`: `^1.0` never picks `1.3.0-rc.1`, `>=1.3.0-rc` does. Wildcards such as `1.2.*` are not supported.

A git requirement is resolved against the repository's tags (`git ls-remote --tags`); a Maven requirement against the `<versions>` of the artifact's `maven-metadata.xml`, read from the local repository (`maven-metadata.xml`, else `maven-metadata-local.xml`) when it has one, else from the repository. Both pick the highest version that satisfies every requirement on the dependency.

## Transitive dependencies

A fetched dependency whose root (its `subdir`, if it has one) holds a `lina.toml` brings that manifest's `[dependencies]`. A jar's `lina.toml` at the jar's root is extracted for this. Path dependencies in such a manifest are relative to it; in a git or Maven dependency they must stay inside it.

The whole graph is resolved, one directory per dependency name:

- When several packages name the same dependency, they must name the same source: the same git URL and `subdir`, the same Maven `group:artifact` and classifier, or the same directory (compared after resolving `..` and symbolic links). Otherwise `lina fetch` fails and names both requesters. The repository of a Maven dependency is the first requester's, the root manifest's when it names it.
- Exact pins (a `tag`, `rev`, `branch`, the default branch, or an exact Maven version) must agree with each other and satisfy every requirement on the same dependency; a `rev` or `branch` has no version, so it cannot satisfy a requirement. The root manifest's pins take part like any other, so they win when they satisfy the others. Without a pin, the highest version that satisfies all requirements is picked; when none does, the error lists the requirements and the latest versions.
- A dependency on an ancestor (a cycle, including a path back to the project itself) is an error that shows the cycle.

Resolution does not backtrack: it does not try older versions of a package to find a combination whose own requirements agree.

## Fetching

```text
lina fetch [DIR] [--locked] [--update]
```

- `path`: used in place; nothing is copied.
- `git`: cloned with the `git` command line into `.lina/deps/<name>/` and checked out at the commit.
- `maven`: the jar comes from the local repository (`$LINA_MAVEN_LOCAL`, else `~/.m2/repository`) when it has it, else from the repository: a `file://` URL is read directly, an `https://` or `http://` URL is downloaded with the `curl` command line, following redirects, but never from `https://` to `http://`. The jar's `.lina` entries outside `META-INF/`, and a `lina.toml` at its root, are extracted into `.lina/deps/<name>/`; other entries are ignored, and entries whose path would leave that directory are skipped.

Fetches in the same project run one at a time. The operating system releases the lock on `.lina/fetch.lock` when the command exits. A changed `lina.lock` is replaced in a single rename. Maven jars are limited to 256 MiB and Maven metadata to 16 MiB, including files read from local repositories.

Add `.lina/` to `.gitignore` and commit `lina.lock`.

## The lockfile

`lina.lock` records, for each dependency in the graph, its exact source, a SHA-256 checksum, the version it resolved to, what was asked of it, and its place in the graph:

```toml
# Written by `lina fetch`. Do not edit.
version = 2

[dependencies.strings]
source = "git"
git = "https://github.com/acme/lina-strings.git"
reference = "tag:v1.4.0"
commit = "9b1c0e3f5d0b6f6c2b0b7a3d8e4f1a2b3c4d5e6f"
version = "1.4.0"
requirements = ["^1.2", "^1.3"]
dependencies = ["acme"]
checksum = "sha256:…"

[dependencies.acme]
source = "maven"
maven = "org.acme:acme-lib:1.0.0:lina-library"
url = "https://maven.acme.example/releases/org/acme/acme-lib/1.0.0/acme-lib-1.0.0-lina-library.jar"
version = "1.0.0"
requirements = ["^1.0"]
transitive = true
required-by = ["strings"]
checksum = "sha256:…"
```

- `reference`: what was checked out (`tag:…`, `rev:…`, `branch:…` or `default`); a version requirement records the tag it picked.
- `version`: the tag's semantic version, or the Maven version.
- `requirements`: what the requesters asked for, sorted: requirements as written, git pins as `tag:…`, `rev:…`, `branch:…` or `default`, exact Maven versions as written.
- `dependencies`: the names the dependency's own `lina.toml` names.
- `transitive = true`: the root manifest does not name it; `required-by`: the dependencies that name it (the root project is not listed).
- A path dependency's `path` is relative to the project: `../common`, or `.lina/deps/text/vendor` for a path inside a fetched dependency.

The checksum of a Maven dependency is that of the jar's bytes. That of a path or git dependency is computed over its module files: SHA-256 over the `.lina` files sorted by relative path, each as the path (with `/`), a NUL byte, the length as 8 little-endian bytes and the content. Hidden entries (such as `.git`) and symbolic links are left out.

`lina fetch` keeps a locked dependency at what the lock says as long as it still satisfies every requirement: a version range stays at its locked version even when newer versions exist, a git dependency stays at its locked commit even when its branch or tag has moved, and a jar must have the locked checksum. A git checkout or jar whose content no longer matches its checksum is an error. A path dependency may change; `lina fetch` records its new checksum and reads its `lina.toml` again. An entry whose requirements it no longer satisfies, or whose source changed, is resolved again, and entries no longer in the graph are dropped.

- `--locked` fails, without writing `lina.lock`, when the lock is missing or the resolved graph would differ from it, including a changed path dependency. Use it in CI.
- `--update` ignores the lock and resolves every dependency again (requirements move to the highest matching version, git branches and tags to their current commit).

## Using dependencies

`lina run --untrusted` skips dependency discovery and ignores `LINA_PATH`. Use `--path` to grant access to specific module roots.

`lina run`, `lina check`, `lina analyze`, `lina unit`, the REPL's `:load` and the language server look for a `lina.toml` in the script's directory and above it. When they find one, each dependency's directory becomes a module root, in addition to the `--path` roots; without `--path`, the script's own directory stays the first root. The roots are the root manifest's dependencies in name order, then the transitive ones breadth-first, as `lina.lock` records them; a script, and every dependency, can import the modules of any of them. Each root confines the files read from it, as `--path` roots do. These commands never fetch: a git or Maven dependency that is not fetched for the manifest as it is now, or a path dependency with dependencies of its own that are not in `lina.lock`, is an error that asks for `lina fetch`.

Hosts use the same logic from the `lina-packages` crate: `Project::find(path)` finds the project, `Project::fetch(&FetchOptions)` fetches, and `Project::module_roots()` gives the roots to pass to `Engine::with_module_roots`. `lina_packages::VersionReq` and `Version` parse and match requirements.

## Not done

- Publishing: there is no `lina publish`; libraries are published as git tags or Maven jars with other tools.
- A registry: dependencies name their git URL or Maven repository; there is no index of Lina packages.
- Backtracking resolution, version overrides or `[patch]` sections, and features.
- Module isolation between dependencies: all roots form one module path, so two dependencies must not ship the same module path.
- Maven transitive dependencies from `.pom` files: only a `lina.toml` in the jar brings dependencies.
