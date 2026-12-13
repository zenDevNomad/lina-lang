//! `xtask java`: builds the JVM bindings under `bindings/` and runs their
//! tests on this machine, as CI would.
//!
//! It finds a JDK 25 or newer (Maven itself may run on an older default
//! JDK), puts it first on the `PATH`, and runs Maven in batch mode with one
//! thread and at a low priority, so a build does not take the machine over.
//! The `lina-java` build runs `cargo build -p lina-capi` itself;
//! `CARGO_BUILD_JOBS` defaults to 4 for it.

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};

use crate::repo_root;

/// The oldest JDK the bindings compile with (`--release 25`).
const MIN_JDK: u32 = 25;

const USAGE: &str = "\
usage: cargo run -p xtask -- java [build|test|verify] [options] [-- <maven arguments>]

  native   build and test native images with GraalVM (see java native --help)
  build    compile and install every binding into ~/.m2, without tests
  test     the same with every test (the default)
  verify   `test`, then check that the jars hold the native library and
           the WebAssembly module

options:
  --no-spring          leave out the Spring Boot starter
  --only <artifact>    build one module and what it needs (-pl <artifact> -am),
                       such as lina-java or camel-lina
  --offline            pass -o to Maven
  --no-nice            run Maven at the normal priority

environment:
  LINA_JAVA_HOME       the JDK to use (else JAVA_HOME if it is 25 or newer,
                       else one found in the usual places)
  CARGO_BUILD_JOBS     parallel jobs of the cargo build (default 4)";

pub fn java(args: impl Iterator<Item = String>) -> Result<()> {
    let mut mode = "test";
    let mut spring = true;
    let mut only = None;
    let mut offline = false;
    let mut nice = cfg!(unix);
    let mut extra = Vec::new();
    let mut args = args.peekable();
    if args.peek().map(String::as_str) == Some("native") {
        args.next();
        return crate::java_native::native(args);
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "build" | "test" | "verify" if extra.is_empty() => {
                mode = match arg.as_str() {
                    "build" => "build",
                    "verify" => "verify",
                    _ => "test",
                };
            }
            "--no-spring" => spring = false,
            "--only" => {
                only = Some(args.next().context("--only needs an artifact id")?);
            }
            "--offline" => offline = true,
            "--no-nice" => nice = false,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--" => extra.extend(args.by_ref()),
            other => bail!("unknown argument `{other}`\n\n{USAGE}"),
        }
    }

    let jdk = find_jdk()?;
    eprintln!("xtask> JDK {} at {}", jdk.major, jdk.home.display());
    let mut maven = vec![
        "-B".to_owned(),
        "-T".to_owned(),
        "1".to_owned(),
        "-f".to_owned(),
        "bindings/pom.xml".to_owned(),
        "install".to_owned(),
    ];
    if mode == "build" {
        maven.push("-DskipTests".to_owned());
    }
    if !spring {
        maven.push("-Dlina.spring.skip".to_owned());
    }
    if let Some(artifact) = &only {
        // `-pl` takes `:artifactId` or a directory.
        let selector = if artifact.contains(':') || artifact.contains('/') {
            artifact.clone()
        } else {
            format!(":{artifact}")
        };
        maven.extend(["-pl".to_owned(), selector, "-am".to_owned()]);
    }
    if offline {
        maven.push("-o".to_owned());
    }
    maven.extend(extra);

    run_maven(&jdk, &maven, nice)?;
    if mode == "verify" {
        verify_jars(&jdk)?;
    }
    Ok(())
}

pub(crate) struct Jdk {
    pub(crate) home: PathBuf,
    pub(crate) major: u32,
}

/// The JDK to build with: `LINA_JAVA_HOME`, else `JAVA_HOME` when it is new
/// enough, else the newest one found in the usual install locations.
pub(crate) fn find_jdk() -> Result<Jdk> {
    if let Some(home) = env::var_os("LINA_JAVA_HOME") {
        let home = PathBuf::from(home);
        let major = jdk_major(&home)
            .with_context(|| format!("LINA_JAVA_HOME={} is not a JDK", home.display()))?;
        if major < MIN_JDK {
            bail!(
                "LINA_JAVA_HOME={} is JDK {major}; the bindings need {MIN_JDK} or newer",
                home.display()
            );
        }
        return Ok(Jdk { home, major });
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = env::var_os("JAVA_HOME") {
        candidates.push(PathBuf::from(home));
    }
    if cfg!(target_os = "macos")
        && let Ok(output) = Command::new("/usr/libexec/java_home")
            .args(["-v", &format!("{MIN_JDK}+")])
            .output()
        && output.status.success()
    {
        let home = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !home.is_empty() {
            candidates.push(PathBuf::from(home));
        }
    }
    for parent in [
        "/opt/homebrew/opt",
        "/usr/local/opt",
        "/usr/lib/jvm",
        "/Library/Java/JavaVirtualMachines",
    ] {
        let Ok(entries) = std::fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.contains("jdk") || name.contains("java")) {
                continue;
            }
            for home in [
                path.join("libexec/openjdk.jdk/Contents/Home"),
                path.join("Contents/Home"),
                path.clone(),
            ] {
                candidates.push(home);
            }
        }
    }
    candidates
        .into_iter()
        .filter_map(find_jdk_at)
        .max_by_key(|jdk| jdk.major)
        .with_context(|| {
            format!("no JDK {MIN_JDK} or newer found; install one or set LINA_JAVA_HOME")
        })
}

pub(crate) fn find_jdk_at(home: PathBuf) -> Option<Jdk> {
    let major = jdk_major(&home)?;
    (major >= MIN_JDK).then_some(Jdk { home, major })
}

/// The major version of the JDK at `home`, from its `release` file.
fn jdk_major(home: &Path) -> Option<u32> {
    if !home.join("bin").join(exe("javac")).is_file() {
        return None;
    }
    let release = std::fs::read_to_string(home.join("release")).ok()?;
    let version = release.lines().find_map(|line| {
        line.strip_prefix("JAVA_VERSION=")
            .map(|value| value.trim_matches('"').to_owned())
    })?;
    parse_major(&version)
}

/// `26.0.1` → 26, `1.8.0_402` → 8.
fn parse_major(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

pub(crate) fn exe(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

pub(crate) fn run_maven(jdk: &Jdk, args: &[String], nice: bool) -> Result<()> {
    let bin = jdk.home.join("bin");
    let mut path = OsString::from(bin.as_os_str());
    if let Some(rest) = env::var_os("PATH") {
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(rest);
    }
    let maven = if cfg!(windows) { "mvn.cmd" } else { "mvn" };
    let mut command = if nice {
        let mut command = Command::new("nice");
        command.args(["-n", "15", maven]);
        command
    } else {
        Command::new(maven)
    };
    command
        .args(args)
        .current_dir(repo_root())
        .env("JAVA_HOME", &jdk.home)
        .env("PATH", path);
    if bin.join("native-image").is_file() || bin.join("native-image.cmd").is_file() {
        command.env("GRAALVM_HOME", &jdk.home);
    }
    if env::var_os("CARGO_BUILD_JOBS").is_none() {
        command.env("CARGO_BUILD_JOBS", "4");
    }
    eprintln!("xtask> {maven} {}", args.join(" "));
    let status = command
        .status()
        .with_context(|| format!("failed to start `{maven}`; is Maven 3.9 installed?"))?;
    if !status.success() {
        bail!("the Maven build failed with {status}");
    }
    Ok(())
}

/// Checks that the built jars carry what they promise: the native library
/// of this platform in `lina-java` and the compiled WebAssembly module in
/// `lina-java-wasm`.
fn verify_jars(jdk: &Jdk) -> Result<()> {
    let bindings = repo_root().join("bindings");
    let version = bindings_version(&bindings.join("pom.xml"))?;
    let checks = [
        (
            bindings.join(format!("java/target/lina-java-{version}.jar")),
            "de/ralsr/lina/native/",
        ),
        (
            bindings.join(format!("java-wasm/target/lina-java-wasm-{version}.jar")),
            // Chicory compiles the module to bytecode at build time.
            "de/ralsr/lina/wasm/internal/LinaCapiModule",
        ),
    ];
    let jar_tool = jdk.home.join("bin").join(exe("jar"));
    for (jar, needle) in checks {
        if !jar.is_file() {
            bail!("{} was not built", jar.display());
        }
        let output = Command::new(&jar_tool)
            .arg("tf")
            .arg(&jar)
            .output()
            .with_context(|| format!("failed to run {}", jar_tool.display()))?;
        let listing = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() || !listing.lines().any(|name| name.contains(needle)) {
            bail!("{} has no entry containing `{needle}`", jar.display());
        }
        eprintln!("xtask> {} holds {needle}", jar.display());
    }
    Ok(())
}

/// The `<version>` of the parent POM.
pub(crate) fn bindings_version(pom: &Path) -> Result<String> {
    let text =
        std::fs::read_to_string(pom).with_context(|| format!("cannot read {}", pom.display()))?;
    crate::maven::own_version(&text).context("the bindings POM has no <version>")
}

#[cfg(test)]
mod tests {
    use super::parse_major;

    #[test]
    fn reads_major_versions() {
        assert_eq!(parse_major("26.0.1"), Some(26));
        assert_eq!(parse_major("25"), Some(25));
        assert_eq!(parse_major("1.8.0_402"), Some(8));
        assert_eq!(parse_major("21.0.2+13"), Some(21));
        assert_eq!(parse_major("x"), None);
    }
}
