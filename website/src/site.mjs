// Local builds use the documentation source prefix. The Pages workflow sets
// SITE_BASE to the repository name. For a preview at the root, use
//
//   SITE_URL=https://docs.example.org SITE_BASE=/ npm run build
export const site = process.env.SITE_URL ?? "https://zendevnomad.github.io";
export const base = process.env.SITE_BASE ?? "/lina";

/** A site-relative path with the base in front: `withBase("/playground/")`. */
export function withBase(path) {
  return `${base.replace(/\/$/, "")}${path}`;
}

export const github = "https://github.com/zenDevNomad/lina-lang";
export const navigation = [
  ["Playground", "/playground/"],
  ["Tutorial", "/tutorial/"],
  ["Docs", "/getting-started/quickstart/"],
  ["Functions", "/reference/"],
];

/** The CLI archives are published on the production origin. */
export const production = "https://lina.ralsr.de";

export const headline = ["Give every system", "the data it expects."];

/** The same link preview image accompanies the site and the documentation. */
export const socialImage = [
  { property: "og:image", content: new URL(withBase("/og.png"), site).href },
  { property: "og:image:width", content: "1200" },
  { property: "og:image:height", content: "630" },
  { property: "og:image:alt", content: "Lina. " + headline.join(" ") + " A machine of three cogs. Balls go in, and cubes come out." },
];
