package de.ralsr.lina;

import de.ralsr.lina.spi.ScriptHandle;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;

/**
 * A compiled script. Immutable and thread-safe: run it any number of times,
 * from any number of threads at once. {@link #close()} waits for runs in
 * progress and then releases the native script.
 */
public final class LinaScript implements AutoCloseable {
    /** An input the script declares or refers to; {@code mediaType} is null unless declared. */
    public record Input(String name, String mediaType) {}

    private final ScriptHandle handle;
    private final String outputMediaType;
    private final List<Input> inputs;

    LinaScript(ScriptHandle handle) {
        this.handle = handle;
        this.outputMediaType = handle.outputMediaType();
        this.inputs = handle.inputs();
    }

    /** The media type the script writes, such as {@code application/json}. */
    public String outputMediaType() {
        return outputMediaType;
    }

    /**
     * Whether the script writes {@code application/java}: its runs return a
     * native value ({@link LinaResult#value()}).
     */
    public boolean writesValue() {
        String base = outputMediaType == null ? "" : outputMediaType.split(";", 2)[0].trim().toLowerCase(Locale.ROOT);
        return base.equals("application/java") || base.equals(LinaValues.MEDIA_TYPE);
    }

    /** The inputs the script declares or refers to, such as {@code payload} and {@code vars}. */
    public List<Input> inputs() {
        return inputs;
    }

    /** Whether the script declares or refers to the input {@code name}. */
    public boolean usesInput(String name) {
        for (Input input : inputs) {
            if (input.name().equals(name)) {
                return true;
            }
        }
        return false;
    }

    /** Runs the script with {@code payload} as its only input. */
    public LinaResult run(LinaInput payload) {
        return run(Map.of("payload", payload), LinaRunOptions.defaults());
    }

    /** Runs the script with {@code payload} as its only input. */
    public LinaResult run(LinaInput payload, LinaRunOptions options) {
        return run(Map.of("payload", payload), options);
    }

    /** Runs the script on named inputs. */
    public LinaResult run(Map<String, LinaInput> inputs) {
        return run(inputs, LinaRunOptions.defaults());
    }

    /**
     * Runs the script on named inputs with limits, a clock, a time zone, a
     * logger and an optional cancellation.
     *
     * @throws LinaException when the script fails, a limit is exceeded
     *     ({@code LR010}) or the run is cancelled or times out ({@code LR011})
     */
    public LinaResult run(Map<String, LinaInput> inputs, LinaRunOptions options) {
        Objects.requireNonNull(inputs, "inputs");
        Objects.requireNonNull(options, "options");
        return handle.run(inputs, options);
    }

    /** As {@link #evaluate(Map, LinaRunOptions)} with the default options. */
    public Object evaluate(Map<String, ?> inputs) {
        return evaluate(inputs, LinaRunOptions.defaults());
    }

    /**
     * Runs the script and returns its result as Java objects, whatever its
     * {@code output} directive says. An input that is a {@link LinaInput} is passed as it is (bytes
     * in a data format, or a native value); any other object, including
     * {@code null}, is passed as a native value ({@link LinaInput#value}).
     * See {@link LinaValues} for how values map.
     *
     * @throws LinaException when the script fails, or with {@code LR007}
     *     when the result is a function or a type, which have no Java form
     */
    public Object evaluate(Map<String, ?> inputs, LinaRunOptions options) {
        Objects.requireNonNull(inputs, "inputs");
        Objects.requireNonNull(options, "options");
        Map<String, LinaInput> converted = new LinkedHashMap<>();
        for (Map.Entry<String, ?> entry : inputs.entrySet()) {
            Object value = entry.getValue();
            converted.put(entry.getKey(), value instanceof LinaInput input ? input : LinaInput.value(value));
        }
        return handle.runValue(converted, options).value();
    }

    /**
     * Runs the script with {@code payload} read from a stream and writes the
     * output to {@code out}. See {@link #run(Map, InputStream, String,
     * OutputStream, LinaRunOptions)}.
     */
    public LinaRunInfo run(InputStream payload, String mediaType, OutputStream out) throws IOException {
        return run(Map.of(), payload, mediaType, out, LinaRunOptions.defaults());
    }

    /**
     * Runs the script with {@code payload} read from a stream, the other
     * inputs given as bytes, and writes the output to {@code out}.
     *
     * <p>When the script is a pipeline over {@code payload} that streams (a
     * {@code map}/{@code filter} pipeline, possibly ending in a function such
     * as {@code sizeOf} or {@code reduce}; see {@code lina stream-plan}) and
     * the payload's format can be read record by record (a JSON array,
     * NDJSON, CSV, or XML elements), the payload is read and the output
     * written one record at a time, so memory stays flat however large the
     * payload is. An error in a later record then leaves the output of the
     * earlier records written. Otherwise the whole payload is read first.
     * The streams are read and written on the calling thread and are not
     * closed.
     *
     * @param mediaType the payload's media type; null to rely on the
     *     script's {@code input} directive
     * @throws IOException when reading {@code payload} or writing {@code out}
     *     fails; the Lina error is attached as a suppressed exception
     * @throws LinaException when the script fails
     */
    public LinaRunInfo run(Map<String, LinaInput> inputs, InputStream payload, String mediaType, OutputStream out,
            LinaRunOptions options) throws IOException {
        Objects.requireNonNull(inputs, "inputs");
        Objects.requireNonNull(payload, "payload");
        Objects.requireNonNull(out, "out");
        Objects.requireNonNull(options, "options");
        if (inputs.containsKey("payload")) {
            throw new IllegalArgumentException("payload is given as a stream; do not pass it in inputs too");
        }
        boolean streamed = handle.runStream(inputs, payload, mediaType, out, options);
        return new LinaRunInfo(outputMediaType, streamed);
    }

    /**
     * The compiled program as bytes, which {@link LinaEngine#load(byte[])}
     * turns back into a script without compiling, for example to compile
     * scripts at build time and load them at start-up. The bytes hold every
     * module the script imports. They load only into the same Lina version
     * ({@link Lina#version()}).
     *
     * @throws LinaException with code {@code LI094} when a constant of the
     *     script has no binary form
     */
    public byte[] toBytes() {
        return handle.toBytes();
    }

    @Override
    public void close() {
        handle.close();
    }
}
