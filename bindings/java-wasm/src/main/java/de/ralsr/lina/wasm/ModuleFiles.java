package de.ralsr.lina.wasm;

import de.ralsr.lina.LinaException;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;

/**
 * The files under an engine's module roots, read when the engine is built:
 * the WebAssembly module has no file system, so its engines get them in
 * memory. The {@code .lina} files are the modules, and every file is on the
 * classpath of the engine's scripts ({@code readUrl("classpath://…")}), as
 * the module roots are on the FFM backend.
 */
final class ModuleFiles {
    private ModuleFiles() {}

    /** Files larger than this are left out. */
    private static final long MAX_FILE = 16L * 1024 * 1024;

    /**
     * Every regular file, by its path relative to its root ({@code lib/Fees.lina}); the first root wins.
     * A {@code .lina} file must be UTF-8. As on the FFM backend, a symbolic link counts only when it is
     * relative and leads to a regular file inside the same root; links to directories are not followed.
     */
    static Map<String, byte[]> read(List<Path> roots) {
        Map<String, byte[]> files = new LinkedHashMap<>();
        for (Path root : roots) {
            if (!Files.isDirectory(root)) {
                continue;
            }
            try (Stream<Path> walk = Files.walk(root)) {
                Path realRoot = root.toRealPath();
                for (Path file : (Iterable<Path>) walk::iterator) {
                    Path target = inside(realRoot, file);
                    if (target == null || Files.size(target) > MAX_FILE) {
                        continue;
                    }
                    String relative = root.relativize(file).toString().replace('\\', '/');
                    if (!files.containsKey(relative)) {
                        files.put(relative, content(target, file));
                    }
                }
            } catch (UncheckedIOException e) {
                throw unreadable(root, e.getCause());
            } catch (IOException e) {
                throw unreadable(root, e);
            }
        }
        return Collections.unmodifiableMap(files);
    }

    /**
     * The real path of {@code file} if it is a regular file inside {@code realRoot}, or a relative link to
     * one; otherwise null.
     */
    private static Path inside(Path realRoot, Path file) throws IOException {
        if (Files.isSymbolicLink(file) && Files.readSymbolicLink(file).isAbsolute()) {
            return null;
        }
        if (!Files.isRegularFile(file)) {
            return null;
        }
        Path real = file.toRealPath();
        return real.startsWith(realRoot) ? real : null;
    }

    private static byte[] content(Path target, Path file) throws IOException {
        // The target has no links left; one put in its place since is not followed.
        byte[] bytes;
        try (var channel = Files.newByteChannel(target, LinkOption.NOFOLLOW_LINKS)) {
            bytes = java.nio.channels.Channels.newInputStream(channel).readNBytes((int) MAX_FILE + 1);
        }
        if (bytes.length > MAX_FILE) {
            throw new IOException(file.getFileName() + " grew beyond " + MAX_FILE + " bytes while it was read");
        }
        if (file.getFileName().toString().endsWith(".lina")) {
            try {
                StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(bytes));
            } catch (CharacterCodingException e) {
                throw new IOException(file + " is not valid UTF-8", e);
            }
        }
        return bytes;
    }

    private static LinaException unreadable(Path root, IOException e) {
        String message = "cannot read the modules under " + root + ": " + e.getMessage();
        return new LinaException("LI001", "io", message, "", null, "error[LI001]: " + message + "\n", 0, 0);
    }
}
