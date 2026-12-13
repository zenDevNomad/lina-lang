package de.ralsr.lina;

import java.nio.charset.StandardCharsets;
import java.util.Objects;

/**
 * An input of a run: bytes in a data format and its media type. The bytes
 * are not copied; do not change the array while a run uses it.
 */
public final class LinaInput {
    private final byte[] bytes;
    private final String mediaType;

    private LinaInput(byte[] bytes, String mediaType) {
        this.bytes = Objects.requireNonNull(bytes, "bytes");
        this.mediaType = mediaType;
    }

    /**
     * Bytes in the format {@code mediaType}, such as {@code application/json}
     * or {@code application/xml; charset=UTF-8}. With a null media type the
     * script's {@code input} directive must declare one.
     */
    public static LinaInput of(byte[] bytes, String mediaType) {
        return new LinaInput(bytes, mediaType);
    }

    /** Text in the format {@code mediaType}, encoded as UTF-8. */
    public static LinaInput of(String text, String mediaType) {
        return new LinaInput(text.getBytes(StandardCharsets.UTF_8), mediaType);
    }

    /** JSON text. */
    public static LinaInput json(String json) {
        return of(json, "application/json");
    }

    /**
     * A Java object as a native value, without a data format: maps,
     * collections, strings, numbers, booleans, {@code null}, byte arrays and
     * {@code java.time} values keep their Lina types. See {@link LinaValues}
     * for the mapping. A media type the script declares for the input does
     * not apply.
     *
     * @throws IllegalArgumentException when the object refers to itself or
     *     nests too deeply
     */
    public static LinaInput value(Object value) {
        return new LinaInput(LinaValues.encode(value), LinaValues.MEDIA_TYPE);
    }

    /** Whether this input is a native value ({@link #value(Object)}). */
    public boolean isValue() {
        return LinaValues.MEDIA_TYPE.equals(mediaType);
    }

    public byte[] bytes() {
        return bytes;
    }

    public String mediaType() {
        return mediaType;
    }

    @Override
    public String toString() {
        return "LinaInput[" + bytes.length + " bytes, " + mediaType + "]";
    }
}
