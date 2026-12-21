---
title: Embedding Lina
description: Compile a Lina mapping once and run it with each new input from your application.
sidebar:
  label: Overview
  order: 0
---

Applications can compile a `.lina` file when they start and reuse it for each request. The application reads the data and chooses where to send the result. The script describes the mapping.

## Choose a host

| Host | Package | Page |
| --- | --- | --- |
| Rust | crate `ralsr-lina` (library `lina`) | [Rust](/lina/embedding/rust/) |
| Java 25+ | `de.ralsr.lina:lina-java` | [Java](/lina/embedding/java/) |
| Spring Boot 4 | `de.ralsr.lina:lina-spring-boot-starter` | [Spring Boot](/lina/embedding/spring-boot/) |
| Quarkus | `de.ralsr.lina:quarkus-lina` | [Quarkus](/lina/embedding/quarkus/) |
| Apache Camel | `de.ralsr.lina:camel-lina`, `de.ralsr.lina:camel-quarkus-lina` | [Camel](/lina/embedding/camel/) |
| MuleSoft (Studio & ACB) | `de.ralsr.lina:mule-lina-connector` (`mule-plugin`) | [MuleSoft](/lina/embedding/mulesoft/) |
| Node.js 18+ | `@ralsr/lina` | [Node.js](/lina/embedding/nodejs/) |
| Python 3.9+ | `ralsr-lina` (module `lina`) | [Python](/lina/embedding/python/) |
| C, and anything with a C FFI | `crates/lina-capi`, header `lina.h` | [C](/lina/embedding/c/) |
| Browsers and Node.js, without native code | `crates/lina-wasm` | [WebAssembly](/lina/embedding/webassembly/) |

:::note
The packages are not on crates.io, Maven Central, npm or PyPI yet. Until they are, build them from the repository as each page describes.
:::

## Reuse a mapping

The [parcel example](/lina/getting-started/quickstart/) works unchanged in an application. With the [Node.js binding](/lina/embedding/nodejs/) installed, save this file next to `parcel.lina` and run `node carrier.cjs`.

```js title="carrier.cjs"
const { readFileSync } = require("node:fs");
const lina = require("@ralsr/lina");

const script = lina.compile(readFileSync("parcel.lina", "utf8"), {
  name: "parcel.lina",
});

function shipment(csv) {
  return script.run({ payload: lina.input(csv, "application/csv") }).text;
}

console.log(shipment("id,grams\n007,750"));
console.log(shipment("id,grams\n008,2000"));
```

The first call produces a JSON array with parcel `007` at `0.75` kg. The second produces parcel `008` at `2` kg. Both use the same compiled script.

The CLI infers CSV from the filename. Here the application supplies the media type. For [typed text inputs](/lina/guide/script-structure/#typed-text-inputs), Lina reads the bytes using the declared types. When passing host values directly, supply values that already have those types.

For scripts passed as text, use a name ending in `.lina` or start the script with `%lina 0.1`.

## Running untrusted scripts

Choose the module directories a script can import from when you compile it. At run time, grant only the host privileges the script needs. The standard host denies environment access by default but allows resource lookups, nested execution and property access.

- **Resource limits.** The engine limits call depth, string length, collection size and JSON nesting by default. Set the step, output and memory limits explicitly. Rust applications must [enable allocation tracking](/lina/embedding/rust/#memory-limit) to enforce the memory limit.
- **Deadlines and cancellation.** Native hosts can set a timeout and cancel a run. Configure limits for compilation as well as execution. The [browser engine](/lina/embedding/webassembly/) has no clock. Its JavaScript wrapper sets a default of 50 million steps.
- **Errors.** A resource limit ends a run with `LR010`. Timeouts and cancellations return `LR011`. Scripts cannot catch either. The C ABI reports caught panics as `LI099`. See [Error codes](/lina/reference/error-codes/).

## Next steps

- [Rust](/lina/embedding/rust/): the engine's native API.
- [Compiled scripts and streaming](/lina/embedding/rust/#compiled-scripts): skip compilation at start-up, and stream large payloads.
- [Command line](/lina/tools/cli/): the same engine, from a terminal.
