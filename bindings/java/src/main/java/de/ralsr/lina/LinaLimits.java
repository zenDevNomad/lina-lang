package de.ralsr.lina;

import java.time.Duration;

/**
 * Resource limits of a run. Zero (the default for every field) means Lina's
 * default: call depth 10,000, unlimited steps, 256 MiB strings, 10^8 items
 * per collection, unlimited output, JSON nested 1,000 levels deep,
 * unlimited memory, no timeout.
 *
 * <pre>{@code
 * LinaLimits limits = LinaLimits.builder().maxCallDepth(500).timeout(Duration.ofSeconds(2)).build();
 * }</pre>
 */
public record LinaLimits(long maxCallDepth, long maxSteps, long maxStringBytes, long maxCollectionLen,
        long maxOutputBytes, long maxJsonDepth, long maxMemoryBytes, Duration timeout) {

    private static final LinaLimits DEFAULTS = new LinaLimits(0, 0, 0, 0, 0, 0, 0, null);

    public LinaLimits {
        requireNonNegative("maxCallDepth", maxCallDepth);
        requireNonNegative("maxSteps", maxSteps);
        requireNonNegative("maxStringBytes", maxStringBytes);
        requireNonNegative("maxCollectionLen", maxCollectionLen);
        requireNonNegative("maxOutputBytes", maxOutputBytes);
        requireNonNegative("maxJsonDepth", maxJsonDepth);
        requireNonNegative("maxMemoryBytes", maxMemoryBytes);
        if (timeout != null && timeout.isNegative()) {
            throw new IllegalArgumentException("timeout must not be negative");
        }
        if (Duration.ZERO.equals(timeout)) {
            timeout = null;
        }
    }

    private static void requireNonNegative(String name, long value) {
        if (value < 0) {
            throw new IllegalArgumentException(name + " must not be negative");
        }
    }

    /** The native limit. A positive duration rounds up to at least one millisecond. */
    public long timeoutMillis() {
        return timeout == null ? 0L : Math.max(1L, timeout.toMillis());
    }

    /** Lina's defaults. */
    public static LinaLimits defaults() {
        return DEFAULTS;
    }

    public static Builder builder() {
        return new Builder();
    }

    public Builder toBuilder() {
        return new Builder().maxCallDepth(maxCallDepth).maxSteps(maxSteps).maxStringBytes(maxStringBytes)
                .maxCollectionLen(maxCollectionLen).maxOutputBytes(maxOutputBytes).maxJsonDepth(maxJsonDepth)
                .maxMemoryBytes(maxMemoryBytes).timeout(timeout);
    }

    public static final class Builder {
        private long maxCallDepth;
        private long maxSteps;
        private long maxStringBytes;
        private long maxCollectionLen;
        private long maxOutputBytes;
        private long maxJsonDepth;
        private long maxMemoryBytes;
        private Duration timeout;

        private Builder() {}

        /** Nested function calls, counting recursion. */
        public Builder maxCallDepth(long value) {
            this.maxCallDepth = value;
            return this;
        }

        /** Evaluation steps: function calls and items processed by builtins. */
        public Builder maxSteps(long value) {
            this.maxSteps = value;
            return this;
        }

        /** The longest string a builtin may build, in bytes. */
        public Builder maxStringBytes(long value) {
            this.maxStringBytes = value;
            return this;
        }

        /** The most items an array or object may hold. */
        public Builder maxCollectionLen(long value) {
            this.maxCollectionLen = value;
            return this;
        }

        /**
         * The most bytes the output may have. A streamed run has written the
         * bytes before the one that crossed the limit.
         */
        public Builder maxOutputBytes(long value) {
            this.maxOutputBytes = value;
            return this;
        }

        /** The deepest nesting of arrays and objects the JSON reader accepts, for inputs and {@code read}. */
        public Builder maxJsonDepth(long value) {
            this.maxJsonDepth = value;
            return this;
        }

        /**
         * The most heap memory the run may hold, in bytes: what Lina allocates
         * on the run's thread while it runs, inputs parsed from bytes included.
         * The bytes of the inputs themselves, which the JVM holds, do not count.
         */
        public Builder maxMemoryBytes(long value) {
            this.maxMemoryBytes = value;
            return this;
        }

        /** Wall-clock time for compilation or execution. Null or zero sets no limit. */
        public Builder timeout(Duration value) {
            this.timeout = value;
            return this;
        }

        public LinaLimits build() {
            return new LinaLimits(maxCallDepth, maxSteps, maxStringBytes, maxCollectionLen, maxOutputBytes,
                    maxJsonDepth, maxMemoryBytes, timeout);
        }
    }
}
