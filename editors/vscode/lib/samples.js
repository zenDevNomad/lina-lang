// Finds sample inputs for "Lina: Run with sample data" and builds the
// `lina run` command line. Pure logic: directory listings come from a
// `listDir(dir)` function returning `[{ name, isFile, isDirectory }]` (empty
// when the directory does not exist), so the module runs under `node --test`.

const fs = require("fs");
const path = require("path");

// Files in a sample or test-case directory that are not inputs.
const NOT_INPUTS = new Set(["expected.out", "expected.err", "case.json"]);
const SCRIPT_EXTENSIONS = new Set([".lina"]);
const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;
const MAX_CANDIDATES = 50;

function nodeListDir(dir) {
  try {
    return fs.readdirSync(dir, { withFileTypes: true }).map((entry) => ({
      name: entry.name,
      isFile: entry.isFile(),
      isDirectory: entry.isDirectory(),
    }));
  } catch {
    return [];
  }
}

// The input name of a file: its name up to the first dot (`vars.json` is
// `vars`).
function inputName(fileName) {
  const dot = fileName.indexOf(".");
  return dot > 0 ? fileName.slice(0, dot) : fileName;
}

function scriptBaseName(scriptPath) {
  return path.basename(scriptPath, path.extname(scriptPath));
}

function isInputFile(entry) {
  return (
    entry.isFile &&
    !entry.name.startsWith(".") &&
    !NOT_INPUTS.has(entry.name) &&
    !SCRIPT_EXTENSIONS.has(path.extname(entry.name).toLowerCase())
  );
}

// Every input file of a directory, named by file name. Returns undefined when
// there is none, or when two files would give the same input name.
function inputSet(dir, listDir) {
  const inputs = [];
  const seen = new Set();
  for (const entry of listDir(dir)) {
    if (!isInputFile(entry)) {
      continue;
    }
    const name = inputName(entry.name);
    if (!IDENTIFIER.test(name) || seen.has(name)) {
      continue;
    }
    seen.add(name);
    inputs.push({ name, file: path.join(dir, entry.name) });
  }
  inputs.sort((a, b) => (a.name === "payload" ? -1 : b.name === "payload" ? 1 : a.name.localeCompare(b.name)));
  return inputs.length > 0 ? inputs : undefined;
}

function matchesBase(fileName, base) {
  return inputName(fileName).toLowerCase().includes(base.toLowerCase());
}

function candidateKey(inputs) {
  return inputs
    .map((input) => `${input.name}=${input.file}`)
    .sort()
    .join("\n");
}

function describeSet(inputs) {
  return inputs.map((input) => input.name).join(", ");
}

// Sample-data candidates for a script, best first. Each candidate is
// `{ label, detail, inputs: [{ name, file }] }`, where `detail` is the
// directory or file it comes from:
// 1. the other files of a test case, when the script is the case's
//    `script.lina` next to `expected.out` or `expected.err`;
// 2. `samples/<script name>/`, a directory of inputs next to the script;
// 3. `samples/` next to the script: all its files as one set when it holds a
//    `payload` file, and each file as the payload.
function discoverSamples(scriptPath, { listDir = nodeListDir } = {}) {
  const candidates = [];
  const seen = new Set();
  const add = (label, detail, inputs) => {
    if (!inputs || inputs.length === 0 || candidates.length >= MAX_CANDIDATES) {
      return;
    }
    const key = candidateKey(inputs);
    if (seen.has(key)) {
      return;
    }
    seen.add(key);
    candidates.push({ label, detail, inputs });
  };

  const dir = path.dirname(scriptPath);
  const base = scriptBaseName(scriptPath);
  const entries = listDir(dir);
  const names = new Set(entries.map((entry) => entry.name));

  if (base === "script" && (names.has("expected.out") || names.has("expected.err"))) {
    const inputs = inputSet(dir, listDir);
    add(`Test case inputs (${inputs ? describeSet(inputs) : ""})`, dir, inputs);
  }

  const samples = path.join(dir, "samples");
  const ownSamples = path.join(samples, base);
  const ownSet = inputSet(ownSamples, listDir);
  add(`samples/${base}/ (${ownSet ? describeSet(ownSet) : ""})`, ownSamples, ownSet);

  const sampleFiles = listDir(samples).filter(isInputFile);
  if (sampleFiles.some((entry) => inputName(entry.name) === "payload")) {
    const set = inputSet(samples, listDir);
    add(`samples/ (${describeSet(set)})`, samples, set);
  }
  sampleFiles
    .slice()
    .sort((a, b) => Number(matchesBase(b.name, base)) - Number(matchesBase(a.name, base)) || a.name.localeCompare(b.name))
    .forEach((entry) => {
      const file = path.join(samples, entry.name);
      add(`samples/${entry.name}`, file, [{ name: "payload", file }]);
    });

  return candidates;
}

// Inputs for files the user picked: one file is the payload; several are
// named by their file names, like the files of a test case.
function inputsFromFiles(files) {
  if (files.length === 1) {
    return [{ name: "payload", file: files[0] }];
  }
  return files.map((file) => ({ name: inputName(path.basename(file)), file }));
}

// A remembered choice is used again only while every file still exists.
function isUsableChoice(choice, exists) {
  return Boolean(
    choice &&
      Array.isArray(choice.inputs) &&
      choice.inputs.every(
        (input) => input && typeof input.name === "string" && typeof input.file === "string" && exists(input.file)
      )
  );
}

// The `lina run` arguments. `modulePaths` are relative to the working
// directory the caller runs `lina` in: `--path` separates directories with
// `:`, which would split a Windows drive letter.
function runArgs({ script, inputs, modulePaths = [] }) {
  const args = ["run", "-f", script];
  for (const input of inputs) {
    args.push("-i", `${input.name}=${input.file}`);
  }
  for (const modulePath of modulePaths) {
    args.push("--path", modulePath);
  }
  args.push("--diagnostics", "json");
  return args;
}

const MIME_LANGUAGES = [
  [/json$/, "json"],
  [/x-ndjson$|jsonl$/, "jsonl"],
  [/xml$/, "xml"],
  [/yaml$|yml$/, "yaml"],
  [/csv$/, "csv"],
  [/^application\/lina$|^lina$/, "lina"],
  [/html$/, "html"],
];

const SHORT_FORMATS = {
  json: "application/json",
  xml: "application/xml",
  csv: "text/csv",
  yaml: "application/yaml",
  ndjson: "application/x-ndjson",
  text: "text/plain",
  plain: "text/plain",
  java: "application/java",
  urlencoded: "application/x-www-form-urlencoded",
  multipart: "multipart/form-data",
  flatfile: "application/flatfile",
  excel: "application/xlsx",
};

// The output media type declared in the script's header (the part before
// `---`), or `application/json`, the default of `lina run`.
function outputMime(scriptText) {
  const separator = scriptText.search(/^\s*---/m);
  const header = separator >= 0 ? scriptText.slice(0, separator) : scriptText;
  for (const rawLine of header.split(/\r?\n/)) {
    const line = rawLine.replace(/\/\/.*$/, "").trim();
    const match = /^output\s+(?:[A-Za-z_][A-Za-z0-9_]*\s*:\s*)?([A-Za-z0-9.+\-]+(?:\/[A-Za-z0-9.+\-]+)?)/.exec(line);
    if (match) {
      const value = match[1].toLowerCase();
      return value.includes("/") ? value : SHORT_FORMATS[value] || value;
    }
  }
  return "application/json";
}

// The VS Code language of an output media type; `plaintext` when none fits.
// `knownLanguages`, when given, limits the result to installed languages.
function languageForMime(mime, knownLanguages) {
  const found = MIME_LANGUAGES.find(([pattern]) => pattern.test(mime));
  let language = found ? found[1] : "plaintext";
  if (knownLanguages && !knownLanguages.includes(language)) {
    language = language === "jsonl" && knownLanguages.includes("json") ? "json" : "plaintext";
  }
  return language;
}

function extensionForMime(mime) {
  const language = languageForMime(mime);
  return (
    { json: "json", jsonl: "ndjson", xml: "xml", yaml: "yaml", csv: "csv", lina: "lina", html: "html" }[
      language
    ] || "txt"
  );
}

module.exports = {
  discoverSamples,
  extensionForMime,
  inputName,
  inputsFromFiles,
  isUsableChoice,
  languageForMime,
  nodeListDir,
  outputMime,
  runArgs,
};
