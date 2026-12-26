#!/usr/bin/env node
// Generates the specification pages of the site from docs/spec:
//
//   docs/spec/README.md   →  src/content/docs/reference/spec/index.md
//   docs/spec/<chapter>.md →  src/content/docs/reference/spec/<chapter>.md
//
// The text is copied unchanged, apart from:
//
// - the `# …` title becomes the page title in the front matter;
// - the `<a id="…"></a>` section keys at the end of a heading move to their
//   own line before it, so that links to `#<key>` keep working;
// - links between chapters become `/lina/reference/spec/<chapter>/#<key>`,
//   and links to other documents become the matching page of the site, or
//   the file on GitHub (doc-links.mjs);
// - examples marked as tests become runnable examples (see below).
//
// Tested examples. A line `<!-- test -->` before an example makes
// `npm run test:examples` run it. The example is the code blocks from the
// marker up to and including its output block; text between the blocks is
// allowed. The roles of the blocks:
//
//   ```lina                  the script (the first `lina` block without a role)
//   ```lina file="util.lina"  another file next to the script
//   ```json                  before the script: an input, `payload` (or say `input="name"`)
//   ```json                  after the script: the expected output; this ends the example
//
// A block keeps any role or option it already has (`input`, `file`, `output`,
// `title`, `cmd`, `args`). A JSON output is compared ignoring the whitespace
// outside strings, so it may be written compactly; other outputs must match
// exactly. The example's id is `<page>-<n>`.
//
//   node scripts/gen-spec.mjs            write the pages
//   node scripts/gen-spec.mjs --check    fail when a page is out of date
//
// The output depends only on docs/spec, so running it twice changes nothing.

import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { siteLink } from "./doc-links.mjs";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(site, "..");
const source = join(repo, "docs", "spec");
const target = join(site, "src", "content", "docs", "reference", "spec");
const check = process.argv.includes("--check");

// The pages, in sidebar order. `title` overrides the `# …` heading.
const CHAPTERS = [
  {
    file: "README.md",
    page: "index",
    title: "Specification",
    label: "Overview",
    description: "The normative specification of the Lina language: scope, conformance, versioning and the stable section keys.",
  },
  {
    file: "lexical.md",
    page: "lexical",
    description: "How Lina source text is split into tokens: whitespace and line breaks, comments, identifiers, keywords, literals and operators.",
  },
  {
    file: "syntax.md",
    page: "syntax",
    description: "The grammar of Lina: the header and its directives, the expression grammar, precedence, selectors, patterns and type expressions.",
  },
  {
    file: "static.md",
    page: "static",
    description: "What is decided before a Lina script runs: language levels, modules and name resolution, the type language and the type checker.",
  },
  {
    file: "dynamic.md",
    page: "dynamic",
    description: "What a compiled Lina script computes: evaluation order, values, null, equality, ordering, numbers, coercions, strings, temporal values, limits and runtime errors.",
  },
  {
    file: "formats.md",
    page: "formats",
    description: "How Lina reads bytes into values and writes values as bytes: format selection, reader and writer properties, and the mapping of every format.",
  },
  {
    file: "errors.md",
    page: "errors",
    description: "How Lina reports problems: error code families, the shape of diagnostics, exit codes and the code catalogue.",
  },
];

const byFile = new Map(CHAPTERS.map((chapter) => [chapter.file, chapter]));

const yaml = (text) => JSON.stringify(text);

/** The link `[text](url)` as it appears on the site: within a chapter, a section link stays a bare `#key`. */
function rewriteLink(text, url, chapter, where) {
  const [path, anchor] = url.split("#", 2);
  if (byFile.get(path) === chapter && anchor !== undefined) return `[${text}](#${anchor})`;
  return siteLink(text, url, source, where);
}

const FENCE = /^(`{3,}|~{3,})\s*([\w+-]*)\s*(.*)$/;
const ROLES = ["input", "file", "output", "error", "warning"];

/** Turns the examples marked with `<!-- test -->` into the site's `test="…"` form. Marker lines become null. */
function markTests(lines, chapter) {
  const result = [...lines];
  let count = 0;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].trim() !== "<!-- test -->") continue;
    const where = `docs/spec/${chapter.file}:${i + 1}`;
    const id = `${chapter.page === "index" ? "spec" : chapter.page}-${++count}`;
    result[i] = null;
    let script = false;
    let done = false;
    for (let j = i + 1; j < lines.length && !done; j++) {
      if (/^#{1,6}\s/.test(lines[j]) || lines[j].trim() === "<!-- test -->") break;
      const open = FENCE.exec(lines[j]);
      if (!open) continue;
      const [, fence, lang, meta] = open;
      const has = (key) => new RegExp(`(^|\\s)${key}(=|\\s|$)`).test(meta);
      let extra = "";
      if (ROLES.some(has)) {
        if (has("output")) done = true;
      } else if (lang === "lina" && !script) {
        script = true;
      } else if (!script) {
        extra = " input";
      } else {
        extra = `${has("title") ? "" : ' title="Output"'} output${lang === "json" ? " loose" : ""}`;
        done = true;
      }
      result[j] = `${fence}${lang}${meta ? ` ${meta}` : ""} test="${id}"${extra}`;
      // Skip the block's body.
      const close = new RegExp(`^${fence[0] === "`" ? "`" : "~"}{${fence.length},}\\s*$`);
      for (j++; j < lines.length && !close.test(lines[j]); j++);
    }
    if (!script || !done) throw new Error(`${where}: a test example needs a lina script and an output block`);
  }
  return result;
}

function render(chapter) {
  const lines = markTests(readFileSync(join(source, chapter.file), "utf8").replace(/\r\n/g, "\n").split("\n"), chapter);
  const out = [];
  let title = null;
  let fence = null;
  lines.forEach((line, index) => {
    if (line === null) return;
    const where = `docs/spec/${chapter.file}:${index + 1}`;
    const open = /^\s*(`{3,}|~{3,})/.exec(line);
    if (fence) {
      if (open && open[1][0] === fence[0] && open[1].length >= fence.length && line.trim() === open[1]) fence = null;
      out.push(line);
      return;
    }
    if (open) {
      fence = open[1];
      out.push(line);
      return;
    }
    line = line.replace(/\[([^\]]*)\]\(([^)\s]+)\)/g, (_, text, url) => rewriteLink(text, url, chapter, where));
    const heading = /^(#{1,6})\s+(.*?)\s*((?:<a id="[^"]+"><\/a>\s*)*)$/.exec(line);
    if (!heading) {
      out.push(line);
      return;
    }
    const [, hashes, text, anchors] = heading;
    const keys = anchors.match(/<a id="[^"]+"><\/a>/g) ?? [];
    if (hashes.length === 1) {
      if (title !== null) throw new Error(`${where}: a second title`);
      title = text;
      // The page title is the heading; the blank line after it stays.
      if (keys.length) out.push("", keys.join(""));
      return;
    }
    if (keys.length) out.push(keys.join(""), "");
    out.push(`${hashes} ${text}`);
  });
  if (title === null) throw new Error(`docs/spec/${chapter.file}: no title`);
  const body = out.join("\n").replace(/^\n+/, "").replace(/\n{3,}/g, "\n\n").replace(/\n*$/, "\n");
  const front = [
    "---",
    `title: ${yaml(chapter.title ?? title)}`,
    `description: ${yaml(chapter.description)}`,
    "editUrl: false",
    "sidebar:",
    `  order: ${CHAPTERS.indexOf(chapter)}`,
    ...(chapter.label ? [`  label: ${yaml(chapter.label)}`] : []),
    "---",
    "",
    `<!-- Generated by website/scripts/gen-spec.mjs from docs/spec/${chapter.file}; do not edit. Run \`npm run gen:spec\`. -->`,
    "",
    "",
  ];
  return front.join("\n") + body;
}

const missing = readdirSync(source).filter((name) => name.endsWith(".md") && !byFile.has(name));
if (missing.length) {
  console.error(`docs/spec has chapters gen-spec.mjs does not know: ${missing.join(", ")}; add them to CHAPTERS`);
  process.exit(1);
}

const files = new Map(CHAPTERS.map((chapter) => [join(target, `${chapter.page}.md`), render(chapter)]));
const stale = readdirSync(target)
  .map((name) => join(target, name))
  .filter((path) => !files.has(path));

if (check) {
  const outdated = [...files]
    .filter(([path, text]) => !existsSync(path) || readFileSync(path, "utf8") !== text)
    .map(([path]) => relative(site, path));
  outdated.push(...stale.map((path) => `${relative(site, path)} (stale)`));
  if (outdated.length) {
    console.error(`out of date: ${outdated.join(", ")}\nrun \`npm run gen:spec\``);
    process.exit(1);
  }
  console.log(`spec: ${files.size} generated pages up to date`);
} else {
  for (const path of stale) rmSync(path);
  let written = 0;
  for (const [path, text] of files) {
    if (!existsSync(path) || readFileSync(path, "utf8") !== text) {
      writeFileSync(path, text);
      written++;
    }
  }
  console.log(`spec: ${files.size} pages, ${written} written`);
}
