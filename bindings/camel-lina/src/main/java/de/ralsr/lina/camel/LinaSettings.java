package de.ralsr.lina.camel;

import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaLogLevel;
import de.ralsr.lina.LinaLogger;
import de.ralsr.lina.LinaRunOptions;
import java.time.Duration;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/** Builds run options from component and endpoint settings, where zero means "not set". */
final class LinaSettings {
    private LinaSettings() {}

    private static final Logger SCRIPT_LOG = LoggerFactory.getLogger("de.ralsr.lina.script");

    /** Sends a script's {@code log} output to the SLF4J logger {@code de.ralsr.lina.script}. */
    static final LinaLogger SLF4J = (level, prefix, text) -> {
        String line = prefix == null || prefix.isEmpty() ? text : prefix + " - " + text;
        if (level == LinaLogLevel.DEBUG) {
            SCRIPT_LOG.debug("{}", line);
        } else if (level == LinaLogLevel.WARN) {
            SCRIPT_LOG.warn("{}", line);
        } else if (level == LinaLogLevel.ERROR) {
            SCRIPT_LOG.error("{}", line);
        } else {
            SCRIPT_LOG.info("{}", line);
        }
    };

    record Limits(long maxCallDepth, long maxSteps, long maxStringBytes, long maxCollectionLen, long maxOutputBytes,
            long maxJsonDepth, long maxMemoryBytes, long timeoutMillis, String timeZone) {

        /** These settings, with unset fields taken from {@code fallback}. */
        Limits orElse(Limits fallback) {
            return new Limits(
                    maxCallDepth != 0 ? maxCallDepth : fallback.maxCallDepth,
                    maxSteps != 0 ? maxSteps : fallback.maxSteps,
                    maxStringBytes != 0 ? maxStringBytes : fallback.maxStringBytes,
                    maxCollectionLen != 0 ? maxCollectionLen : fallback.maxCollectionLen,
                    maxOutputBytes != 0 ? maxOutputBytes : fallback.maxOutputBytes,
                    maxJsonDepth != 0 ? maxJsonDepth : fallback.maxJsonDepth,
                    maxMemoryBytes != 0 ? maxMemoryBytes : fallback.maxMemoryBytes,
                    timeoutMillis != 0 ? timeoutMillis : fallback.timeoutMillis,
                    timeZone != null && !timeZone.isBlank() ? timeZone : fallback.timeZone);
        }

        LinaRunOptions apply(LinaRunOptions base) {
            LinaLimits.Builder limits = base.limits().toBuilder();
            if (maxCallDepth != 0) {
                limits.maxCallDepth(maxCallDepth);
            }
            if (maxSteps != 0) {
                limits.maxSteps(maxSteps);
            }
            if (maxStringBytes != 0) {
                limits.maxStringBytes(maxStringBytes);
            }
            if (maxCollectionLen != 0) {
                limits.maxCollectionLen(maxCollectionLen);
            }
            if (maxOutputBytes != 0) {
                limits.maxOutputBytes(maxOutputBytes);
            }
            if (maxJsonDepth != 0) {
                limits.maxJsonDepth(maxJsonDepth);
            }
            if (maxMemoryBytes != 0) {
                limits.maxMemoryBytes(maxMemoryBytes);
            }
            if (timeoutMillis != 0) {
                limits.timeout(Duration.ofMillis(timeoutMillis));
            }
            LinaRunOptions.Builder options = base.toBuilder().limits(limits.build());
            if (timeZone != null && !timeZone.isBlank()) {
                options.timeZone(timeZone);
            }
            return options.build();
        }
    }

    static LinaRunOptions defaults() {
        return LinaRunOptions.builder().logger(SLF4J).build();
    }
}
