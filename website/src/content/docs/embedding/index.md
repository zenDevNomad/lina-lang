---
title: Embedding Lina
description: Compile a Lina mapping once and run it with each new input from your application.
sidebar:
  label: Overview
  order: 0
---

An application compiles a `.lina` script once, for example at startup, and runs it for each request. The script describes the mapping; your code reads the data and sends the result on.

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
The packages are not on crates.io, Maven Central, npm or PyPI yet. Each page describes how to get them from the GitHub release or build them from source.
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

The first call prints a JSON array with parcel `007` at `0.75` kg, the second one with parcel `008` at `2` kg. Both use the same compiled script.

Two things differ from the command line:

- There is no file name to infer the format from, so the application passes the media type, here `application/csv`.
- There is no script file, so the application gives the script a name, which error messages show.

## Running untrusted scripts

A host gives a script no environment variables, files or network by default. For a script you did not write, also take these precautions:

- **Deny the rest.** Turn on the host's untrusted mode, so the script cannot read resources or properties or run other scripts. Allow imports only from directories you control.
- **Set limits.** Call depth, string length, collection size and JSON nesting are limited by default; steps, output size, memory and time are not. [Limits](/lina/reference/configuration/#limits) lists the option names. A Rust application must also [enable allocation tracking](/lina/embedding/rust/#memory-limit) before it can limit memory.
- **Limit compilation too.** Native hosts accept a timeout and a memory limit when they compile a script.

A run that exceeds a limit ends with `LR010`, and one that times out or is cancelled with `LR011`. The script cannot catch either.

## Next steps

- [Configuration](/lina/reference/configuration/): the options of every host.
- [Testing](/lina/tools/testing/): test a script before you embed it.
- [Error codes](/lina/reference/error-codes/): the codes your application can match on.
