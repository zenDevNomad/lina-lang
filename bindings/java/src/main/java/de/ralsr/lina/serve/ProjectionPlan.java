package de.ralsr.lina.serve;

import static java.nio.charset.StandardCharsets.UTF_8;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;

/** An immutable, shareable version 2 JSON projection compiled by the worker. */
public final class ProjectionPlan {
    static final int INDEX = -1;
    static final int KEEP = -1;
    static final int DROP = -2;
    private static final int NEXT = -3;

    enum Op { EQ, NE, GT, GE, LT, LE }

    record Test(int slot, Op op, byte[] text, Boolean bool, long unscaled, int scale, int yes, int no) {}
    private enum Input { ROWS, OBJECT, NUMBER }
    sealed interface Read permits Slot, Calculation {}
    record Slot(int index) implements Read {}
    /** A negative slot identifies a literal. The numeric payload occupies slot zero. */
    record Operand(int slot, int literal) {}
    record Calculation(Operand left, char op, Operand right) implements Read {}
    record Column(byte[] prefix, Read read) {}

    private final Input input;
    private final byte[][] fields;
    private final boolean[] sizeOnly;
    private final Test[] tests;
    private final Column[] columns;
    private final boolean object;
    private final boolean indent;
    private final int stageCount;
    private final int sizeOfCount;
    private final int maxConstantBytes;

    int stageCount() {
        return stageCount;
    }

    int sizeOfCount() {
        return sizeOfCount;
    }

    int maxConstantBytes() {
        return maxConstantBytes;
    }

    public boolean indent() {
        return indent;
    }

    public String outputMime() {
        return "application/json";
    }

    /** Whether a successful projection has the worker's streamed result flag. */
    public boolean streamed() {
        return input == Input.ROWS;
    }

    boolean numericPayload() {
        return input == Input.NUMBER;
    }

    int fieldCount() {
        return numericPayload() ? 1 : fields.length;
    }

    int slot(byte[] input, int start, int end) {
        for (int i = 0; i < fields.length; i++) {
            byte[] name = fields[i];
            if (name.length == end - start && Arrays.equals(name, 0, name.length, input, start, end)) {
                return i;
            }
        }
        return -1;
    }

    boolean sizeOnly(int slot) {
        return sizeOnly[slot];
    }

    boolean object() {
        return object;
    }

    int columnCount() {
        return columns.length;
    }

    Column column(int index) {
        return columns[index];
    }

    int firstTest() {
        return tests.length - 1;
    }

    Test test(int index) {
        return tests[index];
    }

    /** Unknown versions, instructions or malformed operands disable the optimization. */
    static ProjectionPlan parse(Object value) {
        if (!(value instanceof Map<?, ?> plan) || !Long.valueOf(2).equals(plan.get("version"))) {
            return null;
        }
        try {
            return new ProjectionPlan(plan);
        } catch (IllegalArgumentException | ClassCastException | NullPointerException unsupported) {
            return null;
        }
    }

    private ProjectionPlan(Map<?, ?> plan) {
        require(plan.size() == 7 && outputMime().equals(plan.get("output_mime")));
        input = switch ((String) plan.get("input")) {
            case "Rows" -> Input.ROWS;
            case "Object" -> Input.OBJECT;
            case "Number" -> Input.NUMBER;
            default -> throw new IllegalArgumentException();
        };
        indent = (boolean) plan.get("indent");
        List<?> names = (List<?>) plan.get("fields");
        require(names.size() <= 16);
        require(streamed() || numericPayload() == names.isEmpty());
        int longest = 0;
        fields = new byte[names.size()][];
        sizeOnly = new boolean[names.size()];
        for (int i = 0; i < fields.length; i++) {
            Map<?, ?> field = object(names.get(i), 2);
            fields[i] = utf8((String) field.get("name"));
            longest = Math.max(longest, fields[i].length);
            for (int j = 0; j < i; j++) {
                require(!Arrays.equals(fields[j], fields[i]));
            }
            sizeOnly[i] = (boolean) field.get("size_only");
        }
        List<?> filters = (List<?>) plan.get("filters");
        require(streamed() || filters.isEmpty());
        tests = compile(filters);
        stageCount = streamed() ? filters.size() + 1 : 0;
        for (Test test : tests) {
            if (test.text != null) {
                longest = Math.max(longest, test.text.length);
            }
        }
        Map<?, ?> shape = object(plan.get("output"), 1);
        object = shape.containsKey("Object");
        if (object) {
            List<?> entries = (List<?>) shape.get("Object");
            require(entries.size() <= 256 && (streamed() || !entries.isEmpty()));
            columns = new Column[entries.size()];
            for (int i = 0; i < columns.length; i++) {
                Map<?, ?> entry = object(entries.get(i), 2);
                String key = (String) entry.get("key");
                // Leave keys needing Lina's JSON escaping to the worker.
                require(key.length() <= 8192 && key.codePoints().noneMatch(c ->
                        c == '"' || c == '\\' || c < 32 || needsEscape(c)));
                longest = Math.max(longest, key.getBytes(UTF_8).length);
                String prefix = (i == 0 ? "" : ",") + (indent ? (streamed() ? "\n    " : "\n  ") : "")
                        + "\"" + key + (indent ? "\": " : "\":");
                columns[i] = new Column(utf8(prefix), read(entry.get("read")));
            }
        } else {
            Read value = read(shape.get("Scalar"));
            require(streamed() || value instanceof Calculation);
            columns = new Column[] {new Column(new byte[0], value)};
        }
        maxConstantBytes = longest;
        int sizes = 0;
        for (Column column : columns) {
            if (column.read instanceof Slot slot && slot.index != INDEX && sizeOnly[slot.index]) {
                sizes++;
            }
        }
        sizeOfCount = sizes;
    }

    private static byte[] utf8(String value) {
        require(value.length() <= 8192 && UTF_8.newEncoder().canEncode(value));
        return value.getBytes(UTF_8);
    }

    // Mirrors needs_unicode_escape in lina-formats' JSON writer.
    static boolean needsEscape(int c) {
        return c >= 0x7f && (c <= 0x9f || c == 0xad || c >= 0x600 && c <= 0x604 || c == 0x70f
                || c == 0x17b4 || c == 0x17b5 || c >= 0x200c && c <= 0x200f
                || c >= 0x2060 && c <= 0x206f || c == 0xfeff || c >= 0xfff0 && c <= 0xffff);
    }

    private Read read(Object value) {
        if ("Index".equals(value)) {
            require(streamed());
            return new Slot(INDEX);
        }
        if (!streamed() && value instanceof Map<?, ?> expr && expr.containsKey("op")) {
            require(expr.size() == 3);
            String op = (String) expr.get("op");
            require(op.equals("+") || op.equals("-") || op.equals("*"));
            return new Calculation(operand(expr.get("left")), op.charAt(0), operand(expr.get("right")));
        }
        Map<?, ?> read = object(value, 1);
        boolean size = read.containsKey("Size");
        return new Slot(slot(read.get(size ? "Size" : "Field"), size));
    }

    private Operand operand(Object value) {
        if ("Payload".equals(value)) {
            require(numericPayload());
            return new Operand(0, 0);
        }
        Map<?, ?> operand = object(value, 1);
        if (operand.containsKey("Integer")) {
            long literal = (long) operand.get("Integer");
            require(literal == (int) literal);
            return new Operand(-1, (int) literal);
        }
        return new Operand(slot(operand.get("Field"), false), 0);
    }

    private int slot(Object value, boolean size) {
        long index = (long) value;
        require(index >= 0 && index < fields.length && sizeOnly[(int) index] == size);
        return (int) index;
    }

    private record Pending(Object node, int yes, int no) {}

    // Build backwards. The right branch is compiled first so the left branch
    // can jump directly to it, or bypass it on a short circuit.
    private Test[] compile(List<?> filters) {
        require(filters.size() <= 256);
        ArrayList<Test> code = new ArrayList<>();
        ArrayDeque<Pending> stack = new ArrayDeque<>();
        for (int i = filters.size() - 1; i >= 0; i--) {
            stack.push(new Pending(filters.get(i), NEXT, DROP));
            while (!stack.isEmpty()) {
                require(stack.size() <= 32 && code.size() < 256);
                Pending pending = stack.pop();
                int yes = pending.yes == NEXT ? code.size() - 1 : pending.yes;
                int no = pending.no == NEXT ? code.size() - 1 : pending.no;
                Map<?, ?> node = object(pending.node, 1);
                if (node.containsKey("Compare")) {
                    code.add(compare(object(node.get("Compare"), 3), yes, no));
                } else {
                    boolean and = node.containsKey("And");
                    List<?> pair = (List<?>) node.get(and ? "And" : "Or");
                    require(pair.size() == 2);
                    stack.push(new Pending(pair.get(0), and ? NEXT : yes, and ? no : NEXT));
                    stack.push(new Pending(pair.get(1), yes, no));
                }
            }
        }
        return code.toArray(Test[]::new);
    }

    private Test compare(Map<?, ?> comparison, int yes, int no) {
        int slot = slot(comparison.get("slot"), false);
        Op op = switch ((String) comparison.get("op")) {
            case "==" -> Op.EQ;
            case "!=" -> Op.NE;
            case ">" -> Op.GT;
            case ">=" -> Op.GE;
            case "<" -> Op.LT;
            case "<=" -> Op.LE;
            default -> throw new IllegalArgumentException();
        };
        Object value = comparison.get("value");
        if (value instanceof Map<?, ?>) {
            Map<?, ?> number = object(value, 2);
            long scale = (long) number.get("scale");
            long unscaled = (long) number.get("unscaled");
            require(scale >= 0 && scale <= 18);
            return new Test(slot, op, null, null, unscaled, (int) scale, yes, no);
        }
        require(op == Op.EQ || op == Op.NE);
        if (value instanceof String text) {
            return new Test(slot, op, utf8(text), null, 0, 0, yes, no);
        }
        require(value instanceof Boolean);
        return new Test(slot, op, null, (Boolean) value, 0, 0, yes, no);
    }

    private static Map<?, ?> object(Object value, int size) {
        Map<?, ?> map = (Map<?, ?>) value;
        require(map.size() == size);
        return map;
    }

    private static void require(boolean valid) {
        if (!valid) {
            throw new IllegalArgumentException();
        }
    }
}
