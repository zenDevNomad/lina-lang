# Lina for VS Code

Language support for Lina (`.lina`) transformation scripts, backed by the `lina-lsp` language server.

- Syntax highlighting.
- Comment toggling, bracket matching and auto-closing pairs.
- Diagnostics across imported modules, completion, hover, definition, references, rename, formatting, semantic highlighting and more.
- `Lina: Run with Sample Data` runs the current script with `lina run` and shows the output beside it.
- A `Lina: Restart Language Server` command.

## Run with sample data

`Lina: Run with Sample Data` (the play button in the editor title, the command palette, or the explorer's context menu on a `.lina` file) saves the script, runs it with `lina run` and shows the output in a read-only editor beside it, highlighted by the script's `output` media type. Errors are shown in the same editor and in the `Lina Run` output channel.

The first run asks for the inputs. The quick pick offers, best first:

1. The other files of a test case, when the script is a `script.lina` next to `expected.out` or `expected.err`.
2. `samples/<script name>/` next to the script: every file is an input named by its file name up to the first dot (`vars.json` is `vars`).
3. `samples/` next to the script: all its files as one set when it holds a `payload` file, and each file on its own as the payload.
4. No inputs, or `Browse...` to pick files: one file is the payload; several are named by their file names.

The choice is remembered per script in the workspace and used again while its files exist. `Lina: Choose Sample Data and Run` picks again. `lina run` runs in the script's directory. `lina.run.timeout` limits a run (default `30s`).

## Debugging

The `lina` debug type runs a script under `lina dap`: set breakpoints in `.lina` files, press F5 on an open script (or add a `lina` entry to `launch.json` with `program` and `inputs`), then step through it and look at its values. See `lina dap` in the [command line reference](https://github.com/zenDevNomad/lina-lang/blob/main/docs/cli.md) for what it supports.

## Executables

The extension starts `lina-lsp` (the language server) and `lina` (the command-line tool, for running and debugging scripts) from absolute paths, resolved in this order:

1. The `lina.serverPath` or `lina.cliPath` setting:
   - an absolute path;
   - a path starting with `~` or `${userHome}`, which is expanded;
   - a command name, which is looked up on `PATH`;
   - any other relative path, or one with `${workspaceFolder}`, which is resolved against the workspace folder, never the current directory of the VS Code process. On Windows `.exe` may be left out.
2. The executable bundled with the platform-specific build of the extension, in its `server/` directory.
3. With `lina.autoDetectServerPath` on and no bundled executable, `target/debug` or `target/release` in the Lina repository that contains the extension, for developing Lina itself.
4. `lina-lsp` or `lina` on `PATH`.

The server runs with its own directory as the working directory, never the workspace folder. The path settings are machine-scoped, so a workspace cannot set them. In untrusted workspaces, relative paths and `${workspaceFolder}` are not resolved, so a setting only takes effect as an absolute path, a `~` path or a command on `PATH`. Relative entries on `PATH` are skipped.

`lina.trace.server` sets the trace level of the language-server traffic (`off`, `messages`, `verbose`).

## Development

```sh
npm ci
npm run check
npm test
```

`npm run check` checks the extension scripts and tokenizes sample lines with the TextMate grammar, using the same engine as VS Code. `npm test` runs the unit tests of the logic in `lib/` and `scripts/targets.mjs` (sample discovery, path resolution, packaging targets) with `node --test`, without VS Code.

To build a platform-specific package with both executables bundled:

```sh
cargo build --release -p lina-lsp -p lina-cli
npm run package -- --target linux-x64 --server ../../target/release/lina-lsp --cli ../../target/release/lina
```

This writes `lina-vscode-linux-x64.vsix`. `npm run package -- --all --bin-dir <dir>` builds every target from a directory of release archives or builds. Publishing is described in [PUBLISHING.md](https://github.com/zenDevNomad/lina-lang/blob/main/editors/vscode/PUBLISHING.md).
