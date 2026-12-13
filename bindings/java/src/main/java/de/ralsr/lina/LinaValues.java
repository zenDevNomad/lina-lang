package de.ralsr.lina;

import java.io.ByteArrayOutputStream;
import java.lang.reflect.Array;
import java.lang.reflect.RecordComponent;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.time.DateTimeException;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.OffsetDateTime;
import java.time.OffsetTime;
import java.time.Period;
import java.time.ZoneId;
import java.time.ZoneOffset;
import java.time.ZonedDateTime;
import java.util.AbstractMap;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Calendar;
import java.util.Date;
import java.util.GregorianCalendar;
import java.util.IdentityHashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Converts Java objects to Lina values and back, in the native value
 * encoding ({@value #MEDIA_TYPE}) of the C ABI: {@link LinaInput#value(Object)} passes an
 * object as an input without a data format, and a script whose output is
 * {@code application/java} returns objects ({@link LinaResult#value()},
 * {@link LinaScript#evaluate(Map)}).
 *
 * <p>Java to Lina:
 * <ul>
 *   <li>{@code null} and {@link Optional#empty()}: Null
 *   <li>{@link Boolean}: Boolean
 *   <li>{@link Byte}, {@link Short}, {@link Integer}, {@link Long}, {@link BigInteger},
 *       {@link BigDecimal}, {@link Float}, {@link Double} (NaN and the infinities become
 *       the Strings {@code "NaN"}, {@code "Infinity"}, {@code "-Infinity"}): Number
 *   <li>{@link CharSequence}, {@link Character}, enums (their name): String
 *   <li>{@code byte[]}, {@link ByteBuffer} (its remaining bytes): Binary
 *   <li>{@link Map}: Object, keys written with {@code String.valueOf}
 *   <li>{@link Iterable}, arrays, records (their components, as an Object): Array or Object
 *   <li>{@link LocalDate}: Date; {@link LocalTime}: LocalTime; {@link OffsetTime}: Time;
 *       {@link LocalDateTime}: LocalDateTime; {@link ZonedDateTime}, {@link OffsetDateTime},
 *       {@link Instant} (in UTC), {@link Date}, {@link Calendar}: DateTime;
 *       {@link ZoneId}: TimeZone; {@link Period}, {@link Duration}: Period
 *   <li>anything else: String, from {@code toString()}
 * </ul>
 *
 * <p>Lina to Java:
 * <ul>
 *   <li>Null: {@code null}; Boolean: {@link Boolean}; String: {@link String};
 *       Binary: {@code byte[]}
 *   <li>Number: {@link Integer} or {@link Long} for integers that fit, else
 *       {@link BigInteger}; {@link BigDecimal} for decimals (with their scale);
 *       {@link Double} for floating-point numbers
 *   <li>Array and Range: a mutable {@link List}; Object: a mutable
 *       {@link LinkedHashMap} in key order (of repeated keys, the last value wins)
 *   <li>Date: {@link LocalDate}; LocalTime: {@link LocalTime}; Time: {@link OffsetTime};
 *       LocalDateTime: {@link LocalDateTime}; DateTime: {@link ZonedDateTime};
 *       TimeZone: {@link ZoneId}; Period: {@link Period} or {@link Duration}
 *   <li>Regex, Uri, Key, Namespace: {@link String}. Functions and types have
 *       no Java form; returning one fails with {@code LR007}.
 * </ul>
 */
public final class LinaValues {
    private LinaValues() {}

    /** The media type of the native value encoding. */
    public static final String MEDIA_TYPE = "application/vnd.lina.value";

    /**
     * How deeply maps, collections and arrays may nest. Encoding and decoding
     * keep the containers they are in on a stack of their own, so a deep
     * value needs no more of the calling thread's stack than a flat one.
     */
    public static final int MAX_DEPTH = 1000;

    private static final byte NULL = 0;
    private static final byte FALSE = 1;
    private static final byte TRUE = 2;
    private static final byte INTEGER = 3;
    private static final byte DOUBLE = 4;
    private static final byte DECIMAL = 5;
    private static final byte STRING = 6;
    private static final byte BINARY = 7;
    private static final byte ARRAY = 8;
    private static final byte OBJECT = 9;
    private static final byte DATE = 10;
    private static final byte LOCAL_TIME = 11;
    private static final byte TIME = 12;
    private static final byte LOCAL_DATE_TIME = 13;
    private static final byte DATE_TIME = 14;
    private static final byte TIME_ZONE = 15;
    private static final byte PERIOD = 16;
    private static final byte DURATION = 17;

    /**
     * Encodes a Java object as a Lina value.
     *
     * @throws IllegalArgumentException when the object refers to itself or
     *     nests more than {@link #MAX_DEPTH} levels deep
     */
    public static byte[] encode(Object value) {
        Writer writer = new Writer();
        writer.write(value);
        return writer.toByteArray();
    }

    /**
     * Decodes a Lina value into Java objects.
     *
     * @throws IllegalArgumentException when the bytes are not one value in
     *     the native encoding
     */
    public static Object decode(byte[] bytes) {
        Reader reader = new Reader(bytes);
        Object value = reader.read();
        if (reader.buffer.hasRemaining()) {
            throw new IllegalArgumentException(reader.buffer.remaining() + " bytes follow the native value");
        }
        return value;
    }

    /** A container being written, with the members it has left. */
    private static final class Open {
        final Object container;
        final Iterator<?> members;
        /** Whether the members are map entries, each written as key and value. */
        final boolean keyed;
        final int count;
        int written;

        Open(Object container, Iterator<?> members, boolean keyed, int count) {
            this.container = container;
            this.members = members;
            this.keyed = keyed;
            this.count = count;
        }
    }

    private static final class Writer {
        private final ByteArrayOutputStream out = new ByteArrayOutputStream();
        private final ByteBuffer scratch = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN);
        private final Map<Object, Boolean> open = new IdentityHashMap<>();

        byte[] toByteArray() {
            return out.toByteArray();
        }

        /**
         * Writes a value, keeping the maps, collections, arrays and records it
         * is in on a stack of its own: each with the members it has left.
         */
        void write(Object root) {
            ArrayDeque<Open> stack = new ArrayDeque<>();
            Object next = root;
            boolean pending = true;
            while (true) {
                if (pending) {
                    pending = false;
                    if (stack.size() > MAX_DEPTH) {
                        throw new IllegalArgumentException("the value nests more than " + MAX_DEPTH + " levels deep");
                    }
                    Open container = writeValue(next);
                    if (container != null) {
                        stack.push(container);
                    }
                }
                Open top = stack.peek();
                if (top == null) {
                    return;
                }
                if (top.members.hasNext()) {
                    Object member = top.members.next();
                    if (top.keyed) {
                        Map.Entry<?, ?> entry = (Map.Entry<?, ?>) member;
                        text(String.valueOf(entry.getKey()));
                        next = entry.getValue();
                    } else {
                        next = member;
                    }
                    top.written++;
                    pending = true;
                } else {
                    stack.pop();
                    open.remove(top.container);
                    if (top.written != top.count) {
                        throw new IllegalArgumentException("a map changed while it was converted");
                    }
                }
            }
        }

        /**
         * Writes a value; for a container, its tag and count, and returns it
         * with the members to write next.
         */
        private Open writeValue(Object value) {
            while (value instanceof Optional<?> optional) {
                value = optional.orElse(null);
            }
            switch (value) {
                case null -> out.write(NULL);
                case Boolean bool -> out.write(bool ? TRUE : FALSE);
                case Byte number -> integer(number);
                case Short number -> integer(number);
                case Integer number -> integer(number);
                case Long number -> integer(number);
                case BigInteger number -> {
                    if (number.bitLength() < 64) {
                        integer(number.longValue());
                    } else {
                        tag(DECIMAL);
                        text(number.toString());
                    }
                }
                case BigDecimal number -> {
                    tag(DECIMAL);
                    text(number.toString());
                }
                case Float number -> floating(number.doubleValue());
                case Double number -> floating(number);
                case Number number -> {
                    tag(DECIMAL);
                    text(new BigDecimal(number.toString()).toString());
                }
                case CharSequence text -> string(text.toString());
                case Character character -> string(character.toString());
                case Enum<?> constant -> string(constant.name());
                case byte[] bytes -> binary(bytes);
                case ByteBuffer buffer -> {
                    byte[] bytes = new byte[buffer.remaining()];
                    buffer.duplicate().get(bytes);
                    binary(bytes);
                }
                case LocalDate date -> {
                    tag(DATE);
                    date(date);
                }
                case LocalTime time -> {
                    tag(LOCAL_TIME);
                    time(time);
                }
                case OffsetTime time -> {
                    tag(TIME);
                    time(time.toLocalTime());
                    int32(time.getOffset().getTotalSeconds());
                }
                case LocalDateTime dateTime -> {
                    tag(LOCAL_DATE_TIME);
                    date(dateTime.toLocalDate());
                    time(dateTime.toLocalTime());
                }
                case ZonedDateTime dateTime -> dateTime(dateTime);
                case OffsetDateTime dateTime -> dateTime(dateTime.toZonedDateTime());
                case Instant instant -> dateTime(instant.atZone(ZoneOffset.UTC));
                case Date date -> dateTime(Instant.ofEpochMilli(date.getTime()).atZone(ZoneOffset.UTC));
                case GregorianCalendar calendar -> dateTime(calendar.toZonedDateTime());
                case Calendar calendar -> dateTime(calendar.toInstant().atZone(calendar.getTimeZone().toZoneId()));
                case ZoneId zone -> {
                    tag(TIME_ZONE);
                    text(zone.getId());
                }
                case Period period -> {
                    tag(PERIOD);
                    int32(period.getYears());
                    int32(period.getMonths());
                    int32(period.getDays());
                }
                case Duration duration -> {
                    tag(DURATION);
                    int64(duration.getSeconds());
                    int32(duration.getNano());
                }
                case Map<?, ?> map -> {
                    enter(map);
                    tag(OBJECT);
                    length(map.size());
                    return new Open(map, map.entrySet().iterator(), true, map.size());
                }
                case Iterable<?> items -> {
                    enter(items);
                    List<Object> copy = new ArrayList<>();
                    items.forEach(copy::add);
                    tag(ARRAY);
                    length(copy.size());
                    return new Open(items, copy.iterator(), false, copy.size());
                }
                case Record record -> {
                    enter(record);
                    RecordComponent[] components = record.getClass().getRecordComponents();
                    List<Map.Entry<String, Object>> entries = new ArrayList<>(components.length);
                    for (RecordComponent component : components) {
                        Object item;
                        try {
                            component.getAccessor().setAccessible(true);
                            item = component.getAccessor().invoke(record);
                        } catch (ReflectiveOperationException | RuntimeException e) {
                            throw new IllegalArgumentException("cannot read the record component "
                                    + record.getClass().getName() + "." + component.getName(), e);
                        }
                        entries.add(new AbstractMap.SimpleImmutableEntry<>(component.getName(), item));
                    }
                    tag(OBJECT);
                    length(entries.size());
                    return new Open(record, entries.iterator(), true, entries.size());
                }
                default -> {
                    if (value.getClass().isArray()) {
                        Object array = value;
                        enter(array);
                        int length = Array.getLength(array);
                        tag(ARRAY);
                        length(length);
                        Iterator<Object> items = new Iterator<>() {
                            private int index;

                            @Override
                            public boolean hasNext() {
                                return index < length;
                            }

                            @Override
                            public Object next() {
                                return Array.get(array, index++);
                            }
                        };
                        return new Open(array, items, false, length);
                    }
                    string(value.toString());
                }
            }
            return null;
        }

        /** Marks a container as being written: one that contains itself is refused. */
        private void enter(Object container) {
            if (open.put(container, Boolean.TRUE) != null) {
                throw new IllegalArgumentException("the value refers to itself (a "
                        + container.getClass().getName() + " contains itself)");
            }
        }

        private void binary(byte[] bytes) {
            tag(BINARY);
            length(bytes.length);
            out.write(bytes, 0, bytes.length);
        }

        private void tag(byte tag) {
            out.write(tag);
        }

        private void integer(long value) {
            tag(INTEGER);
            int64(value);
        }

        private void floating(double value) {
            if (Double.isNaN(value)) {
                string("NaN");
            } else if (Double.isInfinite(value)) {
                string(value > 0 ? "Infinity" : "-Infinity");
            } else {
                tag(DOUBLE);
                scratch.clear();
                scratch.putDouble(value);
                out.write(scratch.array(), 0, 8);
            }
        }

        private void string(String text) {
            tag(STRING);
            text(text);
        }

        private void text(String text) {
            byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
            length(bytes.length);
            out.write(bytes, 0, bytes.length);
        }

        private void length(int length) {
            int32(length);
        }

        private void int32(int value) {
            scratch.clear();
            scratch.putInt(value);
            out.write(scratch.array(), 0, 4);
        }

        private void int64(long value) {
            scratch.clear();
            scratch.putLong(value);
            out.write(scratch.array(), 0, 8);
        }

        private void date(LocalDate date) {
            int32(date.getYear());
            out.write(date.getMonthValue());
            out.write(date.getDayOfMonth());
        }

        private void time(LocalTime time) {
            out.write(time.getHour());
            out.write(time.getMinute());
            out.write(time.getSecond());
            int32(time.getNano());
        }

        private void dateTime(ZonedDateTime dateTime) {
            tag(DATE_TIME);
            date(dateTime.toLocalDate());
            time(dateTime.toLocalTime());
            int32(dateTime.getOffset().getTotalSeconds());
            ZoneId zone = dateTime.getZone();
            text(zone instanceof ZoneOffset ? "" : zone.getId());
        }
    }

    /** An array or object being read, with the members it has left. */
    private static final class Filling {
        final List<Object> items;
        final Map<String, Object> object;
        int left;
        /** The key of the object member being read. */
        String key;

        Filling(int count, boolean isObject) {
            this.left = count;
            this.items = isObject ? null : new ArrayList<>(count);
            this.object = isObject ? new LinkedHashMap<>() : null;
        }

        void add(Object value) {
            left--;
            if (object != null) {
                object.put(key, value);
            } else {
                items.add(value);
            }
        }

        Object value() {
            return object != null ? object : items;
        }
    }

    private static final class Reader {
        final ByteBuffer buffer;

        Reader(byte[] bytes) {
            this.buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        }

        private IllegalArgumentException damaged(String what) {
            return new IllegalArgumentException(what + " at byte " + buffer.position() + " of the native value");
        }

        private void need(long bytes) {
            if (buffer.remaining() < bytes) {
                throw damaged("the value ends early");
            }
        }

        private int u8() {
            need(1);
            return buffer.get() & 0xff;
        }

        private int int32() {
            need(4);
            return buffer.getInt();
        }

        private long int64() {
            need(8);
            return buffer.getLong();
        }

        private int length() {
            int length = int32();
            if (length < 0 || length > buffer.remaining()) {
                throw damaged("a length of " + Integer.toUnsignedString(length) + " is more than the value holds");
            }
            return length;
        }

        private String text() {
            int length = length();
            byte[] bytes = new byte[length];
            buffer.get(bytes);
            return new String(bytes, StandardCharsets.UTF_8);
        }

        private LocalDate date() {
            int year = int32();
            int month = u8();
            int day = u8();
            return LocalDate.of(year, month, day);
        }

        private LocalTime time() {
            int hour = u8();
            int minute = u8();
            int second = u8();
            int nano = int32();
            return LocalTime.of(hour, minute, second, nano);
        }

        /**
         * Reads one value, keeping the arrays and objects it is in on a stack
         * of its own.
         */
        Object read() {
            ArrayDeque<Filling> stack = new ArrayDeque<>();
            while (true) {
                Filling top = stack.peek();
                if (top != null && top.object != null) {
                    top.key = text();
                }
                if (stack.size() > MAX_DEPTH) {
                    throw damaged("the value nests more than " + MAX_DEPTH + " levels deep");
                }
                Object value = readValue();
                if (value instanceof Filling container) {
                    if (container.left > 0) {
                        stack.push(container);
                        continue;
                    }
                    value = container.value();
                }
                // The value completes the containers whose last member it is.
                while (true) {
                    Filling container = stack.peek();
                    if (container == null) {
                        return value;
                    }
                    container.add(value);
                    if (container.left > 0) {
                        break;
                    }
                    stack.pop();
                    value = container.value();
                }
            }
        }

        /** Reads a tag and its payload; for an array or object, a {@link Filling} for its members. */
        private Object readValue() {
            int tag = u8();
            try {
                return switch (tag) {
                    case NULL -> null;
                    case FALSE -> Boolean.FALSE;
                    case TRUE -> Boolean.TRUE;
                    case INTEGER -> {
                        long value = int64();
                        yield value == (int) value ? (Object) (int) value : (Object) value;
                    }
                    case DOUBLE -> {
                        need(8);
                        yield buffer.getDouble();
                    }
                    case DECIMAL -> decimal(text());
                    case STRING -> text();
                    case BINARY -> {
                        byte[] bytes = new byte[length()];
                        buffer.get(bytes);
                        yield bytes;
                    }
                    case ARRAY -> new Filling(length(), false);
                    case OBJECT -> new Filling(length(), true);
                    case DATE -> date();
                    case LOCAL_TIME -> time();
                    case TIME -> {
                        LocalTime time = time();
                        yield OffsetTime.of(time, ZoneOffset.ofTotalSeconds(int32()));
                    }
                    case LOCAL_DATE_TIME -> {
                        LocalDate date = date();
                        yield LocalDateTime.of(date, time());
                    }
                    case DATE_TIME -> {
                        LocalDate date = date();
                        LocalTime time = time();
                        ZoneOffset offset = ZoneOffset.ofTotalSeconds(int32());
                        String zone = text();
                        LocalDateTime local = LocalDateTime.of(date, time);
                        yield zone.isEmpty()
                                ? ZonedDateTime.ofStrict(local, offset, offset)
                                : ZonedDateTime.ofInstant(local, offset, zone(zone, offset));
                    }
                    case TIME_ZONE -> ZoneId.of(text());
                    case PERIOD -> {
                        int years = int32();
                        int months = int32();
                        yield Period.of(years, months, int32());
                    }
                    case DURATION -> {
                        long seconds = int64();
                        yield Duration.ofSeconds(seconds, int32());
                    }
                    default -> throw damaged("unknown tag " + tag);
                };
            } catch (DateTimeException e) {
                throw new IllegalArgumentException("an invalid date or time in the native value: " + e.getMessage(), e);
            }
        }

        private static ZoneId zone(String id, ZoneOffset fallback) {
            try {
                return ZoneId.of(id);
            } catch (DateTimeException e) {
                return fallback;
            }
        }

        private static Number decimal(String text) {
            BigDecimal decimal = new BigDecimal(text);
            if (text.indexOf('.') < 0 && text.indexOf('e') < 0 && text.indexOf('E') < 0) {
                return decimal.toBigIntegerExact();
            }
            return decimal;
        }
    }
}
