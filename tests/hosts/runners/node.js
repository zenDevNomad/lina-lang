'use strict';

// Runs corpus cases through the Node binding for `xtask hosts`:
// `node node.js <bindings/node>`. Reads one JSON request per line on
// standard input and writes one JSON response per line; the protocol is
// described in xtask/src/hosts.rs.

const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');

const lina = require(path.resolve(process.argv[2]));

function runCase(request) {
  process.chdir(request.dir);
  const inputs = new Map();
  for (const input of request.inputs) {
    inputs.set(input.name, lina.input(fs.readFileSync(input.file), input.mime ?? undefined));
  }
  inputs.set('params', lina.value(new Map(request.params)));
  const options = { name: request.name };
  if (request.roots.length > 0) {
    options.moduleRoots = request.roots;
  }
  // The case's limits, under the names of the run options; what the
  // script logs is shown, as `lina run` shows it.
  const runOptions = { ...request.limits, log: () => {} };
  try {
    const result = lina.compile(request.script, options).run(inputs, runOptions);
    return { id: request.id, out: (result.bytes ?? Buffer.from(result.text ?? '')).toString('base64') };
  } catch (error) {
    if (error instanceof lina.LinaError) {
      return { id: request.id, code: error.code, rendered: error.rendered };
    }
    return { id: request.id, code: 'HOST', rendered: `${error.name}: ${error.message}` };
  }
}

async function main() {
  const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of lines) {
    if (line.trim() === '') {
      continue;
    }
    const request = JSON.parse(line);
    // Synchronous, so a crash in the next case cannot lose this answer.
    fs.writeSync(1, `${JSON.stringify(runCase(request))}\n`);
  }
}

main();
