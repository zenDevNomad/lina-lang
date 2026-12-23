---
title: Editor support
description: Set up Lina in VS Code, Neovim, Helix, Zed or another editor with a language server client.
sidebar:
  order: 3
---

For VS Code, install the [extension](#vs-code). It brings everything on this page with it. For another editor, set up the [language server](#language-server) for diagnostics and completion, and the [Tree-sitter grammar](#tree-sitter-editors) for syntax highlighting.

## VS Code

Download the `.vsix` file for your platform from the [Lina 0.1.0 release](https://github.com/zenDevNomad/lina-lang/releases/tag/v0.1.0). In VS Code, run **Extensions: Install from VSIX…** in the command palette and select the file. Open a `.lina` file to start the language server.

The package includes the CLI and the language server. In addition to the [features of the language server](#language-server), the extension provides:

- syntax highlighting, comment toggling and bracket matching;
- **Lina: Run with Sample Data**, which runs the current script and shows the output beside it;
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

Set the two paths to use your own [installation](/lina/getting-started/installation/). Without them, the extension uses its bundled executables. Run **Lina: Restart Language Server** after you change `lina.serverPath`.

## Language server

The [download](/lina/download/) includes the language server, `lina-lsp`, next to `lina`. Configure your editor to start `lina-lsp` without arguments for files with the `.lina` extension; it communicates over standard input and output. It provides:

- diagnostics as you type, across the modules a script imports, with quick fixes;
- completion, signature help, hover with types and documentation, and inlay hints;
- go to definition, find references, rename, symbols and links for import paths;
- formatting with the same code as [`lina fmt`](/lina/tools/formatter/);
- semantic highlighting, folding and selection ranges.

## Tree-sitter editors

The configurations for these editors are in the source repository. Get them with Git:

```sh
git clone --branch v0.1.0 --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang/editors/tree-sitter
```

The paths below are relative to this directory.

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
