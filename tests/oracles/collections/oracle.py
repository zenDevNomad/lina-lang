"""The collections oracle: Lina's array and object functions and operators
against a Python model of Lina's specification (see ../README.md).

The model follows docs/spec/dynamic.md (objects 4.2.1, the collection
operators 4.2.8, null 4.3, equality 4.4, ordering 4.5, no implicit
conversions 4.7.1) and the signatures and descriptions of
docs/reference/stdlib.md. Where a rule is only pinned down by the
conformance corpus (docs/spec/README.md 0.1), the comment names the corpus
case. An object is a list of (key, value) pairs, never a dict: keys keep
their order and may repeat.

Operands reach Lina, and results come back, as Lina literals
(`application/lina`), so that dates and repeated keys survive the trip
(lina_values.py). `--count` is the total number of cases, shared out over
the kinds by weight.
"""

import sys
from decimal import Decimal
from functools import cmp_to_key
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
from common import Oracle  # noqa: E402
from lina_values import Key, Obj, Tmp, TypeName, batch, show, type_name  # noqa: E402

oracle = Oracle(default_count=3000, description=__doc__)
R = oracle.random
D = Decimal


# The model ------------------------------------------------------------------


class LinaError(Exception):
    def __init__(self, *kinds):
        super().__init__(*kinds)
        self.kinds = kinds


def mismatch():
    # dynamic.md#dyn.coercion.implicit: a value of the wrong type for an
    # operator, a criteria result or a builtin parameter is LR001 TypeMismatch.
    raise LinaError("TypeMismatch")


class Fails:
    """The case must fail with one of `kinds`."""

    def __init__(self, *kinds):
        self.kinds = kinds

    def __repr__(self):
        return "error " + "/".join(self.kinds)


def expect(thunk):
    try:
        return thunk()
    except LinaError as error:
        return Fails(*error.kinds)


def is_text(v):
    # dynamic.md#dyn.coercion.implicit: only a String, or a Key standing for
    # its name, is text.
    return isinstance(v, str)


def is_array(v):
    return isinstance(v, list)


def is_obj(v):
    return isinstance(v, Obj)


def is_num(v):
    return isinstance(v, Decimal)


def eq(a, b):
    """`==`, dynamic.md#dyn.equality.rules."""
    # A Key equals a String of its local name.
    if is_text(a) and is_text(b):
        return str(a) == str(b)
    ta, tb = type_name(a), type_name(b)
    # Values of different types are not equal; a Date never equals a DateTime.
    if ta != tb:
        return False
    if a is None:
        return True
    if ta in ("Boolean", "Number"):
        # Numbers compare by numeric value, ignoring scale.
        return a == b
    if ta == "Array":
        return len(a) == len(b) and all(eq(x, y) for x, y in zip(a, b))
    if ta == "Object":
        # The same members in the same order, keys and values; duplicates count.
        return len(a.items) == len(b.items) and all(
            str(ka) == str(kb) and eq(va, vb) for (ka, va), (kb, vb) in zip(a.items, b.items))
    if isinstance(a, Tmp):
        # DateTimes compare by instant.
        return a.instant == b.instant
    if ta == "Type":
        return a.name == b.name
    raise TypeError(ta)


# dynamic.md#dyn.ordering: the types that order, and which order together.
# Dates and date-times order together (a Date counts as its start of day in
# UTC); a Key compares as its local name, also with a String.
ORDER_GROUP = {"Number": "number", "String": "text", "Key": "text", "Boolean": "boolean",
               "Date": "time", "DateTime": "time", "LocalDateTime": "time"}


def compare(a, b):
    """`<` as a three-way comparison, dynamic.md#dyn.ordering. Any other pair
    of types, null, arrays and objects fail with TypeMismatch."""
    ga, gb = ORDER_GROUP.get(type_name(a)), ORDER_GROUP.get(type_name(b))
    if ga is None or ga != gb:
        mismatch()
    if ga == "time":
        a, b = a.instant, b.instant
    elif ga == "text":
        a, b = str(a), str(b)  # by code point, as Python compares
    return (a > b) - (a < b)


def check_ordered(values):
    """dynamic.md#dyn.ordering: orderBy's criteria values, and the items of
    max and min, must all be of one ordered type."""
    groups = {ORDER_GROUP.get(type_name(v)) for v in values}
    if None in groups or len(groups) > 1:
        mismatch()


def need_bool(v):
    # dynamic.md#dyn.coercion.implicit: criteria results (filter, every,
    # some, …) take a Boolean and nothing else.
    if not isinstance(v, bool):
        mismatch()
    return v


def need_whole(n):
    # dynamic.md#dyn.strings: fractional indexes, counts and sizes passed to
    # functions are errors; dyn.errors.model names the kind InvalidArgument.
    if not is_num(n):
        mismatch()
    if n != n.to_integral_value():
        raise LinaError("InvalidArgument")
    return int(n)


def arith(x):
    """An operand of `%` or unary `-`: a Number (an index is one); a Key or
    any other value is a TypeMismatch (dynamic.md#dyn.coercion.implicit)."""
    if isinstance(x, bool) or not isinstance(x, (int, Decimal)):
        mismatch()
    return x


def member(o, key):
    """`o.key`: the value of the first member with that key (dyn.values.objects)."""
    if o is None:
        return None
    for k, v in o.items:
        if k == key:
            return v
    return None


# Values -----------------------------------------------------------------------

STRINGS = ["a", "b", "c", "A", "Z", "ab", "", "1", "true", "é", "a b", "ba"]
KEYS = ["a", "b", "c", "k", "1"]


def number():
    roll = R.random()
    if roll < 0.6:
        return D(R.randint(-3, 12))
    if roll < 0.8:
        return D(f"{R.randint(-3, 9)}.5")
    return D(f"{R.randint(0, 9)}.0")  # equal to an integer, with another scale


def string():
    return R.choice(STRINGS)


def date():
    return Tmp(f"2024-01-0{R.randint(1, 4)}")


def date_time():
    hour = R.choice(["00", "00", "10"])
    offset = R.choice(["Z", "Z", "+02:00"])
    return Tmp(f"2024-01-0{R.randint(1, 4)}T{hour}:00:00{offset}")


SCALARS = [(number, 5), (string, 4), (lambda: R.choice([True, False]), 2), (lambda: None, 1),
           (date, 1), (date_time, 1)]


def scalar():
    return R.choices([g for g, _ in SCALARS], [w for _, w in SCALARS])[0]()


def value(depth=2):
    roll = R.random()
    if depth > 0 and roll < 0.15:
        return array(lambda: value(depth - 1), 0, 4)
    if depth > 0 and roll < 0.3:
        return obj(lambda: value(depth - 1), 0, 4)
    return scalar()


def array(gen=value, low=0, high=6):
    return [gen() for _ in range(R.randint(low, high))]


def obj(gen=value, low=0, high=5):
    return Obj([(R.choice(KEYS), gen()) for _ in range(R.randint(low, high))])


def time_point():
    """A Date or a DateTime, which order with each other
    (dynamic.md#dyn.ordering)."""
    return R.choice([date, date_time])()


def homogeneous():
    """An array of one ordered type, sometimes with a stranger in it."""
    gen = R.choice([number, string, lambda: R.choice([True, False]), time_point])
    items = array(gen, 0, 7)
    if items and R.random() < 0.15:
        items.insert(R.randrange(len(items) + 1), R.choice([None, scalar(), [D(1)], Obj([("a", D(1))])]))
    return items


def wrong(*keep):
    """A value of a kind that none of `keep` ("array", "object", "string",
    "null") names."""
    pool = [("number", number), ("boolean", lambda: R.choice([True, False])), ("date", date),
            ("array", array), ("object", obj), ("string", string), ("null", lambda: None)]
    return R.choice([g for name, g in pool if name not in keep])()


KIND_OF = {list: "array", Obj: "object", str: "string"}


def subject(main, *also):
    """Mostly `main()`; sometimes null or of a wrong kind. `also` names the
    other kinds the function takes."""
    roll = R.random()
    if roll < 0.07:
        return None
    made = main()
    if roll < 0.17:
        return wrong("null", KIND_OF[type(made)], *also)
    return made


# Kinds ------------------------------------------------------------------------
# Each generator returns (expression, operands, expected). `__V__` is the
# operands.

KINDS = {}


def kind(name, weight=1):
    def register(function):
        KINDS[name] = (function, weight)
        return function
    return register


# Transforming arrays --------------------------------------------------------

def mixed():
    return array(value, 0, 6)




def bools():
    """Booleans, sometimes with another value among them."""
    items = array(lambda: R.choice([True, False]), 0, 6)
    if R.random() < 0.4:
        items.insert(R.randrange(len(items) + 1), R.choice([None, D(1), "true", [True]]))
    return items




def over_array(xs, each):
    """dynamic.md#dyn.null.propagate: the core collection transforms give
    null on null; any other non-array is a TypeMismatch (no overload fits,
    corpus core/map-object-input-error, core/map-string-input-error)."""
    if xs is None:
        return None
    if not is_array(xs):
        mismatch()
    return each(xs)


@kind("map", 3)
def _():
    source, f = R.choice([
        ("(x, i) -> [i, x]", lambda x, i: [D(i), x]),
        ("(x) -> typeOf(x)", lambda x, i: TypeName(type_name(x))),
    ])
    xs = subject(mixed)
    return f"__V__ map {source}", xs, expect(lambda: over_array(xs, lambda xs: [f(x, D(i)) for i, x in enumerate(xs)]))


@kind("filter", 3)
def _():
    choice = R.random()
    if choice < 0.2:
        # stdlib filter(text, …): the characters for which the criteria holds.
        s = R.choice(STRINGS) + R.choice(STRINGS)
        return ('__V__ filter (c, i) -> c != "a" && i != 1', s,
                "".join(c for i, c in enumerate(s) if c != "a" and i != 1))
    if choice < 0.6:
        source, f, xs = "(x) -> x", lambda x, i: x, subject(bools, "string")
    else:
        source, f, xs = ("(x, i) -> typeOf(x) == String || i % 3 == 0",
                         lambda x, i: type_name(x) == "String" or i % 3 == 0, subject(mixed, "string"))

    def run():
        if is_text(xs):
            return "".join(c for i, c in enumerate(xs) if need_bool(f(c, D(i))))
        return over_array(xs, lambda xs: [x for i, x in enumerate(xs) if need_bool(f(x, D(i)))])
    return f"__V__ filter {source}", xs, expect(run)


def arrays_of_arrays():
    items = array(lambda: array(scalar, 0, 3), 0, 5)
    if items and R.random() < 0.3:
        items.insert(R.randrange(len(items) + 1), R.choice([None, D(2), "a", Obj([("a", D(1))])]))
    return items




@kind("flat-map", 2)
def _():
    if R.random() < 0.5:
        source, f, xs = "(x, i) -> [i, x]", lambda x, i: [D(i), x], subject(mixed)
    else:
        source, f, xs = "(x) -> x", lambda x, i: x, subject(arrays_of_arrays)

    def each(xs):
        out = []
        for i, x in enumerate(xs):
            result = f(x, D(i))
            # corpus core/flatmap-non-array-result: the function must give an Array.
            if not is_array(result):
                mismatch()
            out += result
        return out
    return f"__V__ flatMap {source}", xs, expect(lambda: over_array(xs, each))


@kind("reduce", 2)
def _():
    initial = R.random() < 0.5
    xs = R.choice([subject(mixed), R.choice(STRINGS) + R.choice(STRINGS)])
    source = "(x, acc = \"s\") -> [acc, x]" if initial else "(x, acc) -> [acc, x]"

    def run():
        if xs is None:
            return None
        if is_text(xs):
            items = list(xs)  # stdlib reduce(text, …): the characters
        elif is_array(xs):
            items = xs
        else:
            mismatch()
        if initial:
            # corpus core/reduce-empty-with-initial: an empty array gives the
            # initial accumulator.
            acc = "s"
        elif not items:
            return None  # corpus core/reduce-empty-no-initial
        else:
            # corpus core/reduce-dollar-dollar-first: the first item seeds it.
            acc, items = items[0], items[1:]
        for x in items:
            acc = [acc, x]
        return acc
    return f"__V__ reduce {source}", xs, expect(run)


def strings():
    items = array(string, 0, 7)
    if items and R.random() < 0.25:
        items.insert(R.randrange(len(items) + 1), R.choice([None, D(1), True, date()]))
    return items




def group(pairs, build):
    """pairs: (criteria result, item). Groups in the order each key first
    appears (corpus core/groupby-key-order); a key must be text
    (dynamic.md#dyn.coercion.implicit: the result of a groupBy criterion)."""
    groups = []
    for key, item in pairs:
        if not is_text(key):
            mismatch()
        for name, items in groups:
            if name == key:
                items.append(item)
                break
        else:
            groups.append((str(key), [item]))
    return Obj([(name, build(items)) for name, items in groups])


def by_shape(subject_value, on_array, on_object, on_text=None):
    """groupBy, orderBy and distinctBy take an array (the function gets the
    item and its index), an object (the value and its key) and, for
    groupBy, a string (each character and its index); null gives null
    (dynamic.md#dyn.null.propagate). Anything else is a TypeMismatch."""
    if subject_value is None:
        return None
    if is_array(subject_value):
        return on_array(subject_value)
    if is_obj(subject_value):
        return on_object(subject_value.items)
    if on_text and is_text(subject_value):
        return on_text(subject_value)
    mismatch()


@kind("group-by", 4)
def _():
    choice = R.random()
    if choice < 0.15:
        source, f, xs = "(c) -> c", lambda x, i: x, "".join(R.choice("abcab") for _ in range(R.randint(0, 7)))
    else:
        source, f, xs = R.choice([
            ("(v, k) -> k", lambda v, k: k, lambda: subject(obj)),
            ("(v, k) -> typeOf(v) as String", lambda v, k: type_name(v), lambda: subject(obj, "array")),
            ("(x, i) -> typeOf(x) as String", lambda x, i: type_name(x), lambda: subject(mixed, "string", "object")),
            ("(x) -> x", lambda x, i: x, lambda: subject(strings, "string", "object")),
            ('(x, i) -> if (i % 2 == 0) "even" else "odd"', lambda x, i: "even" if arith(i) % 2 == 0 else "odd",
             lambda: subject(mixed, "string")),
        ])
        xs = xs()
    # stdlib groupBy: an array gives groups of items, an object groups of
    # members, a string groups of characters joined (corpus core/groupby-string).
    return f"__V__ groupBy {source}", xs, expect(lambda: by_shape(
        xs,
        lambda items: group([(f(x, D(i)), x) for i, x in enumerate(items)], list),
        lambda members: group([(f(v, k), (k, v)) for k, v in members], Obj),
        lambda text: group([(f(c, D(i)), c) for i, c in enumerate(text)], "".join)))


def records():
    """Objects {k, id}: ties in `k` show whether a sort is stable."""
    gen = R.choice([lambda: D(R.randint(0, 3)), lambda: R.choice("abc"), time_point])
    items = []
    size = R.randint(0, 6)
    for i in range(size):
        if R.random() < 0.06:
            items.append(Obj([("id", D(i))]))  # no `k`: the criteria is null
        else:
            items.append(Obj([("k", gen()), ("id", D(i))]))
    return items




def order(items, criteria):
    """dynamic.md#dyn.ordering: orderBy is stable and ascending, and its
    criteria values must all be of one ordered type."""
    keyed = [(criteria(item, D(i)), item) for i, item in enumerate(items)]
    check_ordered([k for k, _ in keyed])
    keyed.sort(key=cmp_to_key(lambda a, b: compare(a[0], b[0])))
    return [item for _, item in keyed]


@kind("order-by", 4)
def _():
    source, f, xs = R.choice([
        ("(v, k) -> k", lambda v, k: k, lambda: subject(lambda: obj(value, 0, 6))),
        ("(v) -> v", lambda v, k: v, lambda: subject(lambda: obj(number, 0, 6))),
        ("(x) -> x", lambda x, i: x, lambda: subject(lambda: homogeneous())),
        ("(x) -> x", lambda x, i: x, lambda: subject(lambda: homogeneous())),
        ("(x) -> x.k", lambda x, i: member(x, "k"), lambda: subject(records, "object")),
        ("(x, i) -> -i", lambda x, i: D(-arith(i)), lambda: subject(mixed)),
    ])
    xs = xs()
    # dynamic.md#dyn.ordering: objects are sorted by member.
    return f"__V__ orderBy {source}", xs, expect(lambda: by_shape(
        xs,
        lambda items: order(items, f),
        lambda members: Obj(order(members, lambda kv, i: f(kv[1], kv[0])))))


@kind("order-by-date-mix")
def _():
    # dynamic.md#dyn.ordering: a Date and a DateTime can be ordered (a Date
    # counts as its start of day in UTC), and orderBy uses that comparison.
    xs = [R.choice([date, date_time])() for _ in range(R.randint(2, 6))]
    if all(x.kind == xs[0].kind for x in xs):
        xs[0] = date() if xs[0].kind == "DateTime" else date_time()
    return "__V__ orderBy (x) -> x", xs, expect(lambda: order(xs, lambda x, i: x))


@kind("order-by-one-unordered")
def _():
    # dynamic.md#dyn.ordering: every criteria value must have an order, also
    # that of a single item.
    xs = [R.choice([None, [D(1)], Obj([("a", D(1))])])]
    return "__V__ orderBy (x) -> x", xs, expect(lambda: order(xs, lambda x, i: x))


def distinct(items, criteria):
    """stdlib distinctBy: removes the items whose criteria result repeats,
    by `==` (corpus core/distinctby-mixed-types); the first stays."""
    seen, out = [], []
    for i, item in enumerate(items):
        key = criteria(item, D(i))
        if not any(eq(key, s) for s in seen):
            seen.append(key)
            out.append(item)
    return out


@kind("distinct-by", 3)
def _():
    source, f, xs = R.choice([
        ("(v, k) -> v", lambda v, k: v,
         lambda: subject(lambda: obj(lambda: R.choice([number(), string(), [D(1)], [D("1.0")], None]), 0, 6))),
        ("(v, k) -> k", lambda v, k: k, lambda: subject(obj)),
        ("(x) -> x", lambda x, i: x,
         lambda: subject(lambda: array(lambda: R.choice([scalar(), scalar(), [D(1)], [D("1.0")], Obj([("a", D(1))])]), 0, 7))),
        ("(x, i) -> typeOf(x)", lambda x, i: TypeName(type_name(x)), lambda: subject(mixed)),
    ])
    xs = xs()
    return f"__V__ distinctBy {source}", xs, expect(lambda: by_shape(
        xs,
        lambda items: distinct(items, f),
        lambda members: Obj(distinct(members, lambda kv, i: f(kv[1], kv[0])))))


@kind("flatten", 2)
def _():
    xs = subject(arrays_of_arrays)

    def each(xs):
        out = []
        # stdlib flatten: removes one level; an item that is not an array
        # stays as it is (corpus core/flatten-mixed-scalars, flatten-with-nulls).
        for x in xs:
            out += x if is_array(x) else [x]
        return out
    return "flatten(__V__)", xs, expect(lambda: over_array(xs, each))


@kind("zip", 2)
def _():
    a, b = subject(mixed), subject(mixed)

    def run():
        # stdlib zip: no null overload ("Null first argument: fails").
        if not is_array(a) or not is_array(b):
            mismatch()
        return [[x, y] for x, y in zip(a, b)]
    return "zip(__V__[0], __V__[1])", [a, b], expect(run)


def rows():
    return array(lambda: array(scalar, 0, 3), 0, 5)


@kind("unzip", 2)
def _():
    xs = subject(rows)

    def run():
        if not is_array(xs):
            mismatch()
        # corpus core/unzip-scalar-items-error: every item must be an array;
        # core/unzip-uneven: as many rows as the shortest item has.
        if any(not is_array(x) for x in xs):
            mismatch()
        if not xs:
            return []
        return [[x[j] for x in xs] for j in range(min(len(x) for x in xs))]
    return "unzip(__V__)", xs, expect(run)


@kind("unzip-item-kind")
def _():
    xs = rows()
    xs.insert(R.randrange(len(xs) + 1), R.choice([None, D(2), "a", Obj([("a", D(1))])]))
    # corpus core/unzip-scalar-items-error: every item must be an array.
    # dyn.errors.model: a value of the wrong type is TypeMismatch.
    return "unzip(__V__)", xs, Fails("TypeMismatch")


def needle(xs):
    """An item of `xs`, an item equal by value in another form, or another value."""
    roll = R.random()
    if is_array(xs) and xs and roll < 0.6:
        item = R.choice(xs)
        if is_num(item) and R.random() < 0.3:
            return item + D("0.0")
        return item
    return scalar()


def index_subject():
    roll = R.random()
    if roll < 0.1:
        return None
    if roll < 0.18:
        return R.choice([D(3), True, obj()])
    return array(lambda: R.choice([scalar(), scalar(), [D(1)], Obj([("a", D(1))])]), 0, 7)


@kind("index-of", 2)
def _():
    xs = index_subject()
    x = needle(xs)

    def run():
        # stdlib indexOf: the first index of an item equal to it, or -1;
        # indexOf(null, …) is -1.
        if xs is None:
            return D(-1)
        if not is_array(xs):
            mismatch()
        return D(next((i for i, item in enumerate(xs) if eq(item, x)), -1))
    return "indexOf(__V__[0], __V__[1])", [xs, x], expect(run)


@kind("last-index-of")
def _():
    xs = index_subject()
    x = needle(xs)

    def run():
        if xs is None:
            return D(-1)
        if not is_array(xs):
            mismatch()
        found = [i for i, item in enumerate(xs) if eq(item, x)]
        return D(found[-1] if found else -1)
    return "lastIndexOf(__V__[0], __V__[1])", [xs, x], expect(run)


@kind("find", 2)
def _():
    xs = index_subject()
    x = needle(xs)

    def run():
        # stdlib find: the indexes of every occurrence; `null find x` is []
        # (dynamic.md#dyn.null.propagate).
        if xs is None:
            return []
        if not is_array(xs):
            mismatch()
        return [D(i) for i, item in enumerate(xs) if eq(item, x)]
    return "__V__[0] find __V__[1]", [xs, x], expect(run)


@kind("contains")
def _():
    xs = index_subject()
    x = needle(xs)

    def run():
        # `null contains x` is false (dynamic.md#dyn.null.propagate).
        if xs is None:
            return False
        if not is_array(xs):
            mismatch()
        return any(eq(item, x) for item in xs)
    return "__V__[0] contains __V__[1]", [xs, x], expect(run)


IS_NUMBER = ("(x) -> typeOf(x) == Number", lambda x: type_name(x) == "Number")
RAW = ("(x) -> x", lambda x: x)


def criteria_subject():
    source, f = R.choice([IS_NUMBER, RAW])
    return source, f, subject(bools if f is RAW[1] else mixed)


@kind("some", 2)
def _():
    source, f, xs = criteria_subject()

    def run():
        # stdlib Arrays::some: false for an empty array or null. The items
        # are tried in order up to the first that holds.
        if xs is None:
            return False
        if not is_array(xs):
            mismatch()
        return any(need_bool(f(x)) for x in xs)
    return f"Arrays::some(__V__, {source})", xs, expect(run)


@kind("every", 2)
def _():
    source, f, xs = criteria_subject()

    def run():
        # stdlib Arrays::every: true for an empty array or null.
        if xs is None:
            return True
        if not is_array(xs):
            mismatch()
        return all(need_bool(f(x)) for x in xs)
    return f"Arrays::every(__V__, {source})", xs, expect(run)


@kind("count-by", 2)
def _():
    source, f, xs = criteria_subject()
    return (f"Arrays::countBy(__V__, {source})", xs,
            expect(lambda: over_array(xs, lambda xs: D(sum(1 for x in xs if need_bool(f(x)))))))


@kind("partition", 2)
def _():
    source, f, xs = criteria_subject()

    def each(xs):
        results = [need_bool(f(x)) for x in xs]
        return Obj([("success", [x for x, r in zip(xs, results) if r]),
                    ("failure", [x for x, r in zip(xs, results) if not r])])
    return f"Arrays::partition(__V__, {source})", xs, expect(lambda: over_array(xs, each))


@kind("first-with")
def _():
    xs = subject(mixed)

    def each(xs):
        for i, x in enumerate(xs):
            if type_name(x) == "Number" and i > 0:
                return x
        return None
    return "Arrays::firstWith(__V__, (x, i) -> typeOf(x) == Number && i > 0)", xs, expect(lambda: over_array(xs, each))


@kind("index-where")
def _():
    source, f, xs = criteria_subject()

    def each(xs):
        for i, x in enumerate(xs):
            if need_bool(f(x)):
                return D(i)
        return D(-1)
    return f"Arrays::indexWhere(__V__, {source})", xs, expect(lambda: over_array(xs, each))


def leading(xs, f):
    n = 0
    while n < len(xs) and need_bool(f(xs[n])):
        n += 1
    return n


@kind("take-while")
def _():
    source, f, xs = criteria_subject()
    return (f"Arrays::takeWhile(__V__, {source})", xs,
            expect(lambda: over_array(xs, lambda xs: xs[:leading(xs, f)])))


@kind("drop-while")
def _():
    source, f, xs = criteria_subject()
    return (f"Arrays::dropWhile(__V__, {source})", xs,
            expect(lambda: over_array(xs, lambda xs: xs[leading(xs, f):])))


@kind("split-where")
def _():
    source, f, xs = criteria_subject()

    def each(xs):
        # stdlib splitWhere: before the first item for which it holds.
        n = len(xs)
        for i, x in enumerate(xs):
            if need_bool(f(x)):
                n = i
                break
        return Obj([("l", xs[:n]), ("r", xs[n:])])
    return f"Arrays::splitWhere(__V__, {source})", xs, expect(lambda: over_array(xs, each))


def count_for(xs):
    roll = R.random()
    n = len(xs) if is_array(xs) else 3
    if roll < 0.08:
        return D(R.randint(0, 3)) + D("0.5")
    if roll < 0.12:
        return R.choice(["1", None, True])
    return D(R.randint(-2, n + 2))


def counted(xs, counts, each, minimum=None):
    """Arrays::take, drop, slice, splitAt, divideBy: a null array gives null
    whatever the other arguments are (corpus arrays/null-first-argument).
    When several arguments are wrong, the specification does not say which
    is reported first, so any of their errors passes."""
    if xs is None:
        return None
    kinds = [] if is_array(xs) else ["TypeMismatch"]
    for n in counts:
        try:
            if need_whole(n) < (minimum if minimum is not None else -10**9):
                raise LinaError("InvalidArgument")
        except LinaError as error:
            kinds += error.kinds
    if kinds:
        raise LinaError(*kinds)
    return each(xs)


@kind("slice", 2)
def _():
    xs = subject(mixed)
    a, b = count_for(xs), count_for(xs)

    def each(xs):
        start, until = need_whole(a), need_whole(b)
        # stdlib Arrays::slice: the bounds are limited to the array
        # (corpus arrays/slice-out-of-range).
        start, until = max(0, min(start, len(xs))), max(0, min(until, len(xs)))
        return xs[start:until]
    return "Arrays::slice(__V__[0], __V__[1], __V__[2])", [xs, a, b], expect(lambda: counted(xs, [a, b], each))


@kind("take")
def _():
    xs = subject(mixed)
    n = count_for(xs)
    # corpus arrays/take-out-of-range: a negative count takes nothing.
    return ("Arrays::take(__V__[0], __V__[1])", [xs, n],
            expect(lambda: counted(xs, [n], lambda xs: xs[:max(0, need_whole(n))])))


@kind("drop")
def _():
    xs = subject(mixed)
    n = count_for(xs)
    # corpus arrays/drop-out-of-range: a negative count drops nothing.
    return ("Arrays::drop(__V__[0], __V__[1])", [xs, n],
            expect(lambda: counted(xs, [n], lambda xs: xs[max(0, need_whole(n)):])))


@kind("split-at")
def _():
    xs = subject(mixed)
    n = count_for(xs)

    def each(xs):
        at = max(0, min(need_whole(n), len(xs)))  # corpus arrays/splitat-out-of-range
        return Obj([("l", xs[:at]), ("r", xs[at:])])
    return "Arrays::splitAt(__V__[0], __V__[1])", [xs, n], expect(lambda: counted(xs, [n], each))


@kind("divide-by")
def _():
    xs = subject(mixed)
    n = count_for(xs)

    def each(xs):
        size = need_whole(n)
        # stdlib Arrays::divideBy: a whole number of at least 1;
        # dyn.errors.model: "a size below 1" is InvalidArgument.
        if size < 1:
            raise LinaError("InvalidArgument")
        return [xs[i:i + size] for i in range(0, len(xs), size)]
    return "Arrays::divideBy(__V__[0], __V__[1])", [xs, n], expect(lambda: counted(xs, [n], each, minimum=1))


def position(i, n):
    return i + n if i < 0 else i


@kind("range-select", 2)
def _():
    xs = R.choice([mixed, mixed, lambda: R.choice(STRINGS) + R.choice(STRINGS), obj, number])()
    n = len(xs) if isinstance(xs, (list, str)) else 3
    a, b = R.randint(-n - 1, n), R.randint(-n - 1, n)

    def run():
        # corpus language/sel-object-range-error; dynamic.md#dyn.coercion.implicit (`42[0]`).
        if not isinstance(xs, (list, str)):
            mismatch()
        i, j = position(a, len(xs)), position(b, len(xs))
        # dynamic.md#dyn.strings: out of range gives null (corpus
        # language/sel-range-out-of-bounds: also when only one end is out).
        if not (0 <= i < len(xs) and 0 <= j < len(xs)):
            return None
        # A reversed range reverses (corpus language/sel-range-reverse).
        return xs[i:j + 1] if i <= j else xs[j:i + 1][::-1]
    return f"__V__[{a} to {b}]", xs, expect(run)


@kind("range-select-null")
def _():
    # dynamic.md#dyn.null.propagate: "a selector applied to the null result
    # of another selection (`payload.missing[0 to 2]`) gives null"; here the
    # selection `payload[n]` finds an item that is null.
    a, b = R.randint(-2, 2), R.randint(-2, 2)
    return f"__V__[{a} to {b}]", None, None


@kind("index-select")
def _():
    xs = R.choice([mixed, mixed, obj, lambda: R.choice(STRINGS) + R.choice(STRINGS), lambda: None])()
    n = len(xs.items) if is_obj(xs) else len(xs) if isinstance(xs, (list, str)) else 2
    a = R.randint(-n - 1, n)

    def run():
        if xs is None:
            return None
        items = [v for _, v in xs.items] if is_obj(xs) else xs  # `o[n]`: the n-th member's value (4.2.1)
        i = position(a, len(items))
        # dynamic.md#dyn.strings: negative indices count from the end; out of range is null.
        return items[i] if 0 <= i < len(items) else None
    return f"__V__[{a}]", xs, expect(run)


def extreme(xs, sign):
    # stdlib max, min: no null overload ("Null first argument: fails").
    if not is_array(xs):
        mismatch()
    # dynamic.md#dyn.ordering: null for [], else every item of one ordered type.
    if not xs:
        return None
    check_ordered(xs)
    best = xs[0]
    for x in xs[1:]:
        if compare(x, best) * sign > 0:
            best = x
    return best


@kind("max", 2)
def _():
    xs = subject(homogeneous)
    return "max(__V__)", xs, expect(lambda: extreme(xs, 1))


@kind("min", 2)
def _():
    xs = subject(homogeneous)
    return "min(__V__)", xs, expect(lambda: extreme(xs, -1))


@kind("max-min-one-unordered")
def _():
    # dynamic.md#dyn.ordering: max and min need items of one ordered type,
    # and every item must have an order, also a single one.
    xs = [R.choice([None, [D(1)], Obj([("a", D(1))])])]
    function = R.choice(["max", "min"])
    return f"{function}(__V__)", xs, Fails("TypeMismatch")


@kind("sum", 2)
def _():
    xs = subject(lambda: array(number, 0, 6) if R.random() < 0.7 else homogeneous())

    def run():
        # dynamic.md#dyn.coercion.implicit: sum takes numbers only; stdlib:
        # "Null first argument: fails"; corpus core/sum-variants: sum([]) is 0.
        if not is_array(xs) or any(not is_num(x) for x in xs):
            mismatch()
        return sum(xs, D(0))
    return "sum(__V__)", xs, expect(run)


@kind("size-of")
def _():
    xs = R.choice([mixed, obj, string, lambda: None, number, lambda: True, date])()

    def run():
        # stdlib sizeOf: items, entries or characters; null gives null.
        if xs is None:
            return None
        if isinstance(xs, (list, str)):
            return D(len(xs))
        if is_obj(xs):
            return D(len(xs.items))
        mismatch()
    return "sizeOf(__V__)", xs, expect(run)


@kind("is-empty")
def _():
    xs = R.choice([lambda: array(value, 0, 2), lambda: obj(value, 0, 2), lambda: R.choice(["", "a"]),
                   lambda: None, number, lambda: False])()

    def run():
        # stdlib isEmpty: true for an empty array, object or string, and for null.
        if xs is None:
            return True
        if isinstance(xs, (list, str)):
            return len(xs) == 0
        if is_obj(xs):
            return not xs.items
        return False
    return "isEmpty(__V__)", xs, expect(run)


# Operators (dynamic.md#dyn.values.collections) ----------------------------------

def operand(*kinds):
    return R.choice([{"array": mixed, "object": obj, "string": string, "null": lambda: None,
                      "number": number}[k] for k in kinds])()


@kind("concat", 3)
def _():
    roll = R.random()
    if roll < 0.75:
        gen = R.choice([mixed, obj])
        a, b = gen(), gen()
    else:
        a, b = operand("array", "object", "null", "string"), operand("array", "object", "null", "number")

    def run():
        # `a ++ b`: the items or members of a, then those of b; objects keep
        # duplicate keys. stdlib ++: no null overload (corpus core/concat-array-null).
        if is_array(a) and is_array(b):
            return a + b
        if is_obj(a) and is_obj(b):
            return Obj(a.items + b.items)
        if is_text(a) and is_text(b):
            return a + b
        mismatch()
    return "__V__[0] ++ __V__[1]", [a, b], expect(run)


@kind("remove", 4)
def _():
    roll = R.random()
    if roll < 0.35:
        a = mixed()
        b = [needle(a) for _ in range(R.randint(0, 3))]
    elif roll < 0.6:
        a = obj()
        b = [R.choice(KEYS + ["z"]) for _ in range(R.randint(0, 3))]
    elif roll < 0.7:
        a, b = obj(), R.choice(KEYS)
    elif roll < 0.8:
        a = obj(lambda: D(R.randint(0, 2)))
        b = obj(lambda: D(R.randint(0, 2)), 0, 3)
    elif roll < 0.85:
        a, b = None, operand("array", "object", "string")
    else:
        a, b = operand("array", "object", "string", "number"), operand("array", "object", "null", "number", "string")
        if is_obj(a) and is_array(b):
            b = [x for x in b if is_text(x)]  # names only: see remove-non-names

    def run():
        # stdlib --: a null left operand gives null.
        if a is None:
            return None
        if is_array(a) and is_array(b):
            # the items of a that equal no item of b, by `==`.
            return [x for x in a if not any(eq(x, y) for y in b)]
        if is_obj(a):
            if is_array(b) and all(is_text(k) for k in b):
                # the members whose key is in b removed, all of them.
                return Obj([(k, v) for k, v in a.items if k not in b])
            if is_text(b):
                return Obj([(k, v) for k, v in a.items if k != b])
            if is_obj(b):
                # corpus core/remove-object-by-object: a member goes when b has
                # a member with an equal key and value.
                return Obj([(k, v) for k, v in a.items
                            if not any(k == kb and eq(v, vb) for kb, vb in b.items)])
        mismatch()
    return "__V__[0] -- __V__[1]", [a, b], expect(run)


@kind("remove-non-names")
def _():
    # dynamic.md#dyn.values.collections: `o -- b` takes an Array of names;
    # stdlib `--(left: Object, right: … Array<String | Key> …)`, and
    # dynamic.md#dyn.coercion.implicit: a builtin parameter takes a value
    # of its type, so an item that is not a name is a TypeMismatch.
    a = obj()
    b = [R.choice(KEYS) for _ in range(R.randint(0, 2))]
    b.insert(R.randrange(len(b) + 1), R.choice([D(1), True, None, ["a"], Obj([("a", D(1))])]))
    return "__V__[0] -- __V__[1]", [a, b], Fails("TypeMismatch")


@kind("minus", 3)
def _():
    roll = R.random()
    if roll < 0.5:
        a = mixed()
        b = needle(a)
    elif roll < 0.8:
        a, b = obj(), R.choice(KEYS + ["z"])
    else:
        a, b = operand("array", "object", "null", "string"), operand("array", "object", "null", "number", "string")

    def run():
        # `a - x`: the items of a that do not equal x, every one of them;
        # `o - k`: o without any member whose key is k (a String or Key).
        if is_array(a):
            return [x for x in a if not eq(x, b)]
        if is_obj(a) and is_text(b):
            return Obj([(k, v) for k, v in a.items if k != b])
        # dynamic.md#dyn.null.fail: arithmetic on null fails; others have no overload.
        mismatch()
    return "__V__[0] - __V__[1]", [a, b], expect(run)


@kind("append", 2)
def _():
    a = R.choice([mixed, mixed, mixed, obj, lambda: None, string])()
    b = value()
    op = R.choice(["+", "<<"])

    def run():
        # `a + x`, `a << x`: x appended as one item. On null, `+` is
        # arithmetic on null (dynamic.md#dyn.null.fail) and stdlib `<<` has no
        # null overload.
        if not is_array(a):
            mismatch()
        return a + [b]
    return f"__V__[0] {op} __V__[1]", [a, b], expect(run)


@kind("prepend")
def _():
    a = value()
    b = R.choice([mixed, mixed, mixed, obj, lambda: None])()

    def run():
        # `x >> a`: x prepended as one item; other operand types fail
        # (dynamic.md#dyn.temporal.shift).
        if not is_array(b):
            mismatch()
        return [a] + b
    return "__V__[0] >> __V__[1]", [a, b], expect(run)


# Objects --------------------------------------------------------------------

def over_object(o, each):
    """dynamic.md#dyn.null.propagate: null gives null; an array or another
    value has no overload (corpus core/mapobject-array-input-error,
    core/pluck-array-error)."""
    if o is None:
        return None
    if not is_obj(o):
        mismatch()
    return each(o.items)


def objects_of_objects():
    o = obj(lambda: obj(scalar, 0, 2), 0, 4)
    if o.items and R.random() < 0.3:
        o.items.append((Key(R.choice(KEYS)), R.choice([D(1), "a", True])))
    return o




@kind("map-object", 3)
def _():
    if R.random() < 0.6:
        source, f, o = "(v, k, i) -> {(k): [i, v]}", lambda v, k, i: Obj([(k, [D(i), v])]), subject(obj)
    else:
        source, f, o = "(v, k) -> v", lambda v, k, i: v, subject(objects_of_objects)

    def each(items):
        out = []
        for i, (k, v) in enumerate(items):
            result = f(v, k, D(i))
            # stdlib mapObject: every entry maps to an object; the results
            # are merged keeping every member (corpus core/mapobject-duplicate-keys).
            if not is_obj(result):
                mismatch()
            out += result.items
        return Obj(out)
    return f"__V__ mapObject {source}", o, expect(lambda: over_object(o, each))


@kind("map-object-result")
def _():
    # stdlib mapObject: the function maps every entry to an Object; a null
    # or an array is not one (compare corpus core/flatmap-non-array-results-runtime).
    o = obj(lambda: obj(scalar, 0, 2), 0, 3)
    o.items.insert(R.randrange(len(o.items) + 1), (Key(R.choice(KEYS)), R.choice([None, [Obj([("a", D(1))])], []])))
    return "__V__ mapObject (v, k) -> v", o, Fails("TypeMismatch")


@kind("filter-object", 3)
def _():
    if R.random() < 0.6:
        source, f = '(v, k, i) -> k == "a" || i % 2 == 1', lambda v, k, i: k == "a" or i % 2 == 1
        o = subject(obj)
    else:
        source, f = "(v) -> v", lambda v, k, i: v
        o = subject(lambda: obj(lambda: R.choice([True, False, True, False, None, D(1)]), 0, 5))
    return (f"__V__ filterObject {source}", o,
            expect(lambda: over_object(o, lambda items: Obj(
                [(k, v) for i, (k, v) in enumerate(items) if need_bool(f(v, k, D(i)))]))))


@kind("pluck", 2)
def _():
    o = subject(obj)
    return ("__V__ pluck (v, k, i) -> [k, i, v]", o,
            expect(lambda: over_object(o, lambda items: [[k, D(i), v] for i, (k, v) in enumerate(items)])))


@kind("keys-of", 2)
def _():
    o = subject(obj)
    return "keysOf(__V__)", o, expect(lambda: over_object(o, lambda items: [k for k, _ in items]))


@kind("key-type", 2)
def _():
    # dynamic.md#dyn.values.keys: keysOf, pluck's $$ and mapObject's $$ give Key values.
    o = obj(value, 1, 4)
    source = R.choice(["keysOf(__V__) map typeOf($)", "__V__ pluck (v, k) -> typeOf(k)",
                       "valuesOf(__V__ mapObject (v, k) -> {x: typeOf(k)})"])
    return source, o, [TypeName("Key") for _ in o.items]


@kind("values-of", 2)
def _():
    o = subject(obj)
    return "valuesOf(__V__)", o, expect(lambda: over_object(o, lambda items: [v for _, v in items]))


@kind("names-of")
def _():
    o = subject(obj)
    return "namesOf(__V__)", o, expect(lambda: over_object(o, lambda items: [str(k) for k, _ in items]))


@kind("entries-of", 2)
def _():
    o = subject(obj)
    # stdlib entriesOf: {key, value, attributes} per member, attributes {} here.
    return ("entriesOf(__V__)", o,
            expect(lambda: over_object(o, lambda items: [
                Obj([("key", k), ("value", v), ("attributes", Obj())]) for k, v in items])))


@kind("merge-with", 2)
def _():
    a, b = subject(obj), subject(obj)

    def run():
        # stdlib Objects::mergeWith: the source entries whose keys `with`
        # lacks, then all entries of `with`; a null side counts as empty, and
        # two nulls fail (corpus objects/mergewith-both-null-runtime-error).
        if a is None and b is None:
            mismatch()
        if not (a is None or is_obj(a)) or not (b is None or is_obj(b)):
            mismatch()
        left, right = (a.items if a else []), (b.items if b else [])
        names = {k for k, _ in right}
        return Obj([(k, v) for k, v in left if k not in names] + right)
    return "Objects::mergeWith(__V__[0], __V__[1])", [a, b], expect(run)


@kind("some-entry")
def _():
    o = subject(obj)

    def run():
        # stdlib Objects::someEntry: false for an empty object or null.
        if o is None:
            return False
        if not is_obj(o):
            mismatch()
        return any(k == "a" for k, _ in o.items)
    return 'Objects::someEntry(__V__, (v, k) -> k == "a")', o, expect(run)


@kind("every-entry")
def _():
    o = subject(obj)

    def run():
        # stdlib Objects::everyEntry: true for an empty object or null.
        if o is None:
            return True
        if not is_obj(o):
            mismatch()
        return all(type_name(v) != "Null" for _, v in o.items)
    return "Objects::everyEntry(__V__, (v, k) -> typeOf(v) != Null)", o, expect(run)


@kind("select-all")
def _():
    o = obj()
    key = R.choice(KEYS)
    found = [v for k, v in o.items if k == key]
    # dynamic.md#dyn.values.objects: `.key` the first member, `.*key` all of them.
    return f'[__V__."{key}", __V__.*"{key}"]', o, [found[0] if found else None, found if found else None]


# Running ----------------------------------------------------------------------

HEADER = "\n".join([
    'import Arrays from "lina::core::Arrays"',
    'import Objects from "lina::core::Objects"',
])


def same(expected, got):
    """Strict equality of a model value and a value read back from Lina."""
    te, tg = type_name(expected), type_name(got)
    if te == "Key":
        te = "String"  # Lina writes a Key as the String of its name
    if te != tg:
        return False
    if te == "Array":
        return len(expected) == len(got) and all(same(e, g) for e, g in zip(expected, got))
    if te == "Object":
        return len(expected.items) == len(got.items) and all(
            str(ke) == str(kg) and same(ve, vg) for (ke, ve), (kg, vg) in zip(expected.items, got.items))
    if isinstance(expected, Tmp):
        return expected.text == got.text
    if te == "Type":
        return expected.name == got.name
    return expected == got


def judge(result, expected):
    if "crash" in result:
        return False
    if isinstance(expected, Fails):
        return not result["success"] and result["error"]["kind"] in expected.kinds
    return result["success"] and same(expected, result["result"])


def got(result):
    if "crash" in result:
        return "crash: " + result["crash"]
    if result["success"]:
        return show(result["result"])
    return f"error {result['error']['kind']}: {result['error']['message']}"


def main():
    total = sum(weight for _, weight in KINDS.values())
    cases = []
    for name, (generate, weight) in KINDS.items():
        for number in range(max(3, round(oracle.count * weight / total))):
            expr, operands, expected = generate()
            cases.append((f"{name}-{number}", name, expr, operands, expected))
    results = batch(oracle, [(expr, operands) for _, _, expr, operands, _ in cases], header=HEADER)
    for (case_id, name, expr, operands, expected), result in zip(cases, results):
        passed = judge(result, expected)
        detail = "" if passed else f"{expr} with __V__ = {show(operands)}: got {got(result)}, expected {show(expected)}"
        oracle.report(case_id, name, passed, detail)


main()
