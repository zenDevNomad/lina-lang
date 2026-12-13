package de.ralsr.lina.quarkus.deployment;

import de.ralsr.lina.Backend;
import de.ralsr.lina.Lina;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaModule;
import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.internal.NativeImageMetadata;
import de.ralsr.lina.quarkus.LinaEngineProducer;
import de.ralsr.lina.quarkus.LinaFixedConfig;
import de.ralsr.lina.quarkus.LinaHealthCheck;
import de.ralsr.lina.quarkus.LinaMetrics;
import de.ralsr.lina.quarkus.LinaScripts;
import io.quarkus.arc.deployment.AdditionalBeanBuildItem;
import io.quarkus.deployment.Capabilities;
import io.quarkus.deployment.Capability;
import io.quarkus.deployment.annotations.BuildProducer;
import io.quarkus.deployment.annotations.BuildStep;
import io.quarkus.deployment.builditem.ApplicationArchivesBuildItem;
import io.quarkus.deployment.builditem.FeatureBuildItem;
import io.quarkus.deployment.builditem.GeneratedResourceBuildItem;
import io.quarkus.deployment.builditem.HotDeploymentWatchedFileBuildItem;
import io.quarkus.deployment.builditem.ModuleEnableNativeAccessBuildItem;
import io.quarkus.deployment.builditem.nativeimage.NativeImageResourceBuildItem;
import io.quarkus.deployment.builditem.nativeimage.NativeImageSystemPropertyBuildItem;
import io.quarkus.deployment.builditem.nativeimage.RuntimeInitializedClassBuildItem;
import java.io.IOException;
import org.eclipse.microprofile.config.ConfigProvider;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.PathMatcher;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.stream.Stream;

/**
 * The build steps of {@code quarkus-lina}: the engine and scripts as beans,
 * metrics and a readiness check when the application has Micrometer or
 * SmallRye Health, native access and native-image setup, dev-mode reload,
 * and the compilation of every script at build time. {@code
 * camel-quarkus-lina} builds on these.
 */
public class LinaProcessor {
    static final String FEATURE = "lina";
    /** Lists the scripts compiled at build time, one resource path per line. */
    public static final String SCRIPT_LIST = "META-INF/lina/scripts.list";

    @BuildStep
    FeatureBuildItem feature() {
        return new FeatureBuildItem(FEATURE);
    }

    @BuildStep
    AdditionalBeanBuildItem beans() {
        return AdditionalBeanBuildItem.builder()
                .addBeanClasses(LinaEngineProducer.class, LinaScripts.class)
                .setUnremovable()
                .build();
    }

    /** {@link LinaMetrics} when the application has quarkus-micrometer. */
    @BuildStep
    void metrics(LinaBuildTimeConfig config, Capabilities capabilities, BuildProducer<AdditionalBeanBuildItem> beans) {
        if (config.metrics().enabled() && capabilities.isPresent(Capability.METRICS) && micrometerPresent()) {
            beans.produce(AdditionalBeanBuildItem.unremovableOf(LinaMetrics.class));
        }
    }

    /** Whether the metrics extension is Micrometer (SmallRye Metrics also provides the capability). */
    static boolean micrometerPresent() {
        try {
            Class.forName("io.micrometer.core.instrument.MeterRegistry", false,
                    Thread.currentThread().getContextClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }

    /** {@link LinaHealthCheck} when the application has quarkus-smallrye-health. */
    @BuildStep
    void health(LinaBuildTimeConfig config, Capabilities capabilities, BuildProducer<AdditionalBeanBuildItem> beans) {
        if (config.health().enabled() && capabilities.isPresent(Capability.SMALLRYE_HEALTH)) {
            beans.produce(AdditionalBeanBuildItem.unremovableOf(LinaHealthCheck.class));
        }
    }

    /**
     * JVM mode: Quarkus writes {@code Enable-Native-Access: ALL-UNNAMED} into
     * the runner manifest and adds {@code --enable-native-access=ALL-UNNAMED}
     * to the launch arguments it renders. The name is lina-java's
     * {@code Automatic-Module-Name}; on the class path it is unnamed. The
     * WebAssembly backend ({@code quarkus.lina.backend=wasm}) needs no native
     * access.
     */
    @BuildStep
    void nativeAccess(LinaFixedConfig fixed, BuildProducer<ModuleEnableNativeAccessBuildItem> access) {
        if (!usesWasm(fixed)) {
            access.produce(new ModuleEnableNativeAccessBuildItem("de.ralsr.lina"));
        }
    }

    /**
     * Native mode with the WebAssembly backend: tells lina-java's image
     * feature to leave the native library out of the image.
     */
    @BuildStep
    void nativeBackend(LinaFixedConfig fixed, BuildProducer<NativeImageSystemPropertyBuildItem> properties) {
        if (usesWasm(fixed)) {
            properties.produce(new NativeImageSystemPropertyBuildItem(Backend.PROPERTY, Backend.WASM.id()));
        }
    }

    static boolean usesWasm(LinaFixedConfig fixed) {
        return Backend.WASM.id().equalsIgnoreCase(fixed.backend().trim());
    }

    /**
     * Native mode: classes that create FFM handles, cleaners or loggers in
     * static initializers must initialize at run time. The FFM downcall and
     * upcall shapes and the native library come from lina-java's own
     * native-image metadata ({@code META-INF/native-image/de.ralsr.lina/lina-java}).
     */
    @BuildStep
    void runtimeInitialized(BuildProducer<RuntimeInitializedClassBuildItem> classes) {
        for (String name : NativeImageMetadata.RUNTIME_INITIALIZED) {
            classes.produce(new RuntimeInitializedClassBuildItem(name));
        }
    }

    /** Dev mode: editing a script restarts the application, so endpoints recompile it. */
    @BuildStep
    HotDeploymentWatchedFileBuildItem watchScripts() {
        return HotDeploymentWatchedFileBuildItem.builder()
                .setLocationPredicate(path -> path.endsWith(".lina"))
                .setRestartNeeded(true)
                .build();
    }

    /**
     * Compiles every script under the application's resource roots that
     * {@code quarkus.lina.validation.include} selects. Any compile error fails
     * the build, with the diagnostics of every failing script. All
     * {@code .lina} resources, the compiled programs and the script list are
     * added to native images.
     */
    @BuildStep
    void validateScripts(LinaBuildTimeConfig config, ApplicationArchivesBuildItem archives,
            BuildProducer<GeneratedResourceBuildItem> generated,
            BuildProducer<NativeImageResourceBuildItem> resources) {
        List<Path> roots = new ArrayList<>();
        archives.getRootArchive().getRootDirectories().forEach(roots::add);
        LinaBuildTimeConfig.Validation validation = config.validation();
        TreeMap<String, Path> scripts = findScripts(roots, validation.include(),
                validation.exclude().orElse(List.of()));
        TreeMap<String, Path> shipped = findScripts(roots, SCRIPT_GLOBS, List.of());
        shipped.putAll(scripts);
        if (!shipped.isEmpty()) {
            resources.produce(new NativeImageResourceBuildItem(new ArrayList<>(shipped.keySet())));
        }
        if (scripts.isEmpty() || !validation.enabled()) {
            return;
        }
        Map<String, byte[]> programs = compileAll(moduleRoots(roots), scripts);
        String list = String.join("\n", scripts.keySet()) + "\n";
        generated.produce(new GeneratedResourceBuildItem(SCRIPT_LIST, list.getBytes(StandardCharsets.UTF_8)));
        // Generated resources reach a native image only when registered.
        resources.produce(new NativeImageResourceBuildItem(SCRIPT_LIST));
        if (validation.precompile() && !programs.isEmpty()) {
            programs.forEach((name, bytes) -> generated.produce(new GeneratedResourceBuildItem(name, bytes)));
            resources.produce(new NativeImageResourceBuildItem(new ArrayList<>(programs.keySet())));
        }
    }

    /**
     * The module roots of the build-time compilation: the application's
     * resource roots, and under them the {@code classpath:} entries of
     * {@code quarkus.lina.module-roots}, so scripts import at build time
     * what they import at run time. Plain directories are added as they are.
     */
    static List<Path> moduleRoots(List<Path> roots) {
        List<Path> result = new ArrayList<>(roots);
        List<String> configured = ConfigProvider.getConfig()
                .getOptionalValues("quarkus.lina.module-roots", String.class).orElse(List.of());
        for (String entry : configured) {
            String trimmed = entry.trim();
            if (trimmed.startsWith("classpath:")) {
                String prefix = trimmed.substring("classpath:".length()).replaceAll("^/+", "");
                for (Path root : roots) {
                    Path under = root.resolve(prefix);
                    if (Files.isDirectory(under)) {
                        result.add(under);
                    }
                }
            } else if (!trimmed.isEmpty()) {
                result.add(Path.of(trimmed));
            }
        }
        return result;
    }

    /** Scripts that are added to native images whether validated or not. */
    static final List<String> SCRIPT_GLOBS = List.of("**.lina");

    static TreeMap<String, Path> findScripts(List<Path> roots, List<String> includeGlobs, List<String> excludeGlobs) {
        List<PathMatcher> include = matchers(includeGlobs);
        List<PathMatcher> exclude = matchers(excludeGlobs);
        TreeMap<String, Path> scripts = new TreeMap<>();
        for (Path root : roots) {
            if (!Files.isDirectory(root)) {
                continue;
            }
            try (Stream<Path> files = Files.walk(root)) {
                files.filter(Files::isRegularFile).forEach(file -> {
                    Path relative = root.relativize(file);
                    if (include.stream().anyMatch(m -> m.matches(relative))
                            && exclude.stream().noneMatch(m -> m.matches(relative))) {
                        scripts.putIfAbsent(relative.toString().replace('\\', '/'), file);
                    }
                });
            } catch (IOException e) {
                throw new UncheckedIOException("cannot scan " + root + " for Lina scripts", e);
            }
        }
        return scripts;
    }

    private static List<PathMatcher> matchers(List<String> globs) {
        return globs.stream()
                .map(String::trim)
                .filter(glob -> !glob.isEmpty())
                .map(glob -> FileSystems.getDefault().getPathMatcher("glob:" + glob))
                .toList();
    }

    /**
     * Compiles the scripts and returns their compiled programs by resource
     * name ({@link LinaPrograms#resourceName}), which {@link LinaScripts}
     * and the Camel component load at start-up instead of compiling the
     * scripts again.
     */
    static Map<String, byte[]> compileAll(List<Path> roots, TreeMap<String, Path> scripts) {
        List<String> failures = new ArrayList<>();
        Map<String, byte[]> programs = new TreeMap<>();
        // The native library reads module roots from the file system. A
        // packaged build may present the application's resources in another
        // file system (an archive, whose root is `/`), so modules under such
        // roots are read in Java and handed to the engine.
        List<Path> files = roots.stream().filter(root -> root.getFileSystem() == FileSystems.getDefault()).toList();
        List<Path> archived = roots.stream().filter(root -> root.getFileSystem() != FileSystems.getDefault()).toList();
        // Programs load into either backend; the build compiles with the native library.
        LinaEngine.Builder builder = Lina.builder().moduleRoots(files).backend(Backend.FFM);
        if (!archived.isEmpty()) {
            builder.moduleResolver(archivedModules(archived));
        }
        try (LinaEngine engine = builder.build()) {
            for (var entry : scripts.entrySet()) {
                try {
                    String source = Files.readString(entry.getValue(), StandardCharsets.UTF_8);
                    try (LinaScript script = engine.compile(source, "classpath:" + entry.getKey())) {
                        try {
                            programs.put(LinaPrograms.resourceName(source), script.toBytes());
                        } catch (LinaException e) {
                            // No binary form (LI094): the script is compiled at start-up.
                        }
                    }
                } catch (LinaException e) {
                    failures.add(e.rendered() != null ? e.rendered().strip() : e.getMessage());
                } catch (IOException e) {
                    failures.add(entry.getKey() + ": " + e);
                }
            }
        }
        if (!failures.isEmpty()) {
            throw new LinaBuildException(failures.size() + " Lina script(s) failed to compile:\n\n"
                    + String.join("\n\n", failures));
        }
        return programs;
    }

    /**
     * Modules under roots of any file system: {@code acme::billing::Fees} is
     * {@code acme/billing/Fees.lina} under the first root that has it, as
     * {@link LinaModuleResolver#classpath} finds them at run time.
     */
    static LinaModuleResolver archivedModules(List<Path> roots) {
        return path -> {
            String[] segments = path.split("::", -1);
            for (String segment : segments) {
                if (segment.isEmpty() || segment.equals(".") || segment.equals("..") || segment.contains("/")
                        || segment.contains("\\")) {
                    return null;
                }
            }
            String relative = String.join("/", segments) + ".lina";
            for (Path root : roots) {
                Path file = root.resolve(relative);
                if (Files.isRegularFile(file)) {
                    return LinaModule.of(Files.readString(file, StandardCharsets.UTF_8));
                }
            }
            return null;
        };
    }

    /** Fails the build when a script does not compile. */
    public static final class LinaBuildException extends RuntimeException {
        private static final long serialVersionUID = 1L;

        LinaBuildException(String message) {
            super(message);
        }
    }
}
