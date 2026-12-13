---
title: Configuration
description: "Every way to configure a run: lina run options, environment variables, header directives, and the engine options of each embedding host."
---

A run is configured in three places: by the host that starts it (the `lina` command or an embedding library), by environment variables, and by the script's own header. This page lists them all and links to the pages with the details.

## Command line options

These options of `lina run` change how a run behaves. [Command line](/lina/tools/cli/#lina-run) describes each one; `lina run --help` prints them.

| Area | Options |
| --- | --- |
| Inputs and parameters | `-i NAME=FILE`, `-li NAME=JSON`, `-p NAME=VALUE`, `--stdin-format FORMAT`, `--properties FILE` |
| Output | `-o FILE` |
| Modules | `--path DIR[:DIR...]` |
| Limits | `--max-steps N` (default unlimited), `--max-depth N` (default 10 000), `--max-string-size SIZE` (default 256M), `--max-items N` (default 100 000 000), `--max-json-depth N` (default 1 000), `--max-output-size SIZE` (default unlimited), `--max-memory SIZE` (default unlimited) |
| Time | `--timeout DURATION` (no timeout by default), `--time-zone ZONE` (defaults to the system time zone) |
| File access | `--file-root DIR` |
| Privileges | `--privileges NAME[,NAME...]`, `--untrusted` |
| Streaming | `--stream` |
| Diagnostics, logging and tracing | `--diagnostics text\|json\|sarif`, `--log-format text\|json`, `--trace` |
| Development | `-w`, `--watch` |

- A run that exceeds a limit fails with `LR010`; one that exceeds `--timeout` fails with `LR011`.
- Without `--file-root`, `readUrl("file:…")` is refused with `LR009`. With it, only files under that directory can be read.
- There is no option for network access. The `lina` command refuses `http:` and `https:` URLs with `LR009`. An embedding host can serve such URLs through its own host implementation (see [Rust](/lina/embedding/rust/#run-options)).
- Without `--privileges`, a script has every privilege except `Environment`, so `envVar` and `envVars` fail. `--untrusted` grants no runtime privileges, skips project dependencies and ignores `LINA_PATH`. Scripts can still import modules from their own directory, the standard library and explicit `--path` directories. Set resource limits separately.

`lina check` takes `--path` and `--diagnostics` as well. `lina analyze FILE --strict` turns warnings into errors.

## Environment variables

| Variable | Read by | Meaning |
| --- | --- | --- |
| `LINA_PATH` | the `lina` command | Module directories, separated like `PATH`. They come after the directories given with `--path`. Both `run` and `serve` ignore `LINA_PATH` with `--untrusted`. |
| `LINA_HISTORY` | `lina repl` | The history file. Default `~/.lina_history`; an empty value keeps no history. |
| `LINA_MAVEN_LOCAL` | `lina fetch` | The local Maven repository used for dependencies. Default `~/.m2/repository`. |
| `LINA_NODE_LIBRARY` | the Node.js package | The path of the native module to load, instead of the bundled one. |
| `LINA_BINARY` | the Java worker client (`de.ralsr.lina.serve`) | The `lina` executable to start. The system property `lina.serve.binary` takes precedence. Default: `lina` on `PATH`. |

A script reads other environment variables only through `envVar` and `envVars`, and only when the host grants the `Environment` privilege (`--privileges Environment` on the command line).

The Java library also reads these system properties:

| Property | Meaning |
| --- | --- |
| `lina.backend` | The default backend: `ffm` (native library, the default) or `wasm` (needs `lina-java-wasm`). |
| `lina.native.path` | The path of the native library to load. |
| `lina.wasm.instances` | The most engine instances the WebAssembly backend keeps. Default: the number of processors, at most 4. |

## Header directives

The header of a script sets what the script itself controls. See [Header directives](/lina/guide/script-structure/#header-directives).

| Directive | What it configures |
| --- | --- |
| `%lina 0.1` | The language level. An unknown level is rejected with `LC021`. See [Versioning and stability](/lina/reference/stability/). |
| `output TYPE PROPS` | The output format and its writer properties, such as `output application/csv separator=";"`. `deferred=true` makes the run stream its output. Default: JSON. |
| `input NAME: TYPE` | The type of an input. The input is checked against it before the body runs (`LI006`). |
| `input NAME: TYPE format TYPE PROPS` | Also the input's format and reader properties, which take precedence over the file extension. `streaming=true` on `payload` makes every run stream. |
| `input NAME schema S` | The input's type and format, from a `schema` declaration. |
| `import NAME from "PATH"` | A module to load, from the standard library or a file under a module directory. |
| `ns PREFIX URI` | An XML namespace prefix. |

The reader and writer properties of each format are listed under [Data formats](/lina/formats/).

## Engine options of embedding hosts

The embedding libraries set the same options as the command line, under their own names. A dash means the host has no such option. Defaults are the same as on the command line, with two exceptions: the time zone defaults to UTC, and no host lets scripts read files or environment variables except Rust, through its `Host`.

### Limits

| Option | Rust | Java | Node.js | Python | C |
| --- | --- | --- | --- | --- | --- |
| Call depth | `limits.max_call_depth` | `LinaLimits.maxCallDepth` | `maxCallDepth` | `max_call_depth` | `max_call_depth` |
| Steps | `limits.max_steps` | `LinaLimits.maxSteps` | `maxSteps` | `max_steps` | `max_steps` |
| String size (bytes) | `limits.max_string_bytes` | `LinaLimits.maxStringBytes` | `maxStringBytes` | `max_string_bytes` | `max_string_bytes` |
| Items per array or object | `limits.max_collection_len` | `LinaLimits.maxCollectionLen` | `maxCollectionLen` | `max_collection_len` | `max_collection_len` |
| Output size (bytes) | `limits.max_output_bytes` | `LinaLimits.maxOutputBytes` | `maxOutputBytes` | `max_output_bytes` | `max_output_bytes` |
| JSON nesting | `limits.max_json_depth` | `LinaLimits.maxJsonDepth` | `maxJsonDepth` | `max_json_depth` | `max_json_depth` |
| Memory (bytes) | `limits.max_memory_bytes` | `LinaLimits.maxMemoryBytes` | `maxMemoryBytes` | `max_memory_bytes` | `max_memory_bytes` |
| Timeout | `limits.timeout` (`Duration`) | `LinaLimits.timeout` (`Duration`) | `timeoutMs` | `timeout` (seconds) | `timeout_ms` |

| Option | Spring Boot | Quarkus | Camel |
| --- | --- | --- | --- |
| Call depth | `lina.limits.max-call-depth` | `quarkus.lina.max-call-depth` | `maxCallDepth` |
| Steps | `lina.limits.max-steps` | `quarkus.lina.max-steps` | `maxSteps` |
| String size | `lina.limits.max-string-bytes` | `quarkus.lina.max-string-bytes` | `maxStringBytes` |
| Items per array or object | `lina.limits.max-collection-len` | `quarkus.lina.max-collection-len` | `maxCollectionLen` |
| Output size | `lina.limits.max-output-bytes` | `quarkus.lina.max-output-bytes` | `maxOutputBytes` |
| JSON nesting | `lina.limits.max-json-depth` | `quarkus.lina.max-json-depth` | `maxJsonDepth` |
| Memory | `lina.limits.max-memory-bytes` | `quarkus.lina.max-memory-bytes` | `maxMemoryBytes` |
| Timeout | `lina.limits.timeout` | `quarkus.lina.timeout` | `timeout` |

In Camel, a limit of 0 inherits the component's value. The WebAssembly module takes the same limits as Node.js but no timeout, as it has no clock; `maxSteps` defaults to 50 million in `lina.js` and `maxCallDepth` to 500.

### Time, randomness and properties

| Option | Rust | Java | Node.js | Python | C |
| --- | --- | --- | --- | --- | --- |
| Time zone | `time_zone` | `timeZone`, `systemTimeZone()` | `timeZone` | `time_zone` | `time_zone` |
| Fixed `now()` | `now` | `fixedClock` | `now` | `now` | `fixed_clock_ms` with `LINA_RUN_FIXED_CLOCK` |
| Random seed | `random_seed` | `randomSeed` | `randomSeed` | `random_seed` | `random_seed` with `LINA_RUN_RANDOM_SEED` |
| Properties for property lookups | `StandardHost.properties` | `property`, `properties`, `propertyResolver` | `properties` | `properties` | `properties`, `property` |

Spring Boot sets the time zone with `lina.time-zone`, Quarkus with `quarkus.lina.time-zone` and Camel with `timeZone`. A zone is an IANA name, an offset, `UTC` or `system`. The WebAssembly module takes `now` (milliseconds since the epoch) and `seed`, and always runs in UTC.

### Logging, cancellation and modules

| Option | Rust | Java | Node.js | Python | C |
| --- | --- | --- | --- | --- | --- |
| Log output | `Host` (`StandardHost` logs to standard error) | `logger` | `log`: `'none'`, `'stderr'` or a function | `log` (a callable; default: the `lina.script` logger) | `log`, `log_user_data` |
| Cancellation | `cancel` (`Arc<AtomicBool>`) | `cancellation` | `signal` (`AbortSignal`) | `cancel` | `cancel` (`LinaCancel`) |
| Module directories | `Engine::with_module_roots` | `moduleRoots`, `moduleResolver` | `moduleRoots` | `module_roots` | `lina_engine_new(roots, count, …)` |

Without a log option, Java, Node.js and C discard `log` output, Python passes it to its `logging` module (logger `lina.script`), and Rust's `StandardHost` writes it to standard error. A cancelled run fails with `LR011`. Spring Boot reads module directories from `lina.module-paths`, Quarkus from `quarkus.lina.module-roots` and Camel from `moduleRoots`; all three accept `classpath:prefix` entries for modules inside jars. The WebAssembly module imports only standard library modules.

### Host-specific settings

| Host | Settings |
| --- | --- |
| Rust | `host`: a `StandardHost` with `file_root` and `classpath` for `readUrl`, and `privileges`; or your own `Host` implementation. See [Rust](/lina/embedding/rust/#run-options). |
| Java | `backend(Backend)` on the engine builder. See [Java](/lina/embedding/java/). |
| Spring Boot | `lina.backend`, `management.health.lina.enabled`. See [Spring Boot](/lina/embedding/spring-boot/#configuration). |
| Quarkus | `quarkus.lina.backend`, `quarkus.lina.validation.*`, `quarkus.lina.metrics.enabled`, `quarkus.lina.health.enabled`. See [Quarkus](/lina/embedding/quarkus/#configuration). |
| Camel | `contentCache`, `allowTemplateFromHeader`, `inputMediaType`, `headersInput`, `variablesInput`, `engine`, `runOptions`, `backend`. See [Camel](/lina/embedding/camel/#options). |
| Node.js | `strictTypes` when compiling: type errors in untyped code become errors. See [Node.js](/lina/embedding/nodejs/). |
| C | `flags` selects the fixed clock and random seed. See [C](/lina/embedding/c/#run-options). |
| WebAssembly | `now`, `seed`, `maxSteps`. See [WebAssembly](/lina/embedding/webassembly/). |

### The memory limit

The limit counts heap memory held by a run. Parsed inputs, intermediate values and output buffered during evaluation count toward it. Buffers and native values the host prepared before evaluation stay outside that budget. Other limits, such as the number of items in a collection, apply independently.

Exceeding the memory budget ends the run with [LR010](/lina/reference/error-codes/). The script cannot catch this error. If a batch exceeds the budget, try [streaming](/lina/guide/streaming/) or split the input into smaller batches. The [playground](/lina/tools/playground/#browser-limits) sets its own limits.
