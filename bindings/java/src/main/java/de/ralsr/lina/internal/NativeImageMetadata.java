package de.ralsr.lina.internal;

import java.lang.foreign.AddressLayout;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.ValueLayout;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;

/**
 * Builds the GraalVM {@code reachability-metadata.json} that lina-java ships
 * under {@code META-INF/native-image/de.ralsr.lina/lina-java/}: the FFM downcall
 * and upcall shapes of {@link Abi} and the upcall target. The native library
 * itself is added by {@code de.ralsr.lina.nativeimage.LinaNativeImageFeature}.
 * A test keeps the checked-in file equal to {@link #json()}.
 */
public final class NativeImageMetadata {
    private NativeImageMetadata() {}

    /** A method an upcall stub targets, found reflectively. */
    public record UpcallTarget(String type, String method, List<String> parameters) {}

    private static final String SEGMENT = "java.lang.foreign.MemorySegment";

    /** The methods the log, read, write, property and module upcalls target. */
    public static final List<UpcallTarget> UPCALL_TARGETS = List.of(
            new UpcallTarget("de.ralsr.lina.Ffi$Logs", "onLog", List.of("int", SEGMENT, SEGMENT, SEGMENT)),
            new UpcallTarget("de.ralsr.lina.Ffi$Streams", "onRead", List.of(SEGMENT, SEGMENT, "long")),
            new UpcallTarget("de.ralsr.lina.Ffi$Streams", "onWrite", List.of(SEGMENT, SEGMENT, "long")),
            new UpcallTarget("de.ralsr.lina.Ffi$Properties", "onProperty", List.of(SEGMENT, SEGMENT)),
            new UpcallTarget("de.ralsr.lina.Ffi$Modules", "onModule", List.of(SEGMENT, SEGMENT, SEGMENT)));

    /** Classes that create FFM handles, cleaners, threads or loggers in static initializers. */
    public static final List<String> RUNTIME_INITIALIZED = List.of(
            "de.ralsr.lina.Ffi", "de.ralsr.lina.Ffi$Logs", "de.ralsr.lina.Ffi$Streams", "de.ralsr.lina.Ffi$Properties",
            "de.ralsr.lina.Ffi$Modules", "de.ralsr.lina.NativeHandle", "de.ralsr.lina.FfmBackend", "de.ralsr.lina.Backend",
            "de.ralsr.lina.LinaRunOptions", "de.ralsr.lina.LinaLogger$SystemLogger");

    /** The JNI-style type name GraalVM uses for a layout, such as {@code jlong} or {@code void*}. */
    public static String typeName(MemoryLayout layout) {
        if (layout instanceof AddressLayout) {
            return "void*";
        }
        if (layout instanceof ValueLayout.OfInt) {
            return "jint";
        }
        if (layout instanceof ValueLayout.OfLong) {
            return "jlong";
        }
        throw new IllegalArgumentException("unsupported layout " + layout);
    }

    private static String signature(FunctionDescriptor descriptor) {
        String result = descriptor.returnLayout().map(NativeImageMetadata::typeName).orElse("void");
        String parameters = descriptor.argumentLayouts().stream()
                .map(layout -> "\"" + typeName(layout) + "\"")
                .collect(Collectors.joining(", "));
        return "{ \"returnType\": \"" + result + "\", \"parameterTypes\": [" + parameters + "] }";
    }

    /** The distinct downcall shapes, in a stable order. */
    public static List<FunctionDescriptor> distinctDowncalls() {
        Set<String> seen = new LinkedHashSet<>();
        List<FunctionDescriptor> distinct = new ArrayList<>();
        for (FunctionDescriptor descriptor : Abi.downcallDescriptors().values()) {
            if (seen.add(signature(descriptor))) {
                distinct.add(descriptor);
            }
        }
        return distinct;
    }

    public static String json() {
        String downcalls = distinctDowncalls().stream()
                .map(descriptor -> "      " + signature(descriptor))
                .collect(Collectors.joining(",\n"));
        String upcalls = Abi.upcallDescriptors().stream()
                .map(descriptor -> "      " + signature(descriptor))
                .collect(Collectors.joining(",\n"));
        Map<String, List<UpcallTarget>> byType = new LinkedHashMap<>();
        for (UpcallTarget target : UPCALL_TARGETS) {
            byType.computeIfAbsent(target.type(), type -> new ArrayList<>()).add(target);
        }
        String reflection = byType.entrySet().stream()
                .map(entry -> "    {\n"
                        + "      \"type\": \"" + entry.getKey() + "\",\n"
                        + "      \"methods\": [\n"
                        + entry.getValue().stream()
                                .map(target -> "        { \"name\": \"" + target.method() + "\", \"parameterTypes\": ["
                                        + target.parameters().stream()
                                                .map(name -> "\"" + name + "\"")
                                                .collect(Collectors.joining(", "))
                                        + "] }")
                                .collect(Collectors.joining(",\n"))
                        + "\n      ]\n"
                        + "    }")
                .collect(Collectors.joining(",\n"));
        return "{\n"
                + "  \"foreign\": {\n"
                + "    \"downcalls\": [\n" + downcalls + "\n    ],\n"
                + "    \"upcalls\": [\n" + upcalls + "\n    ]\n"
                + "  },\n"
                + "  \"reflection\": [\n" + reflection + "\n  ]\n"
                + "}\n";
    }
}
