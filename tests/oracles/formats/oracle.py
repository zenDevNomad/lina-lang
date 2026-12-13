"""The `formats` oracle: Lina's readers and writers against Python's standard
library parsers (json, csv, xml.etree, urllib.parse), against Lina's own
specification (docs/spec/formats.md) and against each other: round trips,
conversions between formats, streamed against materialized runs, and writer
properties.

Values are modelled here, not with Python's dict: an object is an `Obj`, a
list of (key, value) pairs, so that repeated keys and key order survive, and
a number is a `Num` that keeps its JSON text. The batch helper below therefore
does not use `Oracle.batch`, whose results are dicts.
"""

import base64
import csv
import io
import json
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from decimal import Decimal
from pathlib import Path
from urllib.parse import parse_qsl, quote, quote_plus, urlencode

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import ENV, OPERANDS, Oracle, Run  # noqa: E402

oracle = Oracle(default_count=200, description=__doc__)
R = oracle.random
COUNT = oracle.count


# Values ---------------------------------------------------------------------


class Num:
    """A JSON number with its text."""

    __slots__ = ("text",)

    def __init__(self, text):
        self.text = text

    @property
    def value(self):
        return Decimal(self.text)

    def __repr__(self):
        return self.text


class Obj(list):
    """An object: (key, value) pairs in order, repeated keys kept."""


def parse(text):
    """Python's json reader, with repeated keys and exact numbers kept."""

    def constant(name):
        raise ValueError(f"JSON has no {name}")

    return json.loads(text, object_pairs_hook=Obj, parse_float=Num, parse_int=Num, parse_constant=constant)


def eq(a, b):
    """Equality of two values: same types, numbers by exact decimal value."""
    if isinstance(a, Num) or isinstance(b, Num):
        return isinstance(a, Num) and isinstance(b, Num) and a.value == b.value
    if isinstance(a, Obj) or isinstance(b, Obj):
        return (isinstance(a, Obj) and isinstance(b, Obj) and len(a) == len(b)
                and all(ka == kb and eq(va, vb) for (ka, va), (kb, vb) in zip(a, b)))
    if isinstance(a, list) or isinstance(b, list):
        return (isinstance(a, list) and isinstance(b, list) and len(a) == len(b)
                and all(eq(x, y) for x, y in zip(a, b)))
    return type(a) is type(b) and a == b


def get(obj, key, default=None):
    for k, v in obj:
        if k == key:
            return v
    return default


# JSON as Lina writes it (5.2.4).
SHORT_ESCAPES = {'"': '\\"', "\\": "\\\\", "\b": "\\b", "\t": "\\t", "\n": "\\n", "\f": "\\f", "\r": "\\r"}


def json_escaped(c):
    """Whether the JSON writer writes `c` as \\uXXXX whatever the encoding (5.2.4)."""
    o = ord(c)
    return (o < 0x20 or 0x7F <= o <= 0x9F or o == 0xAD or 0x600 <= o <= 0x604 or o == 0x70F
            or o in (0x17B4, 0x17B5) or 0x200C <= o <= 0x200F or 0x2060 <= o <= 0x206F
            or o == 0xFEFF or 0xFFF0 <= o <= 0xFFFF)


def utf16_units(c):
    data = c.encode("utf-16-be")
    return [int.from_bytes(data[i:i + 2], "big") for i in range(0, len(data), 2)]


def json_string(s, encodable=None):
    out = ['"']
    for c in s:
        if c in SHORT_ESCAPES:
            out.append(SHORT_ESCAPES[c])
        elif json_escaped(c) or (encodable and not encodable(c)):
            out.extend(f"\\u{unit:04x}" for unit in utf16_units(c))
        else:
            out.append(c)
    out.append('"')
    return "".join(out)


def dump(v, indent=False, level=0, encodable=None):
    """`v` as Lina's JSON writer writes it: two spaces per level, `"k": v`,
    no trailing newline; compact without any space (5.2.4)."""
    if v is None:
        return "null"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, Num):
        return v.text  # 5.2.3: the number's source text
    if isinstance(v, str):
        return json_string(v, encodable)
    if isinstance(v, Obj):
        items = [json_string(k, encodable) + (": " if indent else ":") + dump(x, indent, level + 1, encodable) for k, x in v]
        open_, close = "{", "}"
    elif isinstance(v, list):
        items = [dump(x, indent, level + 1, encodable) for x in v]
        open_, close = "[", "]"
    else:
        raise TypeError(type(v))
    if not items:
        return open_ + close
    if not indent:
        return open_ + ",".join(items) + close
    pad = "  " * (level + 1)
    return open_ + "\n" + ",\n".join(pad + item for item in items) + "\n" + "  " * level + close


def show(v, limit=200):
    text = v if isinstance(v, str) else dump(v) if isinstance(v, (Obj, list, Num, str, bool, type(None))) else repr(v)
    text = json.dumps(text, ensure_ascii=True) if isinstance(v, str) else text
    return text if len(text) <= limit else text[:limit - 3] + "..."


# Generators -----------------------------------------------------------------

# Characters assigned by Unicode 14, chosen to be awkward for some format.
ASCII = "abcxyzABZ0189 _-.,;:=&%+#!?*~|$@/\\\"'<>[]{}()`^"
CONTROLS = "\t\n\r\x00\x01\x08\x0b\x0c\x1b\x1f\x7f\x80\x85\x9f"
UNICODE = "\xa0\xad\xe9\xff\u0141\u20ac\u4e2d\U0001F600\u2028\u2029\u200d\ufeff\u0600\u070f\u2060\ufff0\U00010348"
ALL_CHARS = ASCII * 3 + CONTROLS + UNICODE
# XML 1.0 text: no C0 controls but tab and line breaks; U+FFFE, U+FFFF are errors (5.3.4).
XML_CHARS = ASCII * 3 + "\t\n\x7f\x80\x85\x9f" + UNICODE.replace("\ufff0", "")
WORDS = ["", "true", "False", "TRUE", "null", "Null", "~", "1", "007", "-1.5", "1e3", ".5", "+1", "0x1F", "0o7",
         ".inf", "-.Inf", ".NaN", "<<", "-", "- a", "a: b", "a:b", "#c", "a #c", "? x", " lead", "trail ", "yes",
         "no", "2020-01-01", "if", "${x}", "$", "'q'", '"', "\n", "a\nb", "a\n", "a\n\n", " a\n b", "\n a", "%TAG", "---",
         "...", "--- x", "... x", "---\tx", "?", ":", "::", "a:", "- x", "@x", "`t`", "&a", "*a", "!t", "!!str", "|", ">", "[1]", "{a}", "a,b", "x\ty", "\t", " ",
         "\xe9t\xe9", "\U0001F600", "\\", "\\n", "=", "a=b", "\r\n"]


def gen_string(alphabet=ALL_CHARS, maxlen=8, words=WORDS):
    if R.random() < 0.3:
        word = R.choice(words)
        if all(c in alphabet for c in word):
            return word
    return "".join(R.choice(alphabet) for _ in range(R.randint(0, maxlen)))


# Strings a YAML writer must quote: lone indicators, and document markers,
# which start or end a document at the start of a line (5.5.3).
YAML_PLAIN = ("?", ":", "-", "---", "...", "--- x", "... x", "---\tx", "... \U0001F600", "- x", "? x", ": x")


def gen_number():
    """JSON number text, canonical or not (`1.50`, `1e30`, `-0`)."""
    sign = "-" if R.random() < 0.3 else ""
    choice = R.random()
    if choice < 0.1:
        return sign + "0"
    digits = str(R.randint(1, 9)) + "".join(R.choice("0123456789") for _ in range(R.randint(0, R.choice([2, 5, 25]))))
    if choice < 0.4:
        return sign + digits
    if choice < 0.8:
        frac = "".join(R.choice("0123456789") for _ in range(R.randint(1, 8)))
        whole = "0" if R.random() < 0.4 else digits[:R.randint(1, len(digits))]
        return sign + whole + "." + frac
    mantissa = digits[:R.randint(1, 4)]
    if R.random() < 0.5:
        mantissa = mantissa[0] + "." + (mantissa[1:] or "0")
    return sign + mantissa + R.choice("eE") + R.choice(["", "+", "-"]) + str(R.randint(0, 60))


def gen_json(depth=0, dupes=True, alphabet=ALL_CHARS, numbers=True):
    """A JSON value. Without `dupes` (for YAML) keys have no repeats."""
    roll = R.random()
    if depth < 3 and roll < 0.3:
        if R.random() < 0.5:
            return [gen_json(depth + 1, dupes, alphabet, numbers) for _ in range(R.randint(0, 4))]
        return gen_object(depth, dupes, alphabet, numbers)
    roll = R.random()
    if roll < 0.45:
        return gen_string(alphabet)
    if roll < 0.75 and numbers:
        return Num(gen_number())
    if roll < 0.88:
        return R.random() < 0.5
    return None


def gen_object(depth=0, dupes=True, alphabet=ALL_CHARS, numbers=True):
    pairs = Obj()
    for _ in range(R.randint(0, 4)):
        key = gen_string(alphabet, 6)
        if not dupes and any(k == key for k, _ in pairs):
            continue
        pairs.append((key, gen_json(depth + 1, dupes, alphabet, numbers)))
    if dupes and pairs and R.random() < 0.15:
        pairs.append((pairs[0][0], gen_json(depth + 1, dupes, alphabet, numbers)))
    return pairs


# Running Lina ---------------------------------------------------------------


def batch(cases, header="", size=250):
    """Like Oracle.batch, but operands are JSON text written here and the
    results are parsed with `parse`, so repeated keys and number text stay."""
    results = []
    for start in range(0, len(cases), size):
        results += _batch(cases[start:start + size], header)
    return results


def _batch(cases, header):
    payload = "[" + ",\n".join(operands for _, operands in cases) + "]"
    body = ",\n".join(f"  try(() -> {expr.replace(OPERANDS, f'payload[{i}]')})" for i, (expr, _) in enumerate(cases))
    script = ('%lina 0.1\nimport { try } from "lina::Runtime"\n' + header
              + "output application/json\n---\n[\n" + body + "\n]\n")
    run = oracle.run(script, [("payload", "payload.json", payload)])
    if run.ok:
        try:
            values = parse(run.stdout.decode("utf-8"))
            if isinstance(values, list) and len(values) == len(cases):
                return values
        except ValueError:
            pass
    if len(cases) == 1:
        what = "crash" if run.crashed else "error"
        message = run.stderr.strip()[:300] if run.crashed else f"{run.code or 'compile'}: {run.message or run.stderr.strip()[:300]}"
        return [Obj([("success", False), (what, message)])]
    middle = len(cases) // 2
    return _batch(cases[:middle], header) + _batch(cases[middle:], header)


def outcome(record):
    """(True, result) or (False, the error as text)."""
    if get(record, "success") is True:
        return True, get(record, "result")
    error = get(record, "error")
    if isinstance(error, Obj):
        return False, f"{get(error, 'kind')}: {get(error, 'message')}"
    return False, str(error or get(record, "crash"))


def lina_string(s):
    """A Lina string literal (lexical 1.5): `$` escaped too."""
    out = ['"']
    for c in s:
        if c in '"\\$':
            out.append("\\" + c)
        elif ord(c) < 0x20 or 0x7F <= ord(c) <= 0x9F:
            out.append(f"\\u{ord(c):04x}")
        else:
            out.append(c)
    out.append('"')
    return "".join(out)


def lina_props(props):
    return "{" + ", ".join(f"{k}: {lina_value(v)}" for k, v in props.items()) + "}"


def lina_value(v):
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, str):
        return lina_string(v)
    return str(v)


def directive_props(props):
    return ", ".join(f"{k}={lina_value(v)}" for k, v in props.items())


def lina_command(args, cwd, timeout=120):
    try:
        done = subprocess.run(["nice", "-n", "15", oracle.lina, *args], cwd=cwd, env=ENV, capture_output=True, timeout=timeout)
        return done.returncode, done.stdout, done.stderr.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return None, b"", "timed out"


class Kind:
    """Collects the cases of one kind, runs them in one batch and reports."""

    def __init__(self, kind, header=""):
        self.kind = kind
        self.header = header
        self.cases = []

    def add(self, expr, operands, check):
        """`check(ok, result)` gives (passed, detail); `operands` a value."""
        self.cases.append((expr, operands, check))

    def run(self):
        results = batch([(expr, dump(op)) for expr, op, _ in self.cases], self.header)
        for index, ((expr, op, check), record) in enumerate(zip(self.cases, results)):
            ok, result = outcome(record)
            try:
                passed, detail = check(ok, result)
            except Exception as error:  # an unexpected shape of Lina's answer
                passed, detail = False, f"{expr} on {show(op)}: cannot check {show(result)}: {error!r}"
            oracle.report(f"{self.kind}-{index:04d}", self.kind, passed, detail)


def expect_ok(what, ok, result):
    if not ok:
        return False, f"{what} failed: {result}"
    return True, ""


# JSON (5.2) -----------------------------------------------------------------


def json_kinds():
    to_python = Kind("json-to-python")
    writer_pretty = Kind("writer-json-pretty")
    writer_compact = Kind("writer-json-compact")
    for _ in range(COUNT):
        v = gen_json()
        indent = R.random() < 0.5

        def check(ok, result, v=v, indent=indent):
            if not ok:
                return False, f"write({show(v)}, json, indent={indent}) failed: {result}"
            got = parse(result)
            return eq(got, v), f"write({show(v)}) gave {show(result)}, which Python reads as {show(got)}"

        to_python.add(f'write({OPERANDS}, "application/json", {{indent: {str(indent).lower()}}})', v, check)

        for kind, flag in ((writer_pretty, True), (writer_compact, False)):
            def check_bytes(ok, result, v=v, flag=flag):
                if not ok:
                    return False, f"write({show(v)}) failed: {result}"
                want = dump(v, flag)
                return result == want, f"write({show(v)}, indent={flag}) gave {show(result)}, expected {show(want)} (5.2.4)"

            kind.add(f'write({OPERANDS}, "application/json", {{indent: {str(flag).lower()}}})', v, check_bytes)

    # What Python's json writer writes, Lina reads as the same value.
    from_python = Kind("json-from-python")
    for _ in range(COUNT):
        py = gen_python_json()
        text = json.dumps(py, ensure_ascii=R.random() < 0.5, indent=R.choice([None, 2, "\t"]),
                          separators=R.choice([None, (",", ":"), (" , ", " : ")]))
        if R.random() < 0.2:
            text = "\ufeff" + text  # 5.1.6: one leading BOM is skipped
        want = parse(text.lstrip("\ufeff"))

        def check(ok, result, text=text, want=want):
            if not ok:
                return False, f"read({show(text)}, json) failed: {result}"
            return eq(result, want), f"read({show(text)}, json) gave {show(result)}, expected {show(want)}"

        from_python.add(f'read({OPERANDS}, "application/json")', text, check)

    roundtrip("roundtrip-json", "application/json", lambda: gen_json(), {})
    for kind in (to_python, writer_pretty, writer_compact, from_python):
        kind.run()


def gen_python_json(depth=0):
    roll = R.random()
    if depth < 3 and roll < 0.3:
        if R.random() < 0.5:
            return [gen_python_json(depth + 1) for _ in range(R.randint(0, 4))]
        return {gen_string(maxlen=6): gen_python_json(depth + 1) for _ in range(R.randint(0, 4))}
    roll = R.random()
    if roll < 0.4:
        return gen_string()
    if roll < 0.6:
        return R.randint(-10 ** R.randint(1, 25), 10 ** R.randint(1, 25))
    if roll < 0.75:
        return R.uniform(-1000, 1000) * 10.0 ** R.randint(-30, 30)
    if roll < 0.88:
        return R.random() < 0.5
    return None


# Round trips and fixed points ---------------------------------------------------

ROUNDTRIP = """var roundtrip = (v, m, props, rprops) -> do {
  var w1 = write(v, m, props)
  var w2 = write(read(w1, m, rprops), m, props)
  ---
  {w1: w1, back: read(w1, m, rprops), w2: w2, w3: write(read(w2, m, rprops), m, props)}
}
"""
READER_PROPS = ("separator", "quote", "escape", "header")


def roundtrip(kind, mime, generate, props, expect=lambda v: v, compare=eq):
    """Reading what Lina wrote gives the value back (`expect(v)` where the spec
    says the format changes it), and writing what was read again gives the
    same bytes. The first write may differ from the second only where the
    value carried something reading does not keep, such as JSON number text
    (5.2.3), so the fixed point is checked on the second and third writes."""
    k = Kind(kind, ROUNDTRIP)
    for _ in range(COUNT):
        v = generate()

        def check(ok, result, v=v):
            if not ok:
                return False, f"write/read {mime} {props} of {show(v)} failed: {result}"
            back, w1, w2, w3 = (get(result, n) for n in ("back", "w1", "w2", "w3"))
            want = expect(v)
            if not compare(back, want):
                return False, f"{mime} {props}: {show(v)} wrote {show(w1)}, which reads back as {show(back)}, expected {show(want)}"
            return w2 == w3, f"{mime} {props}: {show(v)} is not a fixed point: wrote {show(w2)}, then {show(w3)}"

        rprops = {n: x for n, x in props.items()
                  if (mime == "application/csv" and n in READER_PROPS) or (mime == "application/x-www-form-urlencoded" and n == "encoding")}
        k.add(f"roundtrip({OPERANDS}, {lina_string(mime)}, {lina_props(props)}, {lina_props(rprops)})", v, check)
    k.run()


# NDJSON (5.12) --------------------------------------------------------------


def ndjson_kinds():
    to_python = Kind("ndjson-to-python")
    for _ in range(COUNT):
        items = [gen_json() for _ in range(R.randint(0, 6))]

        def check(ok, result, items=items):
            if not ok:
                return False, f"write({show(items)}, ndjson) failed: {result}"
            want = "".join(dump(item) + "\n" for item in items)  # 5.12.3: compact JSON and \n per item
            lines = result.split("\n")
            if lines[-1] != "" and items:
                return False, f"write({show(items)}, ndjson) gave {show(result)} without a final line break"
            got = [parse(line) for line in lines[:-1]]
            if not eq(got, items):
                return False, f"write({show(items)}, ndjson) gave {show(result)}, which Python reads as {show(got)}"
            return result == want, f"write({show(items)}, ndjson) gave {show(result)}, expected {show(want)}"

        to_python.add(f'write({OPERANDS}, "application/x-ndjson")', items, check)

    from_python = Kind("ndjson-from-python")
    for _ in range(COUNT):
        items = [gen_python_json() for _ in range(R.randint(1, 6))]
        lines = [json.dumps(item, ensure_ascii=R.random() < 0.5) for item in items]
        for _ in range(R.randint(0, 2)):
            lines.insert(R.randint(0, len(lines)), R.choice(["", "  ", "\t"]))  # 5.12.2: blank lines are skipped
        text = R.choice(["\n", "\r\n"]).join(lines) + R.choice(["", "\n", "\r\n"])
        want = [parse(json.dumps(item)) for item in items]

        def check(ok, result, text=text, want=want):
            if not ok:
                return False, f"read({show(text)}, ndjson) failed: {result}"
            return eq(result, want), f"read({show(text)}, ndjson) gave {show(result)}, expected {show(want)}"

        from_python.add(f'read({OPERANDS}, "application/x-ndjson")', text, check)
    roundtrip("roundtrip-ndjson", "application/x-ndjson", lambda: [gen_json() for _ in range(R.randint(0, 5))], {})
    to_python.run()
    from_python.run()


# CSV (5.4) ------------------------------------------------------------------


def gen_table(alphabet=ALL_CHARS):
    columns = []
    while len(columns) < R.randint(2, 5):
        name = gen_string(alphabet, 6)
        if name not in columns:
            columns.append(name)
    rows = [[gen_string(alphabet) for _ in columns] for _ in range(R.randint(1, 6))]
    if columns[0] in columns[1:]:
        columns[0] += "_"
    return columns, rows


def table_value(columns, rows):
    return [Obj(zip(columns, row)) for row in rows]


def csv_field(s, sep, quote, escape=None, always=False):
    """A field as the CSV writer writes it (5.4.3)."""
    if escape and escape != quote:
        if always:
            return quote + "".join(escape + c if c in (quote, escape) else c for c in s) + quote
        return "".join(escape + c if c in (sep, quote, escape, "\n", "\r") else c for c in s)
    if always or any(c in s for c in (sep, quote, "\n", "\r")):
        return quote + s.replace(quote, quote * 2) + quote
    return s


def csv_text(columns, rows, sep=",", quote='"', escape=None, quote_values=False, quote_header=False, header=True, line="\n"):
    def fields(items, always, first):
        # 5.4.3: the first field of the output is quoted when it starts with U+FEFF,
        # which the reader would drop as a BOM.
        return sep.join(csv_field(v, sep, quote, escape, always or (first and i == 0 and v.startswith("\ufeff")))
                        for i, v in enumerate(items))

    lines = []
    if header:
        lines.append(fields(columns, quote_header, True))
    for index, row in enumerate(rows):
        lines.append(fields(row, quote_values, not header and index == 0))
    return "".join(item + line for item in lines)


def csv_kinds():
    to_python = Kind("csv-to-python")
    writer = Kind("writer-csv")
    for _ in range(COUNT):
        columns, rows = gen_table()
        value = table_value(columns, rows)

        def check(ok, result, columns=columns, rows=rows, value=value):
            if not ok:
                return False, f"write({show(value)}, csv) failed: {result}"
            got = list(csv.reader(io.StringIO(result, newline="")))
            want = [columns] + rows
            return got == want, f"write({show(value)}, csv) gave {show(result)}, which Python reads as {show(got)}"

        def check_bytes(ok, result, columns=columns, rows=rows, value=value):
            if not ok:
                return False, f"write({show(value)}, csv) failed: {result}"
            want = csv_text(columns, rows)
            return result == want, f"write({show(value)}, csv) gave {show(result)}, expected {show(want)} (5.4.3)"

        to_python.add(f'write({OPERANDS}, "application/csv")', value, check)
        writer.add(f'write({OPERANDS}, "application/csv")', value, check_bytes)

    from_python = Kind("csv-from-python")
    for _ in range(COUNT):
        columns, rows = gen_table()
        sep = R.choice([",", ";", "|", "\t"])
        quote = R.choice(['"', "'"])
        out = io.StringIO()
        w = csv.writer(out, delimiter=sep, quotechar=quote, quoting=R.choice([csv.QUOTE_MINIMAL, csv.QUOTE_ALL]),
                       lineterminator=R.choice(["\r\n", "\n"]))
        w.writerow(columns)
        w.writerows(rows)
        text = out.getvalue()
        # 5.4.2: the reader drops a leading U+FEFF as a BOM, as Python's writer leaves it unquoted.
        want = table_value([columns[0][1:] if text.startswith("\ufeff") else columns[0]] + columns[1:], rows)

        def check(ok, result, text=text, want=want, sep=sep, quote=quote):
            if not ok:
                return False, f"read({show(text)}, csv, separator={sep!r}, quote={quote!r}) failed: {result}"
            return eq(result, want), f"read({show(text)}, csv, separator={sep!r}, quote={quote!r}) gave {show(result)}, expected {show(want)}"

        from_python.add(f'read({OPERANDS}, "application/csv", {{separator: {lina_string(sep)}, quote: {lina_string(quote)}}})', text, check)

    # Writer properties: the output agrees with Python's reader under the same
    # dialect and with the bytes 5.4.3 describes.
    props_kind = Kind("writer-csv-properties")
    for _ in range(COUNT):
        columns, rows = gen_table()
        props = {"separator": R.choice([",", ";", "|", "\t"]), "quote": R.choice(['"', "'"]),
                 "quoteValues": R.random() < 0.5, "quoteHeader": R.random() < 0.5, "header": R.random() < 0.7,
                 "lineSeparator": R.choice(["\n", "\r\n", "\r"])}
        value = table_value(columns, rows)

        def check(ok, result, columns=columns, rows=rows, props=props, value=value):
            if not ok:
                return False, f"write({show(value)}, csv, {props}) failed: {result}"
            want = csv_text(columns, rows, props["separator"], props["quote"], None, props["quoteValues"],
                            props["quoteHeader"], props["header"], props["lineSeparator"])
            got = list(csv.reader(io.StringIO(result, newline=""), delimiter=props["separator"], quotechar=props["quote"]))
            want_rows = ([columns] if props["header"] else []) + rows
            if got != want_rows:
                return False, f"write({show(value)}, csv, {props}) gave {show(result)}, which Python reads as {show(got)}"
            return result == want, f"write({show(value)}, csv, {props}) gave {show(result)}, expected {show(want)} (5.4.3)"

        props_kind.add(f'write({OPERANDS}, "application/csv", {lina_props(props)})', value, check)

    escape_kind = Kind("writer-csv-escape")
    for _ in range(COUNT):
        columns, rows = gen_table()
        value = table_value(columns, rows)
        quote_values = R.random() < 0.3

        def check(ok, result, columns=columns, rows=rows, value=value, quote_values=quote_values):
            if not ok:
                return False, f"write({show(value)}, csv, escape=\\, quoteValues={quote_values}) failed: {result}"
            want = csv_text(columns, rows, escape="\\", quote_values=quote_values)
            # Python's QUOTE_NONE keeps the quotes of a first field quoted for its U+FEFF (5.4.3).
            if not quote_values and not result.startswith('"'):
                got = list(csv.reader(io.StringIO(result, newline=""), quoting=csv.QUOTE_NONE, escapechar="\\"))
                if got != [columns] + rows:
                    return False, f"write({show(value)}, csv, escape=\\) gave {show(result)}, which Python reads as {show(got)}"
            return result == want, f"write({show(value)}, csv, escape=\\, quoteValues={quote_values}) gave {show(result)}, expected {show(want)} (5.4.3)"

        escape_kind.add(f'write({OPERANDS}, "application/csv", {{escape: "\\\\", quoteValues: {str(quote_values).lower()}}})', value, check)

    # A first field that starts with U+FEFF: 5.4.2 drops a leading BOM, so
    # 5.4.3 quotes that field, and the output reads back.
    bom = Kind("csv-leading-bom")
    for _ in range(max(3, COUNT // 10)):
        columns, rows = gen_table()
        columns[0] = "\ufeff" + columns[0]
        value = table_value(columns, rows)

        def check(ok, result, value=value):
            if not ok:
                return False, f"write/read {show(value)} as CSV failed: {result}"
            return eq(get(result, "back"), value), f"{show(value)} written as CSV is {show(get(result, 'w'))}, which reads back as {show(get(result, 'back'))}"

        bom.add(f'do {{ var w = write({OPERANDS}, "application/csv") --- {{w: w, back: read(w, "application/csv")}} }}', value, check)

    for kind in (to_python, writer, from_python, props_kind, escape_kind, bom):
        kind.run()

    roundtrip("roundtrip-csv", "application/csv", lambda: table_value(*gen_table()), {})
    for props in ({"separator": ";", "quote": "'"}, {"escape": "\\"}, {"escape": "\\", "quoteValues": True}, {"header": False}):
        name = "roundtrip-csv-" + "-".join(f"{k}" for k in props)

        def expect(v, props=props):  # 5.4.2: without a header the fields are column_<index>
            if props.get("header") is False:
                return [Obj((f"column_{i}", x) for i, (_, x) in enumerate(row)) for row in v]
            return v

        roundtrip(name, "application/csv", lambda: table_value(*gen_table()), props, expect)


# XML (5.3) ------------------------------------------------------------------

NS = "urn:x-p"
NAME_START = "abcdefghijklmnopqrstuvwxyzABCXYZ_\xe9\u4e2d"
NAME_CHARS = NAME_START + "0123456789-."


class El:
    """An element: name, optional namespace, attributes [(name, ns, value)]
    and content None, a string or a list of El."""

    def __init__(self, name, ns, attrs, content):
        self.name, self.ns, self.attrs, self.content = name, ns, attrs, content


def gen_name(ascii_only=False):
    start, chars = (NAME_START, NAME_CHARS) if not ascii_only else (NAME_START[:-2], NAME_CHARS.replace("\xe9", "").replace("\u4e2d", ""))
    while True:
        name = R.choice(start) + "".join(R.choice(chars) for _ in range(R.randint(0, 5)))
        if not name.lower().startswith("xml") and name != "__text":
            return name


def gen_el(depth=0, namespaces=True, ascii_only=False):
    ns = namespaces and R.random() < 0.15
    name = gen_name(ascii_only)
    if ns:  # a namespaced key is written p#name, so it must be a Lina identifier
        name = R.choice("abcxyz") + "".join(R.choice("abc019_") for _ in range(R.randint(0, 3))) + "0"
    attrs = []
    for _ in range(R.choice([0, 0, 1, 2, 3])):
        attr_ns = namespaces and R.random() < 0.15
        attr = (R.choice("abcxyz") + "".join(R.choice("abc19") for _ in range(R.randint(0, 3))) + "0") if attr_ns else gen_name(ascii_only)
        if all((a, n) != (attr, attr_ns) for a, n, _ in attrs):
            attrs.append((attr, attr_ns, gen_string(XML_CHARS)))
    roll = R.random()
    if depth < 3 and roll < 0.4:
        content = [gen_el(depth + 1, namespaces, ascii_only) for _ in range(R.randint(1, 4))]
    elif roll < 0.55:
        content = None
    else:
        content = gen_string(XML_CHARS)
    return El(name, ns, attrs, content)


def el_expr(el, operands):
    """A Lina expression for {el}: strings become operands."""

    def operand(s):
        operands.append(s)
        return f"{OPERANDS}[{len(operands) - 1}]"

    key = f"p#{el.name}" if el.ns else lina_string(el.name)
    if el.attrs:
        key += " @(" + ", ".join(f"{('p#' + a) if n else lina_string(a)}: {operand(v)}" for a, n, v in el.attrs) + ")"
    if el.content is None:
        value = "null"
    elif isinstance(el.content, str):
        value = operand(el.content)
    else:
        value = "{" + ", ".join(el_expr(child, operands) for child in el.content) + "}"
    return f"{key}: {value}"


def root_expr(el):
    operands = []
    return "{" + el_expr(el, operands) + "}", operands


def blank(s):
    return s.strip(" \t\n\r") == ""


def from_etree(e):
    """The element model of an ElementTree element: whitespace-only text next
    to children is indentation."""
    children = list(e)
    if children:
        content = [from_etree(child) for child in children]
    else:
        content = e.text if e.text else None
    return (e.tag, list(e.attrib.items()), content)


def model_for_etree(el, escape_cr):
    """What ElementTree reads from what Lina writes for `el`: `""` and null
    are empty elements, and a raw \\r in text is a line break unless
    `escapeCR` (5.3.4)."""
    tag = f"{{{NS}}}{el.name}" if el.ns else el.name
    attrs = [((f"{{{NS}}}{a}" if n else a), v) for a, n, v in el.attrs]
    if isinstance(el.content, list):
        content = [model_for_etree(child, escape_cr) for child in el.content]
    elif el.content:
        content = el.content if escape_cr else el.content.replace("\r\n", "\n").replace("\r", "\n")
        content = content or None
    else:
        content = None
    return (tag, attrs, content)


def lina_read_xml(el, escape_cr=True):
    """What Lina's XML reader gives for the document of `el`, written as JSON
    with writeAttributes (5.2.1): blank text is null (5.3.2, nullValueOn
    "blank"), namespaces are dropped from keys."""
    text = el.content
    if isinstance(text, str):
        if not escape_cr:
            text = text.replace("\r\n", "\n").replace("\r", "\n")
        if blank(text):
            text = None
    if isinstance(el.content, list):
        body = Obj((("@" + a), v) for a, _, v in el.attrs)
        for child in el.content:
            body.extend(lina_read_xml(child, escape_cr))
        value = body
    elif el.attrs:
        value = Obj([("@" + a, v) for a, _, v in el.attrs] + [("__text", text)])
    else:
        value = text
    return Obj([(el.name, value)])


def xml_text(s, gt=False, encodable=None, escape_cr=False):
    out = []
    for i, c in enumerate(s):
        o = ord(c)
        if c == "&":
            out.append("&amp;")
        elif c == "<":
            out.append("&lt;")
        elif c == ">" and (gt or i == 0 or s[i - 1] == "]"):
            out.append("&gt;")
        elif 0x7F <= o <= 0x9F or (encodable and not encodable(c)) or (c == "\r" and escape_cr):
            out.append(f"&#x{o:x};")
        else:
            out.append(c)
    return "".join(out)


def xml_attr(s, gt=False, encodable=None):
    out = []
    for i, c in enumerate(s):
        o = ord(c)
        if c == "&":
            out.append("&amp;")
        elif c == "<":
            out.append("&lt;")
        elif c == ">" and gt:
            out.append("&gt;")
        elif c == '"':
            out.append("&quot;")
        elif c in "\t\n\r" or 0x7F <= o <= 0x9F or (encodable and not encodable(c)):
            out.append(f"&#x{o:x};")
        else:
            out.append(c)
    return "".join(out)


def xml_doc(el, indent=True, encoding="UTF-8", encodable=None, gt=False, escape_cr=False, declaration="'", inline_close=True):
    """The bytes 5.3.3 and 5.3.4 describe, for elements without namespaces:
    `declaration` is its quote, None for none (`writeDeclaration=false`);
    `inline_close` is `inlineCloseOn="empty"`."""

    def write(el, level):
        pad = "  " * level if indent else ""
        start = pad + "<" + el.name + "".join(f' {a}="{xml_attr(v, gt, encodable)}"' for a, _, v in el.attrs)
        if not el.content:
            return start + ("/>" if inline_close else f"></{el.name}>")
        if isinstance(el.content, str):
            return start + ">" + xml_text(el.content, gt, encodable, escape_cr) + "</" + el.name + ">"
        sep = "\n" if indent else ""
        inner = "".join(sep + write(child, level + 1) for child in el.content)
        return start + ">" + inner + sep + pad + "</" + el.name + ">"

    # 5.3.4: a newline follows the declaration, with indent=false too.
    q = declaration
    return (f"<?xml version={q}1.0{q} encoding={q}{encoding}{q}?>\n" if q else "") + write(el, 0)


def strip_ns(el):
    return El(el.name, False, [(a, False, v) for a, _, v in el.attrs],
              [strip_ns(c) for c in el.content] if isinstance(el.content, list) else el.content)


def unique_attrs(el):
    """Attributes unique by local name, so that JSON's writeAttributes form
    (local names) is unambiguous."""
    seen, attrs = set(), []
    for a, n, v in el.attrs:
        if a not in seen:
            seen.add(a)
            attrs.append((a, n, v))
    return El(el.name, el.ns, attrs, [unique_attrs(c) for c in el.content] if isinstance(el.content, list) else el.content)


def xml_kinds():
    header = f"ns p {NS}\n"
    to_python = Kind("xml-to-python", header)
    for _ in range(COUNT):
        el = gen_el()
        expr, operands = root_expr(el)
        escape_cr = R.random() < 0.5
        indent = R.random() < 0.7

        def check(ok, result, el=el, escape_cr=escape_cr, indent=indent, operands=operands):
            what = f"write({show(expr)} with {show(operands)}, xml, escapeCR={escape_cr}, indent={indent})"
            if not ok:
                return False, f"{what} failed: {result}"
            got = from_etree(ET.fromstring(result.encode("utf-8")))
            want = model_for_etree(el, escape_cr)
            return got == want, f"{what} gave {show(result)}, which ElementTree reads as {got!r:.300}, expected {want!r:.300}"

        to_python.add(f'write({expr}, "application/xml", {{escapeCR: {str(escape_cr).lower()}, indent: {str(indent).lower()}}})', operands, check)

    writers = {}
    for name, props in (("writer-xml-pretty", {}), ("writer-xml-compact", {"indent": False}), ("writer-xml-escapegt", {"escapeGT": True}),
                        ("writer-xml-escapecr", {"escapeCR": True})):
        kind = writers[name] = Kind(name)
        for _ in range(COUNT):
            el = gen_el(namespaces=False)
            expr, operands = root_expr(el)

            def check(ok, result, el=el, props=props, operands=operands, expr=expr):
                what = f"write({show(expr)} with {show(operands)}, xml, {props})"
                if not ok:
                    return False, f"{what} failed: {result}"
                want = xml_doc(el, props.get("indent", True), gt=props.get("escapeGT", False), escape_cr=props.get("escapeCR", False))
                return result == want, f"{what} gave {show(result, 400)}, expected {show(want, 400)} (5.3.4)"

            kind.add(f'write({expr}, "application/xml", {lina_props(props)})', operands, check)

    # What ElementTree writes, Lina reads under its documented mapping.
    from_python = Kind("xml-from-python")
    for _ in range(COUNT):
        el = unique_attrs(gen_el())

        def build(el):
            e = ET.Element(f"{{{NS}}}{el.name}" if el.ns else el.name, {(f"{{{NS}}}{a}" if n else a): v for a, n, v in el.attrs})
            if isinstance(el.content, list):
                e.extend(build(child) for child in el.content)
            elif el.content:
                e.text = el.content
            return e

        tree = build(el)
        if R.random() < 0.5:
            ET.indent(tree, space=R.choice(["  ", "\t", " "]))
        text = ET.tostring(tree, encoding="unicode", xml_declaration=R.random() < 0.5)
        # ElementTree writes \r in text raw, which XML reads as a line break.
        want = lina_read_xml(el, escape_cr=False)

        def check(ok, result, text=text, want=want):
            if not ok:
                return False, f"read({show(text)}, xml) failed: {result}"
            got = parse(result)
            return eq(got, want), f"read({show(text)}, xml) gave {show(got)}, expected {show(want)} (5.3.2)"

        from_python.add(f'write(read({OPERANDS}, "application/xml"), "application/json", {{writeAttributes: true, indent: false}})', text, check)

    # Round trip: a value read back from what Lina wrote is the element tree
    # under the reader's mapping, and writing it again gives the same bytes.
    rt = Kind("roundtrip-xml", header)
    for _ in range(COUNT):
        el = unique_attrs(gen_el())
        expr, operands = root_expr(el)
        escape_cr = R.random() < 0.5

        def check(ok, result, el=el, operands=operands, expr=expr, escape_cr=escape_cr):
            what = f"{show(expr)} with {show(operands)}, escapeCR={escape_cr}"
            if not ok:
                return False, f"{what} failed: {result}"
            w1, back, w2 = get(result, "w1"), parse(get(result, "back")), get(result, "w2")
            want = lina_read_xml(el, escape_cr)
            if not eq(back, want):
                return False, f"{what} wrote {show(w1)}, which reads back as {show(back)}, expected {show(want)}"
            return w2 == get(result, "w3"), f"{what} is not a fixed point: {show(w2)} then {show(get(result, 'w3'))}"

        props = f'{{escapeCR: {str(escape_cr).lower()}}}'
        rt.add(f'do {{ var w1 = write({expr}, "application/xml", {props}) var w2 = write(read(w1, "application/xml"), "application/xml", {props}) --- '
               f'{{w1: w1, back: write(read(w1, "application/xml"), "application/json", {{writeAttributes: true, indent: false}}), w2: w2, '
               f'w3: write(read(w2, "application/xml"), "application/xml", {props})}} }}', operands, check)

    for kind in (to_python, *writers.values(), from_python, rt):
        kind.run()


# YAML (5.5) -----------------------------------------------------------------

# 5.5.3: the characters the YAML writer escapes (tab and line feed excepted).
def yaml_escaped(c):
    o = ord(c)
    return (o < 0x20 and c not in "\t\n") or 0x7F <= o <= 0x9F or o in (0x2028, 0x2029, 0xFEFF, 0xFFFE, 0xFFFF)


def strings_of(v):
    if isinstance(v, str):
        yield v
    elif isinstance(v, Obj):
        for k, x in v:
            yield k
            yield from strings_of(x)
    elif isinstance(v, list):
        for x in v:
            yield from strings_of(x)


def skip_nulls(v, mode):
    """`skipNullOn` (5.2.1, 5.5.1): arrays drops null items, objects null entries."""
    arrays = mode in ("arrays", "everywhere")
    objects = mode in ("objects", "everywhere")
    if isinstance(v, Obj):
        return Obj((k, skip_nulls(x, mode)) for k, x in v if not (objects and x is None))
    if isinstance(v, list):
        return [skip_nulls(x, mode) for x in v if not (arrays and x is None)]
    return v


def yaml_kinds():
    roundtrip("roundtrip-yaml", "application/yaml", lambda: gen_json(dupes=False), {})
    roundtrip("roundtrip-yaml-nodeclaration", "application/yaml", lambda: gen_json(dupes=False), {"writeDeclaration": False})

    declaration = Kind("writer-yaml-declaration")
    escapes = Kind("writer-yaml-escapes")
    for _ in range(COUNT):
        v = gen_json(dupes=False)

        def check(ok, result, v=v):
            if not ok:
                return False, f"write({show(v)}, yaml) failed: {result}"
            full, bare = get(result, "full"), get(result, "bare")
            return full == "%YAML 1.2\n---\n" + bare, f"write({show(v)}, yaml) gave {show(full)}, with writeDeclaration=false {show(bare)} (5.5.1)"

        declaration.add(f'{{full: write({OPERANDS}, "application/yaml"), bare: write({OPERANDS}, "application/yaml", {{writeDeclaration: false}})}}', v, check)

        def check_escapes(ok, result, v=v):
            if not ok:
                return False, f"write({show(v)}, yaml) failed: {result}"
            raw = sorted({c for c in result if yaml_escaped(c)})
            if raw:
                return False, f"write({show(v)}, yaml) gave {show(result)}, with {raw!r} unescaped (5.5.3)"
            missing = sorted({c for s in strings_of(v) for c in s if ord(c) > 0x7F and not yaml_escaped(c) and c not in result})
            return not missing, f"write({show(v)}, yaml) gave {show(result)}, with the printable {missing!r} escaped (5.5.3)"

        escapes.add(f'write({OPERANDS}, "application/yaml")', v, check_escapes)
    declaration.run()
    escapes.run()


def yaml_key_kinds():
    """Keys with a line feed: YAML has no block scalar keys, so the writer
    double-quotes them (5.5.3)."""
    kind = Kind("yaml-multiline-key")
    for _ in range(max(5, COUNT // 4)):
        key = gen_string(ASCII, 3) + "\n" + gen_string(ASCII, 3)
        v = Obj([(key, gen_json(depth=3))])

        def check(ok, result, v=v):
            if not ok:
                return False, f"write/read {show(v)} as YAML failed: {result}"
            back = get(result, "back")
            return eq(back, v), f"{show(v)} written as YAML is {show(get(result, 'w'))}, which reads back as {show(back)}"

        kind.add(f'do {{ var w = write({OPERANDS}, "application/yaml") --- {{w: w, back: read(w, "application/yaml")}} }}', v, check)
    kind.run()


def yaml_plain_kinds():
    """A lone `?` or `:` reads as a mapping when plain, and `---` or `...` at
    the start of a line as a document marker, so 5.5.3 quotes them."""
    kind = Kind("yaml-plain-string")
    for _ in range(max(5, COUNT // 4)):
        s = R.choice(YAML_PLAIN)
        v = R.choice([s, [s], Obj([("k", s)]), Obj([(s, s)])])

        def check(ok, result, v=v):
            if not ok:
                return False, f"write/read {show(v)} as YAML failed: {result}"
            back = get(result, "back")
            return eq(back, v), f"{show(v)} written as YAML is {show(get(result, 'w'))}, which reads back as {show(back)}"

        kind.add(f'do {{ var w = write({OPERANDS}, "application/yaml") --- {{w: w, back: try(() -> read(w, "application/yaml")).result}} }}', v, check)
    kind.run()


def skip_null_kinds():
    for mime, kind_name, writer_props in (("application/json", "writer-json-skipnull", {"indent": False}),
                                          ("application/yaml", "writer-yaml-skipnull", {}),
                                          ("application/x-ndjson", "writer-ndjson-skipnull", {})):
        kind = Kind(kind_name)
        for _ in range(COUNT):
            mode = R.choice(["arrays", "objects", "everywhere"])
            v = gen_json(dupes=mime != "application/yaml")
            if mime == "application/x-ndjson":
                v = [gen_json() if R.random() < 0.7 else None for _ in range(R.randint(0, 5))]
            filtered = skip_nulls(v, mode)
            props = dict(writer_props, skipNullOn=mode)

            def check(ok, result, v=v, mode=mode, filtered=filtered, mime=mime):
                if not ok:
                    return False, f"write({show(v)}, {mime}, skipNullOn={mode}) failed: {result}"
                got, want = get(result, "got"), get(result, "want")
                if got != want:
                    return False, f"write({show(v)}, {mime}, skipNullOn={mode}) gave {show(got)}, but writing {show(filtered)} gives {show(want)}"
                # The bytes of the filtered value by 5.2.4 and 5.12.3, without Lina; YAML is
                # read by PyYAML in writer-yaml-skipnull-pyyaml.
                model = {"application/json": lambda: dump(filtered),
                         "application/x-ndjson": lambda: "".join(dump(item) + "\n" for item in filtered)}.get(mime)
                return model is None or got == model(), f"write({show(v)}, {mime}, skipNullOn={mode}) gave {show(got)}, expected {show(model and model())}"

            kind.add(f'{{got: write({OPERANDS}[0], {lina_string(mime)}, {lina_props(props)}), want: write({OPERANDS}[1], {lina_string(mime)}, {lina_props(writer_props)})}}',
                     [v, filtered], check)
        kind.run()


# Lina literals (5.11) -----------------------------------------------------------

REGEX = "/a\\/b[0-9]+/"
TYPED = ["|2020-01-02|", "|2020-01-02T03:04:05Z|", "|2020-01-02T03:04:05+02:00|", "|2020-01-02T03:04:05|",
         "|10:20:30|", "|10:20:30.5+01:00|", "|P1Y2M|", "|PT6H|", "|P3D|", "1 to 5", "(3 to 1)",
         'b64("aGk=")', 'hex("FF00")', REGEX,
         '"x" as String {cdata: true}', '{k @(x: "1"): 2}', '{p#y @(p#z: "q"): 3}', "1.50", "-0", "1e30",
         '"\\$x"', '{"if": 1, "a b": 2, "do": null}']


def gen_typed(depth=0):
    roll = R.random()
    if depth < 3 and roll < 0.35:
        if R.random() < 0.5:
            return "[" + ", ".join(gen_typed(depth + 1) for _ in range(R.randint(0, 3))) + "]"
        return "{" + ", ".join(f"{lina_string(gen_string(maxlen=5))}: {gen_typed(depth + 1)}" for _ in range(R.randint(0, 3))) + "}"
    if roll < 0.75:
        return R.choice(TYPED)
    return lina_string(gen_string())


def lina_kinds():
    roundtrip("roundtrip-lina", "application/lina", lambda: gen_json(), {})
    roundtrip("roundtrip-lina-oneline", "application/lina", lambda: gen_json(), {"indent": ""})

    # 5.11.2: every output reads back to an equal value, for every kind of value.
    typed = Kind("roundtrip-lina-typed", f'ns p {NS}\nimport fromBase64, fromHex from lina::core::Binaries\nvar b64 = (s) -> fromBase64(s)\nvar hex = (s) -> fromHex(s)\n')
    for _ in range(COUNT):
        expr = gen_typed()

        def check(ok, result, expr=expr):
            if not ok:
                return False, f"{expr}: write/read as application/lina failed: {result}"
            w1, w2, same = get(result, "w1"), get(result, "w2"), get(result, "same")
            # 4.4.1: a Regex equals only itself, so a value holding one is never `==`
            # to what is read back; the bytes written again are compared instead.
            if same is not True and REGEX not in expr:
                return False, f"{expr} wrote {show(w1, 400)}, which does not read back as an equal value (5.11.2)"
            return w1 == w2, f"{expr} wrote {show(w1, 300)}, then {show(w2, 300)}"

        typed.add(f'do {{ var v = {expr} var w1 = write(v, "application/lina") --- {{w1: w1, same: read(w1, "application/lina") == v, w2: write(read(w1, "application/lina"), "application/lina")}} }}', None, check)
    typed.run()

    # 5.11.3 reads type names, and 5.11.2 says every output reads back to an equal value.
    types = Kind("roundtrip-lina-type")
    for _ in range(max(3, COUNT // 10)):
        expr = R.choice(["String", "Number", "Boolean", "{t: Date}", "[Object, Array]"])

        def check(ok, result, expr=expr):
            if not ok:
                return False, f"{expr}: write/read as application/lina failed: {result}"
            return get(result, "same") is True, f"{expr} wrote {show(get(result, 'w1'))}, which does not read back as an equal value (5.11.2)"

        types.add(f'do {{ var v = {expr} var w1 = write(v, "application/lina") --- {{w1: w1, same: read(w1, "application/lina") == v}} }}', None, check)
    types.run()


# URL-encoded forms (5.8) ----------------------------------------------------


def form_safe(c):
    return c.isascii() and (c.isalnum() or c in ".-*_")


def form_escape(s, encoding="utf-8"):
    """5.8.3: letters, digits and `.-*_` stay, a space is `+`, the rest %XX."""
    return "".join(c if form_safe(c) else "+" if c == " " else "".join(f"%{b:02X}" for b in c.encode(encoding)) for c in s)


def gen_form():
    form = Obj()
    for _ in range(R.randint(1, 5)):
        key = gen_string(maxlen=6)
        roll = R.random()
        if roll < 0.15 and key != "":
            value = None
        elif roll < 0.3:
            value = [gen_string() for _ in range(R.randint(1, 3))]
        else:
            value = gen_string()
        form.append((key, value))
    return form


def form_pairs(form):
    pairs = []
    for k, v in form:
        for item in (v if isinstance(v, list) else [v]):
            pairs.append((k, item))
    return pairs


def urlencoded_kinds():
    to_python = Kind("urlencoded-to-python")
    writer = Kind("writer-urlencoded")
    for _ in range(COUNT):
        form = gen_form()
        pairs = form_pairs(form)

        def check(ok, result, form=form, pairs=pairs):
            if not ok:
                return False, f"write({show(form)}, urlencoded) failed: {result}"
            got = parse_qsl(result, keep_blank_values=True)
            want = [(k, "" if v is None else v) for k, v in pairs]  # Python has no null: `k` alone is ""
            return got == want, f"write({show(form)}, urlencoded) gave {show(result)}, which Python reads as {got!r:.300}"

        def check_bytes(ok, result, form=form, pairs=pairs):
            if not ok:
                return False, f"write({show(form)}, urlencoded) failed: {result}"
            want = "&".join(form_escape(k) if v is None else form_escape(k) + "=" + form_escape(v) for k, v in pairs)
            return result == want, f"write({show(form)}, urlencoded) gave {show(result)}, expected {show(want)} (5.8.3)"

        to_python.add(f'write({OPERANDS}, "application/x-www-form-urlencoded")', form, check)
        writer.add(f'write({OPERANDS}, "application/x-www-form-urlencoded")', form, check_bytes)

    from_python = Kind("urlencoded-from-python")
    for _ in range(COUNT):
        pairs = [(gen_string(maxlen=6), gen_string()) for _ in range(R.randint(1, 5))]
        text = urlencode(pairs, quote_via=R.choice([quote_plus, quote]))
        want = Obj(pairs)

        def check(ok, result, text=text, want=want):
            if not ok:
                return False, f"read({show(text)}, urlencoded) failed: {result}"
            return eq(result, want), f"read({show(text)}, urlencoded) gave {show(result)}, expected {show(want)}"

        from_python.add(f'read({OPERANDS}, "application/x-www-form-urlencoded")', text, check)

    for kind in (to_python, writer, from_python):
        kind.run()

    def expect(form):  # 5.8.2: an array is read as repeated keys
        return Obj(form_pairs(form))

    roundtrip("roundtrip-urlencoded", "application/x-www-form-urlencoded", gen_form, {}, expect)
    # 5.8.1: `encoding` is the charset behind the escapes, on the reader too.
    for name in ("UTF-16", "UTF-32"):
        roundtrip(f"roundtrip-urlencoded-{name.lower()}", "application/x-www-form-urlencoded", gen_form, {"encoding": name}, expect)


# Java properties (5.9) --------------------------------------------------------


def read_properties(text):
    """A reader of the Java properties format as 5.9.2 describes it."""
    text = text.removeprefix("\ufeff")  # one leading BOM is skipped
    lines = re.split(r"\r\n|\r|\n", text)  # Java line terminators
    result = Obj()
    i = 0
    while i < len(lines):
        line = lines[i].lstrip(" \t\f")
        i += 1
        if not line or line[0] in "#!":
            continue
        # continuation: an odd number of trailing backslashes
        while (len(line) - len(line.rstrip("\\"))) % 2 == 1 and i <= len(lines):
            line = line[:-1] + (lines[i].lstrip(" \t\f") if i < len(lines) else "")
            i += 1
        j = 0
        while j < len(line) and line[j] not in "=: \t\f":
            j += 2 if line[j] == "\\" else 1
        j = min(j, len(line))
        raw_key = line[:j]
        while j < len(line) and line[j] in " \t\f":
            j += 1
        if j < len(line) and line[j] in "=:":
            j += 1
        while j < len(line) and line[j] in " \t\f":
            j += 1
        key, value = unescape_properties(raw_key), unescape_properties(line[j:])
        for index, (k, _) in enumerate(result):
            if k == key:
                result[index] = (key, value)  # the last value, at the first place
                break
        else:
            result.append((key, value))
    return result


def unescape_properties(s):
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c != "\\" or i + 1 == len(s):
            out.append(c)
            i += 1
            continue
        n = s[i + 1]
        if n == "u":
            out.append(chr(int(s[i + 2:i + 6], 16)))
            i += 6
            continue
        out.append({"t": "\t", "n": "\n", "r": "\r", "f": "\f"}.get(n, n))
        i += 2
    # two \u escapes forming a surrogate pair are one character
    return "".join(out).encode("utf-16", "surrogatepass").decode("utf-16")


def gen_properties():
    form = Obj()
    for _ in range(R.randint(1, 5)):
        key = gen_string(maxlen=6)
        if all(k != key for k, _ in form):
            form.append((key, gen_string()))
    return form


def properties_kinds():
    model = Kind("properties-to-model")
    for _ in range(COUNT):
        v = gen_properties()

        def check(ok, result, v=v):
            if not ok:
                return False, f"write({show(v)}, properties) failed: {result}"
            got = read_properties(result)
            return eq(got, v), f"write({show(v)}, properties) gave {show(result)}, which reads by 5.9.2 as {show(got)}"

        model.add(f'write({OPERANDS}, "text/x-java-properties")', v, check)
    model.run()
    roundtrip("roundtrip-properties", "text/x-java-properties", gen_properties, {})


# Plain text (5.6) -------------------------------------------------------------

ENCODINGS = {"UTF-8": "utf-8", "ISO-8859-1": "latin-1", "US-ASCII": "ascii", "UTF-16": "utf-16-be", "UTF-16LE": "utf-16-le",
             "UTF-16BE": "utf-16-be", "windows-1252": "cp1252", "UTF-32": "utf-32-be"}


def encodable_in(python_codec):
    def check(c):
        try:
            c.encode(python_codec)
            return True
        except UnicodeEncodeError:
            return False

    return check


def expected_bytes(text, name):
    data = text.encode(ENCODINGS[name])
    if name == "UTF-16" and text:  # 5.1.6: a big-endian BOM, no bytes for an empty document; no other BOM
        data = ("\ufeff").encode(ENCODINGS[name]) + data
    return data


def text_kinds():
    kind = Kind("text-encoding")
    for _ in range(COUNT):
        name = R.choice(list(ENCODINGS))
        ok_char = encodable_in(ENCODINGS[name])
        s = "".join(c for c in gen_string(maxlen=10) if ok_char(c) and c != "\r")

        def check(ok, result, s=s, name=name):
            if not ok:
                return False, f"write/read {show(s)} as text in {name} failed: {result}"
            data, back, kind_ = get(result, "data"), get(result, "back"), get(result, "type")
            got = base64.b64decode(data) if kind_ == "Binary" else data.encode("utf-8")
            want = expected_bytes(s, name)
            if got != want:
                return False, f"write({show(s)}, text, encoding={name}) gave {got!r:.200}, expected {want!r:.200} (5.1.6)"
            # 5.6.2: the reader drops one leading BOM, the one UTF-16 writes or else
            # a U+FEFF the text starts with.
            want_back = s[1:] if s.startswith("\ufeff") and name != "UTF-16" else s
            return back == want_back, f"write({show(s)}, text, encoding={name}) read back as {show(back)}, expected {show(want_back)}"

        kind.add(f'do {{ var w = write({OPERANDS}, "text/plain", {{encoding: {lina_string(name)}}}) --- '
                 f'{{data: w, type: typeOf(w) as String, back: read(w, "text/plain", {{encoding: {lina_string(name)}}})}} }}', s, check)
    kind.run()

    error = Kind("text-encoding-error")
    for _ in range(max(5, COUNT // 5)):
        name = R.choice(["ISO-8859-1", "US-ASCII", "windows-1252"])
        bad = R.choice([c for c in "\u20ac\u0141\u4e2d\U0001F600\u2028" if not encodable_in(ENCODINGS[name])(c)])
        s = gen_string(ASCII, 4) + bad + gen_string(ASCII, 4)
        mime = R.choice(["text/plain", "application/csv", "application/x-www-form-urlencoded"])
        value = s if mime == "text/plain" else [Obj([("a", s), ("b", "x")])] if mime == "application/csv" else Obj([("a", s)])

        def check(ok, result, s=s, name=name, mime=mime):
            return not ok and "cannot write the character" in str(result), \
                f"write({show(s)}, {mime}, encoding={name}) gave {show(result)}; 5.1.6 says it MUST be an error"

        error.add(f'write({OPERANDS}, {lina_string(mime)}, {{encoding: {lina_string(name)}}})', value, check)
    error.run()


# Output encodings (5.1.6), through `lina run` ------------------------------------


def encoding_kinds():
    scratch = oracle.scratch
    for mime, kind_name in (("application/json", "encoding-json"), ("application/x-ndjson", "encoding-ndjson"),
                            ("application/xml", "encoding-xml"), ("application/yaml", "encoding-yaml"),
                            ("text/x-java-properties", "encoding-properties"), ("application/csv", "encoding-csv"),
                            ("application/x-www-form-urlencoded", "encoding-urlencoded")):
        yaml_checks = []
        for index in range(max(4, COUNT // 4)):
            case_id = f"{kind_name}-{index:04d}"
            name = R.choice(list(ENCODINGS))
            ok_char = encodable_in(ENCODINGS[name])
            lossy = mime in ("application/csv", "application/x-www-form-urlencoded")  # 5.1.6: an error there
            alphabet = ALL_CHARS if not lossy else "".join(c for c in ALL_CHARS if ok_char(c))
            if mime == "application/xml":
                el = gen_el(namespaces=False, ascii_only=True)
                expr, operands = root_expr(el)
                script = f"%lina 0.1\noutput {mime} encoding={lina_string(name)}\n---\n{expr.replace(OPERANDS, 'payload')}\n"
                payload = dump(operands)
            elif mime == "application/csv":
                columns, rows = gen_table(alphabet)
                value = table_value(columns, rows)
                script = f"%lina 0.1\noutput {mime} encoding={lina_string(name)}\n---\npayload\n"
                payload = dump(value)
            elif mime == "application/x-www-form-urlencoded":
                value = Obj((gen_string(alphabet, 6), gen_string(alphabet)) for _ in range(R.randint(1, 4)))
                script = f"%lina 0.1\noutput {mime} encoding={lina_string(name)}\n---\npayload\n"
                payload = dump(value)
            elif mime == "text/x-java-properties":
                value = gen_properties()
                script = f"%lina 0.1\noutput {mime} encoding={lina_string(name)}\n---\npayload\n"
                payload = dump(value)
            else:
                value = gen_json(dupes=mime != "application/yaml")
                if mime == "application/x-ndjson":
                    value = [gen_json() for _ in range(R.randint(1, 4))]
                extra = " indent=false" if mime == "application/json" else ""
                script = f"%lina 0.1\noutput {mime} encoding={lina_string(name)}{',' if extra else ''}{extra}\n---\npayload\n"
                payload = dump(value)
            run = oracle.run(script, [("payload", "payload.json", payload)])
            what = f"{mime} encoding={name} of {show(payload)}"
            if not run.ok:
                oracle.report(case_id, kind_name, False, f"{what} failed: {run.code} {run.message or run.stderr[:200]}")
                continue
            data = run.stdout
            codec = ENCODINGS[name]
            if mime == "application/x-www-form-urlencoded":
                # 5.8.1: the form is ASCII text; `encoding` is the charset behind the escapes,
                # whose UTF-16 is big endian without a BOM.
                want = "&".join(form_escape(k, codec) + "=" + form_escape(v, codec) for k, v in value)
                oracle.report(case_id, kind_name, data == want.encode("ascii"), f"{what} gave {data!r:.300}, expected {show(want)} as ASCII (5.8.1)")
                continue
            bom = "\ufeff".encode(codec) if name == "UTF-16" else b""
            if bom and data and not data.startswith(bom):
                oracle.report(case_id, kind_name, False, f"{what} gave {data[:40]!r}, without the big-endian BOM (5.1.6)")
                continue
            if not bom and name.startswith("UTF") and data.startswith("\ufeff".encode(codec)):
                oracle.report(case_id, kind_name, False, f"{what} gave a BOM (5.1.6: only UTF-16 has one)")
                continue
            try:
                text = data[len(bom):].decode(codec)
            except UnicodeDecodeError as error:
                oracle.report(case_id, kind_name, False, f"{what} is not valid {name}: {error}")
                continue
            if mime == "application/json":
                want = dump(value, encodable=ok_char)
                oracle.report(case_id, kind_name, text == want, f"{what} gave {show(text)}, expected {show(want)} (5.2.4)")
            elif mime == "application/x-ndjson":
                want = "".join(dump(item, encodable=ok_char) + "\n" for item in value)
                oracle.report(case_id, kind_name, text == want, f"{what} gave {show(text)}, expected {show(want)} (5.12.3)")
            elif mime == "application/xml":
                options = {xml_doc(el, True, name, ok_char)}
                oracle.report(case_id, kind_name, text in options, f"{what} gave {show(text, 400)}, expected {show(min(options), 400)} (5.3.4)")
            elif mime == "application/csv":
                want = csv_text(columns, rows)
                oracle.report(case_id, kind_name, text == want, f"{what} gave {show(text)}, expected {show(want)}")
            elif mime == "text/x-java-properties":
                got = read_properties(text)
                bad = [c for c in text if not ok_char(c)]
                oracle.report(case_id, kind_name, eq(got, value) and not bad, f"{what} gave {show(text)}, which reads by 5.9.2 as {show(got)} (5.9.3)")
            else:  # YAML: read back by Lina below, after it was decoded
                yaml_checks.append((case_id, what, text, value))
        if yaml_checks:
            results = batch([(f'read({OPERANDS}, "application/yaml")', dump(text)) for _, _, text, _ in yaml_checks])
            for (case_id, what, text, value), record in zip(yaml_checks, results):
                ok, result = outcome(record)
                passed = ok and eq(result, value)
                oracle.report(case_id, kind_name, passed, f"{what} gave {show(text)}, which reads back as {show(result)}")


# Across formats -------------------------------------------------------------------


def cross_kinds():
    # JSON -> YAML -> JSON, JSON -> Lina -> JSON and YAML -> Lina -> YAML keep
    # the value: each reader keeps what the other writer writes.
    for kind_name, chain, dupes in (("cross-json-yaml", ["application/yaml"], False),
                                    ("cross-json-lina", ["application/lina"], True),
                                    ("cross-json-yaml-lina", ["application/yaml", "application/lina"], False),
                                    ("cross-json-ndjson", ["application/x-ndjson"], True)):
        kind = Kind(kind_name)
        for _ in range(COUNT):
            v = gen_json(dupes=dupes)
            if "application/x-ndjson" in chain:
                v = [gen_json() for _ in range(R.randint(1, 4))]
            text = dump(v, R.random() < 0.5)
            expr = f'read({OPERANDS}, "application/json")'
            for mime in chain:
                expr = f'read(write({expr}, {lina_string(mime)}), {lina_string(mime)})'
            expr = f'write({expr}, "application/json", {{indent: false}})'

            def check(ok, result, text=text, v=v, chain=chain):
                if not ok:
                    return False, f"{show(text)} through {chain} failed: {result}"
                got = parse(result)
                return eq(got, v), f"{show(text)} through {chain} and back to JSON gave {show(result)}"

            kind.add(expr, text, check)
        kind.run()

    # CSV -> JSON -> CSV gives the same bytes.
    kind = Kind("cross-csv-json")
    for _ in range(COUNT):
        columns, rows = gen_table()
        text = csv_text(columns, rows)

        def check(ok, result, text=text):
            if not ok:
                return False, f"{show(text)} through JSON failed: {result}"
            return result == text, f"CSV {show(text)} read, written as JSON, read and written as CSV gave {show(result)}"

        kind.add(f'write(read(write(read({OPERANDS}, "application/csv"), "application/json"), "application/json"), "application/csv")', text, check)
    kind.run()

    # XML -> Lina -> XML gives the same bytes: Lina literals keep attributes and namespaces.
    kind = Kind("cross-xml-lina", f"ns p {NS}\n")
    for _ in range(COUNT):
        el = gen_el()
        expr, operands = root_expr(el)

        def check(ok, result, expr=expr, operands=operands):
            if not ok:
                return False, f"{show(expr)} with {show(operands)}: failed: {result}"
            first, again = get(result, "first"), get(result, "again")
            return first == again, f"XML {show(first)} read, written as Lina, read and written as XML gave {show(again)}"

        kind.add(f'do {{ var x = write(read(write({expr}, "application/xml"), "application/xml"), "application/xml") --- '
                 f'{{first: x, again: write(read(write(read(x, "application/xml"), "application/lina"), "application/lina"), "application/xml")}} }}', operands, check)
    kind.run()


# Streaming (5.1.9, cli.md "Streaming") -------------------------------------------------


def gen_record(i):
    return Obj([("id", Num(str(i))), ("name", gen_string(ASCII + UNICODE, 8)), ("price", Num(gen_number().lstrip("-"))),
                ("ok", R.random() < 0.5), ("note", None if R.random() < 0.3 else gen_string()),
                ("tags", [gen_string(maxlen=4) for _ in range(R.randint(0, 3))])])


def run_streamed(script, file_name, payload):
    """`lina run --stream --trace`: the run, and whether its stats say it streamed."""
    work = oracle.scratch / "streamed"
    work.mkdir(exist_ok=True)
    (work / "script.lina").write_text(script, encoding="utf-8")
    (work / file_name).write_text(payload, encoding="utf-8")
    status, out, err = lina_command(["run", "--stream", "--trace", "-f", "script.lina", "-i", f"payload={file_name}"], work)
    for path in work.iterdir():
        path.unlink()
    work.rmdir()
    run = Run(status, out, "\n".join(line for line in err.splitlines() if not line.startswith('{"event"')))
    route = None
    for line in err.splitlines():
        if line.startswith('{"event":"stats"'):
            route = json.loads(line).get("streamed")
    return run, route


def stream_kinds():
    records = max(500, COUNT * 50)
    rows = [gen_record(i) for i in range(records)]
    json_payload = dump(rows, R.random() < 0.5)
    ndjson_payload = "".join(dump(row) + "\n" for row in rows)
    csv_columns = ["id", "name", "note", "flag"]
    csv_rows = [[str(i), gen_string(), gen_string(), R.choice(["y", "n"])] for i in range(records)]
    csv_payload = csv_text(csv_columns, csv_rows)
    xml_items = "".join(f'<item id="{i}"><name>{xml_text(gen_string(XML_CHARS.replace(chr(13), "")))}</name><v>{R.randint(0, 99)}</v></item>' for i in range(records))
    xml_payload = f"<?xml version='1.0' encoding='UTF-8'?>\n<root><head><item id=\"x\">skip</item></head><items>{xml_items}</items></root>"
    nested_payload = dump(Obj([("meta", Obj([("n", Num(str(records)))])), ("orders", Obj([("items", rows)]))]))

    arrays = "import * from lina::core::Arrays\n"
    scripts = {
        "stream-json": ("payload.json", json_payload, [
            ("output application/json", "payload filter ($.ok) map {id: $.id, name: $.name, p: $.price, i: $$}"),
            ("output application/json indent=false", "payload map (r, i) -> [i, r.tags, r.note]"),
            ("output application/x-ndjson", "payload flatMap $.tags"),
            ("output application/csv", "payload map {id: $.id, name: $.name, note: $.note, ok: $.ok}"),
            ("output application/json", "payload filter (($$ mod 3) == 0)"),
        ]),
        "stream-json-path": ("payload.json", nested_payload, [
            ("output application/json", "payload.orders.items map {id: $.id, p: $.price}"),
        ]),
        "stream-ndjson": ("payload.ndjson", ndjson_payload, [
            ("output application/x-ndjson", "payload filter (!$.ok) map {id: $.id, n: $.name}"),
            ("output application/json", "payload map $.price"),
            ("output application/xml", "{rows: {row: payload map {id: $.id, name: $.name}}}"),
        ]),
        "stream-csv": ("payload.csv", csv_payload, [
            ("output application/csv", 'payload filter ($.flag == "y") map {id: $.id, name: $.name, note: $.note}'),
            ("output application/json", "payload map {i: $$, row: $}"),
            ("output application/x-ndjson", "payload map $.name"),
        ]),
        "stream-xml": ("payload.xml", xml_payload, [
            ("output application/json", "payload.root.*items map $"),
            ("output application/json", "payload.root.items.*item map {id: $.@id, name: $.name}"),
            ("output application/xml", "{out: {item: payload.root.items.*item map {id: $.@id, name: $.name}}}"),
            ("output application/csv", "payload.root.items.*item map {id: $.@id, v: $.v}"),
        ]),
        "stream-reduce": ("payload.json", json_payload, [
            ("output application/json", "sizeOf(payload filter ($.ok))"),
            ("output application/json", "sum(payload map $.price)"),
            ("output application/json", "(payload map $.name) joinBy \"|\""),
            ("output application/json", "payload maxBy $.price"),
            ("output application/json", "isEmpty(payload filter ($.id == -1))"),
            ("output application/json", "(payload filter ($.ok))[0]"),
            ("output application/json", "payload reduce ((item, acc = 0) -> acc + item.price)"),
            (arrays + "output application/json", "payload countBy ($.ok)"),
            (arrays + "output application/json", "sumBy(payload, (x) -> x.id)"),
        ]),
    }
    for kind_name, (file_name, payload, cases) in scripts.items():
        for index, (header, body) in enumerate(cases):
            case_id = f"{kind_name}-{index:04d}"
            script = f"%lina 0.1\n{header}\n---\n{body}\n"
            work = oracle.scratch / f"plan-{kind_name}-{index}"
            work.mkdir(exist_ok=True)
            (work / "script.lina").write_text(script, encoding="utf-8")
            status, out, err = lina_command(["stream-plan", "script.lina", "--json"], work)
            (work / "script.lina").unlink()
            work.rmdir()
            try:
                plan = json.loads(out)
            except ValueError:
                plan = {"streamable": False, "reason": err.strip()[:200]}
            whole = oracle.run(script, [("payload", file_name, payload)])
            streamed, route = run_streamed(script, file_name, payload)
            what = f"`{body}` ({header.splitlines()[-1]}) on {records} records of {file_name}"
            if not plan.get("streamable"):
                oracle.report(case_id, kind_name, False, f"{what}: stream-plan says it does not stream: {plan.get('reason')}")
            elif not whole.ok or not streamed.ok:
                oracle.report(case_id, kind_name, False, f"{what}: run gave {whole.status} {whole.message}, --stream gave {streamed.status} {streamed.message}")
            elif route is not True:
                oracle.report(case_id, kind_name, False, f"{what}: --stream ran the document whole (--trace stats: streamed={route})")
            elif whole.stdout.strip() in (b"null", b"[]", b""):
                oracle.report(case_id, kind_name, False, f"{what}: the oracle's script selects no records ({whole.stdout[:20]!r})")
            else:
                same = whole.stdout == streamed.stdout
                where = next((i for i, (a, b) in enumerate(zip(whole.stdout, streamed.stdout)) if a != b), min(len(whole.stdout), len(streamed.stdout)))
                oracle.report(case_id, kind_name, same, f"{what}: --stream differs from the run at byte {where}: "
                              f"{whole.stdout[max(0, where - 40):where + 40]!r} vs {streamed.stdout[max(0, where - 40):where + 40]!r}")

    # The streamed output also has the value Python computes.
    script = "%lina 0.1\noutput application/json indent=false\n---\npayload filter ($.ok) map {id: $.id, name: $.name, p: $.price, i: $$}\n"
    streamed = oracle.run(script, [("payload", "payload.json", json_payload)], stream=True)
    want = [Obj([("id", r[0][1]), ("name", r[1][1]), ("p", r[2][1]), ("i", Num(str(i)))]) for i, r in enumerate(x for x in rows if get(x, "ok"))]
    got = parse(streamed.stdout.decode("utf-8")) if streamed.ok else None
    oracle.report("stream-value-0000", "stream-value", streamed.ok and eq(got, want),
                  f"payload filter map on {records} records: --stream gave {show(got)}, expected {show(want)}")


# Writer properties of JSON (5.2.1) -----------------------------------------------


class AObj(list):
    """An object whose keys may carry attributes: (key, attrs, value) triples,
    `attrs` a list of (name, value) pairs, possibly empty."""


def gen_attr_tree(depth=0):
    roll = R.random()
    if depth < 3 and roll < 0.45:
        if R.random() < 0.3:
            return [gen_attr_tree(depth + 1) for _ in range(R.randint(0, 3))]
        entries = AObj()
        for _ in range(R.randint(0, 4)):
            key = R.choice(["a", "b", "c", "", "x y", "\xe9"]) if R.random() < 0.6 else gen_string(maxlen=4)
            attrs = []
            if R.random() < 0.6:
                for _ in range(R.randint(0, 3)):
                    name = R.choice(["id", "k", "x", "\xe9t", "a b", "id"])
                    if all(name != n for n, _ in attrs):
                        attrs.append((name, R.choice([gen_string(maxlen=5), Num(gen_number()), None, True])))
            entries.append((key, attrs, gen_attr_tree(depth + 1)))
        return entries
    return gen_json(depth=3)


def attr_tree_expr(v, operands):
    """A Lina expression for an attribute tree; scalars become operands, so
    that numbers keep their text (5.2.3)."""

    def operand(x):
        operands.append(x)
        return f"{OPERANDS}[{len(operands) - 1}]"

    if isinstance(v, AObj):
        parts = []
        for key, attrs, value in v:
            text = lina_string(key)
            if attrs:
                text += " @(" + ", ".join(f"{lina_string(n)}: {operand(x)}" for n, x in attrs) + ")"
            parts.append(f"{text}: {attr_tree_expr(value, operands)}")
        return "{" + ", ".join(parts) + "}"
    if isinstance(v, list):
        return "[" + ", ".join(attr_tree_expr(x, operands) for x in v) + "]"
    return operand(v)


def json_of_attr_tree(v, attributes, grouped):
    """What the JSON writer writes for an attribute tree (5.2.1, 5.2.4): with
    `writeAttributes` a key with attributes holds an object of `"@name"`
    members followed by the value's entries (an object) or `"__text"`; with
    `duplicateKeyAsArray` the values of a repeated key are one array at the
    first key's position, each item written as that key's value would be."""
    if isinstance(v, list) and not isinstance(v, AObj):
        return [json_of_attr_tree(x, attributes, grouped) for x in v]
    if not isinstance(v, AObj):
        return v

    def keyed(attrs, value):
        if attributes and attrs:
            body = Obj(("@" + n, x) for n, x in attrs)
            if isinstance(value, AObj):
                body.extend(json_of_attr_tree(value, attributes, grouped))
            else:
                body.append(("__text", json_of_attr_tree(value, attributes, grouped)))
            return body
        return json_of_attr_tree(value, attributes, grouped)

    out = Obj()
    if not grouped:
        for key, attrs, value in v:
            out.append((key, keyed(attrs, value)))
        return out
    order, groups = [], {}
    for key, attrs, value in v:
        if key not in groups:
            order.append(key)
            groups[key] = []
        groups[key].append(keyed(attrs, value))
    for key in order:
        items = groups[key]
        out.append((key, items if len(items) > 1 else items[0]))
    return out


def plain_tree(v):
    """An ordinary JSON value as an attribute tree without attributes."""
    if isinstance(v, Obj):
        return AObj((k, [], plain_tree(x)) for k, x in v)
    if isinstance(v, list):
        return [plain_tree(x) for x in v]
    return v


def json_property_kinds():
    grouped = Kind("writer-json-duplicatekeyasarray")
    for _ in range(COUNT):
        v = gen_json()
        if R.random() < 0.5:  # repeated keys, often more than two
            v = Obj((R.choice(["a", "b", "a", ""]), gen_json(depth=1)) for _ in range(R.randint(1, 6)))
        want = json_of_attr_tree(plain_tree(v), False, True)

        def check(ok, result, v=v, want=want):
            if not ok:
                return False, f"write({show(v)}, json, duplicateKeyAsArray=true) failed: {result}"
            got = parse(result)
            return eq(got, want), f"write({show(v)}, json, duplicateKeyAsArray=true) gave {show(result)}, expected {show(want)} (5.2.1)"

        grouped.add(f'write({OPERANDS}, "application/json", {{duplicateKeyAsArray: true, indent: false}})', v, check)

    attributes = Kind("writer-json-writeattributes")
    for _ in range(COUNT):
        tree = AObj([("r", [], gen_attr_tree(1))]) if R.random() < 0.3 else gen_attr_tree()
        dka = R.random() < 0.4
        operands = []
        expr = attr_tree_expr(tree, operands)
        want = json_of_attr_tree(tree, True, dka)

        def check(ok, result, expr=expr, operands=operands, want=want, dka=dka):
            what = f"write({show(expr)} with {show(operands)}, json, writeAttributes=true, duplicateKeyAsArray={dka})"
            if not ok:
                return False, f"{what} failed: {result}"
            got = parse(result)
            return eq(got, want), f"{what} gave {show(result)}, expected {show(want)} (5.2.1)"

        attributes.add(f'write({expr}, "application/json", {{writeAttributes: true, duplicateKeyAsArray: {str(dka).lower()}, indent: false}})',
                       operands, check)
    grouped.run()
    attributes.run()


# Writer properties of XML (5.3.1, 5.3.3) --------------------------------------------

XSI = "http://www.w3.org/2001/XMLSchema-instance"
DEFAULT_NS = "urn:x-d"
# Characters XML 1.0 does not allow (5.3.4): C0 controls but tab and line
# breaks, U+FFFE and U+FFFF.
XML_FORBIDDEN = "\x00\x01\x08\x0b\x0c\x1b\x1f\ufffe\uffff"


class XE:
    """An entry of an XML value: key, whether in namespace NS, attributes
    [(name, in NS, value or None)] and value: None, a string, an XObj or a
    list of items (None, strings or XObj)."""

    def __init__(self, key, ns, attrs, value):
        self.key, self.ns, self.attrs, self.value = key, ns, attrs, value


class XObj(list):
    """An object of XE entries."""


def gen_xml_value(depth, arrays=True, alphabet=XML_CHARS):
    roll = R.random()
    if depth < 3 and roll < 0.35:
        return XObj(gen_xml_entry(depth + 1, arrays, alphabet) for _ in range(R.randint(0, 3)))
    if arrays and depth < 3 and roll < 0.5:
        return [R.choice([None, "", gen_string(alphabet), None]) if R.random() < 0.7 else gen_xml_value(depth + 1, False, alphabet)
                for _ in range(R.randint(0, 3))]
    return R.choice([None, None, "", gen_string(alphabet)])


def gen_xml_entry(depth, arrays=True, alphabet=XML_CHARS):
    ns = R.random() < 0.15
    name = (R.choice("abcxyz") + "".join(R.choice("abc019_") for _ in range(R.randint(0, 3))) + "0") if ns else gen_name()
    attrs = []
    for _ in range(R.choice([0, 0, 1, 2])):
        attr_ns = R.random() < 0.15
        attr = (R.choice("abcxyz") + "0") if attr_ns else gen_name()
        if all((a, n) != (attr, attr_ns) for a, n, _ in attrs):
            attrs.append((attr, attr_ns, None if R.random() < 0.3 else gen_string(XML_CHARS)))
    value = gen_xml_value(depth, arrays, alphabet)
    if isinstance(value, list) and any(isinstance(x, list) for x in value):
        value = None
    return XE(name, ns, attrs, value)


def gen_xml_root(arrays=True, alphabet=XML_CHARS):
    return XE(gen_name(), False, [], XObj(gen_xml_entry(1, arrays, alphabet) for _ in range(R.randint(1, 4))))


def xml_value_expr(entry, operands):
    def operand(s):
        operands.append(s)
        return f"{OPERANDS}[{len(operands) - 1}]"

    def value(v):
        if v is None:
            return "null"
        if isinstance(v, str):
            return operand(v)
        if isinstance(v, XObj):
            return "{" + ", ".join(entry_expr(e) for e in v) + "}"
        return "[" + ", ".join(value(x) for x in v) + "]"

    def entry_expr(e):
        key = f"p#{e.key}" if e.ns else lina_string(e.key)
        if e.attrs:
            key += " @(" + ", ".join(f"{('p#' + a) if n else lina_string(a)}: {'null' if x is None else operand(x)}" for a, n, x in e.attrs) + ")"
        return f"{key}: {value(e.value)}"

    return "{" + entry_expr(entry) + "}"


def etree_model(e):
    """An ElementTree element as (tag, {attributes}, content): content a list
    of children, the text, or None when empty."""
    children = list(e)
    return (e.tag, dict(e.attrib), [etree_model(c) for c in children] if children else (e.text or None))


def xml_value_model(entry, nil=False, skip_elements=False, skip_attributes=False, default_ns=None, text=lambda s: s):
    """The elements ElementTree reads from what Lina writes for `entry`
    (5.3.3): a list, since an array writes one element per item.

    - `writeNilOnNull`: a null value or array item gets `xsi:nil="true"`;
      `""`, `{}` and `[]` are empty elements without it.
    - `skipNullOn`: "attributes" drops null attributes (written `"null"`
      otherwise); "elements" drops null elements, array items included,
      unless they keep attributes to write.
    - `defaultNamespace`: keys without namespace are in it; attributes
      without namespace stay without (a default namespace never applies to
      an unprefixed attribute, XML Namespaces §6.2).
    - `[]` is one empty element, which `skipNullOn` keeps.
    - `text(s)` gives the text written for a string (`onInvalidChar`); a
      pair (text, attributes) adds attributes."""

    def tag(e):
        return f"{{{NS}}}{e.key}" if e.ns else f"{{{default_ns}}}{e.key}" if default_ns else e.key

    def attributes(e):
        out = {}
        for a, n, v in e.attrs:
            if v is None and skip_attributes:
                continue
            name = f"{{{NS}}}{a}" if n else a
            out[name] = "null" if v is None else v
        return out

    def element(e, v, empty_array=False):
        attrs = attributes(e)
        if v is None:
            if skip_elements and not attrs and not empty_array:
                return []
            if nil and not empty_array:
                attrs[f"{{{XSI}}}nil"] = "true"
            return [(tag(e), attrs, None)]
        if isinstance(v, str):
            written = text(v)
            if isinstance(written, tuple):
                written, extra = written
                attrs.update(extra)
            return [(tag(e), attrs, written or None)]
        children = [m for child in v for m in xml_value_model(child, nil, skip_elements, skip_attributes, default_ns, text)]
        return [(tag(e), attrs, children or None)]

    if isinstance(entry.value, list) and not isinstance(entry.value, XObj):
        if not entry.value:
            return element(entry, None, empty_array=True)
        return [m for item in entry.value for m in element(entry, item)]
    return element(entry, entry.value)


def xml_property_kinds():
    header = f"ns p {NS}\n"

    def etree_kind(name, props, model, alphabet=XML_CHARS, arrays=True, fails=None):
        kind = Kind(name, header)
        for _ in range(COUNT):
            root = gen_xml_root(arrays, alphabet)
            case_props = dict(props(), indent=R.random() < 0.7)
            operands = []
            expr = xml_value_expr(root, operands)

            def check(ok, result, root=root, case_props=case_props, operands=operands, expr=expr):
                what = f"write({show(expr, 300)} with {show(operands)}, xml, {case_props})"
                failure = fails(root, case_props) if fails else None
                if failure:
                    return not ok and failure in str(result), f"{what} gave {show(result)}, expected an error saying {failure!r} (5.3.1)"
                if not ok:
                    return False, f"{what} failed: {result}"
                got = [etree_model(ET.fromstring(result.encode("utf-8")))]
                want = model(root, case_props)
                return got == want, f"{what} gave {show(result, 400)}, which ElementTree reads as {got!r:.400}, expected {want!r:.400}"

            kind.add(f"write({expr}, \"application/xml\", {lina_props(case_props)})", operands, check)
        kind.run()

    etree_kind("writer-xml-writenilonnull", lambda: {"writeNilOnNull": R.random() < 0.7},
               lambda root, p: xml_value_model(root, nil=p["writeNilOnNull"]))
    etree_kind("writer-xml-skipnullon", lambda: {"skipNullOn": R.choice(["elements", "attributes", "everywhere"]), "writeNilOnNull": R.random() < 0.3},
               lambda root, p: xml_value_model(root, nil=p["writeNilOnNull"], skip_elements=p["skipNullOn"] in ("elements", "everywhere"),
                                               skip_attributes=p["skipNullOn"] in ("attributes", "everywhere")))
    etree_kind("writer-xml-defaultnamespace", lambda: {"defaultNamespace": DEFAULT_NS},
               lambda root, p: xml_value_model(root, default_ns=DEFAULT_NS))

    def invalid_text(mode):
        def text(s):
            if not any(c in XML_FORBIDDEN for c in s):
                return s
            if mode == "ignore":
                return "".join(c for c in s if c not in XML_FORBIDDEN)
            # 5.3.1: base64 of the text's UTF-8 bytes, typed as for a Binary (5.3.3).
            return base64.b64encode(s.encode("utf-8")).decode("ascii"), {f"{{{XSI}}}type": "xsd:base64Binary"}
        return text

    def invalid_fails(root, p):
        strings = []

        def walk(e):
            strings.extend(("attr", x) for _, _, x in e.attrs if x is not None)
            values = e.value if isinstance(e.value, list) and not isinstance(e.value, XObj) else [e.value]
            for v in values:
                if isinstance(v, str):
                    strings.append(("text", v))
                elif isinstance(v, XObj):
                    for child in v:
                        walk(child)

        walk(root)
        bad = [(where, s) for where, s in strings if any(c in XML_FORBIDDEN for c in s)]
        # Attribute values have no way around such a character; text has under "ignore" and "base64".
        if any(where == "attr" for where, _ in bad) or (bad and p["onInvalidChar"] == "error"):
            return "not allowed in XML"
        return None

    etree_kind("writer-xml-oninvalidchar", lambda: {"onInvalidChar": R.choice(["error", "ignore", "base64"])},
               lambda root, p: xml_value_model(root, text=invalid_text(p["onInvalidChar"])),
               alphabet=XML_CHARS + XML_FORBIDDEN * 2, fails=invalid_fails)

    # The declaration and inline close, as bytes (5.3.4).
    for name, props in (("writer-xml-declaration", lambda: {"writeDeclaration": R.random() < 0.6, "doubleQuoteInDeclaration": R.random() < 0.5}),
                        ("writer-xml-inlinecloseon", lambda: {"inlineCloseOn": R.choice(["empty", "none"])})):
        kind = Kind(name)
        for _ in range(COUNT):
            el = gen_el(namespaces=False)
            expr, operands = root_expr(el)
            case_props = dict(props(), indent=R.random() < 0.7)

            def check(ok, result, el=el, case_props=case_props, operands=operands, expr=expr):
                what = f"write({show(expr)} with {show(operands)}, xml, {case_props})"
                if not ok:
                    return False, f"{what} failed: {result}"
                quote = '"' if case_props.get("doubleQuoteInDeclaration") else "'"
                declaration = None if case_props.get("writeDeclaration") is False else quote
                want = xml_doc(el, case_props["indent"], declaration=declaration, inline_close=case_props.get("inlineCloseOn", "empty") == "empty")
                return result == want, f"{what} gave {show(result, 400)}, expected {show(want, 400)} (5.3.1, 5.3.4)"

            kind.add(f'write({expr}, "application/xml", {lina_props(case_props)})', operands, check)
        kind.run()


# XML reader limits and encodings (5.3.1, 5.3.2) -----------------------------------------


def xml_char_refs(s):
    """Replaces character references, as XML does in an entity's value when
    it is declared (XML 1.0 §4.5)."""
    return re.sub(r"&#x([0-9a-fA-F]+);", lambda m: chr(int(m[1], 16)), s)


def gen_entities():
    """Entities e0, e1, … whose values hold text, character references and
    references to earlier entities; and a document using them."""
    names, values = [], {}
    for i in range(R.randint(1, 5)):
        parts = []
        for _ in range(R.randint(0, 4)):
            roll = R.random()
            if roll < 0.4 and names:
                parts.append(f"&{R.choice(names)};")
            elif roll < 0.55:
                parts.append(R.choice(["&#x41;", "&#xe9;", "&#x20ac;", "&#x1F600;"]))
            else:
                parts.append(gen_string("abcxyz \xe9\u4e2d", 6))
        name = f"e{i}"
        names.append(name)
        values[name] = "".join(parts)
    return names, values


def entity_stats(text, values):
    """(expansions, bytes added, expanded text) of `text`: every entity
    reference counts once, nested ones included, and adds the UTF-8 bytes
    of its replacement text (5.3.1 `maxEntityCount`, `maxEntitySize`).
    `&amp;` and the other predefined entities are characters, not counted."""
    count, size, out = 0, 0, []
    for piece in re.split(r"(&e\d+;)", text):
        if re.fullmatch(r"&e\d+;", piece):
            replacement = xml_char_refs(values[piece[1:-1]])
            inner = entity_stats(replacement, values)
            count += 1 + inner[0]
            size += len(replacement.encode("utf-8")) + inner[1]
            out.append(inner[2])
        else:
            out.append(piece.replace("&amp;", "&").replace("&lt;", "<"))
    return count, size, "".join(out)


def xml_reader_kinds():
    for kind_name, prop, error in (("xml-reader-maxentitycount", "maxEntityCount", "maxEntityCount"),
                                   ("xml-reader-maxentitysize", "maxEntitySize", "maxEntitySize")):
        kind = Kind(kind_name)
        for _ in range(COUNT):
            names, values = gen_entities()
            body = "x" + "".join(R.choice([f"&{R.choice(names)};", "&amp;", "y", "&#x42;"]) for _ in range(R.randint(1, 5)))
            attr = "".join(R.choice([f"&{R.choice(names)};", "&lt;", "z"]) for _ in range(R.randint(0, 3)))
            dtd = "".join(f'<!ENTITY {n} "{values[n]}">' for n in names)
            doc = f"<!DOCTYPE r [{dtd}]><r" + (f' a="{attr}"' if attr else "") + f">{body}</r>"
            count_a, size_a, text_a = entity_stats(attr, values)
            count_b, size_b, text_b = entity_stats(body.replace("&#x42;", "B"), values)
            used = (count_a + count_b) if prop == "maxEntityCount" else (size_a + size_b)
            limit = R.choice([used, used, used - 1, used + 1, -1, R.randint(0, max(1, used * 2))])
            # 5.3.1: a negative limit means unlimited.
            fits = limit < 0 or used <= limit
            want = Obj([("r", Obj([("@a", text_a), ("__text", text_b)]) if attr else text_b)])

            def check(ok, result, doc=doc, limit=limit, used=used, fits=fits, want=want, prop=prop, error=error):
                what = f"read({show(doc, 400)}, xml, supportDtd=true, {prop}={limit}) (uses {used})"
                if not fits:
                    return not ok and error in str(result), f"{what} gave {show(result)}, expected an error naming `{error}` (5.3.2)"
                if not ok:
                    return False, f"{what} failed: {result}"
                got = parse(result)
                return eq(got, want), f"{what} gave {show(got)}, expected {show(want)}"

            kind.add(f'write(read({OPERANDS}, "application/xml", {{supportDtd: true, {prop}: {limit}}}), "application/json", {{writeAttributes: true, indent: false}})',
                     doc, check)
        kind.run()

    kind = Kind("xml-reader-maxattributesize")
    for _ in range(COUNT):
        raw_values = [gen_string("ab \xe9\u4e2d\U0001F600&<", 12) for _ in range(R.randint(1, 3))]
        values = []
        for s in raw_values:  # written with escapes and character references
            out = []
            for c in s:
                out.append({"&": "&amp;", "<": "&lt;"}.get(c, c) if R.random() < 0.7 else f"&#x{ord(c):x};")
            values.append("".join(out))
        doc = "<r " + " ".join(f'a{i}="{v}"' for i, v in enumerate(values)) + "/>"
        longest = max(len(s.encode("utf-16-le")) // 2 for s in raw_values)  # 5.3.1: UTF-16 units of the value
        limit = R.choice([longest, longest, longest - 1, longest + 1, -1, R.randint(0, longest + 2)])
        fits = limit < 0 or longest <= limit
        want = Obj([("r", Obj([(f"@a{i}", s) for i, s in enumerate(raw_values)] + [("__text", None)]))])

        def check(ok, result, doc=doc, limit=limit, longest=longest, fits=fits, want=want):
            what = f"read({show(doc)}, xml, maxAttributeSize={limit}) (longest value {longest} UTF-16 units)"
            if not fits:
                return not ok and "maxAttributeSize" in str(result), f"{what} gave {show(result)}, expected an error naming `maxAttributeSize` (5.3.2)"
            if not ok:
                return False, f"{what} failed: {result}"
            got = parse(result)
            return eq(got, want), f"{what} gave {show(got)}, expected {show(want)}"

        kind.add(f'write(read({OPERANDS}, "application/xml", {{maxAttributeSize: {limit}}}), "application/json", {{writeAttributes: true, indent: false}})',
                 doc, check)
    kind.run()

    # 5.3.2: the declared encoding decodes the document; a name that is not a
    # letter followed by letters, digits, `.`, `_` and `-` is an error, and so
    # is an unknown one (5.1.6).
    known = {"UTF-8": "utf-8", "utf-8": "utf-8", "ISO-8859-1": "latin-1", "latin1": "latin-1", "windows-1252": "cp1252",
             "US-ASCII": "ascii", "iso-8859-15": "iso8859-15"}
    malformed = ["1UTF-8", "UTF@8", "-latin1", "_utf8", ".x", "utf8!", "\xe9t\xe9", "U+8", "utf/8", "", "utf:8"]
    unknown = ["x-no-such-charset", "UTF-9", "latin99"]
    kind = Kind("xml-reader-encoding", "import fromBase64 from lina::core::Binaries\n")
    for _ in range(COUNT):
        roll = R.random()
        name = R.choice(list(known)) if roll < 0.6 else R.choice(malformed) if roll < 0.85 else R.choice(unknown)
        codec = known.get(name, "utf-8")
        text = "".join(c for c in gen_string("abc xyz\xe9\xff\u20ac\u0141\u4e2d", 10) if encodable_in(codec)(c)) or "t"
        quote = R.choice("'\"")
        doc = f"<?xml version='1.0' encoding={quote}{name}{quote}?><r>{text}</r>"
        data = doc.encode(codec, errors="replace") if name in known else doc.encode("utf-8")
        fits = name in known

        def check(ok, result, doc=doc, fits=fits, text=text, name=name):
            what = f"read({show(doc)} encoded in {name!r}, xml)"
            if not fits:
                return not ok, f"{what} gave {show(result)}, expected an error (5.3.2: the encoding name {name!r} is malformed or unknown)"
            if not ok:
                return False, f"{what} failed: {result}"
            want = Obj([("r", text if text.strip(" ") else None)])  # 5.3.2: blank text is null
            return eq(result, want), f"{what} gave {show(result)}, expected {show(want)}"

        kind.add(f'read(fromBase64({OPERANDS}), "application/xml")', base64.b64encode(data).decode("ascii"), check)
    kind.run()


# CSV reader and writer properties (5.4.1, 5.4.2) ------------------------------------------

PHYSICAL_LINE = re.compile(r"[^\r\n]*(?:\r\n|\r|\n)|[^\r\n]+$")


class CsvUnclosed(Exception):
    """5.4.2: the input ends inside a quoted field."""


def csv_records(lines, sep=","):
    """Records from physical lines by the rules of 5.4.2, lazily, with the
    lines each one consumed: a record ends at a line break outside quotes;
    characters up to U+0020 before an opening quote are dropped; a quoted
    field keeps separators and line breaks, `""` is one quote, and text after
    the closing quote is kept; the end of the input inside quotes raises
    CsvUnclosed. An empty line is a record of one empty field. Each record
    comes with the lines it consumed and whether it has a quoted field."""
    text, i = "".join(lines), 0

    def until_break(k):
        while k < len(text) and text[k] not in sep + "\r\n":
            k += 1
        return k

    while i < len(text):
        start, fields, quotes = i, [], False
        while True:
            j = i
            while j < len(text) and ord(text[j]) <= 0x20 and text[j] not in sep + "\r\n":
                j += 1
            if j < len(text) and text[j] == '"':
                j, quoted, quotes = j + 1, [], True
                while True:
                    if j >= len(text):
                        raise CsvUnclosed()
                    if text[j] == '"' and text[j + 1:j + 2] == '"':
                        quoted.append('"')
                        j += 2
                    elif text[j] == '"':
                        j += 1
                        break
                    else:
                        quoted.append(text[j])
                        j += 1
                i = until_break(j)
                fields.append("".join(quoted) + text[j:i])
            else:
                j = until_break(i)
                fields.append(text[i:j])
                i = j
            if i < len(text) and text[i] == sep:
                i += 1
                continue
            i += 2 if text[i:i + 2] == "\r\n" else 1 if i < len(text) else 0
            break
        yield fields, len(PHYSICAL_LINE.findall(text[start:i])), quotes


def blank_record(fields, quoted):
    """5.4.1 `ignoreEmptyLine`: a line made only of characters up to U+0020;
    a quoted field, `""` too, makes it a record."""
    return not quoted and len(fields) == 1 and all(ord(c) <= 0x20 for c in fields[0])


def csv_objects(header, rows):
    out = []
    width = len(header) if header is not None else None
    for row in rows:
        if width is None:
            width = len(row)
        names = header if header is not None else []
        out.append(Obj((names[i] if i < len(names) else f"column_{i}", row[i] if i < len(row) else "") for i in range(max(width, len(row)))))
    return out


def csv_read_model(text, header=True, header_line=0, body_start=0, ignore_empty=True):
    """What 5.4.1 and 5.4.2 say the reader gives: physical lines count from 1
    before CSV parsing, a quoted line break and an ignored record included;
    `headerLineNumber=n` skips n - 1 lines, and records start on line
    `bodyStartLineNumber=m`, or right after the header when that ends later.
    Values below 1 change nothing, fractions truncate. CsvUnclosed when the
    input ends inside a quoted field."""
    lines = PHYSICAL_LINE.findall(text)
    n, m = int(header_line), int(body_start)
    position = max(n - 1, 0)
    names = None
    try:
        if header:
            for fields, used, quoted in csv_records(lines[position:]):
                position += used
                if ignore_empty and blank_record(fields, quoted):
                    continue
                names = fields
                break
        position = max(position, m - 1)
        rows = [fields for fields, _, quoted in csv_records(lines[position:]) if not (ignore_empty and blank_record(fields, quoted))]
    except CsvUnclosed:
        return CsvUnclosed
    if header and names is None:
        return []
    return csv_objects(names if header else None, rows)


def gen_csv_line(junk=False):
    if junk:
        return R.choice(["", " ", "\t", "junk", '"unclosed', 'a,"b', "x,y,z", "#comment", '""', ' "q"'])
    fields = []
    for _ in range(R.randint(1, 4)):
        s = gen_string("abcxyz019 ,\"\n\xe9", 5)
        if any(c in s for c in ',"\n') or (s and ord(s[0]) <= 0x20) or R.random() < 0.1:
            s = '"' + s.replace('"', '""') + '"'
        fields.append(s)
    return ",".join(fields)


def csv_property_kinds():
    for kind_name, focus in (("csv-reader-headerlinenumber", "header"), ("csv-reader-bodystartlinenumber", "body"),
                             ("csv-reader-ignoreemptyline", "empty")):
        kind = Kind(kind_name)
        for _ in range(COUNT):
            parts = [gen_csv_line(junk=R.random() < 0.4) for _ in range(R.randint(0, 3))]
            parts += [gen_csv_line() for _ in range(R.randint(1, 6))]
            if focus == "empty" or R.random() < 0.3:
                for _ in range(R.randint(1, 3)):
                    parts.insert(R.randint(0, len(parts)), R.choice(["", " ", "\t", "  \t", '""', '" "']))
            end = R.choice(["\n", "\r\n", "\r"])
            text = end.join(p.replace("\n", end) for p in parts) + R.choice(["", end])
            props = {"header": R.random() < 0.8}
            if focus == "header" or R.random() < 0.3:
                props["headerLineNumber"] = R.choice([-1, 0, 1, 2, 3, 4, 2.7])
            if focus == "body" or R.random() < 0.3:
                props["bodyStartLineNumber"] = R.choice([0, 1, 2, 3, 4, 5, 3.5])
            if focus == "empty" or R.random() < 0.3:
                props["ignoreEmptyLine"] = R.random() < 0.5
            want = csv_read_model(text, props["header"], props.get("headerLineNumber", 0), props.get("bodyStartLineNumber", 0),
                                  props.get("ignoreEmptyLine", True))

            def check(ok, result, text=text, props=props, want=want):
                what = f"read({show(text)}, csv, {props})"
                if want is CsvUnclosed:
                    return not ok and "is not closed" in str(result), f"{what} gave {show(result)}, expected an error: the input ends inside a quoted field (5.4.2)"
                if not ok:
                    return False, f"{what} failed: {result}"
                return eq(result, want), f"{what} gave {show(result)}, expected {show(want)} (5.4.1, 5.4.2)"

            kind.add(f'read({OPERANDS}, "application/csv", {lina_props(props)})', text, check)
        kind.run()

    # 5.4.1 `encoding`: the input is decoded in it; a byte order mark wins
    # (5.1.6: any under UTF-8, a UTF-16 one under UTF-16; elsewhere it is data).
    codecs = {"UTF-8": "utf-8", "ISO-8859-1": "latin-1", "windows-1252": "cp1252", "UTF-16LE": "utf-16-le", "UTF-16BE": "utf-16-be",
              "UTF-16": "utf-16-be", "US-ASCII": "ascii"}
    boms = {"utf-8": b"\xef\xbb\xbf", "utf-16-le": b"\xff\xfe", "utf-16-be": b"\xfe\xff", "utf-32-le": b"\xff\xfe\x00\x00", "utf-32-be": b"\x00\x00\xfe\xff"}
    kind = Kind("csv-reader-encoding", "import fromBase64 from lina::core::Binaries\n")
    for _ in range(COUNT):
        name = R.choice(list(codecs))
        codec = codecs[name]
        fitting = list(boms) if name == "UTF-8" else ["utf-16-le", "utf-16-be"] if name.startswith("UTF-16") else []
        bom_codec = R.choice(fitting) if fitting and R.random() < 0.3 else None
        actual = bom_codec or codec
        alphabet = "".join(c for c in "abcxyz019 ,;\"\n\xe9\xff\u20ac\u0141\u4e2d\U0001F600" if encodable_in(actual)(c) and encodable_in("utf-8")(c))
        columns, rows = gen_table(alphabet)
        text = csv_text(columns, rows).lstrip("\ufeff")
        data = (boms[bom_codec] if bom_codec else b"") + text.encode(actual)
        bad = not bom_codec and name in ("UTF-8", "US-ASCII") and R.random() < 0.15
        if bad:
            data += b"\xff"  # not valid in the encoding: an error (5.1.6)
        want = table_value(columns, rows)

        def check(ok, result, name=name, bom_codec=bom_codec, data=data, want=want, bad=bad):
            what = f"read({data[:60]!r}, csv, encoding={name}) (BOM of {bom_codec})"
            if bad:
                return not ok and "not valid" in str(result), f"{what} gave {show(result)}, expected an error for the invalid bytes (5.4.2)"
            if not ok:
                return False, f"{what} failed: {result}"
            return eq(result, want), f"{what} gave {show(result)}, expected {show(want)} (5.4.2)"

        kind.add(f'read(fromBase64({OPERANDS}), "application/csv", {{encoding: {lina_string(name)}}})', base64.b64encode(data).decode("ascii"), check)
    kind.run()

    kind = Kind("csv-reader-rejectduplicateheaders")
    for _ in range(COUNT):
        columns = [R.choice(["id", "name", "", "x", "\xe9"]) for _ in range(R.randint(1, 5))]
        rows = [[gen_string("abc019", 3) for _ in columns] for _ in range(R.randint(0, 3))]
        text = csv_text(columns, rows)
        header = R.random() < 0.85
        duplicate = None
        if header:
            for j, name in enumerate(columns):
                if name in columns[:j]:
                    duplicate = f"the header `{name}` appears in both column {columns.index(name) + 1} and column {j + 1}"
                    break
        want = table_value(columns, rows) if header else csv_objects(None, [columns] + rows)

        def check(ok, result, text=text, duplicate=duplicate, want=want, header=header):
            what = f"read({show(text)}, csv, rejectDuplicateHeaders=true, header={header})"
            if duplicate:
                return not ok and duplicate in str(result), f"{what} gave {show(result)}, expected the error {duplicate!r} (5.4.1)"
            if not ok:
                return False, f"{what} failed: {result}"
            return eq(result, want), f"{what} gave {show(result)}, expected {show(want)}"

        # Keeps the empty lines a single empty column writes as records.
        kind.add(f'read({OPERANDS}, "application/csv", {{rejectDuplicateHeaders: true, header: {str(header).lower()}, ignoreEmptyLine: false}})', text, check)
    kind.run()

    kind = Kind("csv-reader-maxfilledfields")
    for _ in range(COUNT):
        width = R.randint(1, 6)
        columns = [f"c{i}" for i in range(width)]
        rows = [["v" + str(j) for j in range(R.randint(1, width + 1))] for _ in range(R.randint(1, 6))]
        filled = sum(max(0, width - len(row)) for row in rows)
        limit = R.choice([filled, filled, filled - 1, filled + 1, 0, -1, -2, 1.5])
        valid = limit == -1 or (isinstance(limit, int) and limit >= 0)
        fits = limit == -1 or (valid and filled <= limit)
        text = "".join(",".join(r) + "\n" for r in [columns] + rows)
        want = csv_objects(columns, rows)

        def check(ok, result, text=text, limit=limit, filled=filled, fits=fits, valid=valid, want=want):
            what = f"read({show(text)}, csv, maxFilledFields={limit}) (fills {filled})"
            if not valid:
                return not ok and "maxFilledFields" in str(result), f"{what} gave {show(result)}, expected an error: not a whole number of at least 0 or -1 (5.4.1)"
            if not fits:
                return not ok and "maxFilledFields" in str(result), f"{what} gave {show(result)}, expected an error naming `maxFilledFields` (5.4.2)"
            if not ok:
                return False, f"{what} failed: {result}"
            return eq(result, want), f"{what} gave {show(result)}, expected {show(want)}"

        kind.add(f'read({OPERANDS}, "application/csv", {{maxFilledFields: {limit}}})', text, check)
    kind.run()

    kind = Kind("writer-csv-neutralizeformulas")
    formulas = "=+-@\t\r"
    for _ in range(COUNT):
        columns, _ = gen_table()
        columns = [(R.choice(formulas) + c if R.random() < 0.3 else c) for c in columns]
        if len(set(columns)) < len(columns):
            continue
        records = []
        for _ in range(R.randint(1, 4)):
            row = []
            for _ in columns:
                roll = R.random()
                row.append(R.choice(formulas) + gen_string(maxlen=4) if roll < 0.35 else Num(R.choice(["-5", "12", "-0.5", "3"])) if roll < 0.5
                           else R.random() < 0.5 if roll < 0.6 else None if roll < 0.7 else gen_string())
            records.append(row)
        value = [Obj(zip(columns, row)) for row in records]

        def text_of(x):  # 5.4.1: only String values and header names are neutralized
            if isinstance(x, str):
                return "'" + x if x[:1] and x[0] in formulas else x
            return "" if x is None else x.text if isinstance(x, Num) else "true" if x is True else "false"

        def check(ok, result, columns=columns, records=records, value=value):
            if not ok:
                return False, f"write({show(value)}, csv, neutralizeFormulas=true) failed: {result}"
            want = csv_text([text_of(c) for c in columns], [[text_of(x) for x in row] for row in records])
            return result == want, f"write({show(value)}, csv, neutralizeFormulas=true) gave {show(result)}, expected {show(want)} (5.4.1)"

        kind.add(f'write({OPERANDS}, "application/csv", {{neutralizeFormulas: true}})', value, check)
    kind.run()


# YAML: what an outside parser reads (5.5.3) and alias limits (5.5.1) -------------------

try:
    import yaml as pyyaml
except ImportError:
    pyyaml = None

YAML_INT = re.compile(r"[-+]?[0-9]+")
YAML_FLOAT = re.compile(r"[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?")


def yaml_plain(text):
    """An untagged plain scalar under 5.5.2 (YAML 1.2's core schema with
    booleans in any case), not PyYAML's YAML 1.1 rules."""
    if text in ("", "~", "null", "Null", "NULL"):
        return None
    if text.lower() in ("true", "false"):
        return text.lower() == "true"
    if YAML_INT.fullmatch(text) or YAML_FLOAT.fullmatch(text):
        return Num(text)
    if re.fullmatch(r"0x[0-9a-fA-F]+", text):
        return Num(str(int(text[2:], 16)))
    if re.fullmatch(r"0o[0-7]+", text):
        return Num(str(int(text[2:], 8)))
    if re.fullmatch(r"[-+]?\.(inf|Inf|INF)|\.(nan|NaN|NAN)", text):
        raise ValueError(f"5.5.2: {text} is an error")
    return text


def from_yaml_node(node):
    if isinstance(node, pyyaml.ScalarNode):
        return yaml_plain(node.value) if node.style is None and node.tag == "tag:yaml.org,2002:str" else node.value
    if isinstance(node, pyyaml.SequenceNode):
        return [from_yaml_node(item) for item in node.value]
    out = Obj()
    for key, value in node.value:
        if not isinstance(key, pyyaml.ScalarNode):
            raise ValueError("a collection as a key")
        out.append((key.value, from_yaml_node(value)))
    return out


def read_pyyaml(text):
    """The value PyYAML's parser reads from `text`, typed by 5.5.2: PyYAML
    parses (quoting, escapes, block scalars, indentation), and plain scalars
    are resolved here."""
    node = pyyaml.compose(text, Loader=pyyaml.BaseLoader)
    return None if node is None else from_yaml_node(node)


def yaml_pyyaml_kinds():
    if pyyaml is None:
        oracle.log("formats: skipping yaml-to-pyyaml and writer-yaml-skipnull-pyyaml: PyYAML is not installed (pip install pyyaml)")
        return
    kind = Kind("yaml-to-pyyaml")
    for _ in range(COUNT):
        roll = R.random()
        if roll < 0.1:
            v = Obj([(gen_string(ASCII, 3) + "\n" + gen_string(ASCII, 3), gen_json(dupes=False))])
        elif roll < 0.2:
            s = R.choice(YAML_PLAIN)
            v = R.choice([s, [s], Obj([("k", s)]), Obj([(s, s)])])
        elif roll < 0.25:
            v = Obj([("k" * R.choice([1020, 1024, 1025, 1100]), gen_json(dupes=False))])
        else:
            v = gen_json(dupes=False)
        props = {"writeDeclaration": R.random() < 0.7}

        def check(ok, result, v=v, props=props):
            if not ok:
                return False, f"write({show(v)}, yaml, {props}) failed: {result}"
            try:
                got = read_pyyaml(result)
            except Exception as error:
                return False, f"write({show(v)}, yaml, {props}) gave {show(result)}, which PyYAML cannot read: {str(error)[:200]}"
            return eq(got, v), f"write({show(v)}, yaml, {props}) gave {show(result)}, which PyYAML reads as {show(got)} (5.5.3)"

        kind.add(f'write({OPERANDS}, "application/yaml", {lina_props(props)})', v, check)
    kind.run()

    kind = Kind("writer-yaml-skipnull-pyyaml")
    for _ in range(COUNT):
        mode = R.choice(["arrays", "objects", "everywhere"])
        v = gen_json(dupes=False)
        filtered = skip_nulls(v, mode)

        def check(ok, result, v=v, mode=mode, filtered=filtered):
            if not ok:
                return False, f"write({show(v)}, yaml, skipNullOn={mode}) failed: {result}"
            got = read_pyyaml(result)
            return eq(got, filtered), f"write({show(v)}, yaml, skipNullOn={mode}) gave {show(result)}, which PyYAML reads as {show(got)}, expected {show(filtered)}"

        kind.add(f'write({OPERANDS}, "application/yaml", {{skipNullOn: {lina_string(mode)}}})', v, check)
    kind.run()


def gen_yaml_anchors():
    """A YAML document of anchored flow collections and aliases, its value
    and the nodes its aliases add (5.5.2): each alias adds the nodes of the
    anchored value, its own aliases expanded, itself included; a mapping's
    keys are nodes too."""
    anchors = {}  # name -> (value, weight)
    lines, total = [], 0

    def node(depth):
        nonlocal total
        roll = R.random()
        if anchors and roll < 0.35:
            name = R.choice(list(anchors))
            total += anchors[name][1]
            return f"*{name}", anchors[name][0], anchors[name][1]
        if depth < 2 and roll < 0.6:
            items = [node(depth + 1) for _ in range(R.randint(0, 3))]
            return "[" + ", ".join(t for t, _, _ in items) + "]", [v for _, v, _ in items], 1 + sum(w for _, _, w in items)
        if depth < 2 and roll < 0.75:
            items = [node(depth + 1) for _ in range(R.randint(0, 3))]
            return ("{" + ", ".join(f"k{i}: {t}" for i, (t, _, _) in enumerate(items)) + "}",
                    Obj((f"k{i}", v) for i, (_, v, _) in enumerate(items)), 1 + sum(1 + w for _, _, w in items))
        s = R.choice(["x", "y", "1", "abc"])
        return s, Num(s) if s == "1" else s, 1

    value = Obj()
    for i in range(R.randint(1, 6)):
        text, v, weight = node(0)
        name = f"a{i}"
        if R.random() < 0.8 and not text.startswith("*"):  # an alias takes no anchor
            text = f"&{name} {text}"
            anchors[name] = (v, weight)
        lines.append(f"n{i}: {text}")
        value.append((f"n{i}", v))
    return "\n".join(lines) + "\n", value, total


def yaml_reader_kinds():
    kind = Kind("yaml-reader-maxentitycount")
    for _ in range(COUNT):
        text, value, total = gen_yaml_anchors()
        limit = R.choice([total, total, total - 1, total + 1, -1, -2, 0, 1.5, R.randint(0, max(1, total * 2))])
        valid = limit == -1 or (isinstance(limit, int) and limit >= 0)
        fits = limit == -1 or (valid and total <= limit)

        def check(ok, result, text=text, limit=limit, total=total, fits=fits, valid=valid, value=value):
            what = f"read({show(text)}, yaml, maxEntityCount={limit}) (aliases add {total} nodes)"
            if not valid:
                return not ok, f"{what} gave {show(result)}, expected an error: other values below 0 and fractions are errors (5.5.1)"
            if not fits:
                return not ok and "maxEntityCount" in str(result), f"{what} gave {show(result)}, expected an error naming `maxEntityCount` (5.5.2)"
            if not ok:
                return False, f"{what} failed: {result}"
            return eq(result, value), f"{what} gave {show(result)}, expected {show(value)}"

        kind.add(f'read({OPERANDS}, "application/yaml", {{maxEntityCount: {limit}}})', text, check)
    kind.run()


# Lina literal writer properties (5.11.1) ------------------------------------------------

LINA_KEYS = ["a", "b", "name", "x1", "k_2", "Zed", "", "a b", "1x", "\xe9", "x-y", "$k", 'q"', "a.b"]
LINA_NUMBERS = ["0", "7", "-3", "12.5", "-0.25", "1000", "0.5"]
LINA_TEXT = "abc XYZ09_-.,:;!?#'\"\\$\n\t\r\xe9\u4e2d\U0001F600"


def gen_lina_value(depth=0):
    """A value whose Lina literal 5.11.2 fixes byte for byte: canonical
    numbers, keys that are plainly identifiers or plainly not, strings
    without characters whose escape the section leaves open."""
    roll = R.random()
    if depth < 3 and roll < 0.35:
        if R.random() < 0.5:
            return [gen_lina_value(depth + 1) for _ in range(R.randint(0, 4))]
        return Obj((R.choice(LINA_KEYS), gen_lina_value(depth + 1)) for _ in range(R.randint(0, 4)))
    if roll < 0.6:
        return gen_string(LINA_TEXT, 6, words=["", "if", "null", "$(x)", "a\nb"])
    if roll < 0.8:
        return Num(R.choice(LINA_NUMBERS))
    return R.choice([True, False, None])


def lina_literal(v, indent="  ", level=0, limit=None):
    """`v` as 5.11.2 writes it: members on their own lines indented by
    `indent` per level, `,` ending each line but the last; with `indent=""`
    one line with `, ` between members. Keys are bare when they are ASCII
    identifiers starting with a letter (none of LINA_KEYS is a reserved
    word). `limit` is maxCollectionSize."""
    if v is None:
        return "null"
    if v is True or v is False:
        return str(v).lower()
    if isinstance(v, Num):
        return v.text
    if isinstance(v, str):
        escapes = {'"': '\\"', "\\": "\\\\", "$": "\\$", "\n": "\\n", "\t": "\\t", "\r": "\\r"}
        return '"' + "".join(escapes.get(c, c) for c in v) + '"'
    if isinstance(v, range):
        if limit is None or len(v) <= limit:
            return f"{v[0]} to {v[-1]}"
        v = [Num(str(i)) for i in v[:limit]]
    if isinstance(v, Obj):
        members = [(k if re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", k) else lina_literal(k)) + ": " + lina_literal(x, indent, level + 1, limit)
                   for k, x in v[:limit]]
        open_, close = "{", "}"
    else:
        members = [lina_literal(x, indent, level + 1, limit) for x in v[:limit]]
        open_, close = "[", "]"
    if not members:
        return open_ + close
    if not indent:
        return open_ + ", ".join(members) + close
    pad = "\n" + indent * (level + 1)
    return open_ + pad + ("," + pad).join(members) + "\n" + indent * level + close


def lina_expr_with_meta(v, operands, meta):
    """A Lina expression for `v`, with metadata attached to some values."""

    def operand(x):
        operands.append(x)
        return f"{OPERANDS}[{len(operands) - 1}]"

    if isinstance(v, Obj):
        text = "{" + ", ".join(f"{lina_string(k)}: {lina_expr_with_meta(x, operands, meta)}" for k, x in v) + "}"
    elif isinstance(v, list):
        text = "[" + ", ".join(lina_expr_with_meta(x, operands, meta) for x in v) + "]"
    else:
        text = operand(v)
    if meta and v is not None and not isinstance(v, bool) and R.random() < 0.4:
        text = f"({text} <~ {{k: {operand(gen_string(ASCII, 3))}, cdata: true}})"
    return text


def lina_property_kinds():
    kind = Kind("writer-lina-indent")
    for _ in range(COUNT):
        v = gen_lina_value()
        indent = R.choice(["", "", " ", "  ", "\t", "    ", " \t", "x", "--", "\n", "\u3000"])

        def check(ok, result, v=v, indent=indent):
            what = f"write({show(v)}, lina, indent={indent!r})"
            if indent.strip(" \t"):
                # An indent other than spaces and tabs would not read back (5.11.2), so it is an error.
                return not ok and "indent" in str(result), f"{what} gave {show(result)}, expected an error: the indent must be spaces and tabs (5.11.1)"
            if not ok:
                return False, f"{what} failed: {result}"
            want = lina_literal(v, indent)
            return result == want, f"{what} gave {show(result)}, expected {show(want)} (5.11.2)"

        kind.add(f'write({OPERANDS}, "application/lina", {{indent: {lina_string(indent)}}})', v, check)
    kind.run()

    kind = Kind("writer-lina-ignoreschema")
    for _ in range(COUNT):
        v = gen_lina_value()
        operands = []
        expr = lina_expr_with_meta(v, operands, True)
        indent = R.choice(["", "  "])

        def check(ok, result, v=v, expr=expr, operands=operands, indent=indent):
            what = f"write({show(expr)} with {show(operands)}, lina, ignoreSchema=true, indent={indent!r})"
            if not ok:
                return False, f"{what} failed: {result}"
            want = lina_literal(v, indent)
            return result == want, f"{what} gave {show(result)}, expected {show(want)} (5.11.1: no metadata)"

        kind.add(f'write({expr}, "application/lina", {{ignoreSchema: true, indent: {lina_string(indent)}}})', operands, check)
    kind.run()

    kind = Kind("writer-lina-maxcollectionsize")
    for _ in range(COUNT):
        v = gen_lina_value()
        operands = []
        expr = lina_expr_with_meta(v, operands, False)
        ranges = []
        if R.random() < 0.4:
            start, stop = R.randint(-3, 3), R.randint(-3, 6)
            ranges = [range(start, stop + 1) if stop >= start else range(start, stop - 1, -1)]
            expr = f"[{expr}, ({start} to {stop})]"
            v = [v, ranges[0]]
        size = R.choice([-1, -5, 0, 1, 2, 3, 2.5])
        limit = None if size < 0 else int(size)
        indent = R.choice(["", "  "])

        def check(ok, result, v=v, expr=expr, operands=operands, size=size, limit=limit, indent=indent):
            what = f"write({show(expr)} with {show(operands)}, lina, maxCollectionSize={size}, indent={indent!r})"
            if not ok:
                return False, f"{what} failed: {result}"
            want = lina_literal(v, indent, limit=limit)
            return result == want, f"{what} gave {show(result)}, expected {show(want)} (5.11.1)"

        kind.add(f'write({expr}, "application/lina", {{maxCollectionSize: {size}, indent: {lina_string(indent)}}})', operands, check)
    kind.run()


# ---------------------------------------------------------------------------


def main():
    for section in (json_kinds, json_property_kinds, ndjson_kinds, csv_kinds, csv_property_kinds, xml_kinds, xml_property_kinds,
                    xml_reader_kinds, yaml_kinds, yaml_key_kinds, yaml_plain_kinds, yaml_pyyaml_kinds, yaml_reader_kinds, skip_null_kinds,
                    lina_kinds, lina_property_kinds, urlencoded_kinds, properties_kinds, text_kinds, encoding_kinds, cross_kinds, stream_kinds):
        oracle.log(f"formats: {section.__name__}")
        section()


main()
