package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.OffsetDateTime;
import java.time.OffsetTime;
import java.time.Period;
import java.time.ZoneId;
import java.time.ZoneOffset;
import java.time.ZonedDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

/** Native values in and out, and properties for {@code lina::Runtime::prop}. */
class HostBindingsTest {
    static LinaEngine engine;

    @BeforeAll
    static void createEngines() {
        engine = Lina.engine();
    }

    @AfterAll
    static void closeEngines() {
        engine.close();
    }

    record Item(String sku, int qty) {}

    @Test
    void javaObjectsAreInputsWithoutADataFormat() {
        try (LinaScript script = engine.compile("""
                %lina 0.1
                output application/json indent=false
                ---
                {
                  skus: payload.items.sku,
                  total: sum(payload.items.qty),
                  due: payload.due + |P1D|,
                  dueType: typeOf(payload.due) as String,
                  bytes: sizeOf(payload.raw),
                  price: payload.price * 2,
                  big: payload.big + 1,
                  trace: meta.headers.trace,
                  flag: flags.flag
                }""")) {
            Map<String, Object> payload = new LinkedHashMap<>();
            payload.put("items", List.of(new Item("a", 2), new Item("b", 3)));
            payload.put("due", LocalDate.of(2026, 10, 20));
            payload.put("raw", new byte[] {1, 2, 3});
            payload.put("price", new BigDecimal("1.25"));
            payload.put("big", new BigInteger("123456789012345678901234567890"));
            LinaResult result = script.run(Map.of(
                    "payload", LinaInput.value(payload),
                    "meta", LinaInput.value(Map.of("headers", Map.of("trace", "t-1"))),
                    "flags", LinaInput.value(Map.of("flag", true))));
            assertEquals("{\"skus\":[\"a\",\"b\"],\"total\":5,\"due\":\"2026-10-21\",\"dueType\":\"Date\","
                    + "\"bytes\":3,\"price\":2.5,\"big\":123456789012345678901234567891,\"trace\":\"t-1\","
                    + "\"flag\":true}", result.text());
        }
    }

    @Test
    void javaOutputReturnsJavaObjects() {
        try (LinaScript script = engine.compile("""
                %lina 0.1
                output application/java
                ---
                {
                  int: 1, long: 9999999999, big: 123456789012345678901234567890, decimal: 1.50,
                  double: 0.5 as Number { class: "java.lang.Double" },
                  text: "x", yes: true, none: null, list: [1, [2]],
                  date: |2026-10-20|, time: |10:15:30|, offsetTime: |10:15:30+02:00|,
                  local: |2026-10-20T10:15:30|, zoned: |2026-10-20T10:15:30+02:00|,
                  zone: "Europe/Vienna" as TimeZone, period: |P1Y2M3D|, duration: |PT1H30M|,
                  binary: "hi" as Binary, uri: "urn:x" as Uri
                }""")) {
            assertTrue(script.writesValue());
            LinaResult result = script.run(Map.of());
            assertEquals(LinaValues.MEDIA_TYPE, result.mediaType());
            assertTrue(result.isValue());
            @SuppressWarnings("unchecked")
            Map<String, Object> value = (Map<String, Object>) result.value();
            assertEquals(1, value.get("int"));
            assertEquals(9999999999L, value.get("long"));
            assertEquals(new BigInteger("123456789012345678901234567890"), value.get("big"));
            assertEquals(new BigDecimal("1.50"), value.get("decimal"));
            assertEquals("x", value.get("text"));
            assertEquals(true, value.get("yes"));
            assertTrue(value.containsKey("none"));
            assertNull(value.get("none"));
            assertEquals(List.of(1, List.of(2)), value.get("list"));
            assertEquals(LocalDate.of(2026, 10, 20), value.get("date"));
            assertEquals(LocalTime.of(10, 15, 30), value.get("time"));
            assertEquals(OffsetTime.of(10, 15, 30, 0, ZoneOffset.ofHours(2)), value.get("offsetTime"));
            assertEquals(LocalDateTime.of(2026, 10, 20, 10, 15, 30), value.get("local"));
            assertEquals(ZonedDateTime.of(2026, 10, 20, 10, 15, 30, 0, ZoneOffset.ofHours(2)), value.get("zoned"));
            assertEquals(ZoneId.of("Europe/Vienna"), value.get("zone"));
            assertEquals(Period.of(1, 2, 3), value.get("period"));
            assertEquals(Duration.ofMinutes(90), value.get("duration"));
            assertArrayEquals("hi".getBytes(StandardCharsets.UTF_8), (byte[]) value.get("binary"));
            assertEquals("urn:x", value.get("uri"));
        }
    }

    @Test
    void evaluateReturnsObjectsWhateverTheOutput() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/json\n---\npayload map { n: $ * 2 }")) {
            assertFalse(script.writesValue());
            Object value = script.evaluate(Map.of("payload", List.of(1, 2)));
            assertEquals(List.of(Map.of("n", 2), Map.of("n", 4)), value);
            Map<String, Object> inputs = new LinkedHashMap<>();
            inputs.put("payload", LinaInput.json("[3]"));
            assertEquals(List.of(Map.of("n", 6)), script.evaluate(inputs));
        }
    }

    @Test
    void nullAndMissingNativeInputs() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/java\n---\npayload default 'none'")) {
            Map<String, Object> inputs = new LinkedHashMap<>();
            inputs.put("payload", null);
            assertEquals("none", script.evaluate(inputs));
        }
    }

    @Test
    void functionsHaveNoJavaForm() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/java\n---\n(x) -> x")) {
            LinaException error = assertThrows(LinaException.class, () -> script.run(Map.of()));
            assertEquals("LR007", error.code());
        }
    }

    @Test
    void streamedJavaOutputIsANativeValue() throws Exception {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/java\n---\npayload map ($ * 2)")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            LinaRunInfo info = script.run(Map.of(), new ByteArrayInputStream("[1, 2]".getBytes(StandardCharsets.UTF_8)),
                    "application/json", out, LinaRunOptions.defaults());
            assertFalse(info.streamed());
            assertEquals(List.of(2, 4), LinaValues.decode(out.toByteArray()));
        }
    }

    @Test
    void propertiesAnswerProp() {
        try (LinaScript script = engine.compile("""
                %lina 0.1
                import prop, props from lina::Runtime
                output application/java
                ---
                [prop('host'), prop('db.url'), prop('missing'), props()]""")) {
            AtomicInteger asked = new AtomicInteger();
            LinaRunOptions options = LinaRunOptions.builder()
                    .property("host", "example.org")
                    .propertyResolver(name -> {
                        asked.incrementAndGet();
                        return name.equals("db.url") ? "jdbc:h2:mem" : null;
                    })
                    .build();
            Object value = script.run(Map.of(), options).value();
            assertEquals(List.of("example.org", "jdbc:h2:mem", Map.of("host", "example.org")),
                    withoutNulls(value));
            assertEquals(2, asked.get());
        }
    }

    @Test
    void aFailingResolverAnswersNothing() {
        try (LinaScript script = engine.compile(
                "%lina 0.1\nimport prop from lina::Runtime\noutput application/java\n---\nprop('x') default 'fallback'")) {
            LinaRunOptions options = LinaRunOptions.builder()
                    .propertyResolver(name -> {
                        throw new IllegalStateException("config is down");
                    })
                    .build();
            assertEquals("fallback", script.evaluate(Map.of(), options));
        }
    }

    @Test
    void aResolverThrowingAnErrorAnswersNothing() {
        try (LinaScript script = engine.compile(
                "%lina 0.1\nimport prop from lina::Runtime\noutput application/java\n---\nprop('x') default 'fallback'")) {
            LinaRunOptions options = LinaRunOptions.builder()
                    .propertyResolver(name -> {
                        throw new AssertionError("config broke");
                    })
                    .build();
            for (int i = 0; i < 3; i++) {
                assertEquals("fallback", script.evaluate(Map.of(), options));
            }
        }
    }

    @Test
    void propNeedsAnImport() {
        try (LinaScript script = engine.compile("%lina 0.1\n---\nprop('host')")) {
            assertEquals("LR004", assertThrows(LinaException.class, () -> script.run(Map.of())).code());
        }
    }

    private static Object withoutNulls(Object value) {
        List<Object> items = new ArrayList<>((List<?>) value);
        items.removeIf(item -> item == null);
        return items;
    }

    @Test
    void offsetDateTimesAndInstantsAreDateTimes() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/java\n---\npayload")) {
            OffsetDateTime offset = OffsetDateTime.of(2026, 1, 2, 3, 4, 5, 6_000_000, ZoneOffset.ofHours(-5));
            assertEquals(offset.toZonedDateTime(), script.evaluate(Map.of("payload", offset)));
            ZonedDateTime vienna = ZonedDateTime.of(2026, 7, 1, 12, 0, 0, 0, ZoneId.of("Europe/Vienna"));
            assertEquals(vienna, script.evaluate(Map.of("payload", vienna)));
        }
    }
}
