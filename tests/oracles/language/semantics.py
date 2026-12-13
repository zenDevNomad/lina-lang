"""Batch kinds of the language oracle beyond selectors and construction:
scopes and evaluation order, recursion, overloads, implicit lambdas, error
kinds with `try`, `orElse`, `fail` and `failIf`, values JSON cannot carry
and keys with namespaces and attributes (docs/spec/dynamic.md).

`KINDS` maps a kind to (weight, generate): `generate(r)` returns
(expression, operands, expected), with `expected` ("value", v) or
("error", kinds), as oracle.py's cases do. `HEADER` holds the header lines
the expressions need.
"""

from decimal import Decimal

import rich
import scopes
from model import Obj, lit

HEADER = "import fail, failIf from lina::Runtime\nns s http://example.com/s\nns t urn:t"
NAMESPACES = {"s": "http://example.com/s", "t": "urn:t"}

KINDS = {}


def kind(name, weight):
    def register(fn):
        KINDS[name] = (weight, fn)
        return fn
    return register


def value(v):
    return ("value", v)


def error(*kinds):
    return ("error", set(kinds))


# Scopes, closures and evaluation order: dyn.eval.order, dyn.eval.laziness,
# dyn.eval.scoping, dyn.eval.functions ----------------------------------------

@kind("scope-eval", 220)
def _scope_eval(r):
    node = scopes.Gen(r).int_expr({}, r.randint(2, 5))
    return scopes.src(node), None, scopes.expected(node)


# Recursion: dyn.eval.recursion -------------------------------------------------

@kind("tailrec", 30)
def _tailrec(r):
    # A self call in tail position, through `if`, `match` or `do`, runs at
    # constant depth: n far above the default depth limit of 10,000.
    n, k = r.randint(10_001, 60_000), r.randint(1, 9)
    annotation = r.choice(["@TailRec() ", "@TailRec ", ""])
    form = r.randrange(4)
    if form == 0:
        body = f"if (n == 0) acc else loop(n - 1, acc + {k})"
        want = n * k
    elif form == 1:
        body = f"match (n) {{ 0 -> acc, m -> loop(m - 1, acc + {k}) }}"
        want = n * k
    elif form == 2:
        body = f"do {{ var m = n - 1 --- if (n <= 0) acc else loop(m, acc + {k}) }}"
        want = n * k
    else:
        body = "if (n <= 0) acc else if ((n mod 2) == 0) loop(n - 1, acc + n) else loop(n - 1, acc)"
        want = sum(range(0, n + 1, 2))
    return f"do {{ {annotation}var loop = (n, acc) -> {body} --- loop({n}, 0) }}", None, value(want)


@kind("recursion", 20)
def _recursion(r):
    # Recursion that adds depth, kept below the depth limit: a call that is
    # not in tail position, and mutual recursion, which always adds depth.
    n = r.randint(0, 2000)
    if r.random() < 0.5:
        return f"do {{ var count = (n) -> if (n == 0) 0 else 1 + count(n - 1) --- count({n}) }}", None, value(n)
    return ("do { var isEven = (n) -> if (n == 0) true else isOdd(n - 1) "
            f"var isOdd = (n) -> if (n == 0) false else isEven(n - 1) --- [isEven({n}), isOdd({n})] }}",
            None, value([n % 2 == 0, n % 2 == 1]))


# Overloads: dyn.eval.overloads -------------------------------------------------

OVERLOAD_TYPES = ["Number", "String", "Boolean", "Null", "Array", "Object", None, "Any", "Number | String"]


def json_type(v):
    if v is None:
        return "Null"
    if isinstance(v, bool):
        return "Boolean"
    if isinstance(v, (int, Decimal)):
        return "Number"
    if isinstance(v, str):
        return "String"
    if isinstance(v, list):
        return "Array"
    return "Object"


def accepts(t, v):
    return t in (None, "Any") or json_type(v) in t.split(" | ")


OVERLOAD_ARGS = [None, True, 0, 7, Decimal("1.5"), "", "a", "12", [], [1], Obj(), Obj([("a", 1)])]


@kind("overload", 60)
def _overload(r):
    # The first declared overload whose parameter count fits and whose types
    # accept the arguments as they are wins; none is LR001 TypeMismatch. The
    # arguments come from the payload, so the checker cannot decide the call.
    decls = []
    for _ in range(r.randint(2, 4)):
        decls.append([r.choice(OVERLOAD_TYPES) for _ in range(r.randint(1, 2))])
    arity = len(r.choice(decls))
    args = [r.choice(OVERLOAD_ARGS) for _ in range(arity)]
    src_decls = " ".join(
        "var f = (" + ", ".join(f"p{j}" + (f": {t}" if t else "") for j, t in enumerate(types)) + f") -> {i}"
        for i, types in enumerate(decls))
    call = ", ".join(f"__V__[{j}]" for j in range(arity))
    want = error("TypeMismatch")
    for i, types in enumerate(decls):
        if len(types) == arity and all(accepts(t, a) for t, a in zip(types, args)):
            want = value(i)
            break
    return f"do {{ {src_decls} --- f({call}) }}", args, want


# Implicit lambdas: dyn.eval.implicit -------------------------------------------

def nums(r, lo=-5, hi=12):
    return [r.randint(lo, hi) for _ in range(r.randint(0, 6))]


@kind("implicit", 80)
def _implicit(r):
    # `$` is the first parameter, `$$` the second and `$$$` the third, with
    # the arity of the function the infix call expects.
    xs, k = nums(r), r.randint(-3, 8)
    form = r.randrange(12)
    if form == 0:
        return f"__V__ map ($ * {lit(k)} + $$)", xs, value([x * k + i for i, x in enumerate(xs)])
    if form == 1:
        return f"__V__ filter ($ > {lit(k)})", xs, value([x for x in xs if x > k])
    if form == 2:
        return f"__V__ filter ($$ < {lit(abs(k))})", xs, value(xs[:abs(k)])
    if form == 3:
        return "__V__ orderBy -$", xs, value(sorted(xs, key=lambda x: -x))
    if form == 4:
        return f"__V__ some ($ > {lit(k)})", xs, value(any(x > k for x in xs))
    if form == 5:
        return f"__V__ every ($ > {lit(k)})", xs, value(all(x > k for x in xs))
    if form == 6:
        groups = [xs[i:i + 2] for i in range(0, len(xs), 2)]
        return f"__V__ map ($ map $ * {lit(k)})", groups, value([[x * k for x in g] for g in groups])
    if form == 7:
        o = Obj((key, r.randint(-5, 9)) for key in r.sample(["a", "b", "c", "d"], r.randint(0, 4)))
        return f"__V__ mapObject ({{($$): $ + $$$}})", o, value(Obj((key, x + i) for i, (key, x) in enumerate(o)))
    if form == 8:
        o = Obj((key, r.randint(-5, 9)) for key in r.sample(["a", "b", "c", "d"], r.randint(0, 4)))
        return f"__V__ filterObject ($ > {lit(k)})", o, value(Obj((key, x) for key, x in o if x > k))
    if form == 9:
        o = Obj((key, r.randint(-5, 9)) for key in r.sample(["a", "b", "c", "d"], r.randint(0, 4)))
        return "__V__ pluck [$$, $, $$$]", o, value([[key, x, i] for i, (key, x) in enumerate(o)])
    if form == 10:
        # `onNull`'s fallback takes no parameters, so its `$` is the outer
        # lambda's.
        ys = [r.choice([None, r.randint(0, 9)]) for _ in range(r.randint(0, 5))]
        return f"__V__ map ($ onNull $$ + {lit(k)})", ys, value([y if y is not None else i + k for i, y in enumerate(ys)])
    return f"__V__ reduce (item, acc = {lit(k)}) -> acc + item", xs, value(k + sum(xs))


# Errors: dyn.errors.model, dyn.errors.catching, dyn.errors.fail ---------------

# (expression, kind, whether `default` replaces the error); `__V__` is "f".
FAILURES = [
    ('("a" + 1)', "TypeMismatch", False),
    ('(1 + true)', "TypeMismatch", False),
    ('(if ("x") 1 else 2)', "TypeMismatch", False),
    ('(null + 1)', "TypeMismatch", True),
    ('({}.zz * 2)', "TypeMismatch", True),
    ('upper(1)', "TypeMismatch", False),
    # The checker cannot see which function `fs[__V__]` is, so the count is
    # checked when the call runs (dyn.eval.functions).
    ('do { var fs = {f: (a) -> a} --- fs[__V__](1, 2) }', "WrongArgumentCount", False),
    ('fromRadixNumber("zz", 2)', "InvalidArgument", False),
    ('toUri("a b")', "InvalidArgument", False),
    ('("x" as Date)', "CoercionFailed", True),
    ('("abc" as Number)', "InvalidNumber", True),
    ('fromBase64("@@")', "InvalidEncoding", True),
    ('(1 / 0)', "DivisionByZero", False),
    ('avg([])', "DivisionByZero", False),
    ('sqrt(-4)', "ArithmeticFailed", False),
    ('zzNotGiven', "UnresolvedReference", False),
    ('{a: 1}.zz!', "MissingValue", False),
    ('{a: null}.a!', "MissingValue", False),
    ('fail("boom")', "UserFailure", False),
    ('(3 failIf ($ > 1))', "UserFailure", False),
    ('read("{", "application/json")', "InvalidData", False),
]


@kind("error-kind", 60)
def _error_kind(r):
    src, kind_name, _ = r.choice(FAILURES)
    return src, "f", error(kind_name)


@kind("error-default", 50)
def _error_default(r):
    # dyn.errors.catching: `default` replaces a coercion error and an error
    # caused by a null operand, and nothing else.
    src, kind_name, caught = r.choice(FAILURES)
    op = r.choice(["default", "??"])
    return f"({src} {op} \"d\")", "f", value("d") if caught else error(kind_name)


@kind("error-orelse", 40)
def _error_orelse(r):
    # `try(f) orElse () -> v` gives the result, also a successful null, or v
    # for any catchable error.
    if r.random() < 0.5:
        src, _, _ = r.choice(FAILURES)
        return f"try(() -> {src}) orElse () -> \"v\"", "f", value("v")
    ok, want = r.choice([("1", 1), ("null", None), ('"x"', "x"), ("[1, 2]", [1, 2])])
    return f"try(() -> {ok}) orElse () -> \"v\"", None, value(want)


@kind("error-record", 40)
def _error_record(r):
    # The `try` record: `success` and `error.kind`; `fail(m)` has the message
    # m, `failIf` its third argument or "the check failed".
    form = r.randrange(5)
    word = r.choice(["boom", "", "no such order", "é😀", "a \"q\""])
    if form == 0:
        return f"do {{ var t = try(() -> fail({lit(word)})) --- [t.success, t.error.kind, t.error.message] }}", None, \
            value([False, "UserFailure", word])
    if form == 1:
        return "do { var t = try(() -> fail()) --- t.error.message }", None, value("")
    n, k = r.randint(-5, 5), r.randint(-5, 5)
    if form == 2:
        want = error("UserFailure") if n > k else value(n)
        return f"failIf({lit(n)}, (v) -> v > {lit(k)}, {lit(word)})", None, want
    if form == 3:
        want = value("the check failed" if n > k else n)
        return f"do {{ var t = try(() -> {lit(n)} failIf ($ > {lit(k)})) --- if (t.success) t.result else t.error.message }}", \
            None, want
    src, kind_name, _ = r.choice(FAILURES)
    return f"do {{ var t = try(() -> {src}) --- [t.success, t.error.kind] }}", "f", value([False, kind_name])


# Values JSON cannot carry: dyn.values, dyn.equality ---------------------------

def other_of_kind(r, a):
    """A second value of `a`'s type: often equal by construction."""
    t = a.type_name
    if t == "DateTime" and r.random() < 0.5:
        # The same instant at another offset.
        offset = r.choice(rich.OFFSETS)
        shifted = a.data.astimezone(rich.dt.timezone(rich.dt.timedelta(minutes=offset)))
        return rich.datetime_v(shifted.date(), shifted.time().replace(tzinfo=None), offset)
    if t == "Time" and r.random() < 0.5:
        clock, offset = a.data
        other = r.choice(rich.OFFSETS)
        seconds = (clock.hour * 3600 + clock.minute * 60 + clock.second + (other - offset) * 60) % 86400
        return rich.time_v(rich.dt.time(seconds // 3600, seconds // 60 % 60, seconds % 60), other)
    if t == "Period" and a.data[0] == "time" and r.random() < 0.5:
        # The same seconds written in another unit.
        seconds = a.data[1]
        text = f"PT{seconds}S" if r.random() < 0.5 else (f"PT{seconds // 60}M" if seconds % 60 == 0 else f"PT{seconds}S")
        return rich.Rich("Period", f"|{text}|", None, ("time", seconds))
    for _ in range(20):
        b = rich.rand_rich(r)
        if b.type_name == t:
            return b
    return other_of_kind_copy(a)


def other_of_kind_copy(a):
    """`a` written out again: a Regex or a lambda is another value."""
    fresh = a.type_name == "Regex" or (a.type_name == "Function" and not isinstance(a.data, str))
    return rich.Rich(a.type_name, a.src, a.json, object() if fresh else a.data)


def json_ok(v):
    return rich.json_form(v) is not rich.NO_JSON


@kind("rich-eq", 70)
def _rich_eq(r):
    # dyn.equality.rules: values of different types are never equal; within
    # a type the rules of each kind. A Regex or Function equals only itself:
    # the same literal written twice gives two values.
    a = rich.rand_rich(r)
    k = r.random()
    if k < 0.3:
        b = rich.rand_rich(r) if r.random() < 0.7 else r.choice([None, 1, "x", True, [], Obj()])
    elif k < 0.5:
        return f"do {{ var v = {a.src} --- [v == v, v != v] }}", None, value([True, False])
    elif k < 0.7:
        same = rich.eq(a, other_of_kind_copy(a))
        return f"[{a.src} == {a.src}, {a.src} != {a.src}]", None, value([same, not same])
    else:
        b = other_of_kind(r, a)
    want = rich.eq(a, b)
    return f"[{a.src} == {rich.src(b)}, {rich.src(b)} == {a.src}]", None, value([want, want])


@kind("rich-similar", 50)
def _rich_similar(r):
    # dyn.equality.similar: `==`, else one side converted to the other's
    # type and compared again; `null ~= "null"` is false.
    a = rich.rand_rich(r)
    if a.type_name in ("Function", "Regex", "Range", "Binary"):
        a = rich.date_v(rich.rand_date(r))
    k = r.random()
    if k < 0.5 and rich.as_string(a) is not None:
        b = rich.as_string(a)
    elif k < 0.7:
        b = r.choice(["x", "", "null", "1", "true", "2024-01-01"])
    else:
        b = other_of_kind(r, a)
    if isinstance(b, rich.Rich) and b.type_name != a.type_name:
        b = rich.as_string(a) or "x"
    want = rich.similar(a, b)
    return f"[{a.src} ~= {rich.src(b)}, {rich.src(b)} ~= {a.src}]", None, value([want, want])


@kind("similar-json", 40)
def _similar_json(r):
    # `~=` on numbers, strings, booleans, null and arrays and objects of them;
    # arrays item by item, objects entry by entry in order.
    pool = [None, True, False, 0, 1, Decimal("1.0"), Decimal("1.50"), -2, "1", "1.0", "1.5", "true", "TRUE",
            "false", "null", "", "x", "-2", "+1", " 1", "1e0", [1], ["1"], [1, 2], ["1", "2"], [True], ["true"],
            Obj(), Obj([("a", 1)]), Obj([("a", "1")]), Obj([("a", None)]), Obj([("a", "null")]), Obj([("b", 1)]),
            Obj([("a", 1), ("b", True)]), Obj([("a", "1.0"), ("b", "true")]), Obj([("b", "true"), ("a", "1")]),
            Obj([("a", 1), ("a", 2)]), Obj([("a", "1"), ("a", "2")]), Obj([("a", "2"), ("a", "1")]),
            Obj([("a", [1, Obj([("c", False)])])]), Obj([("a", ["1", Obj([("c", "false")])])]), [Obj([("a", "1")])]]
    a, b = r.choice(pool), r.choice(pool)
    want = rich.similar(a, b)
    return f"[__V__[0] ~= __V__[1], __V__[1] ~= __V__[0]]", [a, b], value([want, want])


@kind("rich-type", 60)
def _rich_type(r):
    # dyn.values: every value has exactly one type; a Range is no Array and a
    # Uri no String. `typeOf(v)` is that type, and writes as its name.
    a = rich.rand_rich(r)
    t = r.choice(rich.TYPE_NAMES + ["Uri", "SimpleType", a.type_name, a.type_name])
    if r.random() < 0.3:
        t = f"{t} | {r.choice(rich.TYPE_NAMES)}"
    return f"[{a.src} is {t}, typeOf({a.src}) as String]", None, value([rich.conforms(a, t), a.type_name])


@kind("rich-json", 50)
def _rich_json(r):
    # The JSON form of values without a JSON type (rich.py), inside arrays
    # and objects too.
    items = [rich.rand_rich(r) for _ in range(r.randint(1, 3))]
    items = [v for v in items if json_ok(v)] or [rich.date_v(rich.rand_date(r))]
    if r.random() < 0.5:
        return "[" + ", ".join(v.src for v in items) + "]", None, value([v.json for v in items])
    o = Obj((f"k{i}", v) for i, v in enumerate(items))
    return rich.src(o), None, value(Obj((key, v.json) for key, v in o))


@kind("range", 40)
def _range(r):
    # dyn.values.range: `a to b` counts up or down, inclusive; a Range acts
    # as an array for selectors and collection functions.
    a, b = r.randint(-4, 8), r.randint(-4, 8)
    items = rich.range_v(a, b).data
    src = rich.range_v(a, b).src
    form = r.randrange(5)
    if form == 0:
        return f"{src} map $ * 2", None, value([x * 2 for x in items])
    if form == 1:
        return f"[sizeOf({src}), {src}[0], {src}[-1]]", None, value([len(items), items[0], items[-1]])
    if form == 2:
        i, j = sorted([r.randint(0, len(items) - 1), r.randint(0, len(items) - 1)])
        return f"{src}[{i} to {j}]", None, value(items[i:j + 1])
    if form == 3:
        return f"[{src} == {lit(items)}, {src} is Array, {src} == {src}]", None, value([False, False, True])
    return f"sum({src})", None, value(sum(items))


# Keys: dyn.values.keys -----------------------------------------------------------

KEY_NAMES = ["a", "b", "item"]
ATTRIBUTES = [(), (("id", "7"),), (("id", "8"),), (("id", "7"), ("kind", "x"))]


def rand_key(r):
    prefix = r.choice(["", "", "s", "t"])
    return prefix, rich.Key(r.choice(KEY_NAMES), NAMESPACES.get(prefix, ""), r.choice(ATTRIBUTES))


def key_text(prefix, key):
    text = (f"{prefix}#" if prefix else "") + key.name
    if key.attrs:
        text += " @(" + ", ".join(f"{n}: {lit(v)}" for n, v in key.attrs) + ")"
    return text


def obj_text(members):
    return "{" + ", ".join(f"{key_text(p, k)}: {lit(v)}" for (p, k), v in members) + "}"


def key_eq(a, b):
    return a.name == b.name and a.uri == b.uri and a.attrs == b.attrs


@kind("keys", 60)
def _keys(r):
    # dyn.values.keys: only a plain key equals a String. Similarity and
    # conversion to String use the local name even on a qualified key.
    members = [(rand_key(r), r.randint(0, 9)) for _ in range(r.randint(1, 3))]
    o = obj_text(members)
    i = r.randrange(len(members))
    (prefix, key), v = members[i]
    form = r.randrange(6)
    if form == 5:
        # dyn.equality.similar: keys as `==` compares them, values with `~=`.
        other = [((p, k), str(x) if r.random() < 0.5 else x) for (p, k), x in members]
        j = r.randrange(len(other))
        if r.random() < 0.4:
            other[j] = (rand_key(r), other[j][1])
        same = all(key_eq(ka, kb) and str(x) == str(y) for ((_, ka), x), ((_, kb), y) in zip(members, other))
        return f"[{o} ~= {obj_text(other)}, {obj_text(other)} ~= {o}]", None, value([same, same])
    if form == 0:
        k, name = f"keysOf({o})[{i}]", lit(key.name)
        plain = not key.uri and not key.attrs
        return (f"[{k} == {name}, {name} == {k}, {k} ~= {name}, {name} ~= {k}, {k} as String]",
                None, value([plain, plain, True, True, key.name]))
    if form == 1:
        return f"keysOf({o})[{i}].#", None, value(key.uri or None)
    if form == 2:
        return f"keysOf({o})[{i}].@", None, value(Obj(key.attrs) if key.attrs else None)
    if form == 3:
        other = [((p, k), x) for (p, k), x in members]
        j = r.randrange(len(other))
        if r.random() < 0.6:
            other[j] = (rand_key(r), other[j][1])
        same = all(key_eq(ka, kb) and x == y for ((_, ka), x), ((_, kb), y) in zip(members, other))
        return f"{o} == {obj_text(other)}", None, value(same)
    # `.#name` selects by local name in any namespace, `ns#name` by both.
    name = r.choice(KEY_NAMES)
    p = r.choice(["", "s", "t"])
    uri = NAMESPACES.get(p, "")
    found = [x for (_, k), x in members if k.name == name and (not p or k.uri == uri)]
    sel = f"{p}#{name}" if p else name
    return f"{o}.*{sel}", None, value(found or None)
