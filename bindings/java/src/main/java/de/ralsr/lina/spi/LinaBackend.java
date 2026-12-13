package de.ralsr.lina.spi;

import java.nio.file.Path;
import java.util.List;

/**
 * Runs Lina for {@link de.ralsr.lina.LinaEngine}: the native library through
 * the Foreign Function and Memory API ({@code ffm}, built into
 * {@code lina-java}), or the WebAssembly build of Lina in the Chicory
 * runtime ({@code wasm}, in {@code de.ralsr.lina:lina-java-wasm}).
 *
 * <p>This is a service provider interface: applications choose a backend
 * with {@link de.ralsr.lina.LinaEngine.Builder#backend(de.ralsr.lina.Backend)} or
 * the system property {@code lina.backend} and never call it directly.
 * Implementations are found with {@link java.util.ServiceLoader} by
 * {@link #name()}, need a public no-argument constructor, and must be
 * thread-safe; initialise expensive state lazily, on the first
 * {@link #newEngine} call.
 */
public interface LinaBackend {
    /** The backend's name: {@code ffm}, {@code wasm}. */
    String name();

    /** The Lina version the backend runs, such as {@code 0.1.0}. */
    String version();

    /**
     * Creates an engine whose scripts may import modules from files under
     * {@code moduleRoots}.
     */
    EngineHandle newEngine(List<Path> moduleRoots);

    /**
     * Creates an engine as {@link #newEngine(List)} does that also
     * asks {@code resolvers} for the modules scripts import, after the
     * standard library and before the module roots. A backend without
     * resolver support keeps this default, which refuses resolvers.
     *
     * @throws UnsupportedOperationException when {@code resolvers} is not
     *     empty and the backend cannot call them
     */
    default EngineHandle newEngine(List<Path> moduleRoots, List<de.ralsr.lina.LinaModuleResolver> resolvers) {
        if (!resolvers.isEmpty()) {
            throw new UnsupportedOperationException("the " + name() + " backend has no module resolvers");
        }
        return newEngine(moduleRoots);
    }
}
