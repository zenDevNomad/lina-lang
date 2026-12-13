/// <reference types="node" />

export interface EngineOptions {
  /** Directories modules are imported from: `import a::B` reads `a/B.lina` under a root. */
  moduleRoots?: string[];
  /** Type errors in untyped code are errors instead of warnings. */
  strictTypes?: boolean;
}

export interface CompileOptions {
  /** Time limit for this compilation only, in milliseconds. */
  timeoutMs?: number;
  /** Heap limit for this compilation only, in bytes. */
  maxMemoryBytes?: number;
  /** The script's name in errors, such as `orders.lina`. */
  name?: string;
}

/** A log entry of a run: the value is written in Lina's literal format. */
export interface LogEntry {
  level: 'debug' | 'info' | 'warn' | 'error';
  prefix: string;
  text: string;
}

export interface RunOptions {
  /** Give this run no access to the environment, resources, nested scripts or properties. */
  untrusted?: boolean;
  /** Nested function calls, counting recursion (default 10,000). */
  maxCallDepth?: number;
  /** Evaluation steps: calls and items processed by builtins (default unlimited). */
  maxSteps?: number;
  /** The longest string a builtin may build, in bytes (default 256 MiB). */
  maxStringBytes?: number;
  /** The most items an array or object may hold (default 10^8). */
  maxCollectionLen?: number;
  /** The most bytes the output may have (default unlimited). */
  maxOutputBytes?: number;
  /** The deepest nesting of arrays and objects the JSON reader accepts (default 1,000). */
  maxJsonDepth?: number;
  /** The most heap memory the run may hold, in bytes (default unlimited). Inputs passed as JavaScript values do not count. */
  maxMemoryBytes?: number;
  /** Wall-clock limit of the run, in milliseconds (default none). */
  timeoutMs?: number;
  /** IANA name (`Europe/Berlin`), offset (`+02:00`), `UTC` or `system`. Default UTC. */
  timeZone?: string;
  /** Fixes `now()` for the run: a Date or epoch milliseconds. */
  now?: Date | number;
  /** Seed of `random`, `randomInt` and `uuid`, taken modulo 2^64. */
  randomSeed?: number | bigint | string;
  /** The answers of `p(name)`; values are converted with `String()`. */
  properties?: Record<string, string | number | boolean> | Map<string, string | number | boolean>;
  /** Where `log` output goes: discarded (default), standard error, or a function called after the run. */
  log?: 'none' | 'stderr' | ((entry: LogEntry) => void);
  /** Aborting it ends the run with `LR011`. */
  signal?: AbortSignal;
}

/** Data in a data format: text is encoded as UTF-8. */
export type Data = string | Uint8Array;

/** An input in a data format; create it with `input(data, mime)`. */
export class Input {
  constructor(data: Data | ArrayBuffer, mime?: string);
  readonly data: Buffer | Uint8Array;
  readonly mime: string | undefined;
}

/** A JavaScript value marked as a native input; create it with `value(x)`. */
export class ValueInput {
  constructor(value: unknown);
  readonly value: unknown;
}

/**
 * An input of `run`: `input(data, mime)`, the shorthands `{ data, mime }` and
 * `[data, mime]`, `value(x)`, or any other JavaScript value, passed as a native value.
 */
export type RunInput = Input | ValueInput | { data: Data; mime?: string } | [Data, string] | NativeValue;

/** An input of `evaluate`: `input(data, mime)`, or any JavaScript value, passed as a native value. */
export type EvaluateInput = Input | ValueInput | NativeValue;

/** JavaScript values that map to Lina values. */
export type NativeValue =
  | null
  | undefined
  | boolean
  | number
  | bigint
  | string
  | Decimal
  | Uint8Array
  | ArrayBuffer
  | Date
  | LocalDate
  | LocalTime
  | OffsetTime
  | LocalDateTime
  | TimeZone
  | Period
  | Duration
  | NativeValue[]
  | Set<NativeValue>
  | Map<unknown, NativeValue>
  | { [key: string]: NativeValue };

/** What `evaluate` and an `application/java` result return. */
export type LinaValue =
  | null
  | boolean
  | number
  | bigint
  | string
  | Decimal
  | Buffer
  | Date
  | LocalDate
  | LocalTime
  | OffsetTime
  | LocalDateTime
  | TimeZone
  | Period
  | Duration
  | LinaValue[]
  | { [key: string]: LinaValue };

/** The output of a run. */
export class Result {
  /** The output media type, such as `application/json`. */
  readonly mime: string;
  /** The output bytes; null when the script writes `application/java`. */
  readonly bytes: Buffer | null;
  /** The output as UTF-8 text; null when the script writes `application/java`. */
  readonly text: string | null;
  /** The result when the script writes `application/java`, else undefined. */
  readonly value: LinaValue | undefined;
  toString(): string;
}

export interface ScriptInput {
  name: string;
  /** The media type the `input` directive declares, or null. */
  mime: string | null;
}

/** A compiled script. Immutable; runs may overlap with `runAsync`. */
export class Script {
  private constructor();
  /** The media type the script writes; `application/json` without an `output` directive. */
  readonly outputMediaType: string;
  /** The inputs the script declares or uses. */
  readonly inputs: ScriptInput[];
  readonly source: string;
  /** The compiled script in binary form, for `load` with the same Lina version. */
  toBytes(): Buffer;
  /** Runs the script and returns its output. */
  run(inputs?: Record<string, RunInput> | Map<string, RunInput>, options?: RunOptions): Result;
  /** `run` on the libuv thread pool. */
  runAsync(inputs?: Record<string, RunInput> | Map<string, RunInput>, options?: RunOptions): Promise<Result>;
  /** Runs the script and returns its result as a JavaScript value, whatever its output directive. */
  evaluate(inputs?: Record<string, EvaluateInput> | Map<string, EvaluateInput>, options?: RunOptions): LinaValue;
  /** `evaluate` on the libuv thread pool. */
  evaluateAsync(
    inputs?: Record<string, EvaluateInput> | Map<string, EvaluateInput>,
    options?: RunOptions,
  ): Promise<LinaValue>;
}

/** Compiles scripts with a set of module roots and compile options. */
export class Engine {
  constructor(options?: EngineOptions);
  compile(source: string, options?: CompileOptions): Script;
  /** Loads a script from the bytes of `Script.toBytes`. */
  load(bytes: Uint8Array): Script;
}

/** Compiles a script with an engine of its own. */
export function compile(source: string, options?: CompileOptions & EngineOptions): Script;
/** Loads a compiled script with an engine of its own. */
export function load(bytes: Uint8Array, options?: EngineOptions): Script;
/** An input in a data format. Without a media type, the script's `input` directive must declare one. */
export function input(data: Data | ArrayBuffer, mime?: string): Input;
/** Marks a value as a native input, also where it looks like `{ data, mime }` or `[data, mime]`. */
export function value(x: unknown): ValueInput;

/** An error from Lina. */
export class LinaError extends Error {
  readonly name: 'LinaError';
  /** A stable code such as `LP001` (syntax) or `LR010` (limit); see docs/hosts.md. */
  readonly code: string;
  readonly kind: 'syntax' | 'compile' | 'runtime' | 'format' | 'io' | 'argument' | 'internal';
  /** 1-based line and column in the script, or null when the error is not located in it. */
  readonly line: number | null;
  readonly column: number | null;
  /** The script or module the error is in. */
  readonly module: string;
  readonly help: string | null;
  /** Where in the data the error happened, such as `payload.items[2].price`, or null. */
  readonly dataPath: string | null;
  /** The error with a source excerpt, as the `lina` command prints it. */
  readonly rendered: string;
}

/** A decimal that a JavaScript number cannot hold exactly. */
export class Decimal {
  constructor(text: string | number | bigint);
  readonly text: string;
  toNumber(): number;
  valueOf(): number;
  toString(): string;
  toJSON(): string;
}

/** A Lina `Date`. */
export class LocalDate {
  constructor(year: number, month: number, day: number);
  readonly year: number;
  readonly month: number;
  readonly day: number;
  toJSON(): string;
}

/** A Lina `LocalTime`. */
export class LocalTime {
  constructor(hour: number, minute: number, second?: number, nanosecond?: number);
  readonly hour: number;
  readonly minute: number;
  readonly second: number;
  readonly nanosecond: number;
  toJSON(): string;
}

/** A Lina `Time`: a time of day with an offset. */
export class OffsetTime {
  constructor(hour: number, minute: number, second?: number, nanosecond?: number, offsetSeconds?: number);
  readonly hour: number;
  readonly minute: number;
  readonly second: number;
  readonly nanosecond: number;
  readonly offsetSeconds: number;
  toJSON(): string;
}

/** A Lina `LocalDateTime`. */
export class LocalDateTime {
  constructor(
    year: number,
    month: number,
    day: number,
    hour?: number,
    minute?: number,
    second?: number,
    nanosecond?: number,
  );
  readonly year: number;
  readonly month: number;
  readonly day: number;
  readonly hour: number;
  readonly minute: number;
  readonly second: number;
  readonly nanosecond: number;
  toJSON(): string;
}

/** A Lina `TimeZone`. */
export class TimeZone {
  constructor(id: string);
  readonly id: string;
  toJSON(): string;
}

/** A Lina date-based `Period`, such as `|P1Y2M3D|`. */
export class Period {
  constructor(years?: number, months?: number, days?: number);
  readonly years: number;
  readonly months: number;
  readonly days: number;
  toJSON(): string;
}

/** A Lina time-based `Period`, such as `|PT1H30M|`. */
export class Duration {
  constructor(seconds?: number | bigint, nanoseconds?: number);
  /** A number when it is a safe integer, else a bigint. */
  readonly seconds: number | bigint;
  readonly nanoseconds: number;
  toJSON(): string;
}

/** The media type of Lina's native value encoding; `input(bytes, VALUE_MEDIA_TYPE)` passes encoded bytes. */
export const VALUE_MEDIA_TYPE: 'application/vnd.lina.value';

/** A JavaScript value in Lina's native value encoding (docs/hosts.md), as the C ABI and Java use it. */
export function encodeValue(value: NativeValue): Buffer;
/** Reads Lina's native value encoding. */
export function decodeValue(bytes: Uint8Array): LinaValue;
