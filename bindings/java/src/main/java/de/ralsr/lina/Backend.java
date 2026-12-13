package de.ralsr.lina;

import de.ralsr.lina.spi.LinaBackend;
import java.util.Locale;
import java.util.ServiceLoader;

/**
 * Where Lina runs. Choose one per engine with
 * {@link LinaEngine.Builder#backend(Backend)}, or for every engine that does
 * not choose with the system property {@code lina.backend} ({@code ffm} or
 * {@code wasm}). The default is {@link #FFM}.
 */
public enum Backend {
    /**
     * The native library {@code lina_capi} through the Foreign Function and
     * Memory API: the fastest, with the full default limits. Needs
     * {@code --enable-native-access} and a library for the platform.
     */
    FFM("ffm"),
    /**
     * The WebAssembly build of Lina in Chicory, a pure-Java WebAssembly
     * runtime, compiled to JVM bytecode at build time. Needs
     * {@code de.ralsr.lina:lina-java-wasm} on the class path, no native library
     * and no native access, so it also runs where FFM cannot (a native image
     * without FFM support, restricted JVMs). Slower than {@link #FFM}; see
     * the hosts documentation for the trade-offs.
     */
    WASM("wasm");

    /** The system property that selects the default backend. */
    public static final String PROPERTY = "lina.backend";

    private final String id;
    private volatile LinaBackend implementation;

    Backend(String id) {
        this.id = id;
    }

    /** The backend's name, as the system property spells it: {@code ffm}, {@code wasm}. */
    public String id() {
        return id;
    }

    /**
     * The backend the system property {@code lina.backend} selects, else
     * {@link #FFM}.
     *
     * @throws IllegalArgumentException when the property names no backend
     */
    public static Backend fromSystemProperty() {
        String value = System.getProperty(PROPERTY);
        if (value == null || value.isBlank()) {
            return FFM;
        }
        String wanted = value.trim().toLowerCase(Locale.ROOT);
        for (Backend backend : values()) {
            if (backend.id.equals(wanted)) {
                return backend;
            }
        }
        throw new IllegalArgumentException("unknown Lina backend `" + value + "` in -D" + PROPERTY
                + "; use ffm or wasm");
    }

    /** Whether the backend can be used: its classes are on the class path. */
    public boolean isAvailable() {
        try {
            implementation();
            return true;
        } catch (IllegalStateException e) {
            return false;
        }
    }

    LinaBackend implementation() {
        LinaBackend current = implementation;
        if (current == null) {
            synchronized (this) {
                current = implementation;
                if (current == null) {
                    current = this == FFM ? new FfmBackend() : find(id);
                    implementation = current;
                }
            }
        }
        return current;
    }

    private static LinaBackend find(String id) {
        for (LinaBackend backend : ServiceLoader.load(LinaBackend.class, Backend.class.getClassLoader())) {
            if (backend.name().equals(id)) {
                return backend;
            }
        }
        ClassLoader context = Thread.currentThread().getContextClassLoader();
        if (context != null && context != Backend.class.getClassLoader()) {
            for (LinaBackend backend : ServiceLoader.load(LinaBackend.class, context)) {
                if (backend.name().equals(id)) {
                    return backend;
                }
            }
        }
        throw new IllegalStateException("the Lina backend `" + id + "` is not on the class path; add the"
                + " dependency de.ralsr.lina:lina-java-" + id);
    }
}
