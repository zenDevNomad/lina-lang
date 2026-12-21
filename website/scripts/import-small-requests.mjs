// Compact a completed small-request experiment for the static benchmark page.
// Usage: node website/scripts/import-small-requests.mjs /path/to/experiment [output.json]
import assert from "node:assert/strict";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [, , directory, output = join(import.meta.dirname, "../src/generated/small-requests.json")] = process.argv;
assert(directory, "Pass the experiment directory containing trials/ and documents/trials/");
const rounds = ["A", "B", "C", "D"];
// Any baseline trial opts the entire experiment in, so incomplete runs still fail.
const hasEarlier = ["trials", "documents/trials"].some(path =>
  readdirSync(join(directory, path)).some(file => file.endsWith("-before.json")));
const series = { lina: "after", peer: "dw" };
if (hasEarlier) series.earlier = "before";
const roundOrder = {};
const cases = new Map();
const workers = {};
const dates = [];
let environment;
for (const group of ["c1", "c4", "x4", "c8", "x8", "values"]) {
  const values = group === "values";
  const clients = values ? 1 : Number(group.slice(1));
  for (const [index, round] of rounds.entries()) {
    const starts = [];
    for (const [key, engine] of Object.entries(series)) {
      const file = (values ? "c1" : group) + "-" + round + "-" + engine + ".json";
      const report = JSON.parse(readFileSync(join(directory, values ? "documents" : "", "trials", file), "utf8"));
      const { cpu, cores, ramGiB, arch, platform, workerVersion, workerSha256, warmup, intervalMs } = report;
      const [run] = report.results;
      const host = { cpu, cores, ramGiB, arch, platform, workerVersion, warmup, intervalMs, versions: run.versions };
      environment ??= host;
      assert.deepEqual(host, environment, file);
      assert(!report.smoke && report.results.length === 1 && run.profile === "small", file);
      assert.equal(run.engine, key === "peer" ? "dw" : "lina", file);
      assert(Number.isFinite(Date.parse(report.measuredAt)), file);
      starts.push({ key, time: Date.parse(report.measuredAt) });
      dates.push(report.measuredAt);
      if (key !== "peer") {
        assert.match(workerSha256, /^[0-9a-f]{64}$/);
        const identity = { sha256: workerSha256, bundled: report.bundled === true };
        if (report.sourceSha256) identity.sourceSha256 = report.sourceSha256;
        workers[key] ??= identity;
        assert.deepEqual(workers[key], identity, file);
      }
      for (const phase of run.phases) {
        const { count, perSecond, elapsed, p50, p95, p99, peakMiB, samples, externalCpu } = phase;
        assert(phase.clients === clients && phase.seconds === 15 && elapsed >= 15, file);
        assert(samples >= 30 && peakMiB > 0 && 0 < p50 && p50 <= p95 && p95 <= p99, file);
        assert(externalCpu.busy >= 0 && externalCpu.busy <= 1, file);
        assert(count > 0 && Math.abs(count - perSecond * elapsed) < 1e-5, file);
        assert.equal(phase.workerCount, key === "peer" ? 0 : run.versions.defaultWorkers, file);
        const id = values ? phase.caseId : phase.orders;
        const input = report.rotation[id];
        assert(input.inputs === 100 && input.verified === 100 && input.distinctResults > 1, file);
        const name = values ? "value-" + id : clients + "-" + id;
        if (!cases.has(name)) {
          const trials = Object.fromEntries(Object.keys(series).map(key => [key, []]));
          cases.set(name, { clients, orders: values ? null : id, input, ...trials });
        }
        const row = cases.get(name);
        assert.deepEqual(row.input, input, file);
        assert.equal(row[key].length, index, "Missing or duplicate round in " + file);
        row[key].push({ count, elapsed, perSecond, p50, p95, p99, peakMiB, samples, externalCpu });
      }
    }
    const order = starts.sort((a, b) => a.time - b.time).map(r => r.key);
    roundOrder[round] ??= order;
    assert.deepEqual(order, roundOrder[round], group + " round " + round);
  }
}
if (hasEarlier) assert.notEqual(workers.lina.sha256, workers.earlier.sha256);
const rows = [...cases.values()].sort((a, b) => (a.orders ? a.clients : 9) - (b.orders ? b.clients : 9) || a.orders - b.orders);
for (const row of rows) {
  for (const key of Object.keys(series)) assert.equal(row[key].length, rounds.length);
}
assert.equal(rows.length, 42);
dates.sort();
const engineNames = { lina: "Lina " + environment.workerVersion, peer: "DataWeave " + environment.versions.dw };
if (hasEarlier) engineNames.earlier = "Lina " + environment.workerVersion + " before small-request optimizations";
const data = { ...environment, engineNames, workers, startedAt: dates[0], lastRunAt: dates.at(-1),
  rounds, roundOrder, seconds: 15, elapsedUnit: "s", latencyUnit: "ms",
  externalCpuNote: "Percent CPU outside the test JVM and its workers. One core equals 100%. The busy field gives the fraction of samples above 150%.",
  rows };
writeFileSync(output, JSON.stringify(data, null, 2) + "\n");
console.log("Imported", rows.length, "cases with", rounds.length, "paired rounds into", output);
