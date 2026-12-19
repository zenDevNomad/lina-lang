package de.ralsr.lina.serve;

import java.time.Duration;
import java.time.Instant;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

/**
 * The {@code options} of a {@code run} request. Unset options take the
 * worker's defaults (its command line, else those of {@code lina run}).
 *
 * <p>{@link Builder#timeout} is Lina's own limit: a run over it fails with
 * {@code LR011} and the worker keeps serving. The request timeout of the
 * client or pool is the hard limit that kills a worker that stops answering.
 */
public final class ServeRunOptions {
    private static final ServeRunOptions DEFAULTS = builder().build();

    private final Map<String, Object> options;

    private ServeRunOptions(Map<String, Object> options) {
        this.options = Collections.unmodifiableMap(options);
    }

    /** No options: every limit and setting comes from the worker. */
    public static ServeRunOptions defaults() {
        return DEFAULTS;
    }

    public static Builder builder() {
        return new Builder();
    }

    /** The options as they are sent, keyed by their protocol names. */
    Map<String, Object> toJson() {
        return options;
    }

    @Override
    public String toString() {
        return "ServeRunOptions" + Json.write(options);
    }

    /** Builds {@link ServeRunOptions}. */
    public static final class Builder {
        private final Map<String, Object> options = new LinkedHashMap<>();
        private final Map<String, Object> properties = new LinkedHashMap<>();

        private Builder() {}

        private Builder nonNegative(String key, long value) {
            if (value < 0) {
                throw new IllegalArgumentException(key + " must not be negative");
            }
            options.put(key, value);
            return this;
        }

        /** Wall-clock limit of the run inside the worker ({@code timeout_ms}). */
        public Builder timeout(Duration timeout) {
            return nonNegative("timeout_ms", Objects.requireNonNull(timeout, "timeout").toMillis());
        }

        public Builder maxSteps(long steps) {
            return nonNegative("max_steps", steps);
        }

        public Builder maxCallDepth(long depth) {
            return nonNegative("max_call_depth", depth);
        }

        public Builder maxStringBytes(long bytes) {
            return nonNegative("max_string_bytes", bytes);
        }

        public Builder maxCollectionLen(long items) {
            return nonNegative("max_collection_len", items);
        }

        public Builder maxOutputBytes(long bytes) {
            return nonNegative("max_output_bytes", bytes);
        }

        public Builder maxJsonDepth(long depth) {
            return nonNegative("max_json_depth", depth);
        }

        public Builder maxMemoryBytes(long bytes) {
            return nonNegative("max_memory_bytes", bytes);
        }

        /** An IANA name, an offset such as {@code +02:00}, or {@code system}. */
        public Builder timeZone(String zone) {
            options.put("time_zone", Objects.requireNonNull(zone, "zone"));
            return this;
        }

        /** The value of {@code now()} for the run. */
        public Builder fixedClock(Instant now) {
            options.put("fixed_clock_ms", Objects.requireNonNull(now, "now").toEpochMilli());
            return this;
        }

        /** Seed for {@code random}, {@code randomInt} and {@code uuid}. */
        public Builder randomSeed(long seed) {
            options.put("random_seed", seed);
            return this;
        }

        /** A value for {@code lina::Runtime::prop}, merged over the worker's {@code --properties}. */
        public Builder property(String name, String value) {
            properties.put(Objects.requireNonNull(name, "name"), Objects.requireNonNull(value, "value"));
            return this;
        }

        public ServeRunOptions build() {
            Map<String, Object> copy = new LinkedHashMap<>(options);
            if (!properties.isEmpty()) {
                copy.put("properties", Collections.unmodifiableMap(new LinkedHashMap<>(properties)));
            }
            return new ServeRunOptions(copy);
        }
    }
}
