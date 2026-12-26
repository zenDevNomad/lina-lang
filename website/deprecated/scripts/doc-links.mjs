// The links of the documents that the site copies from docs/: gen-spec.mjs
// copies docs/spec and gen-reference.mjs docs/error-codes.md, and both
// rewrite each relative link with `siteLink`:
//
// - a link to a chapter of docs/spec becomes its page under
//   /lina/reference/spec/, which keeps the chapter's sections;
// - a link to another document the site has a page for becomes that page,
//   unless it names a section the page does not have: only the copied pages
//   keep a document's sections, and the others are written for the site, so
//   a link to one of the document's sections goes to the document on GitHub;
// - a link to any other file of the repository goes to the file on GitHub.
//
// A link to a file that does not exist, or to a section a Markdown file on
// GitHub does not have, fails the generator: the link validator of the
// build checks only the site's own pages.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize, relative } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
export const GITHUB = "https://github.com/zenDevNomad/lina-lang/blob/main/";
const SPEC = "/lina/reference/spec/";

// Documents outside docs/spec that the site has a page for (paths relative
// to the repository). `copied` marks a page generated from the document,
// which has its sections. A link whose text is the file name gets the
// page's name instead.
const SITE_PAGES = {
  "docs/testing.md": { url: "/lina/tools/testing/", name: "Testing" },
  "docs/cli.md": { url: "/lina/tools/cli/", name: "Command line" },
  "docs/error-codes.md": { url: "/lina/reference/error-codes/", name: "Error codes", copied: true },
  "docs/hosts.md": { url: "/lina/embedding/", name: "Embedding" },
  "docs/reference/stdlib.md": { url: "/lina/reference/stdlib/", name: "Standard library" },
  "docs/stability.md": { url: "/lina/reference/stability/", name: "Versioning and stability" },
};

const sections = new Map();

/** The anchors GitHub gives the headings of a Markdown file, and its `<a id>` keys. */
function anchorsOf(file) {
  if (sections.has(file)) return sections.get(file);
  const anchors = new Set();
  const seen = new Map();
  let fence = null;
  for (const line of readFileSync(join(repo, file), "utf8").split("\n")) {
    const open = /^\s*(`{3,}|~{3,})/.exec(line);
    if (open && (fence === null || (open[1][0] === fence[0] && open[1].length >= fence.length))) {
      fence = fence === null ? open[1] : null;
      continue;
    }
    if (fence !== null) continue;
    for (const key of line.matchAll(/<a id="([^"]+)"><\/a>/g)) anchors.add(key[1]);
    const heading = /^#{1,6}\s+(.*?)\s*$/.exec(line);
    if (!heading) continue;
    const slug = heading[1]
      .replace(/<a id="[^"]+"><\/a>/g, "")
      .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
      .trim()
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\p{M} _-]/gu, "")
      .replace(/ /g, "-");
    const count = seen.get(slug) ?? 0;
    seen.set(slug, count + 1);
    anchors.add(count ? `${slug}-${count}` : slug);
  }
  sections.set(file, anchors);
  return anchors;
}

/**
 * The link `[text](url)` of a document in the directory `from` (absolute)
 * as it appears on the site; `where` names the line for errors.
 */
export function siteLink(text, url, from, where) {
  if (/^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith("#") || url.startsWith("/")) return `[${text}](${url})`;
  const [path, anchor] = url.split("#", 2);
  const hash = anchor === undefined ? "" : `#${anchor}`;
  const file = relative(repo, normalize(join(from, path))).split("\\").join("/");
  if (file.startsWith("..") || !existsSync(join(repo, file))) throw new Error(`${where}: cannot map the link ${url}`);
  const chapter = /^docs\/spec\/([\w-]+)\.md$/.exec(file);
  if (chapter) return `[${text}](${chapter[1] === "README" ? SPEC : `${SPEC}${chapter[1]}/`}${hash})`;
  if (file === "docs/hosts.md" && anchor === "the-memory-limit") {
    return "[The memory limit](/lina/reference/configuration/#the-memory-limit)";
  }
  const page = SITE_PAGES[file];
  if (page && (page.copied || !hash)) {
    return `[${text === path || text === relative("docs", file) ? page.name : text}](${page.url}${hash})`;
  }
  if (hash && file.endsWith(".md") && !anchorsOf(file).has(anchor)) {
    throw new Error(`${where}: ${file} has no section #${anchor}`);
  }
  return `[${text}](${GITHUB}${file}${hash})`;
}
