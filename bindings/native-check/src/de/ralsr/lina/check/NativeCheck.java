package de.ralsr.lina.check;

import de.ralsr.lina.Lina;
import de.ralsr.lina.LinaCancellation;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaModule;
import de.ralsr.lina.LinaRunInfo;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

/**
 * Exercises lina-java where a native image differs from the JVM: every
 * downcall shape, the upcalls (log, property, module, stream read and
 * write), the backend chosen by default, native values, errors, compiled
 * programs and runs from several threads. Built into an image by
 * {@code cargo run -p xtask -- java native}; it prints one line per check and exits
 * with 1 at the first that fails.
 */
public final class NativeCheck {
    private static int checks;

    public static void main(String[] args) throws Exception {
        String expectedBackend = args.length > 0 ? args[0] : "ffm";
        check("version", !Lina.version().isBlank(), Lina.version());

        try (LinaEngine engine = Lina.builder()
                .moduleResolver(path -> path.equals("check::Fees")
                        ? LinaModule.of("%lina 0.1\nexport var fee = (n) -> n * 2")
                        : null)
                .build()) {
            check("backend", engine.backend().id().equals(expectedBackend), engine.backend().id());

            try (LinaScript script = engine.compile("""
                    %lina 0.1
                    input payload application/json
                    output application/json indent=false
                    ---
                    {total: sum(payload.items.price), n: sizeOf(payload.items)}""", "total.lina")) {
                String out = script.run(LinaInput.json("{\"items\":[{\"price\":1}, {\"price\":2.5}]}")).text();
                check("input totals", out.equals("{\"total\":3.5,\"n\":2}"), out);
                check("inputs", script.inputs().size() == 1 && script.usesInput("payload"), script.inputs().toString());

                byte[] program = script.toBytes();
                try (LinaScript loaded = engine.load(program)) {
                    String again = loaded.run(LinaInput.json("{\"items\":[{\"price\":4}]}")).text();
                    check("compiled program", again.equals("{\"total\":4,\"n\":1}"), again);
                }

                List<Future<String>> runs = new ArrayList<>();
                ExecutorService pool = Executors.newFixedThreadPool(4);
                try {
                    for (int i = 0; i < 16; i++) {
                        int n = i;
                        runs.add(pool.submit(() -> script
                                .run(LinaInput.json("{\"items\":[{\"price\":" + n + "}]}"))
                                .text()));
                    }
                    boolean ok = true;
                    for (int i = 0; i < runs.size(); i++) {
                        ok &= runs.get(i).get().equals("{\"total\":" + i + ",\"n\":1}");
                    }
                    check("threads", ok, runs.size() + " runs on 4 threads");
                } finally {
                    pool.shutdown();
                }
            }

            try (LinaScript script = engine.compile("%lina 0.1\noutput application/json indent=false\n---\n"
                    + "{ doubled: [1, 2, 3] map ((x) -> x * 2) }")) {
                String out = script.run(Map.of()).text();
                check("lina run", out.equals("{\"doubled\":[2,4,6]}"), out);
            }

            List<String> logs = new ArrayList<>();
            LinaRunOptions options = LinaRunOptions.builder()
                    .logger((level, prefix, text) -> logs.add(level + " " + prefix + " " + text))
                    .property("region", "eu")
                    .propertyResolver(name -> name.equals("tier") ? "gold" : null)
                    .fixedClock(Instant.parse("2026-01-02T03:04:05Z"))
                    .timeZone("UTC")
                    .build();
            try (LinaScript script = engine.compile("""
                    %lina 0.1
                    import prop from lina::Runtime
                    import fee from check::Fees
                    output application/json indent=false
                    ---
                    {fee: fee(21), region: prop("region"), tier: prop("tier"), now: now() as String, seen: log("seen", 1)}""")) {
                String out = script.run(Map.of(), options).text();
                check("upcalls", out.equals("{\"fee\":42,\"region\":\"eu\",\"tier\":\"gold\","
                        + "\"now\":\"2026-01-02T03:04:05Z\",\"seen\":1}"), out);
                check("log upcall", logs.equals(List.of("INFO seen 1")), logs.toString());
            }

            try (LinaScript script = engine.compile("""
                    %lina 0.1
                    input payload application/json
                    output application/json indent=false
                    ---
                    payload map {id: $.id + 1}""")) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                LinaRunInfo info = script.run(
                        new ByteArrayInputStream("[{\"id\":1}, {\"id\":2}]".getBytes(StandardCharsets.UTF_8)),
                        "application/json", out);
                String text = out.toString(StandardCharsets.UTF_8);
                check("streamed run", text.equals("[{\"id\":2},{\"id\":3}]") && info.streamed(),
                        text + " streamed=" + info.streamed());
            }

            try (LinaScript script = engine.compile("""
                    %lina 0.1
                    output application/java
                    ---
                    {name: payload.name, tags: payload.tags map upper($), total: payload.n + 1}""")) {
                Object value = script.evaluate(Map.of("payload", Map.of("name", "ada", "tags", List.of("a", "b"), "n", 41)));
                check("native values", String.valueOf(value).equals("{name=ada, tags=[A, B], total=42}"),
                        String.valueOf(value));
            }

            LinaLimits tiny = LinaLimits.builder().maxMemoryBytes(1).build();
            String source = "import prop from lina::Runtime\n---\nprop(\"region\")";
            expectError("compile limit", () -> engine.compile(source, "props.lina", tiny), "LR010");
            try (LinaScript script = engine.compile(source)) {
                LinaRunOptions untrusted = options.toBuilder().untrusted(true).build();
                expectError("untrusted", () -> script.run(Map.of(), untrusted), "LR009");
            }
            expectError("compile error", () -> engine.compile("%lina 0.1\n---\npayload."), "LP");
            try (LinaScript deep = engine.compile("%lina 0.1\nvar f = (n) -> if (n == 0) 0 else 1 + f(n - 1)\n---\nf(100000)")) {
                LinaRunOptions shallow = LinaRunOptions.of(LinaLimits.builder().maxCallDepth(100).build());
                expectError("depth limit", () -> deep.run(Map.of(), shallow), "LR010");
            }
            try (LinaScript slow = engine.compile("%lina 0.1\n---\nsizeOf((1 to 100000000) map $)")) {
                LinaCancellation cancellation = LinaCancellation.create();
                cancellation.cancel();
                LinaRunOptions cancelled = LinaRunOptions.builder()
                        .cancellation(cancellation)
                        .limits(LinaLimits.builder().timeout(Duration.ofSeconds(30)).build())
                        .build();
                expectError("cancellation", () -> slow.run(Map.of(), cancelled), "LR011");
            }
            try (LinaScript bad = engine.compile("%lina 0.1\ninput payload application/json\n---\npayload")) {
                expectError("format error", () -> bad.run(LinaInput.json("{nope")), "LR007");
            }
        }
        System.out.println("native-check: " + checks + " checks passed on " + expectedBackend);
    }

    private static void expectError(String name, Runnable action, String codePrefix) {
        try {
            action.run();
            check(name, false, "no error");
        } catch (LinaException e) {
            check(name, e.code().startsWith(codePrefix), e.code() + " " + e.getMessage().lines().findFirst().orElse(""));
        }
    }

    private static void check(String name, boolean ok, String detail) {
        checks++;
        System.out.println((ok ? "ok   " : "FAIL ") + name + ": " + detail);
        if (!ok) {
            System.exit(1);
        }
    }
}
