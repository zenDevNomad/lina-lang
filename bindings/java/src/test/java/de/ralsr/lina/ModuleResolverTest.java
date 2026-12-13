package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Module resolvers, on whichever backend {@code lina.backend} selects. */
class ModuleResolverTest {
    static final String FEES = "%lina 0.1\nimport * from acme::billing::Fees\n---\nfee(100)";
    static final String TAX = "%lina 0.1\nimport * from acme::billing::Tax\n---\ntax(100)";

    static LinaEngine classpathEngine() {
        return LinaEngine.builder().moduleResolver(LinaModuleResolver.classpath("lina-modules")).build();
    }

    @Test
    void importsModulesFromTheClassPath() {
        try (LinaEngine engine = classpathEngine(); LinaScript script = engine.compile(FEES)) {
            assertEquals("2", script.run(java.util.Map.of()).text());
        }
    }

    @Test
    void importsExportedModuleVariables() {
        try (LinaEngine engine = classpathEngine(); LinaScript script = engine.compile(TAX)) {
            assertEquals("10", script.run(java.util.Map.of()).text());
        }
    }

    @Test
    void missingModulesAreCompileErrors() {
        try (LinaEngine engine = classpathEngine()) {
            LinaException error = assertThrows(LinaException.class,
                    () -> engine.compile("%lina 0.1\nimport * from acme::billing::Missing\n---\n1"));
            assertTrue(error.detail().contains("acme::billing::Missing"), error.getMessage());
        }
    }

    @Test
    void prefixesConfineTheClassPath() throws Exception {
        LinaModuleResolver resolver = LinaModuleResolver.classpath("lina-modules");
        assertNull(resolver.resolve("lina-modules::acme::billing::Fees"));
        assertNull(resolver.resolve("acme::..::acme::billing::Fees"));
        LinaModule module = resolver.resolve("acme::billing::Tax");
        assertTrue(module.source().contains("tax"));
        LinaModuleResolver root = LinaModuleResolver.classpath(getClass().getClassLoader());
        assertEquals(resolver.resolve("acme::billing::Fees"), root.resolve("lina-modules::acme::billing::Fees"));
    }

    @Test
    void resolversAreAskedInOrderAndThrownErrorsFailTheImport() {
        List<String> asked = new CopyOnWriteArrayList<>();
        LinaModuleResolver first = path -> {
            asked.add("first " + path);
            if (path.equals("acme::Down")) {
                throw new IllegalStateException("the module store is offline");
            }
            return null;
        };
        LinaModuleResolver second = path -> {
            asked.add("second " + path);
            return path.equals("acme::Fees") ? LinaModule.of("%lina 0.1\nexport var fee = (x) -> x / 4") : null;
        };
        try (LinaEngine engine = LinaEngine.builder().moduleResolver(first).moduleResolver(second).build()) {
            try (LinaScript script = engine.compile("%lina 0.1\nimport * from acme::Fees\n---\nfee(100)")) {
                assertEquals("25", script.run(java.util.Map.of()).text());
            }
            assertTrue(asked.indexOf("first acme::Fees") < asked.indexOf("second acme::Fees"), asked.toString());
            LinaException error = assertThrows(LinaException.class,
                    () -> engine.compile("%lina 0.1\nimport * from acme::Down\n---\n1"));
            assertTrue(error.detail().contains("the module store is offline"), error.getMessage());
        }
    }

    /**
     * FFM asks resolvers before the files under the module roots. The WASM
     * backend reads those files into memory when the engine is built, and
     * in-memory modules come first there.
     */
    @Test
    void resolversAndModuleRootsInBackendOrder(@TempDir Path roots) throws Exception {
        Files.createDirectories(roots.resolve("acme/billing"));
        Files.writeString(roots.resolve("acme/billing/Fees.lina"), "%lina 0.1\nexport var fee = (amount) -> amount");
        try (LinaEngine engine = LinaEngine.builder().moduleRoots(roots)
                .moduleResolver(LinaModuleResolver.classpath("lina-modules")).build();
                LinaScript script = engine.compile(FEES)) {
            String expected = engine.backend() == Backend.WASM ? "100" : "2";
            assertEquals(expected, script.run(java.util.Map.of()).text());
        }
    }

    static final String STREAMED_FEES =
            "%lina 0.1\nimport * from acme::billing::Fees\noutput application/json\n---\npayload map (x) -> fee(x)";

    static LinaRunInfo stream(LinaScript script, ByteArrayOutputStream out) throws Exception {
        InputStream payload = new ByteArrayInputStream("[100, 200]".getBytes(StandardCharsets.UTF_8));
        return script.run(payload, "application/json", out);
    }

    /** Planning a streamed run compiles the pipeline again, which imports the module again. */
    @Test
    void streamsScriptsThatImportResolvedModules() throws Exception {
        try (LinaEngine engine = classpathEngine(); LinaScript script = engine.compile(STREAMED_FEES)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            assertTrue(stream(script, out).streamed());
            assertEquals("[2,4]", out.toString(StandardCharsets.UTF_8).replaceAll("\\s", ""));
        }
    }

    @Test
    void scriptsStreamAfterTheirEngineIsClosed() throws Exception {
        LinaScript script;
        try (LinaEngine engine = classpathEngine()) {
            script = engine.compile(STREAMED_FEES);
        }
        try (script) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            assertTrue(stream(script, out).streamed());
            assertEquals("[2,4]", out.toString(StandardCharsets.UTF_8).replaceAll("\\s", ""));
        }
    }

    @Test
    void compiledProgramsKeepTheirModules() {
        byte[] program;
        try (LinaEngine engine = classpathEngine(); LinaScript script = engine.compile(FEES)) {
            program = script.toBytes();
        }
        try (LinaEngine plain = Lina.engine(); LinaScript loaded = plain.load(program)) {
            assertEquals("2", loaded.run(java.util.Map.of()).text());
        }
    }
}
