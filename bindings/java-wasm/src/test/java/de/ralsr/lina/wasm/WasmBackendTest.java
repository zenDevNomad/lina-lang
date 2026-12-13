package de.ralsr.lina.wasm;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.Backend;
import de.ralsr.lina.Lina;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** What only the WebAssembly backend does; the lina-java suite covers the shared API. */
class WasmBackendTest {
    @Test
    void theBackendIsSelectedAndAvailable() {
        assertTrue(Backend.WASM.isAvailable());
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build()) {
            assertEquals(Backend.WASM, engine.backend());
        }
        assertEquals("wasm", System.getProperty("lina.backend"));
        assertEquals(Backend.WASM, Lina.engine().backend());
    }

    @Test
    void runsWithoutTheNativeLibrary() throws Exception {
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript script = engine.compile("%lina 0.1\noutput application/json indent=false\n---\npayload map ($ * 2)")) {
            assertEquals("[2,4]", script.run(LinaInput.json("[1, 2]")).text());
        }
        // The FFM binding's class was never initialised, so no native library was loaded.
        boolean loaded;
        try {
            var find = ClassLoader.class.getDeclaredMethod("findLoadedClass", String.class);
            find.setAccessible(true);
            loaded = find.invoke(Lina.class.getClassLoader(), "de.ralsr.lina.Ffi") != null;
        } catch (ReflectiveOperationException | RuntimeException e) {
            loaded = false;
        }
        assertEquals(false, loaded, "de.ralsr.lina.Ffi was loaded");
    }

    @Test
    void modulesComeFromTheRootsInMemory(@TempDir Path root) throws IOException {
        Files.createDirectories(root.resolve("lib"));
        Files.writeString(root.resolve("lib/Fees.lina"), "%lina 0.1\nexport var fee = (x) -> x * 2\n");
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).moduleRoots(root).build();
                LinaScript script = engine.compile("%lina 0.1\nimport fee from lib::Fees\n---\nfee(21)")) {
            assertEquals("42", script.run(Map.of()).text().trim());
            LinaException missing = assertThrows(LinaException.class,
                    () -> engine.compile("%lina 0.1\nimport * from lib::Missing\n---\n1"));
            assertTrue(missing.code().startsWith("LC"), missing.code());
        }
    }

    @Test
    void scriptsRunInEveryInstance() throws Exception {
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript script = engine.compile("%lina 0.1\n---\npayload + 1")) {
            var pool = java.util.concurrent.Executors.newFixedThreadPool(8);
            try {
                var futures = new java.util.ArrayList<java.util.concurrent.Future<String>>();
                for (int i = 0; i < 32; i++) {
                    int n = i;
                    futures.add(pool.submit(() -> script.run(LinaInput.json(String.valueOf(n))).text().trim()));
                }
                for (int i = 0; i < 32; i++) {
                    assertEquals(String.valueOf(i + 1), futures.get(i).get());
                }
            } finally {
                pool.shutdownNow();
            }
        }
    }

    @Test
    void programsMoveBetweenBackends() {
        String source = "%lina 0.1\noutput application/json indent=false\n---\n{ n: sizeOf(payload) }";
        try (LinaEngine ffm = LinaEngine.builder().backend(Backend.FFM).build();
                LinaEngine wasm = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript native_ = ffm.compile(source);
                LinaScript loaded = wasm.load(native_.toBytes());
                LinaScript compiled = wasm.compile(source);
                LinaScript back = ffm.load(compiled.toBytes())) {
            assertEquals("{\"n\":3}", loaded.run(LinaInput.json("[1, 2, 3]")).text().replace(" ", ""));
            assertEquals("{\"n\":2}", back.run(LinaInput.json("[1, 2]")).text().replace(" ", ""));
        }
    }

    @Test
    void aRaisedTokenStopsARun() {
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript spin = engine.compile(
                        "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)");
                LinaScript script = engine.compile("%lina 0.1\n---\n1 + 1")) {
            var cancel = de.ralsr.lina.LinaCancellation.create();
            cancel.cancel();
            LinaRunOptions options = LinaRunOptions.builder().cancellation(cancel).build();
            LinaException error = assertThrows(LinaException.class, () -> spin.run(Map.of(), options));
            assertEquals("LR011", error.code());
            cancel.reset();
            assertEquals("2", script.run(Map.of(), options).text().trim());
        }
    }

    @Test
    void memoryLimit() {
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript big = engine.compile("%lina 0.1\noutput application/json\n---\nsizeOf((1 to 300000) map ((i) -> { i: i, text: \"item $(i)\" }))")) {
            LinaException error = assertThrows(LinaException.class, () -> big.run(Map.of(),
                    LinaRunOptions.of(LinaLimits.builder().maxMemoryBytes(16L << 20).build())));
            assertEquals("LR010", error.code());
            assertEquals("300000", big.run(Map.of(),
                    LinaRunOptions.of(LinaLimits.builder().maxMemoryBytes(1L << 30).build())).text().trim());
        }
    }

    @Test
    void deepScriptsHitTheDepthLimitNotTheStack() {
        try (LinaEngine engine = LinaEngine.builder().backend(Backend.WASM).build();
                LinaScript script = engine.compile("%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)")) {
            LinaException error = assertThrows(LinaException.class, () -> script.run(Map.of(), LinaRunOptions.defaults()));
            assertEquals("LR010", error.code());
            assertTrue(error.detail().contains("depth") || error.detail().contains("nest"), error.detail());
        }
    }
}
