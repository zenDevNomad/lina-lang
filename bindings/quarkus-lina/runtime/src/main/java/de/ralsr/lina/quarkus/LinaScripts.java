package de.ralsr.lina.quarkus;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import io.quarkus.arc.Unremovable;
import jakarta.annotation.PreDestroy;
import jakarta.enterprise.inject.Instance;
import jakarta.inject.Inject;
import jakarta.inject.Singleton;
import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Supplier;

/**
 * Runs the application's scripts by class path location, such as
 * {@code transforms/order.lina} (a {@code classpath:} prefix is allowed).
 * Each script is loaded on first use, from the program the build compiled
 * when there is one, else compiled, and then shared; thread-safe.
 *
 * <pre>{@code
 * @Inject LinaScripts scripts;
 * LinaResult result = scripts.run("transforms/order.lina", LinaInput.json(body));
 * }</pre>
 *
 * Runs are reported to every {@link LinaScriptsListener} bean (with
 * Micrometer, the {@value LinaMetrics#RUNS} timer).
 */
@Singleton
@Unremovable
public class LinaScripts {
    private final LinaEngine engine;
    private final LinaRunOptions options;
    private final List<LinaScriptsListener> listeners;
    private final Map<String, LinaScript> cache = new ConcurrentHashMap<>();

    @Inject
    public LinaScripts(LinaEngine engine, LinaRunOptions options, Instance<LinaScriptsListener> listeners) {
        this(engine, options, listeners.stream().toList());
    }

    public LinaScripts(LinaEngine engine, LinaRunOptions options, List<LinaScriptsListener> listeners) {
        this.engine = Objects.requireNonNull(engine, "engine");
        this.options = Objects.requireNonNull(options, "options");
        this.listeners = List.copyOf(listeners);
    }

    /** The options every run uses. */
    public LinaRunOptions options() {
        return options;
    }

    /**
     * The script at {@code location}, loaded or compiled now if it is not
     * cached yet.
     *
     * @throws LinaException when the script does not compile; it is not cached
     * @throws IllegalArgumentException when there is no such resource
     */
    public LinaScript script(String location) {
        String name = nameOf(Objects.requireNonNull(location, "location"));
        LinaScript cached = cache.get(name);
        return cached != null ? cached : cache.computeIfAbsent(name, this::load);
    }

    /** Runs the script at {@code location} on a payload. */
    public LinaResult run(String location, LinaInput payload) {
        LinaScript script = script(location);
        return timed(nameOf(location), () -> script.run(payload, options));
    }

    /** Runs the script at {@code location} on named inputs ({@code payload}, {@code vars}, ...). */
    public LinaResult run(String location, Map<String, LinaInput> inputs) {
        LinaScript script = script(location);
        return timed(nameOf(location), () -> script.run(inputs, options));
    }

    /** Runs the script at {@code location} on Java objects and returns Java objects. */
    public Object evaluate(String location, Map<String, ?> inputs) {
        LinaScript script = script(location);
        return timed(nameOf(location), () -> script.evaluate(inputs, options));
    }

    /**
     * Drops a cached script, so the next use loads it again. Runs in
     * progress, and callers that took the script with {@link #script(String)},
     * keep it; it is freed once unreachable.
     */
    public void evict(String location) {
        cache.remove(nameOf(location));
    }

    @PreDestroy
    void close() {
        for (String name : List.copyOf(cache.keySet())) {
            LinaScript removed = cache.remove(name);
            if (removed != null) {
                removed.close();
            }
        }
    }

    private LinaScript load(String name) {
        ClassLoader loader = Thread.currentThread().getContextClassLoader();
        if (loader == null) {
            loader = LinaScripts.class.getClassLoader();
        }
        String source;
        try (InputStream in = loader.getResourceAsStream(name)) {
            if (in == null) {
                throw new IllegalArgumentException("no Lina script at classpath:" + name);
            }
            source = new String(in.readAllBytes(), StandardCharsets.UTF_8);
        } catch (IOException e) {
            throw new UncheckedIOException("cannot read the Lina script " + name, e);
        }
        try {
            return LinaPrograms.loadOrCompile(engine, source, name, options.limits());
        } catch (LinaException e) {
            for (LinaScriptsListener listener : listeners) {
                listener.compileFailed(name, e);
            }
            throw e;
        }
    }

    /** The resource name: without a {@code classpath:} prefix or a leading slash. */
    static String nameOf(String location) {
        String name = location.startsWith(LinaEngineProducer.CLASSPATH)
                ? location.substring(LinaEngineProducer.CLASSPATH.length())
                : location;
        while (name.startsWith("/")) {
            name = name.substring(1);
        }
        return name;
    }

    private <T> T timed(String name, Supplier<T> run) {
        if (listeners.isEmpty()) {
            return run.get();
        }
        long start = System.nanoTime();
        try {
            T result = run.get();
            report(name, start, null);
            return result;
        } catch (RuntimeException e) {
            report(name, start, e);
            throw e;
        }
    }

    private void report(String name, long start, RuntimeException error) {
        Duration duration = Duration.ofNanos(System.nanoTime() - start);
        for (LinaScriptsListener listener : listeners) {
            listener.ran(name, duration, error);
        }
    }
}
