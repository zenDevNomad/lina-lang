package de.ralsr.lina;

/**
 * Receives a script's {@code log} output. Called on the thread running the
 * script, while the run is in progress. {@code text} is the logged value in
 * the Lina format ({@code application/lina}). Exceptions thrown here are ignored.
 */
@FunctionalInterface
public interface LinaLogger {
    void log(LinaLogLevel level, String prefix, String text);

    /** Logs to the {@link System.Logger} named {@code de.ralsr.lina.script}. */
    static LinaLogger system() {
        return SystemLogger.INSTANCE;
    }

    /** Discards log output. */
    static LinaLogger none() {
        return (level, prefix, text) -> {};
    }

    final class SystemLogger implements LinaLogger {
        static final SystemLogger INSTANCE = new SystemLogger();
        private final System.Logger logger = System.getLogger("de.ralsr.lina.script");

        private SystemLogger() {}

        @Override
        public void log(LinaLogLevel level, String prefix, String text) {
            System.Logger.Level target = switch (level) {
                case DEBUG -> System.Logger.Level.DEBUG;
                case INFO -> System.Logger.Level.INFO;
                case WARN -> System.Logger.Level.WARNING;
                case ERROR -> System.Logger.Level.ERROR;
            };
            if (logger.isLoggable(target)) {
                logger.log(target, prefix == null || prefix.isEmpty() ? text : prefix + " - " + text);
            }
        }
    }
}
