# lina-java

Lina for the JVM: `LinaEngine`, `LinaScript` and the rest of `de.ralsr.lina`, on the C ABI of `lina-capi` through FFM, or on its WebAssembly build with `lina-java-wasm`. [docs/hosts.md](../../docs/hosts.md#java-deralsrlinalina-java) documents the API, threading, native values, the backends and the Camel, Quarkus and Spring Boot integrations.

## Building and testing

```sh
mvn install -f bindings/pom.xml   # builds lina-capi with cargo, packages its library in the jar, runs the tests
```

Run the JVM with `--enable-native-access=ALL-UNNAMED`.

## The native library

lina-java loads the `lina_capi` library bundled in its jar (`de/ralsr/lina/native/<os>-<arch>/liblina_capi.<ext>`, extracted to a temporary file), never one that happens to be on `java.library.path`, `LD_LIBRARY_PATH` or `DYLD_LIBRARY_PATH`, so it cannot silently run a stale or foreign build. To load another build on purpose, name the file:

- the system property `lina.native.path`, for example `-Dlina.native.path=/opt/lina/liblina_capi.so`, or
- the environment variable `LINA_NATIVE_PATH`.

The property wins over the variable. An override that names no file fails with `UnsatisfiedLinkError`. The binding checks `lina_abi_version()` and refuses a library built for another ABI version.
