package de.ralsr.lina.wasm;

import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.spi.ScriptHandle;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.Cleaner;
import java.util.List;
import java.util.Map;
import java.util.concurrent.locks.ReentrantReadWriteLock;

/**
 * A script. It is compiled (or loaded) in one instance when created, which
 * reports its errors, and again in each other instance on its first run
 * there. Runs hold the read lock, so {@link #close()} waits for them.
 */
final class WasmScript implements ScriptHandle {
    private final WasmRuntime runtime;
    private final long id;
    private final WasmEngine.Config config;
    private final String source;
    private final String name;
    private final LinaLimits limits;
    private final byte[] program;
    private final Guest.ScriptInfo info;
    private final ReentrantReadWriteLock lock = new ReentrantReadWriteLock();
    private final Cleaner.Cleanable cleanable;
    private boolean closed;

    WasmScript(WasmRuntime runtime, WasmEngine.Config config, String source, String name,
            LinaLimits limits, byte[] program) {
        this.runtime = runtime;
        this.id = runtime.nextId();
        this.config = config;
        this.source = source;
        this.name = name;
        this.limits = limits;
        this.program = program;
        long handle = id;
        this.cleanable = WasmRuntime.CLEANER.register(this, () -> runtime.release(handle));
        try {
            this.info = runtime.call(guest -> guest.describe(this));
        } catch (RuntimeException | Error e) {
            cleanable.clean();
            throw e;
        }
    }

    long id() {
        return id;
    }

    WasmEngine.Config config() {
        return config;
    }

    String source() {
        return source;
    }

    String name() {
        return name;
    }

    LinaLimits limits() {
        return limits;
    }

    byte[] program() {
        return program;
    }

    @Override
    public String outputMediaType() {
        return info.outputMediaType();
    }

    @Override
    public List<LinaScript.Input> inputs() {
        return info.inputs();
    }

    private void acquire() {
        lock.readLock().lock();
        if (closed) {
            lock.readLock().unlock();
            throw new IllegalStateException("this script is closed");
        }
    }

    private void release() {
        lock.readLock().unlock();
    }

    @Override
    public LinaResult run(Map<String, LinaInput> inputs, LinaRunOptions options) {
        acquire();
        try {
            return runtime.call(guest -> guest.run(this, inputs, options, false));
        } finally {
            release();
        }
    }

    @Override
    public LinaResult runValue(Map<String, LinaInput> inputs, LinaRunOptions options) {
        acquire();
        try {
            return runtime.call(guest -> guest.run(this, inputs, options, true));
        } finally {
            release();
        }
    }

    @Override
    public boolean runStream(Map<String, LinaInput> inputs, InputStream payload, String mediaType, OutputStream out,
            LinaRunOptions options) throws IOException {
        acquire();
        try {
            return runtime.callChecked(guest -> guest.runStream(this, inputs, payload, mediaType, out, options));
        } finally {
            release();
        }
    }

    @Override
    public byte[] toBytes() {
        acquire();
        try {
            return program != null ? program.clone() : runtime.call(guest -> guest.serialize(this));
        } finally {
            release();
        }
    }

    @Override
    public void close() {
        lock.writeLock().lock();
        try {
            if (!closed) {
                closed = true;
                cleanable.clean();
            }
        } finally {
            lock.writeLock().unlock();
        }
    }
}
