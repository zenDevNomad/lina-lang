// Tests of the forbidden-terms guard: node --test scripts/terms.test.mjs
//
// The sample terms are built from character codes at run time, so this file
// does not spell them out either.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { firstMatch, forbidden, maskAssetHashes } from "./terms.mjs";

const text = (...codes) => String.fromCharCode(...codes);
const cap = (word) => word[0].toUpperCase() + word.slice(1);
const upper = (word) => word.toUpperCase();

const T1 = text(100, 97, 116, 97);
const T2 = text(119, 101, 97, 118, 101);
const V1 = text(109, 117, 108, 101);
const V2 = text(115, 111, 102, 116);
const P1 = text(97, 110, 121);
const P2 = text(112, 111, 105, 110, 116);
const C1 = text(115, 97, 108, 101, 115);
const C2 = text(102, 111, 114, 99, 101);
const E1 = text(100, 119);
const E2 = E1 + text(108);

const HITS = [
  // Product and vendor names, however they are written.
  T1 + T2,
  cap(T1) + cap(T2),
  `${T1} ${T2}`,
  `${T1}-${T2}`,
  `${T1}_${T2}`,
  `${upper(T1)} ${upper(T2)}`,
  `Written in ${cap(T1)} ${cap(T2)} 2.0.`,
  V1 + V2,
  cap(V1) + cap(V2),
  `deployed to ${cap(V1)} 4`,
  `${cap(V1)}::Core`,
  `${V1}Prelude`,
  `with_${V1}_runtime`,
  `is${cap(V1)}`,
  `LINA_ENGINE_${upper(V1)}`,
  `${V1}s`,
  cap(P1) + P2,
  cap(P1) + cap(P2),
  cap(C1) + C2,
  // Module paths, script headers, file types and media types.
  `import * from ${E1}::core::Strings`,
  `%${E1} 2.0`,
  `script.${E2}`,
  `the ${upper(E2)} files`,
  `output application/${E1}`,
  `fn to_${E1}_string()`,
  `${E1}_kind`,
  `to${cap(E1)}String`,
  `${cap(E1)}Kind`,
  `a ${upper(E1)} script`,
];

const CLEAN = [
  "Lina is a language for transforming data.",
  "emulate the module, simulate a dwelling",
  "a weave of data",
  String.raw`/\d\w+/ matches digits`,
  "d w",
  "dweller dwindles",
  "Salesperson forces",
  "any point in time",
  // Base64 data, where `+` and `/` cut words short.
  "APQAiADEAIgA+AAoAIAAgADwAYQA+ADEAPAAvAGEAPgAKACAAIAA8AGIAPgAyADwALwBiAD4ACgA8AC8AcgA+AAoA",
  "2d3d0b29320e19bfe1e64c247ba44e690fa71bf0a9542d5aa773f413f0879166",
];

test("finds every term in text", () => {
  for (const sample of HITS) {
    assert.notEqual(firstMatch(sample), null, `expected a hit in ${JSON.stringify(sample)}`);
    assert.equal(forbidden(`clean line\n${sample}\nclean line`), true);
  }
});

test("finds terms in paths", () => {
  assert.notEqual(firstMatch(`src/main/resources/mapping.${E2}`), null);
  assert.notEqual(firstMatch(`docs/${T1}-${T2}-notes.md`), null);
  assert.notEqual(firstMatch(`crates/lina-${V1}/src/lib.rs`), null);
  assert.equal(firstMatch("crates/lina-runtime/src/stdlib/prelude.rs"), null);
});

test("reports where the term is", () => {
  const line = `see ${cap(T1) + cap(T2)} here`;
  assert.deepEqual(firstMatch(line), { index: 4, length: T1.length + T2.length });
  const header = `%${E1} 2.0`;
  assert.deepEqual(firstMatch(header), { index: 1, length: 2 });
});

test("leaves ordinary text alone", () => {
  for (const sample of CLEAN) {
    assert.equal(firstMatch(sample), null, `unexpected hit in ${JSON.stringify(sample)}`);
  }
});

test("the guard's own files do not spell the terms out", () => {
  for (const file of ["terms.mjs", "terms.test.mjs", "check-terms.mjs"]) {
    const source = readFileSync(new URL(file, import.meta.url), "utf8");
    assert.equal(forbidden(source), false, file);
  }
});

test("only masks hashes of generated site assets", () => {
  const path = `_astro/tutorial.astro.${cap(E1)}Y8Abcd.js`;
  const named = path.replace("tutorial", E1);
  const assets = new Set([path, named]);
  assert.ok(firstMatch(path));
  assert.equal(firstMatch(maskAssetHashes(`dist/${path}`, assets)), null);
  assert.equal(firstMatch(maskAssetHashes(`<script src="/${path}">`, assets)), null);
  assert.ok(firstMatch(maskAssetHashes(path, new Set())));
  assert.ok(firstMatch(maskAssetHashes(named, assets)));
  assert.equal(firstMatch(maskAssetHashes(`${path} ${E1}`, assets)).index, path.length + 1);
});
