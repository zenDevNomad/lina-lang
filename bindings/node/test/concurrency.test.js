'use strict';

// One script run at once from worker threads and from the libuv thread
// pool, with runs cancelled and timed out among them: every run gives
// what it gives alone.

const test = require('node:test');
const assert = require('node:assert/strict');
const { Worker } = require('node:worker_threads');

const lina = require('..');

const SOURCE = '%lina 0.1\noutput application/json indent=false\n---\n{ n: payload.n, spin: (1 to payload.spin) reduce ((i, acc = 0) -> acc + (i % 7)) }';

// What a worker does: compiles the script itself and runs it, to its end,
// cancelled by an abort signal, and stopped by its time limit.
const WORKER = `
const { parentPort, workerData } = require('node:worker_threads');
const lina = require(workerData.lina);
const script = lina.compile(workerData.source);
(async () => {
  const outcomes = [];
  for (let round = 0; round < 6; round++) {
    const n = workerData.n;
    if (round % 3 === 0) {
      outcomes.push(script.run({ payload: { n, spin: 1000 } }).text);
    } else if (round % 3 === 1) {
      const controller = new AbortController();
      setTimeout(() => controller.abort(), 20 + n * 5);
      try {
        await script.runAsync({ payload: { n, spin: 1e9 } }, { signal: controller.signal });
        outcomes.push('finished');
      } catch (error) {
        outcomes.push(error.code);
      }
    } else {
      try {
        script.run({ payload: { n, spin: 1e9 } }, { timeoutMs: 50 });
        outcomes.push('finished');
      } catch (error) {
        outcomes.push(error.code);
      }
    }
  }
  parentPort.postMessage(outcomes);
})();
`;

function expected(n) {
  return lina.compile(SOURCE).run({ payload: { n, spin: 1000 } }).text;
}

test('worker threads run, cancel and time out scripts at once', async () => {
  const workers = Array.from({ length: 6 }, (_, n) => new Promise((resolve, reject) => {
    const worker = new Worker(WORKER, {
      eval: true,
      workerData: { lina: require.resolve('..'), source: SOURCE, n },
    });
    worker.once('message', resolve);
    worker.once('error', reject);
  }));
  const results = await Promise.all(workers);
  results.forEach((outcomes, n) => {
    assert.deepEqual(outcomes, [expected(n), 'LR011', 'LR011', expected(n), 'LR011', 'LR011']);
  });
});

test('runs on the thread pool share one script', async () => {
  const script = lina.compile(SOURCE);
  const runs = [];
  for (let n = 0; n < 32; n++) {
    if (n % 4 === 3) {
      const controller = new AbortController();
      setTimeout(() => controller.abort(), 20);
      runs.push(script.runAsync({ payload: { n, spin: 1e9 } }, { signal: controller.signal })
        .then(() => 'finished', (error) => error.code));
    } else {
      runs.push(script.runAsync({ payload: { n, spin: 1000 } }).then((result) => result.text));
    }
  }
  const outcomes = await Promise.all(runs);
  outcomes.forEach((outcome, n) => assert.equal(outcome, n % 4 === 3 ? 'LR011' : expected(n)));
});
