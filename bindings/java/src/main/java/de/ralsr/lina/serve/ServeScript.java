package de.ralsr.lina.serve;

import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * A script compiled on {@code lina serve} workers.
 *
 * <p>The object keeps the source, so a {@link LinaServePool} can compile it
 * again on a worker that replaced a dead one, and a worker that has not seen
 * it yet compiles it on first use. The worker handles stay internal.
 * {@link #close()} releases the script on every worker.
 */
public final class ServeScript implements AutoCloseable {
    /** Where a script is released. */
    interface Owner {
        void released(ServeScript script);
    }

    /**
     * An input the script declares or uses.
     *
     * @param name the input's name, such as {@code payload}
     * @param mediaType the media type of its {@code input} directive, or null if undeclared
     */
    public record Input(String name, String mediaType) {}

    private final String source;
    private final String name;
    private final List<Input> inputs;
    private final String outputMediaType;
    private final boolean requestsStreaming;
    private final ProjectionPlan projectionPlan;
    private final Owner owner;
    private volatile boolean closed;

    ServeScript(String source, String name, Map<String, Object> described, Owner owner) {
        this.source = Objects.requireNonNull(source, "source");
        this.name = name;
        this.inputs = Json.array(described.get("inputs")).stream()
                .map(Json::object)
                .map(input -> new Input(Json.string(input, "name"), Json.string(input, "mime")))
                .toList();
        this.outputMediaType = Json.string(Json.object(described.get("output")), "mime");
        this.requestsStreaming = Boolean.TRUE.equals(described.get("requests_streaming"));
        this.projectionPlan = ProjectionPlan.parse(described.get("projection_plan"));
        this.owner = owner;
    }

    /** The script text. */
    public String source() {
        return source;
    }

    /** The name given to {@code compile}, such as {@code orders.lina}, or null. */
    public String name() {
        return name;
    }

    /** The inputs the script declares, and those it uses without declaring them. */
    public List<Input> inputs() {
        return inputs;
    }

    /** The media type of the {@code output} directive, or null when there is none (runs write JSON). */
    public String outputMediaType() {
        return outputMediaType;
    }

    /** True when the script asks to stream its payload or defer its output. */
    public boolean requestsStreaming() {
        return requestsStreaming;
    }

    /** The optional JSON projection, or null for unsupported scripts or worker versions. */
    public ProjectionPlan projectionPlan() {
        return projectionPlan;
    }

    public boolean isClosed() {
        return closed;
    }

    void requireOpen() {
        if (closed) {
            throw new IllegalStateException("the script was released");
        }
    }

    /** Releases the script on its workers. Running it afterwards throws {@link IllegalStateException}. */
    @Override
    public void close() {
        if (closed) {
            return;
        }
        closed = true;
        owner.released(this);
    }

    @Override
    public String toString() {
        return "ServeScript[" + (name == null ? source.length() + " chars" : name) + (closed ? ", released]" : "]");
    }
}
