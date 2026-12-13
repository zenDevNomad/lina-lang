"""Values JSON cannot carry, for the language oracle: dates and times,
periods, binaries, ranges, regexes, types, functions, URIs and keys with
namespaces and attributes (docs/spec/dynamic.md#dyn.values).

A `Rich` value has its Lina source (`src`), its type name and what the JSON
writer writes for it (`json`): temporal values as their ISO text
(dyn.temporal.printing), a Binary as Base64 (dyn.values.binary), a Range as
the array of its numbers (dyn.values.range), a Regex as its pattern, a Type
as its name (dyn.values.other) and a Key as its local name. A Function has
no JSON form: writing one fails (dyn.eval.functions).
"""

import base64
import datetime as dt
from decimal import Decimal, InvalidOperation

from model import Obj, is_num

NO_JSON = object()
UTC = dt.timezone.utc


class Rich:
    def __init__(self, type_name, src, json, data=None):
        self.type_name, self.src, self.json, self.data = type_name, src, json, data

    def __repr__(self):
        return self.src


class Key:
    """A Key value (dyn.values.keys): local name, namespace URI ("" for
    none) and attributes, an ordered list of (name, value)."""

    def __init__(self, name, uri="", attrs=()):
        self.name, self.uri, self.attrs = name, uri, tuple(attrs)
        self.type_name = "Key"
        self.json = name


def offset_text(minutes):
    if minutes == 0:
        return "Z"
    sign = "+" if minutes > 0 else "-"
    return f"{sign}{abs(minutes) // 60:02d}:{abs(minutes) % 60:02d}"


OFFSETS = [0, 60, 120, -300, 330, -90, 840, -720]


def rand_date(r):
    return dt.date(r.randint(1900, 2100), r.randint(1, 12), r.randint(1, 28))


def rand_clock(r):
    return dt.time(r.randint(0, 23), r.randint(0, 59), r.randint(0, 59))


def date_v(d):
    text = d.isoformat()
    return Rich("Date", f"|{text}|", text, d)


def datetime_v(d, t, offset):
    text = f"{d.isoformat()}T{t.isoformat()}{offset_text(offset)}"
    aware = dt.datetime.combine(d, t, dt.timezone(dt.timedelta(minutes=offset)))
    return Rich("DateTime", f"|{text}|", text, aware)


def local_datetime_v(d, t):
    text = f"{d.isoformat()}T{t.isoformat()}"
    return Rich("LocalDateTime", f"|{text}|", text, dt.datetime.combine(d, t))


def time_v(t, offset):
    text = f"{t.isoformat()}{offset_text(offset)}"
    return Rich("Time", f"|{text}|", text, (t, offset))


def local_time_v(t):
    return Rich("LocalTime", f"|{t.isoformat()}|", t.isoformat(), t)


def zone_v(offset):
    text = offset_text(offset) if offset else "+00:00"
    return Rich("TimeZone", f"|{text}|", "Z" if offset == 0 else text, offset)


def period_v(r):
    """A period with a date part or a time part, written in canonical form:
    time parts below their next unit, so the text is how Lina prints it."""
    if r.random() < 0.5:
        y, m, d = r.choice([0, 0, 1, 2]), r.choice([0, 0, 1, 5, 11]), r.choice([0, 1, 3, 10])
        if not (y or m or d):
            d = 1
        text = "P" + (f"{y}Y" if y else "") + (f"{m}M" if m else "") + (f"{d}D" if d else "")
        return Rich("Period", f"|{text}|", text, ("date", y, m, d))
    h, mi, s = r.choice([0, 0, 1, 5, 26]), r.choice([0, 0, 1, 30, 59]), r.choice([0, 0, 1, 45])
    if not (h or mi or s):
        s = 1
    text = "PT" + (f"{h}H" if h else "") + (f"{mi}M" if mi else "") + (f"{s}S" if s else "")
    return Rich("Period", f"|{text}|", text, ("time", h * 3600 + mi * 60 + s))


BINARY_TEXT = ["", "a", "hi", "hé", "😀", "abÿc", "0"]


def binary_v(text):
    data = text.encode("utf-8")
    return Rich("Binary", f"({lit_text(text)} as Binary)", base64.b64encode(data).decode(), data)


def range_v(a, b):
    items = list(range(a, b + 1)) if a <= b else list(range(a, b - 1, -1))
    return Rich("Range", f"({a} to {b})" if a >= 0 and b >= 0 else f"(({a}) to ({b}))", items, items)


REGEX_PATTERNS = ["a+", "[0-9]+", "x|y", "^$", "(ab)*"]


def regex_v(pattern):
    return Rich("Regex", f"/{pattern}/", pattern, pattern)


TYPE_NAMES = ["Number", "String", "Boolean", "Null", "Array", "Object", "Date", "DateTime", "Binary", "Range",
              "Regex", "Type", "Function", "Key", "Period", "TimeZone", "Time", "LocalTime", "LocalDateTime", "Any"]


def type_v(name):
    return Rich("Type", name, name, name)


def function_v(r):
    src = r.choice(["((x) -> x)", "(() -> 1)", "((a, b) -> a)", "upper"])
    # A builtin read by its name is the same function each time; each
    # lambda is a function of its own (dyn.values.other).
    return Rich("Function", src, NO_JSON, src if src.isidentifier() else object())


def uri_v(text):
    return Rich("Uri", f"({lit_text(text)} as Uri)", text, text)


def lit_text(s):
    import json
    return json.dumps(s, ensure_ascii=False).replace("$", "\\u0024")


def rand_rich(r):
    """One value of a kind JSON has no form for."""
    k = r.randrange(13)
    if k == 0:
        return date_v(rand_date(r))
    if k == 1:
        return datetime_v(rand_date(r), rand_clock(r), r.choice(OFFSETS))
    if k == 2:
        return local_datetime_v(rand_date(r), rand_clock(r))
    if k == 3:
        return time_v(rand_clock(r), r.choice(OFFSETS))
    if k == 4:
        return local_time_v(rand_clock(r))
    if k == 5:
        return zone_v(r.choice(OFFSETS))
    if k == 6:
        return period_v(r)
    if k == 7:
        return binary_v(r.choice(BINARY_TEXT))
    if k == 8:
        return range_v(r.randint(-3, 6), r.randint(-3, 6))
    if k == 9:
        return regex_v(r.choice(REGEX_PATTERNS))
    if k == 10:
        return type_v(r.choice(TYPE_NAMES))
    if k == 11:
        return function_v(r)
    return uri_v(r.choice(["urn:x", "http://e.com/a", "mailto:a@b"]))


# Lina source and JSON form of mixed values --------------------------------

def src(v):
    from model import lit
    if isinstance(v, Rich):
        return v.src
    if isinstance(v, list):
        return "[" + ", ".join(src(x) for x in v) + "]"
    if isinstance(v, Obj):
        from model import prop
        return "{" + ", ".join(f"{prop(k)}: {src(x)}" for k, x in v) + "}"
    return lit(v)


def json_form(v):
    """What `v` is once written as JSON and read back, or NO_JSON."""
    if isinstance(v, (Rich, Key)):
        return v.json
    if isinstance(v, list):
        items = [json_form(x) for x in v]
        return NO_JSON if any(x is NO_JSON for x in items) else items
    if isinstance(v, Obj):
        values = [json_form(x) for _, x in v]
        return NO_JSON if any(x is NO_JSON for x in values) else Obj(zip(v.keys(), values))
    return v


def type_name(v):
    from model import type_name as json_type
    if isinstance(v, (Rich, Key)):
        return v.type_name
    return json_type(v)


# Equality: dyn.equality.rules ----------------------------------------------

def time_of_day_utc(t, offset):
    return (t.hour * 3600 + t.minute * 60 + t.second - offset * 60) % 86400


def same_kind_equal(a, b):
    t = a.type_name
    if t == "Function" and isinstance(a.data, str):
        return a.data == b.data             # a named builtin
    if t in ("Regex", "Function"):
        return a is b                       # dyn.values.other: only itself
    if t == "Time":
        return time_of_day_utc(*a.data) == time_of_day_utc(*b.data)
    if t == "Period":
        return a.data == b.data             # by components
    return a.data == b.data                 # DateTime by instant (aware datetimes)


def eq(a, b):
    """dyn.equality.rules over JSON-like and Rich values."""
    if isinstance(a, Key) or isinstance(b, Key):
        if isinstance(a, Key) and isinstance(b, Key):
            return (a.name == b.name and a.uri == b.uri and len(a.attrs) == len(b.attrs)
                    and all(ka == kb and eq(va, vb) for (ka, va), (kb, vb) in zip(a.attrs, b.attrs)))
        other = b if isinstance(a, Key) else a
        key = a if isinstance(a, Key) else b
        return isinstance(other, str) and other == key.name
    if isinstance(a, Rich) or isinstance(b, Rich):
        return isinstance(a, Rich) and isinstance(b, Rich) and a.type_name == b.type_name and same_kind_equal(a, b)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(eq(x, y) for x, y in zip(a, b))
    if isinstance(a, Obj) and isinstance(b, Obj):
        return len(a) == len(b) and all(ka == kb and eq(va, vb) for (ka, va), (kb, vb) in zip(a, b))
    from model import eq as json_eq
    if isinstance(a, (list, Obj)) or isinstance(b, (list, Obj)):
        return False
    return json_eq(a, b)


# `~=`: dyn.equality.similar --------------------------------------------------

def number_from_text(s):
    """dyn.coercion.table, String to Number."""
    import re
    if not re.fullmatch(r"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?", s):
        return None
    try:
        return Decimal(s)
    except InvalidOperation:
        return None


def canon(d):
    """dyn.numbers.printing: trailing fractional zeros removed; plain unless
    the scale is negative or the adjusted exponent is below -6."""
    d = Decimal(d)
    sign, digits, exp = d.as_tuple()
    digits = list(digits)
    while exp < 0 and len(digits) > 1 and digits[-1] == 0:
        digits.pop()
        exp += 1
    if exp < 0 and digits == [0]:
        exp = 0
    d = Decimal((sign, tuple(digits), exp))
    adjusted = d.adjusted()
    if exp > 0 or adjusted < -6:
        text = "".join(map(str, digits))
        mant = text[0] + ("." + text[1:] if len(text) > 1 else "")
        out = f"{mant}E{'+' if adjusted >= 0 else '-'}{abs(adjusted)}"
    else:
        out = format(d, "f")
    if d.is_zero():
        return "0"
    return ("-" if sign and not out.startswith("-") else "") + out


def as_string(v):
    """`v as String` for the scalars `~=` converts, or None."""
    if isinstance(v, bool):
        return "true" if v else "false"
    if is_num(v):
        return canon(v)
    if isinstance(v, Key):
        return v.name
    if isinstance(v, Rich):
        if v.type_name in ("Date", "DateTime", "LocalDateTime", "Time", "LocalTime", "TimeZone", "Period",
                           "Type", "Uri", "Regex"):
            return v.json
        if v.type_name == "Binary":
            try:
                return v.data.decode("utf-8")
            except UnicodeDecodeError:
                return None
    return None


def from_string(s, target):
    """`s as T` for the target of a `~=`, or None when it fails."""
    t = type_name(target)
    if t == "Number":
        return number_from_text(s)
    if t == "Boolean":
        return {"true": True, "false": False}.get(s.lower())
    if t == "Key":
        return Key(s)
    if t == "Binary":
        return Rich("Binary", "", "", s.encode("utf-8"))
    if t in ("Uri", "Type"):
        return Rich(t, "", s, s)
    if t in ("Date", "DateTime", "LocalDateTime", "Time", "LocalTime", "TimeZone", "Period"):
        # The oracle compares temporal values only with their own canonical
        # text or another value's: the text equals when the values print alike.
        return ("text", s)
    return None


def similar(a, b):
    """dyn.equality.similar: `==`, else one side converted to the other's type
    as `as` converts it and compared again; arrays item by item; objects
    entry by entry in order, keys as `==` compares them and values with
    `~=`. `null` is similar to `null` only."""
    if eq(a, b):
        return True
    if a is None or b is None:
        return False
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(similar(x, y) for x, y in zip(a, b))
    if isinstance(a, Obj) and isinstance(b, Obj):
        return len(a) == len(b) and all(ka == kb and similar(va, vb) for (ka, va), (kb, vb) in zip(a, b))
    if isinstance(a, (list, Obj)) or isinstance(b, (list, Obj)):
        return False
    for x, y in ((a, b), (b, a)):
        if isinstance(x, str) and not isinstance(y, str):
            converted = from_string(x, y)
            if converted is None:
                continue
            if isinstance(converted, tuple):
                if converted[1] == as_string(y):
                    return True
                continue
            if isinstance(converted, Rich) and isinstance(y, Rich):
                if converted.data == y.data:
                    return True
                continue
            if eq(converted, y):
                return True
        if isinstance(y, str) and not isinstance(x, str):
            text = as_string(x)
            if text is not None and text == y:
                return True
    return False


# `is`: dyn.values, static.types -------------------------------------------

SIMPLE = {"String", "Boolean", "Number", "DateTime", "LocalDateTime", "Date", "LocalTime", "Time", "TimeZone", "Period"}


def conforms(v, t):
    """`v is T` for a type name or union `A | B` (static.types.builtin): a
    Range is no Array, a String no Key, a Uri no String; `Array<Number>` tests
    every item."""
    if " | " in t:
        return any(conforms(v, part) for part in t.split(" | "))
    if t == "Any":
        return True
    if t == "SimpleType":
        return type_name(v) in SIMPLE
    if t == "Array<Number>":
        return isinstance(v, list) and all(is_num(x) for x in v)
    return type_name(v) == t
