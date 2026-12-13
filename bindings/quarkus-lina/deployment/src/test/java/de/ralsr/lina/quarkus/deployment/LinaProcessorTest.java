package de.ralsr.lina.quarkus.deployment;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.io.IOException;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class LinaProcessorTest {
    /**
     * A packaged build presents the application's resources as an archive,
     * whose root is {@code /} in a file system the native library cannot
     * read: the module must still be found, and nothing under the real
     * {@code /} must be.
     */
    @Test
    void compilesScriptsThatImportModulesFromAnArchivedRoot(@TempDir Path dir) throws IOException {
        Path archive = dir.resolve("app.jar");
        try (FileSystem zip = FileSystems.newFileSystem(URI.create("jar:" + archive.toUri()), Map.of("create", "true"))) {
            Path shop = Files.createDirectories(zip.getPath("/shop"));
            Files.writeString(shop.resolve("Tax.lina"), "%lina 0.1\nexport var tax = (x) -> x / 5",
                    StandardCharsets.UTF_8);
            Path transforms = Files.createDirectories(zip.getPath("/transforms"));
            Files.writeString(transforms.resolve("invoice.lina"),
                    "%lina 0.1\nimport * from shop::Tax\n---\ntax(payload)", StandardCharsets.UTF_8);
        }
        try (FileSystem zip = FileSystems.newFileSystem(archive)) {
            List<Path> roots = List.of(zip.getPath("/"));
            TreeMap<String, Path> scripts = LinaProcessor.findScripts(roots, List.of("transforms/**.lina"), List.of());
            assertEquals(List.of("transforms/invoice.lina"), List.copyOf(scripts.keySet()));
            assertEquals(1, LinaProcessor.compileAll(roots, scripts).size());
        }
    }
}
