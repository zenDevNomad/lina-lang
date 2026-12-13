package de.ralsr.lina.serve;

import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;

/** What a run on a {@code lina serve} worker wrote. */
public final class ServeResult {
    private final byte[] bytes;
    private final String mediaType;
    private final List<ServeLog> logs;

    ServeResult(byte[] bytes, String mediaType, List<ServeLog> logs) {
        this.bytes = bytes;
        this.mediaType = mediaType;
        this.logs = List.copyOf(logs);
    }

    /** The output in the script's output format. The array is not copied. */
    public byte[] bytes() {
        return bytes;
    }

    /** The output's media type, such as {@code application/json}. */
    public String mediaType() {
        return mediaType;
    }

    /** The entries the script logged, in order. */
    public List<ServeLog> logs() {
        return logs;
    }

    /** The output decoded with the media type's {@code charset}, else UTF-8. */
    public String text() {
        return new String(bytes, charset(mediaType));
    }

    static Charset charset(String mediaType) {
        if (mediaType != null) {
            for (String parameter : mediaType.split(";")) {
                String[] pair = parameter.trim().split("=", 2);
                if (pair.length == 2 && pair[0].trim().toLowerCase(Locale.ROOT).equals("charset")) {
                    try {
                        return Charset.forName(pair[1].trim().replace("\"", ""));
                    } catch (RuntimeException unknown) {
                        return StandardCharsets.UTF_8;
                    }
                }
            }
        }
        return StandardCharsets.UTF_8;
    }

    @Override
    public String toString() {
        return "ServeResult[" + bytes.length + " bytes, " + mediaType + "]";
    }
}
