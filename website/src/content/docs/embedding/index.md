---
title: Embedding Lina
description: Run Lina scripts inside Rust, Java, Node.js, Python, C and WebAssembly hosts, with the same engine and guarantees as the CLI.
sidebar:
  label: Overview
  order: 0
---

The engine behind the `lina` command is a library. Applications compile a script once and run it many times, in-process, from the language they are written in.

| Host | Package | Page |
| --- | --- | --- |
| Rust | crate `ralsr-lina` (library `lina`) | [Rust](/lina/embedding/rust/) |
| Java 25+ | `de.ralsr.lina:lina-java` | [Java](/lina/embedding/java/) |
| Spring Boot 4 | `de.ralsr.lina:lina-spring-boot-starter` | [Spring Boot](/lina/embedding/spring-boot/) |
| Quarkus | `de.ralsr.lina:quarkus-lina` | [Quarkus](/lina/embedding/quarkus/) |
| Apache Camel | `de.ralsr.lina:camel-lina`, `de.ralsr.lina:camel-quarkus-lina` | [Camel](/lina/embedding/camel/) |
| MuleSoft (Studio & ACB) | `de.ralsr.lina:mule-lina-connector` (`mule-plugin`) | [MuleSoft Connector](/lina/connector/) |
| Node.js 18+ | `@ralsr/lina` | [Node.js](/lina/embedding/nodejs/) |
| Python 3.9+ | `ralsr-lina` (module `lina`) | [Python](/lina/embedding/python/) |
| C, and anything with a C FFI | `crates/lina-capi`, header `lina.h` | [C](/lina/embedding/c/) |
| Browsers and Node.js, without native code | `crates/lina-wasm` | [WebAssembly](/lina/embedding/webassembly/) |

:::note
The packages are not on crates.io, Maven Central, npm or PyPI yet. Until they are, build them from the repository as each page describes.
:::

## The same model everywhere

Every host has the same three steps:

1. **Compile** the script. Compiling checks syntax, names and declared types, and reports problems as errors with a code, a line and a column. A compiled script is immutable and can be shared between threads.
2. **Run** it with inputs: each input has a name (`payload` and any others the script uses) and is either bytes in a data format, with a media type such as `application/json`, or a value of the host language. When the script declares an input's type (`input payload: Array<Row> format application/csv`), bytes in a text format such as CSV or XML are read as that type, the same on every host; values of the host language must already have it. See [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).
3. **Read** the output: bytes in the script's output format, with their media type, or a host value.

A script passed as text is read as Lina when it starts with the `%lina 0.1` header or when its name ends in `.lina`. Start every embedded script with `%lina 0.1`, or load it from a `.lina` file:

```lina title="names.lina" test="names"
%lina 0.1
output application/json indent=false
---
{ name: upper(payload.name) }
```

```json title="payload.json" test="names" input
{"name": "Ada"}
```

```json title="Output" test="names" output
{"name":"ADA"}
```

## Running untrusted scripts

Choose the module directories a script can import from when you compile it. At run time, grant only the host privileges the script needs. The standard host denies environment access by default but allows resource lookups, nested execution and property access.

- **Resource limits.** The engine limits call depth, string length, collection size and JSON nesting by default. Set the step, output and memory limits explicitly. Rust applications must [enable allocation tracking](/lina/embedding/rust/#memory-limit) to enforce the memory limit.
- **Deadlines and cancellation.** Native hosts can set a timeout and cancel a run. Configure limits for compilation as well as execution. The [browser engine](/lina/embedding/webassembly/) has no clock. Its JavaScript wrapper sets a default of 50 million steps.
- **Errors.** A resource limit ends a run with `LR010`. Timeouts and cancellations return `LR011`. Scripts cannot catch either. The C ABI reports caught panics as `LI099`. See [Error codes](/lina/reference/error-codes/).

## Next steps

- [Rust](/lina/embedding/rust/): the engine's native API.
- [Compiled scripts and streaming](/lina/embedding/rust/#compiled-scripts): skip compilation at start-up, and stream large payloads.
- [Command line](/lina/tools/cli/): the same engine, from a terminal.
