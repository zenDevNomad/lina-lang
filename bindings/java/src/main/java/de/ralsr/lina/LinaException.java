package de.ralsr.lina;

/**
 * A Lina error with a stable code.
 *
 * <ul>
 *   <li>{@code LP…}: syntax errors; {@code LC…}: compile errors
 *   <li>{@code LR…}: runtime errors; {@code LR010} a limit was exceeded,
 *       {@code LR011} the run was cancelled or timed out
 *   <li>{@code LI090}/{@code LI091}: invalid arguments or options;
 *       {@code LI099}: Lina panicked (a bug; the JVM is unaffected)
 * </ul>
 */
public class LinaException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    private final String code;
    private final String kind;
    private final String detail;
    private final String module;
    private final String help;
    private final String rendered;
    private final int line;
    private final int column;
    private final String dataPath;

    public LinaException(String code, String kind, String message, String module, String help,
            String rendered, int line, int column) {
        this(code, kind, message, module, help, rendered, line, column, null);
    }

    /** As the other constructor, with where in the data the error happened (nullable). */
    public LinaException(String code, String kind, String message, String module, String help,
            String rendered, int line, int column, String dataPath) {
        super(summary(code, message, module, line, column));
        this.dataPath = dataPath;
        this.code = code;
        this.kind = kind;
        this.detail = message;
        this.module = module == null ? "" : module;
        this.help = help;
        this.rendered = rendered;
        this.line = line;
        this.column = column;
    }

    private static String summary(String code, String message, String module, int line, int column) {
        StringBuilder text = new StringBuilder().append('[').append(code).append("] ").append(message);
        if (line > 0) {
            text.append(" (");
            if (module != null && !module.isEmpty()) {
                text.append(module).append(':');
            }
            text.append(line).append(':').append(column).append(')');
        }
        return text.toString();
    }

    /** The stable code, such as {@code LP001} or {@code LR010}. */
    public String code() {
        return code;
    }

    /**
     * The stage: {@code syntax}, {@code compile}, {@code runtime},
     * {@code format}, {@code io}, {@code argument} or {@code internal}.
     */
    public String kind() {
        return kind;
    }

    /** The message without code or location. */
    public String detail() {
        return detail;
    }

    /** The script or module the error refers to; empty if unknown. */
    public String module() {
        return module;
    }

    /** A hint on how to fix the error, or null. */
    public String help() {
        return help;
    }

    /** The error as a compiler-style diagnostic with the source line and a caret. */
    public String rendered() {
        return rendered;
    }

    /** The 1-based line, or 0 if unknown. */
    public int line() {
        return line;
    }

    /** The 1-based column, or 0 if unknown. */
    public int column() {
        return column;
    }

    /**
     * Where in the input or output data the error happened, such as
     * {@code payload.items[2].price} or {@code output.rows[0]}, or null when
     * Lina does not know.
     */
    public String dataPath() {
        return dataPath;
    }

    /** Whether a resource limit ({@code LR010}) or the time limit or a cancellation ({@code LR011}) stopped the run. */
    public boolean isLimitOrCancellation() {
        return "LR010".equals(code) || "LR011".equals(code);
    }
}
