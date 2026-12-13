package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaRunOptions;
import org.springframework.boot.autoconfigure.AutoConfiguration;
import org.springframework.boot.autoconfigure.condition.ConditionalOnBean;
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnMissingBean;
import org.springframework.boot.health.autoconfigure.contributor.ConditionalOnEnabledHealthIndicator;
import org.springframework.boot.health.contributor.HealthIndicator;
import org.springframework.context.annotation.Bean;

/**
 * The {@code lina} health indicator, when Spring Boot's health support is on
 * the class path; {@code management.health.lina.enabled=false} turns it off.
 */
@AutoConfiguration(after = LinaAutoConfiguration.class)
@ConditionalOnClass({ LinaEngine.class, HealthIndicator.class, ConditionalOnEnabledHealthIndicator.class })
@ConditionalOnBean({ LinaEngine.class, LinaRunOptions.class })
@ConditionalOnEnabledHealthIndicator("lina")
public class LinaHealthAutoConfiguration {

    @Bean
    @ConditionalOnMissingBean(name = "linaHealthIndicator")
    public LinaHealthIndicator linaHealthIndicator(LinaEngine engine, LinaRunOptions options) {
        return new LinaHealthIndicator(engine, options);
    }
}
