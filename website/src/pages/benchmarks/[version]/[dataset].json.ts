import { reports } from "../../../benchmarks.mjs";

export function getStaticPaths() {
  return reports.flatMap(({ version, bench, load, requests }) => {
    const datasets = { benchmarks: bench, "load-benchmarks": load, "small-requests": requests };
    return Object.entries(datasets).flatMap(([dataset, data]) =>
      data ? [{ params: { version, dataset }, props: { data } }] : []);
  });
}

export function GET({ props }: { props: { data: unknown } }) {
  return Response.json(props.data);
}
