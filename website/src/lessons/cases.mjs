// Exercises use fixed inputs so a second run can check the same idea with new data.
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

function equal(a, b) {
  if (a === b) return true;
  if (!a || !b || typeof a !== "object" || typeof b !== "object" || Array.isArray(a) !== Array.isArray(b)) return false;
  return Object.keys(a).length === Object.keys(b).length &&
    Object.keys(b).every(key => Object.hasOwn(a,key) && equal(a[key],b[key]));
}

export function matches(lesson, result, index = 0) {
  if (!result?.ok || result.mime.split(";")[0] !== (lesson.mime ?? json)) return false;
  const { expected } = lesson.cases[index];
  if (lesson.mime) return result.output?.trimEnd() === expected.trimEnd();
  try { return equal(JSON.parse(result.output), expected); } catch { return false; }
}
