// Exercises use fixed inputs so a second run can check the same idea with new data.
import { parser } from "@lezer/json";
import { data, json, workspace } from "../lib/workspace.mjs";

export function check(expected, payload, more = {}, mime = json) {
  const input = mime === json && typeof payload === "string" ? JSON.stringify(payload) : payload;
  const inputs = [data("payload", input, mime)];
  for (const [name, value] of Object.entries(more)) inputs.push(data(name,value));
  return { inputs, expected };
}

export function projectFor(lesson, script, index = 0) {
  return workspace(script, lesson.cases[index].inputs, lesson.files ?? [], lesson.id+".lina");
}

export function target(lesson, index = 0) {
  const { expected } = lesson.cases[index];
  return lesson.mime ? expected : JSON.stringify(expected, null, 2);
}

// Compare the source tokens. Parsing an entire object with JSON.parse would
// round decimals and discard earlier occurrences of a repeated property.
const strictJson = parser.configure({ strict: true });

function decimal(text) {
  const [mantissa, exponent = "0"] = text.toLowerCase().split("e");
  const [whole, fraction = ""] = mantissa.split(".");
  const digits = (whole + fraction).replace(/^-?0*/, "");
  if (!digits) return "0";
  const significant = digits.replace(/0+$/, "");
  const scale = Number(exponent) - fraction.length + digits.length - significant.length;
  return (whole.startsWith("-") ? "-" : "") + significant + "e" + scale;
}

function equal(text, node, expected) {
  if (node.name === "Object") {
    if (!expected || typeof expected !== "object" || Array.isArray(expected)) return false;
    const remaining = new Set(Object.keys(expected));
    for (const property of node.getChildren("Property")) {
      const field = property.firstChild;
      const key = JSON.parse(text.slice(field.from, field.to));
      if (!remaining.delete(key) || !equal(text, property.lastChild, expected[key])) return false;
    }
    return remaining.size === 0;
  }
  if (node.name === "Array") {
    if (!Array.isArray(expected)) return false;
    let index = 0;
    for (let item = node.firstChild; item; item = item.nextSibling) {
      if (item.name === "[" || item.name === "]" || item.name === ",") continue;
      if (!equal(text, item, expected[index++])) return false;
    }
    return index === expected.length;
  }
  const token = text.slice(node.from, node.to);
  if (node.name === "Number") return typeof expected === "number" && decimal(token) === decimal(String(expected));
  return JSON.parse(token) === expected;
}

export function matches(lesson, result, index = 0) {
  if (!result?.ok || result.mime.split(";")[0] !== (lesson.mime ?? json)) return false;
  const { expected } = lesson.cases[index];
  if (lesson.mime) return result.output?.trimEnd() === expected.trimEnd();
  try {
    return equal(result.output, strictJson.parse(result.output).topNode.firstChild, expected);
  } catch {
    return false;
  }
}
