'use strict';

// Lina for Node.js: compile and run Lina scripts.
//
// The native module (`lina.node`, built by `npm run build`) does the work;
// this file is the public API: it converts inputs, options and results and
// turns native errors into `LinaError`s.

const fs = require('node:fs');
const path = require('node:path');
const values = require('./lib/values.js');

// `linux-x64-gnu`, `darwin-arm64`, `win32-x64`, ...: the suffix of the
// prebuilt package `@ralsr/lina-<key>` that a published release installs as
// an optional dependency (see docs/releasing.md).
function platformKey() {
  const key = `${process.platform}-${process.arch}`;
  if (process.platform !== 'linux') return key;
  const glibc = process.report?.getReport?.().header?.glibcVersionRuntime;
  return `${key}-${glibc ? 'gnu' : 'musl'}`;
}

// A local build (`lina.node` next to this file) wins over a prebuilt package.
function defaultNativePath() {
  const local = path.join(__dirname, 'lina.node');
  if (fs.existsSync(local)) return local;
  try {
    return require.resolve(`@ralsr/lina-${platformKey()}/lina.node`);
  } catch {
    return local;
  }
}

const nativePath = process.env.LINA_NODE_LIBRARY || defaultNativePath();
let native;
try {
  native = require(nativePath);
} catch (error) {
  if (error.code !== 'MODULE_NOT_FOUND') throw error;
  throw new Error(`the Lina native module ${nativePath} is missing; build it with \`npm run build\``, { cause: error });
}

const ERROR_MARKER = '\u0001lina-error:';
const VALUE_MEDIA_TYPE = 'application/vnd.lina.value';

/** An error from Lina, with its stable code and, when known, its source location. */
class LinaError extends Error {
  constructor(fields) {
    super(fields.message);
    this.name = 'LinaError';
    /** A stable code such as `LP001` or `LR010` (see docs/hosts.md). */
    this.code = fields.code;
    /** `syntax`, `compile`, `runtime`, `format`, `io`, `argument` or `internal`. */
    this.kind = fields.kind;
    /** 1-based line and column in the script, or null outside it. */
    this.line = fields.line ?? null;
    this.column = fields.column ?? null;
    /** The script or module the error is in. */
    this.module = fields.module ?? '';
    this.help = fields.help ?? null;
    /** Where in the data the error happened, such as `payload.items[2].price`, or null. */
    this.dataPath = fields.dataPath ?? null;
    /** The error with a source excerpt, as the `lina` command prints it. */
    this.rendered = fields.rendered ?? `error[${fields.code}]: ${fields.message}\n`;
  }
}

function argumentError(message) {
  return new LinaError({ code: 'LI090', kind: 'argument', message });
}

/** Turns an error of the native module into a LinaError; calls the log function with its logs. */
function translate(error, log) {
  if (error instanceof Error && typeof error.message === 'string' && error.message.startsWith(ERROR_MARKER)) {
    const fields = JSON.parse(error.message.slice(ERROR_MARKER.length));
    if (log) for (const entry of fields.logs) log(entry);
    return new LinaError(fields);
  }
  return error;
}

function call(body, log) {
  try {
    return body();
  } catch (error) {
    throw translate(error, log);
  }
}

/** An input in a data format: bytes or text, and its media type. */
class Input {
  constructor(data, mime) {
    if (typeof data === 'string') data = Buffer.from(data, 'utf8');
    else if (data instanceof ArrayBuffer) data = Buffer.from(data);
    else if (!(data instanceof Uint8Array)) throw argumentError('input data must be a string, Buffer or Uint8Array');
    if (mime !== undefined && mime !== null && typeof mime !== 'string') throw argumentError('a media type must be a string');
    this.data = data;
    this.mime = mime ?? undefined;
  }
}

/** A JavaScript value passed to a script as it is, without a data format. */
class ValueInput {
  constructor(value) {
    this.value = value;
  }
}

/** An input in a data format, such as `input('{"a": 1}', 'application/json')`. */
function input(data, mime) {
  return new Input(data, mime);
}

/** Marks a JavaScript value as a native input, even where it looks like `{data, mime}`. */
function value(x) {
  return new ValueInput(x);
}

function isData(x) {
  return typeof x === 'string' || x instanceof Uint8Array;
}

/** `{data, mime}` with nothing else, or `[data, mime]`: shorthands for `input(data, mime)` in `run`. */
function shorthand(x) {
  if (Array.isArray(x)) {
    return x.length === 2 && isData(x[0]) && typeof x[1] === 'string' ? new Input(x[0], x[1]) : null;
  }
  if (x !== null && typeof x === 'object' && Object.getPrototypeOf(x) === Object.prototype) {
    const keys = Object.keys(x);
    const shaped = keys.includes('data') && keys.every((key) => key === 'data' || key === 'mime');
    if (shaped && isData(x.data) && (x.mime === undefined || typeof x.mime === 'string')) return new Input(x.data, x.mime);
  }
  return null;
}

function nativeInputs(inputs, shorthands) {
  if (inputs === undefined || inputs === null) return [];
  if (typeof inputs !== 'object') throw argumentError('inputs must be an object of input names to inputs');
  const entries = inputs instanceof Map ? [...inputs] : Object.entries(inputs);
  return entries.map(([name, x]) => {
    const formatted = x instanceof Input ? x : x instanceof ValueInput ? null : shorthands ? shorthand(x) : null;
    if (formatted) {
      // Bytes already in the native value encoding pass as they are.
      const encoded = formatted.mime?.split(';')[0].trim().toLowerCase() === VALUE_MEDIA_TYPE;
      return { name, data: formatted.data, mime: encoded ? undefined : formatted.mime, value: encoded };
    }
    const plain = x instanceof ValueInput ? x.value : x;
    let data;
    try {
      data = values.encode(plain);
    } catch (error) {
      throw argumentError(`the input \`${name}\` has no Lina value: ${error.message}`);
    }
    return { name, data, value: true };
  });
}

const LIMITS = [
  'maxCallDepth',
  'maxSteps',
  'maxStringBytes',
  'maxCollectionLen',
  'maxOutputBytes',
  'maxJsonDepth',
  'maxMemoryBytes',
  'timeoutMs',
];

/** Run options for the native module, the log function, and the abort signal. */
function nativeOptions(options) {
  if (options === undefined || options === null) return { native: undefined, log: null, signal: null };
  if (typeof options !== 'object') throw argumentError('options must be an object');
  const out = {};
  if (options.untrusted !== undefined) {
    if (typeof options.untrusted !== 'boolean') throw argumentError('untrusted must be a boolean');
    out.untrusted = options.untrusted;
  }
  for (const name of LIMITS) {
    if (options[name] === undefined || options[name] === null) continue;
    if (typeof options[name] !== 'number') throw argumentError(`${name} must be a number`);
    out[name] = options[name];
  }
  if (options.timeZone !== undefined && options.timeZone !== null) out.timeZone = String(options.timeZone);
  if (options.now !== undefined && options.now !== null) {
    const ms = options.now instanceof Date ? options.now.getTime() : Number(options.now);
    if (!Number.isFinite(ms)) throw argumentError('now must be a valid Date or epoch milliseconds');
    out.nowMs = ms;
  }
  if (options.randomSeed !== undefined && options.randomSeed !== null) {
    let seed;
    try {
      seed = BigInt(options.randomSeed);
    } catch {
      throw argumentError('randomSeed must be an integer');
    }
    out.randomSeed = BigInt.asUintN(64, seed).toString();
  }
  if (options.properties !== undefined && options.properties !== null) {
    const entries = options.properties instanceof Map ? [...options.properties] : Object.entries(options.properties);
    out.properties = Object.fromEntries(entries.map(([name, x]) => [String(name), String(x)]));
  }
  let log = null;
  if (typeof options.log === 'function') {
    log = options.log;
    out.log = 'collect';
  } else if (options.log !== undefined && options.log !== null) {
    out.log = String(options.log);
  }
  const signal = options.signal ?? null;
  return { native: out, log, signal };
}

/** A native cancellation flag raised when `signal` aborts; `release` detaches it. */
function cancellation(signal) {
  if (!signal) return { token: undefined, release() {} };
  const token = new native.NativeCancellation();
  const abort = () => token.cancel();
  if (signal.aborted) abort();
  else signal.addEventListener('abort', abort, { once: true });
  return { token, release: () => signal.removeEventListener('abort', abort) };
}

/** The output of a run. */
class Result {
  constructor(raw) {
    /** The media type of the output, such as `application/json`. */
    this.mime = raw.mime;
    if (raw.native) {
      /** The output bytes, or null when the script wrote a native value (`application/java`). */
      this.bytes = null;
      /** The result as a JavaScript value when the script wrote `application/java`, else undefined. */
      this.value = values.decode(raw.bytes);
    } else {
      this.bytes = raw.bytes;
      this.value = undefined;
    }
  }
  /** The output bytes as UTF-8 text, or null for a native value. */
  get text() {
    return this.bytes === null ? null : this.bytes.toString('utf8');
  }
  toString() {
    return this.text ?? String(this.value);
  }
}

function deliver(raw, log) {
  if (log) for (const entry of raw.logs) log(entry);
  return raw;
}

/** A compiled script. Immutable: run it any number of times, also concurrently with `runAsync`. */
class Script {
  #native;

  constructor(nativeScript) {
    this.#native = nativeScript;
  }

  /** The media type the script writes; `application/json` without an `output` directive. */
  get outputMediaType() {
    return this.#native.outputMediaType;
  }

  /** The script's source text. */
  get source() {
    return this.#native.source;
  }

  /** The inputs the script declares or uses: `[{name, mime}]`, `mime` as declared or null. */
  get inputs() {
    return this.#native.inputs.map((x) => ({ name: x.name, mime: x.mime ?? null }));
  }

  /** The compiled script in binary form, for `load` / `Engine.load`. */
  toBytes() {
    return call(() => this.#native.toBytes());
  }

  #sync(method, inputs, options, shorthands) {
    const { native: opts, log, signal } = nativeOptions(options);
    const list = nativeInputs(inputs, shorthands);
    const { token, release } = cancellation(signal);
    try {
      return deliver(call(() => this.#native[method](list, opts, token), log), log);
    } finally {
      release();
    }
  }

  async #async(method, inputs, options, shorthands) {
    const { native: opts, log, signal } = nativeOptions(options);
    const list = nativeInputs(inputs, shorthands);
    const { token, release } = cancellation(signal);
    try {
      return deliver(await this.#native[method](list, opts, token), log);
    } catch (error) {
      throw translate(error, log);
    } finally {
      release();
    }
  }

  /** Runs the script and returns its output as a Result. */
  run(inputs, options) {
    return new Result(this.#sync('run', inputs, options, true));
  }

  /** `run` on the libuv thread pool; resolves to a Result. */
  async runAsync(inputs, options) {
    return new Result(await this.#async('runAsync', inputs, options, true));
  }

  /** Runs the script and returns its result as a JavaScript value, whatever its output directive. */
  evaluate(inputs, options) {
    return values.decode(this.#sync('evaluate', inputs, options, false).bytes);
  }

  /** `evaluate` on the libuv thread pool. */
  async evaluateAsync(inputs, options) {
    return values.decode((await this.#async('evaluateAsync', inputs, options, false)).bytes);
  }
}

function engineOptions(options = {}) {
  if (options === null || typeof options !== 'object') throw argumentError('options must be an object');
  const roots = options.moduleRoots;
  if (roots !== undefined && roots !== null && !Array.isArray(roots)) throw argumentError('moduleRoots must be an array of directories');
  return {
    moduleRoots: roots ? roots.map((root) => path.resolve(String(root))) : undefined,
    strictTypes: Boolean(options.strictTypes),
  };
}

/** Compiles scripts with a set of module roots and compile options. */
class Engine {
  #native;

  constructor(options) {
    this.#native = new native.NativeEngine(engineOptions(options));
  }

  /** Compiles Lina source text; `name` names the script in errors. */
  compile(source, options = {}) {
    if (typeof source !== 'string') throw argumentError('the source must be a string');
    const { name, timeoutMs, maxMemoryBytes } = options ?? {};
    const { native } = nativeOptions({ timeoutMs, maxMemoryBytes });
    return new Script(call(() => this.#native.compile(source, { name: name ?? undefined, ...native })));
  }

  /** Loads a script from the bytes `Script.toBytes` wrote, with the same Lina version. */
  load(bytes) {
    if (!(bytes instanceof Uint8Array)) throw argumentError('the compiled script must be a Buffer or Uint8Array');
    const buffer = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    return new Script(call(() => this.#native.load(buffer)));
  }
}

/** Compiles a script with its own engine: `compile(source, {name, moduleRoots, strictTypes})`. */
function compile(source, options = {}) {
  return new Engine(options).compile(source, options);
}

/** Loads a compiled script: `load(bytes, {moduleRoots})`. */
function load(bytes, options = {}) {
  return new Engine(options).load(bytes);
}

module.exports = {
  compile,
  load,
  input,
  value,
  Engine,
  Script,
  Result,
  Input,
  ValueInput,
  LinaError,
  Decimal: values.Decimal,
  LocalDate: values.LocalDate,
  LocalTime: values.LocalTime,
  OffsetTime: values.OffsetTime,
  LocalDateTime: values.LocalDateTime,
  TimeZone: values.TimeZone,
  Period: values.Period,
  Duration: values.Duration,
  VALUE_MEDIA_TYPE,
  encodeValue: values.encode,
  decodeValue: values.decode,
};
