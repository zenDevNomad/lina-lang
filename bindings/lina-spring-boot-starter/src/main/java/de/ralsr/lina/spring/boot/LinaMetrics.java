package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaException;
import io.micrometer.core.instrument.Counter;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Timer;
import java.time.Duration;
import java.util.Objects;

/**
 * Records the runs and compile errors of {@link LinaScripts} in Micrometer:
 *
 * <ul>
 *   <li>{@value #RUNS}, a timer tagged {@code script} (the location) and
 *       {@code outcome}: {@code success}, the Lina error code such as
 *       {@code LR010}, or {@code error} for any other exception;</li>
 *   <li>{@value #COMPILE_ERRORS}, a counter tagged {@code script} and
 *       {@code code}.</li>
 * </ul>
 */
public class LinaMetrics implements LinaScriptsListener {
    /** The run timer. */
    public static final String RUNS = "lina.script.runs";
    /** The compile error counter. */
    public static final String COMPILE_ERRORS = "lina.script.compile.errors";

    private final MeterRegistry registry;

    public LinaMetrics(MeterRegistry registry) {
        this.registry = Objects.requireNonNull(registry, "registry");
    }

    @Override
    public void compileFailed(String script, LinaException error) {
        Counter.builder(COMPILE_ERRORS)
                .description("Lina scripts that failed to compile")
                .tag("script", script)
                .tag("code", error.code())
                .register(registry)
                .increment();
    }

    @Override
    public void ran(String script, Duration duration, RuntimeException error) {
        Timer.builder(RUNS)
                .description("Runs of Lina scripts")
                .tag("script", script)
                .tag("outcome", outcome(error))
                .register(registry)
                .record(duration);
    }

    private static String outcome(RuntimeException error) {
        if (error == null) {
            return "success";
        }
        return error instanceof LinaException lina && lina.code() != null ? lina.code() : "error";
    }
}
