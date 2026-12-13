// Convert the committed manifest to the checksum format used by actions/attest.
import assert from "node:assert/strict";
import manifest from "../src/generated/downloads.json" with { type: "json" };

const subjects = new Map();
function add(name, digest) {
  assert.match(name, /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/);
  assert.match(digest, /^[a-f0-9]{64}$/);
  assert(!subjects.has(name), `Duplicate subject: ${name}`);
  subjects.set(name, digest);
}

for (const item of [manifest.source, manifest.engine, ...manifest.downloads]) {
  add(item.file, item.sha256);
}
for (const { target, binaries } of manifest.downloads) {
  for (const tool of ["lina", "lina-lsp"]) {
    const file = target.includes("windows") ? tool + ".exe" : tool;
    add(`${target}-${file}`, binaries[file]);
  }
}
for (const [name, digest] of subjects) console.log(`${digest}  ${name}`);
