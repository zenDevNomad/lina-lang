package de.ralsr.lina.serve;

import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.nio.file.Files;
import java.nio.file.Path;

/** Locates the {@code lina} executable the build made for these tests. */
final class ServeTestSupport {
    private ServeTestSupport() {}

    static final String DOUBLE = "%lina 0.1\noutput application/json\n---\npayload map $ * 2";
    static final String BROKEN = "%lina 0.1\noutput application/json\n---\n{ a: ";
    /** About 10^8 calls: runs for minutes unless stopped. */
    static final String SPIN = "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)";

    /** The executable, or the test is skipped when it was not built. */
    static Path binary() {
        String configured = System.getProperty("lina.serve.binary");
        if (configured == null || configured.isBlank()) {
            configured = System.getenv("LINA_BINARY");
        }
        assumeTrue(configured != null && !configured.isBlank(), "lina.serve.binary is not set");
        Path path = Path.of(configured);
        assumeTrue(Files.isExecutable(path), "no lina executable at " + path);
        return path;
    }

    static String compact(String text) {
        return text.replaceAll("\\s+", "");
    }
}
