package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaEngine;
import io.micrometer.core.instrument.MeterRegistry;
import org.springframework.boot.autoconfigure.AutoConfiguration;
import org.springframework.boot.autoconfigure.condition.ConditionalOnBean;
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnMissingBean;
import org.springframework.context.annotation.Bean;

/** {@link LinaMetrics} for {@link LinaScripts} when the application has a {@link MeterRegistry}. */
@AutoConfiguration(before = LinaAutoConfiguration.class, afterName = {
        "org.springframework.boot.micrometer.metrics.autoconfigure.MetricsAutoConfiguration",
        "org.springframework.boot.micrometer.metrics.autoconfigure.CompositeMeterRegistryAutoConfiguration" })
@ConditionalOnClass({ LinaEngine.class, MeterRegistry.class })
@ConditionalOnBean(MeterRegistry.class)
public class LinaMetricsAutoConfiguration {

    @Bean
    @ConditionalOnMissingBean
    public LinaMetrics linaMetrics(MeterRegistry registry) {
        return new LinaMetrics(registry);
    }
}
