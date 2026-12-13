import assert from "node:assert";
import { test } from "node:test";
import Parser from "tree-sitter";

test("can load grammar and parse a module", async () => {
  const { default: language } = await import("./index.js");
  const parser = new Parser();
  parser.setLanguage(language);
  const tree = parser.parse("%lina 0.1\noutput application/json\n---\npayload map ((item) -> item.id)\n");
  assert.equal(tree.rootNode.type, "source_file");
  assert.equal(tree.rootNode.hasError, false);
  assert.ok(language.HIGHLIGHTS_QUERY.length > 0);
});
