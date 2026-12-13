package de.ralsr.lina.spring.boot;

import de.ralsr.lina.Backend;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.boot.convert.DataSizeUnit;
import org.springframework.util.unit.DataSize;
import org.springframework.util.unit.DataUnit;

/**
 * Settings of the auto-configured Lina engine and run options. Unset values
 * keep Lina's defaults.
 */
@ConfigurationProperties("lina")
public class LinaProperties {

    /**
     * Where the engine runs Lina: ffm (the native library) or wasm
     * (WebAssembly in Chicory, needs de.ralsr.lina:lina-java-wasm). Unset, the
     * system property lina.backend decides, else ffm.
     */
    private Backend backend;

    /**
     * Directories scripts may import modules from, as plain paths or resource
     * locations such as file:/opt/lina/modules. Nothing outside them can be read.
     */
    private List<String> modulePaths = new ArrayList<>();

    /** The time zone of now(): an IANA name, an offset, UTC or system (default: UTC). */
    private String timeZone;

    /** Resource limits of every run. */
    private final Limits limits = new Limits();

    public Backend getBackend() {
        return backend;
    }

    public void setBackend(Backend backend) {
        this.backend = backend;
    }

    public List<String> getModulePaths() {
        return modulePaths;
    }

    public void setModulePaths(List<String> modulePaths) {
        this.modulePaths = modulePaths;
    }

    public String getTimeZone() {
        return timeZone;
    }

    public void setTimeZone(String timeZone) {
        this.timeZone = timeZone;
    }

    public Limits getLimits() {
        return limits;
    }

    /** Resource limits of a run; unset keeps Lina's default. */
    public static class Limits {

        /** Nested function calls a run may make, counting recursion (Lina's default: 10000). */
        private Long maxCallDepth;

        /** Evaluation steps a run may take: function calls and items builtins process (default: unlimited). */
        private Long maxSteps;

        /** The longest string a run may build; a plain number is bytes (default: 256MB). */
        @DataSizeUnit(DataUnit.BYTES)
        private DataSize maxStringBytes;

        /** The most items an array or object may hold (default: 100000000). */
        private Long maxCollectionLen;

        /** The most bytes a run's output may have; a plain number is bytes (default: unlimited). */
        @DataSizeUnit(DataUnit.BYTES)
        private DataSize maxOutputBytes;

        /** The deepest nesting of arrays and objects the JSON reader accepts (default: 1000). */
        private Long maxJsonDepth;

        /** The most heap memory a run may hold; a plain number is bytes (default: unlimited). */
        @DataSizeUnit(DataUnit.BYTES)
        private DataSize maxMemoryBytes;

        /** Wall-clock time a run may take (default: no limit). */
        private Duration timeout;

        public Long getMaxCallDepth() {
            return maxCallDepth;
        }

        public void setMaxCallDepth(Long maxCallDepth) {
            this.maxCallDepth = maxCallDepth;
        }

        public Long getMaxSteps() {
            return maxSteps;
        }

        public void setMaxSteps(Long maxSteps) {
            this.maxSteps = maxSteps;
        }

        public DataSize getMaxStringBytes() {
            return maxStringBytes;
        }

        public void setMaxStringBytes(DataSize maxStringBytes) {
            this.maxStringBytes = maxStringBytes;
        }

        public Long getMaxCollectionLen() {
            return maxCollectionLen;
        }

        public void setMaxCollectionLen(Long maxCollectionLen) {
            this.maxCollectionLen = maxCollectionLen;
        }

        public DataSize getMaxOutputBytes() {
            return maxOutputBytes;
        }

        public void setMaxOutputBytes(DataSize maxOutputBytes) {
            this.maxOutputBytes = maxOutputBytes;
        }

        public Long getMaxJsonDepth() {
            return maxJsonDepth;
        }

        public void setMaxJsonDepth(Long maxJsonDepth) {
            this.maxJsonDepth = maxJsonDepth;
        }

        public DataSize getMaxMemoryBytes() {
            return maxMemoryBytes;
        }

        public void setMaxMemoryBytes(DataSize maxMemoryBytes) {
            this.maxMemoryBytes = maxMemoryBytes;
        }

        public Duration getTimeout() {
            return timeout;
        }

        public void setTimeout(Duration timeout) {
            this.timeout = timeout;
        }
    }
}
