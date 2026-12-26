// Expressive Code: the Lina grammar for ```lina blocks, and a "Try it"
// link under every runnable example that opens it in Studio.
import { readFileSync, statSync } from "node:fs";
import { defineEcConfig } from "@astrojs/starlight/expressive-code";
import { h, select } from "@astrojs/starlight/expressive-code/hast";
import { examplesOf, playgroundHash } from "./scripts/examples-lib.mjs";
import { dark, light } from "./src/mono-theme.mjs";
import { withBase } from "./src/site.mjs";

// The grammar the VS Code extension uses, so the site and the editor agree.
const grammar = JSON.parse(
  readFileSync(new URL("../editors/vscode/syntaxes/lina.tmLanguage.json", import.meta.url), "utf8"),
);
const lina = { ...grammar, name: "lina" };

// Examples per page, re-read when the page changes (for `astro dev`).
const cache = new Map();
function examplesFor(path) {
  const mtime = statSync(path).mtimeMs;
  const hit = cache.get(path);
  if (hit && hit.mtime === mtime) return hit.examples;
  const examples = examplesOf(readFileSync(path, "utf8"), path);
  cache.set(path, { mtime, examples });
  return examples;
}

function tryIt() {
  return {
    name: "lina-try-it",
    hooks: {
      postprocessRenderedBlock: ({ codeBlock, renderData }) => {
        // Code can be wider than its column. Make it keyboard-scrollable.
        const pre = select("pre", renderData.blockAst);
        if (pre) pre.properties.tabIndex = 0;
        if (codeBlock.language !== "lina" || codeBlock.metaOptions.getString("file")) return;
        const id = codeBlock.metaOptions.getString("test");
        const path = codeBlock.parentDocument?.sourceFilePath;
        if (!id || !path) return;
        const example = examplesFor(path).get(id);
        const hash = example && playgroundHash(example);
        if (!hash) return;
        renderData.blockAst.children.push(
          h("p", { class: "lina-try-it" }, [
            h("a", { href: `${withBase("/playground/")}#${hash}` }, ["Try it in Studio"]),
          ]),
        );
      },
    },
  };
}

// The language name in the top corner of untitled blocks.
const languageNames = { lina: "LINA", sh: "SHELL", bash: "SHELL", shell: "SHELL", console: "SHELL", js: "JAVASCRIPT", ts: "TYPESCRIPT", py: "PYTHON", yml: "YAML", ndjson: "NDJSON", txt: "", text: "", ebnf: "" };

function languageLabel() {
  return {
    name: "lina-language-label",
    hooks: {
      postprocessRenderedBlock: ({ codeBlock, renderData }) => {
        if (codeBlock.props.title) return;
        const name = languageNames[codeBlock.language] ?? codeBlock.language.toUpperCase();
        if (!name) return;
        renderData.blockAst.children.unshift(h("span", { class: "lina-lang", "aria-hidden": "true" }, [name]));
      },
    },
  };
}

export default defineEcConfig({
  themes: [dark, light],
  // NDJSON is one JSON value per line, which the JSON grammar reads well;
  // the grammar rules of the specification stay plain text.
  shiki: { langs: [lina], langAlias: { ndjson: "json", ebnf: "txt" } },
  plugins: [languageLabel(), tryIt()],
  // Shell commands look like any other code, not like a terminal window.
  defaultProps: { wrap: false, frame: "code" },
  styleOverrides: {
    borderRadius: "1rem",
    borderWidth: "0px",
    borderColor: "var(--line)",
    codeBackground: "var(--paper)",
    codeFontSize: "0.875rem",
    codeLineHeight: "1.65",
    codePaddingBlock: "1.1rem",
    codePaddingInline: "1.25rem",
    uiFontFamily: "var(--sl-font)",
    frames: {
      frameBoxShadowCssValue: "none",
      editorTabBarBackground: "var(--paper)",
      editorTabBarBorderBottomColor: "var(--line)",
      editorActiveTabBackground: "var(--paper)",
      editorActiveTabIndicatorTopColor: "transparent",
      editorActiveTabIndicatorBottomColor: "var(--sl-color-accent)",
      editorActiveTabForeground: "var(--sl-color-gray-2)",
      inlineButtonBackground: "transparent",
      inlineButtonForeground: "var(--sl-color-gray-2)",
      inlineButtonBorder: "transparent",
    },
  },
});
