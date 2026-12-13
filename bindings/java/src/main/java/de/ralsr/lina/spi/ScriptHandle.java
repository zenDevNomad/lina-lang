package de.ralsr.lina.spi;

import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.List;
import java.util.Map;

/**
 * A backend's compiled script, behind {@link LinaScript}. Thread-safe: any
 * number of runs may be in progress at once. {@link #close()} waits for
 * runs in progress; afterwards calls throw {@link IllegalStateException}.
 *
 * <p>The run methods honour every field of {@link LinaRunOptions}, including
 * its {@link de.ralsr.lina.LinaCancellation} (see
 * {@link de.ralsr.lina.LinaCancellation#onCancel(Runnable)}).
 */
public interface ScriptHandle extends AutoCloseable {
    /** The media type the script writes. */
    String outputMediaType();

    /** The inputs the script declares or refers to. */
    List<LinaScript.Input> inputs();

    /** Runs the script; the result is in the script's output format. */
    LinaResult run(Map<String, LinaInput> inputs, LinaRunOptions options);

    /** Runs the script; the result is a native value, whatever the output directive. */
    LinaResult runValue(Map<String, LinaInput> inputs, LinaRunOptions options);

    /**
     * Runs the script with {@code payload} read from a stream and the output
     * written to {@code out}; returns whether the payload streamed.
     */
    boolean runStream(Map<String, LinaInput> inputs, InputStream payload, String mediaType, OutputStream out,
            LinaRunOptions options) throws IOException;

    /** The compiled program. */
    byte[] toBytes();

    @Override
    void close();
}
