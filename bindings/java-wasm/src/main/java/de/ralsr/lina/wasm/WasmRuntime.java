package de.ralsr.lina.wasm;

import com.dylibso.chicory.wasm.WasmModule;
import de.ralsr.lina.wasm.internal.LinaCapiModule;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.lang.ref.Cleaner;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.LinkedBlockingDeque;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;

/**
 * The WebAssembly module and a pool of workers that run it. A WebAssembly
 * instance is single-threaded, so each worker owns one instance and one
 * platform thread; calls from any thread are handed to an idle worker and
 * wait for it. Engines and scripts exist in every instance that has used
 * them, created on first use there.
 */
final class WasmRuntime {
    private static volatile WasmRuntime instance;

    static WasmRuntime get() {
        WasmRuntime current = instance;
        if (current == null) {
            synchronized (WasmRuntime.class) {
                current = instance;
                if (current == null) {
                    current = new WasmRuntime();
                    instance = current;
                }
            }
        }
        return current;
    }

    static final Cleaner CLEANER = Cleaner.create();

    final WasmModule module;
    private final int maxWorkers;
    private final long stackSize;
    private final LinkedBlockingDeque<Worker> idle = new LinkedBlockingDeque<>();
    private final List<Worker> workers = new CopyOnWriteArrayList<>();
    private final AtomicInteger created = new AtomicInteger();
    private final AtomicLong ids = new AtomicLong();
    private volatile String version;

    private WasmRuntime() {
        this.module = LinaCapiModule.load();
        this.maxWorkers = Math.max(1, Integer.getInteger("lina.wasm.instances",
                Math.min(4, Runtime.getRuntime().availableProcessors())));
        this.stackSize = Math.max(1, Long.getLong("lina.wasm.stackSize", 512L)) * 1024 * 1024;
    }

    long nextId() {
        return ids.incrementAndGet();
    }

    String version() {
        String current = version;
        if (current == null) {
            current = call(Guest::version);
            version = current;
        }
        return current;
    }

    /** Runs {@code body} on an idle worker's instance and returns its result. */
    <T> T call(Guest.Call<T> body) {
        try {
            return callChecked(body);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** As {@link #call}, for bodies that read or write the caller's streams. */
    <T> T callChecked(Guest.Call<T> body) throws IOException {
        Worker worker = acquire();
        try {
            return worker.call(body);
        } finally {
            idle.offerFirst(worker);
        }
    }

    private Worker acquire() {
        Worker worker = idle.pollFirst();
        if (worker != null) {
            return worker;
        }
        while (true) {
            int count = created.get();
            if (count >= maxWorkers) {
                break;
            }
            if (created.compareAndSet(count, count + 1)) {
                Worker fresh = new Worker(this, count + 1, stackSize);
                workers.add(fresh);
                return fresh;
            }
        }
        boolean interrupted = false;
        try {
            while (true) {
                try {
                    return idle.takeFirst();
                } catch (InterruptedException e) {
                    interrupted = true;
                }
            }
        } finally {
            if (interrupted) {
                Thread.currentThread().interrupt();
            }
        }
    }

    /** Frees the engine or script {@code id} in every instance, on each worker's next call. */
    void release(long id) {
        for (Worker worker : workers) {
            worker.release(id);
        }
    }
}
