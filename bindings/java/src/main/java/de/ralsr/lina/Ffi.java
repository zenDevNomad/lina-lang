package de.ralsr.lina;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_INT;

import de.ralsr.lina.internal.Abi;
import de.ralsr.lina.internal.NativeLibrary;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.StructLayout;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.invoke.VarHandle;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Function;

/**
 * The downcalls into {@code lina_capi}. Loaded on first use; every method
 * handle is created once. In a native image this class must be initialized
 * at run time.
 */
final class Ffi {
    private Ffi() {}

    private static final Linker LINKER = Linker.nativeLinker();
    private static final SymbolLookup LIBRARY;

    static {
        if (ADDRESS.byteSize() != 8) {
            throw new UnsupportedOperationException("Lina supports 64-bit platforms only");
        }
        LIBRARY = NativeLibrary.load();
    }

    private static MethodHandle handle(String name) {
        FunctionDescriptor descriptor = Abi.downcallDescriptors().get(name);
        MemorySegment symbol = LIBRARY.find(name)
                .orElseThrow(() -> new UnsatisfiedLinkError("lina_capi has no symbol " + name));
        return LINKER.downcallHandle(symbol, descriptor);
    }

    static final MethodHandle VERSION = handle("lina_version");
    static final MethodHandle ABI_VERSION = handle("lina_abi_version");
    static final MethodHandle RUN_OPTIONS_INIT = handle("lina_run_options_init");
    static final MethodHandle ENGINE_NEW = handle("lina_engine_new");
    static final MethodHandle ENGINE_FREE = handle("lina_engine_free");
    static final MethodHandle ENGINE_ADD_MODULE_RESOLVER = handle("lina_engine_add_module_resolver");
    static final MethodHandle ENGINE_COMPILE = handle("lina_engine_compile");
    static final MethodHandle SCRIPT_OUTPUT_MEDIA_TYPE = handle("lina_script_output_media_type");
    static final MethodHandle SCRIPT_INPUT_COUNT = handle("lina_script_input_count");
    static final MethodHandle SCRIPT_INPUT_NAME = handle("lina_script_input_name");
    static final MethodHandle SCRIPT_INPUT_MEDIA_TYPE = handle("lina_script_input_media_type");
    static final MethodHandle SCRIPT_RUN = handle("lina_script_run");
    static final MethodHandle SCRIPT_RUN_VALUE = handle("lina_script_run_value");
    static final MethodHandle SCRIPT_RUN_STREAM = handle("lina_script_run_stream");
    static final MethodHandle SCRIPT_SERIALIZE = handle("lina_script_serialize");
    static final MethodHandle ENGINE_LOAD = handle("lina_engine_load");
    static final MethodHandle SCRIPT_FREE = handle("lina_script_free");
    static final MethodHandle RESULT_BYTES = handle("lina_result_bytes");
    static final MethodHandle RESULT_LEN = handle("lina_result_len");
    static final MethodHandle RESULT_MEDIA_TYPE = handle("lina_result_media_type");
    static final MethodHandle RESULT_FREE = handle("lina_result_free");
    static final MethodHandle ERROR_CODE = handle("lina_error_code");
    static final MethodHandle ERROR_KIND = handle("lina_error_kind");
    static final MethodHandle ERROR_MESSAGE = handle("lina_error_message");
    static final MethodHandle ERROR_MODULE = handle("lina_error_module");
    static final MethodHandle ERROR_HELP = handle("lina_error_help");
    static final MethodHandle ERROR_RENDERED = handle("lina_error_rendered");
    static final MethodHandle ERROR_DATA_PATH = handle("lina_error_data_path");
    static final MethodHandle ERROR_LINE = handle("lina_error_line");
    static final MethodHandle ERROR_COLUMN = handle("lina_error_column");
    static final MethodHandle ERROR_FREE = handle("lina_error_free");
    static final MethodHandle CANCEL_NEW = handle("lina_cancel_new");
    static final MethodHandle CANCEL_CANCEL = handle("lina_cancel_cancel");
    static final MethodHandle CANCEL_RESET = handle("lina_cancel_reset");
    static final MethodHandle CANCEL_IS_CANCELLED = handle("lina_cancel_is_cancelled");
    static final MethodHandle CANCEL_FREE = handle("lina_cancel_free");

    static {
        int abi = (int) invoke(ABI_VERSION);
        if (abi != Abi.ABI_VERSION) {
            throw new UnsatisfiedLinkError("lina_capi has ABI version " + abi + ", but lina-java expects "
                    + Abi.ABI_VERSION + "; use matching versions of the jar and the native library");
        }
        // lina_run_options_init writes sizeof(LinaRunOptions) bytes; a layout
        // shorter than the library's struct would corrupt the heap.
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment probe = arena.allocate(1024, 8);
            invoke(RUN_OPTIONS_INIT, probe);
            int size = probe.get(JAVA_INT, 0);
            if (size != Abi.RUN_OPTIONS.byteSize()) {
                throw new UnsatisfiedLinkError("lina_capi has a LinaRunOptions of " + size
                        + " bytes, but lina-java expects " + Abi.RUN_OPTIONS.byteSize()
                        + "; use matching versions of the jar and the native library");
            }
        }
    }

    private static VarHandle field(StructLayout layout, String name) {
        return layout.varHandle(MemoryLayout.PathElement.groupElement(name));
    }

    private static final VarHandle INPUT_NAME = field(Abi.INPUT, "name");
    private static final VarHandle INPUT_BYTES = field(Abi.INPUT, "bytes");
    private static final VarHandle INPUT_LEN = field(Abi.INPUT, "len");
    private static final VarHandle INPUT_MIME = field(Abi.INPUT, "mime");
    private static final VarHandle READER_NAME = field(Abi.READER, "name");
    private static final VarHandle READER_READ = field(Abi.READER, "read");
    private static final VarHandle READER_USER_DATA = field(Abi.READER, "user_data");
    private static final VarHandle READER_MIME = field(Abi.READER, "mime");
    private static final VarHandle OPT_FLAGS = field(Abi.RUN_OPTIONS, "flags");
    private static final VarHandle OPT_MAX_CALL_DEPTH = field(Abi.RUN_OPTIONS, "max_call_depth");
    private static final VarHandle OPT_MAX_STEPS = field(Abi.RUN_OPTIONS, "max_steps");
    private static final VarHandle OPT_MAX_STRING_BYTES = field(Abi.RUN_OPTIONS, "max_string_bytes");
    private static final VarHandle OPT_MAX_COLLECTION_LEN = field(Abi.RUN_OPTIONS, "max_collection_len");
    private static final VarHandle OPT_TIMEOUT_MS = field(Abi.RUN_OPTIONS, "timeout_ms");
    private static final VarHandle OPT_MAX_OUTPUT_BYTES = field(Abi.RUN_OPTIONS, "max_output_bytes");
    private static final VarHandle OPT_MAX_JSON_DEPTH = field(Abi.RUN_OPTIONS, "max_json_depth");
    private static final VarHandle OPT_MAX_MEMORY_BYTES = field(Abi.RUN_OPTIONS, "max_memory_bytes");
    private static final VarHandle OPT_FIXED_CLOCK_MS = field(Abi.RUN_OPTIONS, "fixed_clock_ms");
    private static final VarHandle OPT_RANDOM_SEED = field(Abi.RUN_OPTIONS, "random_seed");
    private static final VarHandle OPT_TIME_ZONE = field(Abi.RUN_OPTIONS, "time_zone");
    private static final VarHandle OPT_LOG = field(Abi.RUN_OPTIONS, "log");
    private static final VarHandle OPT_LOG_USER_DATA = field(Abi.RUN_OPTIONS, "log_user_data");
    private static final VarHandle OPT_CANCEL = field(Abi.RUN_OPTIONS, "cancel");
    private static final VarHandle OPT_PROPERTIES = field(Abi.RUN_OPTIONS, "properties");
    private static final VarHandle OPT_PROPERTY_COUNT = field(Abi.RUN_OPTIONS, "property_count");
    private static final VarHandle OPT_PROPERTY = field(Abi.RUN_OPTIONS, "property");
    private static final VarHandle OPT_PROPERTY_USER_DATA = field(Abi.RUN_OPTIONS, "property_user_data");
    private static final VarHandle PROPERTY_NAME = field(Abi.PROPERTY, "name");
    private static final VarHandle PROPERTY_VALUE = field(Abi.PROPERTY, "value");

    /** Invokes a downcall; the C functions never throw, so only linkage errors remain. */
    static Object invoke(MethodHandle handle, Object... arguments) {
        try {
            return handle.invokeWithArguments(arguments);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable e) {
            throw new IllegalStateException("Lina native call failed", e);
        }
    }

    static void free(MethodHandle free, long address) {
        if (address != 0) {
            invoke(free, MemorySegment.ofAddress(address));
        }
    }

    /** A NUL-terminated UTF-8 string owned by the library, or null. */
    static String string(MemorySegment pointer) {
        if (pointer == null || pointer.equals(MemorySegment.NULL)) {
            return null;
        }
        return pointer.reinterpret(Long.MAX_VALUE).getString(0, StandardCharsets.UTF_8);
    }

    static String version() {
        return string((MemorySegment) invoke(VERSION));
    }

    /** Throws the error stored in {@code errorOut}, freeing it. */
    static LinaException takeError(MemorySegment errorOut) {
        MemorySegment error = errorOut.get(ADDRESS, 0);
        if (error.equals(MemorySegment.NULL)) {
            return new LinaException("LI099", "internal", "Lina failed without an error", "", null, null, 0, 0);
        }
        try {
            return new LinaException(
                    string((MemorySegment) invoke(ERROR_CODE, error)),
                    string((MemorySegment) invoke(ERROR_KIND, error)),
                    string((MemorySegment) invoke(ERROR_MESSAGE, error)),
                    string((MemorySegment) invoke(ERROR_MODULE, error)),
                    string((MemorySegment) invoke(ERROR_HELP, error)),
                    string((MemorySegment) invoke(ERROR_RENDERED, error)),
                    (int) invoke(ERROR_LINE, error),
                    (int) invoke(ERROR_COLUMN, error),
                    string((MemorySegment) invoke(ERROR_DATA_PATH, error)));
        } finally {
            invoke(ERROR_FREE, error);
        }
    }

    static long engineNew(List<Path> roots) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment array = MemorySegment.NULL;
            if (!roots.isEmpty()) {
                array = arena.allocate(ADDRESS, roots.size());
                for (int i = 0; i < roots.size(); i++) {
                    array.setAtIndex(ADDRESS, i, arena.allocateFrom(roots.get(i).toString(), StandardCharsets.UTF_8));
                }
            }
            MemorySegment errorOut = arena.allocate(ADDRESS);
            MemorySegment engine = (MemorySegment) invoke(ENGINE_NEW, array, (long) roots.size(), errorOut);
            if (engine.equals(MemorySegment.NULL)) {
                throw takeError(errorOut);
            }
            return engine.address();
        }
    }

    static long compile(long engine, String source, String name, LinaLimits limits) {
        try (Arena arena = Arena.ofConfined()) {
            byte[] bytes = source.getBytes(StandardCharsets.UTF_8);
            MemorySegment sourceSegment = bytes.length == 0
                    ? MemorySegment.NULL
                    : arena.allocateFrom(JAVA_BYTE, bytes);
            MemorySegment nameSegment = name == null
                    ? MemorySegment.NULL
                    : arena.allocateFrom(name, StandardCharsets.UTF_8);
            MemorySegment errorOut = arena.allocate(ADDRESS);
            MemorySegment opts = arena.allocate(Abi.RUN_OPTIONS);
            fillBudget(opts, limits);
            MemorySegment script = (MemorySegment) Modules.answeringInto(arena, () -> invoke(ENGINE_COMPILE,
                    MemorySegment.ofAddress(engine), sourceSegment, (long) bytes.length, nameSegment, opts, errorOut));
            if (script.equals(MemorySegment.NULL)) {
                throw takeError(errorOut);
            }
            return script.address();
        }
    }

    /** Adds the resolvers registered as {@code resolverId} to a new engine. */
    static void addModuleResolver(long engine, long resolverId) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment errorOut = arena.allocate(ADDRESS);
            int status = (int) invoke(ENGINE_ADD_MODULE_RESOLVER, MemorySegment.ofAddress(engine), Modules.stub(),
                    MemorySegment.ofAddress(resolverId), errorOut);
            if (status != 0) {
                throw takeError(errorOut);
            }
        }
    }

    /**
     * Routes the C module callback to an engine's resolvers, found by the
     * engine's id. The callback runs on the compiling thread, during
     * {@link #compile} or during a run (a script's first streamed run
     * compiles its pipeline again), which allocate the answer in their own
     * arena so it stays valid until the call returns.
     */
    static final class Modules {
        private Modules() {}

        private static final ThreadLocal<Arena> ARENA = new ThreadLocal<>();

        /** Makes a downcall during which resolvers answer into {@code arena}. */
        static Object answeringInto(Arena arena, java.util.function.Supplier<Object> call) {
            Arena outer = ARENA.get();
            ARENA.set(arena);
            try {
                return call.get();
            } finally {
                ARENA.set(outer);
            }
        }
        private static final AtomicLong NEXT = new AtomicLong();
        private static final Map<Long, List<LinaModuleResolver>> RESOLVERS = new ConcurrentHashMap<>();
        private static final MemorySegment NO_ARENA = Arena.global().allocateFrom(
                "a module resolver was called outside a compilation", StandardCharsets.UTF_8);
        private static volatile MemorySegment stub;

        static long register(List<LinaModuleResolver> resolvers) {
            long id = NEXT.incrementAndGet();
            RESOLVERS.put(id, List.copyOf(resolvers));
            return id;
        }

        static void unregister(long id) {
            RESOLVERS.remove(id);
        }

        static MemorySegment stub() {
            MemorySegment current = stub;
            if (current == null) {
                synchronized (Modules.class) {
                    current = stub;
                    if (current == null) {
                        try {
                            MethodHandle target = MethodHandles.lookup().findStatic(Modules.class, "onModule",
                                    MethodType.methodType(MemorySegment.class, MemorySegment.class,
                                            MemorySegment.class, MemorySegment.class));
                            current = LINKER.upcallStub(target, Abi.MODULE_CALLBACK, Arena.global());
                        } catch (ReflectiveOperationException e) {
                            throw new IllegalStateException(e);
                        }
                        stub = current;
                    }
                }
            }
            return current;
        }

        /** The upcall. It must never throw: an exception here would crash the JVM. */
        @SuppressWarnings("unused")
        private static MemorySegment onModule(MemorySegment userData, MemorySegment path, MemorySegment kind) {
            MemorySegment kindOut = kind.reinterpret(4);
            Arena arena = ARENA.get();
            if (arena == null) {
                kindOut.set(JAVA_INT, 0, Abi.MODULE_ERROR);
                return NO_ARENA;
            }
            try {
                List<LinaModuleResolver> resolvers = RESOLVERS.get(userData.address());
                if (resolvers == null) {
                    return MemorySegment.NULL;
                }
                String name = string(path);
                for (LinaModuleResolver resolver : resolvers) {
                    LinaModule module;
                    try {
                        module = resolver.resolve(name);
                    } catch (Throwable e) {
                        String message = e.getMessage() == null ? e.toString() : e.getMessage();
                        kindOut.set(JAVA_INT, 0, Abi.MODULE_ERROR);
                        return arena.allocateFrom("cannot resolve `" + name + "`: " + message,
                                StandardCharsets.UTF_8);
                    }
                    if (module != null) {
                        return arena.allocateFrom(module.source(), StandardCharsets.UTF_8);
                    }
                }
                return MemorySegment.NULL;
            } catch (Throwable e) {
                // Allocation failures and the like: no such module.
                return MemorySegment.NULL;
            }
        }
    }

    static String outputMediaType(long script) {
        return string((MemorySegment) invoke(SCRIPT_OUTPUT_MEDIA_TYPE, MemorySegment.ofAddress(script)));
    }

    static List<LinaScript.Input> inputs(long script) {
        MemorySegment pointer = MemorySegment.ofAddress(script);
        long count = (long) invoke(SCRIPT_INPUT_COUNT, pointer);
        List<LinaScript.Input> inputs = new ArrayList<>();
        for (long i = 0; i < count; i++) {
            String name = string((MemorySegment) invoke(SCRIPT_INPUT_NAME, pointer, i));
            String mime = string((MemorySegment) invoke(SCRIPT_INPUT_MEDIA_TYPE, pointer, i));
            inputs.add(new LinaScript.Input(name, mime));
        }
        return List.copyOf(inputs);
    }

    /** The {@code LinaInput} array of {@code inputs}, or NULL when there are none. */
    private static MemorySegment inputArray(Arena arena, Map<String, LinaInput> inputs) {
        if (inputs.isEmpty()) {
            return MemorySegment.NULL;
        }
        MemorySegment array = arena.allocate(Abi.INPUT, inputs.size());
        long index = 0;
        for (Map.Entry<String, LinaInput> entry : inputs.entrySet()) {
            MemorySegment slot = array.asSlice(index * Abi.INPUT.byteSize(), Abi.INPUT);
            LinaInput input = entry.getValue();
            byte[] bytes = input.bytes();
            INPUT_NAME.set(slot, 0L, arena.allocateFrom(entry.getKey(), StandardCharsets.UTF_8));
            INPUT_BYTES.set(slot, 0L, bytes.length == 0 ? MemorySegment.NULL : arena.allocateFrom(JAVA_BYTE, bytes));
            INPUT_LEN.set(slot, 0L, (long) bytes.length);
            INPUT_MIME.set(slot, 0L, input.mediaType() == null
                    ? MemorySegment.NULL
                    : arena.allocateFrom(input.mediaType(), StandardCharsets.UTF_8));
            index++;
        }
        return array;
    }

    static LinaResult run(long script, Map<String, LinaInput> inputs, LinaRunOptions options, long cancel) {
        return run(SCRIPT_RUN, script, inputs, options, cancel);
    }

    /** Runs a script and returns its result as a native value. */
    static LinaResult runValue(long script, Map<String, LinaInput> inputs, LinaRunOptions options, long cancel) {
        return run(SCRIPT_RUN_VALUE, script, inputs, options, cancel);
    }

    private static LinaResult run(MethodHandle run, long script, Map<String, LinaInput> inputs,
            LinaRunOptions options, long cancel) {
        Callbacks callbacks = new Callbacks();
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment array = inputArray(arena, inputs);
            MemorySegment opts = arena.allocate(Abi.RUN_OPTIONS);
            fillOptions(arena, opts, options, cancel, callbacks);
            MemorySegment errorOut = arena.allocate(ADDRESS);
            MemorySegment result = (MemorySegment) Modules.answeringInto(arena, () -> invoke(run,
                    MemorySegment.ofAddress(script), array, (long) inputs.size(), opts, errorOut));
            if (result.equals(MemorySegment.NULL)) {
                throw takeError(errorOut);
            }
            return takeResult(result);
        } finally {
            callbacks.close();
        }
    }

    /** The ids of the callbacks a run registered; unregistered when it ends. */
    private static final class Callbacks {
        long logId;
        long propertyId;

        void close() {
            if (logId != 0) {
                Logs.unregister(logId);
            }
            if (propertyId != 0) {
                Properties.unregister(propertyId);
            }
        }
    }

    /** Copies a result's bytes and media type, then frees it. */
    private static LinaResult takeResult(MemorySegment result) {
        try {
            long len = (long) invoke(RESULT_LEN, result);
            MemorySegment data = (MemorySegment) invoke(RESULT_BYTES, result);
            byte[] bytes = len == 0 ? new byte[0] : data.reinterpret(len).toArray(JAVA_BYTE);
            String mediaType = string((MemorySegment) invoke(RESULT_MEDIA_TYPE, result));
            return new LinaResult(bytes, mediaType);
        } finally {
            invoke(RESULT_FREE, result);
        }
    }

    /**
     * Runs a script with {@code payload} read through a callback and the
     * output written to {@code out}. Returns whether the payload streamed.
     */
    static boolean runStream(long script, Map<String, LinaInput> inputs, InputStream payload,
            String payloadMediaType, OutputStream out, LinaRunOptions options, long cancel) throws IOException {
        Callbacks callbacks = new Callbacks();
        Streams.Call call = new Streams.Call(payload, out);
        long callId = Streams.register(call);
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment array = inputArray(arena, inputs);
            MemorySegment reader = arena.allocate(Abi.READER);
            READER_NAME.set(reader, 0L, arena.allocateFrom("payload", StandardCharsets.UTF_8));
            READER_READ.set(reader, 0L, Streams.readStub());
            READER_USER_DATA.set(reader, 0L, MemorySegment.ofAddress(callId));
            READER_MIME.set(reader, 0L, payloadMediaType == null
                    ? MemorySegment.NULL
                    : arena.allocateFrom(payloadMediaType, StandardCharsets.UTF_8));
            MemorySegment opts = arena.allocate(Abi.RUN_OPTIONS);
            fillOptions(arena, opts, options, cancel, callbacks);
            MemorySegment errorOut = arena.allocate(ADDRESS);
            int route = (int) Modules.answeringInto(arena, () -> invoke(SCRIPT_RUN_STREAM,
                    MemorySegment.ofAddress(script), array, (long) inputs.size(), reader, 1L, Streams.writeStub(),
                    MemorySegment.ofAddress(callId), opts, errorOut));
            if (route < 0) {
                LinaException error = takeError(errorOut);
                if (call.failure != null) {
                    call.failure.addSuppressed(error);
                    throw call.failure;
                }
                throw error;
            }
            return route == Abi.RUN_STREAMED;
        } finally {
            Streams.unregister(callId);
            callbacks.close();
        }
    }

    /** The compiled program of a script as bytes. */
    static byte[] serialize(long script) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment errorOut = arena.allocate(ADDRESS);
            MemorySegment result = (MemorySegment) invoke(SCRIPT_SERIALIZE, MemorySegment.ofAddress(script), errorOut);
            if (result.equals(MemorySegment.NULL)) {
                throw takeError(errorOut);
            }
            return takeResult(result).bytes();
        }
    }

    /** Loads a compiled program; returns the script's address. */
    static long load(long engine, byte[] bytes) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment data = bytes.length == 0 ? MemorySegment.NULL : arena.allocateFrom(JAVA_BYTE, bytes);
            MemorySegment errorOut = arena.allocate(ADDRESS);
            MemorySegment script = (MemorySegment) invoke(ENGINE_LOAD, MemorySegment.ofAddress(engine), data,
                    (long) bytes.length, errorOut);
            if (script.equals(MemorySegment.NULL)) {
                throw takeError(errorOut);
            }
            return script.address();
        }
    }

    private static void fillBudget(MemorySegment opts, LinaLimits limits) {
        invoke(RUN_OPTIONS_INIT, opts);
        OPT_MAX_MEMORY_BYTES.set(opts, 0L, limits.maxMemoryBytes());
        OPT_TIMEOUT_MS.set(opts, 0L, limits.timeoutMillis());
    }

    /** Fills a {@code LinaRunOptions}, recording the callbacks it registers in {@code callbacks}. */
    private static void fillOptions(Arena arena, MemorySegment opts, LinaRunOptions options, long cancel,
            Callbacks callbacks) {
        LinaLimits limits = options.limits();
        fillBudget(opts, limits);
        OPT_MAX_CALL_DEPTH.set(opts, 0L, limits.maxCallDepth());
        OPT_MAX_STEPS.set(opts, 0L, limits.maxSteps());
        OPT_MAX_STRING_BYTES.set(opts, 0L, limits.maxStringBytes());
        OPT_MAX_COLLECTION_LEN.set(opts, 0L, limits.maxCollectionLen());
        OPT_MAX_OUTPUT_BYTES.set(opts, 0L, limits.maxOutputBytes());
        OPT_MAX_JSON_DEPTH.set(opts, 0L, limits.maxJsonDepth());
        int flags = options.untrusted() ? Abi.RUN_UNTRUSTED : 0;
        if (options.fixedClock() != null) {
            flags |= Abi.RUN_FIXED_CLOCK;
            OPT_FIXED_CLOCK_MS.set(opts, 0L, options.fixedClock().toEpochMilli());
        }
        if (options.randomSeed() != null) {
            flags |= Abi.RUN_RANDOM_SEED;
            OPT_RANDOM_SEED.set(opts, 0L, options.randomSeed().longValue());
        }
        OPT_FLAGS.set(opts, 0L, flags);
        if (options.timeZone() != null) {
            OPT_TIME_ZONE.set(opts, 0L, arena.allocateFrom(options.timeZone(), StandardCharsets.UTF_8));
        }
        if (options.logger() != null) {
            callbacks.logId = Logs.register(options.logger());
            OPT_LOG.set(opts, 0L, Logs.stub());
            OPT_LOG_USER_DATA.set(opts, 0L, MemorySegment.ofAddress(callbacks.logId));
        }
        if (cancel != 0) {
            OPT_CANCEL.set(opts, 0L, MemorySegment.ofAddress(cancel));
        }
        Map<String, String> properties = options.properties();
        if (!properties.isEmpty()) {
            MemorySegment array = arena.allocate(Abi.PROPERTY, properties.size());
            long index = 0;
            for (Map.Entry<String, String> entry : properties.entrySet()) {
                MemorySegment slot = array.asSlice(index * Abi.PROPERTY.byteSize(), Abi.PROPERTY);
                PROPERTY_NAME.set(slot, 0L, arena.allocateFrom(entry.getKey(), StandardCharsets.UTF_8));
                PROPERTY_VALUE.set(slot, 0L, arena.allocateFrom(entry.getValue(), StandardCharsets.UTF_8));
                index++;
            }
            OPT_PROPERTIES.set(opts, 0L, array);
            OPT_PROPERTY_COUNT.set(opts, 0L, (long) properties.size());
        }
        if (options.propertyResolver() != null) {
            callbacks.propertyId = Properties.register(new Properties.Lookup(options.propertyResolver(), arena));
            OPT_PROPERTY.set(opts, 0L, Properties.stub());
            OPT_PROPERTY_USER_DATA.set(opts, 0L, MemorySegment.ofAddress(callbacks.propertyId));
        }
    }

    /**
     * Routes the C property callback to the resolver of the run, found by
     * its id. The callback runs on the thread that made the downcall, so the
     * answer is allocated in that run's confined arena and stays valid until
     * the run returns.
     */
    static final class Properties {
        private Properties() {}

        record Lookup(Function<String, String> resolver, Arena arena) {}

        private static final AtomicLong NEXT = new AtomicLong();
        private static final Map<Long, Lookup> LOOKUPS = new ConcurrentHashMap<>();
        private static volatile MemorySegment stub;

        static long register(Lookup lookup) {
            long id = NEXT.incrementAndGet();
            LOOKUPS.put(id, lookup);
            return id;
        }

        static void unregister(long id) {
            LOOKUPS.remove(id);
        }

        static MemorySegment stub() {
            MemorySegment current = stub;
            if (current == null) {
                synchronized (Properties.class) {
                    current = stub;
                    if (current == null) {
                        try {
                            MethodHandle target = MethodHandles.lookup().findStatic(Properties.class, "onProperty",
                                    MethodType.methodType(MemorySegment.class, MemorySegment.class,
                                            MemorySegment.class));
                            current = LINKER.upcallStub(target, Abi.PROPERTY_CALLBACK, Arena.global());
                        } catch (ReflectiveOperationException e) {
                            throw new IllegalStateException(e);
                        }
                        stub = current;
                    }
                }
            }
            return current;
        }

        /** The upcall. It must never throw: an exception here would crash the JVM. */
        @SuppressWarnings("unused")
        private static MemorySegment onProperty(MemorySegment userData, MemorySegment name) {
            try {
                Lookup lookup = LOOKUPS.get(userData.address());
                if (lookup == null) {
                    return MemorySegment.NULL;
                }
                String value = lookup.resolver().apply(string(name));
                return value == null ? MemorySegment.NULL : lookup.arena().allocateFrom(value, StandardCharsets.UTF_8);
            } catch (Throwable ignored) {
                // A failing resolver answers "no such property".
                return MemorySegment.NULL;
            }
        }
    }

    /**
     * Routes the C read and write callbacks of a streamed run to its
     * streams, found by the run's id. The callbacks run on the thread that
     * made the downcall.
     */
    static final class Streams {
        private Streams() {}

        /** The streams of one run, and the first exception they threw. */
        static final class Call {
            final InputStream in;
            final OutputStream out;
            final byte[] buffer = new byte[64 * 1024];
            IOException failure;

            Call(InputStream in, OutputStream out) {
                this.in = in;
                this.out = out;
            }

            void fail(Throwable error) {
                if (failure == null) {
                    failure = error instanceof IOException io ? io : new IOException(error);
                }
            }
        }

        private static final AtomicLong NEXT = new AtomicLong();
        private static final Map<Long, Call> CALLS = new ConcurrentHashMap<>();
        private static volatile MemorySegment readStub;
        private static volatile MemorySegment writeStub;

        static long register(Call call) {
            long id = NEXT.incrementAndGet();
            CALLS.put(id, call);
            return id;
        }

        static void unregister(long id) {
            CALLS.remove(id);
        }

        static MemorySegment readStub() {
            MemorySegment current = readStub;
            if (current == null) {
                synchronized (Streams.class) {
                    if (readStub == null) {
                        readStub = stub("onRead", long.class, Abi.READ_CALLBACK);
                    }
                    current = readStub;
                }
            }
            return current;
        }

        static MemorySegment writeStub() {
            MemorySegment current = writeStub;
            if (current == null) {
                synchronized (Streams.class) {
                    if (writeStub == null) {
                        writeStub = stub("onWrite", int.class, Abi.WRITE_CALLBACK);
                    }
                    current = writeStub;
                }
            }
            return current;
        }

        private static MemorySegment stub(String name, Class<?> result, FunctionDescriptor descriptor) {
            try {
                MethodHandle target = MethodHandles.lookup().findStatic(Streams.class, name,
                        MethodType.methodType(result, MemorySegment.class, MemorySegment.class, long.class));
                return LINKER.upcallStub(target, descriptor, Arena.global());
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }

        /** The read upcall. It must never throw: an exception here would crash the JVM. */
        @SuppressWarnings("unused")
        private static long onRead(MemorySegment userData, MemorySegment buffer, long capacity) {
            Call call = CALLS.get(userData.address());
            if (call == null) {
                return -1;
            }
            try {
                int wanted = (int) Math.min(capacity, call.buffer.length);
                int read;
                do {
                    read = call.in.read(call.buffer, 0, wanted);
                } while (read == 0);
                if (read < 0) {
                    return 0;
                }
                MemorySegment.copy(call.buffer, 0, buffer.reinterpret(capacity), JAVA_BYTE, 0, read);
                return read;
            } catch (Throwable error) {
                call.fail(error);
                return -1;
            }
        }

        /** The write upcall. It must never throw. */
        @SuppressWarnings("unused")
        private static int onWrite(MemorySegment userData, MemorySegment bytes, long len) {
            Call call = CALLS.get(userData.address());
            if (call == null) {
                return 1;
            }
            try {
                MemorySegment data = bytes.reinterpret(len);
                long offset = 0;
                while (offset < len) {
                    int chunk = (int) Math.min(len - offset, call.buffer.length);
                    MemorySegment.copy(data, JAVA_BYTE, offset, call.buffer, 0, chunk);
                    call.out.write(call.buffer, 0, chunk);
                    offset += chunk;
                }
                return 0;
            } catch (Throwable error) {
                call.fail(error);
                return 1;
            }
        }
    }

    static long cancelNew() {
        return ((MemorySegment) invoke(CANCEL_NEW)).address();
    }

    static void cancelCancel(long cancel) {
        invoke(CANCEL_CANCEL, MemorySegment.ofAddress(cancel));
    }

    /** Routes the C log callback to the {@link LinaLogger} of the run, found by its id. */
    static final class Logs {
        private Logs() {}

        private static final AtomicLong NEXT = new AtomicLong();
        private static final Map<Long, LinaLogger> LOGGERS = new ConcurrentHashMap<>();
        private static volatile MemorySegment stub;

        static long register(LinaLogger logger) {
            long id = NEXT.incrementAndGet();
            LOGGERS.put(id, logger);
            return id;
        }

        static void unregister(long id) {
            LOGGERS.remove(id);
        }

        static MemorySegment stub() {
            MemorySegment current = stub;
            if (current == null) {
                synchronized (Logs.class) {
                    current = stub;
                    if (current == null) {
                        try {
                            MethodHandle target = MethodHandles.lookup().findStatic(Logs.class, "onLog",
                                    MethodType.methodType(void.class, int.class, MemorySegment.class,
                                            MemorySegment.class, MemorySegment.class));
                            current = LINKER.upcallStub(target, Abi.LOG_CALLBACK, Arena.global());
                        } catch (ReflectiveOperationException e) {
                            throw new IllegalStateException(e);
                        }
                        stub = current;
                    }
                }
            }
            return current;
        }

        /** The upcall. It must never throw: an exception here would crash the JVM. */
        @SuppressWarnings("unused")
        private static void onLog(int level, MemorySegment prefix, MemorySegment text, MemorySegment userData) {
            try {
                LinaLogger logger = LOGGERS.get(userData.address());
                if (logger != null) {
                    logger.log(LinaLogLevel.of(level), string(prefix), string(text));
                }
            } catch (Throwable ignored) {
                // A failing logger must not take the process down.
            }
        }
    }
}
