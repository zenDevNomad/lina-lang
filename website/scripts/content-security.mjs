import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { parse } from "parse5";

// Hash the final HTML after Astro has rewritten links and bundled scripts.
// The worker needs WebAssembly compilation. CodeMirror inserts styles at runtime.
export function contentSecurityPolicy(directory) {
  const hashes = new Set();
  function inspect(node) {
    if (node.tagName === "script" && !node.attrs.some(attr =>
      attr.name === "src" || (attr.name === "type" && attr.value.endsWith("json"))
    )) {
      const source = node.childNodes.map(child => child.value).join("");
      if (source) hashes.add(`'sha256-${createHash("sha256").update(source).digest("base64")}'`);
    }
    for (const child of node.childNodes ?? []) inspect(child);
  }
  for (const file of readdirSync(directory, { recursive: true })) {
    if (file.endsWith(".html") && !file.endsWith("lina-playground.html")) inspect(parse(readFileSync(join(directory, file), "utf8")));
  }
  return [
    "default-src 'self'",
    "base-uri 'none'",
    "object-src 'none'",
    "frame-ancestors 'self'",
    "form-action 'self'",
    "img-src 'self' data: blob:",
    "font-src 'self' data:",
    "style-src 'self' 'unsafe-inline'",
    `script-src 'self' 'wasm-unsafe-eval' ${[...hashes].sort().join(" ")}`,
  ].join("; ");
}
