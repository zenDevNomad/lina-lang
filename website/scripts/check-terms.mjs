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

import { firstMatch, maskAssetHashes } from "./terms.mjs";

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

// The benchmarks and the connector's page name the peer tools that they compare with
// or run in. The files below may do so, and every page may link to the connector's
// page. It is the only .mdx page in its folder, and its name is one of the terms.
const connector = readdirSync(join(site, "src/content/docs/embedding")).find((name) => name.endsWith(".mdx")).slice(0, -4);
const src = String.raw`pages/(?:benchmarks/\[\.\.\.benchmarkVersion\]|index)\.astro|client/benchmarks\.ts|components/(?:LoadBenchmarks|SmallRequests|CliResults|FlowResults|BenchmarkExplorer|Footer)\.astro|lib/home\.mjs|sidebar\.mjs|generated/(?:benchmarks/[0-9][0-9a-z.-]*/)?(?:benchmarks|load-benchmarks|small-requests)\.json|content/docs/(?:embedding/${connector}\.mdx|getting-started/quickstart\.md)`;
const dist = String.raw`(?:index|embedding/${connector}|embedding/${connector}/index|getting-started/quickstart|getting-started/quickstart/index)\.(?:html|md)|benchmarks/[0-9][0-9a-z.-]*/(?:benchmarks|load-benchmarks|small-requests)\.json|benchmarks(?:/[0-9][0-9a-z.-]*)?(?:/(?:cli|flows))?/index\.html|_astro/_\.\.\.benchmarkVersion_\.astro_astro_type_script_index_0_lang\.[^/]+\.js|playground/lina-studio\.html|llms(?:-full|-small)?\.txt`;
const EXEMPT = new RegExp(String.raw`^(?:README\.md|(?:website/)?(?:src/(?:${src})|deprecated/(?:content/embedding/index\.md|flight/(?:pages/index\.astro|lib/voyage\.mjs))|scripts/(?:(?:run-(?:load-)?benchmarks|import-small-requests)\.mjs|check-streaming\.py)|dist/(?:${dist})))$`);
const page = String.raw`/embedding/${connector}/`;
const EXEMPT_LINK = new RegExp(String.raw`<a [^>]*href="[^"]*${page}"[^>]*>.*?</a>|<loc>[^<]*${page}</loc>`, "g");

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

const assets = new Set();
if (!repoMode) {
  for (const file of scanned) {
    const name = relative(base, file);
    if (name.startsWith("dist/_astro/")) assets.add(name.slice("dist/".length));
  }
}
const scan = (line) => firstMatch(assets.size && line.includes("_astro/") ? maskAssetHashes(line, assets) : line);

const hits = [];
let read = 0;
for (const file of scanned) {
  // File and directory names count too, not only file contents.
  const name = relative(base, file);
  if (EXEMPT.test(name)) continue;
  const named = scan(name);
  if (named) hits.push(`${name}: a forbidden term in the path, at column ${named.index + 1}`);
  const content = text(file);
  if (content === null) continue;
  read++;
  content.split("\n").forEach((line, index) => {
    // The pinned connector downloads use the upstream repository and Maven coordinates.
    if (name === "website/deploy/Dockerfile" && /^ADD --checksum=sha256:[a-f0-9]{64} https:\/\/github\.com\/zenDevNomad\/[\w-]+-connector\/releases\/download\/v[\d.]+\/\S+ de\/ralsr\/lina\/[\w-]+-connector\/[\d.]+\/$/.test(line)) return;
    // The literal format accepts its two-letter media-type alias.
    if (name === "crates/lina-formats/src/registry.rs" && /"application\/[a-z]{2}"/i.test(line)) return;
    if ((name === "src/generated/formats.json" || name === "website/src/generated/formats.json") && /^\s*"application\/[a-z]{2}"\s*$/.test(line)) return;
    if (IGNORED_LINE.test(line)) return;
    if (yamlStates && name.startsWith("dist/") && name.endsWith(".js") && line.includes("states:")) {
      line = line.replaceAll(yamlStates, "x".repeat(yamlStates.length));
    }
    if (!repoMode && /^dist\/_astro\/lab-ui\.[^/]+\.js$/.test(name)) {
      line = line.replace(/"application\/[a-z]{2}"/g, '"application/xx"');
    }
    if (!repoMode && name.startsWith("dist/") && (name.endsWith(".html") || name.endsWith(".xml"))) {
      line = line.replace(EXEMPT_LINK, "");
    }
    const found = scan(line);
    if (found) hits.push(`${relative(base, file)}:${index + 1}:${found.index + 1}: a forbidden term (${found.length} characters)`);
  });
}

if (hits.length) {
  console.error(hits.slice(0, 200).join("\n"));
  console.error(`\n${hits.length} forbidden term(s) found`);
  process.exit(1);
}
console.log(`term check: ${read} files clean`);
