package de.ralsr.lina;

import java.nio.charset.Charset;
import java.nio.charset.IllegalCharsetNameException;
import java.nio.charset.StandardCharsets;
import java.nio.charset.UnsupportedCharsetException;
import java.util.Locale;

/** The output of a run: bytes in the script's output format. */
public final class LinaResult {
    private final byte[] bytes;
    private final String mediaType;

    LinaResult(byte[] bytes, String mediaType) {
        this.bytes = bytes;
        this.mediaType = mediaType;
    }

    /**
     * A result of {@code bytes} in {@code mediaType}; for backends
     * ({@link de.ralsr.lina.spi}). The array is not copied.
     */
    public static LinaResult of(byte[] bytes, String mediaType) {
        return new LinaResult(java.util.Objects.requireNonNull(bytes, "bytes"), mediaType);
    }

    /** The output bytes. The array belongs to the caller. */
    public byte[] bytes() {
        return bytes;
    }

    /** The output media type, such as {@code application/json}. */
    public String mediaType() {
        return mediaType;
    }

    /** Whether the output is a native value: the script writes {@code application/java}. */
    public boolean isValue() {
        return LinaValues.MEDIA_TYPE.equals(mediaType);
    }

    /**
     * The output as Java objects, for a script that writes
     * {@code application/java} (see {@link LinaValues} for the mapping).
     *
     * @throws IllegalStateException when the output is bytes in a data
     *     format; use {@link #bytes()} or {@link #text()}
     */
    public Object value() {
        if (!isValue()) {
            throw new IllegalStateException("the output is " + mediaType + ", not a native value;"
                    + " use bytes() or text(), or LinaScript.evaluate");
        }
        return LinaValues.decode(bytes);
    }

    /** The output decoded with the media type's {@code charset}, else UTF-8. */
    public String text() {
        return new String(bytes, charset());
    }

    /** The {@code charset} parameter of the media type, else UTF-8. */
    public Charset charset() {
        if (mediaType != null) {
            for (String parameter : mediaType.split(";")) {
                String[] pair = parameter.trim().split("=", 2);
                if (pair.length == 2 && pair[0].trim().toLowerCase(Locale.ROOT).equals("charset")) {
                    try {
                        return Charset.forName(pair[1].trim().replace("\"", ""));
                    } catch (IllegalCharsetNameException | UnsupportedCharsetException e) {
                        break;
                    }
                }
            }
        }
        return StandardCharsets.UTF_8;
    }

    @Override
    public String toString() {
        return "LinaResult[" + bytes.length + " bytes, " + mediaType + "]";
    }
}
