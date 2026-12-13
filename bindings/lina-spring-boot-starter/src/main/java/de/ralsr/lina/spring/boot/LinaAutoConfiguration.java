package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaRunOptions;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.springframework.beans.factory.ObjectProvider;
import org.springframework.boot.autoconfigure.AutoConfiguration;
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnMissingBean;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.context.annotation.Bean;
import org.springframework.core.io.ResourceLoader;
import org.springframework.util.ResourceUtils;

/**
 * A {@link LinaEngine}, the {@link LinaRunOptions} every run uses, and
 * {@link LinaScripts}, all from {@code lina.*}. Each backs off when the
 * application defines its own bean of the type.
 */
@AutoConfiguration
@ConditionalOnClass(LinaEngine.class)
@EnableConfigurationProperties(LinaProperties.class)
public class LinaAutoConfiguration {

    @Bean(destroyMethod = "close")
    @ConditionalOnMissingBean
    public LinaEngine linaEngine(LinaProperties properties, ResourceLoader resourceLoader) {
        LinaEngine.Builder builder = LinaEngine.builder()
                .moduleRoots(modulePaths(properties.getModulePaths(), resourceLoader));
        List<String> prefixes = classpathPrefixes(properties.getModulePaths());
        if (!prefixes.isEmpty()) {
            ClassLoader loader = resourceLoader.getClassLoader() != null
                    ? resourceLoader.getClassLoader()
                    : LinaAutoConfiguration.class.getClassLoader();
            builder.moduleResolver(LinaModuleResolver.classpath(loader, prefixes.toArray(String[]::new)));
        }
        if (properties.getBackend() != null) {
            builder.backend(properties.getBackend());
        }
        return builder.build();
    }

    @Bean
    @ConditionalOnMissingBean
    public LinaRunOptions linaRunOptions(LinaProperties properties) {
        LinaProperties.Limits limits = properties.getLimits();
        LinaLimits.Builder lb = LinaLimits.builder();
        if (limits.getMaxCallDepth() != null) {
            lb.maxCallDepth(limits.getMaxCallDepth());
        }
        if (limits.getMaxSteps() != null) {
            lb.maxSteps(limits.getMaxSteps());
        }
        if (limits.getMaxStringBytes() != null) {
            lb.maxStringBytes(limits.getMaxStringBytes().toBytes());
        }
        if (limits.getMaxCollectionLen() != null) {
            lb.maxCollectionLen(limits.getMaxCollectionLen());
        }
        if (limits.getMaxOutputBytes() != null) {
            lb.maxOutputBytes(limits.getMaxOutputBytes().toBytes());
        }
        if (limits.getMaxJsonDepth() != null) {
            lb.maxJsonDepth(limits.getMaxJsonDepth());
        }
        if (limits.getMaxMemoryBytes() != null) {
            lb.maxMemoryBytes(limits.getMaxMemoryBytes().toBytes());
        }
        lb.timeout(limits.getTimeout());
        LinaRunOptions.Builder options = LinaRunOptions.builder().limits(lb.build());
        String zone = properties.getTimeZone();
        if (zone != null && !zone.isBlank()) {
            if (zone.trim().equalsIgnoreCase("system")) {
                options.systemTimeZone();
            } else {
                options.timeZone(zone.trim());
            }
        }
        return options.build();
    }

    @Bean(destroyMethod = "close")
    @ConditionalOnMissingBean
    public LinaScripts linaScripts(LinaEngine engine, LinaRunOptions options, ResourceLoader resourceLoader,
            ObjectProvider<LinaScriptsListener> listeners) {
        return new LinaScripts(engine, options, resourceLoader, listeners.orderedStream().toList());
    }

    /** The {@code classpath:} locations, as class path prefixes; they are resolved inside jars too. */
    static List<String> classpathPrefixes(List<String> locations) {
        List<String> prefixes = new ArrayList<>();
        for (String location : locations) {
            String trimmed = location.trim();
            if (trimmed.startsWith(ResourceUtils.CLASSPATH_URL_PREFIX)) {
                prefixes.add(trimmed.substring(ResourceUtils.CLASSPATH_URL_PREFIX.length()));
            }
        }
        return prefixes;
    }

    /**
     * Plain paths as they are; {@code file:} and other resource locations as
     * their directory. {@code classpath:} locations are left to the class
     * path resolver ({@link #classpathPrefixes}).
     */
    static List<Path> modulePaths(List<String> locations, ResourceLoader resourceLoader) {
        List<Path> paths = new ArrayList<>();
        for (String location : locations) {
            String trimmed = location.trim();
            if (trimmed.isEmpty() || trimmed.startsWith(ResourceUtils.CLASSPATH_URL_PREFIX)) {
                continue;
            }
            if (!ResourceUtils.isUrl(trimmed)) {
                paths.add(Path.of(trimmed));
                continue;
            }
            try {
                paths.add(resourceLoader.getResource(trimmed).getFile().toPath());
            } catch (IOException e) {
                throw new UncheckedIOException("lina.module-paths: " + trimmed
                        + " is not a directory on the file system (modules inside a jar cannot be imported)", e);
            }
        }
        return paths;
    }
}
