package de.ralsr.lina.serve;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

class JsonTest {
    @Test
    void parsesEveryKind() throws Exception {
        Object value = Json.parse(" {\"a\": [1, -2.5e3, true, false, null], \"b\": \"x\\n\\u00e9\\ud83d\\ude00\\\"\","
                + " \"c\": {}, \"d\": [], \"e\": 123456789012345678901234567890} ");
        Map<String, Object> map = Json.object(value);
        assertEquals(Arrays.asList(1L, new BigDecimal("-2.5e3"), true, false, null), map.get("a"));
        assertEquals("x\n\u00e9\ud83d\ude00\"", map.get("b"));
        assertEquals(Map.of(), map.get("c"));
        assertEquals(List.of(), map.get("d"));
        assertEquals(new BigInteger("123456789012345678901234567890"), map.get("e"));
    }

    @Test
    void rejectsMalformedText() {
        for (String text : List.of("", "{", "[1,]", "{\"a\" 1}", "\"\\x\"", "tru", "1 2", "\"a\nb\"", "-", "01x")) {
            assertThrows(Json.ParseException.class, () -> Json.parse(text), text);
        }
        assertThrows(Json.ParseException.class, () -> Json.parse("[".repeat(10_000)));
    }

    @Test
    void writesAndRoundTrips() throws Exception {
        Map<String, Object> value = new LinkedHashMap<>();
        value.put("id", 7L);
        value.put("text", "q\"\\\n\t\u0001\ud83d\ude00");
        value.put("items", List.of(1, 2.5, true));
        value.put("none", null);
        String json = Json.write(value);
        assertEquals("{\"id\":7,\"text\":\"q\\\"\\\\\\n\\t\\u0001\ud83d\ude00\",\"items\":[1,2.5,true],\"none\":null}", json);
        Map<String, Object> back = Json.object(Json.parse(json));
        assertEquals(value.get("text"), back.get("text"));
        assertEquals("\"\\ud800\"", Json.write("\ud800"));
    }
}
