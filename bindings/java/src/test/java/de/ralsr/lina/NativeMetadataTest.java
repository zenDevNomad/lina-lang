package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.internal.Abi;
import de.ralsr.lina.internal.NativeImageMetadata;
import de.ralsr.lina.internal.NativeLibrary;
import java.io.File;
import java.io.IOException;
import java.lang.ref.Cleaner;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;

class NativeMetadataTest {
    static final Path METADATA =
            Path.of("src/main/resources/META-INF/native-image/de.ralsr.lina/lina-java/reachability-metadata.json");

    /** Regenerate with {@code mvn test -Dlina.updateMetadata=true}. */
    @Test
    void checkedInMetadataMatchesTheAbi() throws IOException {
        String expected = NativeImageMetadata.json();
        if (Boolean.getBoolean("lina.updateMetadata")) {
            Files.writeString(METADATA, expected, StandardCharsets.UTF_8);
        }
        assertEquals(expected, Files.readString(METADATA, StandardCharsets.UTF_8),
                "reachability-metadata.json is stale; run mvn test -Dlina.updateMetadata=true");
    }

    @Test
    void nativeImagePropertiesInitializeTheFfmClassesAtRunTime() throws IOException {
        String properties = Files.readString(METADATA.resolveSibling("native-image.properties"));
        String expected = "--initialize-at-run-time=" + String.join(",", NativeImageMetadata.RUNTIME_INITIALIZED);
        assertTrue(properties.contains(expected), properties);
        assertTrue(properties.contains("--enable-native-access=ALL-UNNAMED"), properties);
        assertTrue(properties.contains("--features=de.ralsr.lina.nativeimage.LinaNativeImageFeature"), properties);
    }

    /**
     * A static {@code Cleaner} starts a thread when its class initializes,
     * which a native image refuses at build time ("Detected a
     * java.lang.ref.Cleaner object in the image heap").
     */
    @Test
    void classesWithStaticCleanersInitializeAtRunTime() throws Exception {
        Path classes = Path.of("target/classes");
        List<String> missing = new ArrayList<>();
        try (Stream<Path> files = Files.walk(classes.resolve("de/ralsr/lina"))) {
            for (Path file : (Iterable<Path>) files.filter(f -> f.toString().endsWith(".class"))::iterator) {
                String name = classes.relativize(file).toString().replace(File.separatorChar, '.');
                name = name.substring(0, name.length() - ".class".length());
                Class<?> type = Class.forName(name, false, getClass().getClassLoader());
                for (Field field : type.getDeclaredFields()) {
                    if (Modifier.isStatic(field.getModifiers()) && field.getType() == Cleaner.class
                            && !NativeImageMetadata.RUNTIME_INITIALIZED.contains(name)) {
                        missing.add(name);
                    }
                }
            }
        }
        assertEquals(List.of(), missing, "classes with a static Cleaner missing from RUNTIME_INITIALIZED");
    }

    @Test
    void upcallTargetsExist() throws Exception {
        for (NativeImageMetadata.UpcallTarget target : NativeImageMetadata.UPCALL_TARGETS) {
            Class<?> type = Class.forName(target.type());
            Class<?>[] parameters = new Class<?>[target.parameters().size()];
            for (int i = 0; i < parameters.length; i++) {
                String name = target.parameters().get(i);
                parameters[i] = switch (name) {
                    case "int" -> int.class;
                    case "long" -> long.class;
                    default -> Class.forName(name);
                };
            }
            assertNotNull(type.getDeclaredMethod(target.method(), parameters));
        }
        for (String name : NativeImageMetadata.RUNTIME_INITIALIZED) {
            Class.forName(name, false, getClass().getClassLoader());
        }
    }

    @Test
    void layoutsMatchTheHeader() {
        assertEquals(152, Abi.RUN_OPTIONS.byteSize());
        assertEquals(16, Abi.PROPERTY.byteSize());
        assertEquals(32, Abi.INPUT.byteSize());
        assertEquals(32, Abi.READER.byteSize());
    }

    @Test
    void theJarBundlesTheLibraryForThisPlatform() {
        String resource = NativeLibrary.resourceName();
        assertTrue(resource.startsWith("de/ralsr/lina/native/"), resource);
        if (NativeLibrary.platform().equals("darwin-aarch64")) {
            assertNotNull(getClass().getClassLoader().getResource(resource), resource);
        }
    }
}
