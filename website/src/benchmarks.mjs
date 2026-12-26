import current from "./generated/benchmarks.json" with { type: "json" };
import v010 from "./generated/benchmarks/0.1.0/benchmarks.json" with { type: "json" };
import v010Load from "./generated/benchmarks/0.1.0/load-benchmarks.json" with { type: "json" };
import v010Requests from "./generated/benchmarks/0.1.0/small-requests.json" with { type: "json" };
import rc4 from "./generated/benchmarks/0.1.0-rc4/benchmarks.json" with { type: "json" };
import rc3 from "./generated/benchmarks/0.1.0-rc3/benchmarks.json" with { type: "json" };
import rc3Load from "./generated/benchmarks/0.1.0-rc3/load-benchmarks.json" with { type: "json" };
import rc3Requests from "./generated/benchmarks/0.1.0-rc3/small-requests.json" with { type: "json" };
import rc2 from "./generated/benchmarks/0.1.0-rc2/benchmarks.json" with { type: "json" };
import rc2Load from "./generated/benchmarks/0.1.0-rc2/load-benchmarks.json" with { type: "json" };

// Keep optional experiments with the version they measured.
export const reports = [
  { bench: current, load: null, requests: null, inlinePlans: true },
  { bench: v010, load: v010Load, requests: v010Requests, inlinePlans: true },
  { bench: rc4, load: null, requests: null, inlinePlans: true },
  { bench: rc3, load: rc3Load, requests: rc3Requests, inlinePlans: true },
  { bench: rc2, load: rc2Load, requests: null, inlinePlans: false },
].map(({ bench, load, requests, inlinePlans }, index) => {
  const cli = bench.engines.find(e => e.id === "lina");
  const version = cli?.version.split(" ")[0];
  const worker = bench.warmFlows;
  const { hardware } = bench;
  if (!version || ("workerSha256" in worker &&
      (!("sha256" in cli) || worker.workerSha256 !== cli.sha256 || worker.workerVersion !== version))) {
    throw new Error("CLI and flow benchmarks must use the same executable");
  }
  if (load && (load.smoke || ("connectorRevision" in load && worker.connectorRevision !== load.connectorRevision) || hardware.cpu !== load.cpu || hardware.cores !== load.cores ||
      hardware.arch !== load.arch || hardware.ramGb !== load.ramGiB || worker.workerRevision !== load.revision ||
      (!load.revision && !("workerSha256" in load)) ||
      ("workerSha256" in load && (!("workerSha256" in worker) || worker.workerSha256 !== load.workerSha256 ||
        worker.bundled !== load.bundled || ("sourceSha256" in worker ? worker.sourceSha256 : undefined) !== load.sourceSha256 ||
        load.workerVersion !== version)))) {
    throw new Error("Incomplete or mismatched load tests for Lina " + version);
  }
  if (requests && (!load || requests.workerVersion !== version || requests.cpu !== load.cpu || requests.arch !== load.arch ||
      requests.cores !== load.cores || requests.ramGiB !== load.ramGiB || requests.platform !== load.platform ||
      load.results.some(run => Object.entries(requests.versions).some(([key, value]) => run.versions[key] !== value)) ||
      requests.workers.lina.bundled !== Boolean(load.bundled) || requests.workers.lina.sourceSha256 !== load.sourceSha256 ||
      requests.workers.lina.sha256 !== load.workerSha256)) {
    throw new Error("Small-request trials do not match the benchmark build for Lina " + version);
  }
  const permalink = `/benchmarks/${version}/`;
  const path = index === 0 ? "/benchmarks/" : permalink;
  return { version, path, permalink, bench, load, requests, inlinePlans };
});
if (new Set(reports.map(r => r.version)).size !== reports.length) {
  throw new Error("Duplicate Lina benchmark version");
}
