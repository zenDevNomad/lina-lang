package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.internal.NativeLibrary;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class NativeLibraryTest {
    @TempDir
    Path dir;

    @Test
    void loadsTheBundledLibraryWithoutAnOverride() {
        Path bundled = NativeLibrary.locate(null, " ");
        assertEquals(NativeLibrary.fileName(), bundled.getFileName().toString());
        assertTrue(Files.isRegularFile(bundled));
        // Extracted from the jar, not found on a library path.
        assertTrue(bundled.getParent().getFileName().toString().startsWith("lina-native"), bundled.toString());
    }

    @Test
    void theSystemPropertyWinsOverTheEnvironmentVariable() throws IOException {
        Path property = Files.createFile(dir.resolve("property-" + NativeLibrary.fileName()));
        Path variable = Files.createFile(dir.resolve("variable-" + NativeLibrary.fileName()));
        assertEquals(property, NativeLibrary.locate(property.toString(), variable.toString()));
        assertEquals(variable, NativeLibrary.locate(null, variable.toString()));
    }

    @Test
    void anOverrideThatIsNoFileFails() {
        Path missing = dir.resolve("missing");
        UnsatisfiedLinkError error =
                assertThrows(UnsatisfiedLinkError.class, () -> NativeLibrary.locate(null, missing.toString()));
        assertTrue(error.getMessage().contains(NativeLibrary.PATH_VARIABLE), error.getMessage());
    }
}
