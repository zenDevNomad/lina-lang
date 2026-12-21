import { reports } from "../../../benchmarks.mjs";

export function getStaticPaths() {
  return reports.flatMap(({ version, requests }) => requests
    ? [{ params: { version }, props: { requests } }]
    : []);
}

export function GET({ props }: { props: { requests: unknown } }) {
  return Response.json(props.requests);
}
