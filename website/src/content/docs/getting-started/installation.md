---
title: Installation
description: Install Lina with Homebrew, Scoop, Nix or Cargo, download a Linux or Windows package, or run the CLI with Docker.
sidebar:
  order: 1
---

## Download a preview

[Download Lina](/lina/download/) for macOS, Linux or Windows. Each archive contains `lina`, the `lina-lsp` language server and license notices. Choose your platform for the checksum, installation steps and a first command to try.

For scripts from other people, use [`--untrusted`](/lina/tools/cli/#what-a-script-may-reach) and [set resource limits](/lina/tools/cli/#limits-and-time).

You can also [run Lina in the browser](/lina/playground/) without installing anything.

## Package managers

The signed archives, Nix, Docker and the source commands below use **0.1.0-rc2**. Homebrew, Scoop, the Linux packages and Chocolatey currently provide **0.1.0-rc1**. Choose one method to keep the CLI and language server on the same version.

### Homebrew on macOS and Linux

The [Lina tap](https://github.com/zenDevNomad/homebrew-tap) supports ARM64 and x86-64. The Mac binaries have Apple Developer ID signatures and have not been notarized.

```sh
brew install zendevnomad/tap/lina
```

### Scoop on Windows x64

Add the [Lina bucket](https://github.com/zenDevNomad/scoop-bucket) once, then install the package in PowerShell.

```powershell
scoop bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
scoop install zendevnomad/lina
```

You can follow the [WinGet submission](https://github.com/microsoft/winget-pkgs/pull/505573) on GitHub.

### Nix on Linux and macOS

With flakes enabled, run the CLI once or install both tools in your profile.

```sh
nix run git+https://github.com/zenDevNomad/lina-lang.git -- --version
nix profile add git+https://github.com/zenDevNomad/lina-lang.git
```

### Linux packages and Chocolatey

Choose the package for your processor. These are individual downloads from the [GitHub release](https://github.com/zenDevNomad/lina-lang/releases/tag/cli-0.1.0-rc1). To update, download and install a newer version.

| System | x86-64 | ARM64 |
| --- | --- | --- |
| Debian or Ubuntu | [DEB for x86-64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-amd64.deb) | [DEB for ARM64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-arm64.deb) |
| Fedora | [RPM for x86-64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-amd64.rpm) | [RPM for ARM64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-arm64.rpm) |
| Arch Linux | [PKG for x86-64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-amd64.pkg.tar.zst) | [PKG for ARM64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang-0.1.0-rc1-arm64.pkg.tar.zst) |
| Windows with Chocolatey | [NUPKG for x86-64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-lang.0.1.0-rc1.nupkg) | — |

Before installing, verify the package in the download directory with the [GitHub CLI](https://cli.github.com/). Replace the example filename with your download. The same check works for a VS Code extension or Chocolatey package.

```sh
gh attestation verify lina-lang-0.1.0-rc1-amd64.deb --repo zenDevNomad/lina-lang --cert-identity https://github.com/zenDevNomad/lina-lang/.github/workflows/package-checks.yml@refs/heads/main
```

Run the command for your system. The Linux examples use x86-64. For Chocolatey, open an administrator PowerShell in a directory containing only the verified `.nupkg`.

| System | Install from the download directory |
| --- | --- |
| Debian or Ubuntu | `sudo apt install ./lina-lang-0.1.0-rc1-amd64.deb` |
| Fedora | `sudo dnf install ./lina-lang-0.1.0-rc1-amd64.rpm` |
| Arch Linux | `sudo pacman -U ./lina-lang-0.1.0-rc1-amd64.pkg.tar.zst` |
| Windows x64 | `choco install lina-lang --pre --source "$PWD"` |

## Run the CLI with Docker

The Linux image includes the CLI for AMD64 and ARM64. This command runs a calculation and removes the container after it prints `42`.

```sh
docker run --rm ghcr.io/zendevnomad/lina-lang:0.1.0-rc2 run '6 * 7'
```

You can check the image signature with the GitHub CLI before running it.

```sh
gh attestation verify oci://ghcr.io/zendevnomad/lina-lang:0.1.0-rc2 --repo zenDevNomad/lina-lang --cert-identity https://github.com/zenDevNomad/lina-lang/.github/workflows/preview-image.yml@refs/heads/main
```

## Verify a download

On the [download page](/lina/download/), choose your platform and open **Verify signature**. Run the command in the download folder before extracting the archive. It requires the [GitHub CLI](https://cli.github.com/) with `gh auth login`.

The command checks a signed statement from [Lina’s signing workflow](https://github.com/zenDevNomad/lina-lang/blob/main/.github/workflows/sign-downloads.yml) on `main`. It confirms that the project approved the exact bytes you downloaded. The tools are built separately. The [manifest](https://github.com/zenDevNomad/lina-lang/blob/main/website/src/generated/downloads.json) records their build revision and checksums.

To check the Rust source archive, either extracted executable or the [browser engine](https://lina.ralsr.de/playground/lina.wasm), replace the archive filename in the command with the path to that file. Stop if verification fails.

On macOS, you can check the Apple Developer ID signature on the extracted binaries with `codesign --verify --strict lina lina-lsp` (or `codesign -dv lina` to inspect the certificate). Gatekeeper may block a browser download because the Mac binaries are not notarized. Windows may show an unknown publisher warning because the executables have no Authenticode signature.

## From source with Cargo

With Rust 1.95 or newer, install both programs from the public Git tag. A source build reports the Git tag’s commit. The prebuilt archives report their original build revision.

```sh
cargo install --locked --git https://github.com/zenDevNomad/lina-lang.git --tag cli-0.1.0-rc2 lina-cli lina-lsp
```

If you already have a checkout, you can install just the CLI from its root.

```sh
cargo install --locked --path crates/lina-cli
lina --version
```

To build locally without installing, run `cargo build --locked --release -p lina-cli`. The executable is `target/release/lina` (`lina.exe` on Windows).

## Check the installation

Run these commands in the same terminal you used to install Lina.

```sh
lina --version
lina run 'sum([2, 4, 9])'
```

The second command prints `15`. If a new terminal cannot find `lina`, follow the PATH instructions for your system on the [download page](/lina/download/). Keep the archive checksum with the download if you need to verify the same build later.

## Editor support

All preview archives include `lina-lsp`. Run `lina-lsp --version` and compare the commit with `lina --version`. For the same build, the two commands should report the same commit. Configure your editor to launch `lina-lsp` over standard input and output. See [Editor support](/lina/tools/editors/) for setup and the VS Code extension.

## Next steps

- [Transform a sample order](/lina/getting-started/quickstart/)
- [Explore command-line options](/lina/tools/cli/)
- [Work through the interactive tutorial](/lina/tutorial/)
