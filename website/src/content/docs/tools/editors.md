---
title: Editor support
description: Set up Lina in VS Code, Neovim, Helix, Zed or another editor with a language server client.
sidebar:
  order: 3
---

The [VS Code extension](#vs-code) lets you run and debug Lina scripts. In other editors, the [language server](#language-server) provides diagnostics and completion. The [Tree-sitter grammar](#tree-sitter-editors) adds syntax highlighting.

## VS Code

Choose the VSIX that matches your VS Code installation and [verify its signature](/lina/getting-started/installation/#linux-packages-and-chocolatey). The preview is available directly from GitHub.

| System | x64 | ARM64 |
| --- | --- | --- |
| macOS | [VSIX for x64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-darwin-x64.vsix) | [VSIX for Apple silicon](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-darwin-arm64.vsix) |
| Windows | [VSIX for x64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-win32-x64.vsix) | — |
| Linux | [VSIX for x64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-linux-x64.vsix) | [VSIX for ARM64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-linux-arm64.vsix) |
| Alpine Linux | [VSIX for x64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-alpine-x64.vsix) | [VSIX for ARM64](https://github.com/zenDevNomad/lina-lang/releases/download/cli-0.1.0-rc1/lina-vscode-0.1.0-rc1-alpine-arm64.vsix) |

In the Command Palette, run **Extensions: Install from VSIX…** and select the file. The extension includes the CLI and language server. Open a `.lina` file to activate it.

The extension provides these features for `.lina` files.

- syntax highlighting, comment toggling, bracket matching and auto-closing pairs;
- diagnostics as you type, across the modules a script imports;
- completion of names in scope, standard library functions and members of typed values, with signature help;
- hover with types and documentation, go to definition, find references, rename and document highlights;
- an outline, workspace symbol search, folding and selection ranges, inlay hints and quick fixes;
- formatting with the same code as [`lina fmt`](/lina/tools/formatter/);
- **Lina: Run with Sample Data**, which runs the current script with `lina run` and shows the output beside it;
- a `lina` debug type for the [debugger](/lina/tools/debugger/).

### Run with sample data

Click the run button in the editor title, or use the command palette or the explorer's context menu. The extension saves the script, runs it and opens the output in a read-only editor next to it, highlighted for the script's output format. Errors go to the same editor and to the `Lina Run` output channel.

The first run asks which inputs to use. It suggests, best match first:

1. `samples/<script name>/` next to the script: every file is an input named after the file up to the first dot, so `samples/orders/payload.json` is the input `payload`;
2. `samples/` next to the script: all of its files as one set when one of them is a `payload` file, otherwise each file on its own as the payload;
3. no inputs, or files you pick with **Browse…**.

The choice is remembered per script. **Lina: Choose Sample Data and Run** asks again.

### Settings

| Setting | Meaning |
| --- | --- |
| `lina.serverPath` | The `lina-lsp` executable: an absolute path, a `~` path, or a command on `PATH`. |
| `lina.cliPath` | The `lina` executable, found the same way. |
| `lina.run.timeout` | The longest a sample run may take. Default `30s`. |
| `lina.trace.server` | Trace the language server traffic: `off`, `messages` or `verbose`. |

Without the path settings, the extension uses the executables bundled with its platform-specific package, then `lina-lsp` and `lina` on `PATH`. **Lina: Restart Language Server** restarts the server after you change them.

## Language server

The [CLI download](/lina/download/) includes both `lina-lsp` and `lina`. From a checkout, you can also install the server with Cargo.

```sh
cargo install --locked --path crates/lina-lsp
```

Start `lina-lsp` without arguments to communicate over standard input and output. Run `lina-lsp --version` to check the version and source revision. Configure your editor to start `lina-lsp` for files with the `.lina` extension. It offers diagnostics, completion (triggered by `.`, `:` and `"`), hover, signature help, definition, references, rename, document highlights, document and workspace symbols, formatting, code actions, inlay hints, semantic tokens, folding ranges, selection ranges and links for import paths.

## Tree-sitter editors

The [editor configurations](https://github.com/zenDevNomad/lina-lang/tree/main/editors/tree-sitter) are in the source repository. If you only have the CLI, get the files with Git.

```sh
git clone --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang/editors/tree-sitter
```

The paths below start in `editors/tree-sitter/` in your checkout.

### Neovim

Use Neovim 0.12 or later with the [main branch of nvim-treesitter and its build tools](https://github.com/nvim-treesitter/nvim-treesitter#requirements), including the Tree-sitter CLI and a C compiler.

1. Run `:echo stdpath('config')` in Neovim. Copy `nvim-treesitter/lina.lua` into the `plugin/` subdirectory of the path it prints. Create the directory if needed.
2. In a new Neovim session, run `:TSInstall lina`.
3. Wait for installation to finish, then restart Neovim with a `.lina` file to check highlighting.

### Helix

1. Append the contents of `helix/languages.toml` to `languages.toml` in your [Helix configuration directory](https://docs.helix-editor.com/configuration.html). If you restrict grammar builds with `use-grammars`, make sure the setting allows `lina`.
2. In your configuration directory, create `runtime/queries/lina/`. Copy both `.scm` files from `helix/runtime/queries/lina/` directly into it.
3. Run `hx --grammar fetch` and `hx --grammar build`. These commands apply to [all configured grammars](https://docs.helix-editor.com/languages.html#choosing-grammars).
4. Run `hx --health lina` to check highlighting. Helix also uses `lina-lsp` when it’s on your `PATH`.

### Zed

Check [Zed’s prerequisites for dev extensions](https://zed.dev/docs/extensions/developing-extensions). In the command palette, run **zed: install dev extension** and select the `zed/` directory. The extension adds syntax highlighting and bracket matching.

## Next steps

- [Formatter](/lina/tools/formatter/): format on save.
- [Debugger](/lina/tools/debugger/): breakpoints and stepping.
- [Testing](/lina/tools/testing/): tests to run from the terminal or CI.
