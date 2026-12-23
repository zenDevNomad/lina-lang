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
| `LinaEngine` | `compile(source)`, `compile(source, name)`, `compile(source, name, limits)` and `load(byte[] program)`. Error messages show the name. |
| `LinaScript` | `run(LinaInput payload)`, `run(Map<String, LinaInput> inputs)`, overloads with `LinaRunOptions`; `run(InputStream payload, mime, OutputStream out)` streams; `evaluate(Map<String, ?> inputs)` returns Java objects; `toBytes()` returns the compiled program. |
| `LinaInput` | `json(String)`, `of(String, mime)`, `of(byte[], mime)`, and `value(Object)` for a Java object. |
| `LinaResult` | `bytes()`, `text()`, `mediaType()`. |
| `LinaRunOptions` | Builder methods include `limits`, `untrusted(boolean)`, `fixedClock(Instant)`, `timeZone`, `randomSeed`, `cancellation`, `logger`, `property`, `properties`, `propertyResolver`. |
| `LinaLimits` | Builder: `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout(Duration)`. |
| `LinaCancellation` | `create()`, then `cancel()` from any thread. |
| `LinaException` | `code()`, `kind()`, `line()`, `column()`, `module()`, `help()`, `dataPath()`, `rendered()`. |

## Errors

A script that does not compile or fails at run time throws `LinaException`. Match on `code()`, which is [stable](/lina/reference/error-codes/), not on the message:

```java
try {
    script.run(Map.of("payload", LinaInput.of(csv, "application/csv")), options);
} catch (LinaException e) {
    log.warn("{} at {}:{}: {}", e.code(), e.line(), e.column(), e.getMessage());
}
```

## Options and limits

`LinaRunOptions` sets the options of a run. Without it, a run has the [default limits](/lina/reference/configuration/#limits) and the time zone UTC:

```java
LinaRunOptions options = LinaRunOptions.builder()
        .limits(LinaLimits.builder().timeout(Duration.ofSeconds(2)).maxCallDepth(500).build())
        .timeZone("Europe/Berlin")
        .property("app.host", "shop.example.com")
        .build();
```

A script reads the property with `prop("app.host")` from `lina::Runtime`. For scripts you do not trust, `untrusted(true)` denies access to resources, nested scripts, properties and the environment.

`engine.compile(source, name, limits)` applies the timeout and the memory limit of a `LinaLimits` to compilation. Each run then starts with its own budget.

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

To select this backend for every engine, start the JVM with `-Dlina.backend=wasm`. Runs take 10 to 30 times as long as on FFM. Up to four runs, or as many as there are processors if that is fewer, execute at the same time; `-Dlina.wasm.instances` changes the number.

The engine copies its module directories into memory when it is built, so rebuild it after you change a module.

## Worker processes

`de.ralsr.lina.serve` is a pure-Java client of [`lina serve`](/lina/tools/cli/#lina-serve). It needs only the [`lina` executable](/lina/download/). The pool replaces workers that crash or time out. Workers share the host's CPU, memory and file permissions.

Client and executable must speak the same protocol version, so upgrade them together.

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

## Next steps

- [Spring Boot](/lina/embedding/spring-boot/), [Quarkus](/lina/embedding/quarkus/) and [Camel](/lina/embedding/camel/) build on this binding.
- [Configuration](/lina/reference/configuration/): every option and its default.
