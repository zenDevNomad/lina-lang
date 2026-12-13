package de.ralsr.lina;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;

/**
 * Programs compiled ahead of time, such as by the Quarkus extensions at
 * build time. A program is a class path resource named after the SHA-256 of
 * the script's source, {@code META-INF/lina/compiled/<sha256>.bin}, holding
 * what {@link LinaScript#toBytes()} wrote. A script whose source has such a
 * resource is loaded instead of compiled; a program written by another Lina
 * version (or damaged) is ignored and the script is compiled.
 */
public final class LinaPrograms {
    private LinaPrograms() {}

    /** The class path directory of compiled programs. */
    public static final String DIRECTORY = "META-INF/lina/compiled/";

    /** The resource name of the compiled program of {@code source}. */
    public static String resourceName(String source) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(source.getBytes(StandardCharsets.UTF_8));
            return DIRECTORY + HexFormat.of().formatHex(digest) + ".bin";
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("SHA-256 is not available", e);
        }
    }

    /** Loads a saved program when available. Any compilation uses the specified time and memory limits. */
    public static LinaScript loadOrCompile(LinaEngine engine, String source, String name, LinaLimits limits) {
        byte[] program = find(source);
        if (program != null) {
            try {
                return engine.load(program);
            } catch (LinaException e) {
                // Another Lina version or a damaged resource: compile instead.
            }
        }
        return engine.compile(source, name, limits);
    }

    private static byte[] find(String source) {
        String resource = resourceName(source);
        ClassLoader loader = Thread.currentThread().getContextClassLoader();
        if (loader == null) {
            loader = LinaPrograms.class.getClassLoader();
        }
        try (InputStream in = loader.getResourceAsStream(resource)) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            return null;
        }
    }
}
