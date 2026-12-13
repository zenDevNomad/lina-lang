//! `xtask memcheck`: the memory checks that need the nightly toolchain.
//!
//! - `--miri`: Miri, with Stacked Borrows and strict provenance, over the
//!   tests of the C ABI and the unit tests of the other crates with
//!   `unsafe` code. Tests too slow for Miri are ignored under `cfg(miri)`.
//! - `--asan`: AddressSanitizer with LeakSanitizer (x86_64 Linux) over the
//!   tests of the C ABI, a C host linked against the C ABI, the tests of
//!   the `lina` crate, and the Python binding's test suite. Every report
//!   fails the check; for the Python suite, every leak whose allocation
//!   passes through the extension (CPython itself frees little at exit).
//!
//! With neither flag both run.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Miri's flags: aliasing (Stacked Borrows, Miri's default) and strict
/// provenance findings are bugs. Runs read the system clock and module
/// roots, which Miri's isolation forbids.
const MIRIFLAGS: &str = "-Zmiri-strict-provenance -Zmiri-disable-isolation";

pub fn memcheck(args: impl Iterator<Item = String>) -> Result<()> {
    let (mut miri, mut asan) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--miri" => miri = true,
            "--asan" => asan = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    if !miri && !asan {
        (miri, asan) = (true, true);
    }
    if miri {
        run_miri()?;
    }
    if asan {
        run_asan()?;
    }
    Ok(())
}

fn run_miri() -> Result<()> {
    let root = crate::repo_root();
    run_env(root, "cargo", &["+nightly", "miri", "setup"], &[])?;
    let env = [("MIRIFLAGS", MIRIFLAGS)];
    for args in [
        &["-p", "lina-capi", "--lib", "--tests"][..],
        &["-p", "lina-syntax", "--lib"][..],
        &["-p", "lina-wasm", "--lib"][..],
    ] {
        let mut command = vec![
            "+nightly",
            "miri",
            "test",
            "--locked",
            "--target-dir",
            "target/miri",
        ];
        command.extend_from_slice(args);
        run_env(root, "cargo", &command, &env)?;
    }
    Ok(())
}

fn run_asan() -> Result<()> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        bail!("the AddressSanitizer run needs x86_64 Linux");
    }
    let root = crate::repo_root();
    let mut env = vec![
        ("RUSTFLAGS", "-Zsanitizer=address"),
        ("RUSTDOCFLAGS", "-Zsanitizer=address"),
        ("ASAN_OPTIONS", "detect_leaks=1"),
        // Instrumented code runs a few times slower: the stop time of
        // cancelled runs gets the slack the ThreadSanitizer run gives.
        ("LINA_TEST_SLACK", "10"),
        ("RUST_TEST_THREADS", "4"),
    ];
    // `tests/c_smoke.rs` links a C host against the instrumented cdylib;
    // clang links it with the AddressSanitizer runtime.
    if crate::tool_available("clang", "--version") {
        env.extend([("CC", "clang"), ("CFLAGS", "-fsanitize=address")]);
    } else {
        crate::skip_check("AddressSanitizer in the C host", "`clang` is not installed")?;
    }
    let cargo = |command: &str, packages: &[&str]| -> Result<()> {
        let mut args = vec!["+nightly", command];
        args.extend(ASAN_BUILD);
        args.extend(["--target-dir", "target/asan"]);
        for package in packages {
            args.extend(["-p", package]);
        }
        run_env(root, "cargo", &args, &env)
    };
    cargo("build", &["lina-capi"])?;
    cargo("test", &["lina-capi", "ralsr-lina"])?;
    if !crate::tool_available("clang", "--version") {
        crate::skip_check("the Python suite", "`clang` is not installed")?;
    } else if !Command::new("python3")
        .args(["-m", "pytest", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
    {
        crate::skip_check("the Python suite", "pytest is not installed")?;
    } else {
        run_python()?;
    }
    Ok(())
}

/// The flags of an instrumented build.
const ASAN_BUILD: [&str; 4] = [
    "-Zbuild-std",
    "--locked",
    "--target",
    "x86_64-unknown-linux-gnu",
];

/// The Python binding's tests in CPython with the AddressSanitizer runtime
/// preloaded, as an extension needs it. CPython leaves much allocated at
/// exit, so the check reads LeakSanitizer's report and fails on the leaks
/// whose allocation has a frame in the extension.
fn run_python() -> Result<()> {
    let root = crate::repo_root();
    let target = root.join("target/asan-python");
    let mut build = vec!["+nightly", "build"];
    build.extend(ASAN_BUILD);
    build.extend(["--manifest-path", "bindings/python/Cargo.toml"]);
    let target_dir = target.display().to_string();
    build.extend(["--target-dir", target_dir.as_str()]);
    run_env(
        root,
        "cargo",
        &build,
        &[("RUSTFLAGS", "-Zsanitizer=address")],
    )?;
    let package = target.join("package");
    let lina = package.join("lina");
    let _ = fs::remove_dir_all(&package);
    fs::create_dir_all(&lina)?;
    for entry in fs::read_dir(root.join("bindings/python/python/lina"))? {
        let path = entry?.path();
        if path.is_file() {
            fs::copy(&path, lina.join(path.file_name().context("a file name")?))?;
        }
    }
    fs::copy(
        target.join("x86_64-unknown-linux-gnu/debug/lib_lina.so"),
        lina.join("_lina.abi3.so"),
    )
    .context("copying the Python extension")?;
    let runtime = Command::new("clang")
        .arg("-print-file-name=libclang_rt.asan-x86_64.so")
        .output()
        .context("failed to run `clang`")?;
    let runtime = String::from_utf8(runtime.stdout)?.trim().to_owned();
    let logs = target.join("logs");
    let _ = fs::remove_dir_all(&logs);
    fs::create_dir_all(&logs)?;
    // Reports go to the log files only; their exit code would be that of
    // CPython's own leaks.
    let options = format!("detect_leaks=1:exitcode=0:log_path={}/asan", logs.display());
    let package = package.display().to_string();
    run_env(
        root,
        "python3",
        &[
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:cacheprovider",
            "bindings/python/tests",
        ],
        &[
            ("LD_PRELOAD", runtime.as_str()),
            ("ASAN_OPTIONS", options.as_str()),
            // Every object from malloc, so that LeakSanitizer sees them.
            ("PYTHONMALLOC", "malloc"),
            ("PYTHONPATH", package.as_str()),
        ],
    )?;
    let (mut errors, mut leaks, mut ours) = (0, 0, Vec::new());
    for entry in fs::read_dir(&logs)? {
        let report = fs::read_to_string(entry?.path())?;
        errors += report.matches("ERROR: AddressSanitizer").count();
        for record in report.split("\n\n") {
            if !(record.starts_with("Direct leak") || record.starts_with("Indirect leak")) {
                continue;
            }
            leaks += 1;
            if [
                "_lina.abi3.so",
                "lina_python",
                "ralsr_lina",
                "lina_",
                "pyo3",
            ]
            .iter()
            .any(|frame| record.contains(frame))
            {
                ours.push(record.to_owned());
            }
        }
    }
    for record in ours.iter().take(5) {
        println!("{record}\n");
    }
    if errors > 0 {
        bail!("AddressSanitizer reported {errors} errors in the Python suite");
    }
    if !ours.is_empty() {
        bail!(
            "{} of {leaks} leaks in the Python suite were allocated through the extension",
            ours.len()
        );
    }
    eprintln!(
        "xtask> the Python suite leaks nothing through the extension ({leaks} leaks of CPython's own)"
    );
    Ok(())
}

fn run_env(workdir: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<()> {
    let shown: Vec<String> = env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    eprintln!("xtask> {} {program} {}", shown.join(" "), args.join(" "));
    let status = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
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
