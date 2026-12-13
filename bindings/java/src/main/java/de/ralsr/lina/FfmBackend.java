package de.ralsr.lina;

import de.ralsr.lina.spi.EngineHandle;
import de.ralsr.lina.spi.LinaBackend;
import de.ralsr.lina.spi.ScriptHandle;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.Cleaner;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/** The native library through the Foreign Function and Memory API ({@link Backend#FFM}). */
final class FfmBackend implements LinaBackend {
    @Override
    public String name() {
        return "ffm";
    }

    @Override
    public String version() {
        return Ffi.version();
    }

    @Override
    public EngineHandle newEngine(List<Path> moduleRoots) {
        return newEngine(moduleRoots, List.of());
    }

    @Override
    public EngineHandle newEngine(List<Path> moduleRoots, List<LinaModuleResolver> resolvers) {
        long address = Ffi.engineNew(moduleRoots);
        if (resolvers.isEmpty()) {
            return new Engine(address, 0);
        }
        long resolverId = Ffi.Modules.register(resolvers);
        try {
            Ffi.addModuleResolver(address, resolverId);
        } catch (RuntimeException | Error e) {
            Ffi.Modules.unregister(resolverId);
            Ffi.free(Ffi.ENGINE_FREE, address);
            throw e;
        }
        return new Engine(address, resolverId);
    }

    private static final Cleaner CLEANER = Cleaner.create();

    private static final class Engine implements EngineHandle {
        private final NativeHandle handle;

        Engine(long address, long resolverId) {
            this.handle = new NativeHandle(this, "engine", address, Ffi.ENGINE_FREE);
            // The resolvers stay registered while the engine or a script
            // compiled with it is reachable: a script's first streamed run
            // compiles its pipeline again, which imports its modules again.
            if (resolverId != 0) {
                CLEANER.register(this, () -> Ffi.Modules.unregister(resolverId));
            }
        }

        @Override
        public ScriptHandle compile(String source, String name, LinaLimits limits) {
            return new Script(handle.use(engine -> Ffi.compile(engine, source, name, limits)), this);
        }

        @Override
        public ScriptHandle load(byte[] program) {
            return new Script(handle.use(engine -> Ffi.load(engine, program)), this);
        }

        @Override
        public void close() {
            handle.close();
        }
    }

    private static final class Script implements ScriptHandle {
        private final NativeHandle handle;
        /** Keeps the engine's module resolvers registered while the script is reachable. */
        @SuppressWarnings("unused")
        private final Engine engine;
        private final String outputMediaType;
        private final List<LinaScript.Input> inputs;

        Script(long address, Engine engine) {
            this.handle = new NativeHandle(this, "script", address, Ffi.SCRIPT_FREE);
            this.engine = engine;
            this.outputMediaType = Ffi.outputMediaType(address);
            this.inputs = Ffi.inputs(address);
        }

        @Override
        public String outputMediaType() {
            return outputMediaType;
        }

        @Override
        public List<LinaScript.Input> inputs() {
            return inputs;
        }

        /** A run body: the script's address and the run's native cancellation token, or 0. */
        private interface Body<T> {
            T apply(long script, long cancel) throws IOException;
        }

        private <T> T call(LinaCancellation cancellation, Body<T> body) throws IOException {
            long script = handle.acquire();
            try {
                if (cancellation == null) {
                    return body.apply(script, 0);
                }
                // A token of its own for each run, raised when the Java one is.
                long cancel = Ffi.cancelNew();
                try (AutoCloseable subscription = cancellation.onCancel(() -> Ffi.cancelCancel(cancel))) {
                    return body.apply(script, cancel);
                } catch (IOException | RuntimeException | Error e) {
                    throw e;
                } catch (Exception e) {
                    throw new IllegalStateException(e);
                } finally {
                    Ffi.free(Ffi.CANCEL_FREE, cancel);
                }
            } finally {
                handle.release();
            }
        }

        private <T> T callUnchecked(LinaCancellation cancellation, Body<T> body) {
            try {
                return call(cancellation, body);
            } catch (IOException e) {
                throw new java.io.UncheckedIOException(e);
            }
        }

        @Override
        public LinaResult run(Map<String, LinaInput> inputs, LinaRunOptions options) {
            return callUnchecked(options.cancellation(), (script, cancel) -> Ffi.run(script, inputs, options, cancel));
        }

        @Override
        public LinaResult runValue(Map<String, LinaInput> inputs, LinaRunOptions options) {
            return callUnchecked(options.cancellation(),
                    (script, cancel) -> Ffi.runValue(script, inputs, options, cancel));
        }

        @Override
        public boolean runStream(Map<String, LinaInput> inputs, InputStream payload, String mediaType,
                OutputStream out, LinaRunOptions options) throws IOException {
            return call(options.cancellation(),
                    (script, cancel) -> Ffi.runStream(script, inputs, payload, mediaType, out, options, cancel));
        }

        @Override
        public byte[] toBytes() {
            long script = handle.acquire();
            try {
                return Ffi.serialize(script);
            } finally {
                handle.release();
            }
        }

        @Override
        public void close() {
            handle.close();
        }
    }
}
