package de.ralsr.lina;

import de.ralsr.lina.spi.EngineHandle;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/**
 * Compiles scripts. Thread-safe. Closing the engine does not affect scripts
 * already compiled with it.
 */
public final class LinaEngine implements AutoCloseable {
    private final EngineHandle handle;
    private final Backend backend;

    LinaEngine(List<Path> moduleRoots) {
        this(moduleRoots, Backend.fromSystemProperty());
    }

    LinaEngine(List<Path> moduleRoots, Backend backend) {
        this(moduleRoots, List.of(), backend);
    }

    LinaEngine(List<Path> moduleRoots, List<LinaModuleResolver> resolvers, Backend backend) {
        this.backend = backend;
        this.handle = backend.implementation().newEngine(moduleRoots, resolvers);
    }

    /** As {@link Lina#builder()}. */
    public static Builder builder() {
        return new Builder();
    }

    /**
     * Builds an engine with module roots, module resolvers and a backend;
     * see {@link Lina#builder()}.
     */
    public static final class Builder {
        private final List<Path> moduleRoots = new ArrayList<>();
        private final List<LinaModuleResolver> resolvers = new ArrayList<>();
        private Backend backend;

        Builder() {}

        /** Adds directories scripts may import modules from. Nothing outside them can be read. */
        public Builder moduleRoots(Path... roots) {
            moduleRoots.addAll(List.of(roots));
            return this;
        }

        /** As {@link #moduleRoots(Path...)}. */
        public Builder moduleRoots(List<Path> roots) {
            moduleRoots.addAll(roots);
            return this;
        }

        /**
         * Adds a resolver for the modules scripts import, asked after the
         * bundled standard library and before the module roots; resolvers
         * added earlier are asked first. For modules packaged in a jar use
         * {@link LinaModuleResolver#classpath(String...)}.
         */
        public Builder moduleResolver(LinaModuleResolver resolver) {
            resolvers.add(Objects.requireNonNull(resolver, "resolver"));
            return this;
        }

        /**
         * Where the engine runs Lina: {@link Backend#FFM}, the native
         * library, or {@link Backend#WASM}, WebAssembly in Chicory. Without
         * a choice the system property {@code lina.backend} decides, else
         * FFM.
         */
        public Builder backend(Backend value) {
            this.backend = Objects.requireNonNull(value, "backend");
            return this;
        }

        public LinaEngine build() {
            return new LinaEngine(List.copyOf(moduleRoots), List.copyOf(resolvers),
                    backend == null ? Backend.fromSystemProperty() : backend);
        }
    }

    /** The backend this engine's scripts run on. */
    public Backend backend() {
        return backend;
    }

    /**
     * Compiles a Lina script.
     *
     * @throws LinaException with the code, line and column of the first error
     */
    public LinaScript compile(String source) {
        return compile(source, null);
    }

    /** Compiles a script named {@code name} in errors. */
    public LinaScript compile(String source, String name) {
        return compile(source, name, LinaLimits.defaults());
    }

    /**
     * Compiles within {@link LinaLimits#timeout()} and {@link LinaLimits#maxMemoryBytes()}.
     * Each call starts a fresh budget. Execution has its own limits.
     */
    public LinaScript compile(String source, String name, LinaLimits limits) {
        Objects.requireNonNull(source, "source");
        Objects.requireNonNull(limits, "limits");
        return new LinaScript(handle.compile(source, name, limits));
    }

    /**
     * Loads a program written by {@link LinaScript#toBytes()}. The program
     * holds the modules it imports; the engine's module roots are not read.
     *
     * @throws LinaException with code {@code LI093} when the bytes come from
     *     another Lina version or are damaged; compile the script again
     */
    public LinaScript load(byte[] program) {
        Objects.requireNonNull(program, "program");
        return new LinaScript(handle.load(program));
    }

    @Override
    public void close() {
        handle.close();
    }
}
