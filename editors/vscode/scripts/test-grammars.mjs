// Tokenizes sample lines with the TextMate grammars, using the same engine
// VS Code uses (vscode-textmate with Oniguruma), and checks the scopes of
// selected tokens. Also fails when a grammar regex does not compile.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

import oniguruma from "vscode-oniguruma";
import textmate from "vscode-textmate";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);

const wasm = readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm")).buffer;
await oniguruma.loadWASM(wasm);

const grammars = {
  "source.lina": "syntaxes/lina.tmLanguage.json",
};

const registry = new textmate.Registry({
  onigLib: Promise.resolve({
    createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
    createOnigString: (text) => new oniguruma.OnigString(text),
  }),
  loadGrammar: async (scopeName) => {
    const file = grammars[scopeName];
    if (!file) {
      return null;
    }
    const content = readFileSync(path.join(root, file), "utf8");
    return textmate.parseRawGrammar(content, path.join(root, file));
  },
});

// Each case: a source line, and token texts with a scope they must carry.
const cases = {
  "source.lina": [
    ["%lina 0.1", [["%lina", "keyword.other.directive.version"]]],
    ["input payload: Order format application/json", [["payload", "variable.other.input"], ["application/json", "support.constant.media-type"]]],
    ["payload.items map ((item) -> item.price ?? 0)", [["map", "keyword.operator.transform"], ["->", "keyword.operator.arrow"], ["??", "keyword.operator.nullish"]]],
    ["`total: ${sum(xs)}`", [["total: ", "string.template"], ["sum", "entity.name.function.call"]]],
    ["{ a: x with { b: 1 } }", [["with", "keyword.control"], ["a", "support.type.property-name"]]],
    ["payload.items map \"$($.name) at $n\" filter $$ > 0", [
      ["$(", "punctuation.section.interpolation.begin"],
      ["n", "variable.other"],
      ["$$", "variable.language.implicit"],
    ]],
    ["var d = |2024-01-15| + |P1D|", [["|2024-01-15|", "constant.other.date"], ["|P1D|", "constant.other.date"]]],
    ["import camelize from lina::core::Strings", [["lina::core::Strings", "entity.name.namespace"]]],
    ["input payload application/json", [["payload", "variable.other.input"], ["application/json", "support.constant.media-type"]]],
    ["Strings::camelize(x)", [["Strings", "entity.name.namespace"]]],
    ["payload update { s at .status -> 1 }", [["update", "keyword.control"], ["at", "keyword.control"]]],
    ["match (x) { s matches /a/ -> s }", [["matches", "keyword.control"]]],
    ["[1, 2] -- [1]", [["--", "keyword.operator.removal"]]],
    ["x <~ { class: \"A\" }", [["<~", "keyword.operator.metadata"]]],
  ],
};

let failures = 0;
for (const [scopeName, lines] of Object.entries(cases)) {
  const grammar = await registry.loadGrammar(scopeName);
  if (!grammar) {
    console.error(`cannot load ${scopeName}`);
    process.exit(1);
  }
  for (const [line, expectations] of lines) {
    const { tokens } = grammar.tokenizeLine(line, textmate.INITIAL);
    const texts = tokens.map((token) => ({
      text: line.slice(token.startIndex, token.endIndex),
      scopes: token.scopes,
    }));
    for (const [text, scope] of expectations) {
      const token = texts.find((candidate) => candidate.text === text);
      const ok = token && token.scopes.some((candidate) => candidate.startsWith(scope));
      if (!ok) {
        failures += 1;
        console.error(`${scopeName}: in ${JSON.stringify(line)}, ${JSON.stringify(text)} should be ${scope}`);
        console.error(texts.map((token) => `  ${JSON.stringify(token.text)} ${token.scopes.slice(1).join(" ")}`).join("\n"));
      }
    }
  }
}

if (failures) {
  console.error(`${failures} grammar expectations failed`);
  process.exit(1);
}
console.log("grammars ok");
