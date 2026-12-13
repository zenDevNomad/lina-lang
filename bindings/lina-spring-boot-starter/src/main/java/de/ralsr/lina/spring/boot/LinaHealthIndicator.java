package de.ralsr.lina.spring.boot;

import de.ralsr.lina.Lina;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.util.Map;
import org.springframework.boot.health.contributor.Health;
import org.springframework.boot.health.contributor.HealthIndicator;

/**
 * Compiles and runs {@code 1 + 1} on the engine. UP with the Lina version and
 * backend when the answer is 2; DOWN with the error code otherwise.
 */
public class LinaHealthIndicator implements HealthIndicator {
    static final String PROBE = "%lina 0.1\n---\n1 + 1";

    private final LinaEngine engine;
    private final LinaRunOptions options;

    public LinaHealthIndicator(LinaEngine engine, LinaRunOptions options) {
        this.engine = engine;
        this.options = options;
    }

    @Override
    public Health health() {
        Health.Builder health = new Health.Builder().withDetail("backend", engine.backend().id());
        try {
            health.withDetail("version", Lina.version());
            try (LinaScript script = engine.compile(PROBE, "health.lina", options.limits())) {
                String answer = script.run(Map.<String, LinaInput>of(), options).text().trim();
                return "2".equals(answer) ? health.up().build()
                        : health.down().withDetail("answer", answer).build();
            }
        } catch (LinaException e) {
            return health.down().withDetail("code", e.code()).withDetail("error", e.getMessage()).build();
        } catch (RuntimeException | LinkageError e) {
            return health.down(e).build();
        }
    }
}
