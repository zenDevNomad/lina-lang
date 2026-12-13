package de.ralsr.lina.internal;

import java.io.IOException;
import java.io.InputStream;
import java.lang.foreign.Arena;
import java.lang.foreign.SymbolLookup;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Locale;

/**
 * Finds and loads {@code lina_capi}: the library bundled in the jar, so that the binding never
 * runs a stale or foreign build found on the system's library path. In order:
 *
 * <ol>
 *   <li>the file named by the system property {@code lina.native.path};
 *   <li>the file named by the environment variable {@code LINA_NATIVE_PATH};
 *   <li>the classpath resource {@code /de/ralsr/lina/native/<os>-<arch>/liblina_capi.<ext>},
 *       extracted to a temporary file.
 * </ol>
 *
 * <p>{@code java.library.path}, and with it {@code LD_LIBRARY_PATH} and the macOS equivalents,
 * is never searched.
 */
public final class NativeLibrary {
    private NativeLibrary() {}

    public static final String PATH_PROPERTY = "lina.native.path";
    public static final String PATH_VARIABLE = "LINA_NATIVE_PATH";
    public static final String LIBRARY = "lina_capi";

    /** The file name of the library on this OS, such as {@code liblina_capi.dylib}. */
    public static String fileName() {
        return System.mapLibraryName(LIBRARY);
    }

    /** This platform as {@code <os>-<arch>}, such as {@code darwin-aarch64}. */
    public static String platform() {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String arch = System.getProperty("os.arch", "").toLowerCase(Locale.ROOT);
        String osName = os.contains("mac") || os.contains("darwin") ? "darwin"
                : os.contains("win") ? "windows"
                : os.contains("linux") ? "linux"
                : os.replaceAll("[^a-z0-9]", "");
        String archName = switch (arch) {
            case "aarch64", "arm64" -> "aarch64";
            case "amd64", "x86_64", "x64" -> "x86_64";
            default -> arch.replaceAll("[^a-z0-9_]", "");
        };
        return osName + "-" + archName;
    }

    /** The classpath resource holding the library for this platform. */
    public static String resourceName() {
        return "de/ralsr/lina/native/" + platform() + "/" + fileName();
    }

    /** Loads the library once per call; callers cache the lookup. */
    public static SymbolLookup load() {
        Path path = locate();
        return SymbolLookup.libraryLookup(path, Arena.global());
    }

    private static Path locate() {
        return locate(System.getProperty(PATH_PROPERTY), System.getenv(PATH_VARIABLE));
    }

    /**
     * The library to load, given the values of {@code lina.native.path} and {@code
     * LINA_NATIVE_PATH} (either may be null): the first that is set, else the bundled one.
     */
    public static Path locate(String property, String variable) {
        Path explicit = explicit(PATH_PROPERTY, property);
        if (explicit == null) {
            explicit = explicit(PATH_VARIABLE, variable);
        }
        return explicit != null ? explicit : extract();
    }

    /** The file an override names, or null when {@code value} is unset or blank. */
    private static Path explicit(String name, String value) {
        if (value == null || value.isBlank()) {
            return null;
        }
        Path path = Path.of(value);
        if (!Files.isRegularFile(path)) {
            throw new UnsatisfiedLinkError(name + " names " + path + ", which is not a file");
        }
        return path;
    }

    private static Path extract() {
        String resource = resourceName();
        ClassLoader loader = NativeLibrary.class.getClassLoader();
        try (InputStream in = loader == null
                ? ClassLoader.getSystemResourceAsStream(resource)
                : loader.getResourceAsStream(resource)) {
            if (in == null) {
                throw new UnsatisfiedLinkError("No Lina native library for " + platform()
                        + ": add a lina-java jar that contains " + resource + ", or name the library with -D"
                        + PATH_PROPERTY + "=/path/to/" + fileName() + " or " + PATH_VARIABLE);
            }
            Path dir = Files.createTempDirectory("lina-native");
            Path file = dir.resolve(fileName());
            // Deleted on exit in the reverse order of registration: the
            // file, then its directory, which must be empty by then.
            dir.toFile().deleteOnExit();
            file.toFile().deleteOnExit();
            Files.copy(in, file, StandardCopyOption.REPLACE_EXISTING);
            return file;
        } catch (IOException e) {
            UnsatisfiedLinkError error = new UnsatisfiedLinkError("Cannot extract " + resource + ": " + e);
            error.initCause(e);
            throw error;
        }
    }
}
