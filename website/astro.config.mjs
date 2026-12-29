// @ts-check
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";
import starlightLinksValidator from "starlight-links-validator";
import starlightLlmsTxt from "starlight-llms-txt";
import { sidebar } from "./src/sidebar.mjs";
import { base, site, socialImage, withBase } from "./src/site.mjs";

const description =
  "Lina transforms data between JSON, XML, CSV, YAML and more. Try it in the browser, on the command line or in an application.";

// Pages link to each other with the source prefix, `/lina/...`, which
// the link validator checks. For another SITE_BASE the links are rewritten
// after the build, and the validator, which would reject them, is skipped.
const CONTENT_BASE = "/lina";
const rebased = base.replace(/\/$/, "") !== CONTENT_BASE;

/** @returns {import("astro").AstroIntegration} */
function rebaseLinks() {
  return {
    name: "lina-rebase-links",
    hooks: {
      "astro:build:done": ({ dir, logger }) => {
        if (!rebased) return;
        const target = base.replace(/\/$/, "");
        const walk = (path) =>
          readdirSync(path, { withFileTypes: true }).flatMap((entry) =>
            entry.isDirectory() ? walk(join(path, entry.name)) : /\.(html|md|txt)$/.test(entry.name) ? [join(path, entry.name)] : [],
          );
        const files = walk(fileURLToPath(dir));
        for (const file of files) {
          const html = readFileSync(file, "utf8");
          const next = html.replace(/(href="|\]\()\/lina\//g, `$1${target}/`);
          if (next !== html) writeFileSync(file, next);
        }
        logger.info(`rewrote ${CONTENT_BASE}/ links to ${target}/ in ${files.length} files`);
      },
    },
  };
}

// The characters of a table row that fit side by side on a phone screen.
const PHONE_ROW = 34;

/**
 * Marks the tables that small screens show as one block per row, and names the
 * column in each of their cells. The style is `table.stacked` in custom.css.
 *
 * @returns {import("astro").AstroIntegration}
 */
function stackedTables() {
  const elements = (node, ...tags) => node.children.filter((child) => tags.includes(child.tagName));
  const plugin = {
    name: "lina-stacked-tables",
    element: {
      filter: ["table"],
      visit(table, ctx) {
        const [head, ...rows] = elements(table, "thead", "tbody")
          .flatMap((section) => elements(section, "tr"))
          .map((row) => elements(row, "th", "td"));
        const text = (cell) => ctx.textContent(cell).trim();
        // Two columns can wrap their text, down to the longest word of each.
        // More columns than that need every row to fit on one line.
        const longest = (texts) => Math.max(...texts.map((item) => item.length));
        const width =
          head.length > 2
            ? longest(rows.map((row) => row.map(text).join(" ")))
            : head.reduce((sum, _, column) => sum + longest(rows.flatMap((row) => text(row[column]).split(/\s+/))), 0);
        if (width <= PHONE_ROW) return;
        ctx.setProperty(table, "className", ["stacked"]);
        for (const row of rows) row.forEach((cell, column) => ctx.setProperty(cell, "data-label", text(head[column])));
      },
    },
  };
  return {
    name: "lina-stacked-tables",
    hooks: {
      "astro:config:setup": ({ config }) => {
        config.markdown.processor.options.hastPlugins.push(plugin);
      },
    },
  };
}

export default defineConfig({
  site,
  base,
  trailingSlash: "ignore",
  integrations: [
    starlight({
      title: "Lina",
      description,
      favicon: "/favicon.svg",
      lastUpdated: true,
      pagination: true,
      // The 404 page is src/content/docs/404.md.
      disable404Route: true,
      customCss: ["./src/styles/custom.css"],
      components: {
        Footer: "./src/components/DocsFooter.astro",
        Header: "./src/components/Header.astro",
        PageTitle: "./src/components/PageTitle.astro",
        Sidebar: "./src/components/Sidebar.astro",
        TableOfContents: "./src/components/TableOfContents.astro",
        ThemeProvider: "./src/components/ThemeProvider.astro",
      },
      head: [
        ...socialImage.map(attrs => ({ tag: "meta", attrs })),
        { tag: "meta", attrs: { name: "twitter:card", content: "summary_large_image" } },
      ],
      sidebar,
      plugins: [
        ...(rebased
          ? []
          : [
              starlightLinksValidator({
                errorOnLocalLinks: true,
                errorOnFallbackPages: false,
                // Application routes are checked against the built site by the browser tests.
                exclude: ["/", "/showcases/sap-order.json", "/playground/", "/playground/#*", "/tutorial/", "/tutorial/#*", "/download/", "/download/#archive", "/reference/", "/reference/#*", "/benchmarks/", "/benchmarks/flows/", "/benchmarks/flows/#warm-flows", "/benchmarks/flows/#small-requests", "/licenses/"].map(withBase),
              }),
            ]),
        starlightLlmsTxt({
          projectName: "Lina",
          description,
          details:
            "A Lina script has one body expression whose value is the output. An optional header ends with `---`. Documentation examples run against the `lina` CLI. Interactive exercises use the WebAssembly engine.",
          exclude: ["playground"],
        }),
      ],
    }),
    stackedTables(),
    rebaseLinks(),
  ],
});
