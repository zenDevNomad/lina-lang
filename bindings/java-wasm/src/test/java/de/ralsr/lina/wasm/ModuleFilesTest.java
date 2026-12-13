package de.ralsr.lina.wasm;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

/** The files a WebAssembly engine reads into memory: those inside its module roots, and nothing else. */
@DisabledOnOs(value = OS.WINDOWS, disabledReason = "symbolic links need a privilege on Windows")
class ModuleFilesTest {
    @Test
    void linksLeadingOutOfTheRootAreLeftOut(@TempDir Path dir) throws IOException {
        Path root = Files.createDirectories(dir.resolve("root"));
        Path outside = Files.createDirectories(dir.resolve("outside"));
        Files.writeString(outside.resolve("secret.txt"), "secret");
        Files.writeString(root.resolve("ok.txt"), "ok");
        Files.createDirectories(root.resolve("sub"));
        Files.writeString(root.resolve("sub/inner.txt"), "inner");
        Files.createSymbolicLink(root.resolve("out.txt"), Path.of("../outside/secret.txt"));
        Files.createSymbolicLink(root.resolve("absolute.txt"), root.resolve("ok.txt").toAbsolutePath());
        Files.createSymbolicLink(root.resolve("outdir"), Path.of("../outside"));
        Files.createSymbolicLink(root.resolve("in.txt"), Path.of("sub/inner.txt"));

        Map<String, byte[]> files = ModuleFiles.read(List.of(root));

        assertFalse(files.containsKey("out.txt"));
        // Absolute links are refused even when they point inside the root, as on the FFM backend.
        assertFalse(files.containsKey("absolute.txt"));
        assertFalse(files.containsKey("outdir/secret.txt"));
        assertArrayEquals("ok".getBytes(StandardCharsets.UTF_8), files.get("ok.txt"));
        assertArrayEquals("inner".getBytes(StandardCharsets.UTF_8), files.get("in.txt"));
        assertArrayEquals("inner".getBytes(StandardCharsets.UTF_8), files.get("sub/inner.txt"));
    }
}
