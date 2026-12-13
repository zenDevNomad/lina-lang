// Finds the runnable examples of a Markdown page.
//
// A code block takes part in an example when its meta string has
// `test="<id>"`. All blocks of a page with the same id form one example:
//
//   ```lina test="orders" title="report.lina"     the script (exactly one)
//   ```json test="orders" input="payload"          an input; `input` alone means payload
//   ```text test="mp" input crlf                    an input whose lines end with CRLF
//   ```lina test="orders" file="lib/util.lina"     another file next to the script
//   ```json test="orders" output                   the expected standard output
//   ```json test="orders" output loose             the same, ignoring whitespace outside JSON strings
//   ```text test="orders" error                    the run must fail; stderr contains each line
//   ```text test="orders" warning                  the run succeeds; stderr contains each line
//
// The script block may also carry `args="..."` (extra arguments for
// `lina run`) or `cmd="unit"` (run the script with `lina unit` instead).

import { readFileSync } from "node:fs";
import formats from "../src/generated/formats.json" with { type: "json" };
import { pack, workspace, validate } from "../src/lib/workspace.mjs";

const EXTENSIONS = {
  json: "json",
  xml: "xml",
  csv: "csv",
  yaml: "yaml",
  yml: "yaml",
  text: "txt",
  txt: "txt",
  plaintext: "txt",
  properties: "properties",
  ndjson: "ndjson",
  lina: "lina",
};

const MIMES = Object.fromEntries(
  formats.flatMap(({ extensions, mimeType }) => extensions.map((ext) => [ext.slice(1), mimeType])),
);

/** Parses a fence's meta string into an object of options. */
export function parseMeta(meta) {
  const options = {};
  const pattern = /([A-Za-z][\w-]*)(?:=(?:"((?:[^"\\]|\\.)*)"|'([^']*)'|([^\s"']+)))?/g;
  let match;
  while ((match = pattern.exec(meta ?? ""))) {
    const [, key, dq, sq, bare] = match;
    const value = dq !== undefined ? dq.replace(/\\(.)/g, "$1") : (sq ?? bare);
    options[key] = value === undefined ? true : value;
  }
  return options;
}

/** The fenced code blocks of a Markdown text, with their line numbers. */
export function codeBlocks(text) {
  const lines = text.split("\n");
  const blocks = [];
  for (let i = 0; i < lines.length; i++) {
    const open = /^(\s*)(`{3,}|~{3,})\s*([\w+-]*)\s*(.*)$/.exec(lines[i]);
    if (!open) continue;
    const [, indent, fence, lang, meta] = open;
    const body = [];
    let j = i + 1;
    const close = new RegExp(`^\\s*${fence[0] === "`" ? "`" : "~"}{${fence.length},}\\s*$`);
    while (j < lines.length && !close.test(lines[j])) {
      body.push(lines[j].startsWith(indent) ? lines[j].slice(indent.length) : lines[j]);
      j++;
    }
    blocks.push({ lang: lang.toLowerCase(), meta: parseMeta(meta), code: body.join("\n"), line: i + 1 });
    i = j;
  }
  return blocks;
}

function extensionOf(lang) {
  return EXTENSIONS[lang] ?? "txt";
}

export function mimeOf(lang) {
  return MIMES[extensionOf(lang)] ?? "text/plain";
}

// A file shared by a script and its unit tests can be shown once on the
// page and included in both projects with test="report unit".
function* exampleBlocks(text) {
  for (const block of codeBlocks(text)) {
    if (typeof block.meta.test !== "string") continue;
    for (const id of block.meta.test.split(/\s+/)) yield [id, block];
  }
}

/** The examples of a page: a map from id to example. */
export function examplesOf(text, source = "<page>") {
  const examples = new Map();
  for (const [id, block] of exampleBlocks(text)) {
    if (!examples.has(id)) {
      examples.set(id, { id, source, line: block.line, script: null, inputs: [], files: [], output: null, error: null, warning: null });
    }
    const example = examples.get(id);
    const { meta } = block;
    if (meta.output) {
      example.output = block;
    } else if (meta.error) {
      example.error = block;
    } else if (meta.warning) {
      example.warning = block;
    } else if (meta.input) {
      const name = meta.input === true ? "payload" : meta.input;
      const file =
        typeof meta.title === "string" && !/\s/.test(meta.title) ? meta.title : `${name}.${extensionOf(block.lang)}`;
      // The format follows the file name, as on the command line.
      const extension = /\.(\w+)$/.exec(file)?.[1]?.toLowerCase();
      const mime = MIMES[EXTENSIONS[extension] ?? extension] ?? mimeOf(block.lang);
      // `crlf` writes the input with CRLF line ends, as multipart needs.
      const code = meta.crlf ? `${block.code.replace(/\n/g, "\r\n")}\r\n` : block.code;
      example.inputs.push({ name, file, lang: block.lang, mime, code });
    } else if (typeof meta.file === "string") {
      example.files.push({ file: meta.file, code: block.code });
    } else if (block.lang === "lina") {
      if (example.script) throw new Error(`${source}:${block.line}: example "${id}" has two scripts`);
      const file =
        typeof meta.title === "string" && meta.title.endsWith(".lina") && !/\s/.test(meta.title)
          ? meta.title
          : "script.lina";
      example.script = { file, code: block.code, line: block.line, cmd: meta.cmd, args: meta.args, cli: meta.cli };
    } else {
      throw new Error(`${source}:${block.line}: block of example "${id}" has no role (input, file, output or error)`);
    }
  }
  for (const example of examples.values()) {
    if (!example.script) throw new Error(`${source}:${example.line}: example "${example.id}" has no lina script`);
  }
  return examples;
}

export function examplesOfFile(path) {
  return examplesOf(readFileSync(path, "utf8"), path);
}

// A repository example represents a text file with a final newline. Both
// engines must receive the same bytes, especially for multipart and binary IO.
export function fileText(code) {
  return code.endsWith("\n") ? code : code+"\n";
}

/** CLI-only command flags and unit suites need the command line. */
export function projectFor(example) {
  const root = example.script.args === "--path .";
  if (example.script.cli || example.script.cmd || (example.script.args && !root)) return null;
  const inputs = example.inputs.map(({ name, code, mime }) => ({ name, text: fileText(code), mime }));
  const files = example.files.map(({ file, code }) => ({ name: file, text: fileText(code) }));
  if (root) {
    // The CLI places these data files next to the script on its module path.
    for (const input of example.inputs) files.push({ name: input.file, text: fileText(input.code) });
  }
  return validate(workspace(example.script.code, root ? [] : inputs, files, example.script.file));
}

export function playgroundHash(example) {
  const project = projectFor(example);
  return project && pack(project);
}
