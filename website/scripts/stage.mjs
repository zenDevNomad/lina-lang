#!/usr/bin/env node
// Stage the public site in a new directory. No repository files, compilers,
// package managers or credentials are needed in the serving container.
import { execFileSync } from "node:child_process";
import { stageMaven } from "./stage-maven.mjs";
import { verifyArgs } from "../src/lib/install.mjs";
import { createHash } from "node:crypto";
import { copyFileSync, cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
import { production } from "../src/site.mjs";
import { contentSecurityPolicy } from "./content-security.mjs";
import manifest from "../src/generated/downloads.json" with { type:"json" };

if (!process.argv[2]) throw new Error("Pass an empty directory to npm run stage -- /path/to/directory");
const destination = resolve(process.argv[2]);
const site = join(destination,"public");
mkdirSync(destination,{recursive:true});
if (readdirSync(destination).length) throw new Error("The staging directory must be empty.");
if (!readFileSync("dist/index.html","utf8").includes(`rel="canonical" href="${production}/"`)) {
  throw new Error("Run npm run build:railway before staging.");
}

copyFileSync("deploy/Dockerfile",join(destination,"Dockerfile"));
const template = readFileSync("deploy/Caddyfile","utf8");
const policy = contentSecurityPolicy("dist");
const config = template.replace("{$LINA_CSP}", policy);
if (config === template) throw new Error("Missing content security policy in deploy/Caddyfile");
writeFileSync(join(destination,"Caddyfile"),config);
cpSync("dist",site,{recursive:true});

const downloads = join(site,"cli");
mkdirSync(downloads);
const publishOrigin = process.env.STAGE_ORIGIN ?? production;
async function publishedArchive(file) {
  const response = await fetch(publishOrigin+"/cli/"+file);
  if (!response.ok) throw new Error(`Could not download ${file} (HTTP ${response.status})`);
  return new Uint8Array(await response.arrayBuffer());
}
const archives = [...manifest.downloads, manifest.source];
for (const item of archives) {
  if (item.file !== basename(item.file)) throw new Error("Invalid archive name");
  const path = join("..","target","downloads",item.file);
  const bytes = process.argv.includes("--published")
    ? await publishedArchive(item.file)
    : readFileSync(path);
  if (bytes.length !== item.bytes || createHash("sha256").update(bytes).digest("hex") !== item.sha256) {
    throw new Error(`Archive does not match the download page: ${path}`);
  }
  writeFileSync(join(downloads,item.file),bytes);
}

// Fail before deployment if the release workflow has not signed these bytes.
const engine = join(site, "playground", "lina.wasm");
if (createHash("sha256").update(readFileSync(engine)).digest("hex") !== manifest.engine.sha256) {
  throw new Error("The browser engine differs from the signed manifest");
}
for (const path of [engine, ...archives.map(item => join(downloads, item.file))]) {
  execFileSync("gh", verifyArgs(path), { stdio: "inherit" });
}

await stageMaven(join(site, "maven"));

// Compress once on the build machine. Keep originals for clients that
// don't request compression.
let count = 0;
for (const file of readdirSync(site,{recursive:true})) {
  if (!/\.(css|js|mjs|html|txt|xml|md|json|svg|wasm|glb)$/.test(file)) continue;
  const path = join(site,file);
  const data = readFileSync(path);
  if (data.length < 1024) continue;
  const br = brotliCompressSync(data, {params:{
    [constants.BROTLI_PARAM_QUALITY]: file.endsWith(".wasm") ? 10 : 7,
  }});
  if (br.length >= data.length*.94) continue;
  writeFileSync(path+".br",br);
  writeFileSync(path+".gz",gzipSync(data,{level:9}));
  count++;
}
console.log(`Staged ${archives.length} verified archives and ${count} precompressed assets in ${destination}`);
