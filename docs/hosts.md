# Embedding Lina in hosts

This page covers running Lina scripts in-process from other runtimes:

- the C ABI (`crates/lina-capi`)
- the Java binding (`bindings/java`) and its WebAssembly backend (`bindings/java-wasm`)
- the Camel component and language (`bindings/camel-lina`)
- the Quarkus extensions (`bindings/quarkus-lina` and `bindings/camel-quarkus-lina`)
- the Spring Boot starter (`bindings/lina-spring-boot-starter`)
- the Python and Node bindings (`bindings/python`, `bindings/node`)

Camel Quarkus is the primary host. `lina serve` is a separate, out-of-process option, described in [serve.md](serve.md); its Java client pool is part of `lina-java` (see [Out of process](#out-of-process-deralsrlinaserve)).

```text
Camel route ──> camel-lina (component + language)
                   │
Quarkus ──────> camel-quarkus-lina (config, build-time validation, native image)
Spring Boot ──> lina-spring-boot-starter (engine bean, metrics, health)
                   │
                lina-java (LinaEngine, LinaScript, …; de.ralsr.lina.spi.LinaBackend)
                   │                                   │
      backend ffm: FFM (Linker, Arena)     backend wasm: Chicory (lina-java-wasm)
                   │                                   │
      liblina_capi (C ABI, catch_unwind)   lina_capi.wasm (the same C ABI, wasm32-wasip1),
                   │                       compiled to JVM bytecode at build time
                   └──────────────┬────────────────────┘
                lina facade (Engine, Script, Inputs, Output, RunOptions)

Python ───────> bindings/python (PyO3) ──┐
Node.js ──────> bindings/node (napi-rs) ─┴──> lina facade
```

## Building

| What | Command | Output |
| --- | --- | --- |
| C library and header | `cargo build -p lina-capi --release` | `target/release/liblina_capi.{dylib,so,a}`, `lina_capi.dll`; header in `crates/lina-capi/include/lina.h` |
| C ABI tests (Rust, C smoke test, header check) | `cargo test -p lina-capi` | |
| WebAssembly module | `cargo build -p lina-capi --target wasm32-wasip1 --profile wasm` | `target/wasm32-wasip1/wasm/lina_capi.wasm` |
| Every JVM binding, with tests | `cargo run -p xtask -- java` (or `mvn install -f bindings/pom.xml` with JDK 25 on the `PATH`) | Maven artifacts in `~/.m2` |
| One JVM binding and what it needs | `cargo run -p xtask -- java test --only camel-lina` | |
| Python binding | `maturin develop` in `bindings/python`; see its README | the `lina` module |
| Node binding | `npm run build && npm test` in `bindings/node` | `bindings/node/lina.node` |

The JVM build needs JDK 25 or newer (it is tested with JDK 26) and Maven 3.9. `cargo run -p xtask -- java [build|test|verify]` finds a JDK 25 or newer (`LINA_JAVA_HOME`, else `JAVA_HOME` if it is new enough, else the newest in the usual install locations), puts it first on the `PATH` (Maven otherwise runs on whatever `java` is there), and runs Maven in batch mode with one thread under `nice`, with `CARGO_BUILD_JOBS=4` for the cargo builds; `verify` also checks that the jars hold the native library and the WebAssembly module. The `java` job of CI runs `xtask java test`, and `cargo run -p xtask -- ci` runs it when it finds a JDK and Maven ([Binding test suites](testing.md#binding-test-suites)). The `lina-java` build runs `cargo build -p lina-capi --profile release` itself and packages the library for the build machine's platform; `lina-java-wasm` builds the WebAssembly module the same way (the `wasm32-wasip1` target is listed in `rust-toolchain.toml`). Pass `-Dlina.cargo.skip=true` when the natives come from elsewhere (see [Natives for other platforms](#natives-for-other-platforms)); `lina-java-wasm` then reads the module from `-Dlina.wasm.file`.

## The C ABI

The header `crates/lina-capi/include/lina.h` is the reference. It is written by hand; `cargo test -p lina-capi --test header` fails when it and the Rust exports disagree (a function or constant missing on either side, or a constant with another value). The C smoke test also checks the struct sizes and field offsets against the Rust definitions.

### Handles and functions

| Handle | Created by | Freed by | Notes |
| --- | --- | --- | --- |
| `LinaEngine` | `lina_engine_new(roots, count, &err)` | `lina_engine_free` | Holds the module roots imports may read. Freeing it does not affect compiled scripts. |
| `LinaScript` | `lina_engine_compile(engine, src, len, name, options, &err)` | `lina_script_free` | Immutable; run it from any number of threads at once. |
| `LinaScript` | `lina_engine_load(engine, bytes, len, &err)` | `lina_script_free` | A script loaded from a compiled program; see [Compiled programs](#compiled-programs). |
| `LinaResult` | `lina_script_run(script, inputs, n, options, &err)` | `lina_result_free` | Output bytes and media type. A script whose output is `application/java` returns a [native value](#native-values). |
| `LinaResult` | `lina_script_run_value(script, inputs, n, options, &err)` | `lina_result_free` | The result as a native value, whatever the script's `output` directive says. |
| `LinaResult` | `lina_script_run_with_stats(script, inputs, n, options, &stats, &err)` | `lina_result_free` | As `lina_script_run`, and fills a `LinaRunStats`; see [Run metrics](#run-metrics). |
| `LinaResult` | `lina_script_serialize(script, &err)` | `lina_result_free` | The compiled program; media type `application/vnd.lina.program`. |
| `LinaError` | any fallible call | `lina_error_free` | Code, kind, message, module, help, data path, rendered diagnostic, line, column. |
| `LinaCancel` | `lina_cancel_new()` | `lina_cancel_free` | `lina_cancel_cancel` may be called from any thread during a run. |

Other functions:

- `lina_version`, `lina_abi_version` (compare with `LINA_ABI_VERSION`), `lina_run_options_init` and `lina_run_stats_init`.
- `lina_script_run_stream`, which reads inputs through callbacks and writes the output through one; see [Streaming](#streaming).
- `lina_engine_add_module_resolver` adds a host callback that resolves imported modules ([Module resolution](#module-resolution)).
- Accessors for every handle: `lina_script_output_media_type`, `lina_script_input_count/_name/_media_type`, `lina_result_bytes/_len/_media_type`, `lina_error_code/_kind/_message/_module/_help/_data_path/_rendered/_line/_column`, `lina_cancel_is_cancelled` and `lina_cancel_reset`.

### Ownership rules

- Every handle returned to you is yours. Release it exactly once with its `lina_*_free` function. Every free function accepts `NULL`.
- Strings and byte buffers returned by accessors are borrowed from their handle. They stay valid and unchanged until that handle is freed.
- Everything you pass in (sources, inputs, options, strings) is only read during the call; Lina copies what it keeps.
- Strings are NUL-terminated UTF-8 in both directions.
- Fallible functions take a trailing `LinaError **error`. On success they store `NULL` there. On failure they return `NULL` and store a new error that you must free. Pass `NULL` to ignore the details.
- `NULL` handles and out-of-range indexes are reported as errors (`LI090`) or return `NULL`/0 from accessors. They are never dereferenced.
- Using a handle after it was freed, freeing it twice, or passing a pointer that is not a live handle of the expected type is undefined behaviour, as `free` twice is in C: Lina cannot tell such a pointer from a live handle. Neither can it check that a buffer holds the length passed with it. AddressSanitizer finds these mistakes in a host's tests.

### Threading

- A `LinaScript` may be run concurrently from any number of threads. Scripts hold no global or thread-local state.
- A `LinaEngine` may compile from many threads at once. `lina_engine_add_module_resolver` and `lina_engine_free` need the engine alone.
- A `LinaCancel` may be raised, lowered and read from any thread, during runs that use it; one token can serve many runs.
- Do not free a handle while another call is using it.
- See [Concurrency guarantees](#concurrency-guarantees) for what holds on every host.
- A run executes on the calling thread. Lina grows its own stack (via `stacker`) when it runs low in deep recursion, so small host thread stacks are fine. The tests run the default call-depth limit on a 256 KiB Java thread stack and a 512 KiB Rust thread stack.
- Compiling also stays on the calling thread's own stack, because module resolvers are called while a script compiles and a JVM runs callbacks only on a thread's own stack. A script nested too deeply for the stack that is left (a long chain of operators on a small thread stack) fails to compile with `LR010`; give the thread a larger stack for such scripts. The Rust API instead compiles on a stack of its own, sized for the deepest script the parser accepts (`lina::set_pass_stack` turns that off for a thread).
- The log callback runs synchronously on the thread that called `lina_script_run`, before that call returns.

### Run options and limits

Use a matching header and library (ABI version 2). Call `lina_run_options_init(&options)` before setting any fields. The library checks `options.size` and returns `LI091` if the layout differs. Zero keeps the default for a limit.

Pass `&options` before `&err` in `lina_engine_compile` to set `timeout_ms`, `max_memory_bytes` or `cancel` for compilation. Pass `NULL` for the defaults. Each compile and run starts its own budget. Set `options.flags |= LINA_RUN_UNTRUSTED` to deny host privileges when running the script.

| Field | Meaning | Default |
| --- | --- | --- |
| `max_call_depth` | Nested function calls, counting recursion | 10,000 |
| `max_steps` | Evaluation steps (calls and items processed by builtins) | unlimited |
| `max_string_bytes` | The longest string a builtin may build, also the output of a writer other than JSON, which builds it as one string | 256 MiB |
| `max_collection_len` | The most items an array or object may hold | 10^8 |
| `timeout_ms` | Wall-clock limit for the run | none |
| `max_json_depth` | The deepest nesting the JSON reader accepts (`Limits::max_json_depth`); added with `max_output_bytes` | 1,000 |
| `max_output_bytes` | The most bytes the output may have (`Limits::max_output_bytes`); added after the first release, at the end of the struct | unlimited |
| `max_memory_bytes` | The most heap bytes the run may hold (`Limits::max_memory_bytes`, see [The memory limit](#the-memory-limit)); added after `max_json_depth`, at the end of the struct | unlimited |
| `flags & LINA_RUN_FIXED_CLOCK`, `fixed_clock_ms` | `now()` fixed to epoch milliseconds | system clock, read once per run |
| `flags & LINA_RUN_RANDOM_SEED`, `random_seed` | Seed for `random`, `randomInt`, `uuid` | system entropy |
| `time_zone` | IANA name, offset (`+02:00`), `UTC` or `system` | UTC |
| `log`, `log_user_data` | `void (*)(int32_t level, const char *prefix, const char *text, void *user)` | discard |
| `cancel` | A `LinaCancel` | not cancellable |
| `properties`, `property_count` | `LinaProperty { name, value }` pairs for `prop(name)`; see [Properties](#properties) | none |
| `property`, `property_user_data` | `const char *(*)(void *user, const char *name)`, asked for names `properties` lacks | none |

Inputs are parsed in their formats when the script first uses them, on every host (C ABI, Java on FFM and WebAssembly, `lina serve`, the Rust crate, Python and Node). An input the script never uses is never parsed, so a malformed one does not fail the run; its `.^mediaType`, `.^encoding` and `.^raw` need no parsing. A malformed input that the script uses fails the run with the same `LR007` error, kind `format`, as before lazy reading (in the Java binding a `LinaException` with that code); `try` inside the script catches it. Parsing happens inside the run, so its time counts in `LinaRunStats.eval` rather than `read`; the bytes are still only read during the call. An input with a declared type is parsed and checked (`LI006`) before the script runs. No host API takes input types of its own: the script's `input` directive drives the check. An input passed as bytes with a media type that has only text (CSV, XML, Java properties, URL-encoded forms, plain text, text parts of multipart, text fields of flat files) is read as the declared type at that point, the same on every host and on the streaming path, so the script sees Numbers, Booleans and dates where it declares them. Inputs in formats with typed values, and inputs a host passes as values (a `Value` in Rust, a JSON value in `lina serve`, objects in Python, Node and Java), are not converted: they must already have the declared types ([declared input types](spec/formats.md#formats.common.declared)). In Rust, `Script::read_inputs(inputs, &options)` returns `InputValues`, which `Script::evaluate` takes like a map of values, with the same options; `InputValues::into_values` reads them all. Reading follows the run's JSON depth limit, and the run's time limit starts when its inputs are read.

Exceeding a limit ends the run with `LR010`. A timeout or cancellation ends it with `LR011`. Scripts cannot catch either. A run whose cancel flag is already set fails before it starts. The time limit covers the whole run: reading the inputs, evaluating, writing the output, and scripts that `lina::Runtime.eval` or `run` start, which end at their caller's deadline whatever time limit they are given. The readers check the deadline and the cancel flag as they read (every 4,096 values, records, elements or entries, and every 64 KiB of a long string, text, field, line, scalar or part), as the writers do as they write, and a streamed run checks them every 64 records, so a large input stops within milliseconds too. Builtins check them as the size of their arguments adds up (every 65,536 bytes of text or items), and operators and conversions as the size of their operands does (`s as Number` on a long text, arithmetic on numbers of many digits), so a loop that calls `upper` on a long string stops within one call, and the builtins whose one call grows with its input (`upper`, `replace`, `orderBy`, `splitBy`, …) check them as they work. A stopped run's values are freed on a thread the process starts once, after the host has the error; without threads (WebAssembly) before. In a release build a run stops within 50 ms of its deadline or cancellation for inputs of up to 64 MiB, besides one copy of its longest string; [4.10](spec/dynamic.md#dyn.limits) gives that copy's cost and lists the builtins that run to completion and the parser pass that a stop in a long YAML scalar waits for. Builtins iterate ranges (`1 to 100000000`) without building them; where a range must become an array, `maxCollectionLen` is checked first and the deadline and cancel flag are checked while it is built, so a timeout fires within milliseconds. The log `text` is the logged value written in the Lina format (`application/lina`). It is a string written within the run's limits, as `write` writes: a value whose parts are shared (`[acc, acc]` built in a `reduce`) can be exponentially larger as text than in memory, so writing it stops at the string size limit (`LR010`) and at the deadline or a cancellation (`LR011`), and the run fails with that error. A value that has no Lina text, a function or a value nested more than 1,000 levels deep, is shown as error messages show values, cut to 1,000 characters. A run without a log callback writes nothing ([Limits in every host](#limits-in-every-host)).

### Run metrics

`lina_script_run_with_stats` runs as `lina_script_run` does and fills a caller-owned `LinaRunStats`, also when the run fails (with what the run did up to the failure). Initialise it with `lina_run_stats_init(&stats)`, which sets `stats.size`; later versions append fields and fill only those `size` covers. `stats` may be null.

| Field | Meaning |
| --- | --- |
| `steps` | Evaluation steps: function calls and items processed by builtins (what `max_steps` bounds) |
| `peak_depth` | The deepest nesting of function calls reached (what `max_call_depth` bounds) |
| `read_us` | Reading the inputs in their formats, in microseconds |
| `eval_us` | Evaluating the script |
| `write_us` | Writing the output in its format (0 for a native result) |
| `elapsed_us` | The whole run |

```c
LinaRunStats stats;
lina_run_stats_init(&stats);
LinaResult *result = lina_script_run_with_stats(script, &input, 1, &options, &stats, &err);
printf("%llu steps, depth %llu\n", (unsigned long long)stats.steps,
       (unsigned long long)stats.peak_depth);
```

The Rust facade has the same numbers in `lina::RunStats`, from `Script::run_with_stats`, `run_to_with_stats` and `evaluate_with_stats`, and compile phase times in `lina::CompileTimings`, from `Engine::compile_timed` and `compile_file_timed`. Hosts that log through `StandardHost` can pick `LogSink::StderrJson`, or format their own lines with `lina::log_json_line`. The metrics count no allocations.

### Example

```c
LinaError *err = NULL;
LinaEngine *engine = lina_engine_new(NULL, 0, &err);
const char *src = "%lina 0.1\noutput application/json\n---\n{ n: sizeOf(payload) }";
LinaScript *script = lina_engine_compile(engine, (const uint8_t *)src, strlen(src), "count.lina", NULL, &err);
if (!script) { fprintf(stderr, "%s", lina_error_rendered(err)); lina_error_free(err); return 1; }

const char *json = "[1, 2, 3]";
LinaInput input = {"payload", (const uint8_t *)json, strlen(json), "application/json"};
LinaRunOptions options;
lina_run_options_init(&options);
options.max_call_depth = 500;

LinaResult *result = lina_script_run(script, &input, 1, &options, &err);
if (result) {
    fwrite(lina_result_bytes(result), 1, lina_result_len(result), stdout);
    lina_result_free(result);
} else {
    fprintf(stderr, "%s: %s\n", lina_error_code(err), lina_error_message(err));
    lina_error_free(err);
}
lina_script_free(script);
lina_engine_free(engine);
```

`crates/lina-capi/tests/c/smoke.c` is a complete program; `cargo test -p lina-capi --test c_smoke` builds and runs it with the system C compiler. The test is skipped when no compiler is found, and it runs on Unix only.

### Streaming

`lina_script_run_stream(script, inputs, n, readers, reader_count, write, write_user_data, options, &err)` takes inputs as bytes (`LinaInput`) and through read callbacks (`LinaReader`), and writes the output through a write callback instead of returning a `LinaResult`:

```c
typedef intptr_t (*LinaReadFn)(void *user_data, uint8_t *buffer, size_t capacity); /* bytes read, 0 at the end, < 0 on error */
typedef int32_t (*LinaWriteFn)(void *user_data, const uint8_t *bytes, size_t len);  /* 0 on success */
typedef struct LinaReader { const char *name; LinaReadFn read; void *user_data; const char *mime; } LinaReader;
```

A reader named `payload` is read record by record when the script streams: its body is a `map`/`filter`/`flatMap` pipeline over `payload` (or a path such as `payload.items` or `payload.root.*item`), optionally ending in a reducing function such as `sizeOf`, `sum`, `reduce` or `joinBy`, and nothing else refers to `payload` (`lina stream-plan script.lina` tells whether a script streams and why not). The payload must be a JSON array (at the head's path), NDJSON, CSV, UTF-8 XML, a flat file without a structure or an Avro container file. Memory then stays flat for any payload size, and the output is written as it is produced. Otherwise, and for every other reader, the whole input is read first and the script runs as with `lina_script_run`. The output is byte for byte the same either way; the differences of a streamed run are that an error in a later record leaves the output of the earlier records written, and that `log` or `random` calls in different stages interleave per record.

The call returns `LINA_RUN_STREAMED` or `LINA_RUN_MATERIALIZED`, or -1 with `*error` set; the output media type is `lina_script_output_media_type`. The callbacks run on the calling thread, before the call returns. A read callback that returns a negative number, or a write callback that returns non-zero, ends the run with an error (`LR007`, "the host's read callback failed").

### Native values

Hosts pass their own objects in and get objects back without writing and parsing a data format. A native value is a byte string in Lina's value encoding, with the media type `application/vnd.lina.value` (`LINA_VALUE_MEDIA_TYPE`):

- An input (`LinaInput`) with this media type is decoded into a value. A media type the script declares for the input does not apply to it.
- `lina_script_run_value` returns the result in this encoding, and so do `lina_script_run` and `lina_script_run_stream` for a script whose output is `application/java`. A streamed run of such a script reads its payload whole first.
- The command line has no host to give native values to: `lina run` of a script whose output is `application/java` fails with `LR007`, where the Java, Python and Node hosts return the value ([Data formats](spec/formats.md)).

Each value is a tag byte and a payload. Integers are little-endian; lengths and counts are `u32`; text is a `u32` byte length and UTF-8.

| Tag | Lina type | Payload |
| --- | --- | --- |
| 0 | Null | |
| 1, 2 | Boolean `false`, `true` | |
| 3 | Number (integer) | `i64` |
| 4 | Number (floating-point) | `f64` |
| 5 | Number (decimal) | text with the number's scale, in scientific notation when the scale is negative or the value is below 1E-6, such as `1.50` or `1E+30` |
| 6 | String | text |
| 7 | Binary | `u32` length, bytes |
| 8 | Array | `u32` count, values |
| 9 | Object | `u32` count, then text key and value per entry; keys may repeat |
| 10 | Date | `i32` year, `u8` month, `u8` day |
| 11 | LocalTime | `u8` hour, `u8` minute, `u8` second, `u32` nanosecond |
| 12 | Time | local time, `i32` offset in seconds |
| 13 | LocalDateTime | date, local time |
| 14 | DateTime | date, local time, `i32` offset in seconds, text zone (an IANA name, or empty for a fixed offset) |
| 15 | TimeZone | text: an IANA name or an offset such as `+02:00` |
| 16 | Period | `i32` years, `i32` months, `i32` days |
| 17 | Period (duration) | `i64` seconds, `i32` nanoseconds (0 to 999,999,999) |

Writing a result: integers that fit in an `i64` (and have no fraction digits) use tag 3, floating-point numbers tag 4, other numbers tag 5. A Range becomes an Array of integers; Uri, Regex (its source), Key (its name) and Namespace (its URI) become Strings; metadata and XML attributes are dropped. Functions and types have no native form: the run fails with `LR007`. Reading an input: NaN and the infinities (tag 4) become the Strings `NaN`, `Infinity` and `-Infinity`, as Lina numbers have no such values. Damaged bytes (an unknown tag, a length beyond the end, invalid UTF-8, an invalid date, bytes after the value) fail with `LR007` and name the input. Arrays and objects may nest 1,000 levels deep, as the readers allow; a deeper value fails with `LR007` ("the value nests more than 1000 levels deep"), as an input and as a result. Every implementation keeps the arrays and objects it is in on a stack of its own instead of recursing, so converting a value 1,000 levels deep needs no more of the host thread's stack than a flat one, and a deeper one is refused with an error, never a stack overflow, on threads with small stacks too.

`lina::native::{encode, decode}` is the reference implementation in Rust, which the C ABI (and through it both Java backends) and the Node binding use; `de.ralsr.lina.LinaValues` is the Java one and `bindings/node/lib/values.js` the JavaScript one. The Python binding converts between Python objects and Lina values directly, also with a stack of its own.

### Privileges

Scripts ask the host for things under four privileges: `Environment` (`envVar`, `envVars`), `Resource` (`readUrl`, `evalUrl`, `runUrl`), `Execution` (`eval`, `run`, `evalUrl`, `runUrl`) and `Properties` (`prop`, `props`). Before such a call the runtime asks `Host::check_privilege`; an error fails the call with `LR009`, built by `Privilege::denied`, which names the missing privilege. `StandardHost::privileges` (a `Privileges`, by default `Resource`, `Execution` and `Properties`; `Privileges::parse("Environment,Resource")` reads a comma-separated list) decides for the standard host, which reads the process environment once `Environment` is granted. The C ABI uses the standard grants by default. To grant none, set `LINA_RUN_UNTRUSTED` in C, `untrusted(true)` in Java, `untrusted=True` in Python, `untrusted: true` in Node or start `lina serve --untrusted`. These settings apply at run time. Choose module roots separately when compiling. File access is always confined to the host's [allowed directories](#files-scripts-read).

### Files scripts read

A script reads files only from the directories its host grants, and only in these ways:

| What | Reads from |
| --- | --- |
| `import` of a module or a quoted file, `schema … from` | the module roots and the script's directory |
| flat file, Avro and Protobuf schemas of `input` and `output` | the script's directory, then the module roots |
| `readUrl("classpath:…")`, `evalUrl`, `runUrl`, `Multipart::file`, and the schemas of `read` and `write` calls (`schemaPath`, `schemaUrl`, …) | the classpath (the module roots); these need the `Resource` privilege, and without it a schema property of `read` or `write` fails with `LR007` ("the host gives no access to resources") |
| `readUrl("file:…")` | the file root (`StandardHost::file_root`, `--file-root`) only; `Resource` too |

Every one of them goes through one resolver (`crates/lina/src/sandbox.rs`), which applies the same rules:

- **By its text first.** `.` and `..` are resolved without touching the file system. A path that is then outside every granted directory is refused, whether or not something exists there, so a refusal tells a script nothing about the files outside: an import is `LC011`, a schema `LC020`, a `readUrl` `LR009`. A path with a NUL byte is refused the same way. A `classpath:` path must be relative and have no `..` at all (`LR009`). Percent escapes are decoded only in `file:` URLs, once: `%2e%2e%2f` is `../`, `%252e` is the literal name `%2e`, and escapes that do not decode to UTF-8 (`%c0%ae`) are `LR009`. No other normalization happens: fullwidth `．．／`, a backslash on Unix, or a trailing dot or space name other files, usually missing ones.
- **Then on the file system, inside the directory.** The file is opened relative to an open handle of the granted directory, one component at a time (with `cap-std`). A symbolic link is followed only when its target is relative and stays inside that directory; an absolute link is refused even when it points inside, and so is a link into another granted directory. Because the check is the open, a link swapped in between cannot lead out. A loop of links, or a path too long for the file system, is not found. The directories themselves are what the host gave, and may be links.
- **Only regular files.** A directory, FIFO, socket or device is not found (`LR008`, `LC013`, `LC020`). Lina checks the type before it opens a file and again after, and opens without blocking, so a FIFO or a device never makes a run wait.
- **A hard link is the file itself.** It has no target to check: a file hard-linked into a granted directory is readable there. Scripts cannot create links; do not hard-link a file into a module root that scripts must not read.
- **Sizes.** Schemas and the resources formats name are at most 16 MiB; modules and `readUrl` have no size limit beyond the file's.

A missing file inside a granted directory is `LR008` (`readUrl`), `LC013` (an import) or `LC020` (a schema). Other URL schemes (`http:`, `https:`, `ftp:`, `data:`, `jar:`, `jndi:`, any other, and `CLASSPATH:` in capitals) are refused with `LR009` without any network access. `Multipart::file` reports every path it cannot read as `LR008` ("cannot find the resource"), after it has checked the `Resource` privilege.

`StandardHost::file_root` is `None` by default, which refuses every `file:` URL. `classpath` lists the directories `readUrl("classpath://…")` reads from.

The WebAssembly backend of lina-java reads the files under its module roots into memory when the engine is built, by the same rules: it leaves out what is not a regular file, absolute links and links whose target is outside the root, and does not descend into linked directories.

**The module roots are the classpath on every host.** `readUrl("classpath://data/rates.json")`, `evalUrl` and `runUrl` read `data/rates.json` from the first module root that has it, with the same rules everywhere: the path is relative to a root, `..`, absolute paths and prefixes are refused, a missing file fails with `LR008` ("cannot find the resource `data/rates.json`"), and a host without module roots refuses every `classpath:` URL with `LR009`. The command line takes the roots from `--path`; the C ABI from `lina_engine_new`'s `module_roots`; lina-java, Camel, Quarkus and Spring Boot from the engine's module roots (directory entries; `classpath:prefix` entries name Java class path resources, which `readUrl` does not read); Python from `module_roots` and Node from `moduleRoots`. On the WebAssembly backend of lina-java, every file under the module roots is read into memory when the engine is built and is the classpath (`lina_wasm_engine_new`). In Rust, `StandardHost::with_classpath_of(&script)` gives a host the classpath of the engine that compiled `script` (`Engine::with_module_roots`, `Engine::with_modules` for in-memory files or `Engine::with_classpath_files` for a classpath alone); `lina serve` and the Python and Node bindings use it.

### Declared inputs

An input that the script's `input` directive declares must be given, on every host: a run that does not give it fails before the script runs with `LI007`, naming the input and its format (`Script::check_inputs`, called by `run`, `run_to` and `evaluate`). It is never read as empty content; give empty content (zero bytes) to read a declared input as empty. See [selecting the input format](spec/formats.md#formats.common.inputs).

### Module resolution

Scripts import modules by name (`import * from acme::billing::Fees`). An engine looks for them in this order: the bundled standard library, in-memory modules (`Engine::with_modules`), the host's resolvers, then files under the module roots and the script's directory.

- **Host resolvers.** In Rust, implement `lina::ModuleResolver` (or wrap a closure in `CallbackResolver`) and add it with `Engine::with_resolver`, or pass it to one compilation with `Engine::compile_with(source, resolver)`. A resolver returns the module's source (`ResolvedModule`), `None` to let the next place answer, or an error that fails the import. In C, `lina_engine_add_module_resolver(engine, resolve, user_data, &error)` adds a `LinaModuleFn` callback: it gets the module path (`acme::billing::Fees`) and a `kind` that holds `LINA_MODULE_DEFAULT`, and returns NUL-terminated UTF-8 source or `NULL`. It sets `*kind` to `LINA_MODULE_ERROR` when the text is a message that fails the import. The text must stay valid until the compilation returns; Lina copies it at once. The callback runs on whichever thread compiles, so it must be thread-safe, and it must not unwind. The WebAssembly build imports the callback as `lina_host.module`; `lina_wasm_module_fn()` returns its table index. In Java, see [Modules from the class path](#modules-from-the-class-path).
- **Bounded compilation.** `Engine::within_limits(&limits)` compiles within the time limit of `limits`, which starts then, and its memory limit: a compilation that reaches either fails with `LR011` or `LR010`, as a run does (the error's `kind` is the runtime's). A few lines can make the type checker's work grow fast, so a host that compiles untrusted scripts sets it; `lina run` compiles within its limits, and the scripts `eval` and `run` start are compiled within the calling run's. The other hosts' compile calls take no limits.
- **Allow-list.** `Engine::with_allowed_modules(ModuleAllowList::new(["acme::billing::Fees", "shared::*"]))` lets scripts import only the listed modules (`name::*` allows every module under `name`); the standard library (`lina::…`) is always allowed, and quoted file imports are refused. An import that is not allowed fails compilation.

### Properties

`prop(name)`, imported from `lina::Runtime`, reads a host property; `props()` lists them. A run answers them from `LinaRunOptions.properties` first, then from the `property` callback. The callback runs on the thread running the script and returns a string that must stay valid until the run returns (Lina copies it at once), or `NULL` for an unknown name. `props()` lists only `properties`.

### Panics

Every entry point that runs Lina code runs it inside `std::panic::catch_unwind`, and the free functions drop their handle inside it; the rest (`lina_version`, `lina_abi_version`, `lina_run_options_init`, `lina_run_stats_init`) only return a constant or fill a struct. A panic becomes a `LinaError` with code `LI099` and kind `internal`, and nothing unwinds into the caller. Rust's default panic hook still prints the panic message to standard error; the ABI does not install a global hook.

## Java (`de.ralsr.lina:lina-java`)

The binding uses the Foreign Function and Memory API (`java.lang.foreign`) and needs Java 25 or newer: it is compiled with `--release 25`. Run the JVM with `--enable-native-access=ALL-UNNAMED`. Without it, Java 25 and 26 print a warning on the first native call, and a future release will refuse the call. The jar's manifest sets `Enable-Native-Access: ALL-UNNAMED`, which takes effect when the jar is launched with `java -jar`.

```java
try (LinaEngine engine = Lina.engine();
     LinaScript script = engine.compile("""
         %lina 0.1
         output application/json
         ---
         { total: sum(payload.items map ((i) -> i.price)) }""")) {

    LinaResult result = script.run(LinaInput.json("{\"items\": [{\"price\": 1}, {\"price\": 2.5}]}"));
    result.mediaType();   // "application/json"
    result.text();        // {"total": 3.5}
}
```

| Type | Purpose |
| --- | --- |
| `Lina` | `engine()`, `engine(Path... moduleRoots)`, `builder()` and `version()` (of the default backend) |
| `LinaEngine.Builder` | `LinaEngine.builder()` or `Lina.builder()`: `moduleRoots(Path...)`, `moduleResolver(LinaModuleResolver)` ([Modules from the class path](#modules-from-the-class-path)), `backend(Backend)` ([Backends](#backends)) and `build()` |
| `LinaEngine` | `compile(source)`, `compile(source, name, limits)`, `compile(source, name)`, `load(byte[] program)` and `backend()`; thread-safe; `AutoCloseable` |
| `Backend` | `FFM` (the default) and `WASM`; `fromSystemProperty()` reads `lina.backend`; `isAvailable()` |
| `LinaScript` | `run(LinaInput payload)`, `run(Map<String, LinaInput>)`, and overloads taking `LinaRunOptions`; `run(InputStream payload, mime, OutputStream out)` and `run(inputs, payload, mime, out, options)`, which stream; `evaluate(Map<String, ?> inputs[, options])`, which returns Java objects; `toBytes()`; also `outputMediaType()`, `writesValue()` (the output is `application/java`), `inputs()` and `usesInput(name)` |
| `LinaRunInfo` | What a streamed run returns: `mediaType()` and `streamed()` |
| `LinaInput` | `of(byte[], mime)`, `of(String, mime)`, `json(String)` and `value(Object)`, a Java object as a native value; `isValue()` |
| `LinaResult` | `bytes()`, `mediaType()`, `text()` (decoded with the media type's `charset`, else UTF-8); `isValue()` and `value()` for a script that writes `application/java` |
| `LinaValues` | `encode(Object)` and `decode(byte[])` |
| `LinaException` | `code()`, `kind()`, `line()`, `column()`, `module()`, `help()`, `dataPath()` (where in the data, such as `payload.items[2].price`, or null), `rendered()`, `detail()` |
| `LinaLimits` | Builder: `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout(Duration)` ([Limits in every host](#limits-in-every-host)) |
| `LinaRunOptions` | Builder methods include `limits`, `untrusted(boolean)`, `fixedClock(Instant)`, `timeZone`, `randomSeed`, `cancellation`, `logger`, `property(name, value)`, `properties(Map)` and `propertyResolver(Function<String, String>)` for `prop()` |
| `LinaCancellation` | `create()`, `cancel()` (from any thread), `reset()`, `isCancelled()`; one token can serve many runs; a run started while it is raised stops soon too |
| `LinaLogger` | `(level, prefix, text)`; the default is `LinaLogger.system()` (`System.Logger` named `de.ralsr.lina.script`) |

Use `engine.compile(source, name, limits)` to apply the timeout and memory limit of a `LinaLimits` to compilation. A zero timeout sets no deadline. The script starts each run with a separate budget. `LinaRunOptions.builder().untrusted(true).build()` denies access to host resources, nested scripts, properties and the environment. The native and WebAssembly backends apply the same rules.

### Native values in Java

`LinaInput.value(object)` passes a Java object to a script without a data format, and a script that writes `application/java` returns Java objects: `result.value()`, or `script.evaluate(inputs)` for any script, whatever its output directive. `evaluate` takes plain objects as inputs; a `LinaInput` among them is passed as it is.

```java
try (LinaEngine engine = Lina.engine();
     LinaScript script = engine.compile("""
         %lina 0.1
         import prop from lina::Runtime
         output application/java
         ---
         { ids: payload.orders.id, due: payload.due + |P1D|, host: prop('api.host') }""")) {

    Map<String, Object> inputs = new HashMap<>();
    inputs.put("payload", Map.of("orders", List.of(Map.of("id", "A")), "due", LocalDate.of(2026, 10, 20)));
    Object out = script.evaluate(inputs, LinaRunOptions.builder().property("api.host", "example.org").build());
    // {ids=[A], due=2026-10-21, host=example.org}
}
```

| Java | Lina | Back to Java |
| --- | --- | --- |
| `null`, `Optional.empty()` | Null | `null` |
| `Boolean` | Boolean | `Boolean` |
| `Byte`, `Short`, `Integer`, `Long`, `BigInteger` | Number | `Integer` when it fits, else `Long`, else `BigInteger` |
| `BigDecimal` | Number, with its scale | `BigDecimal` |
| `Float`, `Double` | Number (NaN and the infinities become Strings) | `Double` |
| `CharSequence`, `Character`, enum constants (their name) | String | `String` |
| `byte[]`, `ByteBuffer` (its remaining bytes) | Binary | `byte[]` |
| `Map` (keys with `String.valueOf`) | Object | `LinkedHashMap`, in key order; of repeated keys the last value wins |
| `Iterable`, arrays | Array | `ArrayList` |
| records | Object of their components | `LinkedHashMap` |
| `LocalDate`, `LocalTime`, `OffsetTime`, `LocalDateTime` | Date, LocalTime, Time, LocalDateTime | the same types |
| `ZonedDateTime`, `OffsetDateTime`, `Instant` (UTC), `java.util.Date` (UTC), `Calendar` | DateTime | `ZonedDateTime` |
| `ZoneId` | TimeZone | `ZoneId` |
| `Period`, `Duration` | Period | `Period`, `Duration` |
| anything else (`UUID`, `URI`, beans, …) | String, from `toString()` | |

Ranges become lists of integers; Uri, Regex, Key and Namespace values become Strings. A function or type result fails with `LR007`. Decoded maps and lists are mutable. `encode` refuses an object that contains itself and nesting deeper than 1,000 levels (`IllegalArgumentException`), and `decode` refuses bytes nested deeper. Both keep the containers they are in on a stack of their own, so they need no deep thread stack: the tests convert values 1,000 levels deep, and refuse values 100,000 levels deep, on a thread with a 256 KiB stack, on both backends. JavaBeans are not read through their getters; convert them to maps, or make them records.

A `propertyResolver` is asked on demand, on the thread running the script, for properties the `properties` map lacks. It returns null for an unknown name; an exception it throws counts as null.

The `lina serve` client (`de.ralsr.lina.serve`) sends inputs in data formats only and refuses native values with `IllegalArgumentException`.

### Modules from the class path

Modules packaged in a jar cannot be module roots, which are directories. Add a resolver instead:

```java
LinaEngine engine = LinaEngine.builder()
        .moduleResolver(LinaModuleResolver.classpath("lina"))  // acme::billing::Fees -> lina/acme/billing/Fees.lina
        .build();
```

`LinaModuleResolver.classpath(prefixes…)` (or `classpath(classLoader, prefixes…)`) maps `acme::billing::Fees` to the resource `<prefix>/acme/billing/Fees.lina`. It tries each prefix in turn; without one it looks at the root of the class path. Path segments such as `..` never match, so a prefix confines scripts to its part of the class path. Sources must be UTF-8.

Any `LinaModuleResolver` works: it gets the module path and returns a `LinaModule` (`LinaModule.of(source)`), or null to let the next place answer. An exception it throws fails the import, with its message in the compile error. Resolvers are asked after the standard library and before the module roots, in the order they were added, on the compiling thread; they must be thread-safe. Both backends call them. On the WebAssembly backend, files under the module roots are read into memory when the engine is built and are asked before the resolvers. Compiled programs hold their modules, so `load` asks no resolver. camel-lina (`moduleRoots=classpath:prefix`) and the Spring Boot starter (`lina.module-paths=classpath:prefix`) use the class path resolver.

### Streams and compiled programs

`script.run(payload, "application/json", out)` reads the payload from an `InputStream` and writes the output to an `OutputStream` through `lina_script_run_stream` (see [Streaming](#streaming)): record by record when the script streams, else after reading the whole stream. The streams are used on the calling thread and are not closed. An `IOException` thrown by either stream is rethrown, with the Lina error attached as a suppressed exception.

`script.toBytes()` returns the compiled program and `engine.load(bytes)` turns it back into a script without compiling; see [Compiled programs](#compiled-programs). Loading bytes from another Lina version throws `LinaException` with code `LI093`.

### Lifecycle and threading

- `LinaScript` is thread-safe, and one script can serve many threads. The tests run one script from 16 platform threads (200 runs each) and from 64 virtual threads.
- Each handle is guarded by a read-write lock: runs take the read lock, and `close()` waits for runs in progress before it frees the native handle. Using a closed handle throws `IllegalStateException`.
- Handles that are never closed are freed by a `Cleaner` once unreachable.
- A native call pins a virtual thread to its carrier for the duration of the run. Use limits or a timeout on long scripts.
- An exception thrown by a `LinaLogger` is caught and ignored, because an exception escaping an FFM upcall would end the JVM.

### Loading the native library

`lina-java` loads the library bundled in its jar, so it never runs a stale or foreign build that happens to be on the system's library path. In order:

1. The file named by the system property `lina.native.path`, for example `-Dlina.native.path=/opt/lina/liblina_capi.so`.
2. The file named by the environment variable `LINA_NATIVE_PATH`.
3. The classpath resource `/de/ralsr/lina/native/<os>-<arch>/liblina_capi.<ext>` (`lina_capi.dll` on Windows), extracted to a temporary file. `<os>` is `darwin`, `linux` or `windows`; `<arch>` is `aarch64` or `x86_64`.

`java.library.path`, and so `LD_LIBRARY_PATH`, `DYLD_LIBRARY_PATH` and `PATH`, is never searched. An override that names no file fails with `UnsatisfiedLinkError`, which names the property or variable.

The jar built on a machine contains that machine's library; a local build on Apple Silicon produces `de/ralsr/lina/native/darwin-aarch64/liblina_capi.dylib`. The binding checks `lina_abi_version()` when it loads and refuses a library built for another ABI version.

### Natives for other platforms

A release jar should carry every platform's library. In CI:

1. Run a build matrix with one job per target (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`). Each job runs `cargo build -p lina-capi --release --target <triple>` and uploads its library as an artifact.
2. In the packaging job, download the artifacts into `bindings/java/native/de/ralsr/lina/native/<os>-<arch>/`, for example `bindings/java/native/de/ralsr/lina/native/linux-x86_64/liblina_capi.so`. The `native/` directory is a resource root of `lina-java` and is ignored by git.
3. Package with `mvn install -f bindings/pom.xml -Dlina.cargo.skip=true`.

The directory can be overridden with `-Dlina.native.prebuilt=/path`.

### Out of process (`de.ralsr.lina.serve`)

`lina-java` also contains `de.ralsr.lina.serve`, a pure-Java client of [`lina serve`](serve.md). It runs scripts in separate `lina serve` processes rather than in the JVM, so a crash or a runaway script costs one worker, never the host. It loads no native library and needs only the `lina` executable. `LinaServeClient` drives one worker; `LinaServePool` shares several among threads and replaces those that die or hang. Inputs are `LinaInput`, and errors are `LinaServeException`, a `LinaException` with the same codes. See [Java client pool](serve.md#java-client-pool).

### Backends

`lina-java` runs scripts through a backend (`de.ralsr.lina.spi.LinaBackend`). The API, the error codes and the results are the same on both; the lina-java test suite runs on each.

| Backend | Artifact | Runs | Needs |
| --- | --- | --- | --- |
| `Backend.FFM` (default) | `lina-java` | `liblina_capi` through the Foreign Function and Memory API | the library for the platform, `--enable-native-access`, FFM support (native images: not on macOS x64) |
| `Backend.WASM` | `de.ralsr.lina:lina-java-wasm` | `lina_capi.wasm` in [Chicory](https://chicory.dev), a pure-Java WebAssembly runtime (Apache-2.0) | nothing native: plain JVM bytecode |

Choose per engine with `LinaEngine.builder().backend(Backend.WASM)`, or for every engine that does not choose with `-Dlina.backend=wasm` (`ffm` is the default). The WASM backend is found through `ServiceLoader`; selecting it without `lina-java-wasm` on the class path throws `IllegalStateException`. Compiled programs ([Compiled programs](#compiled-programs)) move between backends: `toBytes()` on one loads with `load` on the other.

## WebAssembly backend (`de.ralsr.lina:lina-java-wasm`)

```xml
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-java-wasm</artifactId>
  <version>0.1.0</version>
</dependency>
```

```java
try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).moduleRoots(Path.of("modules")).build();
     LinaScript script = engine.compile("%lina 0.1\nimport fee from lib::Fees\n---\nfee(payload.n)")) {
    script.run(LinaInput.json("{\"n\": 21}")).text();
}
```

How it is built:

- `lina-capi` compiles for `wasm32-wasip1` with the `wasm` Cargo profile (the release profile at `opt-level = "s"`). The module exports the C ABI of `lina.h` with 32-bit pointers and helpers in `crates/lina-capi/src/wasm.rs`: buffer allocation, an engine whose module roots are in memory (`lina_wasm_engine_new`: every file under them, the `.lina` files as modules and all of them as the classpath), and the table indices of five host functions it imports from `lina_host` (`log`, `property`, `read`, `write`, `module`), which the Java side passes where `lina.h` expects callbacks. It also imports `lina_host.cancelled` for cancellation. Its WASI imports cover the clock (for `now()` and timeouts), random bytes (for `random` and `uuid`) and standard error (for panic messages). The time zone database is compiled in.
- The Maven build translates the module into JVM bytecode with Chicory's build-time compiler (`chicory-compiler-maven-plugin`, class `de.ralsr.lina.wasm.internal.LinaCapiModule`); every function compiles, none falls back to the interpreter. No WebAssembly is interpreted or compiled at run time, and nothing needs reflection, so a native image can run it without FFM (`quarkus.lina.backend=wasm`, see [Quarkus](#configuration)). The artifact's `META-INF/native-image` adds the module's metadata resource and initializes the runtime at run time; with `-Dlina.backend=wasm` at image build time, `lina-java`'s feature leaves the native library out of the image and makes the WebAssembly backend the image's default (`-Dlina.backend` at run time still overrides it). The Quarkiverse `quarkus-chicory` extension is not needed, because nothing is compiled at run time; it can be present.

How it runs:

- A WebAssembly instance is single-threaded. The backend keeps a pool of instances, each with its own platform thread; a run is handed to an idle instance and the caller waits (virtual threads unmount while they wait). A script is compiled in the instance that compiles it first, which reports its errors, and again in each other instance on its first run there (from its program, if it was loaded with `load`). `lina.wasm.instances` sets the most instances (default: the number of processors, at most 4), and so the most concurrent runs; more callers queue.
- The engine copies regular files from the module roots into memory when it starts, up to 16 MiB per file. Rebuild the engine to see later changes. A file named `lib/Fees.lina` can be imported as `lib::Fees` or `"./lib/Fees.lina"`. Quoted paths and schema references resolve relative to the importing file. Absolute paths and paths that lead outside the virtual root fail. The same files supply the classpath, including `readUrl("classpath://data/rates.json")`, flat file and Avro schemas and Protobuf descriptors.
- Limits: the same as on FFM, including the default call depth of 10,000. Lina cannot grow its stack in WebAssembly, so the module has a 32 MiB stack in its memory, and compiled WebAssembly calls are Java calls, so each instance's thread has a 512 MiB Java stack (`-Dlina.wasm.stackSize` in MiB; reserved address space, committed as used). A script that still runs out of either stack fails with `LR010`, and the instance is replaced. There is no WebAssembly fuel metering (Chicory has none for compiled code); `maxSteps` is Lina's own fuel and works the same on both backends, and so do timeouts (`LR011`, from the WASI clock).
- The WebAssembly instance polls `lina_host.cancelled` on its own thread. The host checks the Java token and the run stops with `LR011` when the caller cancels it.
- Callbacks (`LinaLogger`, the property resolver, the streams of a streamed run) run on the instance's thread, not on the caller's.
- A panic in Lina aborts the instance (`wasm32-wasip1` has no unwinding). The run fails with `LI099`, which includes the panic message, and the instance is replaced; other runs continue.

Trade-offs, measured on an Apple M-series laptop (JDK 26, one thread, after warm-up):

| | FFM | WASM |
| --- | --- | --- |
| Compile a small script (first engine, cold JVM) | 0.3 s | 0.3 s |
| Map 20 objects (JSON in and out) | 35 µs | 0.5 ms |
| `fib(22)`, about 57,000 calls | 13 ms | 360 ms |
| Map 100,000 objects | 90 ms | 1.1 s |
| Memory | the library, shared | 33 MiB of WebAssembly memory per instance, growing with the data |
| Artifact | 10 MB library per platform | 11 MB of bytecode, any platform |

The WASM backend is 10 to 30 times slower than FFM. Use it where a native library cannot be loaded: a native image on a platform without FFM support, environments that forbid native code or `--enable-native-access`, or platforms without a prebuilt library. HotSpot does not JIT-compile methods over 8,000 bytes of bytecode; `-XX:-DontCompileHugeMethods` makes long-running services faster on this backend at the price of a slow warm-up. The size-optimized build is used because it makes such methods rarer: at `opt-level = 3` runs were 2.5 times slower again.

Tests: `mvn install -f bindings/pom.xml` runs the lina-java tests (`LinaTest`, `HostBindingsTest`, `LinaValuesTest`) a second time in `lina-java-wasm` with `-Dlina.backend=wasm` and without native access, plus `WasmBackendTest` (backend selection, no native library loaded, in-memory modules, concurrent instances, programs moving between backends, the default depth limit). `camel-quarkus-lina` has `LinaWasmBackendTest`, which runs routes with `quarkus.lina.backend=wasm`.

## Camel (`de.ralsr.lina:camel-lina`)

The `lina:` component is modelled on camel-jslt (a `ResourceEndpoint` with a content cache) and camel-datasonnet (body, headers and properties as inputs). It targets Camel 4.22.

```java
from("direct:order").to("lina:classpath:transforms/order.lina");
from("file:in").to("lina:file:/etc/transforms/map.lina?inputMediaType=application/json").to("file:out");
from("direct:dynamic").to("lina:inline?allowTemplateFromHeader=true");   // script in the CamelLinaScript header
```

The resource URI accepts the usual Camel schemes: `classpath:`, `file:`, `http:`, `ref:` and `bean:`.

### Inputs and output

Only inputs the script refers to are built, so unused headers are not serialized.

| Script input | Source |
| --- | --- |
| `payload` | The body. A map, collection, array (other than `byte[]` and `char[]`), number, boolean, record or `java.time` value is passed as a [native value](#native-values-in-java). Any other body is converted to bytes; its media type comes from the endpoint option `inputMediaType`, else the `Content-Type` header (unless it is `application/java` or `application/vnd.lina.value`), else the script's `input` directive, else `application/json`. A media type declared by the script's `input` directive wins for bytes. A `null` body is JSON `null`. |
| `headers` | Message headers |
| `properties` | Exchange properties |
| `variables` | Exchange variables |

Header, property and variable values are native values, so numbers stay numbers, `byte[]` is Binary, dates are dates and maps are objects (see the [mapping](#native-values-in-java)). A value that cannot be converted (it contains itself, or nests too deeply) is passed as its `toString()`.

For `prop(name)` and `props()`, set the properties you want scripts to see in `LinaRunOptions`. These are separate from the exchange's `properties` input. For trusted scripts, `resolveProperties=true` also lets `prop(name)` query Camel's property sources, which can include credentials.

```java
from("platform-http:/orders")
    .setProperty("customer", constant("ACME"))
    .to("lina:classpath:scripts/orders.lina");   // headers.trace, properties.customer, variables.step
```

The output bytes become the body (`byte[]`), and `Content-Type` is set to the script's output media type. A script that writes `application/java` sets the body to Java objects (maps, lists, strings, numbers, `java.time` values) and `Content-Type` to `application/java`.

A body that is an `InputStream` (for example from the `file:` or `http:` components without stream caching) is passed as a stream, so a script that streams reads it record by record; the output is still collected into one `byte[]` body.

### Compilation and errors

The script is compiled once per endpoint when the endpoint starts, so a broken script stops the route from starting. A script whose compiled program is on the class path as `META-INF/lina/compiled/<SHA-256 of the source>.bin` (`de.ralsr.lina.LinaPrograms`, written by the Quarkus extension at build time) is loaded instead of compiled; a program from another Lina version is ignored and the script is compiled. The endpoint or expression's timeout and memory limit apply separately to compilation and execution. With `allowTemplateFromHeader=true`, compilation is deferred to the first exchange. With `contentCache=false`, the resource is read and compiled on every exchange. Scripts sent in the `CamelLinaScript` header are compiled once per distinct source; the endpoint caches 64 of them. Failures surface as `de.ralsr.lina.LinaException` on the exchange, so `onException(LinaException.class)` handles them.

### Options

| Option | Level | Description |
| --- | --- | --- |
| `contentCache` | component, endpoint | Cache the compiled script (default `true`) |
| `allowTemplateFromHeader` | component, endpoint | Honour the `CamelLinaScript` and `CamelLinaResourceUri` headers (default `false`). This lets message senders run code. |
| `inputMediaType` | endpoint | The media type of the body |
| `headersInput`, `propertiesInput`, `variablesInput` | endpoint | Input names; an empty value binds nothing |
| `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout` | component, endpoint | Limits; 0 inherits (endpoint from component, component from Lina's defaults) |
| `timeZone` | component, endpoint | The zone of `now()` |
| `moduleRoots` | component | Comma-separated directories for imports; an entry `classpath:prefix` imports modules from the class path under `prefix`, inside jars too |
| `resolveProperties` | component | Allow `prop(name)` to read Camel's property sources (default `false`). A resolver set on `runOptions` takes precedence. |
| `engine`, `runOptions` | component | A shared `LinaEngine`; base `LinaRunOptions` (clock, logger, limits) |
| `backend` | component | `ffm` or `wasm` ([Backends](#backends)); default: the `lina.backend` system property, else `ffm` |

The standalone component sends `log` to the SLF4J logger `de.ralsr.lina.script` unless you supply `runOptions` with another logger.

### Language

```java
from("direct:a").transform().language("lina", "%lina 0.1\n---\n{ id: payload.id }");
from("direct:b").filter().language("lina", "resource:classpath:is-vip.lina").to("direct:vip");
```

The language binds inputs as the component does, and it uses the `lina` component's engine, limits and properties. Each distinct script is compiled once, when the route is built. An expression returns Java objects for `application/java`, a `String` for text media types (JSON, XML, CSV, YAML, `text/*`, `application/lina`, NDJSON, URL-encoded) and `byte[]` otherwise. A predicate matches when the output is `true` (the Boolean, for `application/java`).

## Quarkus (`de.ralsr.lina:quarkus-lina`, `de.ralsr.lina:camel-quarkus-lina`)

There are two extensions, both in the Quarkiverse layout (`runtime`, `deployment`), built against Quarkus 3.40.2:

- `quarkus-lina` runs scripts in any Quarkus application, without Camel.
- `camel-quarkus-lina` adds the `lina` Camel component and language (Camel Quarkus 3.40.1, Camel 4.22.2) and builds on `quarkus-lina`, so everything below applies to it too. It also has `integration-tests`.

```xml
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>quarkus-lina</artifactId>         <!-- or camel-quarkus-lina for Camel routes -->
  <version>0.1.0</version>
</dependency>
```

```java
@Inject LinaScripts scripts;    // de.ralsr.lina.quarkus.LinaScripts

String out = scripts.run("transforms/order.lina", LinaInput.json(body)).text();
```

The extensions do the following:

- `quarkus-lina` produces a `LinaEngine` and a `LinaRunOptions` bean from `quarkus.lina.*` (default beans: an application's own replace them) and a `LinaScripts` bean that runs scripts by class path location (`transforms/order.lina`), loading the program the build compiled when there is one. `prop(name)` and `props()` see the entries you share under `quarkus.lina.properties`.
- `camel-quarkus-lina` registers the `lina` component as a CDI bean. Both the component and the `lina` language use the application's `LinaEngine` and `LinaRunOptions` beans.
- With `quarkus-micrometer`, runs of `LinaScripts` are recorded: the timer `lina.script.runs` (tags `script` and `outcome`: `success`, the Lina error code such as `LR010`, or `error`) and the counter `lina.script.compile.errors` (tags `script` and `code`), as in the [Spring Boot starter](#metrics). Camel routes through the `lina` component are timed by Camel's own route metrics (`camel-quarkus-micrometer`).
- With `quarkus-smallrye-health`, a readiness check named `Lina` compiles and runs `1 + 1` on the engine: UP with the backend and version, DOWN with the error code.
- At build time, it compiles every script in the application's resources (`src/main/resources`) that `quarkus.lina.validation.include` selects. Any compile error fails the build, and the message lists the diagnostics of every failing script:

  ```text
  1 Lina script(s) failed to compile:

  error[LP001]: expected property name after selector
   --> transforms/broken.lina:3:9
  ```

  The validated scripts are listed in `META-INF/lina/scripts.list`, and their compiled programs are added to the application as `META-INF/lina/compiled/<SHA-256 of the source>.bin`. At start-up the `lina` component and language load these programs instead of compiling the scripts again (see [Compiled programs](#compiled-programs)); a script that changed since the build, or a program from another Lina version, is compiled as before.
- In dev mode, it watches `.lina` files; a change restarts the application so endpoints recompile.
- In JVM mode, it produces `ModuleEnableNativeAccessBuildItem`. Quarkus then writes `Enable-Native-Access: ALL-UNNAMED` into `quarkus-run.jar` and adds `--enable-native-access=ALL-UNNAMED` to the launch arguments it renders.
- In native mode, it marks the FFM classes for run-time initialization and adds every `.lina` resource, the compiled programs and the script list to the image. See [Native image](#native-image).

### Configuration

| Key | Phase | Default | Meaning |
| --- | --- | --- | --- |
| `quarkus.lina.properties.*` | run time | none | Properties shared with scripts. For instance, `quarkus.lina.properties."app.host"=${app.host}` makes `prop("app.host")` available. |
| `quarkus.lina.max-call-depth` | run time | 10000 | Nested calls per run |
| `quarkus.lina.max-steps` | run time | unlimited | Evaluation steps per run |
| `quarkus.lina.max-string-bytes` | run time | 256 MiB | Longest built string |
| `quarkus.lina.max-collection-len` | run time | 10^8 | Largest array or object |
| `quarkus.lina.max-output-bytes` | run time | unlimited | Most bytes of a run's output |
| `quarkus.lina.max-json-depth` | run time | 1000 | Deepest nesting the JSON reader accepts |
| `quarkus.lina.max-memory-bytes` | run time | unlimited | Most heap bytes a compilation or run may hold ([The memory limit](#the-memory-limit)) |
| `quarkus.lina.timeout` | run time | none | Wall-clock limit per runtime compilation and per run, for example `5s`. Zero disables the deadline. |
| `quarkus.lina.time-zone` | run time | UTC | Zone of `now()` |
| `quarkus.lina.module-roots` | run time | none | Directories scripts may import from, and `classpath:prefix` entries, which import from the class path under `prefix` (also when the build compiles the scripts) |
| `quarkus.lina.backend` | build time, fixed at run time | `ffm` | `ffm` or `wasm` ([Backends](#backends)). `wasm` needs `de.ralsr.lina:lina-java-wasm`; the extension then adds no native access, and a native image leaves the native library out. The build compiles the scripts with the native library either way; the programs load into both. |
| `quarkus.lina.validation.enabled` | build time | `true` | Compile scripts during the build |
| `quarkus.lina.validation.include` | build time | `**.lina` | Globs of scripts to compile, relative to the resource root |
| `quarkus.lina.validation.exclude` | build time | none | Globs of scripts to skip |
| `quarkus.lina.validation.precompile` | build time | `true` | Add the compiled programs to the application, so scripts are loaded, not compiled, at start-up |
| `quarkus.lina.metrics.enabled` | build time | `true` | Record runs in Micrometer when the application has `quarkus-micrometer` |
| `quarkus.lina.health.enabled` | build time | `true` | Add the readiness check when the application has `quarkus-smallrye-health` |

### Tests

- `quarkus-lina/deployment`: `QuarkusLinaTest` runs scripts through `LinaScripts`, checks limits, `prop()`, class path modules, the Micrometer timers, the readiness check and the compiled programs.
- `quarkus-lina/deployment`: `LinaProcessorTest` compiles a script whose module is in an archive, as a packaged build presents the application's resources.
- `camel-quarkus-lina/deployment`: `BrokenScriptFailsTheBuildTest` asserts the build failure, and `LinaExtensionTest` checks that configuration reaches the component and is enforced, runs routes, checks the script list, and loads a compiled program the build added. Both use `QuarkusExtensionTest`.
- `quarkus-lina/integration-tests` exercises class path imports, properties, compiled scripts, Java values, limits and readiness over HTTP. `LinaScriptsTest` runs on the JVM and `LinaScriptsIT` against the packaged application.
- `camel-quarkus-lina/integration-tests` contains a sample application with routes and REST endpoints. `LinaRoutesTest` (`@QuarkusTest`) runs in JVM mode. `LinaRoutesIT` (`@QuarkusIntegrationTest`) runs the same tests against the packaged application: the runner jar by default, or the native executable with `-Dnative`.

## Spring Boot (`de.ralsr.lina:lina-spring-boot-starter`)

The starter auto-configures Lina in a Spring Boot 4 application. It is built against Spring Boot 4.0.8.

```xml
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-spring-boot-starter</artifactId>
  <version>0.1.0</version>
</dependency>
```

Run the JVM with `--enable-native-access=ALL-UNNAMED` (see [Java](#java-deralsrlinalina-java)), or use the [WebAssembly backend](#webassembly-backend-deralsrlinalina-java-wasm) with `lina.backend=wasm`.

The starter defines these beans. Each one backs off when the application defines its own bean of the same type. The timeout and memory limit apply separately to first-use compilation and to each run.

| Bean | Purpose |
| --- | --- |
| `LinaEngine` | Built from `lina.backend` and `lina.module-paths`; closed on shutdown |
| `LinaRunOptions` | `lina.limits.*` and `lina.time-zone`; used by every run of `LinaScripts` and by the health check |
| `LinaScripts` | Compiles scripts from Spring resource locations, caches them and runs them with the `LinaRunOptions`: `run(location, LinaInput)`, `run(location, Map<String, LinaInput>)`, `evaluate(location, Map<String, ?>)`, `script(location)`, `evict(location)` |
| `LinaMetrics` | With Micrometer and a `MeterRegistry` bean: the meters below |
| `LinaHealthIndicator` | With Spring Boot's health support (`spring-boot-health`, part of Actuator): the `lina` health contributor |

```java
@Service
class Orders {
    private final LinaScripts scripts;

    Orders(LinaScripts scripts) {
        this.scripts = scripts;
    }

    String total(String json) {
        return scripts.run("classpath:transforms/order.lina", LinaInput.json(json)).text();
    }
}
```

A script compiles on first use and is then shared between threads. A script that fails to compile is not cached and throws `LinaException`. A location with no resource throws `IllegalArgumentException`. The location without its scheme (`transforms/order.lina`) is the name shown in errors.

### Spring Boot configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `lina.backend` | the system property `lina.backend`, else `ffm` | `ffm` (native library) or `wasm` (Chicory; needs `de.ralsr.lina:lina-java-wasm`) |
| `lina.module-paths` | none | Where scripts import modules from: plain paths or locations such as `file:/opt/lina/modules` (directories on the file system), and `classpath:prefix`, which imports from the class path under `prefix`, inside jars too |
| `lina.time-zone` | UTC | Zone of `now()`: an IANA name, an offset, `UTC` or `system` |
| `lina.limits.max-call-depth` | 10000 | Nested calls per run |
| `lina.limits.max-steps` | unlimited | Evaluation steps per run |
| `lina.limits.max-string-bytes` | 256MB | Longest built string, as a data size (`1MB`); a plain number is bytes |
| `lina.limits.max-collection-len` | 10^8 | Largest array or object |
| `lina.limits.max-output-bytes` | unlimited | Most bytes of a run's output, as a data size (`10MB`); a plain number is bytes |
| `lina.limits.max-json-depth` | 1000 | Deepest nesting the JSON reader accepts |
| `lina.limits.max-memory-bytes` | unlimited | Most heap memory a run may hold, as a data size (`512MB`); a plain number is bytes ([The memory limit](#the-memory-limit)) |
| `lina.limits.timeout` | none | Wall-clock limit per run, as a duration (`5s`) |
| `management.health.lina.enabled` | `true` | The `lina` health indicator |

The jar contains configuration metadata, so IDEs complete and document these keys.

### Metrics

When Micrometer is on the class path and the application has a `MeterRegistry`, runs through `LinaScripts` are recorded:

| Meter | Type | Tags |
| --- | --- | --- |
| `lina.script.runs` | Timer | `script` (the location), `outcome`: `success`, the Lina error code (`LR010`, ...) or `error` for other exceptions |
| `lina.script.compile.errors` | Counter | `script`, `code` |

Runs of a script taken with `LinaScripts.script(location)` and run directly are not recorded. Other `LinaScriptsListener` beans receive the same events.

### Health

The `lina` health indicator compiles and runs `%lina 0.1 --- 1 + 1` on the engine with the configured run options. It reports `UP` with the details `version` and `backend` (`ffm` or `wasm`). It reports `DOWN` with `code` and `error` for a `LinaException`, or with the exception otherwise.

### Spring Boot tests

`LinaAutoConfigurationTest` (`ApplicationContextRunner`) checks conditions, properties, enforced limits (`LR010`), module paths, the time zone, that `prop` needs an import, the backend, a user-defined engine, caching, metrics and health. `LinaApplicationTest` (`@SpringBootTest` with Actuator and a `SimpleMeterRegistry`) checks the health endpoint and the run timer in a whole application. The module is part of `mvn install -f bindings/pom.xml`; `-Dlina.spring.skip` leaves it out.

## Native image

GraalVM and Mandrel 25 support FFM downcalls and upcalls by default on Linux x64, Linux AArch64, macOS AArch64 and Windows x64. macOS x64 is not supported. `-H:+ForeignAPISupport` is no longer needed from 25 on; Quarkus adds it only for GraalVM 24.2 up to 25.0 on x64. Quarkus 3.40 builds native images with Mandrel 25 (`quay.io/quarkus/ubi9-quarkus-mandrel-builder-image:jdk-25`).

`lina-java` carries its own native-image configuration under `META-INF/native-image/de.ralsr.lina/lina-java/`, so plain GraalVM builds and Quarkus builds use the same registration:

| File | Contents |
| --- | --- |
| `reachability-metadata.json` | The FFM downcall shapes of every C function, the log upcall shape, and reflection access to the upcall target `de.ralsr.lina.Ffi$Logs.onLog`. This is the declarative equivalent of `RuntimeForeignAccess.registerForDowncall` and `registerForUpcall` for each descriptor in `de.ralsr.lina.internal.Abi`. A test fails when the file and `Abi` disagree; regenerate it with `mvn test -Dlina.updateMetadata=true`. |
| `native-image.properties` | `--enable-native-access=ALL-UNNAMED`, `--features=de.ralsr.lina.nativeimage.LinaNativeImageFeature`, and `--initialize-at-run-time` for the classes that create method handles, upcall stubs, a `Cleaner` thread or loggers in static initializers |
| `LinaNativeImageFeature` | Adds only the library for the platform `native-image` runs on (`RuntimeResourceAccess.addResource`), so other platforms' libraries stay out of the image. In a container build that is `linux-<arch>`. With `-Dlina.backend=wasm` at build time it adds no library and makes the WebAssembly backend the image's default (`RuntimeSystemProperties`); `-Dlina.backend` at run time still overrides it. |

At run time, the image extracts the library from its resources to a temporary file and opens it with `SymbolLookup.libraryLookup`, as on the JVM. `-Dlina.native.path` and `LINA_NATIVE_PATH` work too.

The Quarkus extension adds `RuntimeInitializedClassBuildItem`s for the same classes and `NativeImageResourceBuildItem`s for the scripts, the compiled programs and `META-INF/lina/scripts.list`. It relies on the jar's metadata for the FFM stubs rather than also producing `FfmDowncallBuildItem`s.

Records passed as native values (`LinaInput.value`, `evaluate`, and Camel bodies, headers, properties and variables) are read through their components, which a native image allows only for records registered for reflection: annotate them with `@RegisterForReflection` in Quarkus, or list them in the application's `reachability-metadata.json`. Maps, lists and the other value types need nothing.

### Running native integration tests

With Maven 3.9 and GraalVM 25 or newer, run all four checks from the repository root. Set `GRAALVM_HOME` to the JDK that contains `bin/native-image` if it is outside the usual locations.

```sh
cargo run --locked -p xtask -- java native
```

The `ffm` and `wasm` checks build the same application twice. Both exercise compilation, saved programs, callbacks, streams, limits, cancellation and concurrent calls. The check inspects each image's resources. Only the FFM image should contain the native library. The `quarkus` and `camel-quarkus` checks build the integration applications with `-Dnative` and run the tests over HTTP.

To run one check, append its name. `--no-build` reuses the already installed Maven artifacts, `--offline` uses Maven's cache and `--threads N` controls the compiler's parallelism. Each image build defaults to four threads and an 8 GiB heap.

To build the Camel Quarkus image inside a Linux container instead, follow these steps.

1. Build the Linux library for the runner's architecture and stage it, as described in [Natives for other platforms](#natives-for-other-platforms). A container build runs `native-image` on Linux, so the jar must contain `de/ralsr/lina/native/linux-<arch>/liblina_capi.so`; a darwin library does not help.
2. Build and test:

   ```sh
   mvn install -f bindings/pom.xml -Dlina.cargo.skip=true -DskipTests
   mvn verify -f bindings/camel-quarkus-lina/integration-tests/pom.xml -Dnative \
       -Dquarkus.native.container-build=true
   ```

   With Mandrel 25 installed locally, omit `-Dquarkus.native.container-build=true`.
3. Check that failsafe reports `LinaRoutesIT` passing against `target/*-runner`. The test covers an endpoint transform with headers and properties, a language predicate, a configured depth limit (`LR010`), and a format error (`LR007`).

If the image fails at run time with a missing downcall, the descriptor list and `reachability-metadata.json` have drifted; run the `NativeMetadataTest` in `bindings/java`.

## Python (`bindings/python`)

A native extension built with PyO3 and maturin on the facade, for the stable ABI (`abi3`, CPython 3.9 and newer). It is a separate Cargo workspace, excluded from the main one; `cargo run -p xtask -- bindings` checks it with rustfmt, clippy and cargo-deny and runs its pytest suite; the `bindings` job of CI and `xtask ci` run that command ([Binding test suites](testing.md#binding-test-suites)). [Its README](https://github.com/zenDevNomad/lina-lang/blob/main/bindings/python/README.md) has the full API.

```python
import lina
script = lina.compile("%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }")
script.run({"payload": ('{"items": [{"price": 1}, {"price": 2.5}]}', "application/json")}).text
script.evaluate({"payload": {"items": [{"price": Decimal("1.50")}, {"price": 2}]}})   # a dict
```

- Inputs: a tuple `(bytes | str, mime)` is data in a format; any other object is a native value (dicts, lists, `int`, `float`, `Decimal`, `bytes`, the `datetime` types, `timedelta`, `ZoneInfo`), mapped as for Java.
- `run` returns a `Result` (`mime`, `bytes`, `text`, and `value` for `application/java`); `evaluate` returns Python values whatever the output directive.
- Options are keyword arguments: the limits (`max_call_depth`, `max_steps`, `max_string_bytes`, `max_collection_len`, `max_output_bytes`, `max_json_depth`, `max_memory_bytes`, `timeout` in seconds; see [Limits in every host](#limits-in-every-host)), `time_zone`, `now`, `random_seed`, `properties` for `prop()`, `log` and `cancel`.
- Errors are `lina.LinaError` with `code`, `kind`, `line`, `column`, `module`, `help`, `data_path` and `rendered`; the subclasses `LinaSyntaxError`, `LinaCompileError`, `LinaFormatError`, `LinaRuntimeError`, `LinaLimitError` (`LR010`) and `LinaTimeoutError` (`LR011`) follow the kind and code.
- Compiling and running release the GIL; a script can be run from many threads at once.

## Self-hosted n8n (`bindings/n8n`)

The [Lina Transform community node](../bindings/n8n/) runs the WebAssembly engine in a Node.js worker. It accepts a JSON item, a batch or a file and returns linked n8n items or a binary file. The [example workflow](../bindings/n8n/examples/sap-order.json) prepares an SAP sales order locally.

## Node.js (`bindings/node`)

A Node-API addon built with napi-rs on the facade, also a separate Cargo workspace, checked and tested (`node --test`) by `cargo run -p xtask -- bindings`, which the `bindings` job of CI and `xtask ci` run. [Its README](https://github.com/zenDevNomad/lina-lang/blob/main/bindings/node/README.md) has the full API.

```js
const lina = require('@ralsr/lina');
const script = lina.compile('%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }');
script.run({ payload: lina.input('{"items": [{"price": 1}]}', 'application/json') }).text;
await script.evaluateAsync({ payload: { items: [{ price: 2.5 }] } });   // { total: 2.5 }
```

- Inputs: `lina.input(data, mime)` (or `{data, mime}` and `[data, mime]` in `run`) is data in a format; any other value is a native value, and `lina.value(x)` forces that.
- `run` returns `{ mime, bytes, text, value }`; `evaluate` returns JavaScript values. Decimals that a `number` cannot hold come back as `lina.Decimal`, Date, LocalTime, Period and the other temporal types as small frozen classes with ISO `toString()`.
- `runAsync` and `evaluateAsync` run on the libuv thread pool. Options: the limits (`maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeoutMs`; see [Limits in every host](#limits-in-every-host)), `timeZone`, `now`, `randomSeed`, `properties`, `log` and an `AbortSignal` as `signal`.
- Errors are `lina.LinaError` (a real `Error` subclass) with `code`, `kind`, `line`, `column`, `module`, `help`, `dataPath` and `rendered`.

## The playground engine (`crates/lina-wasm`)

The playground uses `lina-wasm` built for `wasm32-unknown-unknown`. The module has no imports. In JavaScript, `playground/lina.js` exposes `run(script, inputs, options)`. See the [JavaScript API](../playground/README.md#the-javascript-api) for an example.

- The browser build includes the same formats as the CLI, including Excel, Avro and Protobuf. The response includes `outputBase64` when the output bytes are invalid UTF-8.
- `options.files` supplies a module root and classpath for one call. Give each file a relative `name` and either `text` or `base64`. Imports, schema files and `classpath:` URLs can use these files. Scripts have no access to the computer’s file system or network.
- **No clock.** `wasm32-unknown-unknown` cannot read the time. The host passes `now` (default `Date.now()`) and a random seed. Functions that read the clock themselves fail with `LR009`, whose message names the clock (`` `Timer::currentMilliseconds` needs a clock, and this host has none ``): `lina::util::Timer`, `Runtime::wait` and the log timestamps of `Runtime::eval` and `run`. Writing multipart output without a `boundary` property fails with `LR007`, because generating a boundary needs the clock. There is no time limit.
- The default call depth is 500. The available WebAssembly stack depends on the host. A deeply nested expression can fill it before the script reaches that depth. The JavaScript loader reports `LR010` for either limit. After a host stack overflow it starts a fresh instance for the next run.
- **Script name.** `name` (such as `script.lina`) is the script's name in locations and errors, as in the other hosts; without one the script is `anonymous`, as `Engine::compile` names it.

`cargo run -p xtask -- hosts --host wasm` runs the corpus through it; `tests/hosts/wasm.txt` lists the cases these limits change.

## Limits in every host

To bound compilation use `Engine::within_limits` in Rust, the options argument of `lina_engine_compile` in C, `engine.compile(source, name, limits)` in Java or the `options` of a `compile` request in `lina serve`. Python's `compile` accepts `timeout` in seconds and `max_memory_bytes`. Node's `compile` accepts `timeoutMs` and `maxMemoryBytes`. Each compile gets a fresh budget.

Use the run options below to set [resource limits](spec/dynamic.md#dyn.limits). Omitting a limit or passing 0 selects the default. The JavaScript wrapper in `playground/lina.js` supplies the playground's step limit. A direct request to the WebAssembly engine has no step limit by default.

| `lina run` | C ABI (`LinaRunOptions`) | Java (`LinaLimits`) | Node | Python | Playground engine |
| --- | --- | --- | --- | --- | --- |
| `--max-depth N` | `max_call_depth` | `maxCallDepth` | `maxCallDepth` | `max_call_depth` | `maxCallDepth` (default 500) |
| `--max-steps N` | `max_steps` | `maxSteps` | `maxSteps` | `max_steps` | `maxSteps` (default 50,000,000) |
| `--max-string-size SIZE` | `max_string_bytes` | `maxStringBytes` | `maxStringBytes` | `max_string_bytes` | `maxStringBytes` |
| `--max-items N` | `max_collection_len` | `maxCollectionLen` | `maxCollectionLen` | `max_collection_len` | `maxCollectionLen` |
| `--max-output-size SIZE` | `max_output_bytes` | `maxOutputBytes` | `maxOutputBytes` | `max_output_bytes` | `maxOutputBytes` |
| `--max-json-depth N` | `max_json_depth` | `maxJsonDepth` | `maxJsonDepth` | `max_json_depth` | `maxJsonDepth` |
| `--max-memory SIZE` | `max_memory_bytes` | `maxMemoryBytes` | `maxMemoryBytes` | `max_memory_bytes` | `maxMemoryBytes` |
| `--timeout DURATION` | `timeout_ms` | `timeout(Duration)` | `timeoutMs` | `timeout` (seconds) | none: the engine has no clock |
| cancellation | `cancel` (`LinaCancel`) | `cancellation` (`LinaCancellation`) | `signal` (`AbortSignal`) | `cancel` (`lina.Cancellation`) | none |
| `--stream` | `lina_script_run_stream` | `run(payload, mime, out)` | none | none | none |

Sizes are bytes and durations milliseconds, except Python's `timeout` in seconds and Java's `Duration`. The Camel component and endpoint (`maxOutputBytes`, `maxJsonDepth`, …), the Quarkus extension (`quarkus.lina.max-output-bytes`, …) and the Spring Boot starter (`lina.limits.max-output-bytes`, …) pass the same limits to lina-java. A value a script logs is written within the run's string size limit and deadline only when the host shows it: a run whose log goes nowhere (no C ABI log callback, Node without `log`) does not write it.

### The memory limit

The memory limit applies to heap allocations made during a run. Leave room for host buffers, concurrent runs and allocations between checks. What a run holds is what its thread allocated since the run started and did not free: the values it builds, the inputs it parses (byte inputs are parsed on the run's thread when the script first uses them) and the inputs it reads from a stream, the output it writes into memory, and the scripts that `lina::Runtime.eval` and `run` start. What the host holds does not count: the buffers it passes in as inputs, and inputs it passes as values (a `Value` in Rust, objects in Python, Node and Java, JSON values in `lina serve`), which it converts before the run starts. A run that exceeds the limit ends with `LR010` ("the run exceeded its memory limit of 16777216 bytes (`max_memory_bytes`)"), which scripts cannot catch, and its values are freed on another thread, as a cancelled run's are.

Lina measures the memory through the process's global allocator, which counts each thread's allocations and frees and never refuses one: Rust aborts the process when an allocation fails, so the limit has to stop the run before the operating system runs out. Counting costs an addition to a thread-local counter per allocation. The command line, `lina serve`, the C ABI (as a shared library, a static library and for WebAssembly), lina-java on both backends, the Python and Node bindings and the playground engine install the counting allocator. A Rust host installs it as its global allocator:

```rust
#[global_allocator]
static ALLOCATOR: lina::CountingAllocator = lina::CountingAllocator;
```

or reports its own allocator's per-thread counts with `lina::set_allocation_counter`. A Rust host that does neither cannot measure a run's memory, and a run with a memory limit then fails at once with `LI091` rather than run without the limit. `RunStats::allocations` and `allocated_bytes` come from the same counter.

The run checks the memory where it checks its deadline: every 4,096 steps, every 65,536 bytes or items of builtin arguments and of one builtin's work, every 64 KiB or 4,096 values as readers read and writers write, every 64 streamed records, and as builtins build strings (every 64 KiB) and arrays and objects (every 4,096 items). Between two checks a run can go past the limit by what it allocates there: at most one string of up to the string size limit, or one array or object of up to the collection size limit, that a builtin allocates in one piece, and the small values of 4,096 steps. Set the limit with that margin below the memory the process can give a run, and keep the string and collection size limits well below it.

`cargo run -p xtask -- hosts` runs the corpus cases that set limits (`case.json` `flags`) through each host's run options, so they pass on every host; only `--stream` on the Node, Python and playground hosts and `--timeout` on the playground engine are not applicable.

## Concurrency guarantees

What holds for every host, from the Rust crate and the C ABI to the Java, Python and Node bindings built on them:

- **Compile once, run anywhere.** A compiled script (`lina::Script`, `LinaScript`, `LinaScript` in Java, `Script` in Python and Node) is immutable and `Send + Sync`. Any number of threads may run it at once, each run with its own inputs, options, limits, clock, random seed, time zone, properties, log callback and cancellation. A run's result depends only on the script and those: runs at the same time give, byte for byte, what each gives alone, and count the same evaluation steps. The streaming plan, worked out on a script's first streamed run, is worked out once even when several threads stream the script for the first time at once.
- **Engines are shared.** An engine (`lina::Engine`, `LinaEngine`) compiles on any number of threads at once. Each compilation keeps the texts of the modules it imports to itself, so two compilations that import the same module name (`./util.lina` from different directories, or `acme::Fees` from different `compile_with` resolvers) each locate their errors in their own text. A module resolver is called on the compiling thread and must be thread-safe.
- **No shared run state.** Runs share no mutable state and no caches. The process-wide state is set once and never changes after (the function registry, the value printer, the format registry), and the thread-local state a run uses (how deep drops and debug printing are nested, and values too deeply nested to drop recursively, which wait in a per-thread list that the same drop empties before it returns) is back where it started when the run ends. Every value a run makes is released when it ends, also when it is cancelled or stopped by a limit.
- **Cancellation.** A cancel flag (`RunOptions::cancel`, `LinaCancel`, `LinaCancellation`, an `AbortSignal`, `lina.Cancellation`) may be raised from any thread at any time. A run that uses it ends with `LR011` ("the run was cancelled") within milliseconds, wherever it is: reading its inputs (in chunks of 1 MiB from a stream, and every 4,096 values while parsing), evaluating (every 4,096 steps and while a builtin builds or searches), writing (every 64 KiB or 4,096 values) or streaming records. A raised flag stops every run that uses it, also runs that start later; lowering it lets new runs finish. The script, its engine and other runs are unaffected, and the script can be run again at once.
- **Deadlines.** A run's time limit starts when its inputs are read and covers everything after (see [Run options and limits](#run-options-and-limits)). Runs with time limits stop with `LR011` ("the run exceeded its time limit") soon after them, also when many run at once.
- **Panics.** Lina is built not to panic: its library code may not `unwrap` or `expect`, and the fuzz targets look for panics. A panic that still happens, or one in a Rust host callback (a log callback or module resolver), unwinds out of the run or compilation it happened in only: no lock is left poisoned for others and no shared state half-updated, so other runs and compilations, and later ones on the same script and engine, are unaffected. The C ABI, the Node binding and the Python binding turn a panic into an error (`LI099` in C and Node); a C callback must not unwind.
- **Thread affinity.** A run executes on the calling thread, and its callbacks (log, properties, read and write) run there, before the call returns (Node's `runAsync` runs on the libuv thread pool; Java's WebAssembly backend on the instance's thread). `lina::set_pass_stack` is a per-thread setting.

These guarantees are tested: `cargo run -p xtask -- concurrency` runs every corpus case 8 times at once in one process from a pool of threads, and every run must give the case's expected result; `crates/lina/tests/concurrency.rs`, `crates/lina/tests/cancellation_memory.rs` and `crates/lina-capi/tests/concurrency.rs` run scripts from many threads with different inputs and limits, cancel them at random moments in every phase, time them out under contention and panic in callbacks; the Node and Python tests run scripts from worker threads and threads. The Rust tests also run under ThreadSanitizer (see [testing](testing.md#concurrency)).

## Compiled programs

The facade can store a compiled script and load it later, so a host can compile at build time and skip parsing and compiling at start-up:

```rust
let bytes = Engine::with_module_roots(roots).compile_file(path)?.to_bytes()?;
// later, perhaps in another process
let script = Engine::new().load(&bytes)?;
```

- `Script::to_bytes(&self) -> Result<Vec<u8>, Error>` writes the compiled program itself, not just its source: every imported module is compiled in, so the loaded script runs without the module files. The module sources travel along for `location`, error excerpts and `try` stacks, and so do the script's source, name and source identifier.
- `Engine::load(&self, bytes: &[u8]) -> Result<Script, Error>` reads them back. The loading engine becomes the script's engine: it compiles the script's streaming plan when one is asked for, so give it the same module roots if the script streams and imports modules.
- `to_bytes` fails with `LI094` only when a constant in the script has no binary form: a function value other than a builtin, or a time zone with neither a name nor a fixed offset.

The format is little-endian: the magic `LINAPROG`, a `u32` format version, the Lina version (`CARGO_PKG_VERSION` of `lina-runtime`), a `u64` fingerprint of the builtin registry (each builtin's module, name and arity), the script's fields, the program, and a `u64` FNV-1a checksum of everything before it. Builtins are stored by module and name and resolved on load. Templates, function groups and types the program shares are stored once and referred to by index, and recursive types keep their cycles. The layout is described in `crates/lina-runtime/src/serial.rs`.

Compatibility is exact: bytes load only into the same Lina version with the same builtins and format version. Anything else, and truncated or damaged bytes, is refused with `LI093`; recompile from source then. Loading never panics on malformed bytes and checks every length and frame size against the bytes that remain before it allocates. The checksum detects accidental damage, not tampering: a program modified on purpose can load and then fail with `LI099` when it runs, so load only bytes you produced and kept where nobody else could change them.

`lina run --via-bytes` (hidden) runs a script through the round trip.

Hosts:

- C ABI: `lina_script_serialize(script, &err)` returns the bytes as a `LinaResult`; `lina_engine_load(engine, bytes, len, &err)` returns a `LinaScript`.
- Java: `LinaScript.toBytes()` and `LinaEngine.load(byte[])`.
- Camel and Quarkus: the Quarkus extension compiles the application's scripts at build time and adds their programs to the application; `camel-lina` loads a script's program from the class path when there is one ([Compilation and errors](#compilation-and-errors)).

## Error codes

| Code | Kind | Meaning |
| --- | --- | --- |
| `LP001` | `syntax` | A syntax error |
| `LC…` | `compile` | A compile error |
| `LR001`–`LR009` | `runtime`, `format` | Type, coercion, arithmetic, unresolved reference, missing value, `fail`, data format (`LR007`), resource, permission |
| `LR010` | `runtime` | A limit was exceeded (depth, steps, string size, collection size) |
| `LR011` | `runtime` | Cancelled, or the timeout passed |
| `LR012` | `runtime` | A regular expression that needs backtracking gave up after 1,000,000 backtracking steps in one search; scripts can catch it |
| `LR099` | `runtime` | An internal error in the evaluator |
| `LI001` | `io` | A file could not be read |
| `LI090` | `argument` | An invalid argument: `NULL`, out of range, not UTF-8 (C ABI) |
| `LI091` | `argument` | An invalid run option: unknown time zone, `LinaRunOptions.size` disagrees with the C ABI |
| `LI093` | `io` | A compiled program cannot be loaded: another Lina version, format version or set of builtins, or truncated or modified bytes |
| `LI094` | `io` | A script cannot be serialized: a constant has no binary form |
| `LI099` | `internal` | Lina panicked; a bug in Lina. The process stays usable. |

`LR010`, `LR011` and `LR099` cannot be caught by scripts.

## Current limitations

- Only the `payload` input streams. Other inputs given as streams are read whole first, and the output of a streamed run in Camel is still collected into one body.
- The C library is built with the `xlsx`, `avro` and `protobuf` features of the `lina` crate, so the Java, Camel and Quarkus hosts read and write every format the command line does. Flat file schemas, Avro schemas and Protobuf descriptors are found in the script's directory and the module roots ([External resources](spec/formats.md#formats.common.resources)); a host that calls `lina-formats` directly passes a `ResourceLoader` with `Properties::set_loader`.
- A compiled program loads only into the Lina version that wrote it, so the Quarkus application and its build must use the same `lina-java`.
- Native values: an `application/java` result is made of maps and lists, never instances of application classes. The format has no writer properties (any given are ignored), and no metadata names a class to build. JavaBeans are not read through their getters. `props()` lists only the `properties` map, not what a resolver answers, so in Camel it is empty. `lina serve` has no native values.
- The [WebAssembly backend](#webassembly-backend-deralsrlinalina-java-wasm) is 10 to 30 times slower than FFM and copies module roots into memory once per engine.
- The [playground engine](#the-playground-engine-crateslina-wasm) can use files supplied for one run. It has no clock and a smaller call stack.
- `lina serve` is documented in [serve.md](serve.md).
