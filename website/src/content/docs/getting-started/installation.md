---
title: Installation
description: Install the Lina 0.1.0-rc3 command and language server on macOS, Linux or Windows, verify the signature and test a mapping.
sidebar:
  order: 1
---

## Install Lina 0.1.0-rc3

[Download the signed archive](/lina/download/) for your operating system and processor. The same files are available on [GitHub Releases](https://github.com/zenDevNomad/lina-lang/releases/tag/cli-0.1.0-rc3).

1. Choose macOS or Linux for ARM64 or x64, or Windows for x64. If you’re unsure, select **Which one?** next to **Processor** on the download page.
2. [Verify the archive](#verify-a-download) in your download folder.
3. Run the **Extract and install** commands on the download page. They install `lina` and `lina-lsp` together and add both to the current terminal’s path.

For new terminals, add `$HOME/.local/bin` to your shell’s `PATH` on macOS or Linux. On Windows, add `%LOCALAPPDATA%\Programs\Lina` to your user Path in Environment Variables.

**Upgrading from an earlier preview?** Replace both tools. If your application uses [the Java client](/lina/embedding/java/#worker-processes) with `lina serve`, upgrade the client and worker together. RC3 uses protocol 2. See the [release notes](/lina/reference/changelog/).

You can also [try the mapping in your browser](/lina/playground/#example=parcel) without installing anything.

## Verify a download

On the [download page](/lina/download/), choose your platform and open **Verify signature**. Run the command in the download folder before extracting the archive. It requires the [GitHub CLI](https://cli.github.com/) with `gh auth login`.

The command checks a signed statement from [Lina’s signing workflow](https://github.com/zenDevNomad/lina-lang/blob/main/.github/workflows/sign-downloads.yml) on `main`. It confirms that the project approved the exact bytes you downloaded. The tools are built separately. The [manifest](https://github.com/zenDevNomad/lina-lang/blob/main/website/src/generated/downloads.json) records their build revision and checksums.

To check the Rust source archive, either extracted executable or the [browser engine](https://lina.ralsr.de/playground/lina.wasm), replace the archive filename in the command with the path to that file. Stop if verification fails.

On macOS, you can check the Apple Developer ID signature on the extracted binaries with `codesign --verify --strict lina lina-lsp` (or `codesign -dv lina` to inspect the certificate). Gatekeeper may block a browser download because the Mac binaries are not notarized. Windows may show an unknown publisher warning because the executables have no Authenticode signature.

## Check the installation

Run both version commands. Each should report `0.1.0-rc3` and the same 12-character commit shown on the [download page](/lina/download/). If a different version appears, check which directory comes first on your path.

```sh
lina --version
lina-lsp --version
```

Open the extracted folder to run the [quickstart example](/lina/getting-started/quickstart/). The archive includes the script, CSV input, expected result and test.

```sh
lina check parcel.lina
lina run -f parcel.lina -i payload=parcels.csv
lina test parcel.case.yaml
```

The result contains parcel `007` with a weight of `0.75` kg. The test compares the result with `expected.json`.

For scripts from other people, use [`--untrusted`](/lina/tools/cli/#what-a-script-may-reach) and [set resource limits](/lina/tools/cli/#limits-and-time).

## From source with Cargo

With Git and Rust 1.95 or newer, build the CLI and language server from the RC3 tag.

```sh
cargo install --locked --git https://github.com/zenDevNomad/lina-lang.git --tag cli-0.1.0-rc3 lina-cli lina-lsp
```

From an existing checkout, run `cargo build --locked --release -p lina-cli -p lina-lsp`. The two programs are in `target/release/`. Source builds do not include the example files. Copy them from the [quickstart](/lina/getting-started/quickstart/).

## Nix on Linux and macOS

The [Nix flake](https://github.com/zenDevNomad/lina-lang/blob/main/flake.nix) installs the two executables from the signed archive for your platform. With flakes enabled, check the version before adding both tools to your profile.

```sh
nix run github:zenDevNomad/lina-lang/5a01cf9fac2b2a5d192e487f7719e98460b5e003 -- --version
nix profile add github:zenDevNomad/lina-lang/5a01cf9fac2b2a5d192e487f7719e98460b5e003
```

## Editor support

All preview archives include `lina-lsp`. Run `lina-lsp --version` and compare the commit with `lina --version`. For the same build, the two commands should report the same commit. Configure your editor to launch `lina-lsp` over standard input and output. See [Editor support](/lina/tools/editors/) for setup and the VS Code extension.

## Next steps

- [Convert a scale reading from CSV to JSON](/lina/getting-started/quickstart/)
- [Explore command-line options](/lina/tools/cli/)
- [Work through the interactive tutorial](/lina/tutorial/)
