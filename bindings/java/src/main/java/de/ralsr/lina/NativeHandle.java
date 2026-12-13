package de.ralsr.lina;

import java.lang.invoke.MethodHandle;
import java.lang.ref.Cleaner;
import java.lang.ref.Reference;
import java.util.concurrent.locks.ReentrantReadWriteLock;

/**
 * Owns one native handle. Calls hold the read lock, so any number of threads
 * can use the handle at once, while {@link #close()} waits for them and then
 * frees it exactly once. A {@link Cleaner} frees handles that were never
 * closed once their owner becomes unreachable. A call keeps the owner
 * reachable until it returns: the JIT may otherwise treat an owner whose
 * method is still running as unreachable, and the cleaner would free the
 * native handle in the middle of the call.
 */
final class NativeHandle implements AutoCloseable {
    private static final Cleaner CLEANER = Cleaner.create();

    /** The object whose reachability decides when the cleaner frees the handle. */
    private final Object owner;
    private final String what;
    private final long address;
    private final ReentrantReadWriteLock lock = new ReentrantReadWriteLock();
    private final Cleaner.Cleanable cleanable;
    private boolean closed;

    NativeHandle(Object owner, String what, long address, MethodHandle free) {
        this.owner = owner;
        this.what = what;
        this.address = address;
        this.cleanable = CLEANER.register(owner, new Free(free, address));
    }

    /** Runs {@code body} with the handle's address, keeping it alive meanwhile. */
    <T> T use(java.util.function.LongFunction<T> body) {
        ReentrantReadWriteLock.ReadLock read = lock.readLock();
        read.lock();
        try {
            if (closed) {
                throw new IllegalStateException("this " + what + " is closed");
            }
            return body.apply(address);
        } finally {
            read.unlock();
            Reference.reachabilityFence(owner);
        }
    }

    /** Takes the read lock for the duration of a call that uses the handle. */
    long acquire() {
        lock.readLock().lock();
        if (closed) {
            lock.readLock().unlock();
            throw new IllegalStateException("this " + what + " is closed");
        }
        return address;
    }

    /** Ends a call begun with {@link #acquire()}; the owner stays reachable until here. */
    void release() {
        lock.readLock().unlock();
        Reference.reachabilityFence(owner);
    }

    boolean isClosed() {
        lock.readLock().lock();
        try {
            return closed;
        } finally {
            lock.readLock().unlock();
        }
    }

    @Override
    public void close() {
        lock.writeLock().lock();
        try {
            if (closed) {
                return;
            }
            closed = true;
            cleanable.clean();
        } finally {
            lock.writeLock().unlock();
        }
    }

    private record Free(MethodHandle free, long address) implements Runnable {
        @Override
        public void run() {
            Ffi.free(free, address);
        }
    }
}
