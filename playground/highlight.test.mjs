// `node --test playground/highlight.test.mjs`: the Monarch definition is
// well formed, without Monaco.
import assert from "node:assert/strict";
import { test } from "node:test";
import { lina, registerLanguages } from "./highlight.js";

function rules(definition) {
  return Object.entries(definition.tokenizer).flatMap(([state, list]) =>
    list.map((rule) => ({ state, rule })));
}

test("every state a rule names exists", () => {
  for (const { state, rule } of rules(lina)) {
    if (rule.include) {
      assert.ok(lina.tokenizer[rule.include.replace(/^@/, "")], `${state}: ${rule.include}`);
      continue;
    }
    const action = rule[2] ?? rule[1];
    const next = typeof action === "object" && !Array.isArray(action) ? action.next : undefined;
    for (const target of [rule[2], next].filter((value) => typeof value === "string")) {
      if (target === "@pop") continue;
      assert.ok(lina.tokenizer[target.replace(/^@/, "")], `${state}: ${target}`);
    }
    assert.ok(rule[0] instanceof RegExp, `${state}: ${rule[0]}`);
  }
});

test("the header and keywords match", () => {
  assert.ok(lina.tokenizer.root[0][0].test("%lina 0.1"));
  assert.ok(lina.keywords.includes("var"));
  assert.ok(!lina.keywords.includes("fun"));
  // Not keywords in Lina: `&&`, `||` and `!` are its logical operators.
  for (const word of ["and", "or", "not"]) assert.ok(!lina.keywords.includes(word), word);
  assert.ok(lina.keywords.includes("matches"));
});

test("the language registers", () => {
  const registered = [];
  const monaco = {
    languages: {
      register: (language) => registered.push(language.id),
      setMonarchTokensProvider: () => {},
      setLanguageConfiguration: () => {},
    },
  };
  registerLanguages(monaco);
  assert.deepEqual(registered, ["lina"]);
});
