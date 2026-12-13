# Publishing the VS Code extension

The extension ships as one VSIX per platform, each with the matching `lina-lsp` (language server) and `lina` (command-line tool) binaries in `server/`. CI builds the `linux-x64` package on every pull request and uploads it as a workflow artifact, but it does not publish: publishing needs tokens that only the release workflow should see.

## Targets

| VS Code target | Rust target | Runner |
| --- | --- | --- |
| `linux-x64` | `x86_64-unknown-linux-gnu` | `ubuntu-latest` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` |
| `alpine-x64` | `x86_64-unknown-linux-musl` | `ubuntu-latest` with `musl-tools` |
| `alpine-arm64` | `aarch64-unknown-linux-musl` | `ubuntu-24.04-arm` with `musl-tools` |
| `darwin-x64` | `x86_64-apple-darwin` | `macos-13` |
| `darwin-arm64` | `aarch64-apple-darwin` | `macos-latest` |
| `win32-x64` | `x86_64-pc-windows-msvc` | `windows-latest` |
| `win32-arm64` | `aarch64-pc-windows-msvc` | `windows-latest` (cross-compiled) |

`scripts/targets.mjs` holds this mapping; `linux-armhf` (`armv7-unknown-linux-gnueabihf`) is accepted with an explicit `--target` but is not part of `--all`.

A VSIX without a target and without bundled binaries can also be published as a fallback for other platforms; it uses `lina.serverPath` and `lina.cliPath`, or `lina-lsp` and `lina` on `PATH`.

## Packaging

`npm run package` (`scripts/package.mjs`) copies the binaries to `server/` and runs `vsce package --target <target>`. It never publishes.

```sh
# One target, from explicit binaries:
npm run package -- --target linux-x64 \
  --server ../../target/release/lina-lsp --cli ../../target/release/lina

# Every target, from a directory of release archives or builds:
npm run package -- --all --bin-dir ../../dist --out-dir ../../dist/vsix
```

With `--bin-dir`, the script looks for each target's binaries, by Rust target triple, in:

1. `<dir>/<triple>/release/`, `<dir>/<triple>/dist/` and `<dir>/<triple>/` (cargo's `--target` layout, or a directory per triple);
2. `<dir>/<vscode-target>/`;
3. unpacked release archives, `<dir>/lina-<version>-<triple>/`;
4. release archives, `<dir>/lina-<version>-<triple>.tar.gz` or `.zip` (also `lina-lsp-<version>-<triple>.…` when the server ships separately), unpacked into a temporary directory.

With `--bin-dir` both `lina-lsp` and `lina` (`.exe` for Windows targets) are required; a target that lacks one fails the run, or is skipped with `--skip-missing`. With only `--server`, `lina` is not bundled and the extension falls back to `lina.cliPath` or `lina` on `PATH`. Without `--server`, `--cli` or `--bin-dir`, the VSIX contains whatever is in `server/` already.

Other options: `--target` may be repeated or take a comma-separated list; `--out <file>` names the VSIX of a single target (the default is `lina-vscode-<target>.vsix` in `--out-dir`, or the current directory); `--pre-release` marks a pre-release. Check a package with `unzip -Z1 lina-vscode-<target>.vsix | grep server/`.

## Secrets

| Secret | Used for | Where to get it |
| --- | --- | --- |
| `VSCE_PAT` | Visual Studio Marketplace | An Azure DevOps personal access token with the **Marketplace (Manage)** scope, for an account that is a member of the `ralsr` publisher. |
| `OVSX_PAT` | Open VSX | An access token from the account settings on open-vsx.org, for an account that owns the `ralsr` namespace (`npx ovsx create-namespace ralsr` once). |

Store both as secrets of a protected `release` environment, so only tagged releases can read them.

## Steps

The release workflow (`.github/workflows/release.yml`) does all of this on a `v*` tag: its `vscode` job packages every target from the release archives with `--all --bin-dir`, attaches the VSIX files to the GitHub release, and its `vscode-marketplaces` job publishes them when `VSCE_PAT` or `OVSX_PAT` is set (see [docs/releasing.md](../../docs/releasing.md#registries)). By hand:

1. Set the same version in `package.json` and the workspace `Cargo.toml`, and add the release notes.
2. For each target, on its runner:

   ```sh
   cargo build --release --locked --target <rust-target> -p lina-lsp -p lina-cli
   cd editors/vscode
   npm ci
   npm run check
   npm test
   npm run package -- --target <vscode-target> --bin-dir ../../target
   ```

   On Windows the binaries are `lina-lsp.exe` and `lina.exe`. Alternatively, build all packages in one job from the release archives: download them into one directory and run `npm run package -- --all --bin-dir <dir> --out-dir <dir>/vsix`.
3. Collect the `lina-vscode-<target>.vsix` files in one job and publish them:

   ```sh
   npx @vscode/vsce publish --packagePath lina-vscode-*.vsix --pat "$VSCE_PAT"
   npx ovsx publish lina-vscode-<target>.vsix --pat "$OVSX_PAT"   # once per file
   ```

   `vsce publish` accepts several package paths; `ovsx publish` takes one file per call.
4. Check the listing on both marketplaces and install the published extension on at least one platform to confirm that the bundled server starts (`Lina Language Server` output channel).

A pre-release is packaged with `--pre-release` added to `npm run package -- …` and attached to its GitHub release, but it is not published: both marketplaces take a version only once, and a candidate carries the final version (`0.1.0` for `0.1.0-rc1`), so publishing it would leave the final release unpublishable. See [docs/releasing.md](../../docs/releasing.md).
