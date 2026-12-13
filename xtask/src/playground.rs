//! `xtask playground [--engine-only] [--smoke]`: builds the WebAssembly engine of the
//! playground (`crates/lina-wasm` for `wasm32-unknown-unknown`) into
//! `playground/lina.wasm`, with the third-party notices of the crates
//! compiled into it in `playground/THIRD-PARTY-LICENSES.html` (needs
//! cargo-about). `--smoke` then runs `playground/smoke.mjs` with Node, when
//! Node is installed. `--engine-only` skips the standalone Monaco bundle.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};

const TARGET: &str = "wasm32-unknown-unknown";

pub fn playground(args: impl Iterator<Item = String>) -> Result<()> {
    let mut smoke = false;
    let mut engine_only = false;
    for arg in args {
        match arg.as_str() {
            "--smoke" => smoke = true,
            "--engine-only" => engine_only = true,
            other => bail!("unknown option `{other}`"),
        }
    }
    let root = crate::repo_root();
    let built = build_engine()?;
    let out = root.join("playground").join("lina.wasm");
    fs::copy(&built, &out).with_context(|| format!("copying {}", built.display()))?;
    let size = fs::metadata(&out)?.len();
    eprintln!(
        "xtask> wrote playground/lina.wasm ({:.1} MB)",
        size as f64 / 1e6
    );
    let licenses = root.join("playground").join("THIRD-PARTY-LICENSES.html");
    if crate::dist::cargo_subcommand_available("about") {
        crate::dist::render_licenses(root, "crates/lina-wasm/Cargo.toml", Some(TARGET), &licenses)?;
        eprintln!("xtask> wrote playground/THIRD-PARTY-LICENSES.html");
    } else {
        // A published playground must carry the notices: the docs workflow
        // installs cargo-about.
        let _ = fs::remove_file(&licenses);
        crate::skip_check(
            "playground/THIRD-PARTY-LICENSES.html",
            "cargo-about is not installed (cargo install --locked cargo-about --features cli)",
        )?;
    }
    if !engine_only {
        vendor_monaco(root)?;
        eprintln!("xtask> serve the playground with `python3 -m http.server -d playground`");
    }
    if smoke {
        if Command::new("node").arg("--version").output().is_err() {
            return crate::skip_check("the playground smoke test", "`node` is not installed");
        }
        crate::run(
            root,
            "node",
            &["playground/smoke.mjs", "playground/lina.wasm"],
        )?;
        crate::run(
            &root.join("playground"),
            "node",
            &["--test", "highlight.test.mjs"],
        )?;
    }
    Ok(())
}

/// Builds `crates/lina-wasm` for the playground's target and returns the
/// path of the module.
pub(crate) fn build_engine() -> Result<PathBuf> {
    eprintln!("xtask> cargo build --profile wasm -p lina-wasm --target {TARGET}");
    let status = Command::new("cargo")
        .current_dir(crate::repo_root())
        .args([
            "build",
            "--locked",
            "-q",
            "--profile",
            "wasm",
            "-p",
            "lina-wasm",
            "--target",
            TARGET,
        ])
        // The interpreter recurses; the default 1 MiB stack is too small
        // for scripts near the playground's call-depth limit.
        .env(
            "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
            "-C link-arg=-zstack-size=8388608",
        )
        .status()
        .context("running cargo")?;
    if !status.success() {
        bail!(
            "building lina-wasm failed ({status}); is the target installed? \
             `rustup target add {TARGET}`"
        );
    }
    Ok(crate::target_dir()
        .join(TARGET)
        .join("wasm")
        .join("lina_wasm.wasm"))
}

/// Bundle the local editor and its workers into playground/vendor/vs. Without npm
/// the page keeps its plain text areas.
fn vendor_monaco(root: &std::path::Path) -> Result<()> {
    let playground = root.join("playground");
    if Command::new("npm").arg("--version").output().is_err() {
        return crate::skip_check(
            "Monaco (the playground keeps plain text areas)",
            "`npm` is not installed",
        );
    }
    crate::run(&playground, "npm", &["ci", "--no-audit", "--no-fund"])?;
    crate::run(&playground, "npm", &["run", "build"])
}
