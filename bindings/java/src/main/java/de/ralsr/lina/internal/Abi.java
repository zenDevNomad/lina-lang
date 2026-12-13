package de.ralsr.lina.internal;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.StructLayout;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The C ABI of {@code lina.h}: function descriptors and struct layouts.
 *
 * <p>This class only describes the ABI; it never loads the native library,
 * so build tools (the Quarkus extension, a GraalVM feature) can read the
 * descriptors to register FFM stubs for native images.
 *
 * <p>{@code size_t} is {@code JAVA_LONG}: Lina supports 64-bit platforms only.
 */
public final class Abi {
    private Abi() {}

    /** The {@code LINA_ABI_VERSION} this binding was written against. */
    public static final int ABI_VERSION = 2;

    public static final int RUN_FIXED_CLOCK = 1;
    public static final int RUN_RANDOM_SEED = 2;
    public static final int RUN_UNTRUSTED = 4;

    /** {@code LINA_VALUE_MEDIA_TYPE}: inputs and results in the native value encoding. */
    public static final String VALUE_MEDIA_TYPE = "application/vnd.lina.value";

    /** {@code LinaProperty}: name, value. */
    public static final StructLayout PROPERTY = MemoryLayout.structLayout(
            ADDRESS.withName("name"),
            ADDRESS.withName("value"));

    /** {@code LinaInput}: name, bytes, len, mime. */
    public static final StructLayout INPUT = MemoryLayout.structLayout(
            ADDRESS.withName("name"),
            ADDRESS.withName("bytes"),
            JAVA_LONG.withName("len"),
            ADDRESS.withName("mime"));

    /** {@code LinaReader}: name, read, user_data, mime. */
    public static final StructLayout READER = MemoryLayout.structLayout(
            ADDRESS.withName("name"),
            ADDRESS.withName("read"),
            ADDRESS.withName("user_data"),
            ADDRESS.withName("mime"));

    /** {@code lina_script_run_stream}: the payload was read record by record. */
    public static final int RUN_STREAMED = 1;

    /**
     * {@code LinaRunOptions}, with every field of the current {@code lina.h}:
     * {@code lina_run_options_init} writes the whole struct, so a shorter
     * layout would let it write past the buffer. {@code Ffi} checks the size
     * against the library when it loads.
     */
    public static final StructLayout RUN_OPTIONS = MemoryLayout.structLayout(
            JAVA_INT.withName("size"),
            JAVA_INT.withName("flags"),
            JAVA_LONG.withName("max_call_depth"),
            JAVA_LONG.withName("max_steps"),
            JAVA_LONG.withName("max_string_bytes"),
            JAVA_LONG.withName("max_collection_len"),
            JAVA_LONG.withName("timeout_ms"),
            JAVA_LONG.withName("fixed_clock_ms"),
            JAVA_LONG.withName("random_seed"),
            ADDRESS.withName("time_zone"),
            ADDRESS.withName("log"),
            ADDRESS.withName("log_user_data"),
            ADDRESS.withName("cancel"),
            ADDRESS.withName("properties"),
            JAVA_LONG.withName("property_count"),
            ADDRESS.withName("property"),
            ADDRESS.withName("property_user_data"),
            JAVA_LONG.withName("max_output_bytes"),
            JAVA_LONG.withName("max_json_depth"),
            JAVA_LONG.withName("max_memory_bytes"));

    /** {@code LinaLogFn}: {@code void (int32_t, const char *, const char *, void *)}. */
    public static final FunctionDescriptor LOG_CALLBACK =
            FunctionDescriptor.ofVoid(JAVA_INT, ADDRESS, ADDRESS, ADDRESS);

    /** {@code LinaReadFn}: {@code intptr_t (void *, uint8_t *, size_t)}. */
    public static final FunctionDescriptor READ_CALLBACK =
            FunctionDescriptor.of(JAVA_LONG, ADDRESS, ADDRESS, JAVA_LONG);

    /** {@code LinaWriteFn}: {@code int32_t (void *, const uint8_t *, size_t)}. */
    public static final FunctionDescriptor WRITE_CALLBACK =
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG);

    /** {@code LinaPropertyFn}: {@code const char *(void *, const char *)}. */
    public static final FunctionDescriptor PROPERTY_CALLBACK = FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS);

    /** {@code LinaModuleFn}: {@code const char *(void *, const char *, int32_t *)}. */
    public static final FunctionDescriptor MODULE_CALLBACK =
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, ADDRESS);

    /** What a {@code LinaModuleFn} returned: {@code LINA_MODULE_ERROR}, an error message. */
    public static final int MODULE_ERROR = 2;

    private static final Map<String, FunctionDescriptor> DOWNCALLS = downcalls();

    private static Map<String, FunctionDescriptor> downcalls() {
        Map<String, FunctionDescriptor> calls = new LinkedHashMap<>();
        calls.put("lina_version", FunctionDescriptor.of(ADDRESS));
        calls.put("lina_abi_version", FunctionDescriptor.of(JAVA_INT));
        calls.put("lina_run_options_init", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_engine_new", FunctionDescriptor.of(ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        calls.put("lina_engine_add_module_resolver",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        calls.put("lina_engine_free", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_engine_compile",
                FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS, ADDRESS));
        calls.put("lina_script_output_media_type", FunctionDescriptor.of(ADDRESS, ADDRESS));
        calls.put("lina_script_input_count", FunctionDescriptor.of(JAVA_LONG, ADDRESS));
        calls.put("lina_script_input_name", FunctionDescriptor.of(ADDRESS, ADDRESS, JAVA_LONG));
        calls.put("lina_script_input_media_type", FunctionDescriptor.of(ADDRESS, ADDRESS, JAVA_LONG));
        calls.put("lina_script_run",
                FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS));
        calls.put("lina_script_run_value",
                FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS));
        calls.put("lina_script_run_stream", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG,
                ADDRESS, JAVA_LONG, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        calls.put("lina_script_serialize", FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));
        calls.put("lina_engine_load", FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        calls.put("lina_script_free", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_result_bytes", FunctionDescriptor.of(ADDRESS, ADDRESS));
        calls.put("lina_result_len", FunctionDescriptor.of(JAVA_LONG, ADDRESS));
        calls.put("lina_result_media_type", FunctionDescriptor.of(ADDRESS, ADDRESS));
        calls.put("lina_result_free", FunctionDescriptor.ofVoid(ADDRESS));
        for (String field : List.of("code", "kind", "message", "module", "help", "rendered", "data_path")) {
            calls.put("lina_error_" + field, FunctionDescriptor.of(ADDRESS, ADDRESS));
        }
        calls.put("lina_error_line", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        calls.put("lina_error_column", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        calls.put("lina_error_free", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_cancel_new", FunctionDescriptor.of(ADDRESS));
        calls.put("lina_cancel_cancel", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_cancel_reset", FunctionDescriptor.ofVoid(ADDRESS));
        calls.put("lina_cancel_is_cancelled", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        calls.put("lina_cancel_free", FunctionDescriptor.ofVoid(ADDRESS));
        return Collections.unmodifiableMap(calls);
    }

    /** Every C function this binding calls, by symbol name. */
    public static Map<String, FunctionDescriptor> downcallDescriptors() {
        return DOWNCALLS;
    }

    /** Every function pointer type the library calls back into Java. */
    public static List<FunctionDescriptor> upcallDescriptors() {
        return List.of(LOG_CALLBACK, READ_CALLBACK, WRITE_CALLBACK, PROPERTY_CALLBACK, MODULE_CALLBACK);
    }
}
