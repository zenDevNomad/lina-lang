package de.ralsr.lina.spi;

import de.ralsr.lina.LinaLimits;
/**
 * A backend's engine, behind {@link de.ralsr.lina.LinaEngine}. Thread-safe.
 * After {@link #close()}, calls throw {@link IllegalStateException}; scripts
 * already compiled stay usable.
 */
public interface EngineHandle extends AutoCloseable {
    /**
     * Compiles a script; {@code name} (nullable) names it in errors.
     *
     * @throws de.ralsr.lina.LinaException when the script does not compile
     */
    ScriptHandle compile(String source, String name, LinaLimits limits);

    /**
     * Loads a compiled program from {@link ScriptHandle#toBytes()}.
     *
     * @throws de.ralsr.lina.LinaException with {@code LI093} when the bytes come
     *     from another Lina version or are damaged
     */
    ScriptHandle load(byte[] program);

    @Override
    void close();
}
