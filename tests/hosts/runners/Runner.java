import de.ralsr.lina.Backend;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;

import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.time.Duration;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Runs corpus cases through lina-java for {@code xtask hosts}:
 * {@code java -cp <class path> Runner.java ffm|wasm}. Reads one JSON request
 * per line on standard input and writes one JSON response per line; the
 * protocol is described in xtask/src/hosts.rs.
 *
 * <p>The module roots are the request's {@code roots}, absolute paths. The
 * case's limits become {@link LinaLimits}; a case that streams passes
 * {@code payload} to the streaming {@code run} as an {@code InputStream}.
 * What the script logs goes to the default logger, so it is written as
 * {@code lina run} writes it.
 * Cases run on a thread with a large stack, as a host gives one to scripts
 * nested too deeply for a default thread to compile (docs/hosts.md,
 * Threading).
 */
public final class Runner {
    /** The stack of the thread that runs the cases. */
    static final long STACK_SIZE = 256L << 20;

    public static void main(String[] args) throws Exception {
        Exception[] failure = new Exception[1];
        Thread thread = new Thread(null, () -> {
            try {
                serve(args);
            } catch (Exception error) {
                failure[0] = error;
            }
        }, "runner", STACK_SIZE);
        thread.start();
        thread.join();
        if (failure[0] != null) {
            throw failure[0];
        }
    }

    static void serve(String[] args) throws Exception {
        Backend backend = switch (args[0]) {
            case "ffm" -> Backend.FFM;
            case "wasm" -> Backend.WASM;
            default -> throw new IllegalArgumentException("unknown backend " + args[0]);
        };
        PrintStream out = new PrintStream(System.out, false, StandardCharsets.UTF_8);
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        try (LinaEngine shared = LinaEngine.builder().backend(backend).build()) {
            String line;
            while ((line = in.readLine()) != null) {
                if (line.isBlank()) {
                    continue;
                }
                @SuppressWarnings("unchecked")
                Map<String, Object> request = (Map<String, Object>) new Json(line).value();
                out.println(runCase(request, backend, shared));
                out.flush();
            }
        }
    }

    @SuppressWarnings("unchecked")
    static String runCase(Map<String, Object> request, Backend backend, LinaEngine shared) {
        String id = (String) request.get("id");
        Path dir = Path.of((String) request.get("dir"));
        Path[] roots = ((List<Object>) request.get("roots")).stream()
                .map(root -> Path.of((String) root))
                .toArray(Path[]::new);
        LinaEngine engine = roots.length == 0
                ? shared
                : LinaEngine.builder().backend(backend).moduleRoots(roots).build();
        try {
            Map<String, LinaInput> inputs = new LinkedHashMap<>();
            for (Object item : (List<Object>) request.get("inputs")) {
                Map<String, Object> input = (Map<String, Object>) item;
                byte[] bytes = Files.readAllBytes(dir.resolve((String) input.get("file")));
                inputs.put((String) input.get("name"), LinaInput.of(bytes, (String) input.get("mime")));
            }
            Map<String, String> params = new LinkedHashMap<>();
            for (Object pair : (List<Object>) request.get("params")) {
                List<Object> entry = (List<Object>) pair;
                params.put((String) entry.get(0), (String) entry.get(1));
            }
            inputs.put("params", LinaInput.value(params));
            LinaRunOptions options = LinaRunOptions.of(limits((Map<String, Object>) request.get("limits")));
            try (LinaScript script = engine.compile((String) request.get("script"), (String) request.get("name"))) {
                byte[] out;
                if (Boolean.TRUE.equals(request.get("stream"))) {
                    LinaInput payload = inputs.remove("payload");
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    script.run(inputs, new ByteArrayInputStream(payload.bytes()), payload.mediaType(), bytes, options);
                    out = bytes.toByteArray();
                } else {
                    LinaResult result = script.run(inputs, options);
                    out = result.bytes();
                }
                return "{\"id\":" + Json.quote(id) + ",\"out\":\""
                        + Base64.getEncoder().encodeToString(out) + "\"}";
            }
        } catch (LinaException error) {
            return "{\"id\":" + Json.quote(id) + ",\"code\":" + Json.quote(error.code())
                    + ",\"rendered\":" + Json.quote(error.rendered()) + "}";
        } catch (Exception | StackOverflowError error) {
            return "{\"id\":" + Json.quote(id) + ",\"code\":\"HOST\",\"rendered\":"
                    + Json.quote(error.getClass().getName() + ": " + error.getMessage()) + "}";
        } finally {
            if (engine != shared) {
                engine.close();
            }
        }
    }

    /** The limits a request passes. */
    static LinaLimits limits(Map<String, Object> limits) {
        LinaLimits.Builder builder = LinaLimits.builder();
        for (Map.Entry<String, Object> limit : limits.entrySet()) {
            long value = (Long) limit.getValue();
            switch (limit.getKey()) {
                case "maxCallDepth" -> builder.maxCallDepth(value);
                case "maxSteps" -> builder.maxSteps(value);
                case "maxStringBytes" -> builder.maxStringBytes(value);
                case "maxCollectionLen" -> builder.maxCollectionLen(value);
                case "maxOutputBytes" -> builder.maxOutputBytes(value);
                case "maxJsonDepth" -> builder.maxJsonDepth(value);
                case "maxMemoryBytes" -> builder.maxMemoryBytes(value);
                case "timeoutMs" -> builder.timeout(Duration.ofMillis(value));
                default -> throw new IllegalArgumentException("unknown limit " + limit.getKey());
            }
        }
        return builder.build();
    }

    /** Just enough JSON for the requests: objects, arrays, strings, whole numbers, booleans and null. */
    static final class Json {
        private final String text;
        private int at;

        Json(String text) {
            this.text = text;
        }

        Object value() {
            skip();
            char c = text.charAt(at);
            switch (c) {
                case '{' -> {
                    Map<String, Object> object = new LinkedHashMap<>();
                    at++;
                    skip();
                    if (text.charAt(at) == '}') {
                        at++;
                        return object;
                    }
                    while (true) {
                        skip();
                        String key = string();
                        skip();
                        expect(':');
                        object.put(key, value());
                        skip();
                        if (text.charAt(at++) == '}') {
                            return object;
                        }
                    }
                }
                case '[' -> {
                    List<Object> array = new ArrayList<>();
                    at++;
                    skip();
                    if (text.charAt(at) == ']') {
                        at++;
                        return array;
                    }
                    while (true) {
                        array.add(value());
                        skip();
                        if (text.charAt(at++) == ']') {
                            return array;
                        }
                    }
                }
                case '"' -> {
                    return string();
                }
                default -> {
                    for (Object literal : new Object[] {null, true, false}) {
                        String word = String.valueOf(literal);
                        if (text.startsWith(word, at)) {
                            at += word.length();
                            return literal;
                        }
                    }
                    if (c == '-' || Character.isDigit(c)) {
                        int start = at++;
                        while (at < text.length() && Character.isDigit(text.charAt(at))) {
                            at++;
                        }
                        return Long.parseLong(text.substring(start, at));
                    }
                    throw new IllegalArgumentException("unexpected JSON at " + at + ": " + c);
                }
            }
        }

        private String string() {
            expect('"');
            StringBuilder out = new StringBuilder();
            while (true) {
                char c = text.charAt(at++);
                if (c == '"') {
                    return out.toString();
                }
                if (c != '\\') {
                    out.append(c);
                    continue;
                }
                char escape = text.charAt(at++);
                switch (escape) {
                    case 'n' -> out.append('\n');
                    case 't' -> out.append('\t');
                    case 'r' -> out.append('\r');
                    case 'b' -> out.append('\b');
                    case 'f' -> out.append('\f');
                    case 'u' -> {
                        out.append((char) Integer.parseInt(text.substring(at, at + 4), 16));
                        at += 4;
                    }
                    default -> out.append(escape);
                }
            }
        }

        private void expect(char c) {
            if (text.charAt(at++) != c) {
                throw new IllegalArgumentException("expected " + c + " at " + (at - 1));
            }
        }

        private void skip() {
            while (at < text.length() && Character.isWhitespace(text.charAt(at))) {
                at++;
            }
        }

        static String quote(String value) {
            if (value == null) {
                return "null";
            }
            StringBuilder out = new StringBuilder("\"");
            for (int i = 0; i < value.length(); i++) {
                char c = value.charAt(i);
                switch (c) {
                    case '"' -> out.append("\\\"");
                    case '\\' -> out.append("\\\\");
                    case '\n' -> out.append("\\n");
                    case '\r' -> out.append("\\r");
                    case '\t' -> out.append("\\t");
                    default -> {
                        if (c < 0x20) {
                            out.append(String.format("\\u%04x", (int) c));
                        } else {
                            out.append(c);
                        }
                    }
                }
            }
            return out.append('"').toString();
        }
    }
}
