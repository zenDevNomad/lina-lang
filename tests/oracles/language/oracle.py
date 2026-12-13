"""The language oracle: Lina's core semantics against a Python model of its spec.

Every case is one Lina expression over operands passed as JSON (`__V__`),
evaluated inside `try`. The expected result comes from `model.py`, which
models Lina's values (objects as ordered lists of pairs that may repeat keys)
and its selectors, construction, `match`, `update` and `with`, equality,
ordering, `default`, `orElse` and metadata, as `docs/spec/syntax.md`,
`dynamic.md` and `static.md` define them. Each rule names its section.

`semantics.py` adds the kinds for scopes and evaluation order (with the
interpreter in `scopes.py`), recursion, overloads, implicit lambdas, error
kinds, values JSON cannot carry (modelled in `rich.py`) and keys.
`programs.py` adds the kinds that need a process each: uncaught errors and
their exit codes, modules and imports, `lina check` and strict mode.

`--count` is the total number of cases, shared out over the kinds by weight.
"""

import sys
from decimal import Decimal
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import programs  # noqa: E402
import rich  # noqa: E402
import semantics  # noqa: E402
from common import Oracle  # noqa: E402
from model import (  # noqa: E402
    MISSING, TYPE_MISMATCH, LinaError, Obj, Step, bang, batch, compare, eq, is_num, lit, prop,
    same, sel_desc, sel_desc_all, sel_exists, sel_field, sel_filter, sel_index, sel_kv,
    sel_multi, sel_range, sel_values, show, to_json, type_name, update, with_set,
)

oracle = Oracle(default_count=4500, description="Lina's core language semantics against a model of its spec")
R = oracle.random

# Keys: mostly plain names, which repeat often enough to collide, and some
# that are keywords (lex.keywords: any keyword may be a key or a selector
# name), need quotes (lex.identifiers: a key outside identifiers is quoted)
# or are not ASCII.
PLAIN_KEYS = ["a", "b", "c", "k"]
ODD_KEYS = ["if", "map", "null", "type", "x y", "a-b", "", "1", "é", "日本", "😀"]
KEYS = PLAIN_KEYS * 6 + ODD_KEYS
WORDS = ["", "a", "b", "x", "ab", "é", "😀", "a😀c", "hello", "1", "12", "true", "null", "B", "zz"]
DECIMALS = [Decimal("1.5"), Decimal("1.50"), Decimal("2.0"), Decimal("0.25"), Decimal("10.0")]


# Random values -------------------------------------------------------------

def rand_scalar():
    k = R.random()
    if k < 0.12:
        return None
    if k < 0.24:
        return R.random() < 0.5
    if k < 0.52:
        return R.randint(-3, 20)
    if k < 0.58:
        return rand_wide_number()
    if k < 0.66:
        return R.choice(DECIMALS)
    return R.choice(WORDS)


def rand_wide_number():
    """A number far from the small ones: large, negative, or with many
    fractional digits (dyn.numbers: arbitrary-precision decimals)."""
    k = R.random()
    if k < 0.35:
        return R.randint(-10 ** 30, 10 ** 30)
    if k < 0.6:
        return R.randint(-10 ** 6, -1)
    if k < 0.8:
        return Decimal(R.randint(-10 ** 9, 10 ** 9)).scaleb(-R.randint(1, 12))
    return Decimal(R.randint(-99, 99)).scaleb(R.randint(-20, 20)) if R.random() < 0.5 else Decimal("-0.0")


def rand_value(depth=2):
    k = R.random()
    if depth <= 0 or k < 0.45:
        return rand_scalar()
    if k < 0.70:
        return rand_array(depth - 1)
    return rand_obj(depth - 1)


def rand_array(depth=1, n=None):
    n = R.randint(0, 4) if n is None else n
    return [rand_value(depth) for _ in range(n)]


def rand_obj(depth=1, n=None, keys=KEYS):
    n = R.randint(0, 4) if n is None else n
    return Obj((R.choice(keys), rand_value(depth)) for _ in range(n))


def rand_doc(depth=None):
    """A nested document, mostly containers, for descendant selectors: up to
    six levels, with fewer members deeper down to stay small."""
    depth = R.choice([2, 3, 3, 4, 5, 6]) if depth is None else depth

    def node(d):
        k = R.random()
        if d <= 0 or k < 0.3:
            return rand_scalar()
        wide = 3 if d <= 2 else 2
        if k < 0.55:
            return [node(d - 1) for _ in range(R.randint(0, wide))]
        return Obj((R.choice(KEYS), node(d - 1)) for _ in range(R.randint(0, wide + 1)))
    if R.random() < 0.75:
        return Obj((R.choice(KEYS), node(depth - 1)) for _ in range(R.randint(1, 4)))
    return [node(depth - 1) for _ in range(R.randint(0, 4))]


def rand_items_array(depth=1):
    """An array mostly of objects, with some scalars, nulls and arrays among
    them, for selectors that select from items."""
    out = []
    for _ in range(R.randint(0, 5)):
        k = R.random()
        if k < 0.65:
            out.append(rand_obj(depth))
        elif k < 0.8:
            out.append(rand_scalar())
        else:
            out.append([rand_obj(depth) for _ in range(R.randint(0, 2))])
    return out


def rand_container(depth=1):
    k = R.random()
    if k < 0.55:
        return rand_obj(depth)
    if k < 0.9:
        return rand_items_array(depth)
    return rand_scalar()


def nums(n=None, lo=0, hi=12):
    return [R.randint(lo, hi) for _ in range(R.randint(0, 6) if n is None else n)]


# Cases ---------------------------------------------------------------------

class Case:
    def __init__(self, kind, expr, operands, expect):
        self.kind, self.expr, self.operands, self.expect = kind, expr, operands, expect


def expect(fn):
    """The expected outcome of `fn()`: ("value", v), or ("error", kinds) when
    the model raises LinaError."""
    try:
        return ("value", fn())
    except LinaError as e:
        return ("error", e.kinds)


def value(v):
    return ("value", v)


def error(*kinds):
    return ("error", set(kinds))


GEN = {}
FIXED = {}


def kind(name, weight):
    def register(fn):
        GEN[name] = (weight, fn)
        return fn
    return register


def cycle(name, rows):
    """A kind whose cases are the rows of `rows`, (expr, operands, expect),
    each once."""
    step = [0]

    def generate():
        step[0] += 1
        expr, operands, want = rows[(step[0] - 1) % len(rows)]
        return Case(name, expr, operands, want)
    GEN[name] = (1, generate)
    FIXED[name] = len(rows)


def key():
    return R.choice(KEYS)


# Selectors: syntax.md#syntax.selectors, dynamic.md#dyn.values.objects,
# dynamic.md#dyn.strings, dynamic.md#dyn.null ---------------------------------

@kind("sel-field-object", 100)
def _sel_field_object():
    v, k = rand_obj(2), key()
    return Case("sel-field-object", f"__V__.{prop(k)}", v, expect(lambda: sel_field(v, k)))


@kind("sel-field-repeated", 60)
def _sel_field_repeated():
    # dyn.values.objects: `.key` selects the value of the first member with
    # that key, `.*key` all of them.
    k = key()
    pairs = list(rand_obj(1))
    for _ in range(R.randint(2, 3)):
        pairs.insert(R.randint(0, len(pairs)), (k, rand_value(1)))
    v = Obj(pairs)
    form = R.choice([".", ".*"])
    fn = sel_field if form == "." else sel_multi
    return Case("sel-field-repeated", f"__V__{form}{prop(k)}", v, expect(lambda: fn(v, k)))


@kind("sel-field-array", 90)
def _sel_field_array():
    v, k = rand_items_array(1), key()
    return Case("sel-field-array", f"__V__.{prop(k)}", v, expect(lambda: sel_field(v, k)))


@kind("sel-multi", 90)
def _sel_multi():
    v, k = rand_container(1), key()
    return Case("sel-multi", f"__V__.*{prop(k)}", v, expect(lambda: sel_multi(v, k)))


@kind("sel-values", 40)
def _sel_values():
    v = rand_container(1)
    return Case("sel-values", "__V__.*", v, expect(lambda: sel_values(v)))


@kind("sel-desc", 90)
def _sel_desc():
    v, k = rand_doc(), key()
    return Case("sel-desc", f"__V__..{prop(k)}", v, expect(lambda: sel_desc(v, k)))


@kind("sel-desc-multi", 70)
def _sel_desc_multi():
    v, k = rand_doc(), key()
    return Case("sel-desc-multi", f"__V__..*{prop(k)}", v, expect(lambda: sel_desc(v, k, every=True)))


@kind("sel-desc-all", 70)
def _sel_desc_all():
    v = rand_doc()
    return Case("sel-desc-all", "__V__..*", v, expect(lambda: sel_desc_all(v)))


@kind("sel-index", 90)
def _sel_index():
    v, i = rand_array(1, R.randint(0, 6)), R.randint(-8, 8)
    return Case("sel-index", f"__V__[{i}]", v, expect(lambda: sel_index(v, i)))


@kind("sel-index-object", 50)
def _sel_index_object():
    # dyn.values.objects: `o[n]` selects the value of the n-th member.
    v, i = rand_obj(1), R.randint(-5, 5)
    return Case("sel-index-object", f"__V__[{i}]", v, expect(lambda: sel_index(v, i)))


def rand_text():
    return "".join(R.choice(["a", "b", "é", "😀", "x", "1", " "]) for _ in range(R.randint(0, 6)))


@kind("sel-index-string", 50)
def _sel_index_string():
    # dyn.strings: indexes count characters, negative from the end, out of
    # range is null.
    v, i = rand_text(), R.randint(-7, 7)
    return Case("sel-index-string", f"__V__[{i}]", v, expect(lambda: sel_index(v, i)))


@kind("sel-range", 100)
def _sel_range():
    v = rand_array(1, R.randint(0, 6))
    a, b = R.randint(-7, 7), R.randint(-7, 7)
    return Case("sel-range", f"__V__[{a} to {b}]", v, expect(lambda: sel_range(v, a, b)))


@kind("sel-range-string", 60)
def _sel_range_string():
    v = rand_text()
    a, b = R.randint(-7, 7), R.randint(-7, 7)
    return Case("sel-range-string", f"__V__[{a} to {b}]", v, expect(lambda: sel_range(v, a, b)))


def gt(n):
    return lambda x, i: compare(x, n) > 0


# Filter conditions on arrays: `$` the item, `$$` its index (syntax.selectors).
# A condition must give a Boolean (dyn.coercion.implicit); `$ > n` on a value
# that is not a Number fails (dyn.ordering).
ARRAY_FILTERS = [
    ("$ > {n}", lambda n: gt(n)),
    ("$$ < {n}", lambda n: lambda x, i: i < n),
    ("$ % 2 == 0", lambda n: lambda x, i: x % 2 == 0),
    ("$ == {n}", lambda n: lambda x, i: eq(x, n)),
    ("$$ % 2 == 1", lambda n: lambda x, i: i % 2 == 1),
    ("$ is Number", lambda n: lambda x, i: is_num(x)),
]


@kind("sel-filter", 80)
def _sel_filter():
    if R.random() < 0.8:
        v = nums()
        src, make = R.choice(ARRAY_FILTERS)
    else:
        v = rand_array(0, R.randint(1, 5))
        src, make = R.choice([ARRAY_FILTERS[0], ARRAY_FILTERS[1], ARRAY_FILTERS[3], ARRAY_FILTERS[5]])
    n = R.randint(0, 10)
    cond = make(n)
    return Case("sel-filter", f"__V__[?({src.format(n=n)})]", v, expect(lambda: sel_filter(v, cond)))


@kind("sel-filter-object", 50)
def _sel_filter_object():
    # On an object `$` is the value and `$$` the key (syntax.selectors).
    v = Obj((key(), R.randint(0, 10)) for _ in range(R.randint(0, 5)))
    n, k = R.randint(0, 10), key()
    src, cond = R.choice([
        (f"$ > {n}", gt(n)),
        (f'$$ == {lit(k)}', lambda x, kk: kk == k),
        (f'$$ != {lit(k)}', lambda x, kk: kk != k),
    ])
    return Case("sel-filter-object", f"__V__[?({src})]", v, expect(lambda: sel_filter(v, cond)))


@kind("sel-kv", 60)
def _sel_kv():
    v, k = rand_container(1), key()
    return Case("sel-kv", f"__V__.&{prop(k)}", v, expect(lambda: sel_kv(v, k)))


@kind("sel-dynamic", 70)
def _sel_dynamic():
    # syntax.selectors: `[(expr)]` names a field (a String) or an index (a
    # Number); `[*(…)]` and `[&(…)]` are `.*` and `.&` with a dynamic name.
    v = rand_container(1)
    k = key()
    form = R.choice(["field", "multi", "kv", "index"])
    if form == "index":
        i = R.randint(-4, 4)
        v = R.choice([rand_array(1), rand_obj(1)])
        return Case("sel-dynamic", "__V__.v[(__V__.i)]", Obj([("v", v), ("i", i)]), expect(lambda: sel_index(v, i)))
    src, fn = {"field": ("", sel_field), "multi": ("*", sel_multi), "kv": ("&", sel_kv)}[form]
    return Case("sel-dynamic", f"__V__.v[{src}(__V__.k)]", Obj([("v", v), ("k", k)]), expect(lambda: fn(v, k)))


@kind("sel-bang", 60)
def _sel_bang():
    # dyn.null.bang: `!` fails with MissingValue on a missing or null
    # selection; `0`, `false` and `""` pass.
    v, k = (rand_obj(1) if R.random() < 0.7 else rand_items_array(1)), key()
    return Case("sel-bang", f"__V__.{prop(k)}!", v, expect(lambda: bang(sel_field(v, k))))


@kind("sel-exists", 60)
def _sel_exists():
    # syntax.selectors: `x.name?` is true when the object has the field, even
    # with the value null; `xs[i]?` when the item is there and not null.
    if R.random() < 0.3:
        v, i = rand_array(0, R.randint(0, 4)), R.randint(-5, 5)
        return Case("sel-exists", f"__V__[{i}]?", v, value(sel_index(v, i) is not None))
    v, k = (rand_obj(1) if R.random() < 0.7 else rand_items_array(1)), key()
    return Case("sel-exists", f"__V__.{prop(k)}?", v, value(sel_exists(v, k)))


# Selectors that keep null safe (dyn.null.propagate): on null they give null,
# also the range, descendant and filter selectors after another selection.
NULL_SAFE = [".k", ".*k", "..k", "[0]", "[-1]", "[0 to 1]", "[?($ > 1)]", ".&k", ".k.a", '[("k")]', "..*", ".*"]


@kind("sel-null-chain", 60)
def _sel_null_chain():
    v = rand_obj(1)
    gone = R.choice(["zz", "nil"])
    if gone == "nil":
        v = Obj(list(v) + [("nil", None)])
    s = R.choice(NULL_SAFE)
    # dyn.null.propagate: a selector on a selection's null result gives null,
    # whether the field holds null or is missing; a range too.
    if R.random() < 0.2:
        return Case("sel-null-chain", f"__V__.{gone}{s}!", v, error(MISSING))
    return Case("sel-null-chain", f"__V__.{gone}{s}", v, value(None))


@kind("sel-null-variable", 50)
def _sel_null_variable():
    # dyn.null.propagate: on a null held by a variable, field, index, multi
    # and filter selectors give null; range and descendant selectors fail.
    s = R.choice([".k", "[0]", ".*k", "[?($ > 1)]", "[0 to 1]", "..k"])
    want = error(TYPE_MISMATCH) if s in ("[0 to 1]", "..k") else value(None)
    return Case("sel-null-variable", f"do {{ var n = __V__.zz --- n{s} }}", Obj([("a", 1)]), want)


@kind("sel-null-paren", 40)
def _sel_null_paren():
    # syntax.lina.grammar and dyn.null.propagate: a parenthesized selection is
    # a value of its own, so a range or descendant selector after it fails,
    # while index and field selectors stay null-safe.
    s = R.choice(["[0]", ".k", "[0 to 1]", "..k"])
    want = error(TYPE_MISMATCH) if s in ("[0 to 1]", "..k") else value(None)
    return Case("sel-null-paren", f"(__V__.zz){s}", Obj([("a", 1)]), want)


SCALAR_SELECTORS = [
    (".k", lambda v: sel_field(v, "k")),
    (".*k", lambda v: sel_multi(v, "k")),
    ("..k", lambda v: sel_desc(v, "k")),
    ("[0]", lambda v: sel_index(v, 0)),
    ("[0 to 1]", lambda v: sel_range(v, 0, 1)),
    ("[?($ > 1)]", lambda v: sel_filter(v, gt(1))),
    (".&k", lambda v: sel_kv(v, "k")),
]


@kind("sel-scalar", 50)
def _sel_scalar():
    # Selectors on Numbers, Booleans and Strings: a String takes an index and
    # a range (dyn.strings); everything else fails with TypeMismatch
    # (dyn.null.arrays).
    v = R.choice([R.randint(-3, 99), R.choice(DECIMALS), True, False, R.choice(["ab", "xyz", "😀a"])])
    src, fn = R.choice(SCALAR_SELECTORS)
    return Case("sel-scalar", f"__V__{src}", v, expect(lambda: fn(v)))


# Construction: syntax.md#syntax.lina.grammar (rules on keys, conditional
# fields and spreads), dynamic.md#dyn.values.objects ------------------------

def rand_key_value():
    k = R.random()
    if k < 0.8:
        return R.choice(KEYS + ["x y", "", "é"])
    return R.choice([1, True, None, Decimal("2.5")])


def key_of(k):
    # dyn.coercion.implicit: only a String is accepted as a dynamic key.
    if not isinstance(k, str):
        raise LinaError(TYPE_MISMATCH)
    return k


@kind("obj-dynamic-key", 70)
def _obj_dynamic_key():
    k1, k2 = rand_key_value(), rand_key_value()
    v1, v2 = rand_value(1), rand_value(1)
    ops = Obj([("k1", k1), ("v1", v1), ("k2", k2), ("v2", v2)])
    return Case("obj-dynamic-key", "{(__V__.k1): __V__.v1, b: __V__.v2, (__V__.k2): 1}", ops,
                expect(lambda: Obj([(key_of(k1), v1), ("b", v2), (key_of(k2), 1)])))


def interpolate(v):
    """dyn.strings, Interpolation: formats a scalar as `as String` does;
    null, Arrays and Objects fail with a coercion error (dyn.errors.kinds)."""
    if v is None or isinstance(v, (list, Obj)):
        raise LinaError("CoercionFailed")
    if isinstance(v, bool):
        return "true" if v else "false"
    if is_num(v):
        return canon(Decimal(v))
    return v


def canon(d):
    """dyn.numbers.printing: trailing fractional zeros removed, plain unless
    the scale is negative or the exponent small, as for the wide numbers
    `rand_scalar` gives (`-4.8E+9`)."""
    return rich.canon(d)


@kind("obj-template-key", 30)
def _obj_template_key():
    # syntax.lina.grammar: a template string is a dynamic key.
    k = R.choice([R.choice(KEYS), R.randint(0, 9), True, False, Decimal("1.50"), Decimal("2.0")])
    return Case("obj-template-key", "{`id-${__V__.k}`: 1}", Obj([("k", k)]),
                expect(lambda: Obj([("id-" + interpolate(k), 1)])))


@kind("interpolate-no-text", 30)
def _interpolate_no_text():
    # dyn.strings: interpolation of null, an Array or an Object fails; it is
    # a coercion error, LR002 (dyn.null.fail: `"a$(null)b"` (`LR002`);
    # dyn.errors.kinds: LR002 "interpolation of a value that has no text
    # form"), which `default` catches (dyn.errors.catching: "a coercion error
    # (`LR002`)").
    a = R.choice([None, rand_array(1, R.randint(0, 2)), rand_obj(1, R.randint(0, 2))])
    if R.random() < 0.5:
        return Case("interpolate-no-text", "\"x$(__V__.a)\"", Obj([("a", a)]), error("CoercionFailed"))
    return Case("interpolate-no-text", "\"x$(__V__.a)\" default \"c\"", Obj([("a", a)]), value("c"))


def cond(c):
    # dyn.coercion.implicit: a condition takes a Boolean.
    if not isinstance(c, bool):
        raise LinaError(TYPE_MISMATCH)
    return c


def rand_condition():
    return R.random() < 0.5 if R.random() < 0.85 else R.choice(["true", None, 1])


@kind("obj-conditional", 60)
def _obj_conditional():
    # syntax.lina.grammar: `(key: value) if condition` keeps the field only
    # when the condition is true; it can hold any key form.
    x, y, c1, c2, k = rand_value(1), rand_value(1), rand_condition(), rand_condition(), key()
    ops = Obj([("x", x), ("y", y), ("c1", c1), ("c2", c2), ("k", k)])

    def build():
        pairs = [("a", x)]
        if cond(c1):
            pairs.append(("b", y))
        if cond(c2):
            pairs.append((k, 2))
        return Obj(pairs)
    return Case("obj-conditional", "{a: __V__.x, (b: __V__.y) if __V__.c1, ((__V__.k): 2) if __V__.c2}", ops, expect(build))


def spread(s):
    """syntax.lina.grammar: `(other)` splices in the entries of an object or
    of an array of objects. A null spreads nothing, and so does a null item
    of the array; other values fail (dyn.values.objects)."""
    if s is None:
        return []
    if isinstance(s, Obj):
        return list(s)
    if isinstance(s, list):
        out = []
        for item in s:
            if item is None:
                continue
            if not isinstance(item, Obj):
                raise LinaError(TYPE_MISMATCH)
            out += list(item)
        return out
    raise LinaError(TYPE_MISMATCH)


@kind("obj-spread", 70)
def _obj_spread():
    k = R.random()
    if k < 0.4:
        s = rand_obj(1)
    elif k < 0.7:
        s = [rand_obj(1) for _ in range(R.randint(0, 3))]
        if s and R.random() < 0.2:
            s.insert(R.randint(0, len(s)), None)
    elif k < 0.8:
        s = None
    else:
        s = R.choice([rand_scalar(), [rand_obj(1), R.randint(0, 3)], [[rand_obj(1)]]])
    x = rand_value(1)
    return Case("obj-spread", "{a: __V__.x, (__V__.s), a: 0}", Obj([("s", s), ("x", x)]),
                expect(lambda: Obj([("a", x)] + spread(s) + [("a", 0)])))


@kind("obj-repeated-keys", 60)
def _obj_repeated_keys():
    # dyn.values.objects: keys may repeat and every member is kept in order.
    x, y, z = rand_value(1), rand_value(1), rand_value(1)
    built = Obj([("a", x), ("b", y), ("a", z)])
    src, fn = R.choice([
        ("", lambda o: o),
        (".a", lambda o: sel_field(o, "a")),
        (".*a", lambda o: sel_multi(o, "a")),
        ("[2]", lambda o: sel_index(o, 2)),
        (".&a", lambda o: sel_kv(o, "a")),
    ])
    return Case("obj-repeated-keys", f"{{a: __V__.x, b: __V__.y, a: __V__.z}}{src}",
                Obj([("x", x), ("y", y), ("z", z)]), expect(lambda: fn(built)))


@kind("arr-conditional", 50)
def _arr_conditional():
    # syntax.lina.grammar: `[a, (b) if c]` keeps `b` only when `c` is true;
    # an array item is one item, never spliced.
    x, y, z, c = rand_value(1), rand_value(1), rand_value(1), rand_condition()
    return Case("arr-conditional", "[__V__.x, (__V__.y) if __V__.c, __V__.z]",
                Obj([("x", x), ("y", y), ("z", z), ("c", c)]),
                expect(lambda: [x] + ([y] if cond(c) else []) + [z]))


def concat(p, q):
    """dyn.values.collections: `++` on two Arrays or two Objects appends,
    keeping duplicate keys; on two Strings it concatenates. Other operands,
    null included, fail (dyn.null.fail)."""
    if isinstance(p, list) and isinstance(q, list):
        return p + q
    if isinstance(p, Obj) and isinstance(q, Obj):
        return Obj(list(p) + list(q))
    if isinstance(p, str) and isinstance(q, str):
        return p + q
    raise LinaError(TYPE_MISMATCH)


@kind("concat", 40)
def _concat():
    k = R.random()
    if k < 0.4:
        p, q = rand_array(1), rand_array(1)
    elif k < 0.8:
        p, q = rand_obj(1), rand_obj(1)
    else:
        p, q = rand_value(1), rand_value(1)
    return Case("concat", "__V__.p ++ __V__.q", Obj([("p", p), ("q", q)]), expect(lambda: concat(p, q)))


# match: syntax.md#syntax.patterns, dynamic.md#dyn.coercion.implicit --------
#
# Arms are tried in order and the first that matches gives the result; when
# none matches the match fails with MissingValue (syntax.patterns).

def run_match(v, arms):
    for test, result in arms:
        bound = test(v)
        if bound is not False:
            return result(v, bound)
    raise LinaError(MISSING)


def arms_src(parts):
    return "match (__V__) { " + ", ".join(parts) + " }"


LITERALS = [None, True, False, 0, 1, 2, Decimal("1.5"), "a", "b", "1", "true", "null", ""]
LITERAL_VALUES = LITERALS + [Decimal("1.0"), Decimal("2.00"), Decimal("1.50"), "A", 3, [1], Obj([("a", 1)])]


@kind("match-literal", 80)
def _match_literal():
    # syntax.patterns: literal patterns; dyn.coercion.implicit: a literal case
    # matches equal values of the same type, as `==` compares (`"1"` does not
    # match `1`, `1.0` matches `1`).
    pats = R.sample(LITERALS, R.randint(1, 4))
    v = R.choice(LITERAL_VALUES)
    parts = [f"{lit(p)} -> {i}" for i, p in enumerate(pats)]
    arms = [((lambda x, p=p: eq(x, p)), (lambda x, b, i=i: i)) for i, p in enumerate(pats)]
    if R.random() < 0.5:
        # `_` anywhere: the arms after it are never reached.
        at = len(parts) if R.random() < 0.7 else R.randint(0, len(parts))
        parts.insert(at, "_ -> -1")
        arms.insert(at, (lambda x: True, lambda x, b: -1))
    return Case("match-literal", arms_src(parts), v, expect(lambda: run_match(v, arms)))


TYPES = {
    "String": lambda v: isinstance(v, str),
    "Number": is_num,
    "Boolean": lambda v: isinstance(v, bool),
    "Null": lambda v: v is None,
    "Array": lambda v: isinstance(v, list),
    "Object": lambda v: isinstance(v, Obj),
    "Number | String": lambda v: is_num(v) or isinstance(v, str),
    "Array | Object": lambda v: isinstance(v, (list, Obj)),
    "Any": lambda v: True,
}


@kind("match-type", 70)
def _match_type():
    # syntax.patterns: an upper-case name starts a type pattern; `x: T` binds
    # the value of a type pattern, and an arm that binds no name binds `$`.
    names = R.sample(list(TYPES), R.randint(1, 4))
    v = rand_value(1)
    parts, arms = [], []
    for i, t in enumerate(names):
        style = R.randint(0, 2)
        if style == 0:
            parts.append(f"{t} -> {i}")
            arms.append((lambda x, t=t: TYPES[t](x), lambda x, b, i=i: i))
        elif style == 1:
            parts.append(f"x: {t} -> [{i}, x]")
            arms.append((lambda x, t=t: TYPES[t](x), lambda x, b, i=i: [i, x]))
        else:
            parts.append(f"{t} -> [{i}, $]")
            arms.append((lambda x, t=t: TYPES[t](x), lambda x, b, i=i: [i, x]))
    if R.random() < 0.4:
        parts.append("_ -> -1")
        arms.append((lambda x: True, lambda x, b: -1))
    return Case("match-type", arms_src(parts), v, expect(lambda: run_match(v, arms)))


def is_len(n):
    return lambda v: isinstance(v, list) and len(v) == n


ARRAY_ARMS = [
    # syntax.patterns: an array pattern matches arrays of exactly that length.
    ("[] -> \"empty\"", is_len(0), lambda v, b: "empty"),
    ("[a] -> [1, a]", is_len(1), lambda v, b: [1, v[0]]),
    ("[a, b] -> [2, b, a]", is_len(2), lambda v, b: [2, v[1], v[0]]),
    ("[a, b, c] -> [3, c]", is_len(3), lambda v, b: [3, v[2]]),
    ("[_, b] -> [\"_b\", b]", is_len(2), lambda v, b: ["_b", v[1]]),
    ("[1, x] -> [\"one\", x]", lambda v: is_len(2)(v) and eq(v[0], 1), lambda v, b: ["one", v[1]]),
    ("[a, \"a\"] -> [\"a\", a]", lambda v: is_len(2)(v) and eq(v[1], "a"), lambda v, b: ["a", v[0]]),
]


def rand_small_array():
    return [R.choice([1, 2, "a", "b", None, True]) for _ in range(R.randint(0, 4))]


@kind("match-array", 70)
def _match_array():
    chosen = R.sample(ARRAY_ARMS, R.randint(1, 4))
    v = rand_small_array() if R.random() < 0.85 else rand_value(1)
    parts = [src for src, _, _ in chosen]
    arms = [(t, r) for _, t, r in chosen]
    if R.random() < 0.5:
        parts.append("_ -> -1")
        arms.append((lambda x: True, lambda x, b: -1))
    return Case("match-array", arms_src(parts), v, expect(lambda: run_match(v, arms)))


HEAD_TAIL_ARMS = [
    # syntax.patterns: `[head, ...tail]` matches a non-empty array and binds
    # its first item and the array of the others; `_` binds nothing.
    ("[h, ...t] -> [h, t]", lambda v: isinstance(v, list) and len(v) > 0, lambda v, b: [v[0], v[1:]]),
    ("[_, ...t] -> t", lambda v: isinstance(v, list) and len(v) > 0, lambda v, b: v[1:]),
    ("[h, ..._] -> h", lambda v: isinstance(v, list) and len(v) > 0, lambda v, b: v[0]),
    ("[] -> \"empty\"", is_len(0), lambda v, b: "empty"),
    ("[a] -> [\"one\", a]", is_len(1), lambda v, b: ["one", v[0]]),
]


@kind("match-head-tail", 40)
def _match_head_tail():
    chosen = R.sample(HEAD_TAIL_ARMS, R.randint(1, 3))
    v = rand_small_array() if R.random() < 0.85 else rand_value(1)
    parts = [src for src, _, _ in chosen]
    arms = [(t, r) for _, t, r in chosen]
    if R.random() < 0.4:
        parts.append("_ -> -1")
        arms.append((lambda x: True, lambda x, b: -1))
    return Case("match-head-tail", arms_src(parts), v, expect(lambda: run_match(v, arms)))


OBJECT_ARMS = [
    # syntax.patterns: an object pattern matches objects that have the listed
    # fields (other fields are allowed); `{ id }` binds the field's value, the
    # first member of that key as `.id` selects it; `{}` matches any object.
    ("{a} -> [\"a\", a]", lambda v: isinstance(v, Obj) and v.has("a"), lambda v, b: ["a", v.first("a")]),
    ("{a, b: n} -> [\"ab\", a, n]", lambda v: isinstance(v, Obj) and v.has("a") and v.has("b"),
     lambda v, b: ["ab", v.first("a"), v.first("b")]),
    ("{k: 1} -> \"k1\"", lambda v: isinstance(v, Obj) and v.has("k") and eq(v.first("k"), 1), lambda v, b: "k1"),
    ("{\"c\": x} -> [\"c\", x]", lambda v: isinstance(v, Obj) and v.has("c"), lambda v, b: ["c", v.first("c")]),
    ("{b: n: Number} -> [\"bn\", n]", lambda v: isinstance(v, Obj) and v.has("b") and is_num(v.first("b")),
     lambda v, b: ["bn", v.first("b")]),
    ("{} -> \"object\"", lambda v: isinstance(v, Obj), lambda v, b: "object"),
]


@kind("match-object", 60)
def _match_object():
    chosen = R.sample(OBJECT_ARMS, R.randint(1, 4))
    v = Obj((key(), R.choice([1, 2, "a", None, True, [1]])) for _ in range(R.randint(0, 4)))
    if R.random() < 0.15:
        v = rand_value(1)
    parts = [src for src, _, _ in chosen]
    arms = [(t, r) for _, t, r in chosen]
    if R.random() < 0.5:
        parts.append("_ -> -1")
        arms.append((lambda x: True, lambda x, b: -1))
    return Case("match-object", arms_src(parts), v, expect(lambda: run_match(v, arms)))


@kind("match-object-head-tail", 30)
def _match_object_head_tail():
    # syntax.patterns: `{(key): value, ...rest}` matches a non-empty object
    # and binds its first key, that key's value and an object of the other
    # entries (keys are written as their names).
    v = rand_obj(1) if R.random() < 0.85 else rand_value(1)
    arms = [(lambda x: isinstance(x, Obj) and len(x) > 0, lambda x, b: [x[0][0], x[0][1], Obj(x[1:])]),
            (lambda x: True, lambda x, b: "none")]
    return Case("match-object-head-tail", arms_src(["{(k): v, ...r} -> [k, v, r]", "_ -> \"none\""]), v,
                expect(lambda: run_match(v, arms)))


REGEXES = [
    ("/([a-z]+)([0-9]+)/", r"([a-z]+)([0-9]+)"),
    ("/[0-9]+/", r"[0-9]+"),
    ("/([0-9]+)-([0-9]+)/", r"([0-9]+)-([0-9]+)"),
    ("/x+/", r"x+"),
    ("/([a-z])([a-z0-9]*)/", r"([a-z])([a-z0-9]*)"),
]
REGEX_VALUES = ["ab12", "12", "a1b2", "1-2", "x", "xx", "", "😀", "ab", "ab12x", "10-200", "é1", "-1"]


@kind("match-regex", 50)
def _match_regex():
    # syntax.patterns: `m matches re` applies when the whole value matches
    # (dyn.values.other) and binds the match and its groups; without a name it
    # binds `$`. A value that is not text does not match (dyn.coercion.implicit).
    import re
    src, pattern = R.choice(REGEXES)
    v = R.choice(REGEX_VALUES) if R.random() < 0.8 else rand_scalar()

    def matcher(x):
        if not isinstance(x, str):
            return False
        m = re.fullmatch(pattern, x)
        return [m.group(0)] + list(m.groups()) if m else False
    if R.random() < 0.5:
        parts = [f"m matches {src} -> m", "_ -> \"none\""]
        arms = [(matcher, lambda x, b: b), (lambda x: True, lambda x, b: "none")]
    else:
        parts = [f"matches {src} -> $[0]", "_ -> \"none\""]
        arms = [(matcher, lambda x, b: b[0]), (lambda x: True, lambda x, b: "none")]
    return Case("match-regex", arms_src(parts), v, expect(lambda: run_match(v, arms)))


@kind("match-guard", 50)
def _match_guard():
    # syntax.patterns: `x if condition -> …` binds `x` and applies when the
    # condition holds; dyn.eval.laziness: only the guards of arms that are
    # reached are evaluated, so a guard that would fail after a matching arm
    # never runs, and one that runs fails the whole match.
    v = R.choice([R.randint(0, 10), R.choice(["a", "b"]), None, True])
    pool = []
    for i in range(R.randint(1, 4)):
        n = R.randint(0, 10)
        c = R.randint(0, 3)
        if c == 0:
            pool.append((f"x if x > {n} -> {i}", (lambda x, n=n: compare(x, n) > 0), i))
        elif c == 1:
            w = R.choice([n, "a", None])
            pool.append((f"x if x == {lit(w)} -> {i}", (lambda x, w=w: eq(x, w)), i))
        elif c == 2:
            pool.append((f"n: Number -> {i}", is_num, i))
        else:
            pool.append((f"s: String -> {i}", lambda x: isinstance(x, str), i))
    parts = [p for p, _, _ in pool]
    arms = [(t, lambda x, b, i=i: i) for _, t, i in pool]
    if R.random() < 0.5:
        parts.append("_ -> -1")
        arms.append((lambda x: True, lambda x, b: -1))
    return Case("match-guard", arms_src(parts), v, expect(lambda: run_match(v, arms)))


# syntax.lina.grammar: arm = pattern [ "if" expr ], and `identifier ":"
# pattern` is a pattern that binds the value (syntax.patterns), so a typed
# binding takes a guard.
cycle("match-guard-typed", [
    ("match (__V__) { n: Number if n > 3 -> \"big\", n: Number -> \"small\", _ -> \"other\" }", 5, value("big")),
    ("match (__V__) { n: Number if n > 3 -> \"big\", n: Number -> \"small\", _ -> \"other\" }", 2, value("small")),
    ("match (__V__) { s: String if s == \"a\" -> 1, _ -> 0 }", "a", value(1)),
    ("match (__V__) { x: \"a\" if true -> x, _ -> 0 }", "a", value("a")),
])


# update and with: dynamic.md#dyn.values.update, syntax.md#syntax.lina.grammar

# The value a case gives, with `$` the current value at the path.
UPDATE_VALUES = [
    ("0", lambda x: 0),
    ("[$]", lambda x: [x]),
    ("{w: $}", lambda x: Obj([("w", x)])),
]
UPDATE_FILTERS = [
    ("[?($ is Number)]", lambda x, i: is_num(x)),
    ("[?($$ == 0)]", lambda x, i: i == 0),
]


def rand_steps(create=False):
    """A random update path. With `create`, field steps and a last `.*` step,
    or a lone index, which are the steps the spec says `!` creates."""
    if create:
        if R.random() < 0.2:
            i = R.randint(-4, 4)
            return [Step("index", i, f"[{i}]")]
        names = [key() for _ in range(R.randint(1, 3))]
        steps = [Step("field", n, f".{prop(n)}") for n in names]
        if R.random() < 0.25:
            steps[-1] = Step("multi", names[-1], f".*{prop(names[-1])}")
        return steps
    steps = []
    for _ in range(R.randint(1, 3)):
        k = R.random()
        if k < 0.5:
            name = key()
            steps.append(Step("field", name, f".{prop(name)}"))
        elif k < 0.6:
            name = key()
            steps.append(Step("multi", name, f".*{prop(name)}"))
        elif k < 0.75:
            i = R.randint(-3, 3)
            steps.append(Step("index", i, f"[{i}]"))
        elif k < 0.88:
            steps.append(Step("star", None, "[*]"))
        else:
            src, c = R.choice(UPDATE_FILTERS)
            steps.append(Step("filter", c, src))
    return steps


def rand_update_doc():
    return rand_doc() if R.random() < 0.85 else rand_value(1)


def rand_case(create=False):
    """One update case: (source, function on the document)."""
    steps = rand_steps(create)
    vsrc, vfn = R.choice(UPDATE_VALUES)
    path = "".join(s.src for s in steps)
    guard, gsrc = None, ""
    if not create and R.random() < 0.25:
        # dyn.values.update, Condition: replaces only when the condition holds.
        gsrc, guard = " if $ != null", (lambda x: x is not None)

    def fn(x, i):
        if guard is not None and not guard(x):
            return x
        return vfn(x)
    src = f"{path}{'!' if create else ''}{gsrc} -> {vsrc}"
    return src, (lambda doc: update(doc, steps, fn, create))


@kind("update-path", 150)
def _update_path():
    doc = rand_update_doc()
    src, fn = rand_case()
    return Case("update-path", f"__V__ update {{ {src} }}", doc, expect(lambda: fn(doc)))


@kind("update-order", 50)
def _update_order():
    # dyn.values.update, Order: the cases apply in order, each to the result
    # of the cases before it.
    doc = rand_update_doc()
    cases = [rand_case() for _ in range(R.randint(2, 3))]

    def run():
        d = doc
        for _, fn in cases:
            d = fn(d)
        return d
    return Case("update-order", "__V__ update { " + ", ".join(s for s, _ in cases) + " }", doc, expect(run))


@kind("update-create", 70)
def _update_create():
    # dyn.values.update, Creating: `!` creates what is missing; a null that is
    # there is kept; `[n]!` past the end appends, and before the start of an
    # array or out of an object's range fails.
    doc = rand_update_doc()
    src, fn = rand_case(create=True)
    return Case("update-create", f"__V__ update {{ {src} }}", doc, expect(lambda: fn(doc)))


@kind("update-bind", 40)
def _update_bind():
    # dyn.values.update, Value: `v at .a` binds the value, `(v, i) at [*]` its
    # position too.
    if R.random() < 0.5:
        doc = R.choice([rand_array(1), rand_obj(1)])
        steps = [Step("star")]
        return Case("update-bind", "__V__ update { (v, i) at [*] -> [v, i] }", doc,
                    expect(lambda: update(doc, steps, lambda x, i: [x, i])))
    doc, k = rand_obj(1), key()
    steps = [Step("field", k)]
    return Case("update-bind", f"__V__ update {{ v at .{prop(k)} -> {{was: v}} }}", doc,
                expect(lambda: update(doc, steps, lambda x, i: Obj([("was", x)]))))


def with_case(name, doc, entries):
    def run():
        d = doc
        for path, v in entries:
            d = with_set(d, path, v)
        return d
    src = ", ".join(f"{'.'.join(prop(k) for k in p)}: {v}" for p, v in entries)
    return Case(name, f"__V__ with {{ {src} }}", doc, expect(run))


@kind("with", 80)
def _with():
    # dyn.values.update: `x with { a.b: v }` sets each path, creating missing
    # objects on the way, in the order written. A path that meets an Array
    # belongs to with-array.
    while True:
        doc = rand_obj(2) if R.random() < 0.85 else rand_scalar()
        entries = [([key() for _ in range(R.randint(1, 2))], n + 100) for n in range(R.randint(1, 2))]
        if not any(meets_array(doc, p) for p, _ in entries):
            return with_case("with", doc, entries)


@kind("with-array", 30)
def _with_array():
    # dyn.values.update: `with` on an Array is a TypeMismatch, as on a Number
    # or a String, wherever the Array is on the path.
    items = [rand_obj(1) for _ in range(R.randint(0, 3))]
    if R.random() < 0.3:
        return with_case("with-array", items, [([key()], 100)])
    k = key()
    doc = Obj(list(rand_obj(1)) + [(k, items)])
    return with_case("with-array", doc, [([k, key()], 100)])


def meets_array(v, path):
    for k in path:
        if isinstance(v, list):
            return True
        if not isinstance(v, Obj):
            return False
        v = v.first(k)
    return False


# Equality and ordering: dynamic.md#dyn.equality.rules, #dyn.ordering -------

def mutate(v):
    """A value close to `v`: equal or not, by the rules of dyn.equality.rules."""
    if isinstance(v, Obj) and len(v) >= 1:
        pairs = list(v)
        k = R.random()
        if k < 0.25 and len(pairs) >= 2:
            i, j = R.sample(range(len(pairs)), 2)
            pairs[i], pairs[j] = pairs[j], pairs[i]          # key order matters
        elif k < 0.45:
            pairs.insert(R.randint(0, len(pairs)), R.choice(pairs))  # duplicates count
        elif k < 0.6:
            pairs.pop(R.randrange(len(pairs)))
        else:
            i = R.randrange(len(pairs))
            pairs[i] = (pairs[i][0], mutate(pairs[i][1]))
        return Obj(pairs)
    if isinstance(v, list) and v:
        items = list(v)
        k = R.random()
        if k < 0.3 and len(items) >= 2:
            i, j = R.sample(range(len(items)), 2)
            items[i], items[j] = items[j], items[i]
        elif k < 0.5:
            items.pop()
        else:
            i = R.randrange(len(items))
            items[i] = mutate(items[i])
        return items
    if is_num(v) and not isinstance(v, bool):
        k = R.random()
        if k < 0.4:
            return Decimal(v).quantize(Decimal("0.01")) if abs(Decimal(v)) < 1000 else v   # same value, other scale
        if k < 0.6:
            return str(v)                                    # 1 == "1" is false
        if k < 0.7 and v in (0, 1):
            return bool(v)
        return v + 1
    if isinstance(v, str):
        return R.choice([v + "a", v.upper(), v, None])
    if isinstance(v, bool):
        return R.choice([not v, int(v), str(v).lower()])
    if v is None:
        return R.choice([None, "null", 0, False, Obj(), []])
    return rand_value(1)


def eq_pair():
    a = rand_value(2)
    k = R.random()
    if k < 0.25:
        b = a
    elif k < 0.8:
        b = mutate(a)
    else:
        b = rand_value(2)
    return a, b


@kind("eq", 150)
def _eq():
    a, b = eq_pair()
    return Case("eq", "__V__.a == __V__.b", Obj([("a", a), ("b", b)]), value(eq(a, b)))


@kind("neq", 40)
def _neq():
    a, b = eq_pair()
    return Case("neq", "__V__.a != __V__.b", Obj([("a", a), ("b", b)]), value(not eq(a, b)))


ORDER_TEXT = ["", "a", "b", "B", "A", "ab", "aa", "é", "z", "😀", "￮", "a😀", "Z", "10", "9"]


def ord_operand():
    k = R.random()
    if k < 0.4:
        return R.choice([R.randint(-5, 5), R.choice(DECIMALS)])
    if k < 0.75:
        return R.choice(ORDER_TEXT)
    if k < 0.88:
        return R.random() < 0.5
    return R.choice([None, [1], Obj([("a", 1)])])


@kind("ord", 120)
def _ord():
    a = ord_operand()
    b = ord_operand() if R.random() < 0.3 else ord_like(a)
    op = R.choice(["<", "<=", ">", ">="])
    test = {"<": lambda c: c < 0, "<=": lambda c: c <= 0, ">": lambda c: c > 0, ">=": lambda c: c >= 0}[op]
    return Case("ord", f"__V__.a {op} __V__.b", Obj([("a", a), ("b", b)]), expect(lambda: test(compare(a, b))))


def ord_like(a):
    """An operand of the same type as `a`, sometimes equal to it."""
    for _ in range(10):
        b = ord_operand()
        if type_name(b) == type_name(a):
            return b if R.random() < 0.85 else a
    return a


# dyn.equality.rules on the kinds JSON has no form for.
cycle("eq-kinds", [
    ("(1 to 3) == [1, 2, 3]", None, value(False)),                         # dyn.values.range
    ("keysOf({a: 1})[0] == \"a\"", None, value(True)),                     # a plain Key equals its name
    ("keysOf({a: 1})[0] == \"b\"", None, value(False)),
    ("|2024-01-01| == |2024-01-01T00:00:00Z|", None, value(False)),          # Date never equals DateTime
    ("|2024-01-01T10:00:00+02:00| == |2024-01-01T08:00:00Z|", None, value(True)),
    ("|PT1H| == |PT60M|", None, value(True)),
    ("|P1D| == |PT24H|", None, value(False)),
    ("|P12M| == |P1Y|", None, value(False)),
    ("|2024-01-01| == \"2024-01-01\"", None, value(False)),
    ("typeOf(1) == Number", None, value(True)),
    ("typeOf(\"a\") == Number", None, value(False)),
    ("/a+/ == /a+/", None, value(False)),                                   # dyn.equality.similar
    ("do { var r = /a+/ --- r == r }", None, value(True)),
    ("do { var f = (x) -> x --- f == f }", None, value(True)),              # dyn.values.other
    ("{a @(x: 1): 1} == {a: 1}", None, value(False)),                       # attributes count
    ("{a @(x: 1): 1} == {a @(x: 1): 1}", None, value(True)),
    ("[1] == [1.0]", None, value(True)),
    ("1e2 == 100", None, value(True)),
    ("0.1 + 0.2 == 0.3", None, value(True)),
    ("null == null", None, value(True)),
    ("([1] <~ {k: 1}) == [1]", None, value(True)),                           # metadata is ignored
    ("{a: 1, a: 2} == {a: 1}", None, value(False)),
    ("{a: 1, b: 2} == {b: 2, a: 1}", None, value(False)),
    ("(1 to 3) != [1, 2, 3]", None, value(True)),
])

# dyn.ordering on the kinds JSON has no form for.
cycle("ord-kinds", [
    ("|2024-01-01| <= |2024-01-01T00:00:00Z|", None, value(True)),
    ("|2024-01-01| < |2024-01-01T00:00:00Z|", None, value(False)),
    ("|2024-01-01T10:00:00+02:00| < |2024-01-01T09:00:00Z|", None, value(True)),
    ("|10:00:00Z| < |11:00:00Z|", None, value(True)),
    ("|10:00:00| < |09:30:00-02:00|", None, value(True)),                    # a LocalTime counts as UTC
    ("|+01:00| < |+02:00|", None, value(True)),                              # TimeZones by offset
    ("|2024-01-02| > |2024-01-01|", None, value(True)),
    ("keysOf({b: 1})[0] < \"c\"", None, value(True)),                       # a Key as its name
    ("\"B\" < \"a\"", None, value(True)),
    ("\"z\" < \"é\"", None, value(True)),
    ("\"\uffee\" < \"😀\"", None, value(True)),
    ("false < true", None, value(True)),
    ("|P1D| < |P2D|", None, error(TYPE_MISMATCH)),
    ("[1] < [2]", None, error(TYPE_MISMATCH)),
    ("{a: 1} < {a: 2}", None, error(TYPE_MISMATCH)),
    ("null < null", None, error(TYPE_MISMATCH)),
    ("null < 1", None, error(TYPE_MISMATCH)),
    ("\"10\" > 9", None, error(TYPE_MISMATCH)),
    ("(1 to 2) < (1 to 3)", None, error(TYPE_MISMATCH)),
    ("true < 1", None, error(TYPE_MISMATCH)),
])


# default and orElse: dynamic.md#dyn.null.bang, #dyn.errors.catching --------

@kind("default-null", 60)
def _default_null():
    # dyn.null.bang: `x default y` gives `y` when `x` is null, otherwise `x`;
    # empty strings, arrays and objects and `false` are not null. `??` is the same.
    a = R.choice([None, None, "", [], Obj(), False, 0, rand_value(1)])
    b = rand_value(1)
    op = R.choice(["default", "??"])
    if R.random() < 0.3:
        return Case("default-null", f"__V__.zz {op} __V__.b", Obj([("a", a), ("b", b)]), value(b))
    return Case("default-null", f"__V__.a {op} __V__.b", Obj([("a", a), ("b", b)]), value(b if a is None else a))


def plus_one(a):
    """`a + 1`: dyn.values.collections and dyn.coercion.implicit. A Number
    adds; an Array gets the item appended; null fails because of the null
    operand, which `default` catches; anything else is a type error."""
    if is_num(a):
        return a + 1
    if isinstance(a, list):
        return a + [1]
    if a is None:
        raise LinaError("caught")
    raise LinaError(TYPE_MISMATCH)


def as_number(a):
    """`a as Number` on text (dyn.coercion.table): a decimal number reads as
    one; any other text, and null, is a coercion error, which `default`
    catches."""
    if is_num(a):
        return a
    if isinstance(a, str):
        try:
            if a.strip() == a and a and all(ch in "0123456789.-" for ch in a):
                return Decimal(a)
        except Exception:
            pass
    raise LinaError("caught")


def divide_by_zero(n):
    if n is None:
        raise LinaError("caught")
    raise LinaError("DivisionByZero")


def less_than_one(a):
    # dyn.errors.catching: an ordering comparison with a null operand is not
    # replaced by `default`, nor is one of two types.
    return compare(a, 1) < 0


DEFAULT_FORMS = [
    ("(__V__.a + 1) default \"c\"", plus_one),
    ("\"x$(__V__.a)\" default \"c\"", lambda a: "x" + interpolate_caught(a)),
    ("__V__.a as Number default 0", as_number),
    ("(__V__.a / 0) default 5", divide_by_zero),
    ("(__V__.a < 1) default \"x\"", less_than_one),
    ("__V__.a.k default \"d\"", lambda a: sel_field(a, "k")),
]
DEFAULT_FALLBACK = {0: "c", 1: "c", 2: 0, 3: 5, 4: "x", 5: "d"}


def interpolate_caught(a):
    try:
        return interpolate(a)
    except LinaError:
        raise LinaError("caught")


@kind("default-errors", 70)
def _default_errors():
    # dyn.errors.catching: `default` catches coercion errors and errors caused
    # by a null operand; not division by zero, type errors on non-null values
    # or an ordering comparison with null.
    index = R.randrange(len(DEFAULT_FORMS))
    src, fn = DEFAULT_FORMS[index]
    if index == 2:
        a = R.choice(["1", "12", "x", "", "1.50", "-3", None, "true", R.randint(0, 9)])
    elif index == 3:
        a = R.choice([None, R.randint(0, 9)])
    elif index == 1:
        # Arrays and Objects in interpolation have their own kind,
        # interpolate-no-text.
        a = R.choice([rand_scalar(), None, R.randint(0, 9), R.choice(DECIMALS), "s"])
    else:
        a = R.choice([rand_value(1), None, R.randint(0, 9), R.choice(DECIMALS), "s"])

    def run():
        try:
            result = fn(a)
        except LinaError as e:
            if e.kinds == {"caught"}:
                return DEFAULT_FALLBACK[index]
            raise
        return DEFAULT_FALLBACK[index] if result is None else result
    return Case("default-errors", src, Obj([("a", a)]), expect(run))


def times_two(a):
    if is_num(a):
        return a * 2
    raise LinaError(TYPE_MISMATCH)


@kind("orelse", 60)
def _orelse():
    # dyn.errors.catching: `try(f) orElse () -> v` gives the result or `v`;
    # a successful `null` is kept. The fallback is a function without
    # parameters: a constant after `orElse` is LC024 (stdlib.md,
    # lina::Runtime::orElse).
    a = R.choice([rand_value(1), R.randint(0, 9), None])
    fallback = R.choice([5, "f", None, True])
    form = R.randrange(3)
    if form == 0:
        body, fn = "__V__.a * 2", lambda: times_two(a)
    elif form == 1:
        body, fn = "__V__.o.k!", lambda: bang(sel_field(a, "k"))
    else:
        body, fn = "__V__.zz", lambda: None
    fb = f"(() -> {lit(fallback)})"
    ops = Obj([("a", a), ("o", a)])

    def run():
        try:
            return fn()
        except LinaError:
            return fallback
    return Case("orelse", f"try(() -> {body}) orElse {fb}", ops, expect(run))


# Metadata: dynamic.md#dyn.values.metadata, syntax.md#syntax.selectors -------

def rand_meta(nonempty=True):
    return rand_obj(1, R.randint(1 if nonempty else 0, 3), keys=["x", "y", "class", "k"])


@kind("meta-attach", 50)
def _meta_attach():
    # dyn.values.metadata: `v <~ m` attaches metadata, `v.^` returns it.
    v, m = rand_value(1), rand_meta()
    return Case("meta-attach", "(__V__.v <~ __V__.m).^", Obj([("v", v), ("m", m)]), value(m))


@kind("meta-entry", 40)
def _meta_entry():
    # `v.^k` returns one entry, null when absent (syntax.selectors).
    v, m = rand_value(1), rand_meta()
    k = R.choice(["x", "y", "class", "k", "zz"])
    return Case("meta-entry", f"(__V__.v <~ __V__.m).^{k}", Obj([("v", v), ("m", m)]), value(m.first(k)))


@kind("meta-replace", 50)
def _meta_replace():
    # dyn.values.metadata: a second `<~` replaces the metadata rather than
    # merging it; `x <~ m1 <~ m2` is `(x <~ m1) <~ m2` (syntax.lina.grammar).
    v, m1, m2 = rand_value(1), rand_meta(), rand_meta()
    form = R.choice(["(__V__.v <~ __V__.m1 <~ __V__.m2).^",
                     "do { var t = __V__.v <~ __V__.m1 --- (t <~ __V__.m2).^ }",
                     "((__V__.v <~ __V__.m1) <~ __V__.m2).^"])
    return Case("meta-replace", form, Obj([("v", v), ("m1", m1), ("m2", m2)]), value(m2))


@kind("meta-replace-entry", 30)
def _meta_replace_entry():
    # An entry of the first metadata that the second lacks is gone.
    v, m1, m2 = rand_value(1), rand_meta(), rand_meta()
    k = R.choice(["x", "y", "class", "k"])
    return Case("meta-replace-entry", f"(__V__.v <~ __V__.m1 <~ __V__.m2).^{k}",
                Obj([("v", v), ("m1", m1), ("m2", m2)]), value(m2.first(k)))


@kind("meta-replace-empty", 40)
def _meta_replace_empty():
    # dyn.values.metadata: replacing with `{}` leaves no metadata, so `.^` is
    # `{}` and `.^k` null.
    v, m1 = rand_value(1), rand_meta()
    form, want = R.choice([
        ("(__V__.v <~ __V__.m1 <~ {}).^", Obj()),
        ("(__V__.v <~ __V__.m1 <~ __V__.e).^", Obj()),
        ("do { var t = __V__.v <~ __V__.m1 --- (t <~ {}).^ }", Obj()),
        ("(__V__.v <~ __V__.m1 <~ {}).^x", None),
    ])
    if form.endswith("^x"):
        m1 = Obj([(k, x) for k, x in m1 if k != "x"] + [("x", 1)])
    return Case("meta-replace-empty", form, Obj([("v", v), ("m1", m1), ("e", Obj())]), value(want))


cycle("meta-replace-empty-literal", [
    ("({a: 1} <~ {x: 1} <~ {}).^", None, value(Obj())),
    ("(\"v\" <~ {x: 1} <~ {}).^", None, value(Obj())),
    ("([1] <~ {x: 1} <~ {}).^", None, value(Obj())),
    ("(null <~ {x: 1} <~ {}).^", None, value(Obj())),
])


@kind("meta-empty", 20)
def _meta_empty():
    # A value without metadata has `.^` equal to `{}` and `.^k` equal to null;
    # attaching `{}` gives none.
    v = rand_value(1)
    form, want = R.choice([("(__V__ <~ {}).^", Obj()), ("(__V__ <~ {}).^x", None),
                           ("__V__.^", Obj()), ("[__V__][0].^x", None)])
    return Case("meta-empty", form, v, value(want))


@kind("meta-equality", 30)
def _meta_equality():
    # dyn.values.metadata: metadata does not affect type tests or equality.
    v, m = rand_value(1), rand_meta()
    return Case("meta-equality", "[(__V__.v <~ __V__.m) == __V__.v, typeOf(__V__.v <~ __V__.m) == typeOf(__V__.v)]",
                Obj([("v", v), ("m", m)]), value([True, True]))


@kind("meta-drop", 30)
def _meta_drop():
    # dyn.values.metadata: operations build new values without metadata
    # (`map`, `++`, `upper`); a variable keeps it.
    m = rand_meta()
    form = R.choice(["array", "string", "object", "var"])
    if form == "array":
        v = rand_array(1)
        src = R.choice(["((__V__.v <~ __V__.m) ++ [1]).^", "((__V__.v <~ __V__.m) map $).^"])
        want = Obj()
    elif form == "string":
        v = R.choice(["ab", "x", ""])
        src = R.choice(["((__V__.v <~ __V__.m) ++ \"x\").^", "upper(__V__.v <~ __V__.m).^"])
        want = Obj()
    elif form == "object":
        v = rand_obj(1)
        src = "((__V__.v <~ __V__.m) ++ {z: 1}).^"
        want = Obj()
    else:
        v = rand_value(1)
        src = "do { var t = __V__.v <~ __V__.m --- t.^ }"
        want = m
    return Case("meta-drop", src, Obj([("v", v), ("m", m)]), value(want))


@kind("meta-not-object", 10)
def _meta_not_object():
    # Metadata is an object (dyn.values.metadata: `v <~ {k: …}`); anything
    # else is a type error.
    m = R.choice([1, "x", [Obj([("x", 1)])], True])
    return Case("meta-not-object", "__V__.v <~ __V__.m", Obj([("v", 1), ("m", m)]), error(TYPE_MISMATCH))


# The kinds of semantics.py: scopes, recursion, overloads, implicit lambdas,
# errors, values JSON cannot carry and keys.

def adopt(name, weight, generate):
    def case():
        expr, operands, want = generate(R)
        return Case(name, expr, operands, want)
    GEN[name] = (weight, case)


for _name, (_weight, _generate) in semantics.KINDS.items():
    adopt(_name, _weight, _generate)


# Running -------------------------------------------------------------------

def check(want, result):
    if isinstance(result, dict):
        return False, f"crash: {result['crash']}"
    if result.first("success"):
        got = result.first("result")
        text = show(got)
        if want[0] == "value":
            return same(got, want[1]), text
        return False, text
    err = result.first("error") or Obj()
    text = f"error {err.first('kind')}: {err.first('message')}"
    if want[0] == "error":
        return err.first("kind") in want[1], text
    return False, text


def describe(want):
    if want[0] == "value":
        return show(want[1])
    return "error " + " or ".join(sorted(want[1]))


def main():
    total = sum(weight for name, (weight, _) in GEN.items() if name not in FIXED)
    cases = []
    for name, (weight, fn) in GEN.items():
        n = FIXED.get(name) or max(1, round(weight * oracle.count / total))
        for index in range(n):
            case = fn()
            case.id = f"{name}-{index:04d}"
            cases.append(case)
    results = batch(oracle, [(case.expr, case.operands) for case in cases], semantics.HEADER)
    for case, result in zip(cases, results):
        passed, got = check(case.expect, result)
        detail = f"{case.expr} with __V__ = {show_operands(case.operands)}: gave {got}, expected {describe(case.expect)}"
        oracle.report(case.id, case.kind, passed, detail)
    run_programs()


def run_programs():
    """The kinds of programs.py, one process each: about one case per 25 of
    `--count`, shared out by weight, four at a time."""
    from concurrent.futures import ThreadPoolExecutor
    total = sum(weight for weight, _ in programs.KINDS.values())
    cases = []
    for name, (weight, generate) in programs.KINDS.items():
        for index in range(max(1, round(weight * oracle.count / 25 / total))):
            cases.append((f"{name}-{index:04d}", name, generate(R)))
    with ThreadPoolExecutor(4) as pool:
        runs = list(pool.map(lambda case: oracle.invoke(case[2].args, case[2].files), cases))
    for (case_id, name, program), run in zip(cases, runs):
        passed, got = programs.check(program, run)
        main_text = program.files.get("main.lina") or program.files.get("m/main.lina", "")
        detail = (f"lina {' '.join(program.args)} with {show(main_text, 300)}: gave {got}, "
                  f"expected {programs.describe(program.expect)}")
        oracle.report(case_id, name, passed, detail)


def show_operands(operands):
    text = to_json(operands)
    return text if len(text) <= 300 else text[:297] + "..."


main()
