package de.ralsr.lina.serve;

import java.util.Arrays;
import java.util.concurrent.TimeUnit;

/**
 * Bounded, speculative execution over one UTF-8 JSON input. The caller must
 * establish the payload media type and supply the effective worker limits.
 * On null, submit the original request to the worker before writing any bytes.
 */
public final class JsonProjectionExecutor {
    /** Zero disables the corresponding worker budget. Inline, output and depth caps are required. */
    public record Limits(int maxInlineBytes, int maxOutputBytes, int maxJsonDepth,
            long maxSteps, long maxCollectionLen, long maxStringBytes, long maxMemoryBytes,
            long maxCallDepth, long timeoutMs) {
        public Limits(int maxInlineBytes, int maxOutputBytes, int maxJsonDepth) {
            this(maxInlineBytes, maxOutputBytes, maxJsonDepth, 0, 0, 0, 0, 0, 0);
        }

        public static Limits defaults() {
            return new Limits(8192, 8192, 1000);
        }

        /** Whether the caller can attempt projection before copying an in-memory stream. */
        public boolean eligible(int length) {
            // The finite-memory threshold covers the 8 KiB inline envelope.
            // Each stage callback runs at depth one, after main has returned.
            return length > 0 && length <= maxInlineBytes && length <= (1 << 20)
                    && maxOutputBytes >= 2 && maxJsonDepth >= 1 && maxCallDepth >= 0
                    && (timeoutMs == 0 || timeoutMs >= 50)
                    && (maxMemoryBytes == 0 || (maxMemoryBytes >= (8L << 20) && length <= 8192));
        }

        private boolean covers(ProjectionPlan plan, int length) {
            if (!plan.streamed()) {
                // Materialization has different accounting from row callbacks.
                // Let the worker enforce custom interpreter budgets.
                return maxSteps == 0 && maxCollectionLen == 0 && maxStringBytes == 0;
            }
            long maxRows = length / 2L + 1;
            long steps = 1 + maxRows * (2L * plan.stageCount() + plan.sizeOfCount());
            return (maxSteps == 0 || maxSteps >= steps)
                    // The worker builds an array of stage callbacks before reading the first row.
                    && (maxCollectionLen == 0 || maxCollectionLen >= Math.max(maxRows,
                            Math.max(plan.stageCount(), plan.columnCount())))
                    && (maxStringBytes == 0 || maxStringBytes >= Math.max(length, plan.maxConstantBytes()));
        }
    }

    /** Returns the complete output or null. Never modify the input during this call. */
    public static byte[] execute(ProjectionPlan plan, byte[] input, int offset, int length, Limits limits) {
        if (plan == null || input == null || limits == null || !limits.eligible(length)
                || offset < 0 || offset > input.length - length || !limits.covers(plan, length)) {
            return null;
        }
        try {
            return new JsonProjectionExecutor(plan, input, offset, length, limits).project();
        } catch (Decline unsupported) {
            return null;
        }
    }

    // No per-failure allocation, stack trace or mutable suppressed exceptions.
    private static final class Decline extends RuntimeException {
        private static final long serialVersionUID = 1L;
        private Decline() {
            super(null, null, false, false);
        }
    }

    private static final Decline DECLINE = new Decline();
    private static final byte[] NULL = {'n', 'u', 'l', 'l'};
    private static final byte[] TRUE = {'t', 'r', 'u', 'e'};
    private static final byte[] FALSE = {'f', 'a', 'l', 's', 'e'};
    private static final byte[] LINE = {'\n', ' ', ' '};

    private final ProjectionPlan plan;
    private final byte[] input;
    private final int end;
    private int pos;
    private final int depthLimit;
    private final int outputLimit;
    private final boolean timed;
    private final long deadlineNanos;
    private byte[] output;
    private int written;
    private int emitted;

    // One workspace per call. Missing slots are identified by the row mask.
    private final int[] start;
    private final int[] stop;
    private final long[] number;
    private final int[] scale;
    private int seen;
    private int escaped;
    private byte[] closes;

    private JsonProjectionExecutor(ProjectionPlan plan, byte[] input, int offset, int length, Limits limits) {
        timed = limits.timeoutMs != 0;
        deadlineNanos = timed ? System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(limits.timeoutMs) : 0;
        this.plan = plan;
        this.input = input;
        pos = offset;
        end = offset + length;
        depthLimit = Math.min(1000, limits.maxJsonDepth);
        outputLimit = Math.min(limits.maxMemoryBytes == 0 ? 16 << 20 : 8192, limits.maxOutputBytes);
        output = new byte[Math.min(length, outputLimit)];
        int slots = plan.fieldCount();
        start = new int[slots];
        stop = new int[slots];
        number = new long[slots];
        scale = new int[slots];
        closes = new byte[Math.min(16, depthLimit)];
    }

    private byte[] project() {
        space();
        if (plan.streamed()) {
            rows();
        } else {
            if (plan.numericPayload()) {
                start[0] = pos;
                decimal(0);
                seen = 1;
            } else {
                row();
            }
            emit();
        }
        space();
        if (pos != end) {
            throw DECLINE;
        }
        byte[] result = written == output.length ? output : Arrays.copyOf(output, written);
        return timed && System.nanoTime() - deadlineNanos >= 0 ? null : result;
    }

    private void rows() {
        expect('[');
        put('[');
        space();
        if (take(']')) {
            // Rust materializes an empty input. Even a fully filtered nonempty input streams.
            throw DECLINE;
        }
        int rows = 0;
        do {
            if (timed && (++rows & 15) == 0 && System.nanoTime() - deadlineNanos >= 0) {
                throw DECLINE;
            }
            space();
            row();
            if (keep()) {
                emit();
            }
            space();
        } while (take(','));
        expect(']');
        if (plan.indent() && emitted != 0) {
            put('\n');
        }
        put(']');
    }

    private void row() {
        if (depthLimit < 2) {
            throw DECLINE;
        }
        expect('{');
        seen = escaped = 0;
        space();
        if (take('}')) {
            return;
        }
        do {
            space();
            int key = pos + 1;
            string(true, false);
            int slot = plan.slot(input, key, pos - 1);
            space();
            expect(':');
            space();
            int first = peek();
            if (slot >= 0) {
                int bit = 1 << slot;
                if ((seen & bit) != 0 || first == '{'
                        || (first != 'n' && plan.sizeOnly(slot) != (first == '['))) {
                    throw DECLINE;
                }
                seen |= bit;
                start[slot] = pos;
            }
            if (first == '[' || first == '{') {
                int count = container();
                if (slot >= 0) {
                    number[slot] = count;
                }
            } else {
                scalar(slot);
            }
            if (slot >= 0) {
                stop[slot] = pos;
            }
            space();
        } while (take(','));
        expect('}');
    }

    // A nonempty container always needs its next member at loop entry.
    // Only the first position after an opening delimiter allows an empty list.
    private int container() {
        int depth = 0;
        int count = 0;
        while (true) {
            int first = peek();
            if (first == '[' || first == '{') {
                if (depth + 2 >= depthLimit) {
                    throw DECLINE;
                }
                if (depth == closes.length) {
                    closes = Arrays.copyOf(closes, Math.min(depthLimit, depth * 2));
                }
                pos++;
                byte close = (byte) (first == '[' ? ']' : '}');
                space();
                if (!take(close)) {
                    closes[depth++] = close;
                    if (depth == 1) {
                        count++;
                    }
                    if (close == '}') {
                        memberKey();
                    }
                    continue;
                }
            } else {
                scalar(-1);
            }
            while (depth > 0) {
                space();
                if (take(closes[depth - 1])) {
                    depth--;
                } else {
                    expect(',');
                    space();
                    if (depth == 1) {
                        count++;
                    }
                    if (closes[depth - 1] == '}') {
                        memberKey();
                    }
                    break;
                }
            }
            if (depth == 0) {
                return count;
            }
        }
    }

    private void memberKey() {
        string(true, false);
        space();
        expect(':');
        space();
    }

    private void scalar(int slot) {
        switch (peek()) {
            case '"' -> {
                if (string(false, slot >= 0) && slot >= 0) {
                    escaped |= 1 << slot;
                }
            }
            case 't' -> literal(TRUE);
            case 'f' -> literal(FALSE);
            case 'n' -> literal(NULL);
            default -> decimal(slot);
        }
    }

    private void literal(byte[] token) {
        int next = pos + token.length;
        if (end - pos < token.length || !Arrays.equals(input, pos, next, token, 0, token.length)) {
            throw DECLINE;
        }
        pos = next;
    }

    private void decimal(int slot) {
        boolean negative = take('-');
        int begin = pos;
        long value = 0;
        int digits = 0;
        int fraction = -1;
        while (pos < end) {
            int c = input[pos];
            if (c >= '0' && c <= '9') {
                if (++digits > 18 || (fraction < 0 && digits > 1 && input[begin] == '0')) {
                    throw DECLINE;
                }
                value = value * 10 + (c - '0');
            } else if (c == '.' && fraction < 0 && digits > 0) {
                fraction = digits;
            } else {
                break;
            }
            pos++;
        }
        // Exponents and any other suffix will fail the delimiter check.
        if (digits == 0 || digits == fraction) {
            throw DECLINE;
        }
        if (slot >= 0) {
            number[slot] = negative ? -value : value;
            scale[slot] = fraction < 0 ? 0 : digits - fraction;
        }
    }

    /** Returns whether the string contained an escape. */
    private boolean string(boolean key, boolean selected) {
        expect('"');
        boolean hasEscape = false;
        while (pos < end) {
            int c = input[pos++] & 255;
            if (c == '"') {
                return hasEscape;
            }
            if (c == '\\') {
                if (key) {
                    throw DECLINE;
                }
                hasEscape = true;
                escape(selected);
            } else if (c < 32) {
                throw DECLINE;
            } else if (c >= 127) {
                int codePoint = c == 127 ? c : utf8(c);
                if (selected && ProjectionPlan.needsEscape(codePoint)) {
                    throw DECLINE;
                }
            }
        }
        throw DECLINE;
    }

    private void escape(boolean selected) {
        int c = peek();
        pos++;
        switch (c) {
            case '"', '\\', 'b', 'f', 'n', 'r', 't' -> { return; }
            case '/' -> {
                if (selected) {
                    throw DECLINE;
                }
            }
            case 'u' -> {
                // Lina re-encodes these escapes, so raw copies are unsafe.
                if (selected) {
                    throw DECLINE;
                }
                char unit = hexUnit();
                if (Character.isHighSurrogate(unit)) {
                    expect('\\');
                    expect('u');
                    if (!Character.isLowSurrogate(hexUnit())) {
                        throw DECLINE;
                    }
                } else if (Character.isLowSurrogate(unit)) {
                    throw DECLINE;
                }
            }
            default -> throw DECLINE;
        }
    }

    private char hexUnit() {
        if (end - pos < 4) {
            throw DECLINE;
        }
        int value = 0;
        for (int i = 0; i < 4; i++) {
            int digit = Character.digit((char) input[pos++], 16);
            if (digit < 0) {
                throw DECLINE;
            }
            value = value * 16 + digit;
        }
        return (char) value;
    }

    private int utf8(int first) {
        if (first < 0xc2 || first > 0xf4) {
            throw DECLINE;
        }
        int count = first <= 0xdf ? 1 : first <= 0xef ? 2 : 3;
        int value = first & (0x3f >> count);
        if (end - pos < count) {
            throw DECLINE;
        }
        for (int i = 0; i < count; i++) {
            int c = input[pos++];
            if ((c & 0xc0) != 0x80) {
                throw DECLINE;
            }
            value = (value << 6) | (c & 63);
        }
        if (count == 2 && value < 0x800 || count == 3 && value < 0x10000
                || value >= 0xd800 && value <= 0xdfff || value > 0x10ffff) {
            throw DECLINE;
        }
        return value;
    }

    private boolean keep() {
        int pc = plan.firstTest();
        while (pc >= 0) {
            ProjectionPlan.Test test = plan.test(pc);
            int slot = test.slot();
            if ((seen & (1 << slot)) == 0) {
                throw DECLINE;
            }
            int from = start[slot];
            int kind = input[from];
            int cmp;
            if (test.text() != null) {
                if (kind != '"' || (escaped & (1 << slot)) != 0) {
                    throw DECLINE;
                }
                byte[] rhs = test.text();
                cmp = Arrays.equals(input, from + 1, stop[slot] - 1, rhs, 0, rhs.length) ? 0 : 1;
            } else if (test.bool() != null) {
                if (kind != 't' && kind != 'f') {
                    throw DECLINE;
                }
                cmp = Boolean.compare(kind == 't', test.bool());
            } else {
                if (kind != '-' && (kind < '0' || kind > '9')) {
                    throw DECLINE;
                }
                long a = number[slot];
                long b = test.unscaled();
                int diff = scale[slot] - test.scale();
                cmp = diff == 0 ? Long.compare(a, b)
                        : diff > 0 ? Long.compare(a, scaled(b, diff)) : Long.compare(scaled(a, -diff), b);
            }
            boolean match = switch (test.op()) {
                case EQ -> cmp == 0;
                case NE -> cmp != 0;
                case LT -> cmp < 0;
                case LE -> cmp <= 0;
                case GT -> cmp > 0;
                case GE -> cmp >= 0;
            };
            pc = match ? test.yes() : test.no();
        }
        return pc == ProjectionPlan.KEEP;
    }

    private static long scaled(long value, int places) {
        while (places-- > 0) {
            if (value > Long.MAX_VALUE / 10 || value < Long.MIN_VALUE / 10) {
                throw DECLINE;
            }
            value *= 10;
        }
        return value;
    }

    private void emit() {
        if (emitted > 0) {
            put(',');
        }
        if (plan.indent() && plan.streamed()) {
            append(LINE);
        }
        if (plan.object()) {
            put('{');
        }
        for (int i = 0; i < plan.columnCount(); i++) {
            ProjectionPlan.Column column = plan.column(i);
            append(column.prefix());
            if (column.read() instanceof ProjectionPlan.Calculation calculation) {
                calculate(calculation);
                continue;
            }
            int slot = ((ProjectionPlan.Slot) column.read()).index();
            if (slot == ProjectionPlan.INDEX) {
                integer(emitted);
            } else if ((seen & (1 << slot)) == 0 || input[start[slot]] == 'n') {
                append(NULL);
            } else if (plan.sizeOnly(slot)) {
                integer((int) number[slot]);
            } else {
                copy(input, start[slot], stop[slot] - start[slot]);
            }
        }
        if (plan.object()) {
            if (plan.indent() && plan.columnCount() > 0) {
                if (plan.streamed()) {
                    append(LINE);
                } else {
                    put('\n');
                }
            }
            put('}');
        }
        emitted++;
    }

    private long operand(ProjectionPlan.Operand operand) {
        int slot = operand.slot();
        if (slot < 0) {
            return operand.literal();
        }
        if ((seen & (1 << slot)) == 0 || scale[slot] != 0 || number[slot] != (int) number[slot]) {
            throw DECLINE;
        }
        int kind = input[start[slot]];
        if (kind != '-' && (kind < '0' || kind > '9')) {
            throw DECLINE;
        }
        return number[slot];
    }

    private void calculate(ProjectionPlan.Calculation calculation) {
        // Two signed 32-bit operands always produce an exact signed 64-bit result.
        long left = operand(calculation.left());
        long right = operand(calculation.right());
        long result = switch (calculation.op()) {
            case '+' -> left + right;
            case '-' -> left - right;
            case '*' -> left * right;
            default -> throw DECLINE;
        };
        append(Long.toString(result).getBytes(java.nio.charset.StandardCharsets.US_ASCII));
    }

    private void integer(int value) {
        int divisor = 1;
        while (value / divisor >= 10) {
            divisor *= 10;
        }
        do {
            put('0' + value / divisor);
            value %= divisor;
            divisor /= 10;
        } while (divisor != 0);
    }

    private void reserve(int n) {
        if (n > outputLimit - written) {
            throw DECLINE;
        }
        if (written + n > output.length) {
            output = Arrays.copyOf(output, Math.min(outputLimit, Math.max(written + n, output.length * 2)));
        }
    }

    private void put(int c) {
        reserve(1);
        output[written++] = (byte) c;
    }

    private void append(byte[] bytes) {
        copy(bytes, 0, bytes.length);
    }

    private void copy(byte[] bytes, int from, int length) {
        reserve(length);
        System.arraycopy(bytes, from, output, written, length);
        written += length;
    }

    private void space() {
        while (pos < end) {
            int c = input[pos];
            if (c != ' ' && c != '\n' && c != '\r' && c != '\t') {
                return;
            }
            pos++;
        }
    }

    private int peek() {
        if (pos == end) {
            throw DECLINE;
        }
        return input[pos];
    }

    private boolean take(int c) {
        if (pos < end && input[pos] == c) {
            pos++;
            return true;
        }
        return false;
    }

    private void expect(int c) {
        if (!take(c)) {
            throw DECLINE;
        }
    }
}
