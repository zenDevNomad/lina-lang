package de.ralsr.lina.wasm;

import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.spi.EngineHandle;
import de.ralsr.lina.spi.LinaBackend;
import java.nio.file.Path;
import java.util.List;

/**
 * The WebAssembly backend ({@link de.ralsr.lina.Backend#WASM}): {@code lina-capi}
 * built for {@code wasm32-wasip1} and compiled to JVM bytecode at build
 * time, run by Chicory. Found through {@link java.util.ServiceLoader}; use
 * {@code LinaEngine.builder().backend(Backend.WASM)} or
 * {@code -Dlina.backend=wasm}.
 *
 * <p>System properties, read once:
 *
 * <ul>
 *   <li>{@code lina.wasm.instances}: the most WebAssembly instances, and so
 *       the most runs at the same time (default: the number of processors).
 *       Instances are created on demand.
 *   <li>{@code lina.wasm.stackSize}: the Java stack of each instance's
 *       thread, in MiB (default 512). Deep recursion in a script needs it.
 * </ul>
 */
public final class WasmBackend implements LinaBackend {
    @Override
    public String name() {
        return "wasm";
    }

    @Override
    public String version() {
        return WasmRuntime.get().version();
    }

    @Override
    public EngineHandle newEngine(List<Path> moduleRoots) {
        return newEngine(moduleRoots, List.of());
    }

    @Override
    public EngineHandle newEngine(List<Path> moduleRoots, List<LinaModuleResolver> resolvers) {
        return new WasmEngine(WasmRuntime.get(), ModuleFiles.read(moduleRoots), resolvers);
    }
}
