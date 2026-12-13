package de.ralsr.lina.serve;

import de.ralsr.lina.LinaException;
import java.util.List;
import java.util.Map;

/**
 * An error a {@code lina serve} worker answered with: a script that failed to
 * compile or run, or a request the worker rejected. The worker stays usable.
 *
 * <p>{@link #code()} is the Lina code from the error's {@code data.code}
 * ({@code LP…}, {@code LC…}, {@code LR…}, {@code LI092} for an unknown
 * handle, {@code LI099} for a panic). A protocol error without one gets
 * {@link #PROTOCOL_CODE}. {@link #rpcCode()} is the JSON-RPC code: {@code 1}
 * for script errors, negative for protocol errors.
 */
public class LinaServeException extends LinaException {
    private static final long serialVersionUID = 1L;

    /** The code of protocol errors that carry no Lina code. */
    public static final String PROTOCOL_CODE = "LI090";

    private final long rpcCode;
    private final transient List<ServeLog> logs;

    LinaServeException(long rpcCode, String code, String kind, String message, String module,
            String help, String rendered, int line, int column, String dataPath, List<ServeLog> logs) {
        super(code, kind, message, module, help, rendered, line, column, dataPath);
        this.rpcCode = rpcCode;
        this.logs = List.copyOf(logs);
    }

    static LinaServeException of(Map<String, Object> error) {
        long rpcCode = Json.integer(error, "code", 0);
        String message = Json.string(error, "message");
        Map<String, Object> data = Json.object(error == null ? null : error.get("data"));
        String code = Json.string(data, "code");
        String kind = Json.string(data, "kind");
        if (kind == null) {
            kind = rpcCode == 1 ? "runtime" : "argument";
        }
        String detail = Json.string(data, "message");
        return new LinaServeException(rpcCode, code != null ? code : PROTOCOL_CODE, kind,
                detail != null ? detail : message != null ? message : "lina serve error",
                Json.string(data, "module"), Json.string(data, "help"), Json.string(data, "rendered"),
                (int) Json.integer(data, "line", 0), (int) Json.integer(data, "column", 0),
                Json.string(data, "data_path"),
                data == null ? List.of() : ServeLog.list(data.get("logs")));
    }

    /** The JSON-RPC error code: {@code 1} for script errors, negative for protocol errors. */
    public long rpcCode() {
        return rpcCode;
    }

    /** What a failed run logged before it failed; empty for other errors. */
    public List<ServeLog> logs() {
        return logs == null ? List.of() : logs;
    }
}
