package de.ralsr.lina.serve;

import static de.ralsr.lina.serve.ServeTestSupport.BROKEN;
import static de.ralsr.lina.serve.ServeTestSupport.DOUBLE;
import static de.ralsr.lina.serve.ServeTestSupport.SPIN;
import static de.ralsr.lina.serve.ServeTestSupport.binary;
import static de.ralsr.lina.serve.ServeTestSupport.compact;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLogLevel;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

@Timeout(60)
class LinaServeClientTest {
    private static LinaServeClient start() {
        return LinaServeClient.builder().binary(binary()).requestTimeout(Duration.ofSeconds(20)).start();
    }

    @Test
    void responseAllocationFollowsBytesReceived() throws IOException {
        int limit = LinaServeClient.builder().settings().maxResponseBytes();
        assertEquals(256 << 20, limit);
        // Advertise the full limit, then cut off the response after one byte.
        var truncated = new ByteArrayInputStream(new byte[] {16, 0, 0, 0, 1}) {
            @Override
            public int read(byte[] buffer, int offset, int length) {
                assertTrue(buffer.length <= 65536);
                return super.read(buffer, offset, length);
            }
        };
        assertThrows(EOFException.class, () -> LinaServeClient.readFrame(new DataInputStream(truncated), limit));
        byte[] frame = new byte[131076];
        frame[1] = 2;
        frame[frame.length - 1] = 42;
        var stream = new DataInputStream(new ByteArrayInputStream(frame));
        byte[] payload = LinaServeClient.readFrame(stream, limit);
        assertEquals(131072, payload.length);
        assertEquals(42, payload[payload.length - 1]);
        assertThrows(IOException.class, () -> LinaServeClient.readFrame(
                new DataInputStream(new ByteArrayInputStream(frame)), 131071));
    }

    @Test
    void compilesAndRunsAJsonTransform() {
        try (LinaServeClient client = start();
                ServeScript script = client.compile(DOUBLE, "double.lina")) {
            assertNotNull(client.linaVersion());
            assertEquals("application/json", script.outputMediaType());
            assertEquals(List.of(new ServeScript.Input("payload", null)), script.inputs());
            for (int i = 0; i < 3; i++) {
                ServeResult result = client.run(script, LinaInput.json("[1, 2, " + i + "]"));
                assertEquals("[2,4," + (2 * i) + "]", compact(result.text()));
                assertEquals("application/json", result.mediaType());
            }
        }
    }

    @Test
    void runsInputsWithMediaTypesAndCollectsLogs() {
        String source = "%lina 0.1\ninput order application/xml\noutput application/json\n---\n"
                + "{ id: log(\"seen\", order.order.@id), currency: currency }";
        try (LinaServeClient client = start()) {
            ServeResult result = client.run(source, Map.of(
                    "order", LinaInput.of("<order id=\"7\"/>", null),
                    "currency", LinaInput.json("\"EUR\"")), ServeRunOptions.defaults());
            assertEquals("{\"id\":\"7\",\"currency\":\"EUR\"}", compact(result.text()));
            assertEquals(1, result.logs().size());
            ServeLog log = result.logs().get(0);
            assertEquals(LinaLogLevel.INFO, log.level());
            assertEquals("seen", log.prefix());
        }
    }

    @Test
    void passesRunOptions() {
        String source = "%lina 0.1\nimport prop from lina::Runtime\noutput application/json\n---\n"
                + "{ year: now().year, region: prop(\"region\") }";
        try (LinaServeClient client = start(); ServeScript script = client.compile(source)) {
            ServeRunOptions options = ServeRunOptions.builder()
                    .fixedClock(java.time.Instant.parse("2020-05-01T00:00:00Z"))
                    .timeZone("UTC")
                    .property("region", "eu")
                    .build();
            ServeResult result = client.run(script, Map.of(), options);
            assertEquals("{\"year\":2020,\"region\":\"eu\"}", compact(result.text()));
        }
    }

    @Test
    void scriptErrorsCarryTheirCode() {
        try (LinaServeClient client = start()) {
            LinaServeException compile = assertThrows(LinaServeException.class, () -> client.compile(BROKEN));
            assertEquals(1, compile.rpcCode());
            assertTrue(compile.code().startsWith("LP"), compile.code());
            assertEquals("syntax", compile.kind());
            assertTrue(compile.line() > 0);
            assertNotNull(compile.rendered());

            ServeScript failing = client.compile("%lina 0.1\noutput application/json\n---\nlog(\"before\", 1) + fail(\"no\")");
            LinaServeException run = assertThrows(LinaServeException.class,
                    () -> client.run(failing, Map.of()));
            assertTrue(run.code().startsWith("L"), run.code());
            assertEquals(List.of("before"), run.logs().stream().map(ServeLog::prefix).toList());

            ServeScript identity = client.compile("%lina 0.1\noutput application/json\n---\npayload");
            LinaServeException malformed = assertThrows(LinaServeException.class,
                    () -> client.run(identity, Map.of("payload", LinaInput.json("[{\"a\": 1}, {\"a\": tru}]"))));
            assertEquals("payload[1].a", malformed.dataPath());

            // The worker keeps serving.
            assertTrue(client.isAlive());
            assertEquals("[2]", compact(client.run(DOUBLE, Map.of("payload", LinaInput.json("[1]")),
                    ServeRunOptions.defaults()).text()));
        }
    }

    @Test
    void linaTimeoutKeepsTheWorker() {
        try (LinaServeClient client = start(); ServeScript spin = client.compile(SPIN)) {
            LinaServeException error = assertThrows(LinaServeException.class, () -> client.run(spin, Map.of(),
                    ServeRunOptions.builder().timeout(Duration.ofMillis(100)).build()));
            assertTrue(error.isLimitOrCancellation(), error.code());
            assertTrue(client.isAlive());
        }
    }

    @Test
    void requestTimeoutKillsTheWorker() throws Exception {
        try (LinaServeClient client = LinaServeClient.builder().binary(binary())
                .requestTimeout(Duration.ofMillis(300)).start()) {
            ServeScript spin = client.compile(SPIN);
            long started = System.nanoTime();
            LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                    () -> client.run(spin, Map.of()));
            assertTrue(error.timedOut());
            assertTrue(System.nanoTime() - started < TimeUnit.SECONDS.toNanos(10));
            assertTrue(client.process().waitFor(5, TimeUnit.SECONDS));
            assertFalse(client.isAlive());
            assertThrows(LinaServeWorkerException.class, () -> client.compile(DOUBLE));
        }
    }

    @Test
    void releasedScriptsCannotRun() {
        try (LinaServeClient client = start()) {
            ServeScript script = client.compile(DOUBLE);
            script.close();
            assertTrue(script.isClosed());
            assertThrows(IllegalStateException.class, () -> client.run(script, LinaInput.json("[]")));
        }
    }

    @Test
    void closeShutsTheWorkerDown() throws Exception {
        LinaServeClient client = start();
        Process process = client.process();
        client.close();
        assertTrue(process.waitFor(5, TimeUnit.SECONDS));
        assertEquals(0, process.exitValue());
        assertFalse(client.isAlive());
        assertThrows(IllegalStateException.class, () -> client.compile(DOUBLE));
        client.close();
    }

    @Test
    void closingAStreamClientStopsItsWriterAndTimer() throws Exception {
        List<Thread> threads;
        try (LinaServeClient client = start(); ServeScript script = client.compile(DOUBLE)) {
            client.runStream(script, Map.of(), new ByteArrayInputStream("[1]".getBytes(StandardCharsets.UTF_8)),
                    "application/json", OutputStream.nullOutputStream(), ServeRunOptions.defaults());
            threads = Thread.getAllStackTraces().keySet().stream()
                    .filter(t -> t.getName().startsWith("lina-serve-") && t.getName().endsWith("-" + client.pid()))
                    .toList();
            assertEquals(2, threads.size());
        }
        for (Thread thread : threads) {
            thread.join(2000);
            assertFalse(thread.isAlive(), thread.getName());
        }
    }

    @Test
    void aMissingBinaryFailsToStart() {
        LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                () -> LinaServeClient.builder().binary("/nonexistent/lina").start());
        assertFalse(error.timedOut());
    }

    @Test
    void streamsLargeJsonArraysAndRecoversFromErrors() {
        String source = "%lina 0.1\n"
                + "input payload application/json streaming=true\n"
                + "output application/json indent=false\n"
                + "---\n"
                + "(payload filter $.ok) map { id: $.id, doubled: $.v * 2 }";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < 5000; i++) {
            if (i > 0) sb.append(',');
            sb.append("{\"id\":").append(i).append(",\"ok\":").append(i % 2 == 0).append(",\"v\":").append(i).append('}');
        }
        sb.append(']');
        byte[] payload = sb.toString().getBytes(StandardCharsets.UTF_8);

        try (LinaServeClient client = start()) {
            ServeScript script = client.compile(source, "stream.lina");
            assertTrue(script.requestsStreaming());
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            ServeStreamResult info = client.runStream(
                    script,
                    Map.of(),
                    new ByteArrayInputStream(payload),
                    "application/json",
                    out,
                    ServeRunOptions.defaults());
            assertTrue(info.streamed());
            assertEquals("application/json", info.mediaType());
            String result = out.toString(StandardCharsets.UTF_8);
            assertTrue(result.startsWith("[{\"id\":0,\"doubled\":0},{\"id\":2,\"doubled\":4}"));
            assertTrue(result.endsWith("{\"id\":4998,\"doubled\":9996}]"));

            // Verify worker stays healthy after a streaming format error
            ByteArrayOutputStream badOut = new ByteArrayOutputStream();
            assertThrows(LinaServeException.class, () -> client.runStream(
                    script,
                    Map.of(),
                    new ByteArrayInputStream("{broken".getBytes(StandardCharsets.UTF_8)),
                    "application/json",
                    badOut,
                    ServeRunOptions.defaults()));
            assertTrue(client.isAlive());

            // Subsequent run on the same worker still succeeds
            ServeResult followUp = client.run(script, LinaInput.json("[{\"id\":7,\"ok\":true,\"v\":21}]"));
            assertEquals("[{\"id\":7,\"doubled\":42}]", followUp.text());
        }
    }

    @Test
    void streamUsesTheAdvertisedFrameLimitInBothDirections() {
        try (LinaServeClient client = LinaServeClient.builder().binary(binary())
                .args("--max-message-bytes", "512").start();
                ServeScript script = client.compile("payload")) {
            assertFalse(script.requestsStreaming());
            String json = "\"" + "🍐".repeat(9000) + "\"";
            var out = new ByteArrayOutputStream();
            client.runStream(script, Map.of(), new ByteArrayInputStream(json.getBytes(StandardCharsets.UTF_8)),
                    "application/json", out, ServeRunOptions.defaults());
            assertEquals(json, out.toString(StandardCharsets.UTF_8).trim());
        }
    }

    @Test
    @Timeout(10)
    void sourceFailureWakesReaderWithoutAWatchdog() {
        try (LinaServeClient client = LinaServeClient.builder().binary(binary()).requestTimeout(Duration.ZERO).start();
                ServeScript script = client.compile(DOUBLE)) {
            IOException problem = new IOException("source read failure");
            InputStream bad = new InputStream() {
                @Override public int read() throws IOException { throw problem; }
            };
            var error = assertThrows(LinaServeWorkerException.class, () -> client.runStream(script, Map.of(),
                    bad, "application/json", OutputStream.nullOutputStream(), ServeRunOptions.defaults()));
            assertFalse(error.timedOut());
            assertEquals(problem, error.getCause());
            assertFalse(client.isAlive());
        }
    }

    @Test
    void aFailedOutputDiscardsTheWorker() {
        try (LinaServeClient client = start(); ServeScript script = client.compile(DOUBLE)) {
            var broken = new OutputStream() {
                @Override public void write(int b) { throw new IllegalStateException("closed destination"); }
            };
            var error = assertThrows(LinaServeWorkerException.class, () -> client.runStream(script, Map.of(),
                    new ByteArrayInputStream("[1]".getBytes(StandardCharsets.UTF_8)), "application/json",
                    broken, ServeRunOptions.defaults()));
            assertEquals("closed destination", error.getCause().getMessage());
            assertFalse(client.isAlive());
        }
    }

    @Test
    void aDeadWorkerIsReported() throws Exception {
        try (LinaServeClient client = start()) {
            client.process().destroyForcibly().waitFor();
            assertFalse(client.isAlive());
            LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                    () -> client.compile(DOUBLE));
            assertNull(error.getCause());
        }
    }
}
