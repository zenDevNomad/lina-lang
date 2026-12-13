// Smoke test of the WebAssembly build: `node playground/smoke.mjs [lina.wasm]`.
// `cargo run -p xtask -- playground --smoke` builds the module and runs it.
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { load } from "./lina.js";

const path = process.argv[2] ?? fileURLToPath(new URL("./lina.wasm", import.meta.url));
const lina = await load(await readFile(path));
const checks = [
  [
    lina.run('import * from "./lib/Tax.lina"\noutput application/json\n---\nprice(40)', [], {
      files: [{ name: "lib/Tax.lina", text: "export var price = (n) -> n + 2" }],
    }),
    (r) => r.ok && r.output === "42",
  ],
  [
    lina.run('schema Amount from "./amount.json" format application/json\ninput payload schema Amount\n---\npayload',
      [{ name: "payload", text: "0" }], {
        files: [{ name: "amount.json", text: '{"type":"number","minimum":1}' }],
      }),
    (r) => !r.ok && r.error.code === "LI006",
  ],
  [
    lina.run("%lina 0.1\noutput application/json\n---\npayload map ((n) -> n * 2)", [
      { name: "payload", text: "[1, 2]", mime: "application/json" },
    ]),
    (r) => r.ok && r.output === "[\n  2,\n  4\n]",
  ],
  [
    lina.run("%lina 0.1\noutput application/xml\n---\n{ root: { a: payload.a } }", [
      { name: "payload", text: "a: 1", mime: "application/yaml" },
    ]),
    (r) => r.ok && r.output.includes("<a>1</a>"),
  ],
  [lina.run("%lina 0.1\n---\n1 / 0"), (r) => !r.ok && r.error.code === "LR003"],
  [lina.run("%lina 9.9\n---\n1"), (r) => !r.ok && r.error.code === "LC021"],
  [
    lina.run("%lina 0.1\nvar f = (n) -> if (n == 0) 0 else 1 + f(n - 1)\n---\nf(100000)"),
    (r) => !r.ok && r.error.code === "LR010",
  ],
  [
    lina.run("var f = (n) -> if (n == 0) 0 else [1, f(n - 1)][1]\n---\nf(100000)", [], {
      maxCallDepth: 100000,
    }),
    (r) => !r.ok && r.error.code === "LR010",
  ],
  [
    lina.run("%lina 0.1\noutput application/json\n---\nnow() as String", [], { now: 0 }),
    (r) => r.ok && r.output.includes("1970-01-01"),
  ],
  [lina.run("%lina 0.1\n---\n[1, 2] reduce ((item, acc) -> acc + item)"), (r) => r.ok && r.output === "3"],
];
let failed = 0;
for (const [index, [result, ok]] of checks.entries()) {
  if (!ok(result)) {
    failed += 1;
    console.error(`check ${index + 1} failed: ${JSON.stringify(result)}`);
  }
}
if (failed > 0) {
  process.exit(1);
}
console.log(`playground smoke: ${checks.length} checks passed`);
