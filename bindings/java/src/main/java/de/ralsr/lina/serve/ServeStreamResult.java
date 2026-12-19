package de.ralsr.lina.serve;

import java.util.List;

/**
 * Metadata returned by a {@code run_stream} call on a {@code lina serve}
 * worker after all output bytes have been written to the caller's stream.
 */
public final class ServeStreamResult {
    private final String mediaType;
    private final boolean streamed;
    private final List<ServeLog> logs;

    ServeStreamResult(String mediaType, boolean streamed, List<ServeLog> logs) {
        this.mediaType = mediaType;
        this.streamed = streamed;
        this.logs = List.copyOf(logs);
    }

    /** Output media type reported by Lina (for example {@code application/json}). */
    public String mediaType() {
        return mediaType;
    }

    /** True when Lina ran a record-by-record streaming plan. */
    public boolean streamed() {
        return streamed;
    }

    /** Any {@code log(...)} entries emitted by the script during the run. */
    public List<ServeLog> logs() {
        return logs;
    }
}
