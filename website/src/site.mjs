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

/** The CLI archives are published on the Railway origin. */
export const production = "https://lina-lang.up.railway.app";
