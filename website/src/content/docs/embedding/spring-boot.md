---
title: Spring Boot
description: Run Lina scripts in Spring Boot 4 applications with auto-configured caching, limits, metrics and health.
---

`lina-spring-boot-starter` configures Lina in a Spring Boot 4 application: a shared engine, run options from your configuration, cached scripts, and optional Micrometer metrics and Actuator health checks.

## Install the starter

Use JDK 25 or later and Maven 3.9. Add the Lina release repository to your application’s `pom.xml`. If the file already has a `<repositories>` section, add just the `<repository>` entry.

```xml title="pom.xml"
<repositories>
  <repository>
    <id>lina</id>
    <url>https://lina.ralsr.de/maven/</url>
    <snapshots><enabled>false</enabled></snapshots>
  </repository>
</repositories>
```

Add the following entry to `<dependencies>`.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-spring-boot-starter</artifactId>
  <version>0.2.0</version>
</dependency>
```

Start the JVM with `--enable-native-access=ALL-UNNAMED`, or set `lina.backend=wasm` and add `lina-java-wasm` to run without native code.

## Run a script

Put scripts under `src/main/resources` and inject `LinaScripts`:

```java
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.spring.boot.LinaScripts;
import org.springframework.stereotype.Service;

@Service
public class Orders {
    private final LinaScripts scripts;

    public Orders(LinaScripts scripts) {
        this.scripts = scripts;
    }

    public String totals(String body) {
        return scripts.run("classpath:transforms/totals.lina", LinaInput.json(body)).text();
    }
}
```

- **Input:** `LinaInput.json(text)` passes JSON, `LinaInput.of(bytes, "application/csv")` any other format, and `LinaInput.value(object)` a Java object. For more than one input, pass a `Map` of names and inputs, or call `evaluate(location, inputs)` to get Java objects back.
- **Result:** `text()` or `bytes()` returns the output, and `mediaType()` its format.
- **Caching:** each script is compiled on first use from any Spring resource location (`classpath:`, `file:`, …), cached and shared across threads. Call `evict(location)` to drop a cached script, or `script(location)` to access the compiled `LinaScript`. A missing resource throws `IllegalArgumentException`.
- **Errors:** a script that fails to compile or run throws `LinaException`. `code()` returns the [error code](https://github.com/zenDevNomad/lina-lang/blob/v0.2.0/docs/error-codes.md), and `line()` and `column()` the position in the script. Scripts that fail to compile are not cached.

The starter also provides `LinaEngine` and `LinaRunOptions` beans built from `lina.*`; define your own bean of the same type to replace any of them.

## Metrics and health

- **Metrics.** With Micrometer and a `MeterRegistry` bean, runs through `LinaScripts` record the timer `lina.script.runs` (tags `script` and `outcome`: `success`, the Lina error code such as `LR010`, or `error`) and the counter `lina.script.compile.errors` (tags `script` and `code`).
- **Health.** With Spring Boot Actuator (`spring-boot-health`), the `lina` health indicator compiles and runs a small script on the engine. It reports `UP` with the `version` and `backend`, or `DOWN` with the error code.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `lina.limits.<limit>` | Lina's defaults | Limits for each run, with the [defaults of the command line](/lina/tools/cli/#limits-and-time): `max-call-depth`, `max-steps`, `max-string-bytes`, `max-collection-len`, `max-output-bytes`, `max-json-depth`, `max-memory-bytes` and `timeout`. Sizes can include a unit such as `10MB`, and timeouts a duration such as `2s`. |
| `lina.time-zone` | UTC | The zone of `now()`: an IANA name, an offset, `UTC` or `system`. |
| `lina.module-paths` | none | Directories scripts may import from, and `classpath:prefix` entries for modules in jars. |
| `lina.backend` | `ffm` | `ffm` runs the native engine. `wasm` runs the engine as Java bytecode, 10 to 30 times slower, where native code is not allowed. It needs the `lina-java-wasm` package. |
| `management.health.lina.enabled` | `true` | Add the `lina` health indicator when Spring Boot Actuator health support is present. |

```yaml title="application.yaml"
lina:
  module-paths:
    - classpath:lina-modules
  time-zone: Europe/Berlin
  limits:
    timeout: 2s
    max-steps: 10000000
```
