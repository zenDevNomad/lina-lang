---
title: Spring Boot
description: Run Lina scripts in a Spring Boot 4 application with the lina-spring-boot-starter.
sidebar:
  order: 3
---

The starter configures Lina in a Spring Boot 4 application: an engine, run options from your configuration, a script cache, and optional metrics and health.

[Build the JVM bindings locally](/lina/embedding/java/#install-the-jvm-bindings) before adding this dependency to your application.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>lina-spring-boot-starter</artifactId>
  <version>0.1.0-rc2-SNAPSHOT</version>
</dependency>
```

Run the JVM with `--enable-native-access=ALL-UNNAMED`, or set `lina.backend=wasm` and add `lina-java-wasm` to avoid native code (see [Java](/lina/embedding/java/#the-webassembly-backend)).

## Running scripts

Put scripts under `src/main/resources` and inject `LinaScripts`:

```java
@Service
class Orders {
    private final LinaScripts scripts;

    Orders(LinaScripts scripts) {
        this.scripts = scripts;
    }

    String totals(String json) {
        return scripts.run("classpath:transforms/totals.lina", LinaInput.json(json)).text();
    }
}
```

`LinaScripts` compiles a script on first use, caches it and shares it between threads. Its methods are `run(location, LinaInput)`, `run(location, Map<String, LinaInput>)`, `evaluate(location, Map<String, ?>)` (Java objects out), `script(location)` and `evict(location)`. A script that does not compile throws `LinaException` and is not cached; a location without a resource throws `IllegalArgumentException`.

## Beans

Each bean backs off when your application defines its own of the same type.

| Bean | Purpose |
| --- | --- |
| `LinaEngine` | Built from `lina.backend` and `lina.module-paths`; closed on shutdown. |
| `LinaRunOptions` | From `lina.limits.*` and `lina.time-zone`; used by every run of `LinaScripts`. |
| `LinaScripts` | Compiles, caches and runs scripts by resource location. |
| `LinaMetrics` | With Micrometer and a `MeterRegistry`: the meters below. |
| `LinaHealthIndicator` | With Spring Boot's health support: the `lina` health contributor. |

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `lina.backend` | `ffm` | `ffm` (native library) or `wasm` (needs `lina-java-wasm`). |
| `lina.module-paths` | none | Where scripts import modules from: directories, or `classpath:prefix` for modules inside jars. |
| `lina.time-zone` | UTC | The zone of `now()`: an IANA name, an offset, `UTC` or `system`. |
| `lina.limits.max-call-depth` | 10000 | Nested calls per run. |
| `lina.limits.max-steps` | unlimited | Evaluation steps per run. |
| `lina.limits.max-string-bytes` | 256MB | Longest string a run may build. |
| `lina.limits.max-collection-len` | 10^8 | Largest array or object. |
| `lina.limits.max-output-bytes` | unlimited | Most bytes of a run's output, such as `10MB`. |
| `lina.limits.max-memory-bytes` | unlimited | Most heap memory a run may hold, such as `512MB`. |
| `lina.limits.max-json-depth` | 1000 | Deepest nesting the JSON reader accepts. |
| `lina.limits.timeout` | none | Wall-clock limit per run, such as `5s`. |
| `management.health.lina.enabled` | `true` | The `lina` health indicator. |

```yaml title="application.yaml"
lina:
  module-paths: classpath:lina-modules
  time-zone: Europe/Berlin
  limits:
    timeout: 2s
    max-steps: 10000000
```

## Metrics and health

With Micrometer, runs through `LinaScripts` record the timer `lina.script.runs` (tags `script` and `outcome`: `success`, a Lina error code such as `LR010`, or `error`) and the counter `lina.script.compile.errors` (tags `script` and `code`).

The `lina` health indicator compiles and runs a one-line script with the configured options. It reports `UP` with the Lina `version` and the `backend`, or `DOWN` with the error code.

## Next steps

- [Java](/lina/embedding/java/): the API underneath.
- [Testing](/lina/tools/testing/): test the scripts themselves with `lina unit`.
