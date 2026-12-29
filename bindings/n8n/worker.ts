import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { parentPort, workerData } from 'node:worker_threads';
import { load } from '../../playground/lina.js';

// A workflow run owns a single isolated engine. The parent enforces wall time
// because the WebAssembly engine has no clock.
const engine = load(readFileSync(join(__dirname, 'lina.wasm')));
const port = parentPort!;
port.on('message', async (payload) => {
  const result = (await engine).run(workerData, [payload], {
    name: 'transform.lina',
    maxSteps: 5_000_000,
    maxMemoryBytes: 128 * 1024 * 1024,
    maxOutputBytes: 8 * 1024 * 1024,
    maxCollectionLen: 100_000,
    maxJsonDepth: 256,
  });
  // Keep the full diagnostics but don't copy trace logs or a lossy text
  // representation of a binary file back to the n8n process.
  port.postMessage(result.ok
    ? { mime: result.mime, text: result.outputBase64 ? undefined : result.output, base64: result.outputBase64 }
    : { error: result.error.rendered });
});
