---
title: Java
description: Run Lina scripts from Java 25+ in-process through the Foreign Function and Memory API, through pure-Java WebAssembly, or in worker processes.
sidebar:
  order: 2
---

`lina-java` runs scripts from any JVM language. It offers three ways to reach the engine, with one API:

| Way | Artifact | Runs | Pick it when |
| --- | --- | --- | --- |
| FFM (default) | `de.ralsr.lina:lina-java` | the native engine in-process, through the Foreign Function and Memory API | you want the fastest runs |
| WebAssembly | `de.ralsr.lina:lina-java-wasm` | the engine compiled to JVM bytecode | native code is not allowed or not available for your platform |
| Worker processes | `de.ralsr.lina:lina-java` (`de.ralsr.lina.serve`) | `lina serve` processes beside the JVM | you want process isolation and worker replacement |

## Install the JVM bindings

The [0.1.0 release](https://github.com/zenDevNomad/lina-lang/releases/tag/v0.1.0) includes `lina-java` and `lina-java-wasm` JARs. To install the libraries and their dependencies in your local Maven repository, use Git, JDK 25 or newer, Maven 3.9 and Rust 1.95 or newer. Check that `mvn --version` reports the intended JDK. Maven uses Cargo to build both the native library and the WebAssembly module, which requires the `wasm32-wasip1` target.

With Rust installed through rustup, build from the release tag. The `maven-set-version` command sets the local Maven project versions to match the published JARs.

```sh
git clone --branch v0.1.0 --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang
rustup target add wasm32-wasip1
cargo run --locked -q -p xtask -- maven-set-version 0.1.0
mvn install -f bindings/pom.xml
```

The build also installs the Spring Boot, Quarkus and Apache Camel integrations. Use `0.1.0` in your application’s dependencies.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-java</artifactId>
  <version>0.1.0</version>
</dependency>
```

## A first run

Save this example as `src/main/java/Example.java` in a Java 25 project. Run `Example` with the project dependencies on the classpath.

```java
import de.ralsr.lina.*;

void main() {
    try (LinaEngine engine = Lina.engine();
         LinaScript script = engine.compile("""
             %lina 0.1
             output application/json indent=false
             ---
             { total: sum(payload.items map (item) -> item.price) }""")) {

        LinaResult result = script.run(LinaInput.json("{\"items\": [{\"price\": 1}, {\"price\": 2.5}]}"));
        System.out.println(result.text());
    }
}
```

The script prints `{"total":3.5}`. When using the native backend, start the JVM with `--enable-native-access=ALL-UNNAMED` to allow calls to the native library.

`LinaEngine` and `LinaScript` are thread-safe and `AutoCloseable`. One script can serve many threads, virtual threads included; `close()` waits for runs in progress.

## The API

| Type | Purpose |
| --- | --- |
| `Lina` | `engine()`, `engine(Path... moduleRoots)`, `builder()` and `version()`. |
| `LinaEngine.Builder` | `moduleRoots(Path...)`, `moduleResolver(LinaModuleResolver)`, `backend(Backend)` and `build()`. |
| `LinaEngine` | `compile(source)`, `compile(source, name, limits)`, `compile(source, name)` (a name ending in `.lina` makes header-less source Lina), `load(byte[] program)`. |
| `LinaScript` | `run(LinaInput payload)`, `run(Map<String, LinaInput> inputs)`, overloads with `LinaRunOptions`; `run(InputStream payload, mime, OutputStream out)` streams; `evaluate(Map<String, ?> inputs)` returns Java objects; `toBytes()` returns the compiled program. |
| `LinaInput` | `json(String)`, `of(String, mime)`, `of(byte[], mime)`, and `value(Object)` for a Java object. |
| `LinaResult` | `bytes()`, `text()`, `mediaType()`. |
| `LinaRunOptions` | Builder methods include `limits`, `untrusted(boolean)`, `fixedClock(Instant)`, `timeZone`, `randomSeed`, `cancellation`, `logger`, `property`, `properties`, `propertyResolver`. |
| `LinaLimits` | Builder: `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout(Duration)`. |
| `LinaCancellation` | `create()`, then `cancel()` from any thread. |
| `LinaException` | `code()`, `kind()`, `line()`, `column()`, `module()`, `help()`, `dataPath()`, `rendered()`. |

```java
LinaRunOptions options = LinaRunOptions.builder()
        .limits(LinaLimits.builder().timeout(Duration.ofSeconds(2)).maxCallDepth(500).build())
        .timeZone("Europe/Berlin")
        .build();
try {
    script.run(Map.of("payload", LinaInput.of(csv, "application/csv")), options);
} catch (LinaException e) {
    log.warn("{} at {}:{}: {}", e.code(), e.line(), e.column(), e.getMessage());
}
```

Use `engine.compile(source, name, limits)` to apply the timeout and memory limit of a `LinaLimits` to compilation. A zero timeout sets no deadline. The script starts each run with a separate budget. `LinaRunOptions.builder().untrusted(true).build()` denies access to host resources, nested scripts, properties and the environment. The native and WebAssembly backends apply the same rules.

## Java objects in and out

`LinaInput.value(object)` passes a Java object without a data format, and `script.evaluate(inputs)` returns the result as Java objects, whatever the script's `output` directive says:

```java
Object out = script.evaluate(Map.of(
        "payload", Map.of("items", List.of(Map.of("price", new BigDecimal("1.50"))))));
```

| Java | Lina | Back to Java |
| --- | --- | --- |
| `null` | Null | `null` |
| `Boolean` | Boolean | `Boolean` |
| `Integer`, `Long`, `BigInteger` and other integers | Number | `Integer`, `Long` or `BigInteger`, the smallest that fits |
| `BigDecimal` | Number, with its scale | `BigDecimal` |
| `Float`, `Double` | Number | `Double` |
| `CharSequence`, enum constants | String | `String` |
| `byte[]` | Binary | `byte[]` |
| `Map`, records | Object | `LinkedHashMap`, in key order |
| `Iterable`, arrays | Array | `ArrayList` |
| `LocalDate`, `LocalTime`, `OffsetTime`, `LocalDateTime` | Date, LocalTime, Time, LocalDateTime | the same types |
| `ZonedDateTime`, `OffsetDateTime`, `Instant` | DateTime | `ZonedDateTime` |
| `Period`, `Duration` | Period | `Period`, `Duration` |

## Modules

`Lina.engine(Path.of("modules"))` lets scripts import `.lina` files under `modules/`. Modules packaged in a jar are not directories; add a class path resolver instead:

```java
LinaEngine engine = LinaEngine.builder()
        .moduleResolver(LinaModuleResolver.classpath("lina"))
        .build();
```

## Compiled programs

`script.toBytes()` returns the compiled program and `engine.load(bytes)` turns it back into a script without compiling. Programs move between the FFM and WebAssembly backends, and load only into the same Lina version (`LI093` otherwise).

## The WebAssembly backend

`lina-java-wasm` runs the engine as plain JVM bytecode, translated from WebAssembly at build time with [Chicory](https://chicory.dev). It needs no native library and no native access, so it works in environments that forbid native code and in native images on platforms without FFM support.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-java-wasm</artifactId>
  <version>0.1.0</version>
</dependency>
```

```java
LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
```

Use `-Dlina.backend=wasm` to select this backend for every engine. Runs take 10 to 30 times as long as on FFM. The engine copies the files in its module directories into memory at startup. Imports, schema references and `classpath:` URLs use this snapshot. Rebuild the engine to pick up changes. The engine pool uses up to `lina.wasm.instances` instances, which defaults to the number of processors capped at four.

## Worker processes

`de.ralsr.lina.serve` is a pure-Java client of [`lina serve`](/lina/tools/cli/#lina-serve). It needs only the `lina` executable. The pool replaces workers that crash or time out. Workers share the host’s CPU, memory and filesystem permissions.

**Upgrade the client and worker together.** The [0.1.0 executable](/lina/download/) and the Java client built from the tag above use [protocol 2](https://github.com/zenDevNomad/lina-lang/blob/v0.1.0/docs/serve.md), including chunked input and output with `runStream`. Protocol 1 clients and workers are incompatible with protocol 2.

```java
try (LinaServePool pool = LinaServePool.builder()
        .binary("/opt/lina/bin/lina")
        .args("--path", "modules")
        .size(4)
        .requestTimeout(Duration.ofSeconds(10))
        .build()) {
    ServeScript script = pool.compile(source, "orders.lina");
    ServeResult result = pool.run(script, Map.of("payload", LinaInput.json(body)));
    result.text();
}
```

Inputs travel as bytes in a data format; Java objects (`LinaInput.value`) are not supported here.

## Properties in integrations

Only share configuration that the script needs. Camel reads properties from `LinaRunOptions` unless you enable `resolveProperties` for trusted scripts. In Quarkus and Camel Quarkus you can share a single value in `application.properties`.

```properties
quarkus.lina.properties."app.host"=${app.host}
```

A script can read that setting with `prop("app.host")` from `lina::Runtime`. The timeout and memory limit apply to runtime compilation and start again for each run.

## Next steps

- [Spring Boot](/lina/embedding/spring-boot/), [Quarkus](/lina/embedding/quarkus/) and [Camel](/lina/embedding/camel/) build on this binding.
- [Embedding overview](/lina/embedding/): limits and other guarantees.
