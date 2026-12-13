package de.ralsr.lina.wasm;

import com.dylibso.chicory.wasm.ChicoryException;
import de.ralsr.lina.LinaException;
import java.io.IOException;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.SynchronousQueue;

/**
 * One WebAssembly instance and the platform thread that runs it. The thread
 * has a large stack: compiled WebAssembly calls are Java calls, so a deep
 * script needs Java stack, whatever the caller's thread has.
 */
final class Worker {
    private final WasmRuntime runtime;
    private final SynchronousQueue<Task<?>> tasks = new SynchronousQueue<>();
    private final ConcurrentLinkedQueue<Long> released = new ConcurrentLinkedQueue<>();
    private final Thread thread;
    /** The instance; null until first used and after a trap. Used on {@link #thread} only. */
    private Guest guest;

    Worker(WasmRuntime runtime, int number, long stackSize) {
        this.runtime = runtime;
        this.thread = new Thread(null, this::loop, "lina-wasm-" + number, stackSize);
        this.thread.setDaemon(true);
        this.thread.start();
    }

    void release(long id) {
        released.add(id);
    }

    /** Runs {@code body} on this worker's thread and waits for it, uninterruptibly. */
    <T> T call(Guest.Call<T> body) throws IOException {
        Task<T> task = new Task<>(body);
        boolean interrupted = false;
        try {
            while (true) {
                try {
                    tasks.put(task);
                    break;
                } catch (InterruptedException e) {
                    interrupted = true;
                }
            }
            return task.await();
        } finally {
            if (interrupted) {
                Thread.currentThread().interrupt();
            }
        }
    }

    private void loop() {
        while (true) {
            Task<?> task;
            try {
                task = tasks.take();
            } catch (InterruptedException e) {
                continue;
            }
            task.run(this);
        }
    }

    /** Runs a body on this thread, replacing the instance if the body broke it. */
    <T> T execute(Guest.Call<T> body) throws IOException {
        if (guest == null) {
            guest = new Guest(runtime.module);
        }
        Long id;
        while ((id = released.poll()) != null) {
            guest.free(id);
        }
        try {
            return body.apply(guest);
        } catch (StackOverflowError e) {
            guest = null;
            throw new LinaException("LR010", "runtime",
                    "the script nested too deeply for the WebAssembly backend's stack; lower maxCallDepth"
                            + " or raise -Dlina.wasm.stackSize", "", null, null, 0, 0);
        } catch (ChicoryException e) {
            String panic = guest.panicMessage();
            guest = null;
            String message = "Lina failed in WebAssembly: " + e.getMessage()
                    + (panic.isEmpty() ? "" : " (" + panic + ")")
                    + ". This is a bug in Lina; please report it";
            throw new LinaException("LI099", "internal", message, "", null, "error[LI099]: " + message + "\n",
                    0, 0);
        } catch (OutOfMemoryError e) {
            guest = null;
            throw new LinaException("LR010", "runtime",
                    "the WebAssembly instance ran out of memory", "", null, null, 0, 0);
        }
    }

    private static final class Task<T> {
        private final Guest.Call<T> body;
        private T value;
        private Throwable failure;
        private boolean done;

        Task(Guest.Call<T> body) {
            this.body = body;
        }

        void run(Worker worker) {
            T result = null;
            Throwable error = null;
            try {
                result = worker.execute(body);
            } catch (Throwable e) {
                error = e;
            }
            synchronized (this) {
                value = result;
                failure = error;
                done = true;
                notifyAll();
            }
        }

        synchronized T await() throws IOException {
            boolean interrupted = false;
            while (!done) {
                try {
                    wait();
                } catch (InterruptedException e) {
                    interrupted = true;
                }
            }
            if (interrupted) {
                Thread.currentThread().interrupt();
            }
            if (failure instanceof IOException io) {
                throw io;
            }
            if (failure instanceof RuntimeException runtime) {
                throw runtime;
            }
            if (failure instanceof Error error) {
                throw error;
            }
            if (failure != null) {
                throw new IllegalStateException(failure);
            }
            return value;
        }
    }
}
