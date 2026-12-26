import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { load } from "../.playground/lina.js";
import functions from "../src/generated/functions.json" with { type: "json" };
import { lessons } from "../src/lessons/index.mjs";
import { projectFor, matches, target } from "../src/lessons/cases.mjs";
import { data, pack, run, unpack, validate, workspace } from "../src/lib/workspace.mjs";
import { examplesOfFile, projectFor as docProject } from "./examples-lib.mjs";
import { library } from "./library.mjs";
import { examples as cliExamples } from "../cli/examples.mjs";
import { dump, formats, mappings, mistakes } from "../src/lib/home.mjs";

const engine = await load(readFileSync("public/playground/lina.wasm"));

function open(project) {
  const part = new URLSearchParams(pack(project));
  const decoded = unpack(part.get("workspace"));
  assert.deepEqual(decoded,validate(project));
  return decoded;
}

function execute(project, label) {
  const result = run(engine, open(project));
  assert.ok(result.ok, `${label}: ${result.error?.rendered}`);
  return result;
}

test("all starters run and each exercise distinguishes its solution from its starter", t => {
  const ids = new Set();
  let checks = 0;
  for (const lesson of lessons) {
    assert.ok(!ids.has(lesson.id),lesson.id);
    ids.add(lesson.id);
    const start = execute(projectFor(lesson,lesson.starter), lesson.id);
    assert.ok(!matches(lesson,start),`${lesson.id} starts out solved`);
    for (const [i] of lesson.cases.entries()) {
      const result = execute(projectFor(lesson,lesson.solution,i), lesson.id);
      assert.ok(matches(lesson,result,i),`${lesson.id} case ${i+1}: ${result.output} vs ${target(lesson,i)}`);
      checks++;
    }
  }
  t.diagnostic(`${ids.size} lessons, ${checks} answer checks`);
});

test("grading preserves exact decimals and every property in the engine output", () => {
  for (const [id, script] of [
    ["arithmetic", "(payload + 0.2) * 4 + 0.00000000000000001"],
    ["objects", "{name: payload, active: false, active: true}"],
    ["objects", "{name: payload, active: true, active: true}"],
  ]) {
    const lesson = lessons.find(l => l.id === id);
    const result = execute(projectFor(lesson, script), id);
    assert.equal(matches(lesson, result), false, result.output);
  }
  const lesson = { cases: [{ expected: [{ x: 1.2, y: 0 }] }] };
  const accepts = output => matches(lesson, { ok: true, mime: "application/json", output });
  assert.ok(accepts('[{"y":-0,"x":120e-2}]'));
  assert.ok(accepts('[{"x":1.200,"y":0.0}]'));
  for (const output of [
    '[{"x":1.2,"\\u0078":1.2,"y":0}]', '[{"x":1.20000000000000001,"y":0}]',
    '[{"x":1.2,"y":1e-500}]', '[{"x":"1.2","y":0}]', '[{"x":1.2,"y":0},]',
  ]) assert.equal(accepts(output), false, output);
});

test("no lesson accepts the first answer for every input", () => {
  for (const lesson of lessons) {
    const fixed = execute(projectFor(lesson,lesson.solution),lesson.id);
    assert.ok(lesson.cases.some((_,i) => !matches(lesson,fixed,i)),`${lesson.id} accepts a constant answer`);
  }
});

test("Studio and CLI examples run in the browser engine", t => {
  const studio = library();
  assert.equal(new Set(studio.map(sample => sample.id)).size, studio.length);
  for (const sample of new Set([...studio, ...cliExamples])) {
    const result = execute(sample.project,sample.id);
    if (sample.expected === undefined) continue;
    if (result.mime === "application/json") assert.deepEqual(JSON.parse(result.output),sample.expected,sample.id);
    else assert.equal(result.output.trimEnd(),sample.expected.trimEnd(),sample.id);
  }
  t.diagnostic(`${studio.length} Studio examples and ${cliExamples.length} CLI examples`);
});

test("the home page shows what the engine writes", () => {
  for (const {id, project, expected, rows, sheet} of formats) {
    const { output, outputBase64 } = execute(project,id);
    if (rows) assert.equal(dump(outputBase64 ? Buffer.from(outputBase64,"base64") : Buffer.from(output),rows),expected,id);
    else if (sheet) {
      const book = { name:"payload", text:outputBase64, binary:true, mime:"application/xlsx" };
      const cells = JSON.parse(execute(workspace("output application/json\n---\npayload",[book]),id).output)[sheet];
      assert.deepEqual([Object.keys(cells[0]),...cells.map(row => Object.values(row))],expected,id);
    } else assert.equal(output.replaceAll("\r","").trimEnd(),expected,id);
  }
  for (const id of Object.keys(mappings)) assert.ok(library().some(sample => sample.id === id && sample.expected),id);
  for (const { project, error } of [mistakes.check,mistakes.run]) assert.equal(run(engine,open(project)).error.rendered.trimEnd(),error);
  assert.equal(execute(mistakes.done.project,"both mistakes fixed").output.trimEnd(),mistakes.done.expected);
});

test("every function has a distinct lookup key and its example runs as advertised", t => {
  const ids = new Set();
  let runnable=0;
  for (const item of functions) {
    const id = item.page+"/"+item.name;
    assert.ok(item.description && item.signature && item.example.script,id);
    assert.ok(!ids.has(id),id);
    ids.add(id);
    if (item.cliOnly) continue;
    const result = execute(item.example,id);
    if (item.output != null) assert.equal(result.output?.trimEnd(),item.output.trimEnd(),id);
    runnable++;
  }
  t.diagnostic(`${ids.size} entries, ${runnable} browser examples`);
});

test("all documentation links to Studio reconstruct complete runnable projects", t => {
  let total = 0, diagnostics = 0;
  for (const path of readdirSync("src/content/docs",{recursive:true})) {
    if (!/\.mdx?$/.test(path)) continue;
    for (const [id,example] of examplesOfFile("src/content/docs/"+path)) {
      const project = docProject(example);
      if (!project) continue;
      const result = run(engine, open(project));
      const label = path+"#"+id;
      if (example.error) {
        assert.equal(result.ok,false,label);
        const code = example.error.code.match(/\bL[A-Z]\d{3}\b/);
        if (code) assert.equal(result.error.code,code[0],label);
        diagnostics++;
      } else {
        assert.ok(result.ok, label+": "+result.error?.rendered);
      }
      total++;
    }
  }
  assert.ok(total >= functions.length);
  t.diagnostic(`${total} project links, including ${diagnostics} intentional errors`);
});

test("sharing preserves text, binary files and Unicode, and validates names", () => {
  const project = workspace("payload", [
    data("payload",{to:"Ålesund ↝ 大阪 ✈️"}),
    data("vars",{rate:1.75}),
    data("attributes",{id:12}),
  ],[{name:"lib/data.bin",text:"AAEC/w==",binary:true}]);
  assert.deepEqual(open(project),project);
  assert.throws(()=>unpack("bad-link"),/complete Lina/);
  assert.throws(()=>validate({...project,inputs:[...project.inputs,project.inputs[0]]}),/invalid/);
  assert.throws(()=>validate({...project,files:[{name:"../one.lina",text:""}]}),/invalid/);
  assert.throws(()=>validate({...project,files:[{name:"main.lina",text:""}]}),/invalid/);
});
