package de.ralsr.lina;

import java.time.Instant;
import java.time.ZoneId;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/**
 * Options of a run: limits, the clock, the time zone, the random seed, a
 * logger, a cancellation, and the properties {@code lina::Runtime::prop(name)} answers.
 * Immutable; build once and reuse.
 *
 * <pre>{@code
 * LinaRunOptions options = LinaRunOptions.builder()
 *     .limits(LinaLimits.builder().maxCallDepth(500).build())
 *     .fixedClock(Instant.parse("2026-01-01T00:00:00Z"))
 *     .timeZone("Europe/Vienna")
 *     .build();
 * }</pre>
 */
public final class LinaRunOptions {
    private static final LinaRunOptions DEFAULTS = builder().build();

    private final LinaLimits limits;
    private final boolean untrusted;
    private final Instant fixedClock;
    private final String timeZone;
    private final Long randomSeed;
    private final LinaCancellation cancellation;
    private final LinaLogger logger;
    private final Map<String, String> properties;
    private final Function<String, String> propertyResolver;

    private LinaRunOptions(Builder builder) {
        this.limits = builder.limits;
        this.untrusted = builder.untrusted;
        this.fixedClock = builder.fixedClock;
        this.timeZone = builder.timeZone;
        this.randomSeed = builder.randomSeed;
        this.cancellation = builder.cancellation;
        this.logger = builder.logger;
        this.properties = Map.copyOf(builder.properties);
        this.propertyResolver = builder.propertyResolver;
    }

    /** Default limits, the system clock, UTC, and log output to {@link LinaLogger#system()}. */
    public static LinaRunOptions defaults() {
        return DEFAULTS;
    }

    /** Options with these limits and otherwise the defaults. */
    public static LinaRunOptions of(LinaLimits limits) {
        return builder().limits(limits).build();
    }

    public static Builder builder() {
        return new Builder();
    }

    public Builder toBuilder() {
        Builder builder = new Builder();
        builder.limits = limits;
        builder.untrusted = untrusted;
        builder.fixedClock = fixedClock;
        builder.timeZone = timeZone;
        builder.randomSeed = randomSeed;
        builder.cancellation = cancellation;
        builder.logger = logger;
        builder.properties.putAll(properties);
        builder.propertyResolver = propertyResolver;
        return builder;
    }

    /** Whether the script runs without host privileges. */
    public boolean untrusted() {
        return untrusted;
    }

    public LinaLimits limits() {
        return limits;
    }

    /** The value of {@code now()}, or null for the system clock. */
    public Instant fixedClock() {
        return fixedClock;
    }

    /** The zone of {@code now()}; null means UTC. */
    public String timeZone() {
        return timeZone;
    }

    public Long randomSeed() {
        return randomSeed;
    }

    public LinaCancellation cancellation() {
        return cancellation;
    }

    /** Where {@code log} output goes; null discards it. */
    public LinaLogger logger() {
        return logger;
    }

    /**
     * The properties {@code lina::Runtime::prop(name)} answers and
     * {@code lina::Runtime::props()} lists. Empty by default.
     */
    public Map<String, String> properties() {
        return properties;
    }

    /**
     * Asked for a property that {@link #properties()} does not have; null
     * when there is none.
     */
    public Function<String, String> propertyResolver() {
        return propertyResolver;
    }

    public static final class Builder {
        private LinaLimits limits = LinaLimits.defaults();
        private boolean untrusted;
        private Instant fixedClock;
        private String timeZone;
        private Long randomSeed;
        private LinaCancellation cancellation;
        private LinaLogger logger = LinaLogger.system();
        private final Map<String, String> properties = new LinkedHashMap<>();
        private Function<String, String> propertyResolver;

        private Builder() {}

        /** Denies scripts access to resources, execution, properties and the environment. */
        public Builder untrusted(boolean value) {
            this.untrusted = value;
            return this;
        }

        public Builder limits(LinaLimits value) {
            this.limits = Objects.requireNonNull(value, "limits");
            return this;
        }

        /** Fixes {@code now()} for the run; null for the system clock. */
        public Builder fixedClock(Instant value) {
            this.fixedClock = value;
            return this;
        }

        /**
         * An IANA zone ({@code Europe/Vienna}), an offset ({@code +02:00}),
         * {@code UTC} or {@code system}; null means UTC.
         */
        public Builder timeZone(String value) {
            this.timeZone = value;
            return this;
        }

        public Builder timeZone(ZoneId value) {
            this.timeZone = value == null ? null : value.getId();
            return this;
        }

        /** The JVM's default zone. */
        public Builder systemTimeZone() {
            return timeZone(ZoneId.systemDefault());
        }

        /** Seeds {@code random}, {@code randomInt} and {@code uuid}; null for entropy. */
        public Builder randomSeed(Long value) {
            this.randomSeed = value;
            return this;
        }

        public Builder cancellation(LinaCancellation value) {
            this.cancellation = value;
            return this;
        }

        /** Where {@code log} output goes; null discards it. */
        public Builder logger(LinaLogger value) {
            this.logger = value;
            return this;
        }

        /** Adds a property for {@code lina::Runtime::prop(name)}. */
        public Builder property(String name, String value) {
            properties.put(Objects.requireNonNull(name, "name"), Objects.requireNonNull(value, "value"));
            return this;
        }

        /** Replaces the properties for {@code lina::Runtime::prop(name)}. */
        public Builder properties(Map<String, String> values) {
            properties.clear();
            values.forEach(this::property);
            return this;
        }

        /**
         * Looks up properties that {@link #properties(Map)} does not have,
         * on demand, such as from a configuration system. It runs on the
         * thread running the script; it returns null for an unknown name.
         * An exception it throws counts as null. {@code props()} does not
         * list what it answers.
         */
        public Builder propertyResolver(Function<String, String> value) {
            this.propertyResolver = value;
            return this;
        }

        public LinaRunOptions build() {
            return new LinaRunOptions(this);
        }
    }
}
