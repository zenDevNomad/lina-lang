---
title: Configuration
description: "Environment variables, limits and their defaults, and the options of each embedding host."
---

This page lists the environment variables Lina reads, the limits of a run, and the names of all options on each embedding host. Two other pages cover the rest:

- [Command line](/lina/tools/cli/#lina-run) describes the options of the `lina` command.
- [Header directives](/lina/guide/script-structure/#header-directives) describes what a script sets itself, such as its formats and input types.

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

## Options of embedding hosts

### Limits

These limits apply to each run, on the command line and on every host:

| Option | What it limits | Default |
| --- | --- | --- |
| `max_call_depth` | Nested function calls, recursion included | 10 000 |
| `max_steps` | Evaluation steps: function calls and items processed by built-in functions | unlimited |
| `max_string_bytes` | The longest string a function may build | 256 MiB |
| `max_collection_len` | Items in one array or object | 100 000 000 |
| `max_output_bytes` | The size of the output | unlimited |
| `max_json_depth` | The nesting the JSON reader accepts | 1 000 |
| `max_memory_bytes` | The heap memory of a run, see [The memory limit](#the-memory-limit) | unlimited |
| timeout | The wall-clock time of a run | none |

The table uses the names of Rust, Python and C. The other hosts write the same names in their own style, and the `lina` command has its own [flags](/lina/tools/cli/#limits-and-time):

| Host | Example | Timeout |
| --- | --- | --- |
| Rust | `limits.max_steps` | `limits.timeout`, a `Duration` |
| Java | `LinaLimits.maxSteps` | `LinaLimits.timeout`, a `Duration` |
| Spring Boot | `lina.limits.max-steps` | `lina.limits.timeout` |
| Quarkus | `quarkus.lina.max-steps` | `quarkus.lina.timeout` |
| Camel | `maxSteps` | `timeout` |
| Node.js | `maxSteps` | `timeoutMs` |
| Python | `max_steps` | `timeout`, in seconds |
| C | `max_steps` | `timeout_ms` |
| WebAssembly | `maxSteps` | none, as the engine has no clock |

WebAssembly has two defaults of its own: `maxCallDepth` is 500, and the loader `lina.js` sets `maxSteps` to 50 million.

### Time, randomness and properties

| Option | Rust | Java | Node.js | Python | C |
| --- | --- | --- | --- | --- | --- |
| Time zone | `time_zone` | `timeZone`, `systemTimeZone()` | `timeZone` | `time_zone` | `time_zone` |
| Fixed `now()` | `now` | `fixedClock` | `now` | `now` | `fixed_clock_ms` with `LINA_RUN_FIXED_CLOCK` |
| Random seed | `random_seed` | `randomSeed` | `randomSeed` | `random_seed` | `random_seed` with `LINA_RUN_RANDOM_SEED` |
| Properties for `prop` | `StandardHost.properties` | `property`, `properties`, `propertyResolver` | `properties` | `properties` | `properties`, `property` |

Spring Boot sets the time zone with `lina.time-zone`, Quarkus with `quarkus.lina.time-zone` and Camel with `timeZone`. A zone is an IANA name, an offset, `UTC` or `system`. The default is UTC on every host; the `lina` command uses the system zone. For `prop`, Quarkus has `quarkus.lina.properties` and Camel `resolveProperties`. The WebAssembly module takes `now` (milliseconds since the epoch) and `seed`, and always runs in UTC.

### Logging, cancellation, access and modules

| Option | Rust | Java | Node.js | Python | C |
| --- | --- | --- | --- | --- | --- |
| Log output | `Host` (`StandardHost` logs to standard error) | `logger` | `log`: `'none'`, `'stderr'` or a function | `log` (a callable; default: the `lina.script` logger) | `log`, `log_user_data` |
| Cancellation | `cancel` (`Arc<AtomicBool>`) | `cancellation` | `signal` (`AbortSignal`) | `cancel` | `cancel` (`LinaCancel`) |
| Untrusted mode | `privileges: Privileges::none()` on the `StandardHost` | `untrusted(true)` | `untrusted` | `untrusted` | `LINA_RUN_UNTRUSTED` in `flags` |
| Module directories | `Engine::with_module_roots` | `moduleRoots`, `moduleResolver` | `moduleRoots` | `module_roots` | `lina_engine_new(roots, count, …)` |

Without a log option, Node.js and C discard `log` output, Java sends it to the `System.Logger` named `de.ralsr.lina.script`, Python to its `logging` module (logger `lina.script`), and Rust's `StandardHost` writes it to standard error. A cancelled run fails with `LR011`. Spring Boot reads module directories from `lina.module-paths`, Quarkus from `quarkus.lina.module-roots` and Camel from `moduleRoots`; all three accept `classpath:prefix` entries for modules inside jars. The WebAssembly module imports from the `files` passed with a run.

### Host-specific settings

| Host | Settings |
| --- | --- |
| Rust | `host`: a `StandardHost` with `file_root` and `classpath` for `readUrl`, and `privileges`; or your own `Host` implementation. See [Rust](/lina/embedding/rust/#run-options). |
| Java | `backend(Backend)` on the engine builder. See [Java](/lina/embedding/java/). |
| Spring Boot | `lina.backend`, `management.health.lina.enabled`. See [Spring Boot](/lina/embedding/spring-boot/#configuration). |
| Quarkus | `quarkus.lina.backend`, `quarkus.lina.validation.*`, `quarkus.lina.metrics.enabled`, `quarkus.lina.health.enabled`. See [Quarkus](/lina/embedding/quarkus/#configuration). |
| Camel | `contentCache`, `allowTemplateFromHeader`, `inputMediaType`, `headersInput`, `propertiesInput`, `variablesInput`, `engine`, `runOptions`, `backend`. See [Camel](/lina/embedding/camel/#options). |
| Node.js | `strictTypes` when compiling: type errors in untyped code become errors. See [Node.js](/lina/embedding/nodejs/). |

### The memory limit

The limit counts heap memory held by a run. Parsed inputs, intermediate values and output buffered during evaluation count toward it. Buffers and native values the host prepared before evaluation stay outside that budget. Other limits, such as the number of items in a collection, apply independently.

Exceeding the memory budget ends the run with [LR010](/lina/reference/error-codes/). The script cannot catch this error. If a batch exceeds the budget, try [streaming](/lina/guide/streaming/) or split the input into smaller batches. The [playground](/lina/tools/playground/#browser-limits) sets its own limits.
