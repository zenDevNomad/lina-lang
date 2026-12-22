// Loads lina.wasm (built by `cargo run -p xtask -- playground`) and exposes
// `run(script, inputs, options)`. Works in browsers and in Node (>= 18).
//
//   const lina = await load(bytesOrUrl);
//   const result = lina.run("%lina 0.1\noutput application/json\n---\npayload.a",
//     [{ name: "payload", text: '{"a": 1}', mime: "application/json" }]);
//   // { ok: true, output: "1", mime: "application/json", warnings: [], logs: [] }
//   // or { ok: false, error: { code, message, line, column, endLine, endColumn, module, rendered }, ... }

export async function load(source) {
  let bytes = source;
  if (typeof source === "string" || source instanceof URL) {
    const response = await fetch(source);
    if (!response.ok) {
      throw new Error(`cannot load ${source}: ${response.status}`);
    }
    bytes = await response.arrayBuffer();
  }
  const module = await WebAssembly.compile(bytes);
  // The module imports nothing. A trap leaves an instance unusable, so a
  // new one is made after each.
  let exports = (await WebAssembly.instantiate(module, {})).exports;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();

  function call(request) {
    const data = encoder.encode(JSON.stringify(request));
    const pointer = exports.lina_alloc(data.length);
    new Uint8Array(exports.memory.buffer, pointer, data.length).set(data);
    let result;
    try {
      result = exports.lina_run(pointer, data.length);
    } catch (error) {
      // An expression can exhaust the host stack before reaching the
      // script's function-call limit. Reset the instance after any trap.
      exports = new WebAssembly.Instance(module, {}).exports;
      const stack = error instanceof RangeError || /call stack|too much recursion/i.test(error.message);
      const message = stack
        ? "the run exhausted the WebAssembly call stack"
        : `the engine stopped: ${error.message}`;
      return {
        ok: false,
        error: {
          code: stack ? "LR010" : "LR099",
          message,
          rendered: message,
        },
        warnings: [],
        logs: [],
      };
    }
    exports.lina_free(pointer, data.length);
    const length = exports.lina_result_len();
    const text = decoder.decode(new Uint8Array(exports.memory.buffer, result, length));
    return JSON.parse(text);
  }

  return {
    /**
     * Runs a script.
     * @param {string} script Lina source (`%lina 0.1`).
     * @param {Array<{name: string, text?: string, base64?: string, mime?: string}>} inputs
     * @param {{name?: string, files?: Array<{name: string, text?: string, base64?: string}>,
     *   now?: number, seed?: number, maxSteps?: number,
     *   maxCallDepth?: number, maxStringBytes?: number, maxCollectionLen?: number,
     *   maxOutputBytes?: number, maxJsonDepth?: number, maxMemoryBytes?: number}} options
     *   `name` is the script's name in locations and errors (`orders.lina`);
     *   without it the script is `anonymous`. The optional `files` form a private
     *   module root and classpath for this run. The limits are Lina's, and 0
     *   means the default; there is no time limit, as the engine has no clock.
     */
    run(script, inputs = [], options = {}) {
      return call({
        script,
        name: options.name,
        inputs,
        files: options.files,
        now: options.now ?? Date.now(),
        seed: options.seed,
        // 0, like a missing limit, means the default.
        maxSteps: options.maxSteps || 50_000_000,
        maxCallDepth: options.maxCallDepth,
        maxStringBytes: options.maxStringBytes,
        maxCollectionLen: options.maxCollectionLen,
        maxOutputBytes: options.maxOutputBytes,
        maxJsonDepth: options.maxJsonDepth,
        maxMemoryBytes: options.maxMemoryBytes,
      });
    },
  };
}
