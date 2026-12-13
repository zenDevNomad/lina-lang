package de.ralsr.lina.quarkus;

import de.ralsr.lina.Backend;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.LinaRunOptions;
import io.quarkus.arc.DefaultBean;
import io.quarkus.arc.Unremovable;
import jakarta.enterprise.inject.Disposes;
import jakarta.enterprise.inject.Produces;
import jakarta.inject.Singleton;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Produces the {@link LinaEngine} and the {@link LinaRunOptions} of the
 * application from {@code quarkus.lina.*}. Both are default beans: an
 * application that produces its own replaces them.
 */
@Singleton
public class LinaEngineProducer {
    static final String CLASSPATH = "classpath:";

    @Produces
    @Singleton
    @DefaultBean
    @Unremovable
    LinaEngine linaEngine(LinaRuntimeConfig config, LinaFixedConfig fixed) {
        List<Path> roots = new ArrayList<>();
        List<String> prefixes = new ArrayList<>();
        for (String root : config.moduleRoots().orElse(List.of())) {
            String trimmed = root.trim();
            if (trimmed.startsWith(CLASSPATH)) {
                prefixes.add(trimmed.substring(CLASSPATH.length()));
            } else if (!trimmed.isEmpty()) {
                roots.add(Path.of(trimmed));
            }
        }
        LinaEngine.Builder builder = LinaEngine.builder()
                .moduleRoots(roots)
                .backend(backend(fixed.backend()));
        if (!prefixes.isEmpty()) {
            ClassLoader loader = Thread.currentThread().getContextClassLoader();
            builder.moduleResolver(LinaModuleResolver.classpath(
                    loader == null ? LinaEngineProducer.class.getClassLoader() : loader,
                    prefixes.toArray(String[]::new)));
        }
        return builder.build();
    }

    void closeEngine(@Disposes LinaEngine engine) {
        engine.close();
    }

    /**
     * The limits, time zone and explicit script properties under {@code quarkus.lina.*}.
     */
    @Produces
    @Singleton
    @DefaultBean
    @Unremovable
    LinaRunOptions linaRunOptions(LinaRuntimeConfig config) {
        LinaLimits.Builder limits = LinaLimits.builder();
        config.maxCallDepth().ifPresent(limits::maxCallDepth);
        config.maxSteps().ifPresent(limits::maxSteps);
        config.maxStringBytes().ifPresent(limits::maxStringBytes);
        config.maxCollectionLen().ifPresent(limits::maxCollectionLen);
        config.maxOutputBytes().ifPresent(limits::maxOutputBytes);
        config.maxJsonDepth().ifPresent(limits::maxJsonDepth);
        config.maxMemoryBytes().ifPresent(limits::maxMemoryBytes);
        config.timeout().ifPresent(limits::timeout);
        LinaRunOptions.Builder options = LinaRunOptions.builder().limits(limits.build())
                .properties(config.properties());
        config.timeZone().map(String::trim).ifPresent(zone -> {
            if (zone.equalsIgnoreCase("system")) {
                options.systemTimeZone();
            } else {
                options.timeZone(zone);
            }
        });
        return options.build();
    }

    static Backend backend(String name) {
        for (Backend backend : Backend.values()) {
            if (backend.id().equalsIgnoreCase(name.trim())) {
                return backend;
            }
        }
        throw new IllegalArgumentException("quarkus.lina.backend: unknown backend " + name + "; use ffm or wasm");
    }
}
