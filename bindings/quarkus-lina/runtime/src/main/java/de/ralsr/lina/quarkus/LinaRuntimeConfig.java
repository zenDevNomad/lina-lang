package de.ralsr.lina.quarkus;

import io.quarkus.runtime.annotations.ConfigPhase;
import io.quarkus.runtime.annotations.ConfigRoot;
import io.smallrye.config.ConfigMapping;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalLong;

/**
 * Run-time settings of the {@code lina} component and language. Unset limits
 * keep Lina's defaults.
 */
@ConfigMapping(prefix = "quarkus.lina")
@ConfigRoot(phase = ConfigPhase.RUN_TIME)
public interface LinaRuntimeConfig {

    /** Nested function calls a run may make, counting recursion (Lina's default: 10000). */
    OptionalLong maxCallDepth();

    /** Evaluation steps a run may take (default: unlimited). */
    OptionalLong maxSteps();

    /** The longest string a run may build, in bytes (default: 256 MiB). */
    OptionalLong maxStringBytes();

    /** The most items an array or object may hold (default: 10^8). */
    OptionalLong maxCollectionLen();

    /** The most bytes a run's output may have (default: unlimited). */
    OptionalLong maxOutputBytes();

    /** The deepest nesting of arrays and objects the JSON reader accepts (default: 1000). */
    OptionalLong maxJsonDepth();

    /** The most heap memory a run may hold, in bytes (default: unlimited). */
    OptionalLong maxMemoryBytes();

    /** Wall-clock time a run may take (default: no limit). */
    Optional<Duration> timeout();

    /** The time zone of {@code now()}: an IANA name, an offset, {@code UTC} or {@code system} (default: UTC). */
    Optional<String> timeZone();

    /** Properties available to prop(name) and props(). No application settings are shared by default. */
    Map<String, String> properties();

    /** Directories scripts may import modules from; nothing outside them can be read. */
    Optional<List<String>> moduleRoots();
}
