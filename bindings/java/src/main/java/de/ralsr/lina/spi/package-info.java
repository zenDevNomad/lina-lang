/**
 * The service provider interface between the {@code lina-java} API and the
 * backends that run Lina: the native library over the Foreign Function and
 * Memory API ({@code ffm}) and the WebAssembly build in Chicory
 * ({@code wasm}). Applications do not use this package; they pick a
 * backend with {@link de.ralsr.lina.LinaEngine.Builder#backend(de.ralsr.lina.Backend)}.
 */
package de.ralsr.lina.spi;
