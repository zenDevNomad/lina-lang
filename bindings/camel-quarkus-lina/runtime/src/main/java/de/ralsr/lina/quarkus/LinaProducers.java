package de.ralsr.lina.quarkus;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.camel.LinaComponent;
import io.quarkus.arc.Unremovable;
import jakarta.enterprise.inject.Produces;
import jakarta.inject.Named;
import jakarta.inject.Singleton;

/**
 * Produces the {@code lina} component configured from {@code quarkus.lina.*},
 * on the application's {@link LinaEngine} (from {@code quarkus-lina}, which
 * applies the module roots and the backend). Camel finds
 * the component in the registry by name; the {@code lina} language uses the
 * same component's engine and limits.
 */
@Singleton
public class LinaProducers {

    @Produces
    @Singleton
    @Named("lina")
    @Unremovable
    LinaComponent linaComponent(LinaEngine engine, LinaRunOptions options, LinaRuntimeConfig config, LinaFixedConfig fixed) {
        LinaComponent component = new LinaComponent();
        component.setEngine(engine);
        component.setBackend(fixed.backend());
        component.setRunOptions(options);
        LinaLimits limits = options.limits();
        component.setMaxCallDepth(limits.maxCallDepth());
        component.setMaxSteps(limits.maxSteps());
        component.setMaxStringBytes(limits.maxStringBytes());
        component.setMaxCollectionLen(limits.maxCollectionLen());
        component.setMaxOutputBytes(limits.maxOutputBytes());
        component.setMaxJsonDepth(limits.maxJsonDepth());
        component.setMaxMemoryBytes(limits.maxMemoryBytes());
        component.setTimeout(limits.timeoutMillis());
        component.setTimeZone(options.timeZone());
        config.moduleRoots().ifPresent(roots -> component.setModuleRoots(String.join(",", roots)));
        return component;
    }
}
