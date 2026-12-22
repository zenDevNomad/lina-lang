#!/usr/bin/env node
// Generates the reference pages of the site from the repository:
//
//   docs/reference/stdlib.md  →  src/content/docs/reference/stdlib/*.md
//                           →  src/generated/functions.json (browser index)
//   docs/error-codes.md       →  src/content/docs/reference/error-codes.md (links as doc-links.mjs maps them)
//   CHANGELOG.md              →  src/content/docs/reference/changelog.md
//   dataFormatsDescriptor()   →  src/generated/formats.json
//
// docs/reference/stdlib.md is itself generated from the builtin registry
// (`cargo run -p xtask -- stdlib-docs`). Each function's example is
// rewritten as a complete Lina script, run with the `lina` binary, and
// shown with its output; examples that do not run, or whose result depends
// on the clock or randomness, are shown without output or left out.
//
// The hand-written pages in stdlib/ add to that: a longer description, a
// table of the parameters and several examples per function, and the types
// of a module. stdlib/README.md describes their format.
//
//   node scripts/gen-reference.mjs                      write the pages
//   node scripts/gen-reference.mjs --check              fail when a page is out of date
//   node scripts/gen-reference.mjs --only lina-core-strings
//                                                       write only that module's page
//
// LINA_BIN names the binary (default: `lina` on PATH).

import { execFileSync } from "node:child_process";
import { slug as headingId } from "github-slugger";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { siteLink } from "./doc-links.mjs";
import { codeBlocks, examplesOf, projectFor } from "./examples-lib.mjs";
import { workspace } from "../src/lib/workspace.mjs";
import { forbidden } from "./terms.mjs";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(site, "..");
const docs = join(site, "src", "content", "docs");
const bin = process.env.LINA_BIN || "lina";
const check = process.argv.includes("--check");
const onlyIndex = process.argv.indexOf("--only");
const only = onlyIndex > 0 ? process.argv[onlyIndex + 1] : null;

// The modules a script sees without an import, in lookup order.
const PRELUDE = [
  "lina::Core",
  "lina::Prelude",
  "lina::core::Arrays",
  "lina::core::Strings",
  "lina::core::Objects",
  "lina::core::Numbers",
  "lina::core::Dates",
  "lina::util::Coercions",
  "lina::core::Binaries",
];

const excluded = { sentences: 0, examples: [], changelog: 0 };

/** Drops the sentences that name a forbidden term (see terms.mjs). */
function scrub(text) {
  const sentences = text.split(/(?<=[.!?:])\s+(?=[A-Z`(*])/);
  const kept = sentences.filter((sentence) => {
    const drop = forbidden(sentence);
    if (drop) excluded.sentences++;
    return !drop;
  });
  // Sentences that lost their opening words start with a capital again.
  return kept
    .join(" ")
    .trim()
    .replace(/(^|[.!?]\s+)([a-z])/g, (_, before, letter) => `${before}${letter.toUpperCase()}`);
}

function lina(args, cwd) {
  try {
    return { ok: true, out: execFileSync(bin, args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 30_000 }) };
  } catch (error) {
    if (error.code === "ENOENT") {
      console.error(`cannot run \`${bin}\`: set LINA_BIN to the lina binary`);
      process.exit(2);
    }
    return { ok: false, out: `${error.stdout ?? ""}${error.stderr ?? ""}` };
  }
}

// ---------------------------------------------------------------------------
// Standard library

function parseStdlib(text) {
  const modules = [];
  let module = null;
  let fn = null;
  let inSignature = false;
  for (const line of text.split("\n")) {
    let match;
    if ((match = /^## `([^`]+)`$/.exec(line))) {
      module = { name: match[1], functions: [] };
      modules.push(module);
      fn = null;
    } else if (module && (match = /^### `([^`]+)`$/.exec(line))) {
      fn = { name: match[1], signature: [], doc: [], example: null, result: null, facts: null };
      module.functions.push(fn);
    } else if (fn && line.startsWith("```")) {
      inSignature = !inSignature;
    } else if (fn && inSignature) {
      fn.signature.push(line);
    } else if (fn && (match = /^Example: `(.+?)`(?: gives `(.+)`)?\.$/.exec(line))) {
      fn.example = match[1];
      fn.result = match[2] ?? null;
    } else if (fn && (match = /^Null first argument: (.+?)\. Effects: (.+?)\. Streams: (.+?)\.$/.exec(line))) {
      fn.facts = { nulls: match[1], effects: match[2], streams: match[3] };
    } else if (fn && line === "Kind: constant.") {
      fn.constant = true;
    } else if (fn && line.trim()) {
      fn.doc.push(line);
    }
  }
  return modules;
}

const slug = (module) => module.replace(/::/g, "-").toLowerCase();
const short = (module) => module.split("::").pop();

/** The example as a complete Lina script, or null when it cannot be written. */
function exampleScript(module, fn, names) {
  const code = fn.example;
  // `Strings::camelize(x)` calls a function of another module: import the
  // module under its short name and call `Strings.camelize(x)`.
  const qualified = new Set([...code.matchAll(/\b([A-Z]\w*)::\w/g)].map((m) => m[1]));
  // `Test.assertEquals(…)` in the examples of a module that names itself.
  for (const m of code.matchAll(/\b([A-Z]\w*)\.\w+\(/g)) {
    if (m[1] === short(module.name)) qualified.add(m[1]);
  }
  const imports = [];
  let body = code;
  for (const name of qualified) {
    const full = names.moduleByShort.get(name);
    if (!full) return null;
    body = body.replace(new RegExp(`\\b${name}::(?=\\w)`, "g"), `${name}.`);
    // Modules of the prelude need no import: call their functions unqualified
    // unless lina::Core or lina::Prelude has a function of the same name.
    const called = [...body.matchAll(new RegExp(`\\b${name}\\.(\\w+)`, "g"))].map((m) => m[1]);
    if (PRELUDE.includes(full) && !called.some((f) => names.shadowing.has(f) && full !== "lina::Core")) {
      body = body.replace(new RegExp(`\\b${name}\\.(?=\\w)`, "g"), "");
    } else {
      imports.push(`import ${name} from "${full}"`);
    }
  }
  const script = (imports.length ? [...imports, "---", body] : [body]).join("\n").trim();
  if (forbidden(script)) return null;
  return script;
}

// ---------------------------------------------------------------------------
// Hand-written additions (stdlib/*.md)

/** The top-level parameter names of each overload of a signature. */
function parameterNames(signature) {
  const names = new Set();
  for (const line of signature) {
    const open = line.indexOf("(");
    if (open < 0) continue;
    let depth = 0;
    let part = "";
    const parts = [];
    const rest = line.slice(open + 1);
    for (const [i, char] of [...rest].entries()) {
      // The `>` of a function type's `->` closes nothing, and the `<` of a
      // bound such as `T <: Object` opens nothing.
      const closes = char === ")" || char === "}" || char === "]" || (char === ">" && rest[i - 1] !== "-");
      const opens = char === "(" || char === "{" || char === "[" || (char === "<" && rest[i + 1] !== ":");
      if (opens) depth++;
      if (closes && depth === 0) {
        parts.push(part);
        break;
      }
      if (closes) depth--;
      if (char === "," && depth === 0) {
        parts.push(part);
        part = "";
      } else {
        part += char;
      }
    }
    for (const p of parts) {
      const match = /^\s*(\w+)\??\s*:/.exec(p);
      if (match) names.add(match[1]);
    }
  }
  return names;
}

/**
 * Reads stdlib/*.md. Each file names its module in the front matter and
 * may hold an introduction, a `# Types` section and a `# Functions`
 * section with one `## \`name\`` entry per function; a module may be
 * spread over several files.
 */
function readSupplements() {
  const dir = join(site, "stdlib");
  const modules = new Map();
  const problems = [];
  if (!existsSync(dir)) return { modules, problems };
  for (const name of readdirSync(dir).sort()) {
    if (!name.endsWith(".md") || name === "README.md") continue;
    const path = join(dir, name);
    const text = readFileSync(path, "utf8");
    const front = /^---\nmodule: *(\S+)\n---\n/.exec(text);
    if (!front) {
      problems.push(`stdlib/${name}: front matter must be \`---\\nmodule: lina::...\\n---\``);
      continue;
    }
    const module = modules.get(front[1]) ?? { intro: [], types: [], functions: new Map(), files: [] };
    modules.set(front[1], module);
    module.files.push(name);
    let section = "intro";
    let fn = null;
    let part = "description";
    let inFence = false;
    for (const line of text.slice(front[0].length).split("\n")) {
      if (/^(```|~~~)/.test(line)) inFence = !inFence;
      let match;
      if (!inFence && /^# Types\s*$/.test(line)) {
        section = "types";
        continue;
      }
      if (!inFence && /^# Functions\s*$/.test(line)) {
        section = "functions";
        continue;
      }
      if (!inFence && section === "functions" && (match = /^## `([^`]+)`\s*$/.exec(line))) {
        if (module.functions.has(match[1])) problems.push(`stdlib/${name}: ${match[1]} is described twice`);
        fn = { description: [], parameters: [], examples: [], file: name };
        module.functions.set(match[1], fn);
        part = "description";
        continue;
      }
      if (!inFence && fn && /^### Parameters\s*$/.test(line)) {
        part = "parameters";
        continue;
      }
      if (!inFence && fn && /^### Examples?\s*$/.test(line)) {
        part = "examples";
        continue;
      }
      if (section === "intro") module.intro.push(line);
      else if (section === "types") module.types.push(line);
      else if (fn) fn[part].push(line);
    }
  }
  return { modules, problems };
}

/** The parameter names of a `| Name | Description |` table. */
function tableNames(lines) {
  return lines
    .map((line) => /^\|\s*`(\w+)`/.exec(line)?.[1])
    .filter(Boolean);
}

/**
 * The examples section with every example made runnable: the fences of
 * one example get the same `test` id, outputs and inputs a title. An
 * example starts at its first input or extra file (`file="lib.lina"`) or
 * at its script; its output, error or warning follows the script. A script fenced as `lina norun` is shown
 * but not run.
 */
function annotateExamples(lines, fnName) {
  const out = [];
  let count = 0;
  let current = null; // { id, hasScript, run }
  const start = (run) => {
    count++;
    current = { id: `${fnName}-${count}`, hasScript: false, run };
  };
  let inFence = false;
  for (const line of lines) {
    const open = !inFence && /^```(\w*)(.*)$/.exec(line);
    if (!open) {
      if (/^```/.test(line)) inFence = false;
      out.push(line);
      continue;
    }
    inFence = true;
    const lang = open[1];
    let meta = open[2].trim();
    // A hand-written id would clash with the generated ones.
    meta = meta.replace(/\btest="[^"]*"\s*/, "").trim();
    const role =
      /\b(output|error|warning)\b/.exec(meta)?.[1] ??
      (/\binput\b/.test(meta) || /\bfile="/.test(meta) ? "input" : lang === "lina" ? "script" : null);
    if (role === null) {
      out.push(line);
      continue;
    }
    if (role === "input" && (!current || current.hasScript)) start(true);
    if (role === "script") {
      if (!current || current.hasScript) start(!/\bnorun\b/.test(meta));
      else if (/\bnorun\b/.test(meta)) current.run = false;
      current.hasScript = true;
      meta = meta.replace(/\bnorun\b/, "").trim();
    }
    if (!current) start(true);
    if (role === "output" && !/\btitle=/.test(meta)) meta = `${meta} title="Output"`;
    if (role === "input" && !/\btitle=/.test(meta) && !/\bfile="/.test(meta)) {
      const name = /\binput="(\w+)"/.exec(meta)?.[1] ?? "payload";
      meta = `${meta} title="${name}.${lang === "text" ? "txt" : lang}"`;
    }
    if (current.run) meta = `test="${current.id}" ${meta}`;
    else meta = meta.replace(/\b(input(="\w+")?|output)\b/, "").trim();
    out.push(`\`\`\`${lang}${meta ? ` ${meta.trim()}` : ""}`);
  }
  return out;
}

const trimLines = (lines) => lines.join("\n").replace(/^\n+|\n+$/g, "");

function fence(lang, meta, code) {
  const ticks = code.includes("```") ? "````" : "```";
  return `${ticks}${lang}${meta ? ` ${meta}` : ""}\n${code}\n${ticks}`;
}

function generateStdlib() {
  const modules = parseStdlib(readFileSync(join(repo, "docs", "reference", "stdlib.md"), "utf8"));
  const names = {
    moduleByShort: new Map(modules.map((module) => [short(module.name), module.name])),
    // Names of lina::Core and lina::Prelude, which win over the other prelude modules.
    shadowing: new Set(
      modules.filter((m) => m.name === "lina::Core" || m.name === "lina::Prelude").flatMap((m) => m.functions.map((f) => f.name)),
    ),
  };
  const { modules: supplements, problems } = readSupplements();
  for (const [name, supplement] of supplements) {
    const module = modules.find((m) => m.name === name);
    if (!module) {
      problems.push(`stdlib/${supplement.files.join(", ")}: no module ${name}`);
      continue;
    }
    for (const [fnName, extra] of supplement.functions) {
      const fn = module.functions.find((f) => f.name === fnName);
      if (!fn) {
        problems.push(`stdlib/${extra.file}: ${name} has no function ${fnName}`);
        continue;
      }
      if (extra.parameters.some((line) => line.trim())) {
        const listed = tableNames(extra.parameters);
        const declared = parameterNames(fn.signature);
        for (const p of listed) if (!declared.has(p)) problems.push(`stdlib/${extra.file}: ${fnName} has no parameter ${p}`);
        for (const p of declared) if (!listed.includes(p)) problems.push(`stdlib/${extra.file}: the parameters of ${fnName} lack ${p}`);
      }
    }
  }
  // With --only, problems in other modules' files are theirs to fix.
  const relevant = only
    ? problems.filter((problem) => {
        const file = /^stdlib\/([^:, ]+)/.exec(problem)?.[1];
        const owner = [...supplements].find(([, s]) => s.files.includes(file))?.[0];
        return !owner || slug(owner) === only;
      })
    : problems;
  if (relevant.length) {
    console.error(relevant.join("\n"));
    process.exit(1);
  }
  const work = mkdtempSync(join(tmpdir(), "lina-stdlib-"));
  const pages = new Map();
  const catalogue = [];
  try {
    const rows = [];
    for (const [index, module] of modules.entries()) {
      const isCore = module.name === "lina::Core";
      const inPrelude = PRELUDE.includes(module.name);
      const out = [];
      out.push("---");
      out.push(`title: "${module.name}"`);
      const functionCount = module.functions.filter((f) => !f.constant).length;
      const constantCount = module.functions.length - functionCount;
      const count =
        `${functionCount} function${functionCount === 1 ? "" : "s"}` +
        (constantCount ? ` and ${constantCount} constant${constantCount === 1 ? "" : "s"}` : "");
      out.push(`description: "Reference of the ${count} of the Lina standard library module ${module.name}."`);
      out.push(`sidebar:\n  order: ${index + 1}`);
      // The functions only: their Parameters and Examples headings would crowd the list.
      out.push("tableOfContents:\n  maxHeadingLevel: 2");
      out.push("editUrl: false");
      out.push("---");
      out.push("");
      let intro;
      if (isCore) {
        intro = "These functions are available in every script without an import.";
      } else if (inPrelude) {
        intro = `These functions are available in every script without an import. If a name is ambiguous, import the module and qualify the call: \`import ${short(module.name)} from "${module.name}"\`, then \`${short(module.name)}.name(…)\`.`;
      } else {
        intro = `Import the module under a name of your choice and call its functions through that name, as in \`${short(module.name)}.name(…)\`:\n\n${fence("lina", "", `import ${short(module.name)} from "${module.name}"`)}`;
      }
      out.push(intro);
      out.push("");
      const supplement = supplements.get(module.name);
      if (supplement && trimLines(supplement.intro)) out.push(trimLines(supplement.intro), "");
      out.push(`${count}. Every example on this page runs as shown; its output is what the \`lina\` command printed.`);
      for (const fn of module.functions) {
        out.push("");
        // Operator-only headings otherwise get empty or numbered anchors.
        const operators = { "++": "Concatenate", "--": "Remove", "<<": "Append", ">>": "Prepend" };
        const label = Object.hasOwn(operators, fn.name) ? operators[fn.name] : null;
        out.push(label ? `## ${label} (\`${fn.name}\`)` : `## ${fn.name}`);
        const start = out.length;
        out.push("");
        const signature = fn.signature.join("\n");
        if (!forbidden(signature)) out.push(fence("text", "", signature), "");
        const extra = supplement?.functions.get(fn.name);
        const description = extra && trimLines(extra.description);
        const doc = description || scrub(fn.doc.join(" "));
        if (doc) out.push(doc, "");
        if (extra && trimLines(extra.parameters)) out.push("### Parameters", "", trimLines(extra.parameters), "");
        if (extra && trimLines(extra.examples)) {
          out.push("### Examples", "", trimLines(annotateExamples(extra.examples, fn.name)), "");
        } else if (fn.example) {
          const script = exampleScript(module, fn, names);
          const effectful = fn.facts && /clock|random/.test(fn.facts.effects);
          if (!script) {
            excluded.examples.push(`${module.name}.${fn.name}`);
          } else {
            // Named as the example runner names it, for functions that report
            // their source location.
            const runOnce = () => {
              mkdirSync(join(work, "run"), { recursive: true });
              writeFileSync(join(work, "run", "script.lina"), `${script}\n`);
              const result = lina(["run", "-f", "script.lina"], join(work, "run"));
              return result.ok && !forbidden(result.out) ? result.out.replace(/\s+$/, "") : null;
            };
            let output = runOnce();
            // A function that reads the clock or draws random numbers can still
            // have an example whose result never changes, such as `random() < 1`;
            // keep the output when it is a Boolean and three runs agree.
            if (output !== null && effectful && (!/^(true|false)$/.test(output) || runOnce() !== output || runOnce() !== output)) {
              output = null;
            }
            if (output !== null) {
              const id = `${fn.name}`;
              out.push("Example:", "", fence("lina", `test="${id}"`, script), "", fence("json", `test="${id}" title="Output" output`, output), "");
            } else if (effectful) {
              out.push("Example (the result depends on the clock or on chance):", "", fence("lina", "", script), "");
            } else {
              excluded.examples.push(`${module.name}.${fn.name}`);
            }
          }
        }
        // Reuse the exact script, files and result printed on the module page.
        const section = out.slice(start).join("\n");
        const samples = [...examplesOf(section, fn.name).values()].filter((item) => !item.error);
        const sample = samples.find(projectFor) ?? samples[0];
        const project = sample && projectFor(sample);
        const firstScript = codeBlocks(section).find((block) => block.lang === "lina" && !block.meta.file);
        catalogue.push({
          name: fn.name,
          module: module.name,
          page: slug(module.name),
          anchor: headingId(label ? `${label} (${fn.name})` : fn.name),
          constant: fn.constant,
          prelude: inPrelude,
          signature,
          description: doc.split(/\n\s*\n/)[0].replace(/\s+/g, " ").trim(),
          example: project ?? (firstScript && workspace(firstScript.code)),
          cliOnly: !project || undefined,
          output: sample?.output?.code,
          facts: fn.facts,
        });
        if (fn.facts) {
          out.push(
            `**Null first argument:** ${fn.facts.nulls} · **Effects:** ${fn.facts.effects} · **Streams:** ${fn.facts.streams.replace(/\(`[^`]*`\)/, "").trim()}`,
          );
        }
      }
      // Type entries are `## \`Name\`` in the source and sit under the page's Types heading.
      if (supplement && trimLines(supplement.types)) {
        out.push("", "## Types", "", trimLines(supplement.types.map((line) => line.replace(/^## /, "### "))));
      }
      pages.set(`reference/stdlib/${slug(module.name)}.md`, `${out.join("\n").replace(/\n{3,}/g, "\n\n").trim()}\n`);
      const access = isCore || inPrelude ? "without an import" : `\`import ${short(module.name)} from "${module.name}"\``;
      rows.push(`| [\`${module.name}\`](/lina/reference/stdlib/${slug(module.name)}/) | ${functionCount} | ${access} |`);
    }
    const total = modules.reduce((sum, module) => sum + module.functions.filter((f) => !f.constant).length, 0);
    const index = [
      "---",
      "title: Standard library",
      "description: The modules and functions of the Lina standard library, each with a runnable example.",
      "sidebar:\n  label: Overview\n  order: 0",
      "editUrl: false",
      "---",
      "",
      `The standard library has ${total} functions in ${modules.length} modules. \`lina::Core\` and the common modules are available in every script without an import; the others are imported by name:`,
      "",
      fence("lina", 'test="import"', 'import Tree from "lina::util::Tree"\n---\nTree.nodeExists({ order: { id: 7 } }, (value, path) -> value == 7)'),
      "",
      fence("json", 'test="import" title="Output" output', "OUTPUT"),
      "",
      "Function names in the module pages are listed alphabetically. Each entry shows the signatures (one line per overload), a description, an example with its output, and three facts:",
      "",
      "- **Null first argument**: what the function does when its first argument is `null` (propagates it, accepts it, or fails).",
      "- **Effects**: `none` for a pure function; otherwise what it reads or changes, such as the clock or the host's log.",
      "- **Streams**: whether the function can run record by record on a streamed input (see [Streaming](/lina/guide/streaming/)).",
      "",
      "| Module | Functions | Use |",
      "| --- | ---: | --- |",
      ...rows,
      "",
    ].join("\n");
    pages.set("reference/stdlib/index.md", index);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  return { pages, catalogue };
}

// ---------------------------------------------------------------------------
// Error codes

function generateErrorCodes() {
  const text = readFileSync(join(repo, "docs", "error-codes.md"), "utf8");
  const out = [
    "---",
    "title: Error codes",
    "description: Every error Lina reports has a stable code. This page lists them all with their meaning.",
    "editUrl: false",
    "---",
    "",
  ];
  for (const line of text.split("\n").slice(1)) {
    if (/^`cargo run/.test(line)) continue;
    const row = /^\| `(L[A-Z]\d{3})` \|/.exec(line);
    if (line.startsWith("|")) {
      const cells = line.split(/(?<!\\)\|/).slice(1, -1).map((cell) => scrub(cell.trim()));
      if (row && !cells[cells.length - 1]) continue;
      if (row) cells[0] = `<code id="${row[1].toLowerCase()}">${row[1]}</code>`;
      out.push(`|${cells.map((cell) => ` ${cell} `).join("|")}|`);
    } else if (line.startsWith("#")) {
      out.push(line);
    } else {
      out.push(scrub(line));
    }
  }
  const page = out
    .join("\n")
    .replace(/\[([^\]]*)\]\(([^)\s]+)\)/g, (_, text, url) => siteLink(text, url, join(repo, "docs"), "docs/error-codes.md"))
    .replace(/\n{3,}/g, "\n\n");
  return `${page.trim()}\n`;
}

// ---------------------------------------------------------------------------
// Changelog

function generateChangelog() {
  const text = readFileSync(join(repo, "CHANGELOG.md"), "utf8");
  const out = [
    "---",
    "title: Changelog",
    "description: Release notes and upgrade instructions for each version of Lina.",
    "tableOfContents:",
    "  maxHeadingLevel: 2",
    "editUrl: false",
    "---",
    "",
    "[Installation guide](/lina/getting-started/installation/) · [Version policy](/lina/reference/stability/)",
    "",
  ];
  const link = (line) =>
    line.replace(/\[([^\]]*)\]\(((?:docs|crates|bindings|editors|playground)\/[^)]*)\)/g,
      (_, label, path) => siteLink(label, path, repo, "CHANGELOG.md"));
  // The site has its own introduction. Keep every release and subsection.
  const releases = text.slice(text.search(/^## /m));
  for (const line of releases.split("\n")) {
    if (/^#{2,3} /.test(line)) {
      out.push("", line, "");
    } else if (/^- /.test(line)) {
      if (forbidden(line)) {
        excluded.changelog++;
        continue;
      }
      out.push(link(line));
    } else if (line.trim()) {
      if (forbidden(line)) {
        excluded.changelog++;
        continue;
      }
      out.push("", link(line), "");
    }
  }
  // Drop section headings left without entries.
  const page = out.join("\n").replace(/\n{3,}/g, "\n\n");
  const cleaned = page.replace(/^### [^\n]+\n\n(?=#|$)/gm, "");
  return `${cleaned.trim()}\n`;
}

// ---------------------------------------------------------------------------
// Formats

function generateFormats(work) {
  const file = join(work, "formats.lina");
  writeFileSync(
    file,
    'import Runtime from "lina::Runtime"\noutput application/json\n---\nRuntime.dataFormatsDescriptor() map ((format) -> {\n  name: format.name,\n  mimeType: format.defaultMimeType,\n  acceptedMimeTypes: format.acceptedMimeTypes,\n  extensions: format.extensions,\n  binary: format.binary,\n  defaultEncoding: format.defaultEncoding,\n  readerProperties: format.readerProperties map ((p) -> { name: p.name, possibleValues: p.possibleValues }),\n  writerProperties: format.writerProperties map ((p) -> { name: p.name, possibleValues: p.possibleValues })\n})\n',
  );
  const result = lina(["run", "-f", file], work);
  if (!result.ok) throw new Error(`dataFormatsDescriptor failed:\n${result.out}`);
  return `${JSON.stringify(JSON.parse(result.out), null, 2)}\n`;
}

// The format page that documents each format.
const FORMAT_PAGES = {
  json: "json",
  xml: "xml",
  csv: "csv",
  yaml: "yaml",
  text: "text",
  binary: "binary",
  urlencoded: "url-encoded",
  multipart: "multipart",
  properties: "properties",
  ndjson: "ndjson",
  excel: "excel",
  flatfile: "flat-files",
  avro: "avro",
  protobuf: "protobuf",
  lina: "lina-literals",
};

function checkFormatPages(formatsJson) {
  const problems = [];
  for (const format of JSON.parse(formatsJson)) {
    const page = FORMAT_PAGES[format.name];
    if (!page) {
      problems.push(`format ${format.name} has no page in FORMAT_PAGES`);
      continue;
    }
    const path = join(docs, "formats", `${page}.md`);
    if (!existsSync(path)) {
      problems.push(`formats/${page}.md is missing`);
      continue;
    }
    const text = readFileSync(path, "utf8");
    for (const property of [...format.readerProperties, ...format.writerProperties]) {
      if (!text.includes(property.name)) problems.push(`formats/${page}.md does not document the property ${property.name}`);
    }
  }
  return problems;
}

// ---------------------------------------------------------------------------

const work = mkdtempSync(join(tmpdir(), "lina-reference-"));
let files;
try {
  // The index example: computed here so its output is the binary's.
  const { pages, catalogue } = generateStdlib();
  const indexPath = "reference/stdlib/index.md";
  const importExample = join(work, "import.lina");
  writeFileSync(importExample, 'import Tree from "lina::util::Tree"\n---\nTree.nodeExists({ order: { id: 7 } }, (value, path) -> value == 7)\n');
  const importResult = lina(["run", "-f", importExample], work);
  if (!importResult.ok) throw new Error(`the stdlib index example fails:\n${importResult.out}`);
  pages.set(
    indexPath,
    pages.get(indexPath).replace("\nOUTPUT\n", `\n${importResult.out.trim()}\n`),
  );
  files = new Map([...pages].map(([path, text]) => [join(docs, path), text]));
  files.set(join(docs, "reference", "error-codes.md"), generateErrorCodes());
  files.set(join(docs, "reference", "changelog.md"), generateChangelog());
  files.set(join(site, "src", "generated", "functions.json"), `[\n${catalogue.map((entry) => JSON.stringify(entry)).join(",\n")}\n]\n`);
  files.set(join(site, "src", "generated", "formats.json"), generateFormats(work));
} finally {
  rmSync(work, { recursive: true, force: true });
}

// Every generated page says where it comes from, right after its front matter.
for (const [path, text] of files) {
  if (!path.endsWith(".md")) continue;
  const source = path.includes("stdlib") ? "docs/reference/stdlib.md" : path.endsWith("error-codes.md") ? "docs/error-codes.md" : "CHANGELOG.md";
  const end = text.indexOf("\n---\n", 4) + 5;
  files.set(
    path,
    `${text.slice(0, end)}\n<!-- Generated by website/scripts/gen-reference.mjs from ${source}; do not edit. Run \`npm run generate\`. -->\n${text.slice(end)}`,
  );
}

for (const [path, text] of files) {
  if (forbidden(text)) {
    console.error(`${relative(site, path)} would name a forbidden term; fix the generator`);
    process.exit(1);
  }
}

const stdlibDir = join(docs, "reference", "stdlib");
const stale = existsSync(stdlibDir)
  ? readdirSync(stdlibDir)
      .map((name) => join(stdlibDir, name))
      .filter((path) => !files.has(path))
  : [];

if (check) {
  const outdated = [...files]
    .filter(([path, text]) => !existsSync(path) || readFileSync(path, "utf8") !== text)
    .map(([path]) => relative(site, path));
  outdated.push(...stale.map((path) => `${relative(site, path)} (stale)`));
  const formatProblems = checkFormatPages(files.get(join(site, "src", "generated", "formats.json")));
  if (outdated.length || formatProblems.length) {
    if (outdated.length) console.error(`out of date: ${outdated.join(", ")}\nrun \`npm run generate\``);
    if (formatProblems.length) console.error(formatProblems.join("\n"));
    process.exit(1);
  }
  console.log(`reference: ${files.size} generated files up to date`);
} else if (only) {
  const path = join(stdlibDir, `${only}.md`);
  if (!files.has(path)) {
    console.error(`no stdlib page ${only}`);
    process.exit(1);
  }
  writeFileSync(path, files.get(path));
  console.log(`reference: wrote ${relative(site, path)}`);
} else {
  for (const path of stale) rmSync(path);
  for (const [path, text] of files) {
    mkdirSync(dirname(path), { recursive: true });
    if (!existsSync(path) || readFileSync(path, "utf8") !== text) writeFileSync(path, text);
  }
  console.log(`reference: wrote ${files.size} files`);
  console.log(
    `left out: ${excluded.sentences} sentences naming a forbidden term; ${excluded.changelog} changelog entries; examples without a verified output: ${excluded.examples.length ? excluded.examples.join(", ") : "none"}`,
  );
  for (const problem of checkFormatPages(files.get(join(site, "src", "generated", "formats.json")))) console.warn(`note: ${problem}`);
}
