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
    void aMissingBinaryFailsToStart() {
        LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                () -> LinaServeClient.builder().binary("/nonexistent/lina").start());
        assertFalse(error.timedOut());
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
