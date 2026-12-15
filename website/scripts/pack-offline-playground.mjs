#!/usr/bin/env node
// Builds ONE single self-contained offline HTML file (`dist/playground/lina-playground.html`)
// that users can double-click directly off their desktop (`file://`) with zero ZIP,
// zero server, zero terminal, and zero internet connection.

import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { build } from "vite";
import { production } from "../src/site.mjs";

const siteRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const dist = join(siteRoot, "dist");
const playgroundHtmlPath = join(dist, "playground", "index.html");
const wasmPath = join(dist, "playground", "lina.wasm");

if (!existsSync(playgroundHtmlPath) || !existsSync(wasmPath)) {
  throw new Error("dist/playground/index.html or lina.wasm not found; run astro build first.");
}

const rawHtml = readFileSync(playgroundHtmlPath, "utf8");
const baseMatch = rawHtml.match(/href="(\/[^"]*?)\/_astro\//);
const basePrefix = baseMatch ? baseMatch[1] : "";

// 1. Collect and inline all CSS stylesheets linked by dist/playground/index.html
const cssChunks = [];
for (const m of rawHtml.matchAll(/<link\s+rel="stylesheet"\s+href="([^"]+)"[^>]*>/g)) {
  let href = m[1];
  if (basePrefix && href.startsWith(basePrefix + "/")) href = href.slice(basePrefix.length);
  const full = join(dist, href.replace(/^\//, ""));
  if (existsSync(full)) {
    // Strip external @font-face declarations so there are zero missing font requests on file://
    const css = readFileSync(full, "utf8").replace(/@font-face\s*\{[^}]*\}/g, "");
    cssChunks.push(css);
  }
}
const inlineCss = cssChunks.join("\n");

// 2. Bundle the entire playground client + offline gzipped WASM loader into ONE classic IIFE script
const tempDir = mkdtempSync(join(tmpdir(), "lina-single-pg-"));
let bundledJs = "";
try {
  const setupPath = join(tempDir, "offline-setup.ts");
  writeFileSync(
    setupPath,
    `import { load } from ${JSON.stringify(join(siteRoot, ".playground/lina.js"))};

async function decodeWasm(): Promise<ArrayBuffer> {
  const b64 = (document.getElementById("lina-wasm-b64")?.textContent ?? "").trim();
  const bin = atob(b64);
  const gz = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) gz[i] = bin.charCodeAt(i);
  const stream = new Blob([gz]).stream().pipeThrough(new DecompressionStream("gzip"));
  return await new Response(stream).arrayBuffer();
}

(globalThis as Record<string, unknown>).__linaOfflineLoad = async () => load(await decodeWasm());

// Dark/light mode toggle (matches Navigation.astro)
const root = document.documentElement;
const themeBtn = document.querySelector<HTMLButtonElement>(".appearance");
if (themeBtn) {
  const sync = () => themeBtn.setAttribute("aria-pressed", String(root.dataset.theme === "dark"));
  sync();
  themeBtn.addEventListener("click", () => {
    root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
    try { localStorage.setItem("starlight-theme", root.dataset.theme); } catch {}
    sync();
  });
}
`
  );
  const entryPath = join(tempDir, "offline-entry.ts");
  writeFileSync(
    entryPath,
    `import "./offline-setup.ts";
import ${JSON.stringify(join(siteRoot, "src/client/playground.ts"))};
`
  );

  const outDir = join(tempDir, "out");
  await build({
    root: siteRoot,
    logLevel: "silent",
    define: {
      "import.meta.env.BASE_URL": JSON.stringify("/"),
    },
    build: {
      outDir,
      emptyOutDir: true,
      minify: true,
      cssCodeSplit: false,
      assetsInlineLimit: 100000000,
      lib: {
        entry: entryPath,
        name: "LinaOfflinePlayground",
        formats: ["iife"],
        fileName: () => "offline-playground.js",
      },
    },
  });
  bundledJs = readFileSync(join(outDir, "offline-playground.js"), "utf8");
} finally {
  rmSync(tempDir, { recursive: true, force: true });
}

// 3. Gzip-compress lina.wasm and base64-encode it (~3.2 MiB base64 inside the single HTML file)
const wasmGzB64 = gzipSync(readFileSync(wasmPath), { level: 9 }).toString("base64");

// 4. Inline favicon SVG as data URI
const faviconSvg = readFileSync(join(dist, "favicon.svg"), "utf8");
const faviconDataUri = `data:image/svg+xml;base64,${Buffer.from(faviconSvg).toString("base64")}`;

// 5. Transform dist/playground/index.html into a completely self-contained single HTML file
let html = rawHtml;

// Replace external stylesheet links & module scripts with inline equivalents
html = html.replace(/<link\s+rel="stylesheet"\s+href="[^"]+"[^>]*>/g, "");
html = html.replace(/<script\s+type="module"\s+src="[^"]+"[^>]*><\/script>/g, "");
// Remove inline Navigation script (our IIFE handles theme toggle cleanly)
html = html.replace(/<script\s+type="module">[\s\S]*?<\/script>/g, "");
// Inline favicon & brand logo SVG
html = html.replace(/href="[^"]*favicon\.svg"/g, `href="${faviconDataUri}"`);
html = html.replace(/src="[^"]*favicon\.svg"/g, `src="${faviconDataUri}"`);
// Remove og:image & canonical (not needed offline)
html = html.replace(/<meta\s+property="og:[^"]+"[^>]*>/g, "");
html = html.replace(/<meta\s+name="twitter:[^"]+"[^>]*>/g, "");
html = html.replace(/<link\s+rel="canonical"[^>]*>/g, "");
// Rewrite relative site navigation & doc links to the live public site so nothing 404s on file://
const rewriteHref = (p) => {
  const clean = basePrefix && p.startsWith(basePrefix + "/") ? p.slice(basePrefix.length) : p;
  if (clean.startsWith("/") && !clean.startsWith("//")) return `${production}${clean}`;
  return p;
};
html = html.replace(/href="(\/[^"]*)"/g, (_, p) => `href="${rewriteHref(p)}"`);
// Remove the "Offline copy" download button inside the offline file itself & update pill label
html = html.replace(/<a class="offline-link"[\s\S]*?<\/a>/, "");
html = html.replace("Runs 100% locally in WebAssembly", "Offline single-file playground (WebAssembly)");
// Escape any closing script tags inside JS safely
const safeJs = bundledJs.replace(/<\/script>/gi, "<\\/script>");

// Inject inline CSS into <head> and embedded WASM + bundled IIFE JS before </body>
// Use callback replacements so `$&` / `$'` inside minified JS/CSS are never expanded!
html = html.replace("</head>", () => `<style>${inlineCss}</style></head>`);
html = html.replace(
  "</body>",
  () => `<script id="lina-wasm-b64" type="text/plain">${wasmGzB64}</script>\n<script>${safeJs}</script>\n</body>`
);

const outFile = join(dist, "playground", "lina-playground.html");
writeFileSync(outFile, html);

const mib = (statSync(outFile).size / 1048576).toFixed(2);
console.log(`offline playground: built single-file playground/lina-playground.html (${mib} MiB)`);
