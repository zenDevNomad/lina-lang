package de.ralsr.lina.serve;

import static de.ralsr.lina.serve.ServeTestSupport.BROKEN;
import static de.ralsr.lina.serve.ServeTestSupport.DOUBLE;
import static de.ralsr.lina.serve.ServeTestSupport.SPIN;
import static de.ralsr.lina.serve.ServeTestSupport.binary;
import static de.ralsr.lina.serve.ServeTestSupport.compact;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.LinaInput;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

@Timeout(120)
class LinaServePoolTest {
    private static LinaServePool.Builder pool(int size) {
        return LinaServePool.builder()
                .binary(binary())
                .size(size)
                .requestTimeout(Duration.ofSeconds(20))
                .restartBackoff(Duration.ofMillis(10), Duration.ofMillis(200));
    }

    private static String doubled(ServeResult result) {
        return compact(result.text());
    }

    @Test
    void compilesAndRuns() {
        try (LinaServePool pool = pool(2).build()) {
            assertEquals(2, pool.size());
            ServeScript script = pool.compile(DOUBLE, "double.lina");
            assertEquals("[2,4]", doubled(pool.run(script, LinaInput.json("[1, 2]"))));
            assertEquals("[6]", doubled(pool.run(DOUBLE, Map.of("payload", LinaInput.json("[3]")),
                    ServeRunOptions.defaults())));
        }
    }

    @Test
    void scriptErrorsCarryTheirCode() {
        try (LinaServePool pool = pool(1).build()) {
            LinaServeException error = assertThrows(LinaServeException.class, () -> pool.compile(BROKEN));
            assertTrue(error.code().startsWith("LP"), error.code());
            assertEquals(0, pool.restarts());
        }
    }

    @Test
    void runsConcurrentlyAcrossWorkers() throws Exception {
        int threads = 8;
        int runs = 40;
        try (LinaServePool pool = pool(4).build()) {
            ServeScript script = pool.compile(DOUBLE);
            ExecutorService executor = Executors.newFixedThreadPool(threads);
            CountDownLatch start = new CountDownLatch(1);
            List<Future<Void>> futures = new ArrayList<>();
            for (int t = 0; t < threads; t++) {
                int thread = t;
                futures.add(executor.submit(() -> {
                    start.await();
                    for (int i = 0; i < runs; i++) {
                        int value = thread * 1000 + i;
                        assertEquals("[" + (2 * value) + "]",
                                doubled(pool.run(script, LinaInput.json("[" + value + "]"))));
                    }
                    return null;
                }));
            }
            start.countDown();
            for (Future<Void> future : futures) {
                future.get(60, TimeUnit.SECONDS);
            }
            executor.shutdown();
            assertEquals(0, pool.restarts());
            Set<Long> pids = new HashSet<>();
            pool.processes().forEach(process -> pids.add(process.pid()));
            assertEquals(4, pids.size());
        }
    }

    @Test
    void singlePassPayloadIsNeverRetriedAndTheNextRunGetsANewWorker() {
        try (LinaServePool pool = pool(1).build(); ServeScript script = pool.compile(DOUBLE)) {
            var source = new InputStream() {
                int reads;
                @Override public int read() throws IOException {
                    reads++;
                    throw new IOException("disconnected source");
                }
            };
            var error = assertThrows(LinaServeWorkerException.class, () -> pool.runStream(script, Map.of(),
                    source, "application/json", OutputStream.nullOutputStream(), ServeRunOptions.defaults()));
            assertFalse(error.timedOut());
            assertEquals(1, source.reads);
            assertEquals("[4]", doubled(pool.run(script, LinaInput.json("[2]"))));
            assertEquals(1, pool.restarts());
        }
    }

    @Test
    void replacesAKilledWorkerTransparently() throws Exception {
        try (LinaServePool pool = pool(2).build()) {
            ServeScript script = pool.compile(DOUBLE);
            assertEquals("[2]", doubled(pool.run(script, LinaInput.json("[1]"))));
            List<Process> before = pool.processes();
            for (Process process : before) {
                process.destroyForcibly().waitFor();
            }
            // The same script object runs on the new workers, compiled again from its source.
            for (int i = 0; i < 4; i++) {
                assertEquals("[4]", doubled(pool.run(script, LinaInput.json("[2]"))));
            }
            assertTrue(pool.restarts() >= 1, "restarts: " + pool.restarts());
            for (Process process : pool.processes()) {
                if (process != null) {
                    assertFalse(before.contains(process));
                }
            }
        }
    }

    @Test
    void retriesARunWhoseWorkerDiesMidRequest() throws Exception {
        try (LinaServePool pool = pool(1).requestTimeout(Duration.ofSeconds(30)).build()) {
            ServeScript script = pool.compile(DOUBLE);
            ServeScript spin = pool.compile(SPIN);
            Process process = pool.processes().get(0);
            Thread killer = new Thread(() -> {
                try {
                    Thread.sleep(300);
                } catch (InterruptedException e) {
                    return;
                }
                process.destroyForcibly();
            });
            killer.start();
            // The killed run is retried once on a new worker, which a Lina timeout then stops.
            LinaServeException error = assertThrows(LinaServeException.class, () -> pool.run(spin, Map.of(),
                    ServeRunOptions.builder().timeout(Duration.ofMillis(1500)).build()));
            assertTrue(error.isLimitOrCancellation(), error.code());
            killer.join();
            assertEquals(1, pool.restarts());
            assertEquals("[2]", doubled(pool.run(script, LinaInput.json("[1]"))));
        }
    }

    @Test
    void aTimedOutRequestKillsAndReplacesTheWorker() throws Exception {
        try (LinaServePool pool = pool(1).requestTimeout(Duration.ofMillis(400)).build()) {
            ServeScript script = pool.compile(DOUBLE);
            ServeScript spin = pool.compile(SPIN);
            Process first = pool.processes().get(0);
            LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                    () -> pool.run(spin, Map.of()));
            assertTrue(error.timedOut());
            assertTrue(first.waitFor(5, TimeUnit.SECONDS));
            assertEquals("[2]", doubled(pool.run(script, LinaInput.json("[1]"))));
            assertEquals(1, pool.restarts());
        }
    }

    @Test
    void waitsForAFreeWorkerOnlyUpToTheBorrowTimeout() throws Exception {
        try (LinaServePool pool = pool(1).borrowTimeout(Duration.ofMillis(200)).build()) {
            ServeScript spin = pool.compile(SPIN);
            Thread busy = new Thread(() -> {
                try {
                    pool.run(spin, Map.of(), ServeRunOptions.builder().timeout(Duration.ofSeconds(2)).build());
                } catch (LinaServeException expected) {
                    // Stopped by the Lina timeout.
                }
            });
            busy.start();
            Thread.sleep(300);
            LinaServeWorkerException error = assertThrows(LinaServeWorkerException.class,
                    () -> pool.run(DOUBLE, Map.of("payload", LinaInput.json("[1]")), ServeRunOptions.defaults()));
            assertTrue(error.timedOut());
            busy.join();
            assertEquals(0, pool.restarts());
        }
    }

    @Test
    void releasedScriptsAreDroppedFromWorkers() {
        try (LinaServePool pool = pool(1).build()) {
            ServeScript script = pool.compile(DOUBLE);
            script.close();
            assertThrows(IllegalStateException.class, () -> pool.run(script, LinaInput.json("[1]")));
            ServeScript other = pool.compile(DOUBLE);
            assertEquals("[2]", doubled(pool.run(other, LinaInput.json("[1]"))));
        }
    }

    @Test
    void closeStopsEveryWorker() throws Exception {
        LinaServePool pool = pool(3).build();
        ServeScript script = pool.compile(DOUBLE);
        pool.run(script, LinaInput.json("[1]"));
        List<Process> processes = pool.processes();
        pool.close();
        for (Process process : processes) {
            assertTrue(process.waitFor(5, TimeUnit.SECONDS));
            assertEquals(0, process.exitValue());
        }
        assertThrows(IllegalStateException.class, () -> pool.run(script, LinaInput.json("[1]")));
        assertThrows(IllegalStateException.class, () -> pool.compile(DOUBLE));
        pool.close();
    }

    @Test
    void closeKillsBusyWorkersAfterTheCloseTimeout() throws Exception {
        LinaServePool pool = pool(1).closeTimeout(Duration.ofMillis(200)).build();
        ServeScript spin = pool.compile(SPIN);
        Process process = pool.processes().get(0);
        Thread busy = new Thread(() -> {
            try {
                pool.run(spin, Map.of());
            } catch (RuntimeException expected) {
                // The worker is killed under the request.
            }
        });
        busy.start();
        Thread.sleep(300);
        pool.close();
        assertTrue(process.waitFor(5, TimeUnit.SECONDS));
        busy.join(10_000);
        assertFalse(busy.isAlive());
    }
}
