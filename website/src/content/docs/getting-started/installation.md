---
title: Installation
description: Install the Lina CLI and language server from a preview archive or build them from a checkout.
sidebar:
  order: 1
---

## Download a preview

[Download Lina](/lina/download/) for macOS, Linux or Windows. Each archive contains `lina`, the `lina-lsp` language server and license notices. Choose your platform for the checksum, installation steps and a first command to try.

For scripts from other people, use [`--untrusted`](/lina/tools/cli/#what-a-script-may-reach) and [set resource limits](/lina/tools/cli/#limits-and-time).

You can also [run Lina in the browser](/lina/playground/) without installing anything.

## From source with Cargo

Clone the [Lina repository](https://github.com/zenDevNomad/lina-lang) and use Rust 1.95 or newer. From the repository root, install the `lina` command and check that it runs.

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

All preview archives include `lina-lsp`. Run `lina-lsp --version` and compare the commit with `lina --version`. The two should match the revision on the download page. Configure your editor to launch `lina-lsp` over standard input and output. See [Editor support](/lina/tools/editors/) for setup and the VS Code extension.

## Next steps

- [Transform a sample order](/lina/getting-started/quickstart/)
- [Explore command-line options](/lina/tools/cli/)
- [Work through the interactive tutorial](/lina/tutorial/)
