"""A Python model of Lina's values and core semantics, for the language oracle.

Values follow docs/spec/dynamic.md#dyn.values:

- `None` is `null`, `True`/`False` are Booleans, `int` and `Decimal` are
  Numbers, `str` is a String (a sequence of code points, as Lina's characters
  are: dyn.strings), `list` is an Array;
- `Obj` is an Object: an ordered tuple of (key, value) pairs in which keys may
  repeat (dyn.values.objects).

Selector results that Lina calls "missing" are `None` here too; where the
difference matters (`?`), the functions say so.

This module also writes operands as JSON (with repeated keys, which
`common.to_json` cannot write since it takes dicts) and reads Lina's JSON
output back into the model, keeping key order and repeated keys.
"""

import json
import re
from decimal import Decimal

from common import OPERANDS


class Obj(tuple):
    """An object: a tuple of (key, value) pairs, in order, keys may repeat."""

    def __new__(cls, pairs=()):
        return super().__new__(cls, tuple((k, v) for k, v in pairs))

    def keys(self):
        return [k for k, _ in self]

    def has(self, key):
        return any(k == key for k, _ in self)

    def first(self, key):
        for k, v in self:
            if k == key:
                return v
        return None

    def all(self, key):
        return [v for k, v in self if k == key]


class LinaError(Exception):
    """An expected runtime failure; `kinds` are the `try` error kinds that pass."""

    def __init__(self, *kinds):
        super().__init__(", ".join(kinds))
        self.kinds = set(kinds)


TYPE_MISMATCH = "TypeMismatch"
MISSING = "MissingValue"
INVALID_ARGUMENT = "InvalidArgument"


def is_num(v):
    return isinstance(v, (int, Decimal)) and not isinstance(v, bool)


def is_scalar(v):
    return not isinstance(v, (list, Obj)) and v is not None


def type_name(v):
    """dyn.values: the type of a value, as `typeOf` names it."""
    if v is None:
        return "Null"
    if isinstance(v, bool):
        return "Boolean"
    if is_num(v):
        return "Number"
    if isinstance(v, str):
        return "String"
    if isinstance(v, list):
        return "Array"
    if isinstance(v, Obj):
        return "Object"
    raise TypeError(v)


# JSON in and out -----------------------------------------------------------

def to_json(v):
    if v is None:
        return "null"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if is_num(v):
        return str(v)
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return "[" + ",".join(to_json(x) for x in v) + "]"
    if isinstance(v, Obj):
        return "{" + ",".join(json.dumps(k, ensure_ascii=False) + ":" + to_json(x) for k, x in v) + "}"
    raise TypeError(f"cannot write {type(v).__name__} as JSON")


def from_json(text):
    return json.loads(text, object_pairs_hook=Obj, parse_float=Decimal, parse_int=int)


def lit(v):
    """Lina source for a value (lexical.md). Strings here never hold `$` or
    backslashes, so a JSON string is a Lina string literal."""
    if v is None:
        return "null"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if is_num(v):
        return str(v)
    if isinstance(v, str):
        assert "$" not in v and "\\" not in v
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return "[" + ", ".join(lit(x) for x in v) + "]"
    if isinstance(v, Obj):
        return "{" + ", ".join(json.dumps(k) + ": " + lit(x) for k, x in v) + "}"
    raise TypeError(v)


def prop(key):
    """A key as a selector name, an update path segment or an object key:
    the word itself when it is an identifier or a keyword (lex.keywords:
    any keyword may name a key), else a string literal (lex.identifiers:
    other keys are quoted)."""
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key) and key != "_":
        return key
    return json.dumps(key, ensure_ascii=False)


def show(v, limit=200):
    text = lit_show(v)
    return text if len(text) <= limit else text[:limit - 3] + "..."


def lit_show(v):
    if isinstance(v, list):
        return "[" + ", ".join(lit_show(x) for x in v) + "]"
    if isinstance(v, Obj):
        return "{" + ", ".join(f"{k}: {lit_show(x)}" for k, x in v) + "}"
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    return lit(v) if v is None or isinstance(v, bool) or is_num(v) else repr(v)


def same(a, b):
    """Structural identity of two model values: what the test compares a
    result with. Numbers compare by value, since the JSON writer prints a
    number that reached the output unchanged with its input text
    (dyn.numbers.printing); everything else must match exactly, including
    key order and repeated keys."""
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, bool) or isinstance(b, bool):
        return isinstance(a, bool) and isinstance(b, bool) and a == b
    if is_num(a) or is_num(b):
        return is_num(a) and is_num(b) and Decimal(a) == Decimal(b)
    if isinstance(a, str) or isinstance(b, str):
        return isinstance(a, str) and isinstance(b, str) and a == b
    if isinstance(a, Obj) or isinstance(b, Obj):
        return (isinstance(a, Obj) and isinstance(b, Obj) and len(a) == len(b)
                and all(ka == kb and same(va, vb) for (ka, va), (kb, vb) in zip(a, b)))
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return False


# Equality and ordering -----------------------------------------------------

def eq(a, b):
    """dyn.equality.rules: values of different types are not equal; numbers
    by value ignoring scale; strings by characters; arrays item by item;
    objects member by member in order, keys and values, duplicates count;
    `null` equals only `null`. Same as `same` on JSON-like values."""
    return same(a, b)


def compare(a, b):
    """dyn.ordering: Numbers by value, Strings by code point, Booleans with
    false < true. Any other pair, null included, fails with TypeMismatch.
    Returns -1, 0 or 1."""
    if is_num(a) and is_num(b):
        x, y = Decimal(a), Decimal(b)
    elif isinstance(a, str) and isinstance(b, str):
        x, y = a, b
    elif isinstance(a, bool) and isinstance(b, bool):
        x, y = int(a), int(b)
    else:
        raise LinaError(TYPE_MISMATCH)
    return (x > y) - (x < y)


# Selectors (syntax.md#syntax.selectors, dynamic.md#dyn.values.objects,
# dynamic.md#dyn.null, dynamic.md#dyn.null.arrays) ----------------------------
#
# dyn.null.arrays: `.k`, `.*k`, `.&k` and a dynamic name select from the
# Object items of an array and skip the other items, a selection that finds
# nothing is `null`, and descendants list an object's own matches before
# those of its children.

def nothing_is_null(items):
    return items if items else None


def sel_field(v, key):
    """`.key`: the value of the first member with the key (dyn.values.objects);
    on an array, that of every Object item that has the key, `null` values
    included (dyn.null.arrays); on null, null (dyn.null.propagate); on any
    other value, TypeMismatch (dyn.null.arrays)."""
    if v is None:
        return None
    if isinstance(v, Obj):
        return v.first(key)
    if isinstance(v, list):
        return nothing_is_null([item.first(key) for item in v if isinstance(item, Obj) and item.has(key)])
    raise LinaError(TYPE_MISMATCH)


def sel_multi(v, key):
    """`.*key`: the values of all members with the key, flattened over the
    Object items of an array."""
    if v is None:
        return None
    if isinstance(v, Obj):
        return nothing_is_null(v.all(key))
    if isinstance(v, list):
        return nothing_is_null([x for item in v if isinstance(item, Obj) for x in item.all(key)])
    raise LinaError(TYPE_MISMATCH)


def sel_kv(v, key):
    """`.&key`: an object of the members with the key; on an array, one such
    object per Object item that has the key (dyn.null.arrays)."""
    if v is None:
        return None
    if isinstance(v, Obj):
        found = [(k, x) for k, x in v if k == key]
        return Obj(found) if found else None
    if isinstance(v, list):
        return nothing_is_null([Obj((k, x) for k, x in item if k == key)
                                for item in v if isinstance(item, Obj) and item.has(key)])
    raise LinaError(TYPE_MISMATCH)


def sel_values(v):
    """`.*`: all values of an object (syntax.selectors)."""
    if v is None:
        return None
    if isinstance(v, Obj):
        return nothing_is_null([x for _, x in v])
    if isinstance(v, list):
        return nothing_is_null([x for item in v if isinstance(item, Obj) for x in (y for _, y in item)])
    raise LinaError(TYPE_MISMATCH)


def sel_desc(v, key, every=False):
    """`..key` (`..*key` with `every`): syntax.selectors, "the first field
    with the name of each object, at any depth" (all of them for `..*`).
    Each object gives its own matches before those of its members' values,
    which are visited in order, as are an array's items (dyn.null.arrays)."""
    if v is None:
        return None
    if not isinstance(v, (Obj, list)):
        raise LinaError(TYPE_MISMATCH)
    out = []

    def walk(x):
        if isinstance(x, Obj):
            if every:
                out.extend(x.all(key))
            elif x.has(key):
                out.append(x.first(key))
            for _, y in x:
                walk(y)
        elif isinstance(x, list):
            for y in x:
                walk(y)
    walk(v)
    return nothing_is_null(out)


def sel_desc_all(v):
    """`..*`: every value at any depth, in preorder: a member's value, then its
    descendants (dyn.null.arrays). With no
    descendants it is null, as every selection that finds nothing is
    (dyn.null.arrays): `{}..*` is null like `{}.*`."""
    if v is None:
        return None
    if not isinstance(v, (Obj, list)):
        raise LinaError(TYPE_MISMATCH)
    out = []

    def walk(x):
        items = [y for _, y in x] if isinstance(x, Obj) else x if isinstance(x, list) else []
        for y in items:
            out.append(y)
            walk(y)
    walk(v)
    return nothing_is_null(out)


def norm_index(i, n):
    return i + n if i < 0 else i


def sel_index(v, i):
    """`[i]`: dyn.strings and dyn.values.objects. An Array's item, an
    Object's n-th member's value or a String's character; negative indexes
    count from the end; out of range is null. On a Number or a Boolean,
    TypeMismatch (dyn.coercion.implicit: `42[0]` fails)."""
    if v is None:
        return None
    if isinstance(v, (list, Obj, str)):
        n = len(v)
        j = norm_index(i, n)
        if not 0 <= j < n:
            return None
        item = v[j]
        return item[1] if isinstance(v, Obj) else item
    raise LinaError(TYPE_MISMATCH)


def sel_range(v, a, b):
    """`[a to b]`: a slice of an Array or a String (dyn.values.range,
    dyn.strings). Negative bounds count from the end, a reversed range
    reverses, and a bound out of range makes the selection null. An Object
    or a scalar fails (dyn.null.arrays)."""
    if v is None:
        return None
    if not isinstance(v, (list, str)):
        raise LinaError(TYPE_MISMATCH)
    n = len(v)
    x, y = norm_index(a, n), norm_index(b, n)
    if not (0 <= x < n and 0 <= y < n):
        return None
    part = v[x:y + 1] if x <= y else v[y:x + 1][::-1]
    return part


def sel_filter(v, cond):
    """`[?(…)]`: the items (with `$$` the index) or members (with `$$` the key)
    for which the condition holds; null when none does. `cond(value, index or
    key)` returns a Boolean or raises. A filter on a scalar fails."""
    if v is None:
        return None
    if isinstance(v, list):
        return nothing_is_null([x for i, x in enumerate(v) if cond(x, i)])
    if isinstance(v, Obj):
        kept = [(k, x) for k, x in v if cond(x, k)]
        return Obj(kept) if kept else None
    raise LinaError(TYPE_MISMATCH)


def sel_exists(v, key):
    """`.key?`: syntax.selectors, true when the object has the field, even
    with the value null; on an array, when the selection from its items is
    not null; on null or a scalar, false."""
    if isinstance(v, Obj):
        return v.has(key)
    if isinstance(v, list):
        return sel_field(v, key) is not None
    return False


def bang(result):
    """`!`: dyn.null.bang, a missing or null selection fails with
    MissingValue."""
    if result is None:
        raise LinaError(MISSING)
    return result


# update and with (dynamic.md#dyn.values.update) ----------------------------

class Step:
    """One step of an update path."""

    def __init__(self, kind, arg=None, src=""):
        self.kind, self.arg, self.src = kind, arg, src


def create_from(steps, fn):
    """dyn.values.update, Creating: a path ending in `!` creates what is
    missing on the way. Only field steps are created here; the value at a
    created path has no current value, so `$` is null there."""
    if not steps:
        return fn(None, None)
    step = steps[0]
    assert step.kind in ("field", "multi")
    return Obj([(step.arg, create_from(steps[1:], fn))])


def update(v, steps, fn, create=False):
    """Applies one update case: `fn(value, index)` gives the new value (or
    returns the value unchanged when its condition fails). A step that does
    not apply leaves the value unchanged (dyn.values.update, Paths)."""
    if not steps:
        return fn(v, None)
    step, rest = steps[0], steps[1:]
    if step.kind == "field":
        # `.name`: the first field of that name.
        if not isinstance(v, Obj):
            return v
        for i, (k, x) in enumerate(v):
            if k == step.arg:
                return Obj(list(v[:i]) + [(k, update(x, rest, fn, create))] + list(v[i + 1:]))
        if create:
            return Obj(list(v) + [(step.arg, create_from(rest, fn))])
        return v
    if step.kind == "multi":
        # `.*name`: every field of that name.
        if not isinstance(v, Obj):
            return v
        if not v.has(step.arg):
            return Obj(list(v) + [(step.arg, create_from(rest, fn))]) if create else v
        return Obj([(k, update(x, rest, fn, create) if k == step.arg else x) for k, x in v])
    if step.kind == "index":
        # `[n]`: an item, or an object's n-th member as `o[n]` selects it;
        # negative counts from the end. `[n]!` past the end of an array
        # appends; before its start, or out of an object's range, it fails.
        if isinstance(v, Obj):
            j = norm_index(step.arg, len(v))
            if 0 <= j < len(v):
                k, x = v[j]
                return Obj(list(v[:j]) + [(k, update(x, rest, fn, create))] + list(v[j + 1:]))
            if create:
                raise LinaError(INVALID_ARGUMENT)
            return v
        if not isinstance(v, list):
            return v
        j = norm_index(step.arg, len(v))
        if 0 <= j < len(v):
            return v[:j] + [update(v[j], rest, fn, create)] + v[j + 1:]
        if create:
            if j < 0:
                raise LinaError(INVALID_ARGUMENT)
            return v + [create_from(rest, fn)]
        return v
    if step.kind == "star":
        # `[*]`: every item of an array or every value of an object; with a
        # binding `(v, i) at`, i is the position.
        if isinstance(v, list):
            return [update_bound(x, i, rest, fn, create) for i, x in enumerate(v)]
        if isinstance(v, Obj):
            return Obj([(k, update_bound(x, i, rest, fn, create)) for i, (k, x) in enumerate(v)])
        return v
    if step.kind == "filter":
        # `[?(condition)]`: `$` the item, `$$` its index (an object's key).
        cond = step.arg
        if isinstance(v, list):
            return [update(x, rest, fn, create) if cond(x, i) else x for i, x in enumerate(v)]
        if isinstance(v, Obj):
            return Obj([(k, update(x, rest, fn, create) if cond(x, k) else x) for k, x in v])
        return v
    raise ValueError(step.kind)


def update_bound(x, i, rest, fn, create):
    if rest:
        return update(x, rest, fn, create)
    return fn(x, i)


def with_set(v, path, value):
    """`x with { a.b: v }` sets the path, creating missing objects on the
    way and replacing a null on it (dyn.values.update). It sets the first
    field of a name, as `.name` selects it; a missing field is appended. On
    anything other than an Object or null, an Array too, it is a
    TypeMismatch."""
    if v is None:
        v = Obj()
    if not isinstance(v, Obj):
        raise LinaError(TYPE_MISMATCH)
    key, rest = path[0], path[1:]
    for i, (k, x) in enumerate(v):
        if k == key:
            new = with_set(x, rest, value) if rest else value
            return Obj(list(v[:i]) + [(k, new)] + list(v[i + 1:]))
    new = with_set(None, rest, value) if rest else value
    return Obj(list(v) + [(key, new)])


# Running a batch -----------------------------------------------------------

def batch(oracle, cases, header="", size=300):
    """Like `Oracle.batch`, but operands are model values written by
    `to_json` (repeated keys survive) and results are read back with
    `from_json`. Returns per case the `try` record as a model value: an Obj
    with `success` and `result` or `error`, or a dict {"crash": text}."""
    results = []
    for start in range(0, len(cases), size):
        results += _batch(oracle, cases[start:start + size], header)
    return results


def _batch(oracle, cases, header):
    payload = "[" + ",".join(to_json(operands) for _, operands in cases) + "]"
    body = ",\n".join(
        f"  try(() -> {expression.replace(OPERANDS, f'payload[{index}]')})"
        for index, (expression, _) in enumerate(cases)
    )
    script = (
        '%lina 0.1\nimport try, orElse from lina::Runtime\n'
        + (header.rstrip("\n") + "\n" if header else "")
        + "output application/json\n---\n[\n" + body + "\n]\n"
    )
    run = oracle.run(script, [("payload", "payload.json", payload)])
    if run.ok:
        values = from_json(run.stdout)
        if isinstance(values, list) and len(values) == len(cases):
            return values
    if len(cases) == 1:
        if run.crashed:
            return [{"crash": run.stderr.strip()[:300]}]
        return [Obj([("success", False), ("error", Obj([("kind", run.code or "compile"),
                                                         ("message", run.message or run.stderr.strip()[:300])]))])]
    middle = len(cases) // 2
    return _batch(oracle, cases[:middle], header) + _batch(oracle, cases[middle:], header)
