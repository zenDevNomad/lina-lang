import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import { parse } from "parse5";
import { lessons } from "../src/lessons/index.mjs";
import { library } from "./library.mjs";
import { contentSecurityPolicy } from "./content-security.mjs";
import { unpack } from "../src/lib/workspace.mjs";
import catalogue from "../src/generated/functions.json" with {type:"json"};
import manifest from "../src/generated/downloads.json" with {type:"json"};
import bench from "../src/generated/benchmarks.json" with {type:"json"};
import { production } from "../src/site.mjs";

const files = new Set(readdirSync("dist",{recursive:true}));
const read = file => readFileSync("dist/"+file,"utf8");
const root = new URL(read("index.html").match(/rel="canonical" href="([^"]+)"/)[1]);
const anchors = new Map(), links = [];
const functions = new Set(catalogue.map(item => item.page+"/"+item.name));
const samples = library();
const archives = new Set([...manifest.downloads, manifest.source].map(item=>production+"/cli/"+item.file));
const at = value => new URL(value.replace(/^\//,""),root);

function inspect(node, page) {
  for (const {name,value} of node.attrs ?? []) {
    if (name === "id") anchors.get(page).add(value);
    if (["href","src","data-src","poster"].includes(name) && value && !value.startsWith("data:")) {
      links.push([page,new URL(value,at(page))]);
    }
  }
  for (const child of node.childNodes ?? []) inspect(child,page);
}

for (const path of files) {
  if (!path.endsWith(".html") || path.startsWith("playground/THIRD-") || path === "playground/lina-playground.html") continue;
  anchors.set(path,new Set());
  inspect(parse(read(path)),path);
}

test("all built internal links, application routes, assets and sections exist", t => {
  for (const lesson of lessons) links.push([lesson.id,at(lesson.guide)]);
  for (const sample of samples) links.push([sample.id,at(sample.topic+"/")]);
  for (const entry of catalogue) links.push([entry.name,at(`reference/stdlib/${entry.page}/#${entry.anchor}`)]);
  const broken = new Set();
  for (const [page,url] of links) {
    if (archives.has(url.href) || url.origin !== root.origin) continue;
    const hash = decodeURIComponent(url.hash.slice(1));
    const key = decodeURIComponent(url.pathname.slice(root.pathname.length))+(url.pathname.endsWith("/")?"index.html":"");
    let valid = url.pathname.startsWith(root.pathname) && files.has(key);
    if (valid && hash && !anchors.get(key)?.has(hash)) {
      if (key === "reference/index.html") valid = functions.has(hash);
      else if (key === "tutorial/index.html") valid = lessons.some(l=>l.id === hash);
      else if (key === "playground/index.html") {
        const params = new URLSearchParams(url.hash.slice(1));
        valid = params.has("workspace") ? !!unpack(params.get("workspace")) : samples.some(s=>s.id === params.get("example"));
      } else valid = false;
    }
    if (!valid) broken.add(page+" → "+url.href.slice(0,148));
  }
  t.diagnostic(`${anchors.size} pages, ${links.length} links and assets`);
  assert.deepEqual([...broken].slice(0,25),[]);
});

test("the staged site limits inline scripts to build hashes and allows WebAssembly", () => {
  const policy = contentSecurityPolicy("dist");
  const scripts = policy.split("; ").find(rule => rule.startsWith("script-src "));
  assert.match(scripts, /^script-src 'self' 'wasm-unsafe-eval'( 'sha256-[a-zA-Z0-9+/]{43}=')+$/);
});

test("marketing, reference and editor entry points have separate assets",()=>{
  const home = read("index.html");
  assert.doesNotMatch(home,/lina\.wasm|lab-ui\.|engine\.worker-/);
  assert.match(home,/preload="none" data-src=.*special-delivery\.mp4/);
  const editor = read("playground/index.html");
  assert.doesNotMatch(editor,/special-delivery\.mp4|\/film\//);
  assert.doesNotMatch(read("reference/index.html"),/lina\.wasm|lab-ui\./);
  assert.ok(files.has("playground/lina.wasm"));
  assert.ok(files.has("playground/lina-playground.html"));
  assert.match(manifest.revision,/^[0-9a-f]{40}$/);
  const download = read("download/index.html");
  assert.equal(manifest.source.file,`lina-${manifest.version}-${manifest.revision.slice(0,12)}-source.tar.gz`);
  assert.match(manifest.source.sha256,/^[0-9a-f]{64}$/);
  assert.ok(download.includes(manifest.source.sha256));
  for (const item of archives) assert.ok(download.includes(item),item);
  if (root.pathname === "/") {
    for (const file of files) {
      if (file.endsWith(".md") || file.startsWith("llms-")) assert.doesNotMatch(read(file),/\]\(\/lina\//,file);
    }
  }
});

test("the source installation guides use the signed preview's tag and package versions",()=>{
  const guide = slug => readFileSync(`src/content/docs/${slug}.md`, "utf8");
  for (const host of ["java", "nodejs", "python", "rust"]) {
    assert.ok(guide("embedding/"+host).includes(`cli-${manifest.version}`), host);
  }
  for (const host of ["java", "camel", "quarkus", "spring-boot"]) {
    assert.ok(guide("embedding/"+host).includes(`<version>${manifest.version}-SNAPSHOT</version>`), host);
  }
  assert.ok(guide("embedding/nodejs").includes(`ralsr-lina-${manifest.version}.tgz`));
  assert.ok(guide("getting-started/installation").includes(`--tag cli-${manifest.version}`));
});

test("benchmark results include measured scripts, matching warm trials and reproducible medians",()=>{
  const flows = bench.engines.filter(e=>e.sharedJvm);
  assert.equal(flows.length,2);
  assert.match(bench.warmFlows.connectorRevision,/^[0-9a-f]{40}$/);
  assert.match(bench.warmFlows.workerRevision,/^[0-9a-f]{40}$/);
  for (const w of bench.workloads) {
    assert.deepEqual(Object.keys(w.scripts).sort(), Object.keys(w.results).sort(), w.id);
    for (const engine of flows) {
      if (w.id === "startup") assert.ok(!(engine.id in w.results));
      else assert.match(w.scripts[engine.id], engine.id.endsWith("lina") ? /^<lina:transform / : /^<ee:transform>/);
    }
  }
  const small = bench.warmFlows.smallApiWorkload;
  for (const w of [...bench.workloads, small, ...bench.scaling]) {
    const label = w.id ?? String(w.rows);
    for (const [id, stats] of Object.entries(w.results)) {
      const trials = stats.runs.toSorted((a,b)=>a-b);
      assert.ok(trials.length % 2 === 1 && trials.every(t=>Number.isFinite(t) && t>0), label);
      assert.equal(stats.minMs,trials[0],label);
      assert.equal(stats.maxMs,trials.at(-1),label);
      assert.equal(stats.medianMs,trials[Math.floor(trials.length / 2)],label);
      if (flows.some(e=>e.id===id)) assert.equal(stats.rssMib,null,label);
      else assert.ok(stats.rssMib>0,label);
    }
    if (w.id !== "startup") {
      for (const {id} of flows) {
        assert.equal(w.results[id].warmups, w === small ? 20 : 5, label);
        assert.equal(w.results[id].runs.length, w === small ? 31 : 7, label);
      }
    }
  }
  assert.deepEqual(bench.scaling.find(p=>p.rows===50000).results,
    bench.workloads.find(w=>w.id==="json-filter").results);
});
