package de.ralsr.lina.quarkus.deployment;

import io.quarkus.runtime.annotations.ConfigPhase;
import io.quarkus.runtime.annotations.ConfigRoot;
import io.smallrye.config.ConfigMapping;
import io.smallrye.config.WithDefault;
import java.util.List;
import java.util.Optional;

/** Build-time settings: which scripts are compiled while the application is built. */
@ConfigMapping(prefix = "quarkus.lina")
@ConfigRoot(phase = ConfigPhase.BUILD_TIME)
public interface LinaBuildTimeConfig {

    /** Compiling scripts at build time. */
    Validation validation();

    /** Lina's Micrometer metrics. */
    Metrics metrics();

    /** Lina's readiness check. */
    Health health();

    interface Metrics {
        /**
         * Whether runs of {@code LinaScripts} are recorded in Micrometer
         * ({@code lina.script.runs}, {@code lina.script.compile.errors}) when
         * the application has {@code quarkus-micrometer}.
         */
        @WithDefault("true")
        boolean enabled();
    }

    interface Health {
        /**
         * Whether a readiness check runs a probe script on the engine when
         * the application has {@code quarkus-smallrye-health}.
         */
        @WithDefault("true")
        boolean enabled();
    }

    interface Validation {
        /** Whether scripts in the application's resources are compiled at build time; errors fail the build. */
        @WithDefault("true")
        boolean enabled();

        /** Glob patterns, relative to the resource root, of the scripts to compile. */
        @WithDefault("**.lina")
        List<String> include();

        /** Glob patterns of scripts to skip. */
        Optional<List<String>> exclude();

        /**
         * Whether the compiled scripts are added to the application, so they
         * are loaded at start-up instead of compiled again.
         */
        @WithDefault("true")
        boolean precompile();
    }
}
