// Module loading and all evaluation stay out of the editor's event loop.
import { load } from "../../.playground/lina.js";
import { run } from "../lib/workspace.mjs";

let engine: Awaited<ReturnType<typeof load>>;
self.onmessage = async ({ data }) => {
  try {
    if (data.url) {
      engine = await load(data.url);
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
