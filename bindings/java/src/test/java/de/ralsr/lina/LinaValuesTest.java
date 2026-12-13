package de.ralsr.lina;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.OffsetTime;
import java.time.Period;
import java.time.ZoneId;
import java.time.ZoneOffset;
import java.time.ZonedDateTime;
import java.util.ArrayList;
import java.util.Date;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.Test;

/** The native value encoding on its own, without the native library. */
class LinaValuesTest {
    enum Colour { RED }

    private static Object roundTrip(Object value) {
        return LinaValues.decode(LinaValues.encode(value));
    }

    @Test
    void valuesThatKeepTheirTypeRoundTrip() {
        for (Object value : List.of(
                true, 42, 9_999_999_999L, new BigInteger("123456789012345678901234567890"),
                new BigDecimal("1.50"), 0.25d, "grüß dich", List.of(1, "a"),
                Map.of("a", Map.of("b", List.of())), LocalDate.of(2026, 10, 20),
                LocalTime.of(1, 2, 3, 4), OffsetTime.of(1, 2, 3, 0, ZoneOffset.ofHoursMinutes(5, 30)),
                LocalDateTime.of(2026, 1, 1, 0, 0), ZonedDateTime.of(2026, 3, 29, 2, 30, 0, 0, ZoneId.of("Europe/Vienna")),
                ZonedDateTime.of(2026, 1, 1, 0, 0, 0, 0, ZoneOffset.ofHours(-3)), ZoneId.of("America/New_York"),
                ZoneOffset.ofHours(2), Period.of(1, -2, 3), Duration.ofSeconds(-1, 500))) {
            assertEquals(value, roundTrip(value), value.getClass().getName());
        }
        assertArrayEquals(new byte[] {1, 2}, (byte[]) roundTrip(new byte[] {1, 2}));
    }

    @Test
    void otherJavaTypesMapToTheNearestLinaType() {
        assertEquals(7, roundTrip((short) 7));
        assertEquals(7, roundTrip((byte) 7));
        assertEquals(1.5d, roundTrip(1.5f));
        assertEquals(5, roundTrip(BigInteger.valueOf(5)));
        assertEquals("NaN", roundTrip(Double.NaN));
        assertEquals("-Infinity", roundTrip(Double.NEGATIVE_INFINITY));
        assertEquals("x", roundTrip('x'));
        assertEquals("RED", roundTrip(Colour.RED));
        assertEquals("x", roundTrip(new StringBuilder("x")));
        assertEquals(List.of(1, 2), roundTrip(new int[] {1, 2}));
        assertEquals(List.of("a"), roundTrip(new String[] {"a"}));
        assertArrayEquals(new byte[] {3}, (byte[]) roundTrip(ByteBuffer.wrap(new byte[] {9, 3}).position(1)));
        assertEquals(Map.of("1", "one"), roundTrip(Map.of(1, "one")));
        assertEquals("v", roundTrip(Optional.of("v")));
        assertEquals(null, roundTrip(Optional.empty()));
        Instant instant = Instant.parse("2026-10-20T10:00:00Z");
        assertEquals(instant.atZone(ZoneOffset.UTC), roundTrip(instant));
        assertEquals(instant.atZone(ZoneOffset.UTC), roundTrip(Date.from(instant)));
        UUID id = UUID.randomUUID();
        assertEquals(id.toString(), roundTrip(id));
        record Point(int x, int y) {}
        assertEquals(Map.of("x", 1, "y", 2), roundTrip(new Point(1, 2)));
    }

    @Test
    void decodedContainersAreMutable() {
        @SuppressWarnings("unchecked")
        Map<String, Object> map = (Map<String, Object>) roundTrip(Map.of("a", List.of(1)));
        map.put("b", 2);
        @SuppressWarnings("unchecked")
        List<Object> list = (List<Object>) map.get("a");
        list.add(3);
        assertEquals(List.of(1, 3), list);
    }

    @Test
    void cyclesAndDeepNestingAreRefused() {
        Map<String, Object> cycle = new HashMap<>();
        cycle.put("self", cycle);
        assertTrue(assertThrows(IllegalArgumentException.class, () -> LinaValues.encode(cycle))
                .getMessage().contains("refers to itself"));
        List<Object> deep = new ArrayList<>();
        List<Object> current = deep;
        for (int i = 0; i < LinaValues.MAX_DEPTH + 5; i++) {
            List<Object> next = new ArrayList<>();
            current.add(next);
            current = next;
        }
        assertThrows(IllegalArgumentException.class, () -> LinaValues.encode(deep));
        // The same object twice, side by side, is no cycle.
        List<Integer> shared = List.of(1);
        assertEquals(List.of(List.of(1), List.of(1)), roundTrip(List.of(shared, shared)));
    }

    /** Lists nested {@code levels} deep around {@code null}, every other level a map. */
    static Object nested(int levels) {
        Object value = null;
        for (int i = 0; i < levels; i++) {
            if (i % 2 == 0) {
                List<Object> list = new ArrayList<>();
                list.add(true);
                list.add(value);
                value = list;
            } else {
                Map<String, Object> map = new HashMap<>();
                map.put("k", value);
                value = map;
            }
        }
        return value;
    }

    /** Runs {@code body} on a thread with a 256 KiB stack and rethrows what it threw. */
    static void onSmallStack(Runnable body) throws Throwable {
        AtomicReference<Throwable> thrown = new AtomicReference<>();
        Thread small = new Thread(null, () -> {
            try {
                body.run();
            } catch (Throwable e) {
                thrown.set(e);
            }
        }, "small-stack", 256 * 1024);
        small.start();
        small.join();
        if (thrown.get() != null) {
            throw thrown.get();
        }
    }

    @Test
    void deepValuesConvertOnASmallStack() throws Throwable {
        onSmallStack(() -> {
            byte[] deepest = LinaValues.encode(nested(LinaValues.MAX_DEPTH));
            // Compared as bytes: equals on the lists would recurse.
            assertArrayEquals(deepest, LinaValues.encode(LinaValues.decode(deepest)));
            for (int levels : new int[] {LinaValues.MAX_DEPTH + 1, 100_000}) {
                IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                        () -> LinaValues.encode(nested(levels)));
                assertTrue(error.getMessage().contains("more than 1000 levels"), error.getMessage());
            }
            // 100,000 arrays of one item each, around null.
            ByteBuffer deep = ByteBuffer.allocate(100_000 * 5 + 1).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            for (int i = 0; i < 100_000; i++) {
                deep.put((byte) 8).putInt(1);
            }
            deep.put((byte) 0);
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                    () -> LinaValues.decode(deep.array()));
            assertTrue(error.getMessage().contains("more than 1000 levels"), error.getMessage());
        });
    }

    @Test
    void damagedBytesAreRefused() {
        assertThrows(IllegalArgumentException.class, () -> LinaValues.decode(new byte[0]));
        assertThrows(IllegalArgumentException.class, () -> LinaValues.decode(new byte[] {99}));
        assertThrows(IllegalArgumentException.class, () -> LinaValues.decode(new byte[] {8, -1, -1, -1, 127}));
        assertThrows(IllegalArgumentException.class, () -> LinaValues.decode(new byte[] {0, 0}));
        assertThrows(IllegalArgumentException.class, () -> LinaValues.decode(new byte[] {10, 0, 0, 0, 0, 13, 1}));
    }
}
