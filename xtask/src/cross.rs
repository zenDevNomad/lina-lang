//! `xtask cross-check`: builds `lina`, `lina-lsp` and `lina-capi` for the
//! release targets this machine can link, with `cargo zigbuild` (zig as
//! the C compiler and linker), since CI does not build every platform on
//! every push.
//!
//! Windows is built for the GNU ABI (`x86_64-pc-windows-gnu`,
//! `aarch64-pc-windows-gnullvm`): it compiles and links every
//! `cfg(windows)` path, but the release's MSVC targets need Microsoft's
//! linker and SDK, which only a Windows runner (or `cargo xwin` with the
//! SDK licence accepted) provides. Nothing is run: running needs the target
//! system or an emulator.

use std::process::Command;

use anyhow::{Result, bail};

use crate::{repo_root, run, tool_available};

/// Each release target and the target this check builds in its place.
const TARGETS: &[(&str, &str)] = &[
    ("x86_64-unknown-linux-gnu", "x86_64-unknown-linux-gnu.2.35"),
    (
        "aarch64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu.2.35",
    ),
    ("x86_64-unknown-linux-musl", "x86_64-unknown-linux-musl"),
    ("aarch64-unknown-linux-musl", "aarch64-unknown-linux-musl"),
    ("x86_64-apple-darwin", "x86_64-apple-darwin"),
    ("aarch64-apple-darwin", "aarch64-apple-darwin"),
    ("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"),
    ("aarch64-pc-windows-msvc", "aarch64-pc-windows-gnullvm"),
];

pub fn cross_check(args: impl Iterator<Item = String>) -> Result<()> {
    let only: Vec<String> = args.collect();
    if !tool_available("cargo-zigbuild", "--version") || !tool_available("zig", "version") {
        bail!(
            "cross-check needs cargo-zigbuild and zig (`cargo install cargo-zigbuild`, `brew install zig`)"
        );
    }
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    let mut missing = Vec::new();
    for (release, build) in TARGETS {
        if !only.is_empty() && !only.iter().any(|name| release.contains(name.as_str())) {
            continue;
        }
        let triple = build.split(".2.").next().unwrap_or(build);
        if !installed.lines().any(|line| line.trim() == triple) {
            missing.push(triple.to_owned());
            continue;
        }
        eprintln!("xtask> {release}: building {build}");
        // On a Mac, Apple's own linker links both Apple targets; zig's
        // linker rejects the cdylib's export flags there.
        let builder = if cfg!(target_os = "macos") && build.ends_with("apple-darwin") {
            "build"
        } else {
            "zigbuild"
        };
        run(
            repo_root(),
            "cargo",
            &[
                builder,
                "--locked",
                "--release",
                "-p",
                "lina-cli",
                "-p",
                "lina-lsp",
                "-p",
                "lina-capi",
                "--target",
                build,
            ],
        )?;
    }
    if !missing.is_empty() {
        bail!(
            "these targets are not installed: {0}; run `rustup target add {0}`",
            missing.join(" ")
        );
    }
    Ok(())
}
