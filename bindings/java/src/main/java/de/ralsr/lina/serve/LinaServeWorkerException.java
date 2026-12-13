package de.ralsr.lina.serve;

/**
 * A {@code lina serve} worker could not answer: it could not be started, it
 * exited, its pipes broke, it sent a malformed response, or it did not answer
 * within the request timeout and was killed. The worker is unusable after
 * this; {@link LinaServePool} replaces it.
 */
public class LinaServeWorkerException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    private final boolean timedOut;

    LinaServeWorkerException(String message, boolean timedOut, Throwable cause) {
        super(message, cause);
        this.timedOut = timedOut;
    }

    /** Whether the request ran into the request timeout, so the worker was killed. */
    public boolean timedOut() {
        return timedOut;
    }
}
