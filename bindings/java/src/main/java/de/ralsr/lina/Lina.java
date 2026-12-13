package de.ralsr.lina;

import java.nio.file.Path;
import java.util.List;

/**
 * Entry point: creates engines.
 *
 * <pre>{@code
 * try (LinaEngine engine = Lina.engine();
 *      LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\n{ name: payload.name }")) {
 *     LinaResult result = script.run(LinaInput.json("{\"name\": \"Ada\"}"));
 *     System.out.println(result.text());
 * }
 * }</pre>
 *
 * <p>The native library {@code lina_capi} is loaded on first use from the
 * classpath resource {@code /de/ralsr/lina/native/<os>-<arch>/liblina_capi.<ext>}
 * in the jar, unless the system property {@code lina.native.path} or the
 * environment variable {@code LINA_NATIVE_PATH} names another file.
 * Run the JVM with {@code --enable-native-access=ALL-UNNAMED}.
 */
public final class Lina {
    private Lina() {}

    /** An engine whose scripts can import only the standard library. */
    public static LinaEngine engine() {
        return new LinaEngine(List.of());
    }

    /**
     * An engine whose scripts can also import modules from files under
     * {@code moduleRoots}. Nothing outside the roots can be read.
     */
    public static LinaEngine engine(Path... moduleRoots) {
        return new LinaEngine(List.of(moduleRoots));
    }

    /** As {@link #engine(Path...)}. */
    public static LinaEngine engine(List<Path> moduleRoots) {
        return new LinaEngine(List.copyOf(moduleRoots));
    }

    /**
     * A builder for engines with module roots, module resolvers or another
     * backend: {@code Lina.builder().moduleRoots(dir).build()}.
     */
    public static LinaEngine.Builder builder() {
        return new LinaEngine.Builder();
    }

    /** The Lina version of the default backend ({@link Backend#fromSystemProperty()}), such as {@code 0.1.0}. */
    public static String version() {
        return Backend.fromSystemProperty().implementation().version();
    }
}
