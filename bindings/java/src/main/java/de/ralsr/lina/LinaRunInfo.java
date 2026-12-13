package de.ralsr.lina;

/**
 * How a run that wrote to an {@link java.io.OutputStream} went.
 *
 * @param mediaType the media type of the output, such as {@code application/json}
 * @param streamed whether the payload was read record by record; false when
 *     the script does not stream and the whole payload was read first
 */
public record LinaRunInfo(String mediaType, boolean streamed) {}
