package de.ralsr.lina.quarkus.deployment;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.quarkus.LinaHealthCheck;
import de.ralsr.lina.quarkus.LinaMetrics;
import de.ralsr.lina.quarkus.LinaScripts;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import io.quarkus.test.QuarkusExtensionTest;
import jakarta.enterprise.inject.Produces;
import jakarta.inject.Inject;
import jakarta.inject.Singleton;
import java.io.InputStream;
import java.util.Map;
import org.eclipse.microprofile.health.HealthCheckResponse;
import org.eclipse.microprofile.health.Readiness;
import org.jboss.shrinkwrap.api.asset.StringAsset;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.extension.RegisterExtension;

/** The engine, scripts, metrics and health check of quarkus-lina, without Camel. */
class QuarkusLinaTest {
    static final String DOUBLE = "%lina 0.1\n---\n{ doubled: payload.n * 2 }\n";

    @RegisterExtension
    static final QuarkusExtensionTest TEST = new QuarkusExtensionTest()
            .withApplicationRoot(jar -> jar
                    .addClass(Registry.class)
                    .addAsResource(new StringAsset(DOUBLE), "transforms/double.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)\n"),
                            "transforms/runaway.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nimport prop from lina::Runtime\noutput application/json\n---\n"
                            + "{ host: prop('app.host'), other: prop('app.private') }\n"), "transforms/config.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nexport var fee = (amount) -> amount / 50\n"), "lib/acme/Fees.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nimport * from acme::Fees\n---\nfee(payload.amount)\n"),
                            "transforms/fees.lina")
                    .addAsResource(new StringAsset("""
                            quarkus.lina.max-call-depth=42
                            quarkus.lina.module-roots=classpath:lib
                            quarkus.lina.validation.exclude=lib/**
                            app.host=quarkus.example
                            app.private=not-for-scripts
                            quarkus.lina.properties."app.host"=${app.host}
                            """), "application.properties"));

    /** A registry the composite registry of quarkus-micrometer picks up. */
    public static class Registry {
        @Produces
        @Singleton
        SimpleMeterRegistry simple() {
            return new SimpleMeterRegistry();
        }
    }

    @Inject
    LinaEngine engine;

    @Inject
    LinaRunOptions options;

    @Inject
    LinaScripts scripts;

    @Inject
    MeterRegistry registry;

    @Inject
    @Readiness
    LinaHealthCheck health;

    @Test
    void runsScriptsByLocation() {
        assertEquals("{\"doubled\":42}",
                scripts.run("transforms/double.lina", LinaInput.json("{\"n\": 21}")).text().replaceAll("\\s+", ""));
        assertEquals("{\"doubled\":4}", scripts.run("classpath:/transforms/double.lina", LinaInput.json("{\"n\": 2}"))
                .text().replaceAll("\\s+", ""));
        assertThrows(IllegalArgumentException.class, () -> scripts.script("transforms/missing.lina"));
    }

    @Test
    void evictingKeepsTheScriptOfCallersThatHoldIt() {
        de.ralsr.lina.LinaScript held = scripts.script("transforms/double.lina");
        scripts.evict("transforms/double.lina");
        assertEquals("{\"doubled\":42}",
                held.run(LinaInput.json("{\"n\": 21}"), options).text().replaceAll("\\s+", ""));
    }

    @Test
    void appliesTheConfiguredLimitsAndProperties() {
        assertEquals(42, options.limits().maxCallDepth());
        assertEquals(Map.of("app.host", "quarkus.example"), options.properties());
        LinaException error = assertThrows(LinaException.class,
                () -> scripts.run("transforms/runaway.lina", Map.of()));
        assertEquals("LR010", error.code());
        assertEquals("{\"host\":\"quarkus.example\",\"other\":null}",
                scripts.run("transforms/config.lina", Map.of()).text().replaceAll("\\s+", ""));
    }

    @Test
    void importsModulesFromTheClassPath() {
        assertEquals("2", scripts.run("transforms/fees.lina", LinaInput.json("{\"amount\": 100}")).text().strip());
    }

    @Test
    void recordsRunsInMicrometer() {
        scripts.run("transforms/double.lina", LinaInput.json("{\"n\": 1}"));
        assertThrows(LinaException.class, () -> scripts.run("transforms/runaway.lina", Map.of()));
        Timer success = registry.find(LinaMetrics.RUNS).tag("script", "transforms/double.lina")
                .tag("outcome", "success").timer();
        assertNotNull(success);
        assertTrue(success.count() >= 1);
        assertNotNull(registry.find(LinaMetrics.RUNS).tag("script", "transforms/runaway.lina")
                .tag("outcome", "LR010").timer());
    }

    @Test
    void isReady() {
        HealthCheckResponse response = health.call();
        assertEquals(HealthCheckResponse.Status.UP, response.getStatus());
        assertEquals("ffm", response.getData().orElseThrow().get("backend"));
    }

    @Test
    void precompilesTheScripts() throws Exception {
        try (InputStream in = Thread.currentThread().getContextClassLoader()
                .getResourceAsStream(LinaPrograms.resourceName(DOUBLE))) {
            assertNotNull(in, "the compiled program of transforms/double.lina");
        }
        assertEquals(engine.backend().id(), "ffm");
    }
}
