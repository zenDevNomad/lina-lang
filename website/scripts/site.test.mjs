import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { parse } from "parse5";
import { lessons } from "../src/lessons/index.mjs";
import { library } from "./library.mjs";
import { examplesOfFile, projectFor } from "./examples-lib.mjs";
import { parcel } from "../src/lib/samples.mjs";
import { contentSecurityPolicy } from "./content-security.mjs";
import { unpack } from "../src/lib/workspace.mjs";
import catalogue from "../src/generated/functions.json" with {type:"json"};
import { summarize } from "../src/lib/small-requests.ts";
import manifest from "../src/generated/downloads.json" with {type:"json"};
import { reports } from "../src/benchmarks.mjs";
import { benchmarkWorker, checksum, connectorRevision } from "./benchmark-worker.mjs";
import { production } from "../src/site.mjs";
import formats from "../src/generated/formats.json" with {type:"json"};
import { formats as shown, guides, platforms } from "../src/lib/home.mjs";

// These cases only run on the command line.
const cliOnly = new Set(["startup","ndjson-stream"]);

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
  if (!path.endsWith(".html") || path.startsWith("playground/THIRD-") || path === "playground/lina-studio.html") continue;
  anchors.set(path,new Set());
  inspect(parse(read(path)),path);
}

test("all built internal links, application routes, assets and sections exist", t => {
  for (const lesson of lessons) if (lesson.uses) links.push([lesson.id,at("reference/#"+lesson.uses)]);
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

test("shared links identify the page and use the site image",()=>{
  assert.ok(files.has("og.png"));
  for (const path of ["","benchmarks/","benchmarks/cli/","benchmarks/flows/","reference/changelog/"]) {
    const html = read(path+"index.html");
    assert.ok(html.includes(`property="og:url" content="${at(path).href}"`),path);
    assert.ok(html.includes(`property="og:image" content="${at("og.png").href}"`),path);
    assert.match(html,/property="og:image:alt" content="[^"]+"/);
    assert.doesNotMatch(html,/property="og:title" content="[^"]*Lina[^"]*Lina/);
  }
});

test("the homepage, reference and editor entry points have separate assets",()=>{
  const home = read("index.html");
  assert.doesNotMatch(home,/lina\.wasm|lab-ui\.|engine\.worker-/);
  assert.doesNotMatch(home, /\ssrc="[^"]*\.mp4"|\.wasm/);
  assert.doesNotMatch(home,/small-request tests|cases won|\b(?:JVM|JNI|FFM)\b/i);
  assert.doesNotMatch(read("reference/index.html"),/lina\.wasm|lab-ui\./);
  assert.ok(files.has("playground/lina.wasm"));
  assert.ok(files.has("playground/lina-studio.html"));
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

test("the quickstart, archives and editor teach the same mapping",()=>{
  const path = "src/content/docs/getting-started/quickstart.md";
  const first = examplesOfFile(path).get("first");
  const project = projectFor(first);
  project.inputs[0].text = project.inputs[0].text.trimEnd();
  assert.deepEqual(project, parcel.project);
  assert.deepEqual(JSON.parse(first.output.code), parcel.expected);
  assert.deepEqual(samples.find(item => item.id === parcel.id)?.project, project);
  assert.ok(readFileSync(path,"utf8").includes(readFileSync("cli/parcel.case.yaml","utf8")));
  const readme = readFileSync("../README.md","utf8");
  assert.ok(readme.includes(project.script));
  assert.ok(readme.includes(project.inputs[0].text));
});

test("the installation instructions use the current release",()=>{
  assert.match(manifest.version, /^\d+\.\d+\.\d+$/);
  const docs = "src/content/docs/";
  const guide = path => readFileSync(docs+path, "utf8");
  const dockerfile = readFileSync("deploy/Dockerfile", "utf8");
  const {detail: plugin, page: path} = platforms[0];
  const pluginGuide = path.split("/").at(-2) + ".mdx";
  assert.ok(dockerfile.includes(`/releases/download/v${manifest.version}/lina-jvm-${manifest.version}.zip`));
  for (const [file, artifact] of Object.entries({
    "camel.md": "camel-quarkus-lina", "quarkus.md": "quarkus-lina",
    "spring-boot.md": "lina-spring-boot-starter", [pluginGuide]: plugin,
  })) {
    const text = guide("embedding/" + file);
    assert.ok(text.includes(`<url>${production}/maven/</url>`), file);
    assert.ok(text.includes(`<artifactId>${artifact}</artifactId>`), file);
    if (artifact === plugin) {
      const pluginVersion = text.match(/<version>([^<]+)<\/version>/)?.[1];
      assert.match(pluginVersion, /^\d+\.\d+\.\d+$/);
      const classifier = text.match(/<classifier>([^<]+)<\/classifier>/)?.[1];
      assert.ok(classifier);
      const base = `/${plugin}/releases/download/v${pluginVersion}/${plugin}-${pluginVersion}`;
      assert.ok(dockerfile.includes(base + ".pom"));
      assert.ok(dockerfile.includes(base + "-" + classifier + ".jar"));
    } else {
      assert.ok(text.includes(`<version>${manifest.version}</version>`), file);
    }
  }
  const download = read("download/index.html");
  const homebrew = "brew install zendevnomad/tap/lina";
  for (const text of [download, guide("getting-started/quickstart.md"), readFileSync("../README.md","utf8")]) assert.ok(text.includes(homebrew));
  assert.ok(download.includes(`/releases/tag/v${manifest.version}`));
  const embedding = readdirSync(docs+"embedding").map(name => "embedding/"+name);
  assert.ok(guide(embedding.find(name => name.endsWith(".mdx"))).includes(`/releases/tag/v${manifest.version}`));
  assert.doesNotMatch(download, /· Preview|\/releases\/tag\/cli-/);
  for (const path of ["../README.md", "dist/download/index.html", ...["getting-started/quickstart.md", "tools/cli.md", ...embedding].map(page => docs+page)]) {
    assert.doesNotMatch(readFileSync(path,"utf8"), /\b\d+\.\d+\.\d+-rc\d+\b/, path);
  }
});

for (const {version, path, bench, load} of reports) {
  test(`Lina ${version} includes measured scripts, matching warm trials and reproducible medians`,()=>{
    const flows = bench.engines.filter(e=>e.sharedJvm);
    assert.equal(flows.length,2);
    // A published CLI can also be benchmarked in a local connector build.
    if (bench.warmFlows.connectorRevision) assert.match(bench.warmFlows.connectorRevision,/^[0-9a-f]{40}$/);
    if (bench.warmFlows.workerRevision) {
      assert.match(bench.warmFlows.workerRevision,/^[0-9a-f]{40}$/);
      if (load) assert.equal(bench.warmFlows.workerRevision,load.revision);
    }
    if (!bench.warmFlows.workerRevision || bench.warmFlows.workerSha256) {
      assert.match(bench.warmFlows.workerSha256,/^[0-9a-f]{64}$/);
      assert.equal(bench.warmFlows.workerSha256,bench.engines.find(e=>e.id==="lina").sha256);
      if (load) assert.equal(load.workerSha256,bench.warmFlows.workerSha256);
      assert.equal(bench.warmFlows.workerVersion,version);
      if (load) assert.equal(load.workerVersion,version);
    }
    if (version === manifest.version) {
      assert.match(bench.warmFlows.connectorRevision,/^[0-9a-f]{40}$/);
      if (load) assert.equal(load.connectorRevision, bench.warmFlows.connectorRevision);
      assert.ok(read("index.html").includes(`Measured with Lina ${version}`));
      assert.equal(bench.warmFlows.workerRevision,manifest.revision);
      assert.equal(bench.warmFlows.workerSha256,manifest.downloads.find(item=>item.target==="aarch64-apple-darwin").binaries.lina);
      const sort = bench.workloads.find(w => w.id==="json-sort").scripts;
      const csv = bench.workloads.find(w => w.id === "csv-to-json").scripts;
      const scripts = Object.entries(sort).filter(([, text]) => text.startsWith("%"));
      assert.equal(scripts.length, 2);
      for (const [id, cli] of scripts) {
        const flow = flows.find(e => e.id.endsWith("lina") === (id === "lina"));
        assert.ok(cli.indexOf("map (") >= 0 && cli.indexOf("map (") < cli.indexOf("orderBy"));
        assert.ok(sort[flow.id].includes(cli));
        for (const engine of [id, flow.id]) {
          assert.match(csv[engine], /input payload application\/csv streaming=true/);
        }
      }
      assert.match(csv[flows.find(e => e.id.endsWith("lina")).id], /streaming="true"/);
      assert.match(csv[flows.find(e => !e.id.endsWith("lina")).id], /deferred=true/);
    }
    for (const w of bench.workloads) {
      assert.deepEqual(Object.keys(w.scripts).sort(), Object.keys(w.results).sort(), w.id);
      for (const engine of flows) {
        if (cliOnly.has(w.id)) assert.ok(!(engine.id in w.results));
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
      if (!cliOnly.has(w.id)) {
        for (const {id} of flows) {
          assert.equal(w.results[id].warmups, w === small ? 20 : 5, label);
          assert.equal(w.results[id].runs.length, w === small ? 31 : 7, label);
        }
      }
    }
    assert.deepEqual(bench.scaling.find(p=>p.rows===50000).results,
      bench.workloads.find(w=>w.id==="json-filter").results);
  });

  test(`Lina ${version} shows only the measured scripts, medians and studies`,()=>{
    const html = read(path.slice(1)+"flows/index.html");
    const cliPage = read(path.slice(1)+"cli/index.html");
    const check = bench.streamingCheck;
    const flows = bench.engines.filter(e=>e.sharedJvm);
    const cases = [...cliPage.matchAll(/<table data-stream-case="([^"]+)".*?<\/table>/gs)]
      .map(([table,id]) => [id,[...table.matchAll(/data-stream-tool="([^"]+)"/g)].map(([,tool]) => tool)]);
    assert.deepEqual(cases.map(([id]) => id),["json-stream","ndjson-stream"].filter(id => bench.workloads.some(w => w.id === id)));
    if (check) for (const [id,rows] of Object.entries(check.rowsBeforeEnd)) {
      const shown = cases.find(([name]) => name === id)[1];
      assert.deepEqual(Object.keys(rows).sort(),Object.keys(bench.workloads.find(w => w.id === id).results).filter(tool => !flows.some(e => e.id === tool)).sort());
      // The comparison has exactly the tools that wrote records before the input ended.
      assert.deepEqual(shown.toSorted(),Object.keys(rows).filter(tool => rows[tool] > 0).sort());
      for (const tool of shown) {
        assert.ok(rows[tool] < check.matchingRows);
        assert.ok(cliPage.includes(rows[tool].toLocaleString("en-US")));
      }
    }
    const folder = `benchmarks/${version}/`;
    assert.deepEqual(JSON.parse(read(folder+"benchmarks.json")),bench);
    assert.equal(files.has(folder+"load-benchmarks.json"),Boolean(load));
    if (load) assert.deepEqual(JSON.parse(read(folder+"load-benchmarks.json")),load);
    for (const root of new Set([path.slice(1),"benchmarks/"+version+"/"])) {
      const overview = read(root+"index.html");
      assert.ok(!overview.includes('id="bench-data"'));
      for (const view of ["cli","flows"]) {
        const page = read(root+view+"/index.html");
        assert.ok(page.includes(folder+'benchmarks.json"'));
        assert.equal(page.includes(folder+'load-benchmarks.json"'),view==="flows" && Boolean(load));
        assert.ok(overview.includes(root+view+'/"'));
        assert.equal(page.includes('id="archive-filter"'), reports.length > 6);
        assert.equal(page.includes('class="archive-banner"'), version !== reports[0].version);
        for (const report of reports) assert.ok(page.includes(report.permalink+view+'/"'));
        const payload = JSON.parse(page.match(/<script[^>]+id="bench-data"[^>]*>(.*?)<\/script>/s)[1]);
        const engines = bench.engines.filter(e=>Boolean(e.sharedJvm)===(view==="flows"));
        const select = entries => Object.fromEntries(engines.filter(e=>e.id in entries).map(e=>[e.id, entries[e.id]]));
        assert.deepEqual(payload.engines, engines);
        assert.deepEqual(payload.workloads, bench.workloads.filter(w=>view==="cli" || !cliOnly.has(w.id))
          .map(w=>({...w,results:select(w.results),scripts:select(w.scripts)})));
        assert.deepEqual(payload.scaling, bench.scaling.map(p=>({...p,results:select(p.results)})));
      }
    }
    const lina = flows.find(e=>e.id.endsWith("lina")).id;
    const peer = flows.find(e=>e.id!==lina).id;
    const times = [bench.warmFlows.smallApiWorkload,...bench.workloads.filter(w=>!cliOnly.has(w.id))]
      .map(w=>w.results[peer].medianMs/w.results[lina].medianMs).sort((a,b)=>a-b);
    const ratio = (times[Math.floor((times.length-1)/2)]+times[Math.floor(times.length/2)])/2;
    const warm = html.match(/<section[^>]*id="warm-flows"[^>]*>(.*?)<\/section>/s)[1];
    assert.ok(warm.includes(`<strong>${ratio.toFixed(1)}×</strong>`));
    const stream = bench.workloads.find(w=>w.id==="json-stream").results.lina;
    const cli = cliPage.match(/<tr data-stream-tool="lina">(.*?)<\/tr>/s)[1];
    assert.ok(cli.includes(`<strong>${stream.medianMs.toFixed(1)} ms</strong>`));
    assert.ok(cli.includes(`<strong>${stream.rssMib} MiB</strong>`));
    assert.equal((html.match(/data-load-case=/g) ?? []).length,load ? 10 : 0);
  });

  if (load) test(`Lina ${version} covers both isolated runtimes and every client count`,()=>{
    assert.equal(load.smoke,false);
    assert.deepEqual(load.orders,{small:25,batch:50000,stream:250000});
    assert.equal(load.results.length,8);
    for (const profile of ["small","batch","stream","mixed"]) {
      const mixed = profile === "mixed";
      const runs = load.results.filter(r=>r.profile===profile);
      assert.equal(new Set(runs.map(r=>r.engine)).size,2);
      assert.ok(runs.some(r=>r.engine==="lina"));
      for (const {engine,versions,phases} of runs) {
        assert.deepEqual(versions,load.results[0].versions);
        assert.deepEqual(phases.map(p=>p.clients),mixed ? [4] : [1,4,8]);
        for (const phase of phases) {
          assert.equal(phase.seconds,mixed ? 300 : 15);
          assert.ok(phase.elapsed>=phase.seconds && phase.samples>=2*phase.seconds);
          // The archived RC2 report used a fixed pool of four.
          const defaultWorkers = versions.defaultWorkers ?? 4;
          assert.ok(Number.isInteger(defaultWorkers) && defaultWorkers > 0);
          assert.equal(phase.workerCount,engine==="lina" ? defaultWorkers : 0);
          assert.equal(phase.workersAtPeakMiB>0,engine==="lina");
          assert.ok(phase.meanMiB>0 && phase.meanMiB<=phase.peakMiB);
          assert.equal(phase.peakMiB,phase.jvmAtPeakMiB+phase.workersAtPeakMiB);
          assert.deepEqual(Object.keys(phase.byJob).sort(),mixed ? ["batch","small","stream"] : [profile]);
          assert.equal(Object.values(phase.byJob).reduce((sum,j)=>sum+j.count,0),phase.count);
          for (const m of [phase,...Object.values(phase.byJob),...phase.timeline]) {
            assert.ok(m.count>0 && m.p99>=m.p95 && m.p95>=m.p50 && m.p50>0);
            assert.equal(m.perSecond,m.count/(m.start===undefined ? phase.elapsed : 30));
          }
          assert.equal(phase.timeline.length,mixed ? 10 : 0);
          if (mixed) {
            assert.equal(phase.byJob.stream.count,Math.floor(phase.count/100));
            assert.equal(phase.byJob.small.count,phase.count-Math.floor(phase.count/10));
            assert.deepEqual(phase.timeline.map(t=>t.start),Array.from({length:10},(_,i)=>i*30));
            const drained = phase.count - phase.timeline.reduce((sum,t)=>sum+t.count,0);
            assert.ok(drained>=0 && drained<=phase.clients);
            assert.equal(Math.max(...phase.timeline.map(t=>t.peakMiB)),phase.peakMiB);
          }
        }
      }
    }
  });
}

test("only clean benchmark sources link to the connector commit", t => {
  const checkout = mkdtempSync(join(tmpdir(), "bench-source-"));
  t.after(() => rmSync(checkout, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", args, { cwd: checkout, encoding: "utf8" }).trim();
  git("init", "--quiet");
  writeFileSync(join(checkout, "pom.xml"), "connector");
  git("add", "pom.xml");
  git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "--no-gpg-sign", "-qm", "fixture");
  writeFileSync(join(checkout, "results.json"), "{}");
  assert.equal(connectorRevision(checkout), git("rev-parse", "HEAD"));
  mkdirSync(join(checkout, "src"));
  writeFileSync(join(checkout, "src/flow.xml"), "new flow");
  assert.equal(connectorRevision(checkout), null);
  rmSync(join(checkout, "src/flow.xml"));
  writeFileSync(join(checkout, "pom.xml"), "modified");
  assert.equal(connectorRevision(checkout), null);
});

test("a full run stages the pinned worker and detects a stale or damaged bundle", t=>{
  const work = mkdtempSync(join(tmpdir(),"bench-worker-"));
  t.after(()=>rmSync(work,{force:true,recursive:true}));
  const root = join(work,"src/main/resources/META-INF/lina-native");
  const system = {darwin:"macos",linux:"linux",win32:"windows"}[process.platform];
  const arch = {arm64:"aarch64",x64:"x86_64"}[process.arch];
  const name = process.platform==="win32" ? "lina.exe" : "lina";
  const host = system+"-"+arch;
  const binary = join(root,host,name);
  mkdirSync(join(root,host),{recursive:true});
  writeFileSync(binary,"test worker");
  const sourceSha256 = "b".repeat(64);
  const pin = {version:"1.0.0",revision:null,sourceSha256,sha256:{[host+"/"+name]:checksum(binary)}};
  const manifest = join(root,"workers.json");
  const xml = '<lina:config name="test"/>';
  writeFileSync(manifest,JSON.stringify(pin));
  const result = benchmarkWorker(work,xml,work);
  assert.equal(result.workerVersion,pin.version);
  assert.equal(result.sourceSha256,sourceSha256);
  assert.equal(result.bundled,true);
  assert.equal(checksum(join(work,name)),result.workerSha256);
  assert.throws(()=>benchmarkWorker(work,'<lina:config serveBinary="relative"/>'),/absolute/);
  writeFileSync(manifest,JSON.stringify({...pin,sourceSha256:""}));
  assert.throws(()=>benchmarkWorker(work,xml),/metadata/);
  writeFileSync(manifest,JSON.stringify({...pin,sourceSha256:undefined,revision:"c".repeat(40)}));
  assert.equal(benchmarkWorker(work,xml).revision,"c".repeat(40));
  writeFileSync(binary,"different worker");
  assert.throws(()=>benchmarkWorker(work,xml),/checksum/);
});

test("small requests without a baseline retain the paired measurements",()=>{
  const requests = reports.find(r=>r.requests?.workers.earlier).requests;
  const rows = requests.rows.map(({earlier, ...row})=>row);
  const chart = summarize({ ...requests, rows, workers: { lina: requests.workers.lina } });
  assert.equal(chart.hasEarlier,false);
  const expected = summarize(requests);
  for (const row of expected.rows) {
    for (const stat of Object.values(row.stats)) delete stat.earlier;
  }
  assert.deepEqual(chart.rows,expected.rows);
});

test("every small request point has four paired rounds and a downloadable source",()=>{
  for (const { version, requests, load, path } of reports) {
    const page = read(path.slice(1)+"flows/index.html");
    assert.equal(/<section\b[^>]*\bid="small-requests"/.test(page), Boolean(requests));
    if (!requests) continue;
    assert.deepEqual(JSON.parse(read("benchmarks/"+version+"/small-requests.json")),requests);
    assert.deepEqual(requests.rounds,["A","B","C","D"]);
    for (const round of requests.rounds) {
      assert.deepEqual([...requests.roundOrder[round]].sort(),Object.keys(requests.engineNames).sort());
    }
    assert.equal(requests.latencyUnit,"ms");
    assert.equal(requests.workers.lina.sha256,load.workerSha256);
    const hasEarlier = Boolean(requests.workers.earlier);
    if (hasEarlier) assert.notEqual(requests.workers.earlier.sha256,requests.workers.lina.sha256);
    assert.equal(page.includes('id="request-baseline"'),hasEarlier);
    assert.equal(page.includes('id="request-earlier-row" hidden'),hasEarlier);
    assert.doesNotMatch(page, /id="request-baseline"[^>]*checked|Before tuning|Earlier RC/);
    assert.ok(page.includes('id="request-delta"'));
    const graph = JSON.parse(page.match(/<script[^>]+id="request-data"[^>]*>(.*?)<\/script>/s)[1]);
    assert.equal(graph.hasEarlier,hasEarlier);
    assert.doesNotMatch(page,/cases won|native code in JVM|Lina led|request-leads/);
    assert.equal(graph.rounds,requests.rounds.length);
    assert.equal(graph.rows.length,requests.rows.length);
    const cases = new Set();
    for (const [i,row] of requests.rows.entries()) {
      const { clients, orders, input } = row;
      const point = graph.rows[i];
      const id = clients+"/"+(orders ?? input.name);
      assert(!cases.has(id),id);
      cases.add(id);
      assert.equal(input.verified,100);
      assert.equal(input.inputs,100);
      assert.match(input.inputsSha256,/^[a-f0-9]{64}$/);
      assert(input.maxBytes>=input.minBytes && input.minBytes>0);
      assert.equal(point.clients,clients);
      assert.equal(point.orders,orders);
      assert.equal(point.minBytes,input.minBytes);
      assert.equal(point.maxBytes,input.maxBytes);
      const metrics = ["perSecond","p50","p95","p99","peakMiB"];
      assert.equal(Boolean(row.earlier),hasEarlier);
      for (const name of hasEarlier ? ["lina","peer","earlier"] : ["lina","peer"]) {
        const series = row[name];
        assert.equal(series.length,requests.rounds.length);
        for (const run of series) {
          assert(run.count>0 && run.perSecond>0 && run.peakMiB>0);
          assert(run.p50>0 && run.p50<=run.p95 && run.p95<=run.p99);
          assert(run.elapsed>=requests.seconds && Math.abs(run.count-run.perSecond*run.elapsed)<1e-5);
          assert(run.samples>=30 && run.externalCpu.busy>=0 && run.externalCpu.busy<=1);
        }
        for (const key of metrics) {
          const sorted = series.map(run=>run[key]).sort((a,b)=>a-b);
          const factor = ["p50","p95","p99"].includes(key) ? 1000 : 1;
          assert.equal(point.stats[key][name],(sorted[1]+sorted[2])/2*factor,id+" "+key+" "+name);
        }
      }
    }
    const sizes = requests.rows.flatMap(row=>row.orders===null ? [] : [row.orders]);
    const intro = page.match(/<p[^>]+id="request-task"[^>]*>(.*?)<\/p>/s)[1];
    assert.ok(intro.includes(`${Math.min(...sizes)} to ${Math.max(...sizes)} orders`));
    assert.ok(intro.includes(`median of ${requests.rounds.length} rounds`));
    assert.ok(intro.includes("throughput, response time or memory"));
    for (const n of [1,4,8]) {
      const sizes = requests.rows.filter(r=>r.clients===n && r.orders!==null).map(r=>r.orders);
      assert.deepEqual(sizes,n===1 ? [1,2,3,4,5,6,7,8,9,10,15,20,25] : [1,5,9,10,11,12,13,14,15,16,18,20,25]);
    }
    assert.deepEqual(requests.rows.filter(r=>r.orders===null).map(r=>r.input.name),["One digit","Line item","Single order"]);
  }
});

test("the lists on the home page agree with their sources", () => {
  assert.deepEqual(shown.map(item => item.id).sort(),formats.map(format => format.name).sort());
  for (const {name,page} of guides) assert.ok(read(page.slice(1)+"index.html").includes(`>${name}</h1>`),name);
  const home = read("index.html");
  const lead = home.match(/<p class="lead">([^<]+)<\/p>/)[1];
  const description = home.match(/<meta name="description" content="([^"]+)"/)[1];
  for (const {name} of platforms) {
    assert.ok(lead.includes(name), name);
    assert.ok(description.includes(name), name);
  }
});

test("the home page shows the measured times of jobs without streaming", () => {
  const home = read("index.html");
  const { bench } = reports[0], [, peer] = bench.engines.map(engine => engine.id);
  const text = value => value.toLocaleString("en-US",{maximumFractionDigits: value < 100 ? 1 : 0});
  const cases = [...home.matchAll(/<div data-case="([^"]+)".*?<\/table>/gs)];
  assert.ok(cases.length > 0);
  for (const [table,id] of cases) {
    const { results, scripts } = bench.workloads.find(item => item.id === id);
    const rows = [...table.matchAll(/<tr data-tool="([^"]+)".*?<\/tr>/gs)];
    assert.deepEqual(rows.map(([,tool]) => tool).sort(),[peer,"jq","jsonata","lina","xsltproc"].filter(tool => results[tool]).sort());
    for (const [row,tool] of rows) {
      assert.ok(!/streaming\s*=\s*true/.test(scripts[tool]),`${id} ${tool}`);
      assert.ok(row.includes(`${text(results[tool].medianMs)}</span> ms<`),tool);
      assert.ok(row.includes(`>${text(results[tool].rssMib)} MiB<`),tool);
    }
    const ratio = text(results[peer].medianMs/results.lina.medianMs);
    assert.equal(home.match(new RegExp(`data-run="${id}".*?<b[^>]*>([^<]+)</b>`,"s"))[1],`${ratio}×`);
  }
  assert.ok(home.includes(`50,000 orders in ${Math.round(bench.workloads.find(item => item.id === "json-filter").results.lina.medianMs)} ms`));
});

test("the n8n workflow runs the order and script shown in the SAP walkthrough", () => {
  const sales = examplesOfFile("src/content/docs/examples/n8n-sap.md").get("sales");
  const picks = examplesOfFile("src/content/docs/examples/kafka-camel.md").get("picks");
  const workflow = JSON.parse(read("examples/sap-order.json"));
  const [trigger, order, transform] = workflow.nodes;
  assert.equal(trigger.type, "n8n-nodes-base.manualTrigger");
  assert.equal(order.parameters.jsonOutput, sales.inputs[0].code);
  assert.equal(picks.inputs[0].code, sales.inputs[0].code);
  assert.equal(transform.type, "n8n-nodes-lina.lina");
  assert.equal(transform.parameters.script, sales.script.code);
});
