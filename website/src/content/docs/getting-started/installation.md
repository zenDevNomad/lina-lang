---
title: Installation
description: Install the Lina 0.1.0 command and language server on macOS, Linux or Windows, and check that they work.
sidebar:
  order: 1
---

Installing Lina gives you two programs: `lina`, the command that runs scripts, and `lina-lsp`, the language server for editors. You can also [try Lina in the browser](/lina/playground/#example=parcel) without installing anything.

| System | Ways to install |
| --- | --- |
| macOS | [signed archive](#signed-archive), [Homebrew](#homebrew), [Cargo](#from-source-with-cargo), [Nix](#nix-on-linux-and-macos) |
| Linux | [signed archive](#signed-archive), [Homebrew](#homebrew), [Cargo](#from-source-with-cargo), [Nix](#nix-on-linux-and-macos) |
| Windows | [signed archive](#signed-archive), [Scoop](#scoop), [Cargo](#from-source-with-cargo) |

The signed archive also contains the files used in the [quickstart](/lina/getting-started/quickstart/).

## Signed archive

1. Download the archive for your system from the [download page](/lina/download/).
2. Open a terminal in your download folder and run the commands under **Check and install** on that page. They check the SHA-256 checksum, stop if the file differs from the one listed on the site, and install both programs.
3. Add the install directory to your path. On macOS or Linux, add `$HOME/.local/bin` to your shell’s `PATH`. On Windows, add `%LOCALAPPDATA%\Programs\Lina` to your user Path in Environment Variables.

To confirm who signed the archive before you install it, see [Verify a download](#verify-a-download).

## Homebrew

Install from [Lina’s tap](https://github.com/zenDevNomad/homebrew-tap) on macOS or Linux:

```sh
brew install zendevnomad/tap/lina
```

## Scoop

In PowerShell, add [Lina’s bucket](https://github.com/zenDevNomad/scoop-bucket) once and install from it:

```powershell
scoop bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
scoop install zendevnomad/lina
```

## From source with Cargo

You need Git and Rust 1.95 or newer. Build both programs from the `v0.1.0` tag:

```sh
cargo install --locked --git https://github.com/zenDevNomad/lina-lang.git --tag v0.1.0 lina-cli lina-lsp
```

From an existing checkout, run `cargo build --locked --release -p lina-cli -p lina-lsp`. The two programs are in `target/release/`. Source builds do not include the example files. Copy them from the [quickstart](/lina/getting-started/quickstart/).

## Nix on Linux and macOS

The [Nix flake](https://github.com/zenDevNomad/lina-lang/blob/main/flake.nix) installs the two executables from the signed archive for your platform. You need Nix with flakes enabled. The first command only prints the version. The second installs both programs in your profile:

```sh
nix run github:zenDevNomad/lina-lang/8e0a7430312daad9043441ed8d18f9b8d69d77fd -- --version
nix profile add github:zenDevNomad/lina-lang/8e0a7430312daad9043441ed8d18f9b8d69d77fd
```

## Check the installation

Open a new terminal and run both commands:

```sh
lina --version
lina-lsp --version
```

Each should report `0.1.0` and the 12-character commit shown on the [download page](/lina/download/). If a different version appears, another installation comes first on your path.

## Verify a download

The checksum shows that the file is the one listed on the site. The signature also shows that the Lina project approved it.

1. Install the [GitHub CLI](https://cli.github.com/) and sign in with `gh auth login`.
2. On the [download page](/lina/download/), expand **Verify the GitHub signature first** and run the command in your download folder.
3. Look for a successful verification for `zenDevNomad/lina-lang`. If verification fails, do not install the file.

To check the Rust source archive, an extracted program or the [browser engine](https://lina.ralsr.de/playground/lina.wasm), replace the archive’s filename in the command with the path to that file.

The command checks a statement signed by [Lina’s signing workflow](https://github.com/zenDevNomad/lina-lang/blob/main/.github/workflows/sign-downloads.yml) on `main`. The URL after `--predicate-type` only names the format of that statement. The signing workflow does not build the programs. Their source revision and checksums are in the [manifest](https://github.com/zenDevNomad/lina-lang/blob/main/website/src/generated/downloads.json).

### Warnings from macOS and Windows

The macOS programs are signed with an Apple Developer ID but not notarized, so Gatekeeper may block a copy downloaded with a browser. Check their signature with `codesign --verify --strict lina lina-lsp`, or show the certificate with `codesign -dv lina`.

The Windows programs have no Authenticode signature, so Windows may warn about an unknown publisher.

## Upgrade from an earlier version

Replace `lina` and `lina-lsp` together. Keep `%lina 0.1` in your scripts. If a [Java application](/lina/embedding/java/#worker-processes) runs Lina through `lina serve`, both sides must use protocol 2. The [changelog](/lina/reference/changelog/) lists what changed.

## Next steps

- [Quickstart](/lina/getting-started/quickstart/): convert a CSV file to JSON and test the script.
- [Editor support](/lina/tools/editors/): set up VS Code or another editor.
- [Command line](/lina/tools/cli/): all commands, and [limits for scripts you did not write](/lina/tools/cli/#what-a-script-may-reach).
