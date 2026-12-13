package de.ralsr.lina.quarkus;

import io.quarkus.runtime.annotations.ConfigPhase;
import io.quarkus.runtime.annotations.ConfigRoot;
import io.smallrye.config.ConfigMapping;
import io.smallrye.config.WithDefault;

/**
 * Settings fixed at build time, because the build compiles the scripts with
 * them and the run-time engine must compile the same way.
 */
@ConfigMapping(prefix = "quarkus.lina")
@ConfigRoot(phase = ConfigPhase.BUILD_AND_RUN_TIME_FIXED)
public interface LinaFixedConfig {

    /**
     * Where Lina runs: {@code ffm}, the native library through the Foreign
     * Function and Memory API, or {@code wasm}, Lina's WebAssembly build in
     * Chicory, compiled to bytecode at build time. {@code wasm} needs the
     * dependency {@code de.ralsr.lina:lina-java-wasm} and no native library or
     * native access, also in a native image.
     */
    @WithDefault("ffm")
    String backend();
}
