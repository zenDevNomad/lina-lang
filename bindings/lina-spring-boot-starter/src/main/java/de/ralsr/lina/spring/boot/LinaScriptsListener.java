package de.ralsr.lina.spring.boot;

import de.ralsr.lina.LinaException;
import java.time.Duration;

/**
 * Told about the compiles and runs of {@link LinaScripts}. Every bean of
 * this type is called; the Micrometer metrics are one. Methods must not
 * throw.
 */
public interface LinaScriptsListener {

    /** A script failed to compile. */
    default void compileFailed(String script, LinaException error) {}

    /**
     * A run ended.
     *
     * @param error null when the run succeeded
     */
    default void ran(String script, Duration duration, RuntimeException error) {}
}
