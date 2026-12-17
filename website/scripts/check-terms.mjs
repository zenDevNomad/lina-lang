#!/usr/bin/env node
// Fails when text names a term from terms.mjs (which stores them as hashes).
//
//   node scripts/check-terms.mjs [dist-dir]   the built site and src/; run after `npm run build`
//   node scripts/check-terms.mjs --repo       every file of the repository that git tracks or would track
//
// `cargo run -p xtask -- terms` runs the repository scan; CI runs it too.

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { firstMatch } from "./terms.mjs";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(site, "..");
const repoMode = process.argv.includes("--repo");

const TEXT = /\.(html?|xml|txt|md|mdx|json|js|mjs|css|svg|webmanifest|astro|ts)$/i;

function siteFiles(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return siteFiles(path);
    return TEXT.test(entry.name) ? [path] : [];
  });
}

function trackedFiles() {
  const out = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: repo, encoding: "utf8", maxBuffer: 1 << 28 });
  return out
    .split("\0")
    .filter((path) => path)
    .map((path) => join(repo, path))
    .filter((path) => existsSync(path));
}

/** The text of `file`, or null for binary content. */
function text(file) {
  const bytes = readFileSync(file);
  if (bytes.includes(0)) return null;
  return bytes.toString("utf8");
}

// Lock-file integrity hashes are base64 and may spell anything.
const IGNORED_LINE = /^\s*"integrity": "sha\d+-/;

// The public 1-to-1 benchmarks page, its harness, and the connector showcase
// page reference peer tools/runtimes by name, so those specific files are
// exempt from the repository-wide guard.
const BENCHMARK_EXEMPT = /^(?:website\/)?(?:src\/(?:pages\/(?:benchmarks|connector)\.astro|client\/benchmarks\.ts|generated\/benchmarks\.json|content\/docs\/embedding\/index\.md)|scripts\/run-benchmarks\.mjs|dist\/(?:benchmarks|connector|embedding)\/index\.html|dist\/_astro\/(?:benchmarks|connector)\.[^/]+\.(?:js|css)|dist\/playground\/lina-playground\.html|dist\/llms(?:-full|-small)?\.txt|dist\/embedding(?:\.md|\/index\.md))$/;

// Lezer stores the YAML parser automaton as packed bytes in a JS string.
// In built bundles, treat only an exact copy of the installed parser's
// state table as data. Keep scanning the surrounding JS and all repo files.
const yamlStates = !repoMode && existsSync(join(site, "node_modules/@lezer/yaml/dist/index.js"))
  ? readFileSync(join(site, "node_modules/@lezer/yaml/dist/index.js"), "utf8").match(/\bstates: "([^"]+)"/)?.[1]
  : null;

let scanned;
let base;
if (repoMode) {
  scanned = trackedFiles();
  base = repo;
} else {
  const dist = process.argv.slice(2).find((arg) => !arg.startsWith("--")) ?? join(site, "dist");
  if (!existsSync(dist)) {
    console.error(`${relative(site, dist)} does not exist; run \`npm run build\` first`);
    process.exit(2);
  }
  scanned = [...siteFiles(dist), ...siteFiles(join(site, "src"))];
  base = site;
}

const hits = [];
let read = 0;
for (const file of scanned) {
  // File and directory names count too, not only file contents.
  const name = relative(base, file);
  if (BENCHMARK_EXEMPT.test(name)) continue;
  const named = firstMatch(name);
  if (named) hits.push(`${name}: a forbidden term in the path, at column ${named.index + 1}`);
  const content = text(file);
  if (content === null) continue;
  read++;
  content.split("\n").forEach((line, index) => {
    if (IGNORED_LINE.test(line)) return;
    if (yamlStates && name.startsWith("dist/") && name.endsWith(".js") && line.includes("states:")) {
      line = line.replaceAll(yamlStates, "x".repeat(yamlStates.length));
    }
    const found = firstMatch(line);
    if (found) hits.push(`${relative(base, file)}:${index + 1}:${found.index + 1}: a forbidden term (${found.length} characters)`);
  });
}

if (hits.length) {
  console.error(hits.slice(0, 200).join("\n"));
  console.error(`\n${hits.length} forbidden term(s) found`);
  process.exit(1);
}
console.log(`term check: ${read} files clean`);
