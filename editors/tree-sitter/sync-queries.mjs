// Copies the Lina grammar's queries into the editor configurations in this
// directory, renaming captures to each editor's conventions. With `--check` it
// writes nothing and fails when a copy is out of date.
//
//   node editors/tree-sitter/sync-queries.mjs [--check]

import { mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "..", "..");
const check = process.argv.includes("--check");

const grammars = [
  { language: "lina", dir: "tree-sitter-lina", queries: ["highlights", "folds", "locals"] },
];

// Capture renames per editor. The grammar uses the names of the tree-sitter
// CLI and Neovim; anything not listed is kept.
const renames = {
  nvim: {
    namespace: "module",
  },
  helix: {
    number: "constant.numeric",
    boolean: "constant.builtin.boolean",
    property: "variable.other.member",
    "function.call": "function",
    "keyword.conditional": "keyword.control.conditional",
    "keyword.import": "keyword.control.import",
    "keyword.type": "keyword.storage.type",
    "type.definition": "type",
    module: "namespace",
  },
  zed: {
    "string.regexp": "string.regex",
    "string.special.url": "link_uri",
    "keyword.directive": "preproc",
    "function.call": "function",
    "type.definition": "type",
    "variable.builtin": "variable.special",
    "constant.builtin": "constant",
    module: "namespace",
  },
};

const targets = [
  { editor: "nvim", dir: (language) => path.join(here, "nvim-treesitter", "queries", language) },
  // Helix has no folding, so it gets no folds.scm.
  {
    editor: "helix",
    dir: (language) => path.join(here, "helix", "runtime", "queries", language),
    only: ["highlights", "locals"],
  },
  // Zed reads only highlights.scm (and brackets.scm, kept by hand) here.
  {
    editor: "zed",
    dir: (language) => path.join(here, "zed", "languages", language),
    only: ["highlights"],
  },
];

function rename(source, table) {
  return source.replace(/@([A-Za-z_][A-Za-z0-9_.]*)/g, (match, name) =>
    Object.hasOwn(table, name) ? `@${table[name]}` : match
  );
}

let stale = 0;
for (const grammar of grammars) {
  for (const target of targets) {
    for (const query of grammar.queries) {
      if (target.only && !target.only.includes(query)) continue;
      const source = readFileSync(path.join(repoRoot, grammar.dir, "queries", `${query}.scm`), "utf8");
      const header =
        `; Generated from ${grammar.dir}/queries/${query}.scm by ` +
        "editors/tree-sitter/sync-queries.mjs; do not edit.\n\n";
      const text = header + rename(source, renames[target.editor]);
      const file = path.join(target.dir(grammar.language), `${query}.scm`);
      const current = existsSync(file) ? readFileSync(file, "utf8") : null;
      if (current === text) continue;
      if (check) {
        console.error(`out of date: ${path.relative(repoRoot, file)}`);
        stale += 1;
      } else {
        mkdirSync(path.dirname(file), { recursive: true });
        writeFileSync(file, text);
        console.log(`wrote ${path.relative(repoRoot, file)}`);
      }
    }
  }
}
if (stale) {
  console.error("run `node editors/tree-sitter/sync-queries.mjs` to update the editor queries");
  process.exit(1);
}
