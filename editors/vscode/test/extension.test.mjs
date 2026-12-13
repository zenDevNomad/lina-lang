import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

test("the language client id matches the trace setting", () => {
  // vscode-languageclient reads `<id>.trace.server`.
  const id = /new LanguageClient\(\s*"([^"]+)"/.exec(read("extension.js"))?.[1];
  const settings = JSON.parse(read("package.json")).contributes.configuration.properties;
  assert.ok(`${id}.trace.server` in settings, `no ${id}.trace.server setting`);
});
