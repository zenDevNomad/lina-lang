package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Supplier;
import org.springframework.core.io.Resource;
import org.springframework.core.io.ResourceLoader;
import org.springframework.util.ResourceUtils;

/**
 * Compiles scripts from Spring resource locations such as
 * {@code classpath:transforms/order.lina}, caches them, and runs them with the
 * configured {@link LinaRunOptions}. Each script is compiled on first use and
 * then shared; thread-safe.
 *
 * <pre>{@code
 * LinaResult result = scripts.run("classpath:transforms/order.lina", LinaInput.json(body));
 * }</pre>
 *
 * Runs through this class are reported to every {@link LinaScriptsListener}
 * bean (with Micrometer, the {@code lina.script.runs} timer); a script taken
 * with {@link #script(String)} and run directly is not.
 */
public class LinaScripts implements AutoCloseable {
    private final LinaEngine engine;
    private final LinaRunOptions options;
    private final ResourceLoader resourceLoader;
    private final List<LinaScriptsListener> listeners;
    private final Map<String, LinaScript> cache = new ConcurrentHashMap<>();

    public LinaScripts(LinaEngine engine, LinaRunOptions options, ResourceLoader resourceLoader,
            List<LinaScriptsListener> listeners) {
        this.engine = Objects.requireNonNull(engine, "engine");
        this.options = Objects.requireNonNull(options, "options");
        this.resourceLoader = Objects.requireNonNull(resourceLoader, "resourceLoader");
        this.listeners = List.copyOf(listeners);
    }

    /** The options every run uses. */
    public LinaRunOptions options() {
        return options;
    }

    /**
     * The compiled script at {@code location}, compiled now if it is not
     * cached yet.
     *
     * @throws LinaException when the script does not compile; it is not cached
     * @throws IllegalArgumentException when there is no resource at the location
     */
    public LinaScript script(String location) {
        Objects.requireNonNull(location, "location");
        LinaScript cached = cache.get(location);
        return cached != null ? cached : cache.computeIfAbsent(location, this::compile);
    }

    /** Runs the script at {@code location} on a payload. */
    public LinaResult run(String location, LinaInput payload) {
        LinaScript script = script(location);
        return timed(location, () -> script.run(payload, options));
    }

    /** Runs the script at {@code location} on named inputs ({@code payload}, {@code vars}, ...). */
    public LinaResult run(String location, Map<String, LinaInput> inputs) {
        LinaScript script = script(location);
        return timed(location, () -> script.run(inputs, options));
    }

    /** Runs the script at {@code location} on Java objects and returns Java objects. */
    public Object evaluate(String location, Map<String, ?> inputs) {
        LinaScript script = script(location);
        return timed(location, () -> script.evaluate(inputs, options));
    }

    /**
     * Drops a cached script, so the next use compiles it again. Runs in
     * progress, and callers that took the script with {@link #script(String)},
     * keep it; it is freed once unreachable.
     */
    public void evict(String location) {
        cache.remove(location);
    }

    /** Closes every cached script; runs in progress finish first. */
    @Override
    public void close() {
        for (String location : List.copyOf(cache.keySet())) {
            LinaScript removed = cache.remove(location);
            if (removed != null) {
                removed.close();
            }
        }
    }

    private LinaScript compile(String location) {
        Resource resource = resourceLoader.getResource(location);
        if (!resource.exists()) {
            throw new IllegalArgumentException("no Lina script at " + location);
        }
        String source;
        try {
            source = resource.getContentAsString(StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read the Lina script " + location, e);
        }
        try {
            return engine.compile(source, nameOf(location), options.limits());
        } catch (LinaException e) {
            for (LinaScriptsListener listener : listeners) {
                listener.compileFailed(location, e);
            }
            throw e;
        }
    }

    /** The location without its scheme: the name errors show. */
    private static String nameOf(String location) {
        if (location.startsWith(ResourceLoader.CLASSPATH_URL_PREFIX)) {
            return location.substring(ResourceLoader.CLASSPATH_URL_PREFIX.length());
        }
        if (location.startsWith(ResourceUtils.FILE_URL_PREFIX)) {
            return location.substring(ResourceUtils.FILE_URL_PREFIX.length());
        }
        return location;
    }

    private <T> T timed(String location, Supplier<T> run) {
        if (listeners.isEmpty()) {
            return run.get();
        }
        long start = System.nanoTime();
        try {
            T result = run.get();
            report(location, start, null);
            return result;
        } catch (RuntimeException e) {
            report(location, start, e);
            throw e;
        }
    }

    private void report(String location, long start, RuntimeException error) {
        Duration duration = Duration.ofNanos(System.nanoTime() - start);
        for (LinaScriptsListener listener : listeners) {
            listener.ran(location, duration, error);
        }
    }
}
