//! Fetching path, Maven-jar and git dependencies into a project, with the
//! lockfile and its checksums. Everything is local: the Maven repository is
//! a `file://` directory and the git remote a bare repository, both built
//! here.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use lina_packages::{Error, FetchOptions, LockedSource, Project};

fn scratch(name: &str) -> PathBuf {
    // One directory per process: a second run of this binary at the same
    // time would otherwise remove the files of the first.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("packages-{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(dir: &Path, dependencies: &str) -> Project {
    write(
        &dir.join("lina.toml"),
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n{dependencies}\n"
        ),
    );
    Project::open(dir).unwrap()
}

fn jar(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, text) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn file_url(path: &Path) -> String {
    format!("file://{}", path.display())
}

#[test]
fn path_dependency_is_locked_and_tracked() {
    let dir = scratch("path");
    write(
        &dir.join("lib/org/acme/Strings.lina"),
        "%lina 0.1\nvar shout = (s) -> upper(s)\n",
    );
    let app = dir.join("app");
    let project = project(&app, "lib = { path = \"../lib\" }");

    // No lockfile yet: --locked refuses to create one.
    let locked = FetchOptions {
        locked: true,
        ..FetchOptions::default()
    };
    assert!(matches!(
        project.fetch(&locked),
        Err(Error::LockOutdated { .. })
    ));

    let report = project.fetch(&FetchOptions::default()).unwrap();
    assert!(report.lock_written);
    let entry = &report.lock.dependencies["lib"];
    assert_eq!(
        entry.source,
        LockedSource::Path {
            path: "../lib".into()
        }
    );
    assert_eq!(
        entry.checksum,
        lina_packages::tree_checksum(&dir.join("lib")).unwrap()
    );
    assert_eq!(
        project.module_roots().unwrap(),
        vec![dir.join("lib").canonicalize().unwrap()]
    );

    // Nothing changed: the lock stays, and --locked passes.
    assert!(
        !project
            .fetch(&FetchOptions::default())
            .unwrap()
            .lock_written
    );
    project.fetch(&locked).unwrap();

    // A local directory may change: a plain fetch records the new
    // checksum, --locked reports the mismatch.
    write(
        &dir.join("lib/org/acme/Strings.lina"),
        "%lina 0.1\nvar shout = (s) -> upper(s) ++ \"!\"\n",
    );
    assert!(matches!(
        project.fetch(&locked),
        Err(Error::ChecksumMismatch { .. })
    ));
    assert!(
        project
            .fetch(&FetchOptions::default())
            .unwrap()
            .lock_written
    );

    // A missing directory is an error.
    let broken = self::project(&dir.join("broken"), "lib = { path = \"../nowhere\" }");
    assert!(matches!(
        broken.fetch(&FetchOptions::default()),
        Err(Error::Fetch { .. })
    ));
}

#[test]
fn maven_jar_from_a_file_repository() {
    let dir = scratch("maven");
    let repo = dir.join("repo");
    let jar_path = repo.join("org/acme/acme-strings/1.0.0/acme-strings-1.0.0-lina-library.jar");
    let bytes = jar(&[
        ("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n"),
        ("META-INF/org/Hidden.lina", "%lina 0.1\n---\n1"),
        (
            "org/acme/Strings.lina",
            "%lina 0.1\nvar shout = (s) -> upper(s)\n",
        ),
        ("org/acme/Helper.class", "not a module"),
    ]);
    fs::create_dir_all(jar_path.parent().unwrap()).unwrap();
    fs::write(&jar_path, &bytes).unwrap();
    let app = dir.join("app");
    let project = project(
        &app,
        &format!(
            "strings = {{ maven = \"org.acme:acme-strings:1.0.0:lina-library\", repository = \"{}\" }}",
            file_url(&repo)
        ),
    );

    // Not fetched yet: no roots.
    assert!(matches!(
        project.module_roots(),
        Err(Error::NotFetched { .. })
    ));

    let report = project.fetch(&FetchOptions::default()).unwrap();
    let entry = &report.lock.dependencies["strings"];
    let LockedSource::Maven { coordinates, url } = &entry.source else {
        panic!("{entry:?}")
    };
    assert_eq!(coordinates, "org.acme:acme-strings:1.0.0:lina-library");
    assert_eq!(*url, file_url(&jar_path));
    let digest = {
        use sha2::Digest as _;
        sha2::Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    assert_eq!(entry.checksum, format!("sha256:{digest}"));
    let root = app.join(".lina/deps/strings");
    assert!(root.join("org/acme/Strings.lina").is_file());
    assert!(!root.join("org/acme/Helper.class").exists());
    assert!(!root.join("META-INF").exists());
    assert_eq!(
        project.module_roots().unwrap(),
        vec![root.canonicalize().unwrap()]
    );
    let lock_text = fs::read_to_string(app.join("lina.lock")).unwrap();
    assert!(lock_text.contains("source = \"maven\""), "{lock_text}");

    // The jar is republished with other content: the checksum catches it.
    fs::write(
        &jar_path,
        jar(&[("org/acme/Strings.lina", "%lina 0.1\nvar shout = (s) -> s\n")]),
    )
    .unwrap();
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(
        matches!(&error, Error::ChecksumMismatch { name, .. } if name == "strings"),
        "{error}"
    );
    // The lockfile is left as it was.
    assert_eq!(
        fs::read_to_string(app.join("lina.lock")).unwrap(),
        lock_text
    );
}

#[test]
fn maven_jar_from_the_local_repository() {
    let dir = scratch("maven-local");
    let local = dir.join("m2");
    let jar_path = local.join("org/acme/dates/2.1/dates-2.1.jar");
    fs::create_dir_all(jar_path.parent().unwrap()).unwrap();
    fs::write(
        &jar_path,
        jar(&[("org/acme/Dates.lina", "%lina 0.1\nvar today = () -> 1\n")]),
    )
    .unwrap();
    // The repository is never contacted: the local repository has the jar.
    let project = project(
        &dir.join("app"),
        "dates = { maven = \"org.acme:dates:2.1\", repository = \"https://invalid.example/maven2\" }",
    );
    let options = FetchOptions {
        maven_local: Some(local),
        ..FetchOptions::default()
    };
    let report = project.fetch(&options).unwrap();
    let LockedSource::Maven { url, .. } = &report.lock.dependencies["dates"].source else {
        panic!()
    };
    // The lock names the manifest's repository, not the local copy.
    assert_eq!(
        url,
        "https://invalid.example/maven2/org/acme/dates/2.1/dates-2.1.jar"
    );
    assert!(
        dir.join("app/.lina/deps/dates/org/acme/Dates.lina")
            .is_file()
    );
}

fn git_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Lina",
            "-c",
            "user.email=lina@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn git_dependency_from_a_bare_repository() {
    if !git_available() {
        eprintln!("skipped: git is not installed");
        return;
    }
    let dir = scratch("git");
    let work = dir.join("work");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet"]);
    write(
        &work.join("src/org/acme/Strings.lina"),
        "%lina 0.1\nvar shout = (s) -> upper(s)\n",
    );
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "first"]);
    git(&work, &["tag", "v1"]);
    let first = git(&work, &["rev-parse", "HEAD"]);
    write(
        &work.join("src/org/acme/Strings.lina"),
        "%lina 0.1\nvar shout = (s) -> upper(s) ++ \"!\"\n",
    );
    git(&work, &["commit", "--quiet", "-am", "second"]);
    let second = git(&work, &["rev-parse", "HEAD"]);
    let bare = dir.join("strings.git");
    git(
        &dir,
        &[
            "clone",
            "--quiet",
            "--bare",
            work.to_str().unwrap(),
            "strings.git",
        ],
    );
    let url = file_url(&bare);

    let app = dir.join("app");
    let project = project(
        &app,
        &format!(
            "tagged = {{ git = \"{url}\", tag = \"v1\", subdir = \"src\" }}\n\
             latest = {{ git = \"{url}\", subdir = \"src\" }}"
        ),
    );
    let report = project.fetch(&FetchOptions::default()).unwrap();
    let commit = |name: &str| match &report.lock.dependencies[name].source {
        LockedSource::Git { commit, .. } => commit.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(commit("tagged"), first);
    assert_eq!(commit("latest"), second);
    let tagged = app.join(".lina/deps/tagged/src/org/acme/Strings.lina");
    assert!(!fs::read_to_string(&tagged).unwrap().contains('!'));
    assert_eq!(
        project.module_roots().unwrap(),
        vec![
            app.join(".lina/deps/latest/src").canonicalize().unwrap(),
            app.join(".lina/deps/tagged/src").canonicalize().unwrap(),
        ]
    );

    // A new commit upstream: the lock keeps `latest` at its commit until
    // an update.
    write(
        &work.join("src/org/acme/Strings.lina"),
        "%lina 0.1\nvar shout = (s) -> \"third\"\n",
    );
    git(&work, &["commit", "--quiet", "-am", "third"]);
    git(
        &work,
        &["push", "--quiet", bare.to_str().unwrap(), "HEAD:main"],
    );
    let third = git(&work, &["rev-parse", "HEAD"]);
    fs::remove_dir_all(app.join(".lina")).unwrap();
    let again = project.fetch(&FetchOptions::default()).unwrap();
    assert!(!again.lock_written);
    assert_eq!(again.lock, report.lock);
    let updated = project
        .fetch(&FetchOptions {
            update: true,
            ..FetchOptions::default()
        })
        .unwrap();
    assert!(updated.lock_written);
    let LockedSource::Git { commit, .. } = &updated.lock.dependencies["latest"].source else {
        panic!()
    };
    assert_eq!(*commit, third);

    // Editing a fetched module is caught by the checksum.
    write(&tagged, "%lina 0.1\nvar shout = (s) -> \"tampered\"\n");
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(
        matches!(&error, Error::ChecksumMismatch { name, .. } if name == "tagged"),
        "{error}"
    );

    // Changing the manifest needs a fetch before the roots are usable.
    let project = self::project(
        &app,
        &format!("tagged = {{ git = \"{url}\", rev = \"{second}\", subdir = \"src\" }}"),
    );
    assert!(matches!(
        project.module_roots(),
        Err(Error::NotFetched { .. })
    ));
    let missing = self::project(
        &dir.join("missing"),
        &format!("x = {{ git = \"{url}\", tag = \"v9\" }}"),
    );
    let error = missing.fetch(&FetchOptions::default()).unwrap_err();
    assert!(error.to_string().contains("no commit"), "{error}");
}

#[test]
fn finds_the_project_above_a_script() {
    let dir = scratch("find");
    project(&dir, "");
    write(&dir.join("src/deep/main.lina"), "%lina 0.1\n---\n1");
    let found = Project::find(&dir.join("src/deep/main.lina"))
        .unwrap()
        .unwrap();
    assert_eq!(found.manifest.name, "app");
    assert_eq!(found.dir, dir);
    assert!(found.module_roots().unwrap().is_empty());
    let outside = scratch("find-none");
    // The scratch directory is under target/, which has no lina.toml.
    assert!(Project::find(&outside).unwrap().is_none());
    // An empty project needs no lockfile, even with --locked.
    let report = found
        .fetch(&FetchOptions {
            locked: true,
            ..FetchOptions::default()
        })
        .unwrap();
    assert!(!report.lock_written);
}

/// A library's `lina.toml`.
fn library_manifest(name: &str, dependencies: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\n\n[dependencies]\n{dependencies}\n")
}

/// A git repository at `dir` with a commit and a tag per release, each
/// writing its files. The working repository itself is the remote.
fn git_repo(dir: &Path, releases: &[(&str, &[(&str, &str)])]) -> String {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--quiet"]);
    for (tag, files) in releases {
        git_release(dir, tag, files);
    }
    file_url(dir)
}

fn git_release(dir: &Path, tag: &str, files: &[(&str, &str)]) {
    for (path, text) in files {
        write(&dir.join(path), text);
    }
    git(dir, &["add", "."]);
    git(dir, &["commit", "--quiet", "-m", tag]);
    git(dir, &["tag", tag]);
}

fn strings_module(version: &str) -> String {
    format!("%lina 0.1\nvar version = () -> \"{version}\"\n")
}

fn locked_tag(report: &lina_packages::FetchReport, name: &str) -> String {
    match &report.lock.dependencies[name].source {
        LockedSource::Git { reference, .. } => reference.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn git_version_ranges_and_transitive_dependencies() {
    if !git_available() {
        eprintln!("skipped: git is not installed");
        return;
    }
    let dir = scratch("git-versions");
    let module = "org/acme/Strings.lina";
    let (v1, v12, rc, v2) = (
        strings_module("1.0.0"),
        strings_module("1.2.0"),
        strings_module("1.3.0-rc.1"),
        strings_module("2.0.0"),
    );
    let strings_dir = dir.join("strings");
    let strings = git_repo(
        &strings_dir,
        &[
            ("v1.0.0", &[(module, &v1)]),
            ("v1.2.0", &[(module, &v12)]),
            ("1.3.0-rc.1", &[(module, &rc)]),
            ("v2.0.0", &[(module, &v2)]),
            ("nightly", &[("README", "not a version")]),
        ],
    );
    // `text` needs `strings` ^1.0 and a directory inside itself.
    let text_manifest = library_manifest(
        "text",
        &format!(
            "strings = {{ git = \"{strings}\", version = \"^1.0\" }}\n\
             vendor = {{ path = \"vendor\" }}"
        ),
    );
    let text = git_repo(
        &dir.join("text"),
        &[(
            "v0.1.0",
            &[
                ("lina.toml", &text_manifest),
                ("org/acme/Text.lina", "%lina 0.1\nvar hi = () -> 1\n"),
                (
                    "vendor/org/acme/Vendored.lina",
                    "%lina 0.1\nvar v = () -> 1\n",
                ),
            ],
        )],
    );
    let app = dir.join("app");
    let project = project(
        &app,
        &format!("text = {{ git = \"{text}\", version = \"^0.1\" }}"),
    );
    let report = project.fetch(&FetchOptions::default()).unwrap();

    // The highest ^1.0 release: not the pre-release, not 2.0.0.
    assert_eq!(locked_tag(&report, "strings"), "tag:v1.2.0");
    assert_eq!(locked_tag(&report, "text"), "tag:v0.1.0");
    let entry = &report.lock.dependencies["strings"];
    assert_eq!(entry.version.as_deref(), Some("1.2.0"));
    assert_eq!(entry.requirements, vec!["^1.0"]);
    assert!(entry.transitive);
    assert_eq!(entry.required_by, vec!["text"]);
    let text_entry = &report.lock.dependencies["text"];
    assert!(!text_entry.transitive && text_entry.required_by.is_empty());
    assert_eq!(text_entry.dependencies, vec!["strings", "vendor"]);
    assert_eq!(
        report.lock.dependencies["vendor"].source,
        LockedSource::Path {
            path: ".lina/deps/text/vendor".into()
        }
    );
    let lock_text = fs::read_to_string(app.join("lina.lock")).unwrap();
    assert!(lock_text.starts_with("# Written by `lina fetch`. Do not edit.\nversion = 2\n"));
    assert!(
        lock_text.contains("required-by = [\"text\"]"),
        "{lock_text}"
    );

    // The root's dependencies first, then breadth-first.
    let deps = app.join(".lina/deps");
    assert_eq!(
        project.module_roots().unwrap(),
        vec![
            deps.join("text").canonicalize().unwrap(),
            deps.join("strings").canonicalize().unwrap(),
            deps.join("text/vendor").canonicalize().unwrap(),
        ]
    );
    let names: Vec<&str> = report.roots.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["text", "strings", "vendor"]);
    assert_eq!(
        fs::read_to_string(deps.join("strings").join(module)).unwrap(),
        v12
    );

    // A new release: the lock keeps 1.2.0 until --update.
    git_release(
        &strings_dir,
        "v1.4.0",
        &[(module, &strings_module("1.4.0"))],
    );
    let locked = FetchOptions {
        locked: true,
        ..FetchOptions::default()
    };
    assert!(!project.fetch(&locked).unwrap().lock_written);
    assert!(
        !project
            .fetch(&FetchOptions::default())
            .unwrap()
            .lock_written
    );
    let update = FetchOptions {
        update: true,
        ..FetchOptions::default()
    };
    let updated = project.fetch(&update).unwrap();
    assert_eq!(locked_tag(&updated, "strings"), "tag:v1.4.0");
    assert_eq!(
        updated.lock.dependencies["strings"].version.as_deref(),
        Some("1.4.0")
    );

    // The root asks for less than the locked 1.4.0: the highest version
    // that satisfies both requirements. --locked refuses the change.
    let with = |spec: &str| {
        self::project(
            &app,
            &format!("text = {{ git = \"{text}\", version = \"^0.1\" }}\nstrings = {spec}"),
        )
    };
    let project = with(&format!("{{ git = \"{strings}\", version = \"<1.3\" }}"));
    let error = project.fetch(&locked).unwrap_err();
    assert!(matches!(error, Error::LockOutdated { .. }), "{error}");
    let report = project.fetch(&FetchOptions::default()).unwrap();
    assert_eq!(locked_tag(&report, "strings"), "tag:v1.2.0");
    let entry = &report.lock.dependencies["strings"];
    assert!(!entry.transitive);
    assert_eq!(entry.requirements, vec!["<1.3", "^1.0"]);
    assert_eq!(entry.required_by, vec!["text"]);

    // The root's tag wins when it satisfies the others.
    let project = with(&format!("{{ git = \"{strings}\", tag = \"v1.0.0\" }}"));
    let report = project.fetch(&FetchOptions::default()).unwrap();
    assert_eq!(locked_tag(&report, "strings"), "tag:v1.0.0");
    assert_eq!(
        fs::read_to_string(deps.join("strings").join(module)).unwrap(),
        v1
    );

    // Requirements nothing satisfies, a tag outside the range, another
    // source under the same name.
    let cases = [
        (
            format!("{{ git = \"{strings}\", version = \"^2\" }}"),
            "no version satisfies `^2` (the project `app`) and `^1.0` (`text`)",
        ),
        (
            format!("{{ git = \"{strings}\", tag = \"v2.0.0\" }}"),
            "the project `app` requires `tag:v2.0.0`, but `text` requires `^1.0`",
        ),
        (
            format!("{{ git = \"{strings}\", branch = \"main\" }}"),
            "which names no version",
        ),
        (
            format!("{{ git = \"{text}\" }}"),
            &format!("the project `app` requires the git repository {text}, but `"),
        ),
    ];
    for (spec, message) in cases {
        let error = with(&spec).fetch(&FetchOptions::default()).unwrap_err();
        assert!(
            matches!(&error, Error::Conflict { name, .. } if name == "strings"),
            "{error}"
        );
        assert!(error.to_string().contains(message), "{spec}: {error}");
    }
}

/// A `file://` Maven repository with `versions` of `org.acme:<artifact>`,
/// each jar holding `entries`, and a `maven-metadata.xml` listing them.
fn maven_repo(repo: &Path, artifact: &str, versions: &[(&str, Vec<(&str, String)>)]) {
    let base = repo.join("org/acme").join(artifact);
    let mut listed = String::new();
    for (version, entries) in versions {
        let entries: Vec<(&str, &str)> = entries.iter().map(|(n, t)| (*n, t.as_str())).collect();
        let jar_path = base.join(format!("{version}/{artifact}-{version}.jar"));
        fs::create_dir_all(jar_path.parent().unwrap()).unwrap();
        fs::write(&jar_path, jar(&entries)).unwrap();
        listed.push_str(&format!("      <version>{version}</version>\n"));
    }
    write(
        &base.join("maven-metadata.xml"),
        &format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>org.acme</groupId>\n  \
             <artifactId>{artifact}</artifactId>\n  <versioning>\n    <versions>\n{listed}    \
             </versions>\n  </versioning>\n</metadata>\n"
        ),
    );
}

#[test]
fn maven_version_ranges_and_dependencies_in_jars() {
    let dir = scratch("maven-versions");
    let repo = dir.join("repo");
    let url = file_url(&repo);
    let module = |version: &str| vec![("org/acme/Strings.lina", strings_module(version))];
    maven_repo(
        &repo,
        "strings",
        &[
            ("1.0", module("1.0")),
            ("1.1.0", module("1.1.0")),
            ("1.2.0-SNAPSHOT", module("1.2.0-SNAPSHOT")),
            ("2.0.0", module("2.0.0")),
        ],
    );
    // The `text` jar carries a lina.toml that needs strings ~1.0.
    let text_manifest = library_manifest(
        "text",
        &format!(
            "strings = {{ maven = \"org.acme:strings\", version = \"~1.0\", repository = \"{url}\" }}"
        ),
    );
    maven_repo(
        &repo,
        "text",
        &[(
            "0.3.0",
            vec![
                ("lina.toml", text_manifest),
                (
                    "org/acme/Text.lina",
                    "%lina 0.1\nvar t = () -> 1\n".to_owned(),
                ),
            ],
        )],
    );
    let app = dir.join("app");
    let project = project(
        &app,
        &format!(
            "text = {{ maven = \"org.acme:text\", version = \">=0.1\", repository = \"{url}\" }}\n\
             strings = {{ maven = \"org.acme:strings\", version = \"^1\", repository = \"{url}\" }}"
        ),
    );
    let report = project.fetch(&FetchOptions::default()).unwrap();
    let coordinates = |name: &str| match &report.lock.dependencies[name].source {
        LockedSource::Maven { coordinates, .. } => coordinates.clone(),
        other => panic!("{other:?}"),
    };
    // ^1 and ~1.0 (= 1.0.x): 1.0, not 1.1.0 or the snapshot.
    assert_eq!(coordinates("strings"), "org.acme:strings:1.0");
    assert_eq!(coordinates("text"), "org.acme:text:0.3.0");
    let entry = &report.lock.dependencies["strings"];
    assert_eq!(entry.version.as_deref(), Some("1.0"));
    assert_eq!(entry.requirements, vec!["^1", "~1.0"]);
    assert_eq!(
        report.lock.dependencies["text"].dependencies,
        vec!["strings"]
    );
    assert!(app.join(".lina/deps/text/lina.toml").is_file());

    // The local repository's metadata comes first.
    let local = dir.join("m2");
    write(
        &local.join("org/acme/strings/maven-metadata-local.xml"),
        "<metadata><versioning><versions><version>1.0</version></versions></versioning></metadata>",
    );
    let only_strings = self::project(
        &dir.join("other"),
        &format!(
            "strings = {{ maven = \"org.acme:strings\", version = \"*\", repository = \"{url}\" }}"
        ),
    );
    let options = FetchOptions {
        maven_local: Some(local),
        ..FetchOptions::default()
    };
    let report = only_strings.fetch(&options).unwrap();
    let LockedSource::Maven { coordinates, .. } = &report.lock.dependencies["strings"].source
    else {
        panic!()
    };
    assert_eq!(coordinates, "org.acme:strings:1.0");
    // Without it, `*` is the highest release.
    let report = only_strings
        .fetch(&FetchOptions {
            update: true,
            ..FetchOptions::default()
        })
        .unwrap();
    assert_eq!(
        report.lock.dependencies["strings"].version.as_deref(),
        Some("2.0.0")
    );

    // An exact version outside another package's range.
    let pinned = self::project(
        &app,
        &format!(
            "text = {{ maven = \"org.acme:text:0.3.0\", repository = \"{url}\" }}\n\
             strings = {{ maven = \"org.acme:strings:1.1.0\", repository = \"{url}\" }}"
        ),
    );
    let error = pinned.fetch(&FetchOptions::default()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("the project `app` requires `1.1.0`, but `text` requires `~1.0`"),
        "{error}"
    );
}

#[test]
fn path_dependencies_conflicts_cycles_and_version_1_locks() {
    let dir = scratch("graph");
    let module = |path: &Path| {
        write(
            &path.join("org/acme/M.lina"),
            "%lina 0.1\nvar m = () -> 1\n",
        )
    };
    for lib in ["a", "b", "c1", "c2"] {
        module(&dir.join(lib));
    }
    // a and b both need `common`, from different directories.
    write(
        &dir.join("a/lina.toml"),
        &library_manifest("a", "common = { path = \"../c1\" }"),
    );
    write(
        &dir.join("b/lina.toml"),
        &library_manifest("b", "common = { path = \"../c2\" }"),
    );
    let app = dir.join("app");
    let project = project(&app, "a = { path = \"../a\" }\nb = { path = \"../b\" }");
    // Not fetched: the path dependencies have dependencies of their own.
    assert!(matches!(
        project.module_roots(),
        Err(Error::NotFetched { .. })
    ));
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(
        matches!(&error, Error::Conflict { name, .. } if name == "common"),
        "{error}"
    );
    assert!(
        error.to_string().contains("`a` requires the directory"),
        "{error}"
    );

    // The same directory through another path is the same package.
    write(
        &dir.join("b/lina.toml"),
        &library_manifest("b", "common = { path = \"../a/../c1\" }"),
    );
    let report = project.fetch(&FetchOptions::default()).unwrap();
    assert_eq!(
        report.lock.dependencies["common"].source,
        LockedSource::Path {
            path: "../a/../c1".into()
        }
    );
    assert_eq!(
        report.lock.dependencies["common"].required_by,
        vec!["a", "b"]
    );
    assert_eq!(project.module_roots().unwrap().len(), 3);

    // A cycle: b needs common, which needs b.
    write(
        &dir.join("c1/lina.toml"),
        &library_manifest("c1", "b = { path = \"../b\" }"),
    );
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Cycle { .. }), "{error}");
    assert!(
        error.to_string().contains("cycle: common -> b -> common"),
        "{error}"
    );
    // A dependency on the project itself.
    write(
        &dir.join("c1/lina.toml"),
        &library_manifest("c1", "app = { path = \"../app\" }"),
    );
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(error.to_string().contains("the project itself"), "{error}");
    fs::remove_file(dir.join("c1/lina.toml")).unwrap();

    // A lockfile of version 1, written before versions and transitive
    // dependencies, is refused.
    let v1 = dir.join("v1");
    let project = self::project(&v1, "c2 = { path = \"../c2\" }");
    let checksum = lina_packages::tree_checksum(&dir.join("c2")).unwrap();
    write(
        &v1.join("lina.lock"),
        &format!(
            "version = 1\n\n[dependencies.c2]\nsource = \"path\"\npath = \"../c2\"\nchecksum = \"{checksum}\"\n"
        ),
    );
    let error = project.fetch(&FetchOptions::default()).unwrap_err();
    assert!(
        error.to_string().contains("unsupported lockfile version"),
        "{error}"
    );
}

#[test]
fn concurrent_fetches_serialize_cache_changes_and_publish_one_lockfile() {
    let dir = scratch("concurrent");
    let repo = dir.join("repo");
    let archive = repo.join("org/acme/strings/1/strings-1.jar");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&archive, jar(&[("org/acme/Strings.lina", "var name = 3")])).unwrap();
    let app = project(
        &dir.join("app"),
        &format!(
            "strings = {{ maven = \"org.acme:strings:1\", repository = \"{}\" }}",
            file_url(&repo)
        ),
    );
    let barrier = std::sync::Barrier::new(8);
    let writers = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    app.fetch(&FetchOptions::default()).unwrap().lock_written
                })
            })
            .collect();
        calls
            .into_iter()
            .map(|call| call.join().unwrap())
            .filter(|wrote| *wrote)
            .count()
    });
    assert_eq!(writers, 1);
    assert_eq!(app.read_lock().unwrap().unwrap().dependencies.len(), 1);
    assert_eq!(
        fs::read_to_string(app.cache_dir().join("strings/org/acme/Strings.lina")).unwrap(),
        "var name = 3"
    );
}

#[test]
fn oversized_jar_is_rejected_before_it_is_read_or_extracted() {
    let dir = scratch("oversized");
    let repo = dir.join("repo");
    let archive = repo.join("org/acme/big/1/big-1.jar");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::File::create(&archive)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    let app = project(
        &dir.join("app"),
        &format!(
            "big = {{ maven = \"org.acme:big:1\", repository = \"{}\" }}",
            file_url(&repo)
        ),
    );
    let error = app.fetch(&FetchOptions::default()).unwrap_err().to_string();
    assert!(error.contains("exceeds 268435456 bytes"), "{error}");
    assert!(!app.lock_path().exists());
}
