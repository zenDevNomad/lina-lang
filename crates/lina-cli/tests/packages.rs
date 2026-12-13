//! `lina fetch`, and scripts in a project importing modules from its
//! dependencies (docs/packages.md). The Maven repository is a `file://`
//! directory built here; nothing touches the network or `~/.m2`.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    // One directory per process: a second run of this binary at the same
    // time would otherwise remove the files of the first.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("cli-packages-{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn lina(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(args)
        .env("LINA_MAVEN_LOCAL", dir.join("empty-m2"))
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn jar(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, content) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn script_imports_modules_from_dependencies() {
    let dir = scratch("e2e");
    let repo = dir.join("repo");
    let jar_path = repo.join("org/acme/acme-strings/1.0.0/acme-strings-1.0.0.jar");
    write(
        &jar_path,
        &jar(&[
            ("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n"),
            (
                "org/acme/Strings.lina",
                "%lina 0.1\nexport var shout = (s: String) -> upper(s) ++ \"!\"\n",
            ),
        ]),
    );
    write(
        &dir.join("util/util/Twice.lina"),
        b"%lina 0.1\nexport var twice = (n) -> n * 2\n",
    );
    let app = dir.join("app");
    write(
        &app.join("lina.toml"),
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             strings = {{ maven = \"org.acme:acme-strings:1.0.0\", repository = \"file://{}\" }}\n\
             util = {{ path = \"../util\" }}\n",
            repo.display()
        )
        .as_bytes(),
    );
    write(
        &app.join("src/Local.lina"),
        b"%lina 0.1\nexport var same = (x) -> x\n",
    );
    let script = app.join("src/main.lina");
    write(
        &script,
        b"%lina 0.1\noutput application/json\nimport shout from org::acme::Strings\n\
          import twice from util::Twice\nimport same from Local\n---\n\
          { a: shout(\"hi\"), b: twice(21), c: same(true) }\n",
    );
    let script = script.to_str().unwrap();

    // Before `lina fetch`, the jar's modules are missing.
    let output = lina(&dir, &["run", "-f", script]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert!(
        text(&output.stderr).contains("lina fetch"),
        "{}",
        text(&output.stderr)
    );

    let output = lina(&dir, &["fetch", app.join("src").to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(
        text(&output.stdout).contains("wrote"),
        "{}",
        text(&output.stdout)
    );
    let lock = fs::read_to_string(app.join("lina.lock")).unwrap();
    assert!(lock.contains("[dependencies.strings]"), "{lock}");
    assert!(lock.contains("[dependencies.util]"), "{lock}");

    let output = lina(&dir, &["run", "-f", script]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let value: String = text(&output.stdout).split_whitespace().collect();
    assert_eq!(value, r#"{"a":"HI!","b":42,"c":true}"#);

    let output = lina(&dir, &["check", script]);
    assert!(output.status.success(), "{}", text(&output.stderr));

    // The REPL loads the script with the same dependencies.
    let mut repl = Command::new(env!("CARGO_BIN_EXE_lina"))
        .args(["repl", script])
        .env("LINA_MAVEN_LOCAL", dir.join("empty-m2"))
        .env("LINA_HISTORY", "")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    repl.stdin
        .take()
        .unwrap()
        .write_all(b"shout(\"repl\")\n")
        .unwrap();
    let output = repl.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(
        text(&output.stdout).contains("REPL!"),
        "{}",
        text(&output.stdout)
    );

    // Up to date: --locked passes and leaves the lock alone.
    let output = lina(&dir, &["fetch", "--locked", app.to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(!text(&output.stdout).contains("wrote"));

    // A republished jar no longer matches the lock.
    write(
        &jar_path,
        &jar(&[(
            "org/acme/Strings.lina",
            "%lina 0.1\nexport var shout = (s) -> s\n",
        )]),
    );
    let output = lina(&dir, &["fetch", app.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stderr).contains("checksum"),
        "{}",
        text(&output.stderr)
    );

    let output = lina(&dir, &["fetch", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    let output = lina(&dir, &["fetch", dir.join("repo").to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
}

/// A `file://` Maven repository with releases of `org.acme:strings` and
/// their `maven-metadata.xml`.
fn strings_repo(repo: &Path, versions: &[&str]) {
    let base = repo.join("org/acme/strings");
    let mut listed = String::new();
    for version in versions {
        write(
            &base.join(format!("{version}/strings-{version}.jar")),
            &jar(&[(
                "org/acme/Strings.lina",
                &format!("%lina 0.1\nexport var version = () -> \"{version}\"\n"),
            )]),
        );
        listed.push_str(&format!("<version>{version}</version>"));
    }
    write(
        &base.join("maven-metadata.xml"),
        format!("<metadata><versioning><versions>{listed}</versions></versioning></metadata>")
            .as_bytes(),
    );
}

#[test]
fn script_imports_a_transitive_dependency() {
    let dir = scratch("transitive");
    let repo = dir.join("repo");
    strings_repo(&repo, &["1.0.0", "1.1.0", "2.0.0"]);
    // The project needs `text`, a directory whose own lina.toml needs
    // `strings` ^1.0 from the Maven repository.
    write(
        &dir.join("text/lina.toml"),
        format!(
            "[package]\nname = \"text\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
             strings = {{ maven = \"org.acme:strings\", version = \"^1.0\", repository = \"file://{}\" }}\n",
            repo.display()
        )
        .as_bytes(),
    );
    write(
        &dir.join("text/acme/Text.lina"),
        b"%lina 0.1\nimport version from org::acme::Strings\nexport var banner = () -> \"text on \" ++ version()\n",
    );
    let app = dir.join("app");
    write(
        &app.join("lina.toml"),
        b"[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ntext = { path = \"../text\" }\n",
    );
    let script = app.join("main.lina");
    write(
        &script,
        b"%lina 0.1\noutput application/json\nimport banner from acme::Text\n\
          import version from org::acme::Strings\n---\n{ banner: banner(), strings: version() }\n",
    );
    let script = script.to_str().unwrap();

    // The path dependency has dependencies of its own: fetch first.
    let output = lina(&dir, &["run", "-f", script]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert!(
        text(&output.stderr).contains("lina fetch"),
        "{}",
        text(&output.stderr)
    );

    let output = lina(&dir, &["fetch", app.to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(
        text(&output.stdout).contains("fetched strings 1.1.0 (transitive)"),
        "{}",
        text(&output.stdout)
    );
    let lock = fs::read_to_string(app.join("lina.lock")).unwrap();
    assert!(lock.contains("version = 2\n"), "{lock}");
    assert!(
        lock.contains("maven = \"org.acme:strings:1.1.0\""),
        "{lock}"
    );
    assert!(
        lock.contains("transitive = true\nrequired-by = [\"text\"]"),
        "{lock}"
    );

    let output = lina(&dir, &["run", "-f", script]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let value: String = text(&output.stdout).split_whitespace().collect();
    assert_eq!(value, r#"{"banner":"texton1.1.0","strings":"1.1.0"}"#);

    // A newer 1.x release: the lock keeps 1.1.0; --update takes 1.2.0.
    strings_repo(&repo, &["1.0.0", "1.1.0", "1.2.0", "2.0.0"]);
    let output = lina(&dir, &["fetch", "--locked", app.to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let output = lina(&dir, &["fetch", "--update", app.to_str().unwrap()]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let output = lina(&dir, &["run", "-f", script]);
    let value: String = text(&output.stdout).split_whitespace().collect();
    assert!(value.contains(r#""strings":"1.2.0""#), "{value}");
}

#[test]
fn untrusted_runs_get_only_explicit_roots_and_the_script_directory() {
    let dir = scratch("untrusted");
    let app = dir.join("app");
    let file = app.join("src/main.lina");
    let lib = dir.join("lib");
    write(&app.join("lina.toml"), b"[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlib = { path = \"../lib\" }\n");
    write(&lib.join("Extra.lina"), b"export var extra = 41\n");
    write(&file, b"import extra from Extra\n---\nextra + 1");
    assert!(
        lina(&dir, &["fetch", app.to_str().unwrap()])
            .status
            .success()
    );
    let file = file.to_str().unwrap();
    let trusted = lina(&dir, &["run", "-f", file]);
    assert_eq!(
        text(&trusted.stdout).trim(),
        "42",
        "{}",
        text(&trusted.stderr)
    );
    let restricted = lina(&dir, &["run", "--untrusted", "-f", file]);
    assert!(!restricted.status.success());
    assert!(text(&restricted.stderr).contains("Extra"));
    let explicit = lina(
        &dir,
        &[
            "run",
            "--untrusted",
            "--path",
            lib.to_str().unwrap(),
            "-f",
            file,
        ],
    );
    assert_eq!(
        text(&explicit.stdout).trim(),
        "42",
        "{}",
        text(&explicit.stderr)
    );
}
