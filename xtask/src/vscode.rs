//! Package the editor extension for the host, without publishing it or
//! replacing the binaries a developer has in `editors/vscode/server`.

use std::{env, fs, process::Command};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use crate::{repo_root, run, target_dir};

pub(crate) fn check() -> Result<()> {
    let source = repo_root().join("editors/vscode");
    let scratch = tempfile::tempdir()?;
    let dir = scratch.path();
    // The packager fills server/ itself. Use a clean copy of the inputs
    // including new files, just as the grammar-parity check does.
    let files = Command::new("git")
        .current_dir(&source)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()?;
    ensure!(files.status.success(), "cannot list the extension sources");
    for name in std::str::from_utf8(&files.stdout)?.split_terminator('\0') {
        let path = source.join(name);
        if path.is_file() {
            let copy = dir.join(name);
            fs::create_dir_all(
                copy.parent()
                    .context("extension file outside the package")?,
            )?;
            fs::copy(path, copy)?;
        }
    }

    run(dir, "npm", &["ci"])?;
    run(dir, "npm", &["run", "check"])?;
    run(dir, "npm", &["test"])?;
    run(
        repo_root(),
        "cargo",
        &[
            "build",
            "--release",
            "--locked",
            "-p",
            "lina-cli",
            "-p",
            "lina-lsp",
        ],
    )?;

    let os = match env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        "linux" if cfg!(target_env = "musl") => "alpine",
        other => other,
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "arm" => "armhf",
        other => other,
    };
    let target = format!("{os}-{arch}");
    let release = target_dir().join("release");
    let cli = release.join(format!("lina{}", env::consts::EXE_SUFFIX));
    let lsp = release.join(format!("lina-lsp{}", env::consts::EXE_SUFFIX));
    run(
        dir,
        "npm",
        &[
            "run",
            "package",
            "--",
            "--target",
            &target,
            "--cli",
            cli.to_str().context("non-UTF-8 CLI path")?,
            "--server",
            lsp.to_str().context("non-UTF-8 server path")?,
            "--out",
            "lina.vsix",
        ],
    )?;
    let mut archive = zip::ZipArchive::new(fs::File::open(dir.join("lina.vsix"))?)?;
    for binary in [&cli, &lsp] {
        let name = binary
            .file_name()
            .and_then(|name| name.to_str())
            .context("no binary name")?;
        let mut entry = archive.by_name(&format!("extension/server/{name}"))?;
        let mut original = Sha256::new();
        let mut packaged = Sha256::new();
        std::io::copy(&mut fs::File::open(binary)?, &mut original)?;
        std::io::copy(&mut entry, &mut packaged)?;
        ensure!(
            packaged.finalize() == original.finalize(),
            "{name} in the VSIX differs from the release build"
        );
    }
    eprintln!("xtask> verified the CLI and language server in the {target} VSIX");
    Ok(())
}
