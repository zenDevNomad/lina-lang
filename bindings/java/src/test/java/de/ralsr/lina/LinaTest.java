package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

class LinaTest {
    static final String TOTAL = """
            %lina 0.1
            output application/json
            ---
            { total: sum(payload.items map ((i) -> i.price)) }""";
    static final String ITEMS = "{\"items\": [{\"price\": 1}, {\"price\": 2.5}]}";
    static final String RUNAWAY = "%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)";
    /** About 10^8 calls at depth 40: runs for minutes unless stopped. */
    static final String SPIN = "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)";

    static LinaEngine engine;

    @BeforeAll
    static void createEngine() {
        engine = Lina.engine();
    }

    @AfterAll
    static void closeEngine() {
        engine.close();
    }

    static String compact(String json) {
        return json.replaceAll("\\s+", "");
    }

    @Test
    void reportsTheNativeVersion() {
        assertFalse(Lina.version().isBlank());
    }

    @Test
    void compilesAndRuns() {
        try (LinaScript script = engine.compile(TOTAL)) {
            assertEquals("application/json", script.outputMediaType());
            assertTrue(script.usesInput("payload"));
            LinaResult result = script.run(LinaInput.of(ITEMS.getBytes(StandardCharsets.UTF_8), "application/json"));
            assertEquals("application/json", result.mediaType());
            assertEquals("{\"total\":3.5}", compact(result.text()));
        }
    }

    @Test
    void runsWithNamedInputs() {
        try (LinaScript script = engine.compile("%lina 0.1\n---\n{ id: payload.id, user: vars.user, h: headers.h }")) {
            LinaResult result = script.run(Map.of(
                    "payload", LinaInput.json("{\"id\": 7}"),
                    "vars", LinaInput.json("{\"user\": \"ada\"}"),
                    "headers", LinaInput.json("{\"h\": \"x\"}")));
            assertEquals("{\"id\":7,\"user\":\"ada\",\"h\":\"x\"}", compact(result.text()));
            List<String> names = script.inputs().stream().map(LinaScript.Input::name).toList();
            assertTrue(names.containsAll(List.of("payload", "vars", "headers")), names.toString());
        }
    }

    @Test
    void writesOtherFormats() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/x-ndjson\n---\n[payload, payload]")) {
            LinaResult result = script.run(LinaInput.json("{\"id\": 7}"));
            assertEquals("application/x-ndjson", result.mediaType());
            assertEquals(List.of("{\"id\":7}", "{\"id\":7}"), result.text().lines().map(LinaTest::compact).toList());
        }
    }

    @Test
    void syntaxErrorsCarryCodeAndLocation() {
        LinaException error = assertThrows(LinaException.class,
                () -> engine.compile("%lina 0.1\n---\npayload.", "order.lina"));
        assertEquals("LP001", error.code());
        assertEquals("syntax", error.kind());
        assertEquals(3, error.line());
        assertEquals(9, error.column());
        assertEquals("order.lina", error.module());
        assertTrue(error.getMessage().startsWith("[LP001]"), error.getMessage());
        assertTrue(error.rendered().contains("order.lina:3:9"), error.rendered());
    }

    @Test
    void badInputIsAFormatError() {
        try (LinaScript script = engine.compile("%lina 0.1\n---\npayload")) {
            LinaException error = assertThrows(LinaException.class, () -> script.run(LinaInput.json("{nope")));
            assertEquals("LR007", error.code());
            LinaException missing = assertThrows(LinaException.class,
                    () -> script.run(LinaInput.of("{}".getBytes(StandardCharsets.UTF_8), null)));
            assertEquals("LR007", missing.code());
            assertNull(missing.dataPath());
        }
    }

    @Test
    void errorsSayWhereInTheDataTheyHappened() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\npayload")) {
            LinaException error = assertThrows(LinaException.class,
                    () -> script.run(LinaInput.json("[{\"a\": 1}, {\"a\": tru}]")));
            assertEquals("payload[1].a", error.dataPath(), error.getMessage());
        }
    }

    @Test
    void runawayRecursionHitsTheDepthLimitAndTheJvmSurvives() throws Exception {
        try (LinaScript script = engine.compile(RUNAWAY)) {
            LinaRunOptions shallow = LinaRunOptions.of(LinaLimits.builder().maxCallDepth(100).build());
            LinaException error = assertThrows(LinaException.class, () -> script.run(Map.of(), shallow));
            assertEquals("LR010", error.code());
            assertTrue(error.isLimitOrCancellation());

            // The default depth limit holds on a thread with a small Java stack:
            // Lina grows its own stack instead of overflowing the thread's.
            AtomicReference<Throwable> thrown = new AtomicReference<>();
            Thread small = new Thread(null, () -> {
                try {
                    script.run(Map.of());
                } catch (Throwable e) {
                    thrown.set(e);
                }
            }, "small-stack", 256 * 1024);
            small.start();
            small.join();
            assertTrue(thrown.get() instanceof LinaException, String.valueOf(thrown.get()));
            assertEquals("LR010", ((LinaException) thrown.get()).code());
        }
        // Still alive and working.
        try (LinaScript script = engine.compile(TOTAL)) {
            assertEquals("{\"total\":3.5}", compact(script.run(LinaInput.json(ITEMS)).text()));
        }
    }

    @Test
    void deepValuesCrossTheBoundaryOnASmallStack() throws Throwable {
        try (LinaScript echo = engine.compile("%lina 0.1\noutput application/java\n---\npayload");
                LinaScript deep = engine.compile(
                        "%lina 0.1\noutput application/java\n---\n(1 to 5000) reduce (i, acc = [1]) -> [acc]")) {
            LinaValuesTest.onSmallStack(() -> {
                // The deepest value allowed goes in and comes back out.
                Object deepest = LinaValuesTest.nested(LinaValues.MAX_DEPTH);
                Map<String, Object> inputs = new HashMap<>();
                inputs.put("payload", deepest);
                Object back = echo.evaluate(inputs);
                assertArrayEquals(LinaValues.encode(deepest), LinaValues.encode(back));
                // Deeper ones are refused with an error, either way.
                inputs.put("payload", LinaValuesTest.nested(100_000));
                assertThrows(IllegalArgumentException.class, () -> echo.evaluate(inputs));
                assertThrows(LinaException.class, () -> deep.evaluate(Map.of()));
            });
        }
    }

    @Test
    void stepAndCollectionLimits() {
        try (LinaScript spin = engine.compile(SPIN);
                LinaScript map = engine.compile("%lina 0.1\n---\npayload map ((i) -> i * 2)")) {
            LinaException steps = assertThrows(LinaException.class,
                    () -> spin.run(Map.of(), LinaRunOptions.of(LinaLimits.builder().maxSteps(10_000).build())));
            assertEquals("LR010", steps.code());
            LinaException items = assertThrows(LinaException.class, () -> map.run(LinaInput.json("[1, 2, 3]"),
                    LinaRunOptions.of(LinaLimits.builder().maxCollectionLen(2).build())));
            assertEquals("LR010", items.code());
        }
    }

    @Test
    void compilerBudgetAndUntrustedRuns() {
        String source = "import * from lina::Runtime\n---\nsizeOf(props())";
        LinaLimits tiny = LinaLimits.builder().maxMemoryBytes(1).build();
        LinaException failure = assertThrows(LinaException.class, () -> engine.compile(source, "props.lina", tiny));
        assertEquals("LR010", failure.code());
        try (LinaScript script = engine.compile(source)) {
            LinaRunOptions restricted = LinaRunOptions.builder().untrusted(true).build().toBuilder().build();
            LinaException denied = assertThrows(LinaException.class, () -> script.run(Map.of(), restricted));
            assertTrue(denied.detail().contains("Properties"), denied.detail());
            assertEquals("0", script.run(Map.of()).text().trim());
        }
    }

    @Test
    void memoryLimit() {
        try (LinaScript big = engine.compile("%lina 0.1\noutput application/json\n---\nsizeOf((1 to 300000) map ((i) -> { i: i, text: \"item $(i)\" }))")) {
            LinaException error = assertThrows(LinaException.class, () -> big.run(Map.of(),
                    LinaRunOptions.of(LinaLimits.builder().maxMemoryBytes(16L << 20).build())));
            assertEquals("LR010", error.code());
            assertTrue(error.detail().contains("memory limit"), error.detail());
            assertEquals("300000", big.run(Map.of(),
                    LinaRunOptions.of(LinaLimits.builder().maxMemoryBytes(4L << 30).build())).text().trim());
        }
    }

    @Test
    @Timeout(30)
    void timeouts() {
        try (LinaScript script = engine.compile(SPIN)) {
            LinaException error = assertThrows(LinaException.class, () -> script.run(Map.of(),
                    LinaRunOptions.of(LinaLimits.builder().timeout(Duration.ofMillis(50)).build())));
            assertEquals("LR011", error.code());
        }
    }

    @Test
    @Timeout(30)
    void cancellationFromAnotherThread() throws Exception {
        try (LinaScript script = engine.compile(SPIN); LinaCancellation cancel = LinaCancellation.create()) {
            LinaRunOptions options = LinaRunOptions.builder().cancellation(cancel).build();
            ExecutorService pool = Executors.newSingleThreadExecutor();
            try {
                Future<LinaResult> run = pool.submit(() -> script.run(Map.of(), options));
                Thread.sleep(100);
                assertFalse(run.isDone());
                cancel.cancel();
                assertTrue(cancel.isCancelled());
                var failure = assertThrows(java.util.concurrent.ExecutionException.class,
                        () -> run.get(20, TimeUnit.SECONDS));
                assertEquals("LR011", ((LinaException) failure.getCause()).code());
            } finally {
                pool.shutdownNow();
            }
            cancel.reset();
            assertFalse(cancel.isCancelled());
        }
    }

    @Test
    @Timeout(60)
    void concurrentRunsFromSixteenThreadsShareOneScript() throws Exception {
        try (LinaScript script = engine.compile(TOTAL)) {
            int threads = 16;
            int runs = 200;
            CountDownLatch start = new CountDownLatch(1);
            ExecutorService pool = Executors.newFixedThreadPool(threads);
            try {
                List<Future<Integer>> futures = new ArrayList<>();
                for (int t = 0; t < threads; t++) {
                    final int offset = t;
                    futures.add(pool.submit(() -> {
                        start.await();
                        int ok = 0;
                        for (int i = 0; i < runs; i++) {
                            int price = offset * 1000 + i;
                            String json = "{\"items\": [{\"price\": " + price + "}, {\"price\": 1}]}";
                            String out = compact(script.run(LinaInput.json(json)).text());
                            if (out.equals("{\"total\":" + (price + 1) + "}")) {
                                ok++;
                            }
                        }
                        return ok;
                    }));
                }
                start.countDown();
                for (Future<Integer> future : futures) {
                    assertEquals(runs, future.get());
                }
            } finally {
                pool.shutdownNow();
            }
        }
    }

    @Test
    void virtualThreadsCanRunScripts() throws Exception {
        try (LinaScript script = engine.compile(TOTAL);
                ExecutorService pool = Executors.newVirtualThreadPerTaskExecutor()) {
            List<Future<String>> futures = new ArrayList<>();
            for (int i = 0; i < 64; i++) {
                futures.add(pool.submit(() -> compact(script.run(LinaInput.json(ITEMS)).text())));
            }
            for (Future<String> future : futures) {
                assertEquals("{\"total\":3.5}", future.get());
            }
        }
    }

    @Test
    void logOutputReachesTheLogger() {
        List<String> entries = Collections.synchronizedList(new ArrayList<>());
        LinaRunOptions options = LinaRunOptions.builder()
                .logger((level, prefix, text) -> entries.add(level + "|" + prefix + "|" + compact(text)))
                .build();
        try (LinaScript script = engine.compile("%lina 0.1\n---\nlog(\"seen\", { a: 1 })")) {
            script.run(Map.of(), options);
        }
        assertEquals(List.of("INFO|seen|{a:1}"), entries);
    }

    @Test
    void aThrowingLoggerDoesNotBreakTheRun() {
        LinaRunOptions options = LinaRunOptions.builder()
                .logger((level, prefix, text) -> {
                    throw new IllegalStateException("logger failed");
                })
                .build();
        try (LinaScript script = engine.compile("%lina 0.1\n---\nlog(\"x\", 1) + 1")) {
            assertEquals("2", script.run(Map.of(), options).text().trim());
        }
    }

    /** An Error thrown into the engine would leave it mid-call; it is caught like an exception. */
    @Test
    void aLoggerThrowingAnErrorDoesNotBreakTheRunOrTheNextOnes() {
        LinaRunOptions options = LinaRunOptions.builder()
                .logger((level, prefix, text) -> {
                    throw new AssertionError("logger broke");
                })
                .build();
        try (LinaScript script = engine.compile("%lina 0.1\n---\nlog(\"x\", 1) + 1")) {
            for (int i = 0; i < 3; i++) {
                assertEquals("2", script.run(Map.of(), options).text().trim());
            }
        }
    }

    @Test
    void fixedClockAndTimeZone() {
        LinaRunOptions options = LinaRunOptions.builder()
                .fixedClock(Instant.ofEpochMilli(1_700_000_000_000L))
                .timeZone("Europe/Vienna")
                .build();
        try (LinaScript script = engine.compile("%lina 0.1\n---\n{ now: now() }")) {
            String out = script.run(Map.of(), options).text();
            assertTrue(out.contains("2023-11-14T23:13:20") && out.contains("+01:00"), out);
            LinaException bad = assertThrows(LinaException.class,
                    () -> script.run(Map.of(), options.toBuilder().timeZone("Mars/Olympus").build()));
            assertEquals("LI091", bad.code());
        }
    }

    @Test
    void closedHandlesAreRejected() {
        LinaScript script = engine.compile("%lina 0.1\n---\n1");
        script.close();
        script.close();
        assertThrows(IllegalStateException.class, () -> script.run(Map.of()));
        LinaEngine other = Lina.engine();
        LinaScript survivor = other.compile("%lina 0.1\n---\n2");
        other.close();
        assertThrows(IllegalStateException.class, () -> other.compile("%lina 0.1\n---\n1"));
        assertEquals("2", survivor.run(Map.of()).text().trim());
        survivor.close();
    }

    @Test
    void limitsAreValidated() {
        assertThrows(IllegalArgumentException.class, () -> LinaLimits.builder().maxSteps(-1).build());
        assertEquals(LinaLimits.defaults(), LinaLimits.builder().timeout(Duration.ZERO).build());
        assertEquals(1, LinaLimits.builder().timeout(Duration.ofNanos(1)).build().timeoutMillis());
        assertThrows(IllegalArgumentException.class, () -> LinaLimits.builder().timeout(Duration.ofMillis(-1)).build());
    }

    @Test
    void streamsPayloadsFromInputStreams() throws Exception {
        try (LinaEngine engine = Lina.engine();
             LinaScript script = engine.compile(
                     "%lina 0.1\noutput application/json indent=false\n---\npayload filter ($.n > 1) map ($.n + vars.k)")) {
            StringBuilder json = new StringBuilder("[");
            for (int i = 0; i < 20_000; i++) {
                json.append(i == 0 ? "" : ",").append("{\"n\": ").append(i).append('}');
            }
            json.append(']');
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            LinaRunInfo info = script.run(Map.of("vars", LinaInput.json("{\"k\": 1}")),
                    new ByteArrayInputStream(json.toString().getBytes(StandardCharsets.UTF_8)),
                    "application/json", out, LinaRunOptions.defaults());
            assertTrue(info.streamed());
            assertEquals("application/json", info.mediaType());
            String text = out.toString(StandardCharsets.UTF_8);
            assertTrue(text.startsWith("[3,4,5,"), text.substring(0, 20));
            assertTrue(text.endsWith(",20000]"), text);
        }
    }

    @Test
    void scriptsThatDoNotStreamReadTheWholeStream() throws Exception {
        try (LinaEngine engine = Lina.engine();
             LinaScript script = engine.compile(
                     "%lina 0.1\noutput application/json indent=false\n---\n(payload orderBy -$.n).n")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            LinaRunInfo info = script.run(new ByteArrayInputStream("[{\"n\":1},{\"n\":2}]".getBytes(StandardCharsets.UTF_8)),
                    "application/json", out);
            assertFalse(info.streamed());
            assertEquals("[2,1]", out.toString(StandardCharsets.UTF_8));
        }
    }

    @Test
    void streamFailuresSurfaceAsIoExceptions() throws Exception {
        try (LinaEngine engine = Lina.engine();
             LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\npayload map $")) {
            InputStream broken = new InputStream() {
                @Override
                public int read() throws IOException {
                    throw new IOException("disk on fire");
                }

                @Override
                public int read(byte[] buffer, int offset, int length) throws IOException {
                    throw new IOException("disk on fire");
                }
            };
            IOException error = assertThrows(IOException.class,
                    () -> script.run(broken, "application/json", new ByteArrayOutputStream()));
            assertEquals("disk on fire", error.getMessage());
            assertEquals(1, error.getSuppressed().length);
        }
    }

    @Test
    void streamsThrowingErrorsSurfaceAsIoExceptions() throws Exception {
        try (LinaEngine engine = Lina.engine();
             LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\npayload map $")) {
            InputStream broken = new InputStream() {
                @Override
                public int read() {
                    throw new AssertionError("stream broke");
                }

                @Override
                public int read(byte[] buffer, int offset, int length) {
                    throw new AssertionError("stream broke");
                }
            };
            IOException error = assertThrows(IOException.class,
                    () -> script.run(broken, "application/json", new ByteArrayOutputStream()));
            assertInstanceOf(AssertionError.class, error.getCause());
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            script.run(new ByteArrayInputStream("[1]".getBytes(StandardCharsets.UTF_8)), "application/json",
                    out);
            assertEquals("[1]", out.toString(StandardCharsets.UTF_8).replaceAll("\\s", ""));
        }
    }

    @Test
    void compiledProgramsLoadIntoAnotherEngine() {
        byte[] program;
        try (LinaEngine engine = Lina.engine();
             LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\n{ n: sizeOf(payload) }")) {
            program = script.toBytes();
        }
        try (LinaEngine engine = Lina.engine();
             LinaScript loaded = engine.load(program)) {
            assertEquals("application/json", loaded.outputMediaType());
            assertTrue(loaded.run(LinaInput.json("[1, 2, 3]")).text().contains("3"));
            LinaException error = assertThrows(LinaException.class,
                    () -> engine.load(java.util.Arrays.copyOf(program, program.length / 2)));
            assertEquals("LI093", error.code());
        }
    }

    @Test
    void runsScriptsWithAHeader() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\n{ total: sum(payload.items.price) }")) {
            assertEquals("{\"total\":3.5}", compact(script.run(LinaInput.json(ITEMS)).text()));
        }
    }
}
