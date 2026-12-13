package de.ralsr.lina.spring.boot;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.SpringBootConfiguration;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.boot.health.actuate.endpoint.HealthEndpoint;
import org.springframework.boot.health.actuate.endpoint.IndicatedHealthDescriptor;
import org.springframework.boot.health.contributor.Status;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.context.annotation.Bean;

/** The starter in a whole application with Actuator: health endpoint and metrics. */
@SpringBootTest(properties = {
        "lina.limits.max-call-depth=100",
        "lina.limits.timeout=5s",
        "management.endpoint.health.show-details=always" })
class LinaApplicationTest {

    @SpringBootConfiguration
    @EnableAutoConfiguration
    static class App {
        @Bean
        SimpleMeterRegistry meterRegistry() {
            return new SimpleMeterRegistry();
        }
    }

    @Autowired
    LinaScripts scripts;

    @Autowired
    HealthEndpoint healthEndpoint;

    @Autowired
    MeterRegistry registry;

    @Test
    void healthEndpointReportsLina() {
        var lina = (IndicatedHealthDescriptor) healthEndpoint.healthForPath("lina");
        assertThat(lina.getStatus()).isEqualTo(Status.UP);
        assertThat(lina.getDetails()).containsEntry("backend", "ffm").containsKey("version");
        assertThat(healthEndpoint.health().getStatus()).isEqualTo(Status.UP);
    }

    @Test
    void runsAreTimedByOutcome() {
        assertThat(scripts.run("classpath:transforms/order.lina",
                LinaInput.json("{\"items\": [{\"price\": 1}, {\"price\": 2.5}]}")).text()).contains("3.5");
        assertThatThrownBy(() -> scripts.run("classpath:transforms/runaway.lina", Map.of()))
                .isInstanceOfSatisfying(LinaException.class, e -> assertThat(e.code()).isEqualTo("LR010"));

        assertThat(registry.get(LinaMetrics.RUNS).tags("script", "classpath:transforms/order.lina",
                "outcome", "success").timer().count()).isEqualTo(1);
        assertThat(registry.get(LinaMetrics.RUNS).tags("script", "classpath:transforms/runaway.lina",
                "outcome", "LR010").timer().count()).isEqualTo(1);
    }
}
