const assert = require("node:assert/strict");
const path = require("node:path");
const { test } = require("node:test");
const {
  discoverSamples,
  inputName,
  inputsFromFiles,
  isUsableChoice,
  languageForMime,
  outputMime,
  runArgs,
} = require("../lib/samples");

const ROOT = path.resolve("/ws");
const p = (...parts) => path.join(ROOT, ...parts);

// A fake file system from a list of file paths relative to ROOT.
function fakeFs(files) {
  const dirs = new Map();
  const add = (dir, name, isDirectory) => {
    if (!dirs.has(dir)) {
      dirs.set(dir, new Map());
    }
    dirs.get(dir).set(name, isDirectory);
  };
  for (const file of files) {
    const parts = file.split("/");
    for (let i = 0; i < parts.length; i++) {
      add(p(...parts.slice(0, i)), parts[i], i < parts.length - 1);
    }
  }
  return (dir) =>
    [...(dirs.get(dir) || new Map()).entries()].map(([name, isDirectory]) => ({
      name,
      isDirectory,
      isFile: !isDirectory,
    }));
}

test("input names stop at the first dot", () => {
  assert.equal(inputName("vars.json"), "vars");
  assert.equal(inputName("payload.sample.xml"), "payload");
  assert.equal(inputName(".hidden"), ".hidden");
});

test("a samples/ directory next to the script", () => {
  const listDir = fakeFs([
    "maps/orders.lina",
    "maps/samples/orders/payload.json",
    "maps/samples/orders/vars.json",
    "maps/samples/payload.xml",
    "maps/samples/attributes.json",
    "maps/samples/customers.json",
    "maps/samples/orders-big.json",
    "maps/samples/notes.lina",
  ]);
  const candidates = discoverSamples(p("maps", "orders.lina"), { listDir });
  assert.deepEqual(
    candidates.map((candidate) => candidate.label),
    [
      "samples/orders/ (payload, vars)",
      "samples/ (payload, attributes, customers)",
      "samples/orders-big.json",
      "samples/attributes.json",
      "samples/customers.json",
      "samples/payload.xml",
    ]
  );
  assert.deepEqual(candidates[0].inputs, [
    { name: "payload", file: p("maps", "samples", "orders", "payload.json") },
    { name: "vars", file: p("maps", "samples", "orders", "vars.json") },
  ]);
  assert.deepEqual(candidates[2].inputs, [{ name: "payload", file: p("maps", "samples", "orders-big.json") }]);
});

test("the inputs of a test case", () => {
  const listDir = fakeFs([
    "tests/total/script.lina",
    "tests/total/payload.json",
    "tests/total/vars.yaml",
    "tests/total/expected.out",
    "tests/total/case.json",
  ]);
  const [first] = discoverSamples(p("tests", "total", "script.lina"), { listDir });
  assert.equal(first.label, "Test case inputs (payload, vars)");
  assert.deepEqual(
    first.inputs.map((input) => input.file),
    [p("tests", "total", "payload.json"), p("tests", "total", "vars.yaml")]
  );
});

test("picked files become inputs", () => {
  assert.deepEqual(inputsFromFiles(["/x/customer.json"]), [{ name: "payload", file: "/x/customer.json" }]);
  assert.deepEqual(inputsFromFiles(["/x/payload.json", "/x/vars.json"]), [
    { name: "payload", file: "/x/payload.json" },
    { name: "vars", file: "/x/vars.json" },
  ]);
});

test("a remembered choice needs every file", () => {
  const exists = (file) => file === "/x/payload.json";
  assert.equal(isUsableChoice({ inputs: [{ name: "payload", file: "/x/payload.json" }] }, exists), true);
  assert.equal(isUsableChoice({ inputs: [] }, exists), true);
  assert.equal(isUsableChoice({ inputs: [{ name: "vars", file: "/x/vars.json" }] }, exists), false);
  assert.equal(isUsableChoice(undefined, exists), false);
  assert.equal(isUsableChoice({ inputs: "nope" }, exists), false);
});

test("lina run arguments", () => {
  assert.deepEqual(
    runArgs({
      script: "/x/map.lina",
      inputs: [
        { name: "payload", file: "/x/p.json" },
        { name: "vars", file: "/x/v.json" },
      ],
      modulePaths: ["src/main/resources"],
    }),
    ["run", "-f", "/x/map.lina", "-i", "payload=/x/p.json", "-i", "vars=/x/v.json", "--path", "src/main/resources", "--diagnostics", "json"]
  );
});

test("output media type and language", () => {
  assert.equal(outputMime("%lina 0.1\noutput application/xml\n---\n{}"), "application/xml");
  assert.equal(outputMime("%lina 0.1\noutput csv separator=\";\"\n---\n[]"), "text/csv");
  assert.equal(outputMime("%lina 0.1\n// output application/xml\noutput application/yaml writeDeclaration=false\n---\n{}"), "application/yaml");
  assert.equal(outputMime("%lina 0.1\n---\n{output: 1}"), "application/json");
  assert.equal(outputMime("{a: 1}"), "application/json");
  assert.equal(outputMime("output application/x-ndjson\n---\n[]"), "application/x-ndjson");
  assert.equal(languageForMime("application/json"), "json");
  assert.equal(languageForMime("application/x-ndjson", ["json", "plaintext"]), "json");
  assert.equal(languageForMime("text/csv", ["json", "plaintext"]), "plaintext");
  assert.equal(languageForMime("application/java"), "plaintext");
  assert.equal(languageForMime("application/vnd.custom+xml"), "xml");
});
