---
title: Installation
description: Install the Lina 0.1.0 command and language server on macOS, Linux or Windows, verify the signature and test a mapping.
sidebar:
  order: 1
---

## Install Lina 0.1.0

[Download the signed archive](/lina/download/) for macOS, Linux or Windows. It includes the CLI, the language server and the files used in the [quickstart](/lina/getting-started/quickstart/). To install just the tools, use [Homebrew](#homebrew), [Scoop](#scoop), [Cargo](#from-source-with-cargo) or [Nix](#nix-on-linux-and-macos).

For a manual install, open a terminal in your download folder and run **Check and install** from the download page. The command checks the SHA-256 checksum and stops if the file differs from the one listed on the site. You can also [verify the GitHub signature](#verify-a-download) before installing.

For new terminals, add `$HOME/.local/bin` to your shell’s `PATH` on macOS or Linux. On Windows, add `%LOCALAPPDATA%\Programs\Lina` to your user Path in Environment Variables.

**Upgrading to 0.1.0?** Replace `lina` and `lina-lsp` together. Keep `%lina 0.1` in your scripts. If you use the [Java client](/lina/embedding/java/#worker-processes) with `lina serve`, use protocol 2 on both sides. See the [release notes](/lina/reference/changelog/).

You can also [try the mapping in your browser](/lina/playground/#example=parcel) without installing anything.

## Verify a download

For an independent check, expand **Verify the GitHub signature first** on the [download page](/lina/download/). Sign in to the [GitHub CLI](https://cli.github.com/) with `gh auth login` and run the command in your download folder. Look for a successful verification for `zenDevNomad/lina-lang`. Stop if verification fails.

The command checks a signed statement from [Lina’s signing workflow](https://github.com/zenDevNomad/lina-lang/blob/main/.github/workflows/sign-downloads.yml) on `main`. It confirms that the project approved the exact bytes you downloaded. The Railway URL after `--predicate-type` identifies the signature format. The tools are built separately. The [manifest](https://github.com/zenDevNomad/lina-lang/blob/main/website/src/generated/downloads.json) records their build revision and checksums.

To check the Rust source archive, either extracted executable or the [browser engine](https://lina.ralsr.de/playground/lina.wasm), replace the archive filename in the command with the path to that file.

On macOS, you can check the Apple Developer ID signature on the extracted binaries with `codesign --verify --strict lina lina-lsp` (or `codesign -dv lina` to inspect the certificate). Gatekeeper may block a browser download because the Mac binaries are not notarized. Windows may show an unknown publisher warning because the executables have no Authenticode signature.

## Check the installation

Run both version commands. Each should report `0.1.0` and the same 12-character commit shown on the [download page](/lina/download/). If a different version appears, check which directory comes first on your path.

```sh
lina --version
lina-lsp --version
```

For scripts from other people, use [`--untrusted`](/lina/tools/cli/#what-a-script-may-reach) and [set resource limits](/lina/tools/cli/#limits-and-time).

## Homebrew

Install the CLI and language server from [Lina’s tap](https://github.com/zenDevNomad/homebrew-tap) on macOS or Linux.

```sh
brew install zendevnomad/tap/lina
```

## Scoop

Add [Lina’s bucket](https://github.com/zenDevNomad/scoop-bucket) once, then install both tools in PowerShell.

```powershell
scoop bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
scoop install zendevnomad/lina
```

## From source with Cargo

With Git and Rust 1.95 or newer, build the CLI and language server from the `v0.1.0` tag.

```sh
cargo install --locked --git https://github.com/zenDevNomad/lina-lang.git --tag v0.1.0 lina-cli lina-lsp
```

From an existing checkout, run `cargo build --locked --release -p lina-cli -p lina-lsp`. The two programs are in `target/release/`. Source builds do not include the example files. Copy them from the [quickstart](/lina/getting-started/quickstart/).

## Nix on Linux and macOS

The [Nix flake](https://github.com/zenDevNomad/lina-lang/blob/main/flake.nix) installs the two executables from the signed archive for your platform. With flakes enabled, check the version before adding both tools to your profile.

```sh
nix run github:zenDevNomad/lina-lang/8e0a7430312daad9043441ed8d18f9b8d69d77fd -- --version
nix profile add github:zenDevNomad/lina-lang/8e0a7430312daad9043441ed8d18f9b8d69d77fd
```

## Editor support

Configure your editor to launch `lina-lsp` over standard input and output. See [Editor support](/lina/tools/editors/) for setup and the VS Code extension.

## Next steps

- [Convert a scale reading from CSV to JSON](/lina/getting-started/quickstart/)
- [Explore command-line options](/lina/tools/cli/)
- [Work through the interactive tutorial](/lina/tutorial/)
