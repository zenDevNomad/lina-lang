---
title: Quarkus
description: Run Lina scripts in Quarkus applications, with scripts compiled and checked at build time.
---

`quarkus-lina` compiles your Lina scripts during the build. A broken script fails the build, and the application loads the compiled scripts at startup.

## Install the extension

You’ll need Git, JDK 25 or later, Maven 3.9 and Rust 1.95 or later installed with rustup.

Build the Lina packages from source and install them in your local Maven repository.

```sh
git clone --branch v0.1.0 --depth 1 https://github.com/zenDevNomad/lina-lang.git
cd lina-lang
rustup target add wasm32-wasip1
cargo run --locked -q -p xtask -- maven-set-version 0.1.0
mvn install -f bindings/pom.xml
```

Then add the extension to your application:

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>quarkus-lina</artifactId>
  <version>0.1.0</version>
</dependency>
```

For Camel routes, use [`camel-quarkus-lina`](/lina/embedding/camel/) instead. It includes this extension.

## Run a script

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

- **Input:** `LinaInput.json(text)` passes JSON, `LinaInput.of(bytes, "application/csv")` any other format, and `LinaInput.value(object)` a Java object. For more than one input, pass a `Map` of names and inputs.
- **Result:** `text()` or `bytes()` returns the output, and `mediaType()` its format.
- **Errors:** a script that fails throws `LinaException`. `code()` returns the [error code](https://github.com/zenDevNomad/lina-lang/blob/v0.1.0/docs/error-codes.md), and `line()` and `column()` the position in the script.

The extension also provides `LinaEngine` and `LinaRunOptions` beans built from `quarkus.lina.*`; define your own to replace them.

## What the extension does

- **Build-time compilation.** Every script that `quarkus.lina.validation.include` selects is compiled during the build. A compile error fails the build and lists the diagnostics of every failing script:

  ```text
  1 Lina script(s) failed to compile:

  error[LP001]: expected property name after selector
   --> transforms/broken.lina:3:9
  ```

  The compiled programs are added to the application and loaded at startup. A script that changed since the build is compiled as usual.
- **Dev mode.** Changing a `.lina` file restarts the application.
- **Native access.** In JVM mode, `--enable-native-access=ALL-UNNAMED` is added for you. Native images include the scripts and the engine.
- **Metrics.** With `quarkus-micrometer`, runs record the timer `lina.script.runs` (tags `script` and `outcome`) and the counter `lina.script.compile.errors`.
- **Health.** With `quarkus-smallrye-health`, a readiness check named `Lina` runs a small script on the engine.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `quarkus.lina.<limit>` | Lina's defaults | Limits for each run, with the [defaults of the command line](/lina/tools/cli/#limits-and-time): `max-call-depth`, `max-steps`, `max-string-bytes`, `max-collection-len`, `max-output-bytes`, `max-json-depth`, `max-memory-bytes` and `timeout`, such as `quarkus.lina.timeout=5s`. |
| `quarkus.lina.time-zone` | UTC | The zone of `now()`. |
| `quarkus.lina.properties.<name>` | none | A property that scripts read with `prop(name)` from `lina::Runtime`. Scripts see no other application settings. |
| `quarkus.lina.module-roots` | none | Directories scripts may import from, and `classpath:prefix` entries for modules in jars. |
| `quarkus.lina.backend` | `ffm` | `ffm` runs the native engine. `wasm` runs the engine as Java bytecode, 10 to 30 times slower, where native code is not allowed. It needs the `lina-java-wasm` package. Fixed at build time. |
| `quarkus.lina.validation.enabled` | `true` | Compile scripts during the build. |
| `quarkus.lina.validation.include` | `**.lina` | Globs of scripts to compile, relative to the resource root. |
| `quarkus.lina.validation.exclude` | none | Globs of scripts to skip. |
| `quarkus.lina.validation.precompile` | `true` | Add the compiled programs to the application. |
| `quarkus.lina.metrics.enabled` | `true` | Record runs when `quarkus-micrometer` is present. |
| `quarkus.lina.health.enabled` | `true` | Add the readiness check when `quarkus-smallrye-health` is present. |

```properties title="application.properties"
quarkus.lina.timeout=2s
quarkus.lina.module-roots=classpath:lina-modules
quarkus.lina.properties."app.host"=${app.host}
quarkus.lina.validation.include=transforms/**.lina
```
