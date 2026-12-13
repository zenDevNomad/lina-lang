"""Shared parts of the `binary-formats` oracle: the value model, running
batches of `read`/`write` calls with resource files, and comparing what Lina
gives with what the oracle computed.

The model of a Lina value here: None, bool, Decimal (a Number), str, bytes
(a Binary), `T(kind, text)` for temporal values (`T("Date", "2024-01-31")`),
`F32`/`F64` for numbers that come from IEEE floats, lists, and `Obj`, a list
of (key, value) pairs, so that key order and repeated keys survive.
"""

import base64
import json
import shutil
import struct
import subprocess
import sys
from decimal import Decimal
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import ENV, Oracle, Run  # noqa: E402

oracle = Oracle(default_count=40, description="Lina's binary formats against encoders and decoders written from the format specifications")
R = oracle.random
COUNT = oracle.count


# Values -------------------------------------------------------------------------


class Obj(list):
    """An object: (key, value) pairs in order, repeated keys kept."""


class T:
    """A temporal value: its Lina type and its text as Lina writes it."""

    __slots__ = ("kind", "text")

    def __init__(self, kind, text):
        self.kind = kind
        self.text = text

    def __repr__(self):
        return f"|{self.text}|"


class F32:
    """A Number read from an IEEE single: any decimal that rounds to it."""

    __slots__ = ("value",)

    def __init__(self, value):
        self.value = value


class F64(F32):
    """A Number read from an IEEE double."""


class Err:
    """An expected error: the message must contain `fragment`."""

    __slots__ = ("fragment",)

    def __init__(self, fragment=""):
        self.fragment = fragment


def fraction(digits):
    """`.123` for the digits of a fraction, trailing zeros dropped, as Lina writes temporals."""
    digits = digits.rstrip("0")
    return "." + digits if digits else ""


# Lina's answers come back as JSON in which every scalar is tagged with its type
# by `tag` below: {"t": "Date", "v": "2024-01-31"}. Arrays and objects stay.
TAG = """import Binaries from "lina::core::Binaries"
var kind = (v) -> if (v is Null) "Null" else if (v is Boolean) "Boolean" else if (v is Number) "Number" else if (v is String) "String" else if (v is Binary) "Binary" else if (v is Date) "Date" else if (v is LocalDateTime) "LocalDateTime" else if (v is DateTime) "DateTime" else if (v is LocalTime) "LocalTime" else if (v is Time) "Time" else if (v is Period) "Period" else "Other"
var tag = (v) -> if (v is Array) (v map (x) -> tag(x)) else if (v is Object) (v mapObject (x, k) -> {(k): tag(x)}) else if (v is Binary) {t: "Binary", v: Binaries::toBase64(v)} else {t: kind(v), v: v}
"""


def parse(text):
    return json.loads(text, object_pairs_hook=Obj, parse_float=Decimal, parse_int=Decimal)


def get(obj, key, default=None):
    for k, v in obj:
        if k == key:
            return v
    return default


def untag(v):
    """The model of a tagged value."""
    if isinstance(v, list) and not isinstance(v, Obj):
        return [untag(x) for x in v]
    if isinstance(v, Obj):
        keys = [k for k, _ in v]
        # A tagged scalar: an object's values are tagged objects, never strings.
        if keys == ["t", "v"] and isinstance(v[0][1], str):
            kind, value = v[0][1], v[1][1]
            if kind in ("Null", "Boolean", "Number", "String"):
                return value
            if kind == "Binary":
                return base64.b64decode(value)
            return T(kind, value)
        return Obj((k, untag(x)) for k, x in v)
    return v


def eq(want, got):
    """Whether Lina's value `got` (a model) is the expected `want`."""
    if isinstance(want, F32):
        if isinstance(got, F32):
            return got.value == want.value
        if isinstance(got, bool) or not isinstance(got, (int, Decimal)):
            return False
        if type(want) is F64:
            return float(got) == want.value
        return struct.unpack("<f", struct.pack("<f", float(got)))[0] == want.value
    if isinstance(want, bool) or isinstance(got, bool):
        return type(want) is type(got) and want == got
    if isinstance(want, (int, Decimal)) and isinstance(got, F32):
        return Decimal(got.value) == want  # a union's double branch took a whole number
    if isinstance(want, (int, Decimal)):
        return isinstance(got, (int, Decimal)) and not isinstance(got, bool) and Decimal(want) == got
    if isinstance(want, T):
        return isinstance(got, T) and want.kind == got.kind and want.text == got.text
    if isinstance(want, Obj):
        return (isinstance(got, Obj) and len(want) == len(got)
                and all(kw == kg and eq(vw, vg) for (kw, vw), (kg, vg) in zip(want, got)))
    if isinstance(want, list):
        return (isinstance(got, list) and not isinstance(got, Obj) and len(want) == len(got)
                and all(eq(x, y) for x, y in zip(want, got)))
    return type(want) is type(got) and want == got


def diff(want, got, path="$"):
    """Where `got` first differs from `want`, as text, or ""."""
    if isinstance(want, Obj) and isinstance(got, Obj):
        wk, gk = [k for k, _ in want], [k for k, _ in got]
        if wk != gk:
            return f"at {path} the keys are {show(gk, 120)}, expected {show(wk, 120)}"
        for (k, w), (_, g) in zip(want, got):
            found = diff(w, g, f"{path}.{k}")
            if found:
                return found
        return ""
    if isinstance(want, list) and isinstance(got, list) and not isinstance(want, Obj) and not isinstance(got, Obj):
        if len(want) != len(got):
            return f"at {path} {len(got)} items, expected {len(want)}"
        for i, (w, g) in enumerate(zip(want, got)):
            found = diff(w, g, f"{path}[{i}]")
            if found:
                return found
        return ""
    return "" if eq(want, got) else f"at {path} {show(got, 120)}, expected {show(want, 120)}"


def show(v, limit=300):
    def plain(x):
        if isinstance(x, Obj):
            if len({k for k, _ in x}) == len(x):
                return {k: plain(y) for k, y in x}
            return [[k, plain(y)] for k, y in x]
        if isinstance(x, list):
            return [plain(y) for y in x]
        if isinstance(x, bytes):
            return "0x" + x.hex()
        if isinstance(x, (T, Decimal)):
            return repr(x) if isinstance(x, T) else str(x)
        if isinstance(x, F32):
            return f"{type(x).__name__}({x.value!r})"
        if isinstance(x, Err):
            return f"error containing {x.fragment!r}"
        return x
    text = json.dumps(plain(v), ensure_ascii=True, default=str)
    return text if len(text) <= limit else text[:limit - 3] + "..."


# Lina source for model values ----------------------------------------------------


def lina_string(s):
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


def lina(v):
    """A Lina expression for the model value `v`."""
    if v is None:
        return "null"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, (int, Decimal)):
        text = str(v) if isinstance(v, int) else format(v, "f")
        return f"({text})" if text.startswith("-") else text
    if isinstance(v, str):
        return lina_string(v)
    if isinstance(v, bytes):
        return f'Binaries::fromBase64("{base64.b64encode(v).decode()}")'
    if isinstance(v, T):
        return f"|{v.text}|"
    if isinstance(v, Obj):
        return "{" + ", ".join(f"{lina_string(k)}: {lina(x)}" for k, x in v) + "}"
    if isinstance(v, list):
        return "[" + ", ".join(lina(x) for x in v) + "]"
    raise TypeError(type(v))


def props(p):
    def value(x):
        return "true" if x is True else "false" if x is False else lina_string(x) if isinstance(x, str) else str(x)
    return "{" + ", ".join(f"{k}: {value(x)}" for k, x in p.items()) + "}"


# Running Lina -------------------------------------------------------------------

_runs = 0


def run(script, files=None, inputs=(), args=(), timeout=300):
    """Runs `script` in a fresh directory holding `files` ({name: bytes}),
    with the directory as module root and classpath (`--path .`)."""
    global _runs
    _runs += 1
    work = oracle.scratch / f"bin-{_runs}"
    work.mkdir()
    (work / "script.lina").write_text(script, encoding="utf-8")
    for name, content in (files or {}).items():
        (work / name).write_bytes(content.encode("utf-8") if isinstance(content, str) else content)
    command = ["nice", "-n", "15", oracle.lina, "run", "-f", "script.lina", "--path", ".", *args]
    for name, file_name in inputs:
        command += ["-i", f"{name}={file_name}"]
    try:
        done = subprocess.run(command, cwd=work, env=ENV, capture_output=True, timeout=timeout)
        result = Run(done.returncode, done.stdout, done.stderr.decode("utf-8", "replace"))
    except subprocess.TimeoutExpired:
        result = Run(None, b"", "timed out")
    shutil.rmtree(work)
    return result


class Kind:
    """The cases of one kind: Lina expressions run in batches, each inside `try`.

    `add(expr, check, files)` adds a case: `expr` is a Lina expression,
    `files` the resources it needs ({name: bytes}), and `check(ok, value)`
    gets (True, the model of the value) or (False, the error message) and
    returns (passed, detail)."""

    def __init__(self, kind, size=150):
        self.kind = kind
        self.size = size
        self.cases = []

    def add(self, expr, check, files=None):
        self.cases.append((expr, check, files or {}))

    def run(self):
        records = []
        for start in range(0, len(self.cases), self.size):
            records += self._batch(self.cases[start:start + self.size])
        for index, ((expr, check, _), record) in enumerate(zip(self.cases, records)):
            if get(record, "success") is True:
                ok, value = True, untag(get(record, "result"))
            else:
                error = get(record, "error")
                ok, value = False, (f"{get(error, 'kind')}: {get(error, 'message')}" if isinstance(error, Obj) else str(get(record, "crash")))
            try:
                passed, detail = check(ok, value)
            except Exception as error:  # an unexpected shape of Lina's answer
                passed, detail = False, f"cannot check {show(value)}: {error!r}"
            oracle.report(f"{self.kind}-{index:04d}", self.kind, passed, detail)

    def _batch(self, cases):
        files = {}
        for _, _, f in cases:
            files.update(f)
        body = ",\n".join(f"  try(() -> tag({expr}))" for expr, _, _ in cases)
        script = '%lina 0.1\nimport { try } from "lina::Runtime"\n' + TAG + "output application/json\n---\n[\n" + body + "\n]\n"
        result = run(script, files)
        if result.ok:
            try:
                values = parse(result.stdout.decode("utf-8"))
                if isinstance(values, list) and len(values) == len(cases):
                    return values
            except ValueError:
                pass
        if len(cases) == 1:
            what = "crash" if result.crashed else "error"
            message = result.stderr.strip()[:400] if result.crashed else f"{result.code or 'compile'}: {result.message or result.stderr.strip()[:400]}"
            if what == "error":
                return [Obj([("success", False), ("error", Obj([("kind", result.code or "compile"), ("message", message)]))])]
            return [Obj([("success", False), ("crash", message)])]
        middle = len(cases) // 2
        return self._batch(cases[:middle]) + self._batch(cases[middle:])


def expect_value(what, want):
    """A check that Lina gives `want`, or fails when `want` is an Err."""

    def check(ok, got):
        if isinstance(want, Err):
            if ok:
                return False, f"{what} gave {show(got)}, expected an error containing {want.fragment!r}"
            return want.fragment in got, f"{what} failed with {got!r}, expected an error containing {want.fragment!r}"
        if not ok:
            return False, f"{what} failed: {got}"
        return eq(want, got), f"{what} gave {show(got)}, expected {show(want)}; {diff(want, got)}"

    return check


def b64(data):
    return base64.b64encode(data).decode()


def read_expr(data, mime, p):
    """`read` of the bytes `data` in `mime` with properties `p`."""
    return f'read(Binaries::fromBase64("{b64(data)}"), {lina_string(mime)}, {props(p)})'


def written(check_bytes):
    """A check for `toBase64(write(...))`: `check_bytes(data)` gives (passed, detail)."""

    def check(ok, got):
        if not ok:
            return check_bytes(Err(got))
        return check_bytes(base64.b64decode(got))

    return check
