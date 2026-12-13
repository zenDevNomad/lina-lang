#!/usr/bin/env node
// Copies the playground engine into the site before `astro dev` and
// `astro build`: playground/lina.js (the loader, bundled into the
// playground page), playground/lina.wasm (served as a static file) and its
// license notices, playground/THIRD-PARTY-LICENSES.html.
//
// Build lina.wasm with `cargo run -p xtask -- playground`. Required for the
// playground, tutorial and verification, optional for local documentation edits.
// LINA_WASM=/path/to/lina.wasm picks another file.

import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const playground = join(root, "..", "playground");
const wasm = process.env.LINA_WASM || join(playground, "lina.wasm");

mkdirSync(join(root, ".playground"), { recursive: true });
copyFileSync(join(playground, "lina.js"), join(root, ".playground", "lina.js"));

const version = existsSync(wasm) ? createHash("sha256").update(readFileSync(wasm)).digest("hex").slice(0, 16) : "missing";
writeFileSync(join(root, ".playground", "version.json"), JSON.stringify({ version }));
const target = join(root, "public", "playground", "lina.wasm");
mkdirSync(dirname(target), { recursive: true });
if (existsSync(wasm)) {
  copyFileSync(wasm, target);
  console.log(`playground: copied ${relative(root, wasm)}`);
} else if (process.env.CI) {
  // The published site must have a working playground.
  console.error(`playground: ${relative(root, wasm)} not found; CI builds it with \`cargo run -p xtask -- playground\` first`);
  process.exit(1);
} else {
  rmSync(target, { force: true });
  console.warn(`playground: ${relative(root, wasm)} not found; build it with \`cargo run -p xtask -- playground\``);
}

// The third-party license notices of the engine, which `xtask playground`
// writes with cargo-about. The playground page links to them.
const notices = join(playground, "THIRD-PARTY-LICENSES.html");
const noticesTarget = join(root, "public", "playground", "THIRD-PARTY-LICENSES.html");
if (existsSync(notices)) {
  copyFileSync(notices, noticesTarget);
} else {
  rmSync(noticesTarget, { force: true });
  if (process.env.CI) {
    console.error("playground: THIRD-PARTY-LICENSES.html not found; CI writes it with `cargo run -p xtask -- playground`");
    process.exit(1);
  }
  if (existsSync(wasm)) console.warn("playground: THIRD-PARTY-LICENSES.html not found; `xtask playground` writes it when cargo-about is installed");
}
