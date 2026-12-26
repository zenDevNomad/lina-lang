import { benchmarkWorker, connectorRevision } from "./benchmark-worker.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { cpus, tmpdir, totalmem } from "node:os";
import { join, resolve } from "node:path";
import { generateOrders } from "./benchmark-orders.mjs";

const connector = resolve(process.env.MULE_CONNECTOR_DIR ?? join(import.meta.dirname, "../../../mule-lina-connector"));
const smoke = process.argv.includes("--smoke");
const output = resolve(process.argv.slice(2).find(arg => !arg.startsWith("--")) ??
  join(connector, smoke ? "target/mule-load-smoke.json" : "target/mule-load.json"));
const work = mkdtempSync(join(tmpdir(), "mule-load-"));
const classes = join(connector, "target/test-classes");
const config = `load-${process.pid}.xml`;
const read = path => readFileSync(path, "utf8");
const xml = read(join(connector, "src/test/resources/bench-mule-config.xml"));
const worker = benchmarkWorker(connector, xml);
const sizes = { small: 25, batch: 50000, stream: 250000 };
const warmup = smoke ? 1 : 6;
const intervalMs = 250;

// Load only the measured engine. Remove the serial benchmark's override
// so the connector sizes its pool for the processors visible to Mule.
function isolatedXml(engine) {
  const flows = xml.replace(/<flow name="([^"]+)">[\s\S]*?<\/flow>/g,
    (flow, name) => [engine + "-json-filter", engine + "-json-stream"].includes(name) ? flow : "");
  return engine === "dw" ? flows.replace(/<lina:config\b[^>]*\/>/, "") : flows.replace('servePoolSize="2"', "");
}

function verify(name) {
  const orders = JSON.parse(read(join(work, name + ".json")));
  const expected = orders.filter(o => o.status === "paid" && o.total >= 100).map(o => ({
    id: o.id, region: o.region, total: o.total, ...(name === "stream" ? {} : { itemCount: o.items.length }),
  }));
  assert.deepEqual(JSON.parse(read(join(work, name + ".out"))), expected, name + " output mismatch");
}

function sample(pid) {
  const time = Date.now();
  const processes = execFileSync("ps", ["-axo", "pid=,ppid=,rss="], { encoding: "utf8" })
    .trim().split("\n").map(line => line.trim().split(/\s+/).map(Number));
  const jvm = processes.find(([id]) => id === pid);
  if (!jvm) return;
  const children = processes.filter(([, parent]) => parent === pid);
  const workers = children.reduce((sum, p) => sum + p[2], 0);
  return { time, workers: children.map(p => p[0]), jvmMiB: jvm[2] / 1024, workerMiB: workers / 1024,
    totalMiB: (jvm[2] + workers) / 1024 };
}

function stats(requests, seconds) {
  assert(requests.length, "Empty measurement window");
  const times = requests.map(r => r.ms).sort((a, b) => a - b);
  const percentile = p => times[Math.ceil(times.length * p) - 1];
  return { count: times.length, perSecond: times.length / seconds,
    p50: percentile(.5), p95: percentile(.95), p99: percentile(.99) };
}

function summarize(clients, memory, jobs, seconds) {
  const file = join(work, clients + ".tsv");
  const epoch = Number(read(file));
  const requests = [];
  for (let client = 0; client < clients; client++) {
    for (const line of read(file + "." + client).trim().split("\n")) {
      const [name, end, latency] = line.split("\t");
      assert(jobs.includes(name) && end > 0 && latency > 0, "Invalid request measurement");
      requests.push({ name, end: end / 1e9, ms: latency / 1e6 });
    }
  }
  // Count every issued request and include drain time in the denominator.
  const elapsed = requests.reduce((max, r) => Math.max(max, r.end), seconds);
  const samples = memory.filter(s => s.time >= epoch && s.time < epoch + seconds * 1000);
  assert(samples.length >= seconds * 2, "Insufficient RSS samples");
  const total = stats(requests, elapsed);
  const byJob = Object.fromEntries(jobs.map(name => [name,
    jobs.length === 1 ? total : stats(requests.filter(r => r.name === name), elapsed)]));
  const timeline = [];
  for (let t = 0; t + 30 <= seconds; t += 30) {
    const window = samples.filter(s => s.time >= epoch + t * 1000 && s.time < epoch + (t + 30) * 1000);
    assert(window.length >= 60, "Insufficient RSS samples in timeline");
    timeline.push({ start: t, ...stats(requests.filter(r => r.end >= t && r.end < t + 30), 30),
      peakMiB: Math.max(...window.map(s => s.totalMiB)) });
  }
  const peak = samples.reduce((a, b) => a.totalMiB >= b.totalMiB ? a : b);
  return { clients, seconds, elapsed, ...total, byJob, timeline, samples: samples.length,
    meanMiB: samples.reduce((sum, s) => sum + s.totalMiB, 0) / samples.length,
    peakMiB: peak.totalMiB, jvmAtPeakMiB: peak.jvmMiB, workersAtPeakMiB: peak.workerMiB,
    workerCount: new Set(samples.flatMap(s => s.workers)).size };
}

async function run(profile, engine) {
  const mixed = profile === "mixed";
  const seconds = smoke ? (mixed ? 6 : 2) : (mixed ? 300 : 15);
  const jobs = mixed ? Object.keys(sizes) : [profile];
  writeFileSync(join(classes, config), isolatedXml(engine));
  const runtimePath = join(work, "runtime.json");
  for (const n of [1, 4, 8]) rmSync(join(work, n + ".tsv"), { force: true });
  rmSync(runtimePath, { force: true });
  for (const name of jobs) rmSync(join(work, name + ".out"), { force: true });
  console.log(new Date().toISOString(), profile, engine);
  const child = spawn("./mvnw", ["-B", "-ntp", "test", "-Dtest=MuleLoadBenchmarks", "-DrunMuleBench=true",
    "-Dmule.test.timeoutSecs=900", "-DmuleBenchDir=" + work, "-Dload.config=" + config, "-Dload.engine=" + engine,
    "-Dload.profile=" + profile, "-Dload.seconds=" + seconds, "-Dload.warmup=" + warmup],
    { cwd: connector, stdio: ["ignore", "pipe", "inherit"] });
  let runtime, failure;
  createInterface({ input: child.stdout }).on("line", line => {
    console.log(line);
    if (line.includes("AbstractEventContext: The event consumer")) failure = new Error(line);
  });
  const memory = [];
  const timer = setInterval(() => {
    try {
      if (!existsSync(runtimePath)) return;
      runtime ??= JSON.parse(read(runtimePath));
      const point = sample(runtime.pid);
      if (point) memory.push(point);
    } catch (error) {
      failure = error;
    }
  }, intervalMs);
  try {
    const [code] = await once(child, "close");
    assert.equal(code, 0, "Mule load test failed");
    if (failure) throw failure;
  } finally {
    clearInterval(timer);
  }
  for (const name of jobs) verify(name);
  const phases = (mixed ? [4] : [1, 4, 8]).map(n => summarize(n, memory, jobs, seconds));
  for (const phase of phases) {
    assert.equal(phase.workerCount, engine === "dw" ? 0 : runtime.defaultWorkers, "Unexpected child process count");
    console.log("Verified", profile, engine, phase.clients, phase.count, phase.perSecond, phase.peakMiB);
  }
  const { pid, ...versions } = runtime;
  return { profile, engine, versions, phases };
}

const report = { measuredAt: new Date().toISOString(), smoke, cpu: cpus()[0].model, cores: cpus().length,
  ramGiB: totalmem() / 2 ** 30, platform: process.platform, arch: process.arch, ...worker, connectorRevision: connectorRevision(connector),
  orders: sizes, warmup, intervalMs, results: [] };
try {
  mkdirSync(classes, { recursive: true });
  for (const [name, count] of Object.entries(sizes)) {
    writeFileSync(join(work, name + ".json"), JSON.stringify(generateOrders(count)) + "\n");
  }
  for (const [i, profile] of [...Object.keys(sizes), "mixed"].entries()) {
    for (const engine of i % 2 ? ["lina", "dw"] : ["dw", "lina"]) {
      const result = await run(profile, engine);
      if (report.results.length) assert.deepEqual(result.versions, report.results[0].versions);
      report.results.push(result);
      writeFileSync(output + ".partial", JSON.stringify(report, null, 2) + "\n");
    }
  }
  assert.equal(connectorRevision(connector), report.connectorRevision, "Connector changed during the load test");
  renameSync(output + ".partial", output);
  console.log("Wrote", output);
} finally {
  rmSync(join(classes, config), { force: true });
  rmSync(work, { recursive: true, force: true });
}
