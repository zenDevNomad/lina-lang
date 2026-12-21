import type { reports } from "../benchmarks.mjs";

type Report = NonNullable<(typeof reports)[number]["requests"]>;
type Row = Report["rows"][number];
type Runs = Row["lina"];
// Preserve the distinction between named single values and order arrays.
type TrialRow<T> = T extends Row ? Omit<T, "earlier"> & { earlier?: Runs } : never;
export type Experiment = Pick<Report, "versions" | "workerVersion" | "warmup" | "seconds" | "intervalMs" | "rounds"> & {
  workers: Pick<Report["workers"], "lina">;
  rows: TrialRow<Row>[];
};
export type Series = "lina" | "peer" | "earlier";
export const metrics = {
  perSecond: { label: "Throughput", unit: "Requests per second", subject: "throughput" },
  p50: { label: "p50", unit: "Median latency (µs)", subject: "median latency" },
  p95: { label: "p95", unit: "95th percentile (µs)", subject: "p95 latency" },
  p99: { label: "p99", unit: "99th percentile (µs)", subject: "p99 latency" },
  peakMiB: { label: "Peak RSS", unit: "Peak memory (MiB)", subject: "peak memory" },
} as const;
export type Metric = keyof typeof metrics;

type Stats = { lina: number; peer: number; earlier?: number };

function median(runs: Runs, metric: Metric) {
  const values = runs.map(run => run[metric]).sort((a, b) => a - b);
  const mid = Math.floor(values.length / 2);
  const value = values.length % 2 ? values[mid] : (values[mid - 1] + values[mid]) / 2;
  // The reports record latency in milliseconds. Use microseconds at this scale.
  return metric === "p50" || metric === "p95" || metric === "p99" ? value * 1000 : value;
}

// Only the medians enter the page. The download keeps every round.
export function summarize(experiment: Experiment) {
  const rounds = experiment.rounds.length;
  const hasEarlier = experiment.rows.every(row => row.earlier?.length === rounds);
  const rows = experiment.rows.map(({ clients, orders, input, lina, peer, earlier }) => {
    const stats = {} as Record<Metric, Stats>;
    for (const metric of Object.keys(metrics) as Metric[]) {
      stats[metric] = { lina: median(lina, metric), peer: median(peer, metric) };
      if (hasEarlier && earlier) stats[metric].earlier = median(earlier, metric);
    }
    const label = orders === null ? input.name : orders + (orders === 1 ? " order" : " orders");
    return { clients, orders, label, minBytes: input.minBytes, maxBytes: input.maxBytes, stats };
  });
  return { rounds, rows, hasEarlier };
}
export type ChartData = ReturnType<typeof summarize>;
export type Point = ChartData["rows"][number];
