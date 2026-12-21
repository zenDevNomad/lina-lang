package de.ralsr.lina.serve;

import static de.ralsr.lina.serve.JsonProjectionExecutor.execute;
import static de.ralsr.lina.serve.ServeTestSupport.binary;
import static java.nio.charset.StandardCharsets.UTF_8;
import static org.junit.jupiter.api.Assertions.*;

import de.ralsr.lina.LinaInput;
import de.ralsr.lina.serve.JsonProjectionExecutor.Limits;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.math.BigDecimal;
import java.util.List;
import java.util.Map;
import java.util.StringJoiner;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class JsonProjectionExecutorTest {
    private static final String ORDERS = """
            (payload filter (o) -> o.status == "paid" && o.total >= 100)
              map (o) -> { id: o.id, region: o.region, total: o.total, itemCount: sizeOf(o.items) }
            """;
    private static final Limits LIMITS = Limits.defaults();
    private LinaServeClient client;

    @BeforeEach
    void start() {
        client = LinaServeClient.builder().binary(binary()).start();
    }

    @AfterEach
    void stop() {
        if (client != null) {
            client.close();
        }
    }

    private ServeScript compile(boolean indent, String body) {
        ServeScript script = client.compile("%lina 0.1\noutput application/json indent=" + indent + "\n---\n" + body);
        assertNotNull(script.projectionPlan(), body);
        assertEquals(indent, script.projectionPlan().indent());
        assertEquals(script.outputMediaType(), script.projectionPlan().outputMime());
        return script;
    }

    private byte[] project(ServeScript script, String json) {
        byte[] bytes = json.getBytes(UTF_8);
        return execute(script.projectionPlan(), bytes, 0, bytes.length, LIMITS);
    }

    private void parity(ServeScript script, String json) {
        byte[] local = project(script, json);
        assertNotNull(local, json);
        assertArrayEquals(client.run(script, LinaInput.json(json)).bytes(), local, json);
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        var result = client.runStream(script, Map.of(), new ByteArrayInputStream(json.getBytes(UTF_8)),
                "application/json", output, ServeRunOptions.defaults());
        assertEquals(script.projectionPlan().streamed(), result.streamed(), json);
        assertEquals(script.projectionPlan().outputMime(), result.mediaType());
        assertArrayEquals(output.toByteArray(), local, json);
    }

    @Test
    void materializedObjectsPreserveFieldsCountsAndIndentation() {
        for (boolean indent : new boolean[] {false, true}) {
            try (var script = compile(indent, "{label:payload.z, id:payload.a, n:sizeOf(payload.rows), copy:payload.a}")) {
                assertFalse(script.projectionPlan().streamed());
                for (String json : List.of("{}", "{\"rows\":null,\"z\":false}",
                        " {\"a\":1.50, \"rows\":[{},[1,2],null], \"z\":\"🦊東京\"} \n",
                        "{\"a\":-0.00,\"rows\":[],\"z\":\"a\\\"b\\n\"}")) {
                    parity(script, json);
                }
                for (String bad : List.of("[]", "true", "{\"z\":1,\"z\":2}", "{\"rows\":\"x\"}",
                        "{\"a\":{}}", "{\"z\":[]}", "{\"a\":1} {}", "{\"rows\":[1,]}", "{\"z\":\"\\u00df\"}")) {
                    assertNull(project(script, bad), bad);
                }
            }
        }
    }

    @Test
    void exactIntegerArithmeticPreservesWorkerResultsAndDeclinesNonIntegers() {
        for (String body : List.of("payload + 1", "3 - payload", "payload * payload",
                "{a:payload + 2147483647, b:payload - 1, c:payload * 7}")) {
            try (var script = compile(false, body)) {
                for (String input : List.of("0", "-0", "7", "  -13\n", "2147483647", "-2147483648")) {
                    parity(script, input);
                }
                for (String input : List.of("", "-", "null", "\"1\"", "true", "[1]", "{}", "1.0", "1e2",
                        "1 2", "+1", "01", "2147483648", "-2147483649", "9223372036854775808")) {
                    assertNull(project(script, input), input);
                }
            }
        }
        try (var script = compile(true, "{id:payload.id, cost:payload.a * payload.b, delta:payload.b - payload.a}")) {
            parity(script, "{\"id\":1,\"a\":-2147483648,\"b\":2147483647}");
            parity(script, "{\"a\":0,\"b\":-5}");
            for (String a : List.of("null", "true", "\"1\"", "1.25", "1e2", "2147483648", "[]", "{}")) {
                assertNull(project(script, "{\"a\":" + a + ",\"b\":3}"));
            }
            assertNull(project(script, "{\"b\":1}"));
        }
    }

    @Test
    void documentBudgetsAndOffsets() {
        try (var script = compile(false, "payload + 1")) {
            var plan = script.projectionPlan();
            byte[] data = "x99y".getBytes(UTF_8);
            assertArrayEquals("100".getBytes(UTF_8), execute(plan, data, 1, 2,
                    new Limits(8192, 8192, 1000, 0, 0, 0, 64L << 20, 500, 30000)));
            for (var limits : List.of(new Limits(8192, 2, 1000),
                    new Limits(8192, 8192, 1000, 1, 0, 0, 0, 0, 0),
                    new Limits(8192, 8192, 1000, 0, 1, 0, 0, 0, 0),
                    new Limits(8192, 8192, 1000, 0, 0, 1, 0, 0, 0))) {
                assertNull(execute(plan, data, 1, 2, limits));
            }
        }
    }

    // Same sequence and compact number spellings as website/scripts/benchmark-orders.mjs.
    private static String orders(int count, boolean matchAll) {
        String[] regions = {"EU", "US", "APAC", "LATAM"};
        String[] statuses = {"paid", "paid", "pending", "cancelled"};
        StringJoiner rows = new StringJoiner(",", "[", "]");
        for (int i = 0; i < count; i++) {
            StringJoiner items = new StringJoiner(",", "[", "]");
            for (int j = 0; j <= i % 3; j++) {
                items.add(String.format(java.util.Locale.ROOT, "{\"sku\":\"SKU-%03d\",\"qty\":%d,\"price\":%s}",
                        (i + j * 7) % 90, j % 3 + 1, 5.5 + (i + j * 13) % 40));
            }
            String total = BigDecimal.valueOf((matchAll ? 11500 : 1500) + i * 737 % 48500, 2)
                    .stripTrailingZeros().toPlainString();
            rows.add(String.format(java.util.Locale.ROOT,
                    "{\"id\":\"ORD-%06d\",\"customerId\":\"C-%04d\",\"region\":\"%s\",\"status\":\"%s\",\"total\":%s,\"items\":%s}",
                    i, i % 2000, regions[i % 4], matchAll ? "paid" : statuses[i % 4], total, items));
        }
        return rows.toString();
    }

    @Test
    void generatedOrders() {
        for (boolean indent : new boolean[] {false, true}) {
            try (ServeScript script = compile(indent, ORDERS)) {
                for (int i = 1; i <= 25; i++) {
                    parity(script, orders(i, false));
                    parity(script, orders(i, true));
                }
            }
        }
    }

    @Test
    void fieldsCountsAndIndexes() {
        for (boolean indent : new boolean[] {false, true}) {
            try (ServeScript script = compile(indent, "payload map {row: $$, id: $.id, n: sizeOf($.items)}")) {
                parity(script, " [ {}, {\"items\":[],\"id\":null}, {\"id\":true,\"items\": null},"
                        + "{\"items\":[{},[1,2],\"a\\\"b\",false,null],\"id\":\"€東京🦀\"},{} ]\t\r\n");
                parity(script, "[{\"x\":false,\"x\":42,\"id\":1,\"other\":"
                        + "[".repeat(998) + "\"\\uD834\\uDD1E\"" + "]".repeat(998) + "}]");
                parity(script, "[{\"items\":[" + "0,".repeat(109) + "0]}]");
                for (String json : List.of("[{\"id\":1,\"id\":2}]", "[{\"items\":\"abc\"}]",
                        "[{\"items\":{}}]", "[{\"id\":[]}]", "[{\"id\":{}}]", "[{\"\\u0069d\":1}]")) {
                    assertNull(project(script, json));
                    assertNotNull(client.run(script, LinaInput.json(json)).bytes());
                }
            }
        }
    }

    @Test
    void filtersShortCircuitAndCountOnlyEmittedRows() {
        try (ServeScript script = compile(true, """
                ((payload filter (($.ok == true || $.name != "ß") && ($.a > 1.25 || $.b <= 0)))
                    filter ($.x < 10)) map {index: $$, n: $.a}
                """)) {
            parity(script, """
                    [{"ok":false,"name":"ß"},
                     {"ok":true,"a":1.2501,"x":1},
                     {"ok":false,"name":"a","a":1.25,"b":0,"x":10},
                     {"ok":true,"a":-3,"b":-1,"x":9}]
                    """);
        }
        try (ServeScript script = compile(false, "(payload filter ($.n >= 100)) map $.n")) {
            parity(script, "[{\"n\":99.9999999999999999},{\"n\":100},{\"n\":100.00},{\"n\":100.0}]");
            for (String value : List.of("100.0000000000000001", "1e2", "1E+2", "1234567890123456789012345")) {
                String json = "[{\"n\":" + value + "}]";
                assertNull(project(script, json));
                assertNotNull(client.run(script, LinaInput.json(json)).bytes());
            }
            for (String value : List.of("null", "\"abc\"", "false", "{}", "[]")) {
                assertNull(project(script, "[{\"n\":" + value + "}]"));
            }
            assertNull(project(script, "[{}]"));
            LinaServeException e = assertThrows(LinaServeException.class,
                    () -> client.run(script, LinaInput.json("[{\"n\":\"abc\"}]")));
            assertEquals("LR001", e.code());
        }
        try (ServeScript script = compile(false, "(payload filter ($.n > 999999999999999999)) map $$")) {
            assertNull(project(script, "[{\"n\":0.01}]"));
        }
    }

    @Test
    void scalarSpellingsAndUnicode() {
        for (boolean indent : new boolean[] {false, true}) {
            try (ServeScript script = compile(indent, "payload map $.s")) {
                parity(script, """
                        [{"s":"🦊東京☃"},{"s":"a\\\"b\\\\c\\n\\b\\r\\f\\t"},{"s":1.50},{"s":-0.0},
                         {"s":-0},{"s":0.00000000000000001},{"s":false},{},{"s":null}]
                        """);
                for (String string : List.of("\\u0041", "\\/", "\\ud83e\\udd8a", "\u007f", "\u200e", "\ufeff")) {
                    String json = "[{\"s\":\"" + string + "\"}]";
                    assertNull(project(script, json));
                    assertNotNull(client.run(script, LinaInput.json(json)).bytes());
                }
            }
        }
        try (ServeScript script = compile(false, "(payload filter ($.s == \"é\")) map $$")) {
            parity(script, "[{\"s\":\"a\"},{\"s\":\"é\"}]");
            assertNull(project(script, "[{\"s\":\"\\u00e9\"}]"));
            assertNull(project(script, "[{\"s\":\"\\n\"}]"));
        }
    }

    @Test
    void malformedDocumentsIncludingSkippedValues() {
        try (ServeScript script = compile(false, "payload map $.id")) {
            for (String bad : List.of("[", "[{},]", "[{}]x", "[{}][{}]", "[{} {}", "[{,}]", "[{\"id\":1,}]",
                    "[{\"id\" 0}]", "[{\"id\":}]", "[{\"id\":01}]", "[{\"id\":NaN}]", "[{\"id\":1.}]",
                    "[{\"id\":.2}]", "[{\"id\":-}]", "[{\"id\":1e}]", "[{\"x\":[1,]}]", "[{\"x\":[1 2]}]",
                    "[{\"x\":[,]}]", "[{\"x\":[{1:2}]}]", "[{\"x\":{\"a\":true,}}]", "[{\"x\":[false}}]",
                    "[{\"x\":tru}]", "[{\"x\":nun}]", "[{\"x\":\"\\q\"}]", "[{\"x\":\"\\u0G01\"}]",
                    "[{\"x\":\"\\ud800\"}]", "[{\"x\":\"\\ud800\\u0000\"}]", "[{\"x\":\"\\udfff\"}]")) {
                assertNull(project(script, bad), bad);
                assertThrows(LinaServeException.class, () -> client.run(script, LinaInput.json(bad)), bad);
            }
            for (int c = 0; c < 32; c++) {
                assertNull(project(script, "[{\"x\":\"" + (char) c + "\"}]"));
            }
            for (String decline : List.of("", "null", "{}", "\ufeff[]", "[null]", "[1]", "[[]]", "[\f{}]")) {
                assertNull(project(script, decline));
            }
            byte[] valid = orders(1, true).getBytes(UTF_8);
            for (int i = 0; i < valid.length; i++) {
                assertNull(execute(script.projectionPlan(), valid, 0, i, LIMITS));
            }
        }
    }

    @Test
    void rejectsInvalidUtf8EvenInUnselectedStrings() {
        try (ServeScript script = compile(false, "payload map $.id")) {
            for (String hex : List.of("80", "c0af", "c2", "e08080", "eda080", "f0808080", "f4908080", "ff")) {
                ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                bytes.writeBytes("[{\"x\":\"".getBytes(UTF_8));
                bytes.writeBytes(java.util.HexFormat.of().parseHex(hex));
                bytes.writeBytes("\"}]".getBytes(UTF_8));
                byte[] bad = bytes.toByteArray();
                assertNull(execute(script.projectionPlan(), bad, 0, bad.length, LIMITS));
                assertThrows(LinaServeException.class,
                        () -> client.run(script, LinaInput.of(bad, "application/json")));
            }
        }
    }

    @Test
    void slicesAndLimits() {
        try (ServeScript script = compile(false, "payload map {longColumnName: $.id}")) {
            ProjectionPlan plan = script.projectionPlan();
            String row = "[{\"id\":3}]";
            byte[] input = ("x" + row + "y").getBytes(UTF_8);
            int length = row.length();
            byte[] expected = client.run(script, LinaInput.json(row)).bytes();
            assertArrayEquals(expected, execute(plan, input, 1, length, new Limits(length, expected.length, 2)));
            assertNull(execute(plan, input, -1, length, LIMITS));
            assertNull(execute(plan, input, Integer.MAX_VALUE, length, LIMITS));
            assertNull(execute(plan, input, 1, Integer.MAX_VALUE, LIMITS));
            assertNull(execute(plan, input, 1, length, new Limits(length, expected.length - 1, 2)));
            assertNull(execute(plan, input, 1, length, new Limits(length - 1, 100, 2)));
            assertNull(execute(plan, input, 1, length, new Limits(length, 100, 1)));
            assertNull(project(script, "[{\"x\":" + "[".repeat(999) + "]".repeat(999) + "}]"));
            for (Limits limits : List.of(new Limits(100, 100, 2, 5, 0, 0, 0, 0, 0),
                    new Limits(100, 100, 2, 0, 1, 0, 0, 0, 0),
                    new Limits(100, 100, 2, 0, 0, 1, 0, 0, 0),
                    new Limits(100, 100, 2, 0, 0, 0, 1_000_000, 0, 0),
                    new Limits(100, 100, 2, 0, 0, 0, 0, 0, 10))) {
                assertNull(execute(plan, input, 1, length, limits));
            }
            LinaServeException error = assertThrows(LinaServeException.class, () -> client.run(script,
                    Map.of("payload", LinaInput.json(row)), ServeRunOptions.builder().maxOutputBytes(2).build()));
            assertEquals("LR010", error.code());
        }
    }

    @Test
    void productionBudgetsAndExactBounds() {
        try (ServeScript script = compile(false, ORDERS)) {
            var plan = script.projectionPlan();
            byte[] data = orders(25, true).getBytes(UTF_8);
            int length = data.length;
            byte[] expected = client.run(script, LinaInput.json(new String(data, UTF_8))).bytes();
            long rows = length / 2 + 1;
            long steps = 1 + rows * 5; // filter and map, plus one sizeOf
            for (Limits limits : List.of(
                    new Limits(8192, 8192, 1000, 0, 0, 0, 64L << 20, 500, 30_000),
                    new Limits(8192, 8192, 1000, 0, 0, 0, 512L << 20, 500, 120_000),
                    new Limits(8192, 8192, 1000, steps, rows, length, 8L << 20, 1, 50))) {
                assertArrayEquals(expected, execute(plan, data, 0, length, limits));
            }
            for (Limits limits : List.of(
                    new Limits(8192, 8192, 1000, steps - 1, 0, 0, 0, 0, 0),
                    new Limits(8192, 8192, 1000, 0, rows - 1, 0, 0, 0, 0),
                    new Limits(8192, 8192, 1000, 0, 0, length - 1, 0, 0, 0),
                    new Limits(8192, 8192, 1000, 0, 0, 0, (8L << 20) - 1, 0, 0),
                    new Limits(8192, 8192, 1000, 0, 0, 0, 0, 0, 49))) {
                assertNull(execute(plan, data, 0, length, limits));
            }
        }
    }

    @Test
    void planConstantsAndRepeatedReadsCountTowardBudgets() {
        try (var script = compile(false, "(payload filter ($.x != \"東京\")) map "
                + "{a: sizeOf($.y), b: sizeOf($.y), c: $.x, d: $.x}")) {
            var plan = script.projectionPlan();
            assertEquals(6, plan.maxConstantBytes());
            assertEquals(2, plan.sizeOfCount());
            byte[] input = "[{}]".getBytes(UTF_8);
            assertNull(execute(plan, input, 0, 4, new Limits(100, 100, 2, 0, 3, 0, 0, 0, 0)));
            assertNull(execute(plan, input, 0, 4, new Limits(100, 100, 2, 0, 0, 5, 0, 0, 0)));
        }
        try (var script = compile(false, "payload map {longColumn: $.x}")) {
            assertEquals(10, script.projectionPlan().maxConstantBytes());
        }
    }

    @Test
    void collectionLimitIncludesTheWorkersStageCallbacks() {
        String body = "payload";
        for (int i = 0; i < 5; i++) {
            body = "(" + body + " filter ($.x == 0))";
        }
        try (var script = compile(false, body + " map $.x")) {
            byte[] data = "[{\"x\":0}]".getBytes(UTF_8);
            var plan = script.projectionPlan();
            assertEquals(6, plan.stageCount());
            assertNull(execute(plan, data, 0, data.length, new Limits(8192, 8192, 1000, 0, 5, 0, 0, 0, 0)));
            var error = assertThrows(LinaServeException.class, () -> client.runStream(script, Map.of(),
                    new ByteArrayInputStream(data), "application/json", new ByteArrayOutputStream(),
                    ServeRunOptions.builder().maxCollectionLen(5).build()));
            assertEquals("LR010", error.code());

            var expected = new ByteArrayOutputStream();
            client.runStream(script, Map.of(), new ByteArrayInputStream(data), "application/json", expected,
                    ServeRunOptions.builder().maxCollectionLen(6).build());
            assertArrayEquals(expected.toByteArray(),
                    execute(plan, data, 0, data.length, new Limits(8192, 8192, 1000, 0, 6, 0, 0, 0, 0)));
        }
    }

    @Test
    void onlyEmptyInputNeedsMaterializedMetadata() {
        try (var script = compile(false, "(payload filter ($.x == 1)) map $.x")) {
            for (String json : List.of("[]", " [ ] ", "[{\"x\":1}]", "[{\"x\":2}]")) {
                var out = new ByteArrayOutputStream();
                var result = client.runStream(script, Map.of(), new ByteArrayInputStream(json.getBytes(UTF_8)),
                        "application/json", out, ServeRunOptions.defaults());
                boolean nonempty = json.contains("{");
                assertEquals(nonempty, result.streamed());
                if (nonempty) {
                    assertArrayEquals(out.toByteArray(), project(script, json));
                } else {
                    assertNull(project(script, json));
                }
            }
        }
    }

    @Test
    void unsupportedPlansAreOptional() throws Exception {
        String wire = """
                {"version":2,"input":"Rows","indent":false,"output_mime":"application/json","fields":[{"name":"a","size_only":false}],
                 "filters":[],"output":{"Scalar":{"Field":0}}}
                """;
        assertNotNull(ProjectionPlan.parse(Json.parse(wire)));
        String number = """
                {"version":2,"input":"Number","indent":false,"output_mime":"application/json","fields":[],
                 "filters":[],"output":{"Scalar":{"op":"+","left":"Payload","right":{"Integer":1}}}}
                """;
        assertNotNull(ProjectionPlan.parse(Json.parse(number)));
        for (String bad : List.of("null", "[]", "{}", wire.replace(":2,", ":1,"), wire.replace("Rows", "Unknown"),
                number.replace("+", "/"), number.replace("Number", "Rows"), number.replace("Number", "Object"),
                number.replace("Integer", "Field"), number.replace(":1}", ":2147483648}"), number.replace("Payload", "Index"),
                wire.replace("Field", "Future"), wire.replace("Field", "Size"), wire.replace(":0", ":1"),
                wire.replace("false", "null"), wire.replace("[]", "[{\"Unknown\":{}}]"),
                wire.replace("[]", "[{\"And\":[]}]"), wire.replace("[]", "[null]"))) {
            Map<String, Object> response = new java.util.HashMap<>();
            response.put("inputs", List.of());
            response.put("projection_plan", Json.parse(bad));
            assertNull(new ServeScript("source", null, response, ignored -> {}).projectionPlan(), bad);
        }
        try (ServeScript script = client.compile("payload map ($.a + 1)")) {
            assertNull(script.projectionPlan());
        }
    }
}
