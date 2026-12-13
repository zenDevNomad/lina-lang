//! `xtask java native`: builds GraalVM native images that use the JVM
//! bindings and runs them, on this machine and without a container.
//!
//! - `ffm`: `bindings/native-check` (a small `lina-java` program) as a
//!   plain native image on the FFM backend; the image must embed this
//!   platform's `liblina_capi`.
//! - `wasm`: the same program on the Chicory backend, built with
//!   `-Dlina.backend=wasm`; the image must leave the native library out.
//! - `quarkus`: `quarkus-lina`'s integration tests with `-Dnative`.
//! - `camel-quarkus`: `camel-quarkus-lina`'s integration tests with
//!   `-Dnative` (build-time compilation, `vars`, `attributes`, `error`).
//!
//! Every `native-image` run is niced and limited to 4 threads and an 8 GiB
//! heap. It prints the build time and the image size of each check.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use anyhow::{Context, Result, bail};

use crate::java::{Jdk, exe, find_jdk_at, run_maven};
use crate::{repo_root, target_dir};

const USAGE: &str = "\
usage: cargo run -p xtask -- java native [CHECK...] [options]

checks (default: all four)
  ffm             a plain native image of bindings/native-check on the FFM backend
  wasm            the same on the Chicory WebAssembly backend (-Dlina.backend=wasm)
  quarkus         quarkus-lina's integration tests in native mode
  camel-quarkus   camel-quarkus-lina's integration tests in native mode

options:
  --no-build      use the bindings already installed in ~/.m2 and built in
                  bindings/*/target instead of building them first
  --offline       pass -o to Maven
  --threads N     native-image parallelism (default 4)

environment:
  GRAALVM_HOME    the GraalVM 25+ to use (else LINA_JAVA_HOME or JAVA_HOME
                  when it has native-image, else ~/.local/graalvm/*)";

/// The heap of every `native-image` run.
const NATIVE_IMAGE_XMX: &str = "8g";

struct Outcome {
    check: &'static str,
    seconds: f64,
    image: PathBuf,
}

pub fn native(args: impl Iterator<Item = String>) -> Result<()> {
    let mut checks: Vec<&'static str> = Vec::new();
    let mut build = true;
    let mut offline = false;
    let mut threads = 4u32;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "ffm" => checks.push("ffm"),
            "wasm" => checks.push("wasm"),
            "quarkus" => checks.push("quarkus"),
            "camel-quarkus" => checks.push("camel-quarkus"),
            "--no-build" => build = false,
            "--offline" => offline = true,
            "--threads" => {
                threads = args
                    .next()
                    .context("--threads needs a number")?
                    .parse()
                    .context("--threads needs a number")?;
                if threads == 0 {
                    bail!("--threads must be positive");
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => bail!("unknown argument `{other}`\n\n{USAGE}"),
        }
    }
    if checks.is_empty() {
        checks = vec!["ffm", "wasm", "quarkus", "camel-quarkus"];
    }

    let graal = find_graalvm()?;
    eprintln!(
        "xtask> GraalVM (JDK {}) at {}",
        graal.major,
        graal.home.display()
    );
    let root = repo_root();
    let version = crate::java::bindings_version(&root.join("bindings/pom.xml"))?;
    let mut maven_flags = vec!["-B".to_owned()];
    if offline {
        maven_flags.push("-o".to_owned());
    }
    if build {
        let mut install = maven_flags.clone();
        install.extend(
            [
                "-T",
                "1",
                "-f",
                "bindings/pom.xml",
                "install",
                "-DskipTests",
            ]
            .map(str::to_owned),
        );
        install.push("-Dlina.spring.skip".to_owned());
        run_maven(&graal, &install, cfg!(unix))?;
    }

    let work = target_dir().join("native-check");
    let mut outcomes = Vec::new();
    for check in checks {
        let outcome = match check {
            "ffm" | "wasm" => plain(&graal, &work, &version, check, threads, &maven_flags)?,
            _ => quarkus(&graal, check, threads, &maven_flags, &version)?,
        };
        outcomes.push(outcome);
    }

    eprintln!("xtask> native images:");
    for outcome in &outcomes {
        let size = fs::metadata(&outcome.image)
            .map(|meta| meta.len() as f64 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        eprintln!(
            "xtask>   {:<14} built in {:>5.0} s, {:>5.1} MiB  {}",
            outcome.check,
            outcome.seconds,
            size,
            outcome.image.display()
        );
    }
    Ok(())
}

/// A plain `native-image` build of `bindings/native-check` on one backend,
/// then a run of the image.
fn plain(
    graal: &Jdk,
    work: &Path,
    version: &str,
    backend: &'static str,
    threads: u32,
    maven_flags: &[String],
) -> Result<Outcome> {
    let root = repo_root();
    let bindings = root.join("bindings");
    let lina_java = bindings.join(format!("java/target/lina-java-{version}.jar"));
    if !lina_java.is_file() {
        bail!(
            "{} was not built; run without --no-build",
            lina_java.display()
        );
    }
    let classes = work.join("classes");
    let _ = fs::remove_dir_all(&classes);
    fs::create_dir_all(&classes)?;
    let source = bindings.join("native-check/src/de/ralsr/lina/check/NativeCheck.java");
    let mut javac = Command::new(graal.home.join("bin").join(exe("javac")));
    javac
        .args(["--release", "25", "-d"])
        .arg(&classes)
        .arg("-cp")
        .arg(&lina_java)
        .arg(&source);
    run(javac, "javac")?;

    let separator = if cfg!(windows) { ";" } else { ":" };
    let mut classpath = vec![classes.display().to_string()];
    if backend == "wasm" {
        let wasm = bindings.join(format!("java-wasm/target/lina-java-wasm-{version}.jar"));
        if !wasm.is_file() {
            bail!("{} was not built; run without --no-build", wasm.display());
        }
        classpath.push(wasm.display().to_string());
        // lina-java and Chicory, as Maven resolves them for lina-java-wasm.
        let list = work.join("wasm.classpath");
        let mut args = maven_flags.to_vec();
        args.extend([
            "-q".to_owned(),
            "-f".to_owned(),
            "bindings/java-wasm/pom.xml".to_owned(),
            "org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath".to_owned(),
            "-DincludeScope=runtime".to_owned(),
            format!("-Dmdep.outputFile={}", list.display()),
        ]);
        run_maven(graal, &args, cfg!(unix))?;
        let resolved = fs::read_to_string(&list)
            .with_context(|| format!("Maven wrote no {}", list.display()))?;
        classpath.extend(
            resolved
                .trim()
                .split(separator)
                .filter(|entry| !entry.is_empty())
                .map(str::to_owned),
        );
    } else {
        classpath.push(lina_java.display().to_string());
    }

    let out = work.join(backend);
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out)?;
    let image = out.join(exe("native-check"));
    let mut command = niced(graal.home.join("bin").join(native_image_exe()));
    command
        .arg(format!("-J-Xmx{NATIVE_IMAGE_XMX}"))
        .arg(format!("-J-XX:ActiveProcessorCount={threads}"))
        .arg(format!("--parallelism={threads}"))
        // Lists the resources in the image (embedded-resources.json).
        .arg("-H:+UnlockExperimentalVMOptions")
        .arg("-H:+GenerateEmbeddedResourcesFile")
        .arg("-cp")
        .arg(classpath.join(separator))
        .arg("-o")
        .arg(&image);
    if backend == "wasm" {
        command.arg("-Dlina.backend=wasm");
    }
    command.arg("de.ralsr.lina.check.NativeCheck");
    let started = Instant::now();
    run(command, "native-image")?;
    let seconds = started.elapsed().as_secs_f64();

    let resources = fs::read_to_string(out.join("embedded-resources.json"))
        .context("native-image wrote no embedded-resources.json")?;
    let has_library = resources.contains("de/ralsr/lina/native/");
    match (backend, has_library) {
        ("ffm", false) => bail!("the FFM image does not embed liblina_capi"),
        ("wasm", true) => bail!("the WebAssembly image embeds liblina_capi"),
        _ => eprintln!(
            "xtask> {backend}: the image {} the native library",
            if has_library { "embeds" } else { "leaves out" }
        ),
    }

    let output = Command::new(&image)
        .arg(backend)
        .output()
        .with_context(|| format!("failed to run {}", image.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    eprint!("{stdout}{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success()
        || !stdout
            .lines()
            .any(|line| line.starts_with("native-check:") && line.ends_with(backend))
    {
        bail!("{} failed with {}", image.display(), output.status);
    }
    Ok(Outcome {
        check: backend,
        seconds,
        image,
    })
}

/// `mvn verify -Dnative` of a Quarkus extension's integration tests, which
/// builds the native image and runs the `@QuarkusIntegrationTest`s on it.
fn quarkus(
    graal: &Jdk,
    check: &'static str,
    threads: u32,
    maven_flags: &[String],
    version: &str,
) -> Result<Outcome> {
    let (module, artifact) = match check {
        "quarkus" => (
            "bindings/quarkus-lina/integration-tests",
            "quarkus-lina-integration-tests",
        ),
        _ => (
            "bindings/camel-quarkus-lina/integration-tests",
            "camel-quarkus-lina-integration-tests",
        ),
    };
    let mut args = maven_flags.to_vec();
    args.extend([
        "-f".to_owned(),
        format!("{module}/pom.xml"),
        "clean".to_owned(),
        "verify".to_owned(),
        "-Dnative".to_owned(),
        format!("-Dquarkus.native.native-image-xmx={NATIVE_IMAGE_XMX}"),
        format!(
            "-Dquarkus.native.additional-build-args=--parallelism={threads},-J-XX:ActiveProcessorCount={threads}"
        ),
    ]);
    let started = Instant::now();
    run_maven(graal, &args, cfg!(unix))?;
    let seconds = started.elapsed().as_secs_f64();
    let image = repo_root()
        .join(module)
        .join("target")
        .join(exe(&format!("{artifact}-{version}-runner")));
    if !image.is_file() {
        bail!("{} was not built", image.display());
    }
    Ok(Outcome {
        check,
        seconds,
        image,
    })
}

/// The GraalVM to build with: `GRAALVM_HOME`, else `LINA_JAVA_HOME` or
/// `JAVA_HOME` when it has `native-image`, else one under
/// `~/.local/graalvm`.
fn find_graalvm() -> Result<Jdk> {
    let mut candidates: Vec<PathBuf> = ["GRAALVM_HOME", "LINA_JAVA_HOME", "JAVA_HOME"]
        .iter()
        .filter_map(|name| env::var_os(name).map(PathBuf::from))
        .collect();
    if let Some(home) = env::var_os("HOME") {
        let local = PathBuf::from(home).join(".local/graalvm");
        if let Ok(entries) = fs::read_dir(&local) {
            let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            dirs.sort();
            for dir in dirs.into_iter().rev() {
                candidates.push(dir.join("Contents/Home"));
                candidates.push(dir);
            }
        }
    }
    candidates
        .into_iter()
        .filter(|home| home.join("bin").join(native_image_exe()).is_file())
        .find_map(find_jdk_at)
        .context("no GraalVM 25 or newer with native-image found; set GRAALVM_HOME")
}

fn native_image_exe() -> &'static str {
    if cfg!(windows) {
        "native-image.cmd"
    } else {
        "native-image"
    }
}

/// `program` at a low priority where `nice` exists.
fn niced(program: PathBuf) -> Command {
    if cfg!(unix) {
        let mut command = Command::new("nice");
        command.args(["-n", "15"]).arg(program);
        command
    } else {
        Command::new(program)
    }
}

fn run(mut command: Command, what: &str) -> Result<()> {
    let status = command
        .current_dir(repo_root())
        .status()
        .with_context(|| format!("failed to start {what}"))?;
    if !status.success() {
        bail!("{what} failed with {status}");
    }
    Ok(())
}
