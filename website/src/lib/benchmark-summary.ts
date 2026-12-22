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

export function benchmarkSummary({ bench, requests, load }: (typeof reports)[number], linaId: string, peerId: string) {
  const transforms = bench.workloads.filter(w => w.id !== "startup");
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
    streamingCheck: "streamingCheck" in bench ? bench.streamingCheck : null,
    small: requests ? summarize(requests) : null,
  };
}
