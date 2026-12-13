package de.ralsr.lina.wasm;

import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.spi.EngineHandle;
import de.ralsr.lina.spi.ScriptHandle;
import de.ralsr.lina.LinaModuleResolver;
import java.util.List;
import java.util.Map;

/**
 * An engine: the files under its module roots and its resolvers. The engine exists in each
 * instance that compiled a script with it, and is freed there once neither
 * the engine nor any of its scripts is reachable.
 */
final class WasmEngine implements EngineHandle {
    /** What an instance needs to create the engine; shared with the engine's scripts. */
    record Config(long id, Map<String, byte[]> files, List<LinaModuleResolver> resolvers) {}

    private final WasmRuntime runtime;
    private final Config config;
    private volatile boolean closed;

    WasmEngine(WasmRuntime runtime, Map<String, byte[]> files, List<LinaModuleResolver> resolvers) {
        this.runtime = runtime;
        this.config = new Config(runtime.nextId(), files, List.copyOf(resolvers));
        long id = config.id();
        // Freed in the instances when the last holder of the config is gone.
        WasmRuntime.CLEANER.register(config, () -> runtime.release(id));
    }

    private void ensureOpen() {
        if (closed) {
            throw new IllegalStateException("this engine is closed");
        }
    }

    @Override
    public ScriptHandle compile(String source, String name, LinaLimits limits) {
        ensureOpen();
        return new WasmScript(runtime, config, source, name, limits, null);
    }

    @Override
    public ScriptHandle load(byte[] program) {
        ensureOpen();
        return new WasmScript(runtime, config, null, null, LinaLimits.defaults(), program.clone());
    }

    @Override
    public void close() {
        closed = true;
    }
}
