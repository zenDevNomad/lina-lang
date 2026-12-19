// Module loading and all evaluation stay out of the editor's event loop.
import { load } from "../../.playground/lina.js";
import { run } from "../lib/workspace.mjs";

async function decompress(base64: string) {
  const binary = atob(base64);
  const bytes = Uint8Array.from(binary, char => char.charCodeAt(0));
  // WebKit cannot read a Blob stream in a worker opened from a local file.
  const stream = new Response(bytes).body!.pipeThrough(new DecompressionStream("gzip"));
  return new Response(stream).arrayBuffer();
}

let engine: Awaited<ReturnType<typeof load>>;
self.onmessage = async ({ data }) => {
  try {
    if (data.url || data.gzip) {
      engine = await load(data.url ?? await decompress(data.gzip));
      postMessage({ ready: true });
      return;
    }
    const start = performance.now();
    const result = run(engine, data.project);
    postMessage({ result, elapsed: performance.now() - start });
  } catch (error) {
    postMessage({ failure: error instanceof Error ? error.message : String(error) });
  }
};
