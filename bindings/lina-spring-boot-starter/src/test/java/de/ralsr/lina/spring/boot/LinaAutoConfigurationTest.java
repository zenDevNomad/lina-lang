package de.ralsr.lina.spring.boot;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import de.ralsr.lina.Backend;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.boot.autoconfigure.AutoConfigurations;
import org.springframework.boot.health.contributor.Health;
import org.springframework.boot.health.contributor.HealthIndicator;
import org.springframework.boot.health.contributor.Status;
import org.springframework.boot.test.context.FilteredClassLoader;
import org.springframework.boot.test.context.runner.ApplicationContextRunner;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;

class LinaAutoConfigurationTest {
    private static final String RUNAWAY = "%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)";

    private final ApplicationContextRunner runner = new ApplicationContextRunner().withConfiguration(
            AutoConfigurations.of(LinaAutoConfiguration.class, LinaMetricsAutoConfiguration.class,
                    LinaHealthAutoConfiguration.class));

    @TempDir
    Path modules;

    @Test
    void definesTheBeansWithLinaDefaults() {
        runner.run(context -> {
            assertThat(context).hasSingleBean(LinaEngine.class).hasSingleBean(LinaRunOptions.class)
                    .hasSingleBean(LinaScripts.class).hasSingleBean(LinaHealthIndicator.class)
                    .doesNotHaveBean(LinaMetrics.class);
            assertThat(context.getBean(LinaEngine.class).backend()).isEqualTo(Backend.FFM);
            LinaRunOptions options = context.getBean(LinaRunOptions.class);
            assertThat(options.limits()).isEqualTo(LinaLimits.defaults());
            assertThat(options.timeZone()).isNull();
        });
    }

    @Test
    void propertiesReachTheRunOptions() {
        runner.withPropertyValues("lina.limits.max-call-depth=100", "lina.limits.max-steps=5000",
                "lina.limits.max-string-bytes=1KB", "lina.limits.max-collection-len=50",
                "lina.limits.max-output-bytes=2KB", "lina.limits.max-json-depth=64", "lina.limits.max-memory-bytes=1MB",
                "lina.limits.timeout=2s", "lina.time-zone=Asia/Kolkata").run(context -> {
                    LinaRunOptions options = context.getBean(LinaRunOptions.class);
                    assertThat(options.limits()).isEqualTo(
                            new LinaLimits(100, 5000, 1024, 50, 2048, 64, 1 << 20, Duration.ofSeconds(2)));
                    assertThat(options.timeZone()).isEqualTo("Asia/Kolkata");
                });
    }

    @Test
    void plainNumberIsBytes() {
        runner.withPropertyValues("lina.limits.max-string-bytes=4096").run(context ->
                assertThat(context.getBean(LinaRunOptions.class).limits().maxStringBytes()).isEqualTo(4096));
    }

    @Test
    void memoryLimitAppliesWhenCompilingACachedScript() {
        runner.withPropertyValues("lina.limits.max-memory-bytes=1").run(context ->
                assertThatThrownBy(() -> context.getBean(LinaScripts.class).script("classpath:transforms/runaway.lina"))
                        .isInstanceOfSatisfying(LinaException.class, e -> assertThat(e.code()).isEqualTo("LR010")));
    }

    @Test
    void callDepthLimitIsEnforced() {
        runner.withPropertyValues("lina.limits.max-call-depth=100").run(context -> {
            LinaEngine engine = context.getBean(LinaEngine.class);
            LinaRunOptions options = context.getBean(LinaRunOptions.class);
            try (LinaScript script = engine.compile(RUNAWAY)) {
                assertThatThrownBy(() -> script.run(Map.of(), options)).isInstanceOfSatisfying(
                        LinaException.class, e -> assertThat(e.code()).isEqualTo("LR010"));
            }
            assertThatThrownBy(() -> context.getBean(LinaScripts.class).run("classpath:transforms/runaway.lina",
                    Map.of())).isInstanceOfSatisfying(LinaException.class,
                            e -> assertThat(e.code()).isEqualTo("LR010"));
        });
    }

    @Test
    void timeZoneReachesNow() {
        String script = "%lina 0.1\noutput application/json\n---\nnow() as String {format: \"xxx\"}";
        runner.withPropertyValues("lina.time-zone=Asia/Kolkata").run(context ->
                assertThat(run(context.getBean(LinaEngine.class), script, context.getBean(LinaRunOptions.class)))
                        .isEqualTo("\"+05:30\""));
        runner.run(context ->
                assertThat(run(context.getBean(LinaEngine.class), script, context.getBean(LinaRunOptions.class)))
                        .isEqualTo("\"+00:00\""));
    }

    @Test
    void modulePathsArePlainPathsOrFileLocations() throws IOException {
        Files.createDirectories(modules.resolve("lib"));
        Files.writeString(modules.resolve("lib/Fees.lina"), "%lina 0.1\nexport var fee = (x) -> x * 2");
        String script = "%lina 0.1\nimport fee from lib::Fees\n---\nfee(21)";
        for (String location : new String[] { modules.toString(), modules.toUri().toString() }) {
            runner.withPropertyValues("lina.module-paths=" + location).run(context ->
                    assertThat(run(context.getBean(LinaEngine.class), script, LinaRunOptions.defaults()))
                            .isEqualTo("42"));
        }
        runner.run(context -> assertThatThrownBy(() -> context.getBean(LinaEngine.class).compile(script))
                .isInstanceOf(LinaException.class));
    }

    @Test
    void classpathModulePathsResolveThroughTheClassPath() {
        String script = "%lina 0.1\nimport fee from lib::Fees\n---\nfee(14)";
        runner.withPropertyValues("lina.module-paths=classpath:modules").run(context ->
                assertThat(run(context.getBean(LinaEngine.class), script, LinaRunOptions.defaults()))
                        .isEqualTo("42"));
    }

    @Test
    void propNeedsAnImport() {
        String script = "%lina 0.1\nimport prop from lina::Runtime\noutput application/json\n---\n"
                + "prop('missing') default 'none'";
        runner.run(context -> assertThatThrownBy(() -> run(context.getBean(LinaEngine.class), "%lina 0.1\n---\nprop('x')",
                LinaRunOptions.defaults())).isInstanceOfSatisfying(LinaException.class,
                        e -> assertThat(e.code()).isEqualTo("LR004")));
        runner.run(context ->
                assertThat(run(context.getBean(LinaEngine.class), script, LinaRunOptions.defaults()))
                        .isEqualTo("\"none\""));
    }

    @Test
    void backendProperty() {
        runner.withPropertyValues("lina.backend=ffm").run(context ->
                assertThat(context.getBean(LinaEngine.class).backend()).isEqualTo(Backend.FFM));
        // lina-java-wasm is not on the test class path.
        runner.withPropertyValues("lina.backend=wasm").run(context -> assertThat(context).getFailure()
                .rootCause().hasMessageContaining("lina-java-wasm"));
    }

    @Test
    void userEngineWins() {
        runner.withUserConfiguration(UserEngine.class).withPropertyValues("lina.module-paths=/does/not/matter")
                .run(context -> {
                    assertThat(context).hasSingleBean(LinaEngine.class);
                    assertThat(context.getBean(LinaEngine.class)).isSameAs(context.getBean("myEngine"));
                    assertThat(context.getBean(LinaScripts.class).run("classpath:transforms/order.lina",
                            LinaInput.json("{\"items\": [{\"price\": 1}, {\"price\": 2.5}]}")).text())
                            .contains("3.5");
                });
    }

    @Test
    void metricsRecordRunsAndCompileErrors() {
        runner.withBean(SimpleMeterRegistry.class).run(context -> {
            assertThat(context).hasSingleBean(LinaMetrics.class);
            LinaScripts scripts = context.getBean(LinaScripts.class);
            MeterRegistry registry = context.getBean(MeterRegistry.class);
            String order = "classpath:transforms/order.lina";
            scripts.run(order, LinaInput.json("{\"items\": [{\"price\": 1}]}"));
            scripts.run(order, LinaInput.json("{\"items\": [{\"price\": 2}]}"));
            assertThatThrownBy(() -> scripts.run(order, LinaInput.json("{\"items\": [{\"price\": \"x\"}]}")))
                    .isInstanceOf(LinaException.class);
            assertThatThrownBy(() -> scripts.script("classpath:transforms/broken.lina"))
                    .isInstanceOf(LinaException.class);

            assertThat(registry.get(LinaMetrics.RUNS).tags("script", order, "outcome", "success").timer().count())
                    .isEqualTo(2);
            assertThat(registry.get(LinaMetrics.RUNS).tag("script", order).timers()).hasSize(2);
            assertThat(registry.get(LinaMetrics.COMPILE_ERRORS).tag("script", "classpath:transforms/broken.lina")
                    .counter().count()).isEqualTo(1);
        });
    }

    @Test
    void scriptsAreCachedAndMissingOnesReported() {
        runner.run(context -> {
            LinaScripts scripts = context.getBean(LinaScripts.class);
            LinaScript first = scripts.script("classpath:transforms/order.lina");
            assertThat(scripts.script("classpath:transforms/order.lina")).isSameAs(first);
            scripts.evict("classpath:transforms/order.lina");
            assertThat(scripts.script("classpath:transforms/order.lina")).isNotSameAs(first);
            // Evicting does not close the script under a caller that holds it.
            assertThat(first.run(LinaInput.json("{\"items\": []}"), scripts.options()).bytes()).isNotEmpty();
            assertThatThrownBy(() -> scripts.script("classpath:transforms/none.lina"))
                    .isInstanceOf(IllegalArgumentException.class).hasMessageContaining("none.lina");
        });
    }

    @Test
    void healthIsUpWithVersionAndBackend() {
        runner.run(context -> {
            Health health = context.getBean(LinaHealthIndicator.class).health();
            assertThat(health.getStatus()).isEqualTo(Status.UP);
            assertThat(health.getDetails()).containsEntry("backend", "ffm").containsKey("version");
        });
    }

    @Test
    void healthIsDownWhenTheEngineFails() {
        LinaEngine closed = LinaEngine.builder().build();
        closed.close();
        Health health = new LinaHealthIndicator(closed, LinaRunOptions.defaults()).health();
        assertThat(health.getStatus()).isEqualTo(Status.DOWN);
        assertThat(health.getDetails()).containsEntry("backend", "ffm").containsKey("error");
    }

    @Test
    void optionalPartsBackOff() {
        runner.withPropertyValues("management.health.lina.enabled=false")
                .run(context -> assertThat(context).doesNotHaveBean(LinaHealthIndicator.class));
        runner.withClassLoader(new FilteredClassLoader(HealthIndicator.class))
                .run(context -> assertThat(context).hasSingleBean(LinaEngine.class)
                        .doesNotHaveBean(LinaHealthIndicator.class));
        runner.withBean(SimpleMeterRegistry.class).withClassLoader(new FilteredClassLoader(MeterRegistry.class))
                .run(context -> assertThat(context).doesNotHaveBean(LinaMetrics.class));
        runner.withClassLoader(new FilteredClassLoader(LinaEngine.class))
                .run(context -> assertThat(context).doesNotHaveBean(LinaScripts.class));
    }

    private static String run(LinaEngine engine, String source, LinaRunOptions options) {
        try (LinaScript script = engine.compile(source)) {
            return script.run(Map.of(), options).text().trim();
        }
    }

    @Configuration(proxyBeanMethods = false)
    static class UserEngine {
        @Bean(destroyMethod = "close")
        LinaEngine myEngine() {
            return LinaEngine.builder().build();
        }
    }
}
