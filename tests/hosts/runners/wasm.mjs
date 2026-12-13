// Runs corpus cases through the playground's WebAssembly engine
// (crates/lina-wasm, loaded by playground/lina.js) for `xtask hosts`:
// `node wasm.mjs <lina_wasm.wasm>`. Reads one JSON request per line on
// standard input and writes one JSON response per line; the protocol is
// described in xtask/src/hosts.rs.
//
// Pass the regular files under the roots in memory. Inputs are passed
// as base64 with the media type the CLI gives them, and params as JSON.

import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

import { load } from "../../../playground/lina.js";

const lina = await load(fs.readFileSync(process.argv[2]));

/** The params as a JSON object, in their order. */
function paramsJson(pairs) {
  return `{${pairs.map(([key, value]) => `${JSON.stringify(key)}:${JSON.stringify(value)}`).join(",")}}`;
}

function rootFiles(roots) {
  const files = new Map();
  function visit(dir, prefix) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const file = path.join(dir, entry.name);
      const name = prefix + entry.name;
      if (entry.isDirectory()) {
        visit(file, name + "/");
      } else if (entry.isFile() && !files.has(name)) {
        files.set(name, { name, base64: fs.readFileSync(file).toString("base64") });
      }
    }
  }
  for (const root of roots) visit(root, "");
  return [...files.values()];
}

function runCase(request) {
  const inputs = request.inputs.map((input) => ({
    name: input.name,
    base64: fs.readFileSync(path.join(request.dir, input.file)).toString("base64"),
    mime: input.mime ?? undefined,
  }));
  inputs.push({ name: "params", text: paramsJson(request.params), mime: "application/json" });
  // The case's limits; the driver passes no time limit, as the engine has
  // no clock.
  const response = lina.run(request.script, inputs, {
    name: request.name,
    files: rootFiles(request.roots),
    ...request.limits,
  });
  if (response.ok) {
    const bytes =
      response.outputBase64 !== undefined
        ? Buffer.from(response.outputBase64, "base64")
        : Buffer.from(response.output ?? "", "utf8");
    return { id: request.id, out: bytes.toString("base64") };
  }
  return { id: request.id, code: response.error.code, rendered: response.error.rendered };
}

const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const line of lines) {
  if (line.trim() === "") {
    continue;
  }
  const request = JSON.parse(line);
  let response;
  try {
    response = runCase(request);
  } catch (error) {
    response = { id: request.id, code: "HOST", rendered: `${error.name}: ${error.message}` };
  }
  fs.writeSync(1, `${JSON.stringify(response)}\n`);
}
