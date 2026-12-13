// Every page as Markdown, next to its HTML: /lina/guide/strings/ is also
// /lina/guide/strings.md, and the home page is /lina/index.md. The "Copy as
// Markdown" button on each page reads these.
import type { APIRoute, GetStaticPaths } from "astro";
import { getCollection } from "astro:content";

export const getStaticPaths = (async () => {
  const docs = await getCollection("docs", (entry) => entry.id !== "404");
  return docs.map((entry) => ({ params: { slug: entry.id }, props: { entry } }));
}) satisfies GetStaticPaths;

export const GET: APIRoute = ({ props }) => {
  const { data, body = "" } = props.entry;
  // MDX imports are for the HTML page only.
  const text = body.replace(/^import .* from ".*";?\n/gm, "").trim();
  const lead = data.description ? `${data.description}\n\n` : "";
  return new Response(`# ${data.title}\n\n${lead}${text}\n`, {
    headers: { "Content-Type": "text/markdown; charset=utf-8" },
  });
};
