#!/usr/bin/env node
// Runs every example of the site against the `lina` binary and compares
// its output with the page. See examples-lib.mjs for how pages mark
// examples.
//
//   npm run test:examples                     every page and the playground examples
//   npm run test:examples -- tools/cli        pages whose path contains the text
//   LINA_BIN=/path/to/lina npm run test:examples
//
// Exits 1 when an example fails, 2 when the binary cannot be run.

import { execFile } from "node:child_process";
import { mkdtempSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { examplesOfFile, fileText } from "./examples-lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const docs = join(root, "src", "content", "docs");
const library = join(root, "scripts", "library.md");
const bin = process.env.LINA_BIN || "lina";
const filters = process.argv.slice(2);
const jobs = Number(process.env.EXAMPLE_JOBS || 4);

function run(args, cwd) {
  return new Promise((resolve) => {
    execFile(bin, args, { cwd, timeout: 60_000, maxBuffer: 64 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error && error.code === "ENOENT") {
        console.error(`cannot run \`${bin}\`: set LINA_BIN to the lina binary`);
        process.exit(2);
      }
      resolve({ code: error ? (typeof error.code === "number" ? error.code : 1) : 0, stdout, stderr });
    });
  });
}

function pages(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return pages(path);
    return /\.mdx?$/.test(entry.name) ? [path] : [];
  });
}

/** Output as compared: no trailing whitespace on lines, no trailing blank lines. */
function normalize(text) {
  return text
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((line) => line.replace(/\s+$/, ""))
    .join("\n")
    .replace(/\n+$/, "");
}

/** JSON text without the whitespace outside strings, for outputs marked `loose`. */
function squash(text) {
  let out = "";
  let inString = false;
  let escaped = false;
  for (const char of text) {
    if (inString) {
      out += char;
      if (escaped) escaped = false;
      else if (char === "\\") escaped = true;
      else if (char === '"') inString = false;
    } else if (char === '"') {
      inString = true;
      out += char;
    } else if (!/\s/.test(char)) {
      out += char;
    }
  }
  return out;
}

function splitArgs(text) {
  return (text.match(/"[^"]*"|'[^']*'|\S+/g) ?? []).map((arg) => arg.replace(/^["']|["']$/g, ""));
}

async function check(example) {
  const dir = mkdtempSync(join(tmpdir(), "lina-example-"));
  try {
    const write = (file, code) => {
      const path = join(dir, file);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, fileText(code));
    };
    write(example.script.file, example.script.code);
    for (const file of example.files) write(file.file, file.code);
    for (const input of example.inputs) write(input.file, input.code);
    let args;
    if (example.script.cmd === "unit") {
      args = ["unit", example.script.file, ...splitArgs(example.script.args ?? "")];
    } else if (example.script.cmd === "check") {
      args = ["check", example.script.file, ...splitArgs(example.script.args ?? "")];
    } else {
      args = ["run", "-f", example.script.file];
      for (const input of example.inputs) args.push("-i", `${input.name}=${input.file}`);
      args.push(...splitArgs(example.script.args ?? ""));
    }
    const result = await run(args, dir);
    const problems = [];
    if (example.error) {
      if (result.code === 0) problems.push("expected the run to fail, but it succeeded");
      const stderr = normalize(result.stderr);
      for (const line of example.error.code.split("\n").map((l) => l.trim()).filter(Boolean)) {
        if (!stderr.includes(line)) problems.push(`stderr lacks: ${line}`);
      }
      if (problems.length) problems.push(`stderr was:\n${result.stderr}`);
    } else if (result.code !== 0) {
      problems.push(`exit code ${result.code}\n${result.stderr}${result.stdout}`);
    } else if (example.warning) {
      const stderr = normalize(result.stderr);
      for (const line of example.warning.code.split("\n").map((l) => l.trim()).filter(Boolean)) {
        if (!stderr.includes(line)) problems.push(`stderr lacks: ${line}`);
      }
      if (problems.length) problems.push(`stderr was:\n${result.stderr}`);
    }
    if (example.output) {
      const expected = normalize(example.output.code);
      const actual = normalize(result.stdout);
      const same = example.output.meta.loose ? squash(expected) === squash(actual) : expected === actual;
      if (!same) problems.push(`output differs\n--- page\n${expected}\n--- lina\n${actual}`);
    }
    return problems;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const examples = [];
let pageCount = 0;
for (const page of [...pages(docs), library]) {
  const rel = relative(docs, page);
  if (filters.length && !filters.some((filter) => rel.includes(filter))) continue;
  let found;
  try {
    found = examplesOfFile(page);
  } catch (error) {
    console.error(`FAIL ${error.message}`);
    process.exitCode = 1;
    continue;
  }
  if (found.size) pageCount++;
  for (const example of found.values()) examples.push({ rel, example });
}

let failed = 0;
let next = 0;
async function worker() {
  while (next < examples.length) {
    const { rel, example } = examples[next++];
    const problems = await check(example);
    if (problems.length) {
      failed++;
      console.error(`FAIL ${rel}:${example.script.line} [${example.id}]\n  ${problems.join("\n").replace(/\n/g, "\n  ")}`);
    }
  }
}
await Promise.all(Array.from({ length: jobs }, worker));

const version = (await run(["--version"], root)).stdout.trim().split(" ").slice(0, 2).join(" ");
console.log(`${examples.length - failed} of ${examples.length} examples passed on ${pageCount} pages (${version})`);
if (failed) process.exitCode = 1;
