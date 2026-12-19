package de.ralsr.lina.serve;

import de.ralsr.lina.LinaInput;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Function;

/**
 * A fixed number of {@code lina serve} workers shared by any number of
 * threads.
 *
 * <p>Each request borrows an idle worker, waiting up to the borrow timeout,
 * and gives it back afterwards. A worker that exited, broke its pipes or
 * did not answer within the request timeout (it is killed then) is replaced
 * by a new process the next time its slot is borrowed. Repeated failures of
 * a slot delay its next start, doubling from the initial backoff up to the
 * maximum. The pool keeps the source of every script it compiled and
 * compiles them on a new worker, so a {@link ServeScript} outlives the
 * worker it was compiled on.
 *
 * <p>A request that fails because its worker died is retried on another
 * start of the worker (once by default, see {@link Builder#retries}). A
 * request that timed out is not retried: the script may be the cause.
 *
 * <pre>{@code
 * try (LinaServePool pool = LinaServePool.builder().binary("/opt/lina/bin/lina").size(4).build()) {
 *     ServeScript script = pool.compile(source, "orders.lina");
 *     ServeResult result = pool.run(script, LinaInput.json(body));
 * }
 * }</pre>
 */
public final class LinaServePool implements AutoCloseable {
    /** One worker position: the process in it changes when it is replaced. */
    private static final class Slot {
        final int index;
        volatile LinaServeClient client;
        /** Consecutive failures; reset by any answered request. */
        int failures;
        long failedAt;
        /** The release epoch this worker last caught up with. */
        long epoch;

        Slot(int index) {
            this.index = index;
        }
    }

    private final LinaServeClient.Settings settings;
    private final Slot[] slots;
    private final BlockingQueue<Slot> idle;
    private final Duration borrowTimeout;
    private final Duration initialBackoff;
    private final Duration maxBackoff;
    private final int retries;
    private final Duration closeTimeout;
    /** The open scripts compiled through this pool, compiled again on new workers. */
    private final Set<ServeScript> scripts = ConcurrentHashMap.newKeySet();
    /** Scripts compiled by {@link #run(String, Map, ServeRunOptions)}, least recently used first. */
    private final Map<String, ServeScript> sourceCache;
    private final ServeScript.Owner owner = this::released;
    /** Counts releases, so workers drop released handles when next borrowed. */
    private final AtomicLong releaseEpoch = new AtomicLong();
    private final AtomicLong restarts = new AtomicLong();
    private final AtomicBoolean closed = new AtomicBoolean();

    private LinaServePool(Builder builder) {
        settings = builder.worker.settings();
        borrowTimeout = builder.borrowTimeout;
        initialBackoff = builder.initialBackoff;
        maxBackoff = builder.maxBackoff;
        retries = builder.retries;
        closeTimeout = builder.closeTimeout;
        int cacheSize = builder.scriptCacheSize;
        sourceCache = new LinkedHashMap<>(16, 0.75f, true) {
            private static final long serialVersionUID = 1L;

            @Override
            protected boolean removeEldestEntry(Map.Entry<String, ServeScript> eldest) {
                if (size() > cacheSize) {
                    eldest.getValue().close();
                    return true;
                }
                return false;
            }
        };
        slots = new Slot[builder.size];
        idle = new ArrayBlockingQueue<>(builder.size);
        try {
            for (int i = 0; i < slots.length; i++) {
                slots[i] = new Slot(i);
                slots[i].client = LinaServeClient.start(settings);
                idle.add(slots[i]);
            }
        } catch (RuntimeException e) {
            for (Slot slot : slots) {
                if (slot != null && slot.client != null) {
                    slot.client.kill();
                }
            }
            throw e;
        }
    }

    public static Builder builder() {
        return new Builder();
    }

    /** The number of workers. */
    public int size() {
        return slots.length;
    }

    /** How many times a worker was replaced since the pool started. */
    public long restarts() {
        return restarts.get();
    }

    /** The worker processes, by slot; null where a slot waits for a restart. A test hook. */
    List<Process> processes() {
        List<Process> processes = new ArrayList<>();
        for (Slot slot : slots) {
            LinaServeClient client = slot.client;
            processes.add(client == null ? null : client.process());
        }
        return processes;
    }

    /** Compiles a script on one worker; the others compile it when they first run it. */
    public ServeScript compile(String source) {
        return compile(source, null);
    }

    /**
     * Compiles a script. Compile errors throw {@link LinaServeException}.
     * Close the script, or the pool, to release it.
     */
    public ServeScript compile(String source, String name) {
        Objects.requireNonNull(source, "source");
        ServeScript script = withWorker(client -> client.compile(source, name, owner));
        scripts.add(script);
        if (closed.get()) {
            script.close();
            throw new IllegalStateException("the pool is closed");
        }
        return script;
    }

    /** Runs a script with {@code payload} as the input {@code payload}. */
    public ServeResult run(ServeScript script, LinaInput payload) {
        return run(script, Map.of("payload", payload), ServeRunOptions.defaults());
    }

    public ServeResult run(ServeScript script, Map<String, LinaInput> inputs) {
        return run(script, inputs, ServeRunOptions.defaults());
    }

    /**
     * Runs a script on an idle worker. Script errors throw
     * {@link LinaServeException}; a worker that failed and could not be
     * replaced within the retries throws {@link LinaServeWorkerException}.
     */
    public ServeResult run(ServeScript script, Map<String, LinaInput> inputs, ServeRunOptions options) {
        Objects.requireNonNull(script, "script");
        Objects.requireNonNull(inputs, "inputs");
        Objects.requireNonNull(options, "options");
        script.requireOpen();
        return withWorker(client -> client.run(script, inputs, options));
    }

    /**
     * Streams {@code payload} through an idle worker directly to {@code output}.
     * Because {@code payload} is a single-pass {@link InputStream}, worker
     * crashes during streaming are not automatically retried.
     */
    public ServeStreamResult runStream(
            ServeScript script,
            Map<String, LinaInput> otherInputs,
            InputStream payload,
            String payloadMediaType,
            OutputStream output,
            ServeRunOptions options) {
        Objects.requireNonNull(script, "script");
        Objects.requireNonNull(otherInputs, "otherInputs");
        Objects.requireNonNull(payload, "payload");
        Objects.requireNonNull(output, "output");
        Objects.requireNonNull(options, "options");
        script.requireOpen();
        return withWorker(client -> client.runStream(script, otherInputs, payload, payloadMediaType, output, options), 0);
    }

    /**
     * Runs a script given by its source. The compiled script is cached by
     * source (see {@link Builder#scriptCacheSize}), so repeated runs of the
     * same text compile once per worker.
     */
    public ServeResult run(String source, Map<String, LinaInput> inputs, ServeRunOptions options) {
        Objects.requireNonNull(source, "source");
        for (int attempt = 0;; attempt++) {
            ServeScript script = cached(source);
            try {
                return run(script, inputs, options);
            } catch (IllegalStateException released) {
                // Evicted from the cache by another thread in the meantime.
                if (!script.isClosed() || closed.get() || attempt > 2) {
                    throw released;
                }
            }
        }
    }

    private ServeScript cached(String source) {
        synchronized (sourceCache) {
            ServeScript script = sourceCache.get(source);
            if (script != null && !script.isClosed()) {
                return script;
            }
        }
        ServeScript compiled = compile(source);
        synchronized (sourceCache) {
            ServeScript other = sourceCache.get(source);
            if (other != null && !other.isClosed()) {
                compiled.close();
                return other;
            }
            sourceCache.put(source, compiled);
            return compiled;
        }
    }

    /**
     * Stops every worker. Idle workers are shut down at once; busy ones when
     * their request ends, or killed when the close timeout passes first.
     */
    @Override
    public void close() {
        if (!closed.compareAndSet(false, true)) {
            return;
        }
        long deadline = System.nanoTime() + closeTimeout.toNanos();
        boolean[] stopped = new boolean[slots.length];
        int remaining = slots.length;
        try {
            while (remaining > 0) {
                long left = deadline - System.nanoTime();
                Slot slot = left <= 0 ? idle.poll() : idle.poll(left, TimeUnit.NANOSECONDS);
                if (slot == null) {
                    break;
                }
                if (!stopped[slot.index]) {
                    stop(slot);
                    stopped[slot.index] = true;
                    remaining--;
                }
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        for (Slot slot : slots) {
            if (!stopped[slot.index] && slot.client != null) {
                slot.client.kill();
            }
        }
        scripts.clear();
        synchronized (sourceCache) {
            sourceCache.clear();
        }
    }

    // ---- Workers ----

    private void stop(Slot slot) {
        LinaServeClient client = slot.client;
        if (client != null) {
            client.close();
        }
    }

    /** Runs {@code request} on a borrowed worker, replacing workers that failed. */
    private <T> T withWorker(Function<LinaServeClient, T> request) {
        return withWorker(request, retries);
    }

    private <T> T withWorker(Function<LinaServeClient, T> request, int maxRetries) {
        for (int attempt = 0;; attempt++) {
            Slot slot = borrow();
            try {
                LinaServeClient client = ready(slot);
                T result = request.apply(client);
                slot.failures = 0;
                return result;
            } catch (LinaServeException e) {
                // The worker answered; it is healthy.
                slot.failures = 0;
                throw e;
            } catch (LinaServeWorkerException e) {
                failed(slot);
                if (e.timedOut() || attempt >= maxRetries || closed.get()) {
                    throw e;
                }
            } finally {
                giveBack(slot);
            }
        }
    }

    private Slot borrow() {
        if (closed.get()) {
            throw new IllegalStateException("the pool is closed");
        }
        Slot slot;
        try {
            slot = borrowTimeout.isZero() ? idle.take() : idle.poll(borrowTimeout.toNanos(), TimeUnit.NANOSECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new LinaServeWorkerException("interrupted while waiting for a lina serve worker", false, e);
        }
        if (slot == null) {
            throw new LinaServeWorkerException("no lina serve worker became free within "
                    + borrowTimeout.toMillis() + " ms", true, null);
        }
        if (closed.get()) {
            giveBack(slot);
            throw new IllegalStateException("the pool is closed");
        }
        return slot;
    }

    private void giveBack(Slot slot) {
        if (closed.get()) {
            stop(slot);
        }
        idle.add(slot);
    }

    /** The slot's worker, started anew if the old one is gone. */
    private LinaServeClient ready(Slot slot) {
        LinaServeClient client = slot.client;
        if (client != null && client.isAlive()) {
            long epoch = releaseEpoch.get();
            if (slot.epoch != epoch) {
                client.forgetClosed();
                slot.epoch = epoch;
            }
            return client;
        }
        if (client != null) {
            failed(slot);
        }
        long delay = backoff(slot.failures);
        long wait = slot.failedAt + delay - System.nanoTime();
        if (delay > 0 && wait > 0) {
            try {
                TimeUnit.NANOSECONDS.sleep(wait);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new LinaServeWorkerException("interrupted while restarting a lina serve worker", false, e);
            }
        }
        client = LinaServeClient.start(settings);
        slot.client = client;
        slot.epoch = releaseEpoch.get();
        restarts.incrementAndGet();
        // Compile the pool's scripts again; one that fails now is compiled on first use.
        for (ServeScript script : scripts) {
            if (!script.isClosed()) {
                try {
                    client.handleFor(script);
                } catch (LinaServeException | IllegalStateException ignored) {
                    // Compiled again, and reported, when it runs.
                }
            }
        }
        return client;
    }

    /** No delay for the first restart, then the initial backoff, doubling up to the maximum. */
    private long backoff(int failures) {
        if (failures <= 1) {
            return 0;
        }
        long delay = initialBackoff.toNanos();
        for (int i = 2; i < failures && delay < maxBackoff.toNanos(); i++) {
            delay *= 2;
        }
        return Math.min(delay, maxBackoff.toNanos());
    }

    private void failed(Slot slot) {
        LinaServeClient client = slot.client;
        if (client != null) {
            client.kill();
            slot.client = null;
        }
        slot.failures++;
        slot.failedAt = System.nanoTime();
    }

    private void released(ServeScript script) {
        scripts.remove(script);
        releaseEpoch.incrementAndGet();
    }

    @Override
    public String toString() {
        return "LinaServePool[" + slots.length + " workers, " + restarts.get() + " restarts"
                + (closed.get() ? ", closed]" : "]");
    }

    /** Builds a {@link LinaServePool}. */
    public static final class Builder {
        private final LinaServeClient.Builder worker = LinaServeClient.builder();
        private int size = Math.max(1, Math.min(4, Runtime.getRuntime().availableProcessors()));
        private Duration borrowTimeout = Duration.ofSeconds(30);
        private Duration initialBackoff = Duration.ofMillis(100);
        private Duration maxBackoff = Duration.ofSeconds(10);
        private int retries = 1;
        private Duration closeTimeout = Duration.ofSeconds(10);
        private int scriptCacheSize = 256;

        private Builder() {}

        /** The {@code lina} executable: a path, or a name looked up on {@code PATH}. */
        public Builder binary(String binary) {
            worker.binary(binary);
            return this;
        }

        public Builder binary(Path binary) {
            worker.binary(binary);
            return this;
        }

        /** Arguments after {@code lina serve}, such as {@code --path} or {@code --timeout}. */
        public Builder args(String... args) {
            worker.args(args);
            return this;
        }

        /** An environment variable of the workers. */
        public Builder env(String name, String value) {
            worker.env(name, value);
            return this;
        }

        /** The working directory of the workers. */
        public Builder directory(Path directory) {
            worker.directory(directory);
            return this;
        }

        /** Where the workers' standard error goes; inherited by default. */
        public Builder stderr(ProcessBuilder.Redirect stderr) {
            worker.stderr(stderr);
            return this;
        }

        /** The longest a request may wait for its response, 30 seconds by default; then the worker is killed. */
        public Builder requestTimeout(Duration timeout) {
            worker.requestTimeout(timeout);
            return this;
        }

        /** The largest response frame accepted. */
        public Builder maxResponseBytes(int bytes) {
            worker.maxResponseBytes(bytes);
            return this;
        }

        /** The number of workers; by default the processor count, at most 4. */
        public Builder size(int size) {
            if (size < 1) {
                throw new IllegalArgumentException("a pool needs at least one worker");
            }
            this.size = size;
            return this;
        }

        /** The longest a request waits for an idle worker, 30 seconds by default. Zero waits forever. */
        public Builder borrowTimeout(Duration timeout) {
            this.borrowTimeout = nonNegative(timeout);
            return this;
        }

        /**
         * The delay before restarting a slot that failed again, 100 ms by
         * default, doubled with every further failure up to {@code max},
         * 10 seconds by default. The first restart is immediate.
         */
        public Builder restartBackoff(Duration initial, Duration max) {
            this.initialBackoff = nonNegative(initial);
            this.maxBackoff = nonNegative(max);
            return this;
        }

        /** How often a request is retried when its worker dies, 1 by default. */
        public Builder retries(int retries) {
            if (retries < 0) {
                throw new IllegalArgumentException("retries must not be negative");
            }
            this.retries = retries;
            return this;
        }

        /** How long {@link LinaServePool#close()} waits for busy workers, 10 seconds by default. */
        public Builder closeTimeout(Duration timeout) {
            this.closeTimeout = nonNegative(timeout);
            return this;
        }

        /** How many scripts {@code run(String source, ...)} keeps compiled, 256 by default. */
        public Builder scriptCacheSize(int size) {
            if (size < 1) {
                throw new IllegalArgumentException("the cache needs room for one script");
            }
            this.scriptCacheSize = size;
            return this;
        }

        private static Duration nonNegative(Duration duration) {
            if (Objects.requireNonNull(duration, "duration").isNegative()) {
                throw new IllegalArgumentException("the duration must not be negative");
            }
            return duration;
        }

        /** Starts the workers; fails if one cannot be started. */
        public LinaServePool build() {
            return new LinaServePool(this);
        }
    }
}
