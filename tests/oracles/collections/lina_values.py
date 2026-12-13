"""Lina values in Python for the collections oracle, and a batch runner
that passes them to Lina, and reads them back, in Lina's own literal syntax
(`application/lina`, formats.md#formats.lina).

JSON cannot carry what this oracle tests: dates, and objects with repeated
keys read back in order. So operands are written as an `application/lina`
input and the results are written with `output application/lina`, which
keeps both (formats.md#formats.lina.writer: "every output MUST read back to
an equal value").

Values:
    None, bool, Decimal, str      Null, Boolean, Number, String
    Key (a str)                   a Key, which equals a String of its name
    list                          Array
    Obj                           Object: a list of (key, value) pairs,
                                  repeated keys kept in order
    Tmp                           Date, DateTime, LocalDateTime, ...
    TypeName                      a Type value, such as `Number`
    LRange                        a Range, `1 to 3`
"""

import re
from datetime import datetime, timezone
from decimal import Decimal


class Key(str):
    """A Key value (dynamic.md#dyn.values.keys): written and compared as
    the String of its name, but `typeOf` gives Key."""


class Obj:
    __slots__ = ("items",)

    def __init__(self, items=()):
        self.items = [(Key(key), value) for key, value in items]

    def __repr__(self):
        return "{" + ", ".join(f"{key}: {value!r}" for key, value in self.items) + "}"


class Tmp:
    """A temporal value, kept as its literal text."""

    __slots__ = ("text", "kind", "instant")

    def __init__(self, text):
        self.text = text
        if re.fullmatch(r"\d{4}-\d\d-\d\d", text):
            self.kind = "Date"
            # dynamic.md#dyn.ordering: a Date counts as its start of day in UTC.
            self.instant = datetime.fromisoformat(text + "T00:00:00+00:00")
        elif re.fullmatch(r"\d{4}-\d\d-\d\dT[\d:.]+(Z|[+-]\d\d:\d\d)", text):
            self.kind = "DateTime"
            self.instant = datetime.fromisoformat(text.replace("Z", "+00:00"))
        elif re.fullmatch(r"\d{4}-\d\d-\d\dT[\d:.]+", text):
            self.kind = "LocalDateTime"
            self.instant = datetime.fromisoformat(text).replace(tzinfo=timezone.utc)
        else:
            self.kind = "Temporal"
            self.instant = None

    def __repr__(self):
        return f"|{self.text}|"


class TypeName:
    __slots__ = ("name",)

    def __init__(self, name):
        self.name = name

    def __repr__(self):
        return self.name


class LRange:
    __slots__ = ("start", "end")

    def __init__(self, start, end):
        self.start, self.end = start, end

    def __repr__(self):
        return f"{self.start} to {self.end}"


def type_name(value):
    """The name `typeOf` gives (dynamic.md#dyn.values)."""
    if value is None:
        return "Null"
    if isinstance(value, bool):
        return "Boolean"
    if isinstance(value, Decimal):
        return "Number"
    if isinstance(value, Key):
        return "Key"
    if isinstance(value, str):
        return "String"
    if isinstance(value, list):
        return "Array"
    if isinstance(value, Obj):
        return "Object"
    if isinstance(value, Tmp):
        return value.kind
    if isinstance(value, TypeName):
        return "Type"
    if isinstance(value, LRange):
        return "Range"
    raise TypeError(repr(value))


# Writing ------------------------------------------------------------------


def write(value):
    """`value` in Lina literal syntax."""
    if value is None:
        return "null"
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, Decimal):
        return str(value)
    if isinstance(value, str):
        return quote(value)
    if isinstance(value, list):
        return "[" + ", ".join(write(item) for item in value) + "]"
    if isinstance(value, Obj):
        return "{" + ", ".join(f"{quote(key)}: {write(item)}" for key, item in value.items) + "}"
    if isinstance(value, Tmp):
        return f"|{value.text}|"
    raise TypeError(repr(value))


def quote(text):
    out = []
    for c in text:
        if c in '"\\$':
            out.append("\\" + c)
        elif c == "\n":
            out.append("\\n")
        elif ord(c) < 0x20:
            out.append(f"\\u{ord(c):04x}")
        else:
            out.append(c)
    return '"' + "".join(out) + '"'


def render(value):
    """`value` in Lina syntax, for a failure's detail."""
    if isinstance(value, TypeName):
        return value.name
    if isinstance(value, LRange):
        return f"{render(value.start)} to {render(value.end)}"
    if isinstance(value, list):
        return "[" + ", ".join(render(item) for item in value) + "]"
    if isinstance(value, Obj):
        return "{" + ", ".join(f"{quote(key)}: {render(item)}" for key, item in value.items) + "}"
    if value is None or isinstance(value, (bool, Decimal, str, Tmp)):
        return write(value)
    return repr(value)


def show(value, limit=240):
    text = render(value)
    return text if len(text) <= limit else text[:limit - 3] + "..."


# Reading ------------------------------------------------------------------

TOKEN = re.compile(r"""
    (?P<ws>\s+|//[^\n]*)
  | (?P<string>"(?:[^"\\]|\\.)*")
  | (?P<temporal>\|[^|\n]*\|)
  | (?P<number>-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)
  | (?P<word>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<punct>[{}\[\]():,<>@#~-])
""", re.VERBOSE)
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "0": "\0"}


def unquote(token):
    body, out, i = token[1:-1], [], 0
    while i < len(body):
        c = body[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        e = body[i + 1]
        if e == "u" and body[i + 2:i + 3] == "{":
            end = body.index("}", i)
            out.append(chr(int(body[i + 3:end], 16)))
            i = end + 1
        elif e == "u":
            out.append(chr(int(body[i + 2:i + 6], 16)))
            i += 6
        else:
            out.append(ESCAPES.get(e, e))
            i += 2
    return "".join(out)


class Reader:
    def __init__(self, text):
        self.tokens = []
        position = 0
        while position < len(text):
            match = TOKEN.match(text, position)
            if not match:
                raise ValueError(f"cannot read Lina output at {position}: {text[position:position + 40]!r}")
            position = match.end()
            if match.lastgroup != "ws":
                self.tokens.append((match.lastgroup, match.group()))
        self.at = 0

    def peek(self):
        return self.tokens[self.at] if self.at < len(self.tokens) else (None, None)

    def take(self, expected=None):
        token = self.peek()
        if expected is not None and token[1] != expected:
            raise ValueError(f"expected {expected!r}, got {token!r}")
        self.at += 1
        return token

    def value(self):
        value = self.primary()
        while True:
            kind, text = self.peek()
            if kind == "word" and text == "as":
                self.take()
                self.take()  # the type name
                if self.peek()[1] == "{":
                    self.value()  # metadata, dropped
            elif kind == "word" and text == "to":
                self.take()
                value = LRange(value, self.primary())
            else:
                return value

    def primary(self):
        kind, text = self.take()
        if kind == "string":
            return unquote(text)
        if kind == "number":
            return Decimal(text)
        if kind == "temporal":
            return Tmp(text[1:-1])
        if kind == "word":
            if text in ("true", "false", "null"):
                return {"true": True, "false": False, "null": None}[text]
            return TypeName(text)
        if text == "(":
            value = self.value()
            self.take(")")
            return value
        if text == "[":
            items = []
            while self.peek()[1] != "]":
                items.append(self.value())
                if self.peek()[1] == ",":
                    self.take()
            self.take("]")
            return items
        if text == "{":
            items = []
            while self.peek()[1] != "}":
                key_kind, key = self.take()
                key = unquote(key) if key_kind == "string" else key
                if self.peek()[1] == "@":
                    raise ValueError("attributes are not expected in this oracle")
                self.take(":")
                items.append((key, self.value()))
                if self.peek()[1] == ",":
                    self.take()
            self.take("}")
            return Obj(items)
        raise ValueError(f"unexpected token {text!r}")


def read(text):
    # The writer puts the namespaces a script declares in a header
    # (`%lina 0.1`, `ns …` lines, `---`), even when no value uses them.
    if text.startswith("%lina"):
        header, separator, body = text.partition("\n---\n")
        if separator:
            text = body
    reader = Reader(text)
    value = reader.value()
    if reader.peek()[0] is not None:
        raise ValueError(f"text after the value: {reader.peek()!r}")
    return value


def plain(value):
    """A try record read from Lina output as Python dicts and lists."""
    if isinstance(value, Obj):
        return {key: plain(item) for key, item in value.items}
    return value


# Running ------------------------------------------------------------------


def batch(oracle, cases, header="", size=300, **options):
    """Like Oracle.batch, but the operands go in and the results come back
    as Lina literals. Returns per case {"success": True, "result": value},
    {"success": False, "error": {"kind", "message"}} or
    {"success": False, "crash": text}. `options` go to Oracle.run (`args`,
    `files`, `env`)."""
    results = []
    for start in range(0, len(cases), size):
        results += _batch(oracle, cases[start:start + size], header, options)
    return results


def _batch(oracle, cases, header, options):
    payload = "[\n" + ",\n".join(write(operands) for _, operands in cases) + "\n]\n"
    body = ",\n".join(
        f"  try(() -> {expression.replace('__V__', f'payload[{index}]')})"
        for index, (expression, _) in enumerate(cases)
    )
    script = (
        '%lina 0.1\nimport { try } from "lina::Runtime"\n'
        + (header.rstrip("\n") + "\n" if header else "")
        + "output application/lina\n---\n[\n" + body + "\n]\n"
    )
    run = oracle.run(script, [("payload", "payload.lina", payload)], **options)
    if run.ok:
        records = read(run.stdout.decode("utf-8"))
        if isinstance(records, list) and len(records) == len(cases):
            out = []
            for record in records:
                items = dict(record.items)
                if items.get("success") is True:
                    out.append({"success": True, "result": items.get("result")})
                else:
                    error = dict(items["error"].items)
                    out.append({"success": False, "error": {"kind": error.get("kind"), "message": error.get("message")}})
            return out
    if len(cases) == 1:
        if run.crashed:
            return [{"success": False, "crash": run.stderr.strip()[:300]}]
        return [{"success": False, "error": {"kind": run.code or "compile", "message": run.message or run.stderr.strip()[:300]}}]
    middle = len(cases) // 2
    return _batch(oracle, cases[:middle], header, options) + _batch(oracle, cases[middle:], header, options)
