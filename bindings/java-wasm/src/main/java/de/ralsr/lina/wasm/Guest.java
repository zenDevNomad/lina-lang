package de.ralsr.lina.wasm;

import com.dylibso.chicory.runtime.ExportFunction;
import com.dylibso.chicory.runtime.HostFunction;
import com.dylibso.chicory.runtime.ImportValues;
import com.dylibso.chicory.runtime.Instance;
import com.dylibso.chicory.runtime.Memory;
import com.dylibso.chicory.wasi.WasiOptions;
import com.dylibso.chicory.wasi.WasiPreview1;
import com.dylibso.chicory.wasm.WasmModule;
import com.dylibso.chicory.wasm.types.FunctionType;
import com.dylibso.chicory.wasm.types.ValType;
import de.ralsr.lina.LinaCancellation;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaLogLevel;
import de.ralsr.lina.LinaLogger;
import de.ralsr.lina.LinaModule;
import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.wasm.internal.LinaCapiModule;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * One WebAssembly instance of {@code lina_capi.wasm} and the engines and
 * scripts created in it. Not thread-safe: only its worker's thread uses it.
 *
 * <p>The C ABI is the one of {@code lina.h} with 32-bit pointers and
 * {@code size_t}; struct offsets below are those of {@code wasm32}.
 */
final class Guest {
    /** A call into an instance. */
    interface Call<T> {
        T apply(Guest guest) throws IOException;
    }

    // LinaRunOptions on wasm32.
    private static final int OPTIONS_SIZE = 120;
    private static final int OPT_FLAGS = 4;
    private static final int OPT_MAX_CALL_DEPTH = 8;
    private static final int OPT_MAX_STEPS = 16;
    private static final int OPT_MAX_STRING_BYTES = 24;
    private static final int OPT_MAX_COLLECTION_LEN = 32;
    private static final int OPT_TIMEOUT_MS = 40;
    private static final int OPT_FIXED_CLOCK_MS = 48;
    private static final int OPT_RANDOM_SEED = 56;
    private static final int OPT_TIME_ZONE = 64;
    private static final int OPT_LOG = 68;
    private static final int OPT_CANCEL = 76;
    private static final int OPT_PROPERTIES = 80;
    private static final int OPT_PROPERTY_COUNT = 84;
    private static final int OPT_PROPERTY = 88;
    private static final int OPT_MAX_OUTPUT_BYTES = 96;
    private static final int OPT_MAX_JSON_DEPTH = 104;
    private static final int OPT_MAX_MEMORY_BYTES = 112;
    /** LinaInput, LinaReader: four 32-bit fields. LinaProperty: two. */
    private static final int INPUT_SIZE = 16;
    private static final int PROPERTY_SIZE = 8;
    private static final int RUN_FIXED_CLOCK = 1;
    private static final int RUN_RANDOM_SEED = 2;
    private static final int RUN_UNTRUSTED = 4;
    private static final int RUN_STREAMED = 1;
    /** Most bytes of panic output kept for an LI099 message. */
    private static final int PANIC_LIMIT = 4096;

    private final Instance instance;
    private final Memory memory;
    private final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    private final Map<Long, Integer> engines = new HashMap<>();
    private final Map<Long, Integer> scripts = new HashMap<>();
    /** The run in progress, for the host functions. */
    private Run current;

    private final ExportFunction alloc;
    private final ExportFunction free;
    private final ExportFunction version;
    private final ExportFunction runOptionsInit;
    private final ExportFunction engineNew;
    private final ExportFunction engineFree;
    private final ExportFunction engineCompile;
    private final ExportFunction engineLoad;
    private final ExportFunction scriptFree;
    private final ExportFunction scriptOutputMediaType;
    private final ExportFunction scriptInputCount;
    private final ExportFunction scriptInputName;
    private final ExportFunction scriptInputMediaType;
    private final ExportFunction scriptRun;
    private final ExportFunction scriptRunValue;
    private final ExportFunction scriptRunStream;
    private final ExportFunction scriptSerialize;
    private final ExportFunction resultBytes;
    private final ExportFunction resultLen;
    private final ExportFunction resultMediaType;
    private final ExportFunction resultFree;
    private final ExportFunction errorCode;
    private final ExportFunction errorKind;
    private final ExportFunction errorMessage;
    private final ExportFunction errorModule;
    private final ExportFunction errorHelp;
    private final ExportFunction errorRendered;
    private final ExportFunction errorLine;
    private final ExportFunction errorColumn;
    private final ExportFunction errorFree;
    private final ExportFunction errorDataPath;
    private final ExportFunction cancelNew;
    private final ExportFunction cancelFree;
    private final int logFn;
    private final int propertyFn;
    private final int readFn;
    private final int writeFn;
    private final int moduleFn;
    private final ExportFunction engineAddModuleResolver;
    /** The compilation in progress: its engine's resolvers and the buffers of their answers. */
    private List<LinaModuleResolver> compileResolvers;
    private Scratch compileScratch;
    private static final int MODULE_ERROR = 2;

    Guest(WasmModule module) {
        WasiPreview1 wasi = WasiPreview1.builder()
                .withOptions(WasiOptions.builder()
                        .withStdout(OutputStream.nullOutputStream())
                        .withStderr(new Bounded(stderr))
                        .build())
                .build();
        ImportValues imports = ImportValues.builder()
                .addFunction(wasi.toHostFunctions())
                .addFunction(hostFunctions())
                .build();
        this.instance = Instance.builder(module)
                .withImportValues(imports)
                .withMachineFactory(LinaCapiModule::create)
                .build();
        this.memory = instance.memory();
        this.alloc = instance.export("lina_wasm_alloc");
        this.free = instance.export("lina_wasm_free");
        this.version = instance.export("lina_version");
        this.runOptionsInit = instance.export("lina_run_options_init");
        this.engineNew = instance.export("lina_wasm_engine_new");
        this.engineFree = instance.export("lina_engine_free");
        this.engineCompile = instance.export("lina_engine_compile");
        this.engineLoad = instance.export("lina_engine_load");
        this.scriptFree = instance.export("lina_script_free");
        this.scriptOutputMediaType = instance.export("lina_script_output_media_type");
        this.scriptInputCount = instance.export("lina_script_input_count");
        this.scriptInputName = instance.export("lina_script_input_name");
        this.scriptInputMediaType = instance.export("lina_script_input_media_type");
        this.scriptRun = instance.export("lina_script_run");
        this.scriptRunValue = instance.export("lina_script_run_value");
        this.scriptRunStream = instance.export("lina_script_run_stream");
        this.scriptSerialize = instance.export("lina_script_serialize");
        this.resultBytes = instance.export("lina_result_bytes");
        this.resultLen = instance.export("lina_result_len");
        this.resultMediaType = instance.export("lina_result_media_type");
        this.resultFree = instance.export("lina_result_free");
        this.errorCode = instance.export("lina_error_code");
        this.errorKind = instance.export("lina_error_kind");
        this.errorMessage = instance.export("lina_error_message");
        this.errorModule = instance.export("lina_error_module");
        this.errorHelp = instance.export("lina_error_help");
        this.errorRendered = instance.export("lina_error_rendered");
        this.errorLine = instance.export("lina_error_line");
        this.errorColumn = instance.export("lina_error_column");
        this.errorFree = instance.export("lina_error_free");
        this.errorDataPath = instance.export("lina_error_data_path");
        this.cancelNew = instance.export("lina_cancel_new");
        this.cancelFree = instance.export("lina_cancel_free");
        this.logFn = i32(instance.export("lina_wasm_log_fn").apply());
        this.propertyFn = i32(instance.export("lina_wasm_property_fn").apply());
        this.readFn = i32(instance.export("lina_wasm_read_fn").apply());
        this.writeFn = i32(instance.export("lina_wasm_write_fn").apply());
        this.moduleFn = i32(instance.export("lina_wasm_module_fn").apply());
        this.engineAddModuleResolver = instance.export("lina_engine_add_module_resolver");
        int abi = i32(instance.export("lina_abi_version").apply());
        if (abi != 2) {
            throw new IllegalStateException("lina_capi.wasm has ABI version " + abi + ", expected 2");
        }
        int probe = allocate(128);
        try {
            memory.fill((byte) 0, probe, probe + 128);
            runOptionsInit.apply(probe);
            int size = memory.readInt(probe);
            if (size != OPTIONS_SIZE) {
                throw new IllegalStateException("lina_capi.wasm has a LinaRunOptions of " + size
                        + " bytes, expected " + OPTIONS_SIZE);
            }
        } finally {
            free.apply(probe, 128);
        }
    }

    private static int i32(long[] values) {
        return (int) values[0];
    }

    // -- host functions ------------------------------------------------------

    private HostFunction[] hostFunctions() {
        ValType i32 = ValType.I32;
        return new HostFunction[] {
            new HostFunction("lina_host", "cancelled", FunctionType.of(List.of(), List.of(i32)),
                    (instance, args) -> new long[] {current != null && current.cancellation != null
                            && current.cancellation.isCancelled() ? 1 : 0}),
            new HostFunction("lina_host", "log", FunctionType.of(List.of(i32, i32, i32, i32), List.of()),
                    (instance, args) -> {
                        onLog((int) args[0], (int) args[1], (int) args[2]);
                        return null;
                    }),
            new HostFunction("lina_host", "property", FunctionType.of(List.of(i32, i32), List.of(i32)),
                    (instance, args) -> new long[] {onProperty((int) args[1])}),
            new HostFunction("lina_host", "read", FunctionType.of(List.of(i32, i32, i32), List.of(i32)),
                    (instance, args) -> new long[] {onRead((int) args[1], (int) args[2])}),
            new HostFunction("lina_host", "write", FunctionType.of(List.of(i32, i32, i32), List.of(i32)),
                    (instance, args) -> new long[] {onWrite((int) args[1], (int) args[2])}),
            new HostFunction("lina_host", "module", FunctionType.of(List.of(i32, i32, i32), List.of(i32)),
                    (instance, args) -> new long[] {onModule((int) args[1], (int) args[2])}),
        };
    }

    private void onLog(int level, int prefix, int text) {
        Run run = current;
        if (run == null || run.logger == null) {
            return;
        }
        try {
            run.logger.log(LinaLogLevel.of(level), cString(prefix), cString(text));
        } catch (Throwable ignored) {
            // A failing logger must not break the run. Nothing may be
            // thrown into the instance: it would stop mid-call, with its
            // stack and state left as they were.
        }
    }

    private int onProperty(int name) {
        Run run = current;
        if (run == null || run.resolver == null) {
            return 0;
        }
        String value;
        try {
            value = run.resolver.apply(cString(name));
        } catch (Throwable e) {
            // A failing resolver answers "no such property".
            return 0;
        }
        return value == null ? 0 : run.scratch.cString(value);
    }

    private int onModule(int path, int kind) {
        List<LinaModuleResolver> resolvers = compileResolvers;
        Scratch scratch = compileScratch;
        if (resolvers == null || scratch == null) {
            return 0;
        }
        String name = cString(path);
        for (LinaModuleResolver resolver : resolvers) {
            LinaModule module;
            try {
                module = resolver.resolve(name);
            } catch (Throwable e) {
                String message = e.getMessage() == null ? e.toString() : e.getMessage();
                memory.writeI32(kind, MODULE_ERROR);
                return scratch.cString("cannot resolve `" + name + "`: " + message);
            }
            if (module != null) {
                return scratch.cString(module.source());
            }
        }
        return 0;
    }

    private int onRead(int buffer, int capacity) {
        Run run = current;
        if (run == null || run.in == null) {
            return -1;
        }
        try {
            int wanted = Math.min(capacity, run.buffer.length);
            int read;
            do {
                read = run.in.read(run.buffer, 0, wanted);
            } while (read == 0);
            if (read < 0) {
                return 0;
            }
            memory.write(buffer, run.buffer, 0, read);
            return read;
        } catch (Throwable e) {
            run.fail(e);
            return -1;
        }
    }

    private int onWrite(int bytes, int len) {
        Run run = current;
        if (run == null || run.out == null) {
            return 1;
        }
        try {
            run.out.write(memory.readBytes(bytes, len));
            return 0;
        } catch (Throwable e) {
            run.fail(e);
            return 1;
        }
    }

    // -- memory --------------------------------------------------------------

    private int allocate(int len) {
        int pointer = i32(alloc.apply(len));
        if (pointer == 0) {
            throw new OutOfMemoryError("the WebAssembly instance has no room for " + len + " bytes");
        }
        return pointer;
    }

    private String cString(int pointer) {
        return pointer == 0 ? null : memory.readCString(pointer, StandardCharsets.UTF_8);
    }

    /** Buffers allocated for one call, freed together. */
    private final class Scratch {
        private final List<long[]> buffers = new ArrayList<>();

        int alloc(int len) {
            int pointer = allocate(len);
            buffers.add(new long[] {pointer, len});
            return pointer;
        }

        int zeroed(int len) {
            int pointer = alloc(len);
            memory.fill((byte) 0, pointer, pointer + len);
            return pointer;
        }

        int bytes(byte[] bytes) {
            if (bytes.length == 0) {
                return 0;
            }
            int pointer = alloc(bytes.length);
            memory.write(pointer, bytes);
            return pointer;
        }

        int cString(String text) {
            byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
            int pointer = alloc(bytes.length + 1);
            memory.write(pointer, bytes);
            memory.writeByte(pointer + bytes.length, (byte) 0);
            return pointer;
        }

        int optionalCString(String text) {
            return text == null ? 0 : cString(text);
        }

        void close() {
            for (long[] buffer : buffers) {
                free.apply(buffer[0], buffer[1]);
            }
            buffers.clear();
        }
    }

    // -- errors and results --------------------------------------------------

    /** The error stored at {@code errorOut}, freed. */
    private LinaException takeError(int errorOut) {
        int error = memory.readInt(errorOut);
        if (error == 0) {
            return new LinaException("LI099", "internal", "Lina failed without an error", "", null, null, 0, 0);
        }
        try {
            return new LinaException(
                    cString(i32(errorCode.apply(error))),
                    cString(i32(errorKind.apply(error))),
                    cString(i32(errorMessage.apply(error))),
                    cString(i32(errorModule.apply(error))),
                    cString(i32(errorHelp.apply(error))),
                    cString(i32(errorRendered.apply(error))),
                    i32(errorLine.apply(error)),
                    i32(errorColumn.apply(error)),
                    cString(i32(errorDataPath.apply(error))));
        } finally {
            errorFree.apply(error);
        }
    }

    private LinaResult takeResult(int result) {
        try {
            int len = i32(resultLen.apply(result));
            int data = i32(resultBytes.apply(result));
            byte[] bytes = len == 0 ? new byte[0] : memory.readBytes(data, len);
            return LinaResult.of(bytes, cString(i32(resultMediaType.apply(result))));
        } finally {
            resultFree.apply(result);
        }
    }

    String panicMessage() {
        String text = stderr.toString(StandardCharsets.UTF_8).strip();
        int at = text.lastIndexOf("panicked at");
        return at < 0 ? text : text.substring(at);
    }

    // -- engines and scripts -------------------------------------------------

    String version() {
        return cString(i32(version.apply()));
    }

    /** Frees the engine or script {@code id} if this instance has it. */
    void free(long id) {
        Integer script = scripts.remove(id);
        if (script != null) {
            scriptFree.apply(script);
        }
        Integer engine = engines.remove(id);
        if (engine != null) {
            engineFree.apply(engine);
        }
    }

    private int engine(WasmEngine.Config config) {
        Integer existing = engines.get(config.id());
        if (existing != null) {
            return existing;
        }
        Scratch scratch = new Scratch();
        try {
            Map<String, byte[]> files = config.files();
            int array = files.isEmpty() ? 0 : scratch.zeroed(files.size() * INPUT_SIZE);
            int slot = array;
            for (Map.Entry<String, byte[]> file : files.entrySet()) {
                byte[] content = file.getValue();
                memory.writeI32(slot, scratch.cString(file.getKey()));
                memory.writeI32(slot + 4, scratch.bytes(content));
                memory.writeI32(slot + 8, content.length);
                slot += INPUT_SIZE;
            }
            int errorOut = scratch.zeroed(4);
            int engine = i32(engineNew.apply(array, files.size(), errorOut));
            if (engine == 0) {
                throw takeError(errorOut);
            }
            if (!config.resolvers().isEmpty()
                    && i32(engineAddModuleResolver.apply(engine, moduleFn, 0, errorOut)) != 0) {
                LinaException error = takeError(errorOut);
                engineFree.apply(engine);
                throw error;
            }
            engines.put(config.id(), engine);
            return engine;
        } finally {
            scratch.close();
        }
    }

    /**
     * Makes a call during which the script's engine may ask its resolvers,
     * which answer into {@code scratch}: compiling, and a run (a script's
     * first streamed run compiles its pipeline again).
     */
    private int resolving(WasmScript script, Scratch scratch, java.util.function.IntSupplier call) {
        compileResolvers = script.config().resolvers();
        compileScratch = scratch;
        try {
            return call.getAsInt();
        } finally {
            compileResolvers = null;
            compileScratch = null;
        }
    }

    /** What a compiled script tells about itself. */
    record ScriptInfo(String outputMediaType, List<LinaScript.Input> inputs) {}

    /** The script in this instance, compiled or loaded on first use. */
    private int script(WasmScript script) {
        Integer existing = scripts.get(script.id());
        if (existing != null) {
            return existing;
        }
        int engine = engine(script.config());
        Scratch scratch = new Scratch();
        try {
            int errorOut = scratch.zeroed(4);
            int handle;
            if (script.program() != null) {
                byte[] program = script.program();
                handle = i32(engineLoad.apply(engine, scratch.bytes(program), program.length, errorOut));
            } else {
                byte[] source = script.source().getBytes(StandardCharsets.UTF_8);
                handle = resolving(script, scratch, () -> i32(engineCompile.apply(engine, scratch.bytes(source),
                        source.length, scratch.optionalCString(script.name()), budget(scratch, script.limits()),
                        errorOut)));
            }
            if (handle == 0) {
                throw takeError(errorOut);
            }
            scripts.put(script.id(), handle);
            return handle;
        } finally {
            scratch.close();
        }
    }

    /** Compiles or loads the script here and describes it. */
    ScriptInfo describe(WasmScript script) {
        int handle = script(script);
        String output = cString(i32(scriptOutputMediaType.apply(handle)));
        int count = i32(scriptInputCount.apply(handle));
        List<LinaScript.Input> inputs = new ArrayList<>(count);
        for (int i = 0; i < count; i++) {
            inputs.add(new LinaScript.Input(cString(i32(scriptInputName.apply(handle, i))),
                    cString(i32(scriptInputMediaType.apply(handle, i)))));
        }
        return new ScriptInfo(output, List.copyOf(inputs));
    }

    byte[] serialize(WasmScript script) {
        int handle = script(script);
        Scratch scratch = new Scratch();
        try {
            int errorOut = scratch.zeroed(4);
            int result = i32(scriptSerialize.apply(handle, errorOut));
            if (result == 0) {
                throw takeError(errorOut);
            }
            return takeResult(result).bytes();
        } finally {
            scratch.close();
        }
    }

    // -- runs ----------------------------------------------------------------

    /** The state of a run that the host functions read. */
    private final class Run {
        final Scratch scratch = new Scratch();
        LinaLogger logger;
        Function<String, String> resolver;
        InputStream in;
        OutputStream out;
        byte[] buffer;
        IOException failure;
        int cancel;
        LinaCancellation cancellation;

        void fail(Throwable error) {
            if (failure == null) {
                failure = error instanceof IOException io ? io : new IOException(error);
            }
        }

        void close() {
            if (cancel != 0) {
                cancelFree.apply(cancel);
            }
            scratch.close();
        }
    }

    private int inputArray(Scratch scratch, Map<String, LinaInput> inputs) {
        if (inputs.isEmpty()) {
            return 0;
        }
        int array = scratch.zeroed(inputs.size() * INPUT_SIZE);
        int slot = array;
        for (Map.Entry<String, LinaInput> entry : inputs.entrySet()) {
            LinaInput input = entry.getValue();
            memory.writeI32(slot, scratch.cString(entry.getKey()));
            memory.writeI32(slot + 4, scratch.bytes(input.bytes()));
            memory.writeI32(slot + 8, input.bytes().length);
            memory.writeI32(slot + 12, scratch.optionalCString(input.mediaType()));
            slot += INPUT_SIZE;
        }
        return array;
    }

    private int budget(Scratch scratch, LinaLimits limits) {
        int opts = scratch.zeroed(OPTIONS_SIZE);
        runOptionsInit.apply(opts);
        memory.writeLong(opts + OPT_MAX_MEMORY_BYTES, limits.maxMemoryBytes());
        memory.writeLong(opts + OPT_TIMEOUT_MS, limits.timeoutMillis());
        return opts;
    }

    private int options(Run run, LinaRunOptions options) {
        Scratch scratch = run.scratch;
        LinaLimits limits = options.limits();
        int opts = budget(scratch, limits);
        memory.writeLong(opts + OPT_MAX_CALL_DEPTH, limits.maxCallDepth());
        memory.writeLong(opts + OPT_MAX_STEPS, limits.maxSteps());
        memory.writeLong(opts + OPT_MAX_STRING_BYTES, limits.maxStringBytes());
        memory.writeLong(opts + OPT_MAX_COLLECTION_LEN, limits.maxCollectionLen());
        memory.writeLong(opts + OPT_MAX_OUTPUT_BYTES, limits.maxOutputBytes());
        memory.writeLong(opts + OPT_MAX_JSON_DEPTH, limits.maxJsonDepth());
        int flags = options.untrusted() ? RUN_UNTRUSTED : 0;
        if (options.fixedClock() != null) {
            flags |= RUN_FIXED_CLOCK;
            memory.writeLong(opts + OPT_FIXED_CLOCK_MS, options.fixedClock().toEpochMilli());
        }
        if (options.randomSeed() != null) {
            flags |= RUN_RANDOM_SEED;
            memory.writeLong(opts + OPT_RANDOM_SEED, options.randomSeed());
        }
        memory.writeI32(opts + OPT_FLAGS, flags);
        if (options.timeZone() != null) {
            memory.writeI32(opts + OPT_TIME_ZONE, scratch.cString(options.timeZone()));
        }
        if (options.logger() != null) {
            run.logger = options.logger();
            memory.writeI32(opts + OPT_LOG, logFn);
        }
        Map<String, String> properties = options.properties();
        if (!properties.isEmpty()) {
            int array = scratch.zeroed(properties.size() * PROPERTY_SIZE);
            int slot = array;
            for (Map.Entry<String, String> entry : properties.entrySet()) {
                memory.writeI32(slot, scratch.cString(entry.getKey()));
                memory.writeI32(slot + 4, scratch.cString(entry.getValue()));
                slot += PROPERTY_SIZE;
            }
            memory.writeI32(opts + OPT_PROPERTIES, array);
            memory.writeI32(opts + OPT_PROPERTY_COUNT, properties.size());
        }
        if (options.propertyResolver() != null) {
            run.resolver = options.propertyResolver();
            memory.writeI32(opts + OPT_PROPERTY, propertyFn);
        }
        // The guest polls the Java token on the instance thread. Only
        // LinaCancellation's volatile field is shared with the caller.
        run.cancellation = options.cancellation();
        if (run.cancellation != null) {
            run.cancel = i32(cancelNew.apply());
            memory.writeI32(opts + OPT_CANCEL, run.cancel);
        }
        return opts;
    }

    LinaResult run(WasmScript script, Map<String, LinaInput> inputs, LinaRunOptions options, boolean value) {
        int handle = script(script);
        Run run = new Run();
        current = run;
        try {
            int array = inputArray(run.scratch, inputs);
            int opts = options(run, options);
            int errorOut = run.scratch.zeroed(4);
            ExportFunction function = value ? scriptRunValue : scriptRun;
            int result = resolving(script, run.scratch,
                    () -> i32(function.apply(handle, array, inputs.size(), opts, errorOut)));
            if (result == 0) {
                throw takeError(errorOut);
            }
            return takeResult(result);
        } finally {
            current = null;
            run.close();
        }
    }

    boolean runStream(WasmScript script, Map<String, LinaInput> inputs, InputStream payload, String mediaType,
            OutputStream out, LinaRunOptions options) throws IOException {
        int handle = script(script);
        Run run = new Run();
        run.in = payload;
        run.out = out;
        run.buffer = new byte[64 * 1024];
        current = run;
        try {
            int array = inputArray(run.scratch, inputs);
            int reader = run.scratch.zeroed(INPUT_SIZE);
            memory.writeI32(reader, run.scratch.cString("payload"));
            memory.writeI32(reader + 4, readFn);
            memory.writeI32(reader + 12, run.scratch.optionalCString(mediaType));
            int opts = options(run, options);
            int errorOut = run.scratch.zeroed(4);
            int route = resolving(script, run.scratch, () -> i32(scriptRunStream.apply(handle, array,
                    inputs.size(), reader, 1, writeFn, 0, opts, errorOut)));
            if (route < 0) {
                LinaException error = takeError(errorOut);
                if (run.failure != null) {
                    run.failure.addSuppressed(error);
                    throw run.failure;
                }
                throw error;
            }
            return route == RUN_STREAMED;
        } finally {
            current = null;
            run.close();
        }
    }

    /** Keeps the first {@link #PANIC_LIMIT} bytes written to it. */
    private static final class Bounded extends OutputStream {
        private final ByteArrayOutputStream target;

        Bounded(ByteArrayOutputStream target) {
            this.target = target;
        }

        @Override
        public void write(int b) {
            if (target.size() < PANIC_LIMIT) {
                target.write(b);
            }
        }

        @Override
        public void write(byte[] bytes, int offset, int length) {
            int room = PANIC_LIMIT - target.size();
            if (room > 0) {
                target.write(bytes, offset, Math.min(room, length));
            }
        }
    }
}
