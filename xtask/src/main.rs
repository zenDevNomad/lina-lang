mod concurrency;
mod corpus;
mod cross;
mod dist;
mod error_codes;
#[path = "../../crates/lina-formats/tests/support/inputs.rs"]
mod format_inputs;
mod grammar_parity;
mod hosts;
mod java;
mod java_native;
mod lsp_parity;
mod maven;
mod memcheck;
mod oracles;
mod perf;
mod playground;
mod soak;
mod spec_claims;
mod stdlib_docs;
mod suites;
mod vscode;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, bail};

// The global allocator is `lina::CountingAllocator`, which `lina-capi`
// installs: `xtask soak` reads the live heap from it.

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("test") => run(repo_root(), "cargo", &["test", "--workspace", "-q"]),
        Some("conformance") => run(
            repo_root(),
            "cargo",
            &["run", "-q", "-p", "lina-cli", "--", "test"],
        ),
        Some("tree-sitter-generate") => {
            let tree_sitter_dir = tree_sitter_dir();
            run(&tree_sitter_dir, "npm", &["install"])?;
            run(&tree_sitter_dir, "npm", &["run", "generate"])
        }
        Some("tree-sitter-test") => {
            let tree_sitter_dir = tree_sitter_dir();
            run(&tree_sitter_dir, "npm", &["install"])?;
            run(&tree_sitter_dir, "npm", &["run", "generate"])?;
            run(&tree_sitter_dir, "npm", &["test"])?;
            grammar_parity::grammar_parity(std::iter::empty())
        }
        Some("fuzz-check") => run_all_fuzz_targets("check", None),
        Some("fuzz-seed") => seed_fuzz_corpora(),
        Some("fuzz-smoke") => {
            let seconds = args.next().unwrap_or_else(|| "5".to_owned());
            run_all_fuzz_targets("run", Some(&seconds))
        }
        Some("perf-check") => perf::perf_check(),
        Some("perf-baseline") => perf::perf_baseline(),
        Some("corpus") => corpus::corpus(args),
        Some("concurrency") => concurrency::concurrency(args),
        Some("soak") => soak::soak(args),
        Some("memcheck") => memcheck::memcheck(args),
        Some("hosts") => hosts::hosts(args),
        Some("suites") => suites::suites(args),
        Some("oracles") => oracles::oracles(args),
        Some("grammar-parity") => grammar_parity::grammar_parity(args),
        Some("lsp-parity") => lsp_parity::lsp_parity(args),
        Some("spec-claims") => spec_claims::spec_claims(repo_root(), args),
        Some("website") => website(),
        Some("playground") => playground::playground(args),
        Some("dist-prep") => dist::dist_prep(args),
        Some("homebrew-formula") => dist::homebrew_formula(args),
        Some("java") => java::java(args),
        Some("cross-check") => cross::cross_check(args),
        Some("maven-set-version") => maven::set_version(args),
        Some("maven-bundle") => maven::bundle(args),
        Some("error-codes") => error_codes::error_codes(repo_root()),
        Some("terms") => check_terms(),
        Some("npm-audit") => audit_npm(),
        Some("bindings") => check_bindings(),
        Some("vscode") => vscode::check(),
        Some("stdlib-docs") => {
            stdlib_docs::stdlib_docs(repo_root(), args.next().as_deref() == Some("--check"))
        }
        // Mirrors .github/workflows/ci.yml for local runs.
        Some("ci") => {
            GATE.store(true, Ordering::Relaxed);
            check_terms()?;
            audit_npm()?;
            run(repo_root(), "cargo", &["fmt", "--all", "--check"])?;
            run(
                repo_root(),
                "cargo",
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--",
                    "-D",
                    "warnings",
                ],
            )?;
            check_dependencies("Cargo.toml")?;
            check_dependencies("fuzz/Cargo.toml")?;
            check_msrv()?;
            check_wasi_cli()?;
            check_bindings()?;
            run(
                repo_root(),
                "cargo",
                &["test", "--workspace", "--locked", "-q"],
            )?;
            run(
                repo_root(),
                "cargo",
                &["run", "--locked", "-q", "-p", "lina-cli", "--", "test"],
            )?;
            corpus::corpus(std::iter::empty())?;
            concurrency::concurrency(std::iter::empty())?;
            soak::soak(std::iter::empty())?;
            lsp_parity::lsp_parity(std::iter::empty())?;
            suites::suites(std::iter::empty())?;
            oracles::oracles(std::iter::empty())?;
            hosts::hosts(std::iter::empty())?;
            playground::playground(std::iter::once("--smoke".to_owned()))?;
            website()?;
            error_codes::error_codes(repo_root())?;
            spec_claims::spec_claims(repo_root(), std::iter::empty())?;
            {
                let tree_sitter_dir = tree_sitter_dir();
                run(&tree_sitter_dir, "npm", &["ci"])?;
                check_generated_grammar(&tree_sitter_dir)?;
                run(&tree_sitter_dir, "npm", &["test"])?;
                run(&tree_sitter_dir, "npm", &["run", "test:node"])?;
                grammar_parity::grammar_parity(std::iter::empty())?;
                run(&tree_sitter_dir, "cargo", &["test", "-q"])?;
            }
            run(
                repo_root(),
                "node",
                &["editors/tree-sitter/sync-queries.mjs", "--check"],
            )?;
            vscode::check()?;
            if tool_available("mvn", "-v") {
                java::java(["test".to_owned()].into_iter())?;
            } else {
                skip_check("the JVM bindings", "`mvn` is not installed")?;
            }
            seed_fuzz_corpora()?;
            run_all_fuzz_targets("check", None)?;
            run_all_fuzz_targets("run", Some("10"))?;
            // In a fresh process: on Linux a child's peak RSS from `wait4`
            // includes its parent's, and this one has run the corpus. Through
            // cargo rather than `current_exe()`, which on some filesystems
            // names a replaced copy of the binary.
            run(
                repo_root(),
                "cargo",
                &["run", "--locked", "-q", "-p", "xtask", "--", "perf-check"],
            )
        }
        Some("help") | None => {
            print_help();
            Ok(())
        }
        Some(other) => bail!("unknown xtask command `{other}`"),
    }
}

/// Read a field such as `workspace.package.version` from a project manifest.
fn toml_field<T: serde::de::DeserializeOwned>(text: &str, path: &str) -> Result<T> {
    let mut value: toml::Value = toml::from_str(text)?;
    for key in path.split('.') {
        value = value
            .as_table_mut()
            .and_then(|table| table.remove(key))
            .with_context(|| format!("missing TOML field `{path}`"))?;
    }
    value
        .try_into()
        .with_context(|| format!("invalid TOML field `{path}`"))
}

/// `cargo check` of the workspace with the minimum supported Rust version,
/// `rust-version` in Cargo.toml, as CI's `msrv` job does.
fn check_msrv() -> Result<()> {
    let manifest = fs::read_to_string(repo_root().join("Cargo.toml"))?;
    let msrv: String = toml_field(&manifest, "workspace.package.rust-version")?;
    // `1.95` means 1.95.0, the release the MSRV promises.
    let toolchain = if msrv.matches('.').count() == 1 {
        format!("{msrv}.0")
    } else {
        msrv
    };
    let plus = format!("+{toolchain}");
    let installed = Command::new("cargo")
        .args([plus.as_str(), "--version"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !installed {
        return skip_check(
            "the MSRV check",
            &format!(
                "Rust {toolchain} is not installed (rustup toolchain install {toolchain} --profile minimal)"
            ),
        );
    }
    run(
        repo_root(),
        "cargo",
        &[plus.as_str(), "check", "--workspace", "--locked"],
    )
}

/// Builds `lina` and `lina-capi` for wasm32-wasip1 and runs a script with
/// that `lina` under wasmtime, as CI's `wasm` job does.
fn check_wasi_cli() -> Result<()> {
    for package in ["lina-cli", "lina-capi"] {
        run(
            repo_root(),
            "cargo",
            &[
                "build",
                "--locked",
                "--release",
                "--target",
                "wasm32-wasip1",
                "-p",
                package,
            ],
        )?;
    }
    if !tool_available("wasmtime", "--version") {
        return skip_check("the WASI run of lina", "`wasmtime` is not installed");
    }
    let wasm = target_dir().join("wasm32-wasip1/release/lina.wasm");
    let scratch = env::temp_dir().join(format!("lina-wasi-{}", std::process::id()));
    fs::create_dir_all(&scratch)?;
    let result = (|| {
        fs::write(
            scratch.join("payload.json"),
            r#"{"items":[{"id":1},{"id":2}]}"#,
        )?;
        let script = "output application/json indent=false --- payload.items.id";
        eprintln!("xtask> wasmtime run --dir=. lina.wasm run -i payload=payload.json '{script}'");
        let output = Command::new("wasmtime")
            .arg("run")
            .arg("--dir=.")
            .arg(&wasm)
            .args(["run", "-i", "payload=payload.json", script])
            .current_dir(&scratch)
            .stderr(std::process::Stdio::inherit())
            .output()
            .context("failed to spawn `wasmtime`")?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() || stdout.trim_end() != "[1,2]" {
            bail!(
                "lina.wasm under wasmtime gave `{}` ({}), not `[1,2]`",
                stdout.trim_end(),
                output.status
            );
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&scratch);
    result
}

fn check_dependencies(manifest: &str) -> Result<()> {
    run(
        repo_root(),
        "cargo",
        &[
            "deny",
            "--manifest-path",
            manifest,
            "--config",
            "deny.toml",
            "--locked",
            "check",
        ],
    )
}

fn audit_npm() -> Result<()> {
    for dir in [
        "website",
        "playground",
        "bindings/n8n",
        "editors/vscode",
        "tree-sitter-lina",
    ] {
        run(
            &repo_root().join(dir),
            "npm",
            &["audit", "--package-lock-only", "--audit-level=moderate"],
        )?;
    }
    Ok(())
}

/// Build the same site that Pages publishes. The build validates the
/// links. Check the generated pages, CLI examples, types and Chrome tests.
fn website() -> Result<()> {
    stdlib_docs::stdlib_docs(repo_root(), true)?;
    if !tool_available("npm", "--version") {
        bail!("`npm` is not installed; the website needs Node.js 22.23.4 or newer");
    }
    let lina = build_release_cli()?;
    let site = repo_root().join("website");
    run(&site, "npm", &["ci"])?;
    run(&site, "npm", &["run", "build"])?;
    for script in ["check", "test:examples", "typecheck", "test:browser"] {
        eprintln!(
            "xtask> (cd website && LINA_BIN={} npm run {script})",
            lina.display()
        );
        let status = Command::new("npm")
            .args(["run", script])
            .env("LINA_BIN", &lina)
            .current_dir(&site)
            .status()
            .context("failed to spawn `npm`")?;
        if !status.success() {
            bail!("`npm run {script}` failed in website/");
        }
    }
    eprintln!("xtask> the site is in website/dist");
    Ok(())
}

/// Fails when a file of the repository names a term the project must not
/// mention (website/scripts/terms.mjs holds them as hashes), after testing
/// the guard itself.
fn check_terms() -> Result<()> {
    run(
        repo_root(),
        "node",
        &["--test", "website/scripts/terms.test.mjs"],
    )?;
    run(
        repo_root(),
        "node",
        &["website/scripts/check-terms.mjs", "--repo"],
    )
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask should live under the repo root")
}

/// Generate into an empty directory so the check compares the parser
/// being tested with the grammar on disk, without changing either one.
fn check_generated_grammar(dir: &Path) -> Result<()> {
    let output = tempfile::tempdir()?;
    let out = output.path().to_str().context("non-UTF-8 temporary path")?;
    run(dir, "npm", &["run", "generate", "--", "--output", out])?;
    for file in [
        "grammar.json",
        "node-types.json",
        "parser.c",
        "tree_sitter/alloc.h",
        "tree_sitter/array.h",
        "tree_sitter/parser.h",
    ] {
        let checked_in = dir.join("src").join(file);
        if fs::read(&checked_in)? != fs::read(output.path().join(file))? {
            bail!(
                "{} is stale; run `npm run generate` in tree-sitter-lina",
                checked_in.display()
            );
        }
    }
    Ok(())
}

fn tree_sitter_dir() -> PathBuf {
    repo_root().join("tree-sitter-lina")
}

fn fuzz_targets() -> [&'static str; 9] {
    [
        "parser",
        "formatter",
        "check",
        "runtime",
        "formats",
        "roundtrip",
        "streaming",
        "flatfile",
        "binary_formats",
    ]
}

/// Targets whose inputs are Lina scripts, seeded with `.lina` files.
const LINA_FUZZ_TARGETS: [&str; 4] = ["parser", "formatter", "check", "runtime"];

fn perf_dir() -> PathBuf {
    repo_root().join("tests").join("perf")
}

/// Cargo's target directory, honouring `CARGO_TARGET_DIR`.
fn target_dir() -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => repo_root().join(dir),
        None => repo_root().join("target"),
    }
}

/// Builds the release CLI and returns the path of the `lina` binary.
fn build_release_cli() -> Result<PathBuf> {
    run(
        repo_root(),
        "cargo",
        &["build", "-q", "--locked", "--release", "-p", "lina-cli"],
    )?;
    Ok(target_dir()
        .join("release")
        .join(format!("lina{}", env::consts::EXE_SUFFIX)))
}

fn fuzz_dir() -> PathBuf {
    repo_root().join("fuzz")
}

fn fuzz_corpus_dir() -> PathBuf {
    fuzz_dir().join("corpus")
}

fn run(workdir: &Path, program: &str, args: &[&str]) -> Result<()> {
    eprintln!(
        "xtask> (cd {} && {} {})",
        display_path(workdir),
        program,
        args.join(" ")
    );
    let status = Command::new(program)
        .args(args)
        .current_dir(workdir)
        .status()
        .with_context(|| format!("failed to spawn `{program}`"))?;
    if !status.success() {
        bail!(
            "command `{program} {}` failed with {status}",
            args.join(" ")
        );
    }
    Ok(())
}

/// Set by `xtask ci`, the release gate, which must run every check.
static GATE: AtomicBool = AtomicBool::new(false);

/// Skips `check`, which cannot run for `reason` (a missing tool), with a
/// note; fails instead in `xtask ci` and on a CI runner (`CI` is set), where
/// a skipped check would pass the gate unchecked.
pub(crate) fn skip_check(check: &str, reason: &str) -> Result<()> {
    if GATE.load(Ordering::Relaxed) || env::var_os("CI").is_some() {
        bail!("{check} cannot run: {reason}; `xtask ci` and CI run every check");
    }
    eprintln!("xtask> skipping {check}: {reason}");
    Ok(())
}

/// Whether `program` can be started (it is on the `PATH`).
fn tool_available(program: &str, version_flag: &str) -> bool {
    Command::new(program)
        .arg(version_flag)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The bindings outside the workspace: the WebAssembly build of the C ABI
/// (the Chicory backend of lina-java) and the Python and Node bindings,
/// which are their own Cargo workspaces. Each is checked with rustfmt,
/// clippy and cargo-deny, and its own test suite runs: `node --test` and
/// pytest. A binding whose toolchain is missing is skipped with a note,
/// except in `xtask ci` and on CI (see [`skip_check`]).
fn check_bindings() -> Result<()> {
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).contains("wasm32-wasip1"))
        .unwrap_or(false);
    if installed {
        run(
            repo_root(),
            "cargo",
            &[
                "clippy",
                "--locked",
                "-p",
                "lina-capi",
                "--target",
                "wasm32-wasip1",
                "--profile",
                "wasm",
                "--",
                "-D",
                "warnings",
            ],
        )?;
    } else {
        skip_check(
            "the wasm32-wasip1 build of lina-capi",
            "the target is not installed (rustup target add wasm32-wasip1)",
        )?;
    }
    for (binding, tool) in [("bindings/python", "python3"), ("bindings/node", "node")] {
        if !tool_available(tool, "--version") {
            skip_check(binding, &format!("`{tool}` is not installed"))?;
            continue;
        }
        let manifest = format!("{binding}/Cargo.toml");
        run(
            repo_root(),
            "cargo",
            &["fmt", "--manifest-path", &manifest, "--check"],
        )?;
        run(
            repo_root(),
            "cargo",
            &[
                "clippy",
                "--manifest-path",
                &manifest,
                "--locked",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        )?;
        check_dependencies(&manifest)?;
    }
    if tool_available("node", "--version") {
        let node = repo_root().join("bindings/node");
        run(&node, "node", &["scripts/build.js"])?;
        run(&node, "node", &["--test"])?;
    }
    if !tool_available("python3", "--version") {
        skip_check("the Python tests", "`python3` is not installed")?;
    } else if !Command::new("python3")
        .args(["-m", "pytest", "--version"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
    {
        skip_check(
            "the Python tests",
            "pytest is not installed (pip install pytest)",
        )?;
    } else {
        test_python()?;
    }
    Ok(())
}

/// Runs the Python binding's pytest suite against an extension built with
/// cargo, as `xtask hosts` builds it.
fn test_python() -> Result<()> {
    let scratch = env::temp_dir().join(format!("lina-python-{}", std::process::id()));
    let result = (|| {
        let package = hosts::build_python(&scratch)?;
        let args = [
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:cacheprovider",
            "bindings/python/tests",
        ];
        eprintln!(
            "xtask> PYTHONPATH={} python3 {}",
            package.display(),
            args.join(" ")
        );
        let status = Command::new("python3")
            .args(args)
            .env("PYTHONPATH", &package)
            .current_dir(repo_root())
            .status()
            .context("failed to spawn `python3`")?;
        if !status.success() {
            bail!("the Python binding's tests failed with {status}");
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn run_all_fuzz_targets(mode: &str, smoke_seconds: Option<&str>) -> Result<()> {
    // `cargo fuzz` has no `--locked`; this fails when fuzz/Cargo.lock would
    // have to change, as `--locked` does for the other workspaces.
    let status = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
            "fuzz/Cargo.toml",
        ])
        .current_dir(repo_root())
        .stdout(std::process::Stdio::null())
        .status()
        .context("failed to spawn `cargo metadata`")?;
    if !status.success() {
        bail!(
            "fuzz/Cargo.lock is out of date; run `cargo update --manifest-path fuzz/Cargo.toml -w`"
        );
    }
    // cargo run sets RUSTUP_TOOLCHAIN for xtask, so name the fuzz
    // workspace's toolchain explicitly when invoking cargo from the root.
    let channel: String = toml_field(
        include_str!("../../fuzz/rust-toolchain.toml"),
        "toolchain.channel",
    )?;
    let toolchain = format!("+{channel}");
    for target in fuzz_targets() {
        match (mode, smoke_seconds) {
            ("check", None) => run(repo_root(), "cargo", &[&toolchain, "fuzz", "check", target])?,
            ("run", Some(seconds)) => {
                let max_total_time = format!("-max_total_time={seconds}");
                run(
                    repo_root(),
                    "cargo",
                    &[&toolchain, "fuzz", "run", target, "--", &max_total_time],
                )?
            }
            _ => bail!("unsupported fuzz mode"),
        }
    }
    Ok(())
}

fn seed_fuzz_corpora() -> Result<()> {
    let tests_dir = repo_root().join("tests");
    let mut sources = Vec::new();
    collect_sources(&tests_dir, "lina", &mut sources)?;
    sources.sort();

    let corpus_root = fuzz_corpus_dir();
    seed_formats_corpus(&corpus_root.join("formats"), &FORMATS_EXTENSIONS, 1)?;
    seed_formats_corpus(&corpus_root.join("roundtrip"), &FORMATS_EXTENSIONS, 4)?;
    seed_formats_corpus(
        &corpus_root.join("streaming"),
        &["json", "ndjson", "csv", "xml"],
        1,
    )?;
    seed_binary_formats_corpus(&corpus_root.join("binary_formats"))?;
    seed_flatfile_corpus(&corpus_root.join("flatfile"))?;
    for target in LINA_FUZZ_TARGETS {
        let target_dir = corpus_root.join(target);
        fs::create_dir_all(&target_dir)?;
        for source in &sources {
            let relative = source.strip_prefix(repo_root()).unwrap_or(source);
            let seed_name = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "__");
            fs::write(target_dir.join(seed_name), fs::read(source)?)?;
        }
    }
    let seeds = copy_checked_in_seeds(&corpus_root)?;

    eprintln!(
        "xtask> seeded {} .lina files and {seeds} regression seeds into {} fuzz target corpora",
        sources.len(),
        fuzz_targets().len()
    );
    Ok(())
}

/// Copies `fuzz/seeds/<target>/*`, the minimized inputs of fixed crashes,
/// into the targets' corpora, so every run starts from them.
fn copy_checked_in_seeds(corpus_root: &Path) -> Result<usize> {
    let mut copied = 0;
    for target in fuzz_targets() {
        let seed_dir = fuzz_dir().join("seeds").join(target);
        let Ok(entries) = fs::read_dir(&seed_dir) else {
            continue;
        };
        let target_dir = corpus_root.join(target);
        fs::create_dir_all(&target_dir)?;
        for entry in entries {
            let path = entry?.path();
            if let Some(name) = path.file_name().filter(|_| path.is_file()) {
                fs::copy(&path, target_dir.join(name))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

/// The extensions of the `formats` and `roundtrip` targets' readers, in
/// the order of their MIME lists.
const FORMATS_EXTENSIONS: [&str; 8] = [
    "json",
    "xml",
    "csv",
    "yaml",
    "txt",
    "urlencoded",
    "properties",
    "ndjson",
];

/// Seeds a format target with the format fixtures' inputs. The first byte
/// selects the reader: the position of the fixture's extension in
/// `extensions`, the order of the target's MIME list, plus a multiple of
/// its length that picks one of `variants` sets of properties (`roundtrip`
/// has four).
fn seed_formats_corpus(target_dir: &Path, extensions: &[&str], variants: usize) -> Result<()> {
    fs::create_dir_all(target_dir)?;
    let fixtures = repo_root().join("crates/lina-formats/tests/fixtures");
    let mut seeded = 0;
    for name in format_inputs::cases(&fixtures)? {
        let (extension, bytes) = format_inputs::read(&fixtures, &name)?;
        let Some(selector) = extensions.iter().position(|known| *known == extension) else {
            continue;
        };
        for variant in 0..variants {
            let mut seed = vec![(selector + variant * extensions.len()) as u8];
            seed.extend_from_slice(&bytes);
            fs::write(target_dir.join(format!("fixture-{seeded}")), seed)?;
            seeded += 1;
        }
    }
    eprintln!(
        "xtask> seeded {seeded} format fixtures into {}",
        display_path(target_dir)
    );
    Ok(())
}

/// Seeds the `binary_formats` target with the Excel, Avro and Protobuf
/// fixtures, behind the selector byte of each reader (see the target).
fn seed_binary_formats_corpus(target_dir: &Path) -> Result<()> {
    fs::create_dir_all(target_dir)?;
    let data = repo_root().join("crates/lina-formats/tests/data");
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    for (selector, file) in [
        (0u8, "excel/people.xlsx"),
        (2, "avro/readings-null.avro"),
        (2, "avro/readings-deflate.avro"),
        (2, "avro/readings-snappy.avro"),
    ] {
        let bytes = fs::read(data.join(file))?;
        let body = if selector == 2 {
            bytes.get(4..).unwrap_or_default().to_vec()
        } else {
            bytes
        };
        let mut seed = vec![selector];
        seed.extend(body);
        seeds.push(seed);
    }
    let mut seed = vec![4u8, 0];
    seed.extend(fs::read(data.join("protobuf/order.bin"))?);
    seeds.push(seed);
    for (index, seed) in seeds.iter().enumerate() {
        fs::write(target_dir.join(format!("fixture-{index}")), seed)?;
    }
    eprintln!(
        "xtask> seeded {} fixtures into the binary_formats fuzz corpus",
        seeds.len()
    );
    Ok(())
}

/// Seeds the `flatfile` target with the inputs of `tests/formats/flatfile`,
/// read with the target's fixed schemas and as schema-and-data pairs.
fn seed_flatfile_corpus(target_dir: &Path) -> Result<()> {
    fs::create_dir_all(target_dir)?;
    let cases = repo_root().join("tests/formats/flatfile");
    let mut seeded = 0;
    let Ok(entries) = fs::read_dir(&cases) else {
        return Ok(());
    };
    for entry in entries {
        let case = entry?.path();
        for name in ["payload.txt", "payload.bin"] {
            let Ok(data) = fs::read(case.join(name)) else {
                continue;
            };
            for selector in 0u8..4 {
                let mut seed = vec![selector];
                seed.extend(&data);
                fs::write(target_dir.join(format!("fixture-{seeded}")), seed)?;
                seeded += 1;
            }
            let Ok(resources) = fs::read_dir(case.join("resources")) else {
                continue;
            };
            for resource in resources {
                let schema = fs::read(resource?.path())?;
                let mut seed = vec![if name.ends_with(".bin") { 5u8 } else { 4 }];
                seed.extend(&schema);
                seed.push(0);
                seed.extend(&data);
                fs::write(target_dir.join(format!("fixture-{seeded}")), seed)?;
                seeded += 1;
            }
        }
    }
    eprintln!("xtask> seeded {seeded} inputs into the flatfile fuzz corpus");
    Ok(())
}

fn collect_sources(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, extension, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some(extension) {
            out.push(path);
        }
    }
    Ok(())
}

fn display_path(path: &Path) -> String {
    path.strip_prefix(repo_root().parent().unwrap_or(repo_root()))
        .map(PathBuf::from)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

fn print_help() {
    println!(
        "\
Lina repo automation

Usage:
  cargo run -p xtask -- <command>

Commands:
  test           Run the workspace test suite
  conformance    Run the CLI conformance harness
  corpus [--area NAME] [--case TEXT] [--no-messages] [--record-messages] [--jobs N] [--lina PATH] [-v]
                 Run the Lina corpus (tests/corpus) with the release `lina` binary (at most 3 runs at a time, under
                 nice); every case must pass. Error cases compare the code and the first message line;
                 --no-messages compares the code alone, --record-messages rewrites the recorded message of
                 cases that differ only in it
  concurrency [--area NAME] [--case TEXT] [--runs N] [--threads N] [--seed N]
                 Run the corpus in this process through the `lina` facade from a pool of threads: each case
                 compiled once and run N times (at least and by default 8) at once, mixed with other cases
                 on every thread; every run must give its expected result. Runs in a release build
  memcheck [--miri] [--asan]
                 Run Miri (strict provenance, Stacked Borrows) over the C ABI's tests and the unit tests of
                 the crates with unsafe code, and AddressSanitizer with LeakSanitizer over the tests of the
                 C ABI, a C host, the lina crate and the Python binding (x86_64 Linux, clang, pytest); both
                 without a flag. Needs nightly with miri and rust-src
  soak [--rounds N] [--warmup N] [--threads N]
                 Compile and run the corpus round after round in this process, through the `lina` facade
                 and the C ABI, with failing, cancelled, timed-out and streamed runs mixed in; fails when
                 C handles stay live, or the live heap or resident set grows after the warm-up rounds
                 (default 10 rounds, 6 of warm-up, 4 threads). Runs in a release build
  hosts [--host NAME] [--area NAME] [--case TEXT] [--no-messages] [-v]
                 Run the corpus through each embedding host (node, python, wasm, java, java-wasm), one
                 long-lived runner per host (tests/hosts/runners), and judge every case as `corpus` does;
                 builds the bindings first. Cases a host cannot run by design are not applicable; every
                 other case must pass except those listed in tests/hosts/<host>.txt, and a listed case
                 that passes fails the run. Outside CI, hosts whose tools are missing are skipped unless named
  suites [--suite NAME] [--lina PATH] [-v]
                 Run the JSON, YAML, XML and CSV readers against public conformance suites
                 (JSONTestSuite, yaml-test-suite, the W3C XML Conformance Test Suite, csv-spectrum), pinned
                 and downloaded into target/suites; every case must pass except those listed in
                 tests/suites/<suite>.txt, and a listed case that passes fails the run
  oracles [--area NAME] [--seed N|random] [--count N] [--lina PATH] [-v]
                 Run the differential oracles in tests/oracles (Python 3 references such as decimal and
                 zoneinfo against Lina); every case must pass except those listed in each area's
                 known-failures.txt. Another seed than the default runs cases nobody has seen
  lsp-parity [--case TEXT] [-v]
                 Compile every corpus case as `lina check` does and analyze it as the language server
                 does; the server must report the CLI's compile error, with its code and start, and no
                 error where the CLI has none, except the mismatches in tests/lsp-parity/known-mismatches.txt
  spec-claims [--write]
                 Check the claims of docs/spec: every case in tests/corpus/spec quotes its section, the
                 equivalences in tests/spec/equivalences.txt lower to the same tree, and
                 tests/spec/coverage.md is up to date (--write rewrites it)
  tree-sitter-generate  Generate the parser artifacts of the tree-sitter grammar
  tree-sitter-test      Run the tree-sitter grammar's corpus tests and the grammar parity check
  grammar-parity [--seed N|random] [--cases N] [-v]
                 Parse every repository script, the corpus's matrix scripts, scripts generated from the
                 seed and the formatter's output with Lina's parser and the tree-sitter grammar; they must
                 agree on validity except the mismatches in tree-sitter-lina/test/expected-failures.txt
  fuzz-check     Build and check all fuzz targets
  fuzz-seed      Seed all fuzz corpora from checked-in .lina programs
  fuzz-smoke     Run all fuzz targets briefly (default: 5s each)
  perf-check     Run the release CLI perf gate: peak RSS limits and wall time against the baseline
  perf-baseline  Record this platform's wall-time baselines in tests/perf/baselines.json
  website        Check docs/reference/stdlib.md, build the release binary, then build the documentation site
                 (website/) and check its pages, examples, types and browser behaviour (requires Chrome)
  stdlib-docs [--check]  Write (or check) docs/reference/stdlib.md, which the website's stdlib pages are generated from
  playground [--engine-only] [--smoke]  Build the playground. --engine-only skips Monaco. --smoke runs the Node tests.
  dist-prep [--out DIR]  Check the release targets agree, then write THIRD-PARTY-LICENSES.html (cargo-about) and
                 the CycloneDX SBOMs lina-<version>.cdx.json and lina-lsp-<version>.cdx.json (cargo-cyclonedx) into DIR (default target/dist-prep)
  homebrew-formula --sums SHA256SUMS [--version V] [--out FILE]  Render packaging/homebrew/lina.rb.tmpl with the
                 release checksums (default output target/dist-prep/lina.rb)
  bindings       Check the Python and Node bindings (rustfmt, clippy, cargo-deny) and the wasm32-wasip1 build of
                 lina-capi, and run the Node and Python test suites (Python needs pytest); a missing tool skips
                 its check, except on CI (`CI` set)
  java native [CHECK...]   Build and run the FFM, WASM, Quarkus and Camel Quarkus GraalVM native images
  java [build|test|verify] [--no-spring] [--only ARTIFACT] [-- MAVEN ARGS]  Build the JVM bindings under bindings/ with a
                 JDK 25+ it finds (or LINA_JAVA_HOME) and run their tests; Maven runs with -B -T 1 under `nice`
  cross-check [TARGET...]  Build lina, lina-lsp and lina-capi for every release target with cargo-zigbuild (Windows
                 through its GNU ABI); TARGET filters by substring, such as `windows` or `aarch64`
  maven-set-version VERSION  Set the version of every POM under bindings/ (the release replaces -SNAPSHOT)
  maven-bundle --version V [--out DIR]  Stage the built jars, sources, javadoc and POMs
                 of every Maven artifact as a Central Portal bundle (default target/maven-bundle); signs nothing
  error-codes    Check that docs/error-codes.md lists every code defined in crates/*/src
  npm-audit      Check npm lockfiles for advisories of moderate severity or higher
  terms          Test the forbidden-terms guard and check that no file of the repository names a term (hashed in website/scripts/terms.mjs; needs Node.js)
  vscode         Check, test and package the VS Code extension for this machine, and verify both binaries
  ci             Run the CI checks locally: the term check, fmt, clippy, cargo-deny, the MSRV check, the
                 wasm32-wasip1 build run under wasmtime, the bindings outside the workspace with their test suites, tests, conformance, the corpus, the conformance suites, the oracles, all five hosts, the playground smoke tests, the website build, links and examples, tree-sitter, the VS Code package, the JVM bindings (with a JDK 25+ and Maven), fuzz smokes, perf gate.
                 A missing tool fails the run: no check is skipped
"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_fails_a_check_it_cannot_run() {
        GATE.store(true, Ordering::Relaxed);
        let result = skip_check("the check", "`tool` is not installed");
        GATE.store(false, Ordering::Relaxed);
        let error = result.unwrap_err().to_string();
        assert!(error.contains("the check cannot run: `tool` is not installed"));
    }
}
