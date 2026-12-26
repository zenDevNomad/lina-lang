import type { reports } from "../benchmarks.mjs";
import { summarize } from "./small-requests";

type BenchStats = { medianMs: number; rssMib: number | null; runs: number[] };
type Results = Partial<Record<string, BenchStats>>;

export function stats(results: Results, id: string): BenchStats {
  const value = results[id];
  if (!value) throw new Error(`Missing benchmark for ${id}`);
  return value;
}

export function median(values: number[]) {
  const sorted = values.slice().sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

export const fmtMs = (ms: number) => ms >= 1000 ? `${(ms / 1000).toFixed(2)} s` : `${ms.toFixed(ms < 2 ? 2 : 1)} ms`;

/**
 * The streaming cases with the command-line tools that read one record at a time in them. All of
 * them do so with NDJSON. A JSON array needs a streaming reader, or it is loaded completely first.
 */
export function streaming({ workloads, engines }: (typeof reports)[number]["bench"]) {
  return [{ id: "json-stream", title: "JSON array" }, { id: "ndjson-stream", title: "NDJSON" }].flatMap(({ id, title }) => {
    const workload = workloads.find(w => w.id === id);
    if (!workload) return [];
    const scripts: Partial<Record<string, string>> = workload.scripts;
    const rows = engines
      .filter(e => !e.sharedJvm && (id === "ndjson-stream" ? e.id in scripts : scripts[e.id]?.includes("streaming=true")))
      .map(e => {
        const { medianMs, rssMib } = stats(workload.results, e.id);
        return { id: e.id, name: e.name.split(" (")[0], medianMs, rssMib: rssMib! };
      });
    return [{ id, title, rows: rows.sort((a, b) => a.medianMs - b.medianMs) }];
  });
}

export function benchmarkSummary({ bench, requests, load }: (typeof reports)[number], linaId: string, peerId: string) {
  const transforms = bench.workloads.filter(w => peerId in w.results);
  const runtime = bench.warmFlows;
  const flowRows = [runtime.smallApiWorkload, ...transforms].map(w => ({
    ...w, peer: stats(w.results, peerId), lina: stats(w.results, linaId),
  }));
  const flowRatio = median(flowRows.map(row => row.peer.medianMs / row.lina.medianMs));
  const streamCase = transforms.find(w => w.id === "json-stream")!;
  const rows = "rows" in streamCase ? streamCase.rows : load?.orders.stream;
  if (typeof rows !== "number" || rows <= 0) throw new Error("Missing streaming input size");
  return {
    transforms, runtime, flowRows, flowRatio, streamCase, streamLina: streamCase.results.lina,
    streamOrders: rows.toLocaleString("en-US"),
    small: requests ? summarize(requests) : null,
  };
}
