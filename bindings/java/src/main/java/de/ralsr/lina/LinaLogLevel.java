package de.ralsr.lina;

/** Levels of {@code log} output. */
public enum LinaLogLevel {
    DEBUG,
    INFO,
    WARN,
    ERROR;

    /** The level of a C ABI code ({@code LINA_LOG_*}): 0 debug, 1 info, 2 warn, 3 error. */
    public static LinaLogLevel of(int code) {
        return switch (code) {
            case 0 -> DEBUG;
            case 2 -> WARN;
            case 3 -> ERROR;
            default -> INFO;
        };
    }
}
