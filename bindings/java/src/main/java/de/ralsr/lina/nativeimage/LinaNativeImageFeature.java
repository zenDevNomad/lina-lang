package de.ralsr.lina.nativeimage;

import de.ralsr.lina.Backend;
import de.ralsr.lina.internal.NativeLibrary;
import org.graalvm.nativeimage.hosted.Feature;
import org.graalvm.nativeimage.hosted.RuntimeResourceAccess;
import org.graalvm.nativeimage.hosted.RuntimeSystemProperties;

/**
 * Adds the {@code lina_capi} library for the platform the image is built
 * on (the image's target platform) to a GraalVM / Mandrel 25 native image.
 * Libraries for other platforms stay out of the image. An image built with
 * {@code -Dlina.backend=wasm} gets no library, and the WebAssembly backend
 * as its default.
 *
 * <p>Enabled by {@code META-INF/native-image/de.ralsr.lina/lina-java/native-image.properties}.
 * The FFM downcalls and the log upcall are registered by the
 * {@code reachability-metadata.json} next to it, equivalent to
 * {@code RuntimeForeignAccess.registerForDowncall} and {@code registerForUpcall}
 * for every descriptor in {@link de.ralsr.lina.internal.Abi}.
 */
public final class LinaNativeImageFeature implements Feature {
    private static final String WASM = "wasm";

    @Override
    public String getDescription() {
        return "Bundles the Lina native library for the target platform";
    }

    @Override
    public void beforeAnalysis(BeforeAnalysisAccess access) {
        // An image that runs Lina on the WebAssembly backend
        // (-Dlina.backend=wasm when building it) needs no native library.
        // Build-time system properties do not reach the image, so the image
        // gets the backend as its own default; -Dlina.backend at run time
        // still overrides it. Backend.PROPERTY is a constant, inlined by
        // javac: Backend itself initializes at run time and must not
        // initialize here.
        if (WASM.equalsIgnoreCase(System.getProperty(Backend.PROPERTY, "").trim())) {
            RuntimeSystemProperties.register(Backend.PROPERTY, WASM);
            return;
        }
        String resource = NativeLibrary.resourceName();
        if (LinaNativeImageFeature.class.getClassLoader().getResource(resource) == null) {
            System.err.println("lina: no " + resource + " on the image class path; the image will need"
                    + " -Dlina.native.path or LINA_NATIVE_PATH at run time");
            return;
        }
        RuntimeResourceAccess.addResource(LinaNativeImageFeature.class.getModule(), resource);
    }
}
