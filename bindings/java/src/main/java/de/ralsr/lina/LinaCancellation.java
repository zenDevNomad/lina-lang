package de.ralsr.lina;

import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * A cancellation token. Pass it in {@link LinaRunOptions}; calling
 * {@link #cancel()} from any thread stops runs using it soon, with the code
 * {@code LR011}; so does a run started while the token is raised. A token
 * can be {@link #reset()} and reused, and one token can serve many runs at
 * the same time.
 */
public final class LinaCancellation implements AutoCloseable {
    private volatile boolean cancelled;
    private final Set<Subscription> subscriptions = ConcurrentHashMap.newKeySet();

    private LinaCancellation() {}

    public static LinaCancellation create() {
        return new LinaCancellation();
    }

    /** Raises the token. Safe from any thread, also during a run. */
    public void cancel() {
        cancelled = true;
        for (Subscription subscription : subscriptions) {
            subscription.fire();
        }
    }

    /** Lowers the token so it can be used for new runs. Runs already stopping still stop. */
    public void reset() {
        cancelled = false;
    }

    public boolean isCancelled() {
        return cancelled;
    }

    /**
     * For backends ({@link de.ralsr.lina.spi}): calls {@code listener} when the
     * token is raised, at once if it is raised already, until the returned
     * subscription is closed. The listener runs on the thread that calls
     * {@link #cancel()}, at most once, and never after {@code close()}
     * returns.
     */
    public AutoCloseable onCancel(Runnable listener) {
        Subscription subscription = new Subscription(listener);
        subscriptions.add(subscription);
        if (cancelled) {
            subscription.fire();
        }
        return subscription;
    }

    /** Does nothing: a token holds no resources. */
    @Override
    public void close() {}

    private final class Subscription implements AutoCloseable {
        private final Runnable listener;
        private boolean done;

        Subscription(Runnable listener) {
            this.listener = listener;
        }

        synchronized void fire() {
            if (!done) {
                done = true;
                listener.run();
            }
        }

        @Override
        public synchronized void close() {
            done = true;
            subscriptions.remove(this);
        }
    }
}
