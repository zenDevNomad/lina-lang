package de.ralsr.lina;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.net.URL;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/**
 * Finds the modules scripts import by name ({@code import * from
 * acme::billing::Fees}) somewhere other than the engine's module roots: the
 * class path, a database, a configuration service. Add resolvers with
 * {@link LinaEngine.Builder#moduleResolver(LinaModuleResolver)}; an engine
 * asks them after the bundled standard library and before its module
 * roots, in the order they were added.
 *
 * <p>Resolvers are called on the thread that compiles, possibly from many
 * threads at once, so they must be thread-safe. Compiled programs
 * ({@link LinaScript#toBytes()}) hold their modules; loading one asks no
 * resolver.
 */
@FunctionalInterface
public interface LinaModuleResolver {
    /**
     * The module {@code path}, such as {@code acme::billing::Fees}, or null
     * when this resolver does not have it and the next place should be
     * searched.
     *
     * @throws Exception to fail the import; the exception's message becomes
     *     the compile error's
     */
    LinaModule resolve(String path) throws Exception;

    /**
     * Modules on the class path of the thread's context class loader (else
     * this class's loader), as {@link #classpath(ClassLoader, String...)}.
     */
    static LinaModuleResolver classpath(String... prefixes) {
        ClassLoader loader = Thread.currentThread().getContextClassLoader();
        return classpath(loader == null ? LinaModuleResolver.class.getClassLoader() : loader, prefixes);
    }

    /**
     * Modules on a class path: {@code acme::billing::Fees} is the resource
     * {@code <prefix>/acme/billing/Fees.lina}, tried under each prefix in
     * turn. Without prefixes the resources are looked up at the root. A
     * prefix such as {@code "lina"} or
     * {@code "META-INF/lina"} keeps scripts away from the rest of the class
     * path. Path segments that are not plain names ({@code ..}, empty, with
     * {@code /}) never match. Sources must be UTF-8.
     */
    static LinaModuleResolver classpath(ClassLoader loader, String... prefixes) {
        Objects.requireNonNull(loader, "loader");
        List<String> roots = new ArrayList<>();
        for (String prefix : prefixes.length == 0 ? new String[] {""} : prefixes) {
            String trimmed = Objects.requireNonNull(prefix, "prefix").replaceAll("^/+|/+$", "");
            roots.add(trimmed.isEmpty() ? "" : trimmed + "/");
        }
        return path -> {
            String[] segments = path.split("::", -1);
            for (String segment : segments) {
                if (segment.isEmpty() || segment.equals(".") || segment.equals("..") || segment.contains("/")
                        || segment.contains("\\")) {
                    return null;
                }
            }
            String relative = String.join("/", segments);
            for (String root : roots) {
                URL resource = loader.getResource(root + relative + ".lina");
                if (resource != null) {
                    return LinaModule.of(read(resource));
                }
            }
            return null;
        };
    }

    private static String read(URL resource) throws IOException {
        byte[] bytes;
        try (InputStream in = resource.openStream()) {
            bytes = in.readAllBytes();
        } catch (UncheckedIOException e) {
            throw e.getCause();
        }
        try {
            return StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes))
                    .toString();
        } catch (CharacterCodingException e) {
            throw new IOException(resource + " is not valid UTF-8", e);
        }
    }
}
