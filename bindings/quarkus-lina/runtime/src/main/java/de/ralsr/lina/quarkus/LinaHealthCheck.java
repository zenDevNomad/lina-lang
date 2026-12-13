package de.ralsr.lina.quarkus;

import de.ralsr.lina.Lina;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import jakarta.inject.Inject;
import jakarta.inject.Singleton;
import java.util.Map;
import org.eclipse.microprofile.health.HealthCheck;
import org.eclipse.microprofile.health.HealthCheckResponse;
import org.eclipse.microprofile.health.HealthCheckResponseBuilder;
import org.eclipse.microprofile.health.Readiness;

/**
 * A readiness check that compiles and runs {@code 1 + 1} on the engine: UP
 * with the Lina version and backend when the answer is 2, DOWN with the
 * error code otherwise. The extension adds it when the application has
 * {@code quarkus-smallrye-health}; {@code quarkus.lina.health.enabled=false}
 * leaves it out.
 */
@Readiness
@Singleton
public class LinaHealthCheck implements HealthCheck {
    static final String PROBE = "%lina 0.1\n---\n1 + 1";

    private final LinaEngine engine;
    private final LinaRunOptions options;

    @Inject
    public LinaHealthCheck(LinaEngine engine, LinaRunOptions options) {
        this.engine = engine;
        this.options = options;
    }

    @Override
    public HealthCheckResponse call() {
        HealthCheckResponseBuilder health = HealthCheckResponse.named("Lina")
                .withData("backend", engine.backend().id());
        try {
            health.withData("version", Lina.version());
            try (LinaScript script = engine.compile(PROBE, "health.lina", options.limits())) {
                String answer = script.run(Map.<String, LinaInput>of(), options).text().trim();
                return "2".equals(answer) ? health.up().build() : health.down().withData("answer", answer).build();
            }
        } catch (LinaException e) {
            return health.down().withData("code", e.code()).withData("error", e.getMessage()).build();
        } catch (RuntimeException | LinkageError e) {
            return health.down().withData("error", String.valueOf(e)).build();
        }
    }
}
