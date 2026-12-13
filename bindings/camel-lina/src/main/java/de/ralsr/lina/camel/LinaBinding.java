package de.ralsr.lina.camel;

import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.LinaValues;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.time.ZoneId;
import java.time.temporal.Temporal;
import java.time.temporal.TemporalAmount;
import java.util.Calendar;
import java.util.Collection;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import org.apache.camel.Exchange;
import org.apache.camel.Message;
import org.apache.camel.NoTypeConversionAvailableException;

/**
 * Maps an exchange to script inputs:
 *
 * <ul>
 *   <li>the body is {@code payload}: a Java object (a map, collection, array,
 *       number, boolean or {@code java.time} value) as a native value, else its
 *       bytes, read in the media type of the {@code inputMediaType} option, else
 *       the {@code Content-Type} header (unless it is {@code application/java}
 *       or Lina's native value type), else the script's {@code input}
 *       directive, else JSON;
 *   <li>message headers are {@code headers};
 *   <li>exchange properties are {@code properties};
 *   <li>exchange variables are {@code variables}.
 * </ul>
 *
 * Header, property and variable values are native values (see
 * {@link LinaValues}). Only inputs the script refers to are built.
 */
public record LinaBinding(String inputMediaType, String headersInput, String propertiesInput, String variablesInput) {

    static final String DEFAULT_MEDIA_TYPE = "application/json";

    /** The media type a native result is given on the message. */
    public static final String JAVA_MEDIA_TYPE = "application/java";

    public static LinaBinding defaults() {
        return new LinaBinding(null, LinaConstants.HEADERS, LinaConstants.PROPERTIES, LinaConstants.VARIABLES);
    }

    public Map<String, LinaInput> inputs(Exchange exchange, LinaScript script) throws NoTypeConversionAvailableException {
        return inputs(exchange, script, true);
    }

    /**
     * The inputs; without {@code payload} when {@code withPayload} is false,
     * for a payload passed as a stream.
     */
    public Map<String, LinaInput> inputs(Exchange exchange, LinaScript script, boolean withPayload)
            throws NoTypeConversionAvailableException {
        Message message = exchange.getMessage();
        Map<String, LinaInput> inputs = new LinkedHashMap<>();
        if (withPayload && script.usesInput(LinaConstants.PAYLOAD)) {
            inputs.put(LinaConstants.PAYLOAD, payload(exchange, script));
        }
        if (uses(script, headersInput)) {
            inputs.put(headersInput, value(message.getHeaders()));
        }
        if (uses(script, propertiesInput)) {
            inputs.put(propertiesInput, value(exchange.getProperties()));
        }
        if (uses(script, variablesInput)) {
            inputs.put(variablesInput, value(exchange.hasVariables() ? exchange.getVariables() : Map.of()));
        }
        return inputs;
    }

    private static boolean uses(LinaScript script, String name) {
        return name != null && !name.isEmpty() && script.usesInput(name);
    }

    /**
     * A map as a native value. A value that cannot be converted (one that
     * refers to itself, or nests too deeply) is passed as its
     * {@code toString()}, so one odd header does not fail the exchange.
     */
    static LinaInput value(Map<String, ?> map) {
        try {
            return LinaInput.value(map);
        } catch (IllegalArgumentException e) {
            Map<String, Object> safe = new LinkedHashMap<>();
            map.forEach((key, item) -> {
                try {
                    LinaValues.encode(item);
                    safe.put(key, item);
                } catch (IllegalArgumentException odd) {
                    safe.put(key, String.valueOf(item));
                }
            });
            return LinaInput.value(safe);
        }
    }

    private LinaInput payload(Exchange exchange, LinaScript script) throws NoTypeConversionAvailableException {
        Message message = exchange.getMessage();
        Object body = message.getBody();
        if (body == null) {
            return LinaInput.of("null".getBytes(StandardCharsets.UTF_8), DEFAULT_MEDIA_TYPE);
        }
        if (isNative(body)) {
            return LinaInput.value(body);
        }
        byte[] bytes = body instanceof byte[] array
                ? array
                : exchange.getContext().getTypeConverter().mandatoryConvertTo(byte[].class, exchange, body);
        return LinaInput.of(bytes, mediaType(message, script));
    }

    /**
     * Whether a body is a Java object a script reads as a value: a map, collection, array (other than bytes or
     * characters), number, boolean, record or {@code java.time} value.
     */
    public static boolean isNative(Object body) {
        return body instanceof Map || body instanceof Collection
                || (body.getClass().isArray() && !(body instanceof byte[]) && !(body instanceof char[]))
                || body instanceof Number || body instanceof Boolean || body instanceof Record
                || body instanceof Temporal || body instanceof TemporalAmount || body instanceof ZoneId
                || body instanceof Date || body instanceof Calendar;
    }

    /**
     * The body as a stream when it is one and the script reads
     * {@code payload}, so it can be read record by record; else null.
     */
    public InputStream streamedPayload(Exchange exchange, LinaScript script) {
        Object body = exchange.getMessage().getBody();
        return body instanceof InputStream stream && script.usesInput(LinaConstants.PAYLOAD) ? stream : null;
    }

    /** The media type the body is read in. */
    public String mediaType(Message message, LinaScript script) {
        if (inputMediaType != null && !inputMediaType.isBlank()) {
            return inputMediaType;
        }
        String header = message.getHeader(Exchange.CONTENT_TYPE, String.class);
        if (header != null && !header.isBlank() && !isJava(header) && !isValue(header)) {
            return header;
        }
        for (LinaScript.Input input : script.inputs()) {
            if (input.name().equals(LinaConstants.PAYLOAD) && input.mediaType() != null) {
                return input.mediaType();
            }
        }
        return DEFAULT_MEDIA_TYPE;
    }

    private static boolean isJava(String mediaType) {
        return mediaType.toLowerCase(Locale.ROOT).strip().startsWith(JAVA_MEDIA_TYPE);
    }

    /**
     * Whether a media type is Lina's native value encoding, which the
     * engine decodes whatever the script's {@code input} directive declares.
     */
    private static boolean isValue(String mediaType) {
        return mediaType.toLowerCase(Locale.ROOT).strip().startsWith(LinaValues.MEDIA_TYPE);
    }

    /** Whether a media type is text, so results can be handed out as strings. */
    public static boolean isText(String mediaType) {
        if (mediaType == null) {
            return false;
        }
        String type = mediaType.toLowerCase(Locale.ROOT);
        int semicolon = type.indexOf(';');
        if (semicolon >= 0) {
            type = type.substring(0, semicolon);
        }
        type = type.trim();
        return type.startsWith("text/") || type.endsWith("json") || type.endsWith("xml") || type.endsWith("yaml")
                || type.equals("application/csv") || type.equals("application/lina")
                || type.equals("application/x-www-form-urlencoded") || type.equals("application/x-ndjson");
    }

    /**
     * The result as Java objects for a script that writes
     * {@code application/java}, as a String for text media types, else as
     * bytes.
     */
    public static Object value(LinaResult result) {
        if (result.isValue()) {
            return result.value();
        }
        return isText(result.mediaType()) ? result.text() : result.bytes();
    }

    /** The {@code Content-Type} of a result: {@code application/java} for a native value. */
    public static String contentType(LinaResult result) {
        return result.isValue() ? JAVA_MEDIA_TYPE : result.mediaType();
    }
}
