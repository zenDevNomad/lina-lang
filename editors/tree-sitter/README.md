# Lina in Neovim, Helix and Zed

All three editors build the [Lina grammar](../../tree-sitter-lina/README.md) from the same commit. The configuration files are in `editors/tree-sitter/` in this repository. If you only have the CLI, get them with Git.

```sh
git clone --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang/editors/tree-sitter
```

## Neovim

Use Neovim 0.12 or later with the [main branch of nvim-treesitter](https://github.com/nvim-treesitter/nvim-treesitter#requirements). Put the Tree-sitter CLI (0.26.1 or later), a C compiler, `curl` and `tar` on your `PATH`.

1. Run `:echo stdpath('config')` in Neovim to find your configuration directory. Copy [lina.lua](nvim-treesitter/lina.lua) into its `plugin/` subdirectory. Create it if needed.
2. In a new Neovim session, run `:TSInstall lina`. The plugin builds the parser and scanner and installs the highlight, fold and local scope queries.
3. Wait for installation to finish, then restart Neovim with a `.lina` file. Highlighting starts automatically.

## Helix

The [Helix configuration directory](https://docs.helix-editor.com/configuration.html) defaults to `~/.config/helix` on Linux and macOS and `%AppData%\helix` on Windows.

1. Append the contents of [languages.toml](helix/languages.toml) to `languages.toml` in that directory. If you restrict builds with `use-grammars`, make sure the list allows `lina`. Keep that setting above the first table.
2. Create `runtime/queries/lina/` in the same directory. Copy both [`.scm` files](helix/runtime/queries/lina) directly into it.
3. Run `hx --grammar fetch` and `hx --grammar build`. By default these commands fetch and build [all configured grammars](https://docs.helix-editor.com/languages.html#choosing-grammars).
4. Run `hx --health lina` to check the parser and highlighting. For diagnostics and completion, put `lina-lsp` from the [CLI download](https://lina-lang.up.railway.app/download/) on your `PATH`.

## Zed

Open Zed’s command palette, run **zed: install dev extension** and select the [zed](zed) directory. Zed builds the grammar and loads the syntax highlighting and bracket queries. See [developing extensions](https://zed.dev/docs/extensions/developing-extensions) for prerequisites.

## Updating the queries

Edit the [source queries](../../tree-sitter-lina/queries), then run these commands from the repository root.

```sh
node editors/tree-sitter/sync-queries.mjs
node editors/tree-sitter/sync-queries.mjs --check
```

The script maps capture names to each editor’s conventions. The `grammar-0.1.0` branch is locked to the initial release. When updating the grammar, pin the same new commit ID in `lina.lua`, `languages.toml` and `extension.toml`. The Neovim installer fetches its queries from that revision as well.
