---
title: Quarkus
description: Run Lina scripts in Quarkus applications, with scripts compiled and checked at build time.
sidebar:
  order: 4
---

`quarkus-lina` runs Lina scripts in any Quarkus application. Its main feature is that the build compiles your scripts: a broken script fails the build, and the application loads the compiled programs at start-up instead of compiling them again.

[Build the JVM bindings locally](/lina/embedding/java/#install-the-jvm-bindings) before adding this dependency to your application.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>quarkus-lina</artifactId>
  <version>0.1.0-rc3-SNAPSHOT</version>
</dependency>
```

For Camel routes, use `camel-quarkus-lina` instead; it builds on this extension (see [Camel](/lina/embedding/camel/)).

## Running scripts

Put scripts under `src/main/resources` and inject `LinaScripts`:

```java
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.quarkus.LinaScripts;

@ApplicationScoped
public class Orders {
    @Inject
    LinaScripts scripts;

    public String totals(String body) {
        return scripts.run("transforms/totals.lina", LinaInput.json(body)).text();
    }
}
```

The extension also provides `LinaEngine` and `LinaRunOptions` beans built from `quarkus.lina.*`; define your own to replace them.

## What the extension does

- **Build-time compilation.** Every script that `quarkus.lina.validation.include` selects is compiled during the build. A compile error fails the build and lists the diagnostics of every failing script:

  ```text
  1 Lina script(s) failed to compile:

  error[LP001]: expected property name after selector
   --> transforms/broken.lina:3:9
  ```

  The compiled programs are added to the application and loaded at start-up. A script that changed since the build is compiled as usual.
- **Dev mode.** Changing a `.lina` file restarts the application.
- **Native access.** In JVM mode, `--enable-native-access=ALL-UNNAMED` is added for you. Native images include the scripts and the engine.
- **Metrics.** With `quarkus-micrometer`, runs record the timer `lina.script.runs` (tags `script` and `outcome`) and the counter `lina.script.compile.errors`.
- **Health.** With `quarkus-smallrye-health`, a readiness check named `Lina` runs a small script on the engine.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `quarkus.lina.max-call-depth` | 10000 | Nested calls per run. |
| `quarkus.lina.max-steps` | unlimited | Evaluation steps per run. |
| `quarkus.lina.max-string-bytes` | 256 MiB | Longest string a run may build. |
| `quarkus.lina.max-collection-len` | 10^8 | Largest array or object. |
| `quarkus.lina.max-output-bytes` | unlimited | Most bytes of a run's output. |
| `quarkus.lina.max-memory-bytes` | unlimited | Most heap bytes a run may hold. |
| `quarkus.lina.max-json-depth` | 1000 | Deepest nesting the JSON reader accepts. |
| `quarkus.lina.timeout` | none | Wall-clock limit per run, such as `5s`. |
| `quarkus.lina.time-zone` | UTC | The zone of `now()`. |
| `quarkus.lina.module-roots` | none | Directories scripts may import from, and `classpath:prefix` entries for modules in jars. |
| `quarkus.lina.backend` | `ffm` | `ffm` or `wasm` (needs `lina-java-wasm`; then no native code is used). Fixed at build time. |
| `quarkus.lina.validation.enabled` | `true` | Compile scripts during the build. |
| `quarkus.lina.validation.include` | `**.lina` | Globs of scripts to compile, relative to the resource root. |
| `quarkus.lina.validation.exclude` | none | Globs of scripts to skip. |
| `quarkus.lina.validation.precompile` | `true` | Add the compiled programs to the application. |
| `quarkus.lina.metrics.enabled` | `true` | Record runs when `quarkus-micrometer` is present. |
| `quarkus.lina.health.enabled` | `true` | Add the readiness check when `quarkus-smallrye-health` is present. |

```properties title="application.properties"
quarkus.lina.timeout=2s
quarkus.lina.module-roots=classpath:lina-modules
quarkus.lina.validation.include=transforms/**.lina
```

## Next steps

- [Camel](/lina/embedding/camel/): Lina in Camel Quarkus routes.
- [Java](/lina/embedding/java/): `LinaInput`, `LinaResult` and the other types.
