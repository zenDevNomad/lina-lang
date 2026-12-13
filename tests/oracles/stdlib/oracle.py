"""The stdlib oracle: the standard library functions that no other oracle
covers, against Python models written from docs/reference/stdlib.md and
docs/spec/dynamic.md (see ../README.md).

Each kind models one function, or a few that share a rule: the Prelude's
object helpers, regex matching (Python's `re` on patterns whose meaning the
two engines share), joins, the string predicates and helpers, type
reflection, URIs, media types, multipart parts, binaries, coercions with
formatters, `Diff::diff`, the trigonometric functions (`decimal` and
`math` on the same binary floating point inputs), trees and paths, `Values`, `Runtime` and
`Test`. Strings follow dynamic.md 4.8: positions and lengths count Unicode
scalar values, as Python's str does. `Runtime::run`'s output is read back
with Python's `json` and `csv`, and `xsiType` is also written as XML and
resolved with a namespace-aware parser. `evalUrl`, `runUrl` and
`Multipart::file` read files laid out under two module roots and a file
root, in batches of their own, one per host configuration.

Operands and results travel as Lina literals (../collections/lina_values.py),
so repeated keys and dates survive. Functions without a deterministic
result (`now`, `today`, `random`, `uuid`, `Timer`, `envVar`, `prop`, the log
functions) get property checks in runs of their own, at the end. `--count`
is the total number of cases, shared out over the kinds by weight.
"""

import csv
import io
import json
import math
import re
import shutil
import sys
import xml.parsers.expat
import unicodedata
from datetime import date, datetime, timedelta, timezone
from decimal import Decimal, getcontext, localcontext
from pathlib import Path
from urllib.parse import quote

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "collections"))
from common import Oracle  # noqa: E402
from lina_values import Key, Obj, Tmp, TypeName, batch, read, show, type_name  # noqa: E402
from lina_values import write as literal  # noqa: E402

oracle = Oracle(default_count=4000, description=__doc__)
R = oracle.random
D = Decimal


class Fails:
    """The case must fail with one of `kinds` (any kind when empty)."""

    def __init__(self, *kinds):
        self.kinds = kinds

    def __repr__(self):
        return "error " + ("/".join(self.kinds) or "(any kind)")


class Unordered:
    """An object whose entries may come in any order (no repeated keys)."""

    def __init__(self, entries):
        self.entries = dict(entries)

    def __repr__(self):
        return "unordered " + show(Obj(list(self.entries.items())))


def same(expected, got):
    """Strict equality of a model value and a value read back from Lina."""
    if isinstance(expected, Unordered):
        return isinstance(got, Obj) and len(got.items) == len(expected.entries) and all(
            str(k) in expected.entries and same(expected.entries[str(k)], v) for k, v in got.items)
    te, tg = type_name(expected), type_name(got)
    if te == "Key":
        te = "String"  # Lina writes a Key as the String of its name
    if tg == "Key":
        tg = "String"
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
        return not result["success"] and (not expected.kinds or result["error"]["kind"] in expected.kinds)
    if callable(expected):
        return result["success"] and expected(result["result"])
    return result["success"] and same(expected, result["result"])


def got(result):
    if "crash" in result:
        return "crash: " + result["crash"]
    if result["success"]:
        return show(result["result"])
    return f"error {result['error']['kind']}: {result['error']['message']}"


def describe(expected):
    if isinstance(expected, (Fails, Unordered)):
        return repr(expected)
    if callable(expected):
        return expected.__doc__ or "a property"
    return show(expected)


# Inputs -------------------------------------------------------------------
# Characters assigned by Unicode 14 whose properties have not changed since,
# so every Python and Rust version agrees.

ASCII = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
LATIN = "àáâãäåæçèéêëìíîïñòóôõöøùúûüýÿÀÉÎÕÜßĀăĆčĐęĞıŁńŒšŽ"
GREEK_CYRILLIC = "αβγδεζηθλμπσςωΑΒΓΔΣΩабвгдежзийАБВГДЖЯ"
CJK = "中文字日本語漢字あいうえおアイウエオ한국어"
DIGITS_OTHER = "١٢٣٠۴۵०१२३๑๒"  # decimal digits of other scripts (Nd)
NUMBERS_OTHER = "½²³ⅫⅣ"  # numbers that are no decimal digits
MODIFIERS = "ʰʲˆªº"  # letters of category Lm and Lo with case properties
TITLE = "ǅǈǋ"  # title case: neither lower nor upper case
COMBINING = "̧́̈ͅ"
ASTRAL = "😀🚀🦀𝒜𝔅𐐷𐐏"  # emoji, mathematical letters, Deseret (cased)
PUNCT = "-_.,;:!?/()[]{}'\"@#$%&*+=<>|\\^`~ "
SPACE = " \t"
POOLS = [(ASCII, 8), (LATIN, 3), (GREEK_CYRILLIC, 2), (CJK, 1), (DIGITS_OTHER, 1), (NUMBERS_OTHER, 1),
         (MODIFIERS, 1), (TITLE, 1), (COMBINING, 1), (ASTRAL, 1), (PUNCT, 2), (SPACE, 1)]


def char(pools=POOLS):
    return R.choice(R.choices([p for p, _ in pools], [w for _, w in pools])[0])


def text(low=0, high=10, pools=POOLS):
    return "".join(char(pools) for _ in range(R.randint(low, high)))


def small_text(low=0, high=6):
    """Text from few characters, so that repeats and matches are common."""
    alphabet = R.choice(["ab", "abc", "aé😀", "xy ", "áb"])
    return "".join(R.choice(alphabet) for _ in range(R.randint(low, high)))


def number():
    roll = R.random()
    if roll < 0.5:
        return D(R.randint(-20, 20))
    if roll < 0.8:
        return D(R.randint(-99999, 99999)).scaleb(-R.randint(0, 3))
    return D(R.randint(1, 9)).scaleb(R.randint(15, 40)) * R.choice([1, -1])


def scalar():
    return R.choice([None, True, False, number(), number(), text(0, 5), text(0, 5)])


KEYS = ["a", "b", "c", "id", "sku", "_k", "k1"]
ODD_KEYS = ["unit price", "a-b", "1st", "ü", "x\"y", "$v", ""]


def value(depth=2, keys=KEYS):
    roll = R.random()
    if depth <= 0 or roll < 0.5:
        return scalar()
    if roll < 0.75:
        return [value(depth - 1, keys) for _ in range(R.randint(0, 3))]
    return Obj([(R.choice(keys), value(depth - 1, keys)) for _ in range(R.randint(0, 3))])


def obj(keys=KEYS, low=0, high=5, depth=1):
    return Obj([(R.choice(keys), value(depth, keys)) for _ in range(R.randint(low, high))])


def unique_obj(keys=KEYS, depth=2):
    chosen = R.sample(keys, R.randint(0, min(4, len(keys))))
    out = []
    for key in chosen:
        if depth > 0 and R.random() < 0.4:
            out.append((key, unique_obj(keys, depth - 1)))
        else:
            out.append((key, scalar()))
    return Obj(out)


def equal(a, b):
    """`==` of two model values (dynamic.md 4.4): numbers by value, types
    must agree, objects entry by entry in order."""
    ta, tb = type_name(a), type_name(b)
    ta, tb = ("String" if ta == "Key" else ta), ("String" if tb == "Key" else tb)
    if ta != tb:
        return False
    if ta == "Array":
        return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
    if ta == "Object":
        return len(a.items) == len(b.items) and all(
            str(ka) == str(kb) and equal(va, vb) for (ka, va), (kb, vb) in zip(a.items, b.items))
    return a == b


def is_container(v):
    return isinstance(v, (list, Obj))


# Kinds --------------------------------------------------------------------
# Each generator returns (expression, operands, expected).

KINDS = {}


def kind(name, weight=1):
    def register(function):
        KINDS[name] = (function, weight)
        return function
    return register


# lina::Prelude ------------------------------------------------------------

@kind("prelude-fromentries", 2)
def _():
    entries, out, bad = [], [], False
    for _ in range(R.randint(0, 5)):
        roll = R.random()
        key = R.choice(KEYS + ODD_KEYS)
        if roll < 0.7:
            v = value(1)
            entries.append(Obj([("key", key), ("value", v)]))
            out.append((key, v))
        elif roll < 0.8:
            v = value(1)
            entries.append(Obj([("value", v), ("key", key), ("note", scalar())]))
            out.append((key, v))
        elif roll < 0.88:
            # The stdlib reference: an entry without a `value` gives null.
            entries.append(Obj([("key", key)]))
            out.append((key, None))
        else:
            entries.append(R.choice([None, D(1), Obj([("value", D(1))]), Obj([("key", D(1)), ("value", D(1))])]))
            bad = True
    return "fromEntries(__V__)", entries, Fails("TypeMismatch") if bad else Obj(out)


@kind("prelude-indexby", 2)
def _():
    items = [Obj([("id", R.choice(["x", "y", "z", "ü", ""])), ("n", D(i))]) for i in range(R.randint(0, 6))]
    if R.random() < 0.1 and items:
        items[R.randrange(len(items))] = Obj([("id", D(3))])
        return "indexBy(__V__, (item) -> item.id)", items, Fails("TypeMismatch")
    keys, last = [], {}
    for item in items:
        k = item.items[0][1]
        if k not in last:
            keys.append(k)
        last[k] = item
    if R.random() < 0.5:
        return "indexBy(__V__, (item, index) -> item.id)", items, Obj([(k, last[k]) for k in keys])
    # The key may use the index too.
    out = {}
    order = []
    for i, item in enumerate(items):
        k = item.items[0][1] + str(i % 2)
        if k not in out:
            order.append(k)
        out[k] = item
    return 'indexBy(__V__, (item, index) -> item.id ++ ((index mod 2) as String))', items, Obj([(k, out[k]) for k in order])


@kind("prelude-mapvalues", 2)
def _():
    o = obj(KEYS + ODD_KEYS)
    return ("mapValues(__V__, (v, k, i) -> [v, k, i])", o,
            Obj([(k, [v, k, D(i)]) for i, (k, v) in enumerate(o.items)]))


@kind("prelude-omit", 2)
def _():
    o = obj()
    keys = [R.choice(KEYS + ["zz"]) for _ in range(R.randint(0, 3))]
    if R.random() < 0.05:
        return "omit(__V__.o, __V__.k)", Obj([("o", o), ("k", [D(1)])]), Fails("TypeMismatch")
    return "omit(__V__.o, __V__.k)", Obj([("o", o), ("k", keys)]), Obj([(k, v) for k, v in o.items if k not in keys])


@kind("prelude-pick", 2)
def _():
    o = obj()
    keys = [R.choice(KEYS + ["zz"]) for _ in range(R.randint(0, 3))]
    if R.random() < 0.1:
        o = None
    return ("pick(__V__.o, __V__.k)", Obj([("o", o), ("k", keys)]),
            None if o is None else Obj([(k, v) for k, v in o.items if k in keys]))


def deep_merge(base, override):
    # The stdlib reference: keys only `base` has come first, then the keys
    # of `override`; objects on both sides merge, otherwise override wins.
    if base is None and override is None:
        return None
    base = base or Obj()
    override = override or Obj()
    over_keys = {k for k, _ in override.items}
    out = [(k, v) for k, v in base.items if k not in over_keys]
    base_values = dict(base.items)
    for k, v in override.items:
        b = base_values.get(k)
        out.append((k, deep_merge(b, v) if isinstance(b, Obj) and isinstance(v, Obj) else v))
    return Obj(out)


@kind("prelude-deepmerge", 2)
def _():
    base = None if R.random() < 0.1 else unique_obj()
    override = None if R.random() < 0.1 else unique_obj()
    return "deepMerge(__V__.b, __V__.o)", Obj([("b", base), ("o", override)]), deep_merge(base, override)


# lina::Core ---------------------------------------------------------------

@kind("core-minby-maxby", 2)
def _():
    items = [Obj([("v", D(R.randint(-3, 3))), ("i", D(i))]) for i in range(R.randint(0, 5))]
    function = R.choice(["minBy", "maxBy"])
    by_index = R.random() < 0.3
    if not items:
        return f"{function}(__V__, (x) -> x.v)", items, None
    keys = [D(i) if by_index else item.items[0][1] for i, item in enumerate(items)]
    best = min(keys) if function == "minBy" else max(keys)
    # The first item with the extreme criteria result wins a tie.
    chosen = items[keys.index(best)]
    criteria = "(x, i) -> i" if by_index else "(x) -> x.v"
    return f"{function}(__V__, {criteria})", items, chosen


@kind("core-onnull")
def _():
    v = None if R.random() < 0.5 else value(1)
    return 'onNull(__V__, () -> "fallback")', v, "fallback" if v is None else v


@kind("core-log", 2)
def _():
    v = value(2)
    function = R.choice(["log", "logDebug", "logInfo", "logWarn", "logError", "logWith"])
    prefix = text(0, 6)
    if function == "logWith":
        level = R.choice(["Debug", "Info", "Warn", "Error"])
        return f'logWith("{level}", __V__.p, __V__.v)', Obj([("p", prefix), ("v", v)]), v
    return f"{function}(__V__.p, __V__.v)", Obj([("p", prefix), ("v", v)]), v


# Regexes: patterns from a grammar whose meaning Python's `re` and the
# `regex` crate share (leftmost-first alternation, greedy and lazy
# quantifiers, groups that keep their last iteration).

REGEX_ALPHABET = "abc1 "


def regex_atom(depth):
    roll = R.random()
    if depth > 0 and roll < 0.2:
        return "(" + regex(depth - 1) + ")"
    if depth > 0 and roll < 0.25:
        return "(?:" + regex(depth - 1) + ")"
    if roll < 0.55:
        return R.choice("abc1")
    return R.choice(["[ab]", "[^a]", "\\d", ".", "[a-c]", "\\s", "\\w", " "])


def regex_piece(depth):
    atom = regex_atom(depth)
    if atom.startswith("(") and re.fullmatch(atom, ""):
        # A group that can match empty text keeps different captures for
        # its empty last iteration in the two engines: not repeated.
        return atom
    return atom + R.choice(["", "", "", "?", "*", "+", "{1,2}", "*?", "+?"])


def regex(depth=2):
    branches = ["".join(regex_piece(depth) for _ in range(R.randint(1, 3))) for _ in range(R.choice([1, 1, 2]))]
    return "|".join(branches)


def regex_text():
    return "".join(R.choice(REGEX_ALPHABET) for _ in range(R.randint(0, 8)))


def groups(match):
    return [match.group(0)] + [g for g in match.groups()]


@kind("core-match", 3)
def _():
    pattern, s = regex(), regex_text()
    m = re.fullmatch(pattern, s)
    return f"__V__ match /{pattern}/", s, groups(m) if m else []


@kind("core-matches", 2)
def _():
    pattern, s = regex(), regex_text()
    return f"__V__ matches /{pattern}/", s, re.fullmatch(pattern, s) is not None


@kind("core-scan", 3)
def _():
    pattern, s = regex(), regex_text()
    # After an empty match the next search starts one character later, as
    # the `regex` crate steps; Python's finditer would first retry the same
    # position for a longer match.
    compiled, found, at = re.compile(pattern), [], 0
    while at <= len(s):
        m = compiled.search(s, at)
        if not m:
            break
        found.append(groups(m))
        at = m.end() + 1 if m.end() == m.start() else m.end()
    return f"__V__ scan /{pattern}/", s, found


XSI = "http://www.w3.org/2001/XMLSchema-instance"
ORACLE_NS = "http://oracle.example/types"
NCNAME_START = "abcxyzABCXYZ_éßΩж"
NCNAME_REST = NCNAME_START + "0123456789-."


def ncname(low=1, high=6):
    return R.choice(NCNAME_START) + "".join(R.choice(NCNAME_REST) for _ in range(R.randint(low - 1, high - 1)))


@kind("xsitype-shape")
def _():
    # The stdlib reference: one key, `type` in the XML Schema instance
    # namespace, whose value is `prefix:name` with the namespace as metadata.
    if R.random() < 0.1:
        return f"do {{ ns oracle {ORACLE_NS}\n --- xsiType(__V__, oracle) }}", None, Fails()
    name = ncname()
    expr = (f"do {{ ns oracle {ORACLE_NS}\n var t = xsiType(__V__, oracle) --- "
            "{keys: keysOf(t) map ((k) -> [k as String, k.#.uri]), values: (t pluck $) map ((v) -> [v, v.^])} }")
    meta = Obj([("nsPrefix", "oracle"), ("nsUri", ORACLE_NS)])
    return expr, name, Obj([("keys", [["type", XSI]]), ("values", [[f"oracle:{name}", meta]])])


# lina::core::Arrays joins -------------------------------------------------

def join_model(left, right, mode):
    # Criteria values match when equal and of the same type (stdlib
    # reference), so 1 and "1" do not.
    def key(item):
        return (type_name(item.items[0][1]), item.items[0][1])
    out, matched = [], set()
    for l in left:
        hits = [(j, r) for j, r in enumerate(right) if key(l) == key(r)]
        for j, r in hits:
            out.append(Obj([("l", l), ("r", r)]))
            matched.add(j)
        if not hits and mode != "join":
            out.append(Obj([("l", l)]))
    if mode == "outerJoin":
        out += [Obj([("r", r)]) for j, r in enumerate(right) if j not in matched]
    return out


@kind("arrays-join", 3)
def _():
    ids = [D(1), D(2), "1", "2", True, D("1.0")]
    left = [Obj([("id", R.choice(ids)), ("n", D(i))]) for i in range(R.randint(0, 4))]
    right = [Obj([("id", R.choice(ids)), ("m", D(i))]) for i in range(R.randint(0, 4))]
    mode = R.choice(["join", "leftJoin", "outerJoin"])
    if R.random() < 0.05:
        right.append(R.choice([D(1), [D(1)], "x"]))
        return f"Arrays::{mode}(__V__.l, __V__.r, (x) -> x.id, (x) -> x.id)", Obj([("l", left or [Obj([("id", D(1))])]), ("r", right)]), Fails("TypeMismatch")
    if R.random() < 0.05 and left:
        # A criteria value must be a String, Number, Boolean or date.
        left[0] = Obj([("id", R.choice([None, [D(1)], Obj([("x", D(1))])]))])
        return f"Arrays::{mode}(__V__.l, __V__.r, (x) -> x.id, (x) -> x.id)", Obj([("l", left), ("r", right or [Obj([("id", D(1))])])]), Fails("TypeMismatch")
    return (f"Arrays::{mode}(__V__.l, __V__.r, (x) -> x.id, (x) -> x.id)", Obj([("l", left), ("r", right)]),
            join_model(left, right, mode))


# lina::core::Objects ------------------------------------------------------

@kind("objects-sets", 3)
def _():
    o = obj(KEYS + ODD_KEYS)
    function = R.choice(["entrySet", "keySet", "nameSet", "valueSet"])
    expected = {
        "entrySet": [Obj([("key", k), ("value", v), ("attributes", Obj())]) for k, v in o.items],
        "keySet": [k for k, _ in o.items],
        "nameSet": [k for k, _ in o.items],
        "valueSet": [v for _, v in o.items],
    }[function]
    return f"Objects::{function}(__V__)", o, expected


@kind("objects-divideby", 2)
def _():
    o = obj(high=7)
    amount = R.choice([D(1), D(2), D(3), D(5), D(0), D("1.5"), D(-1)])
    if amount < 1:
        return "Objects::divideBy(__V__.o, __V__.n)", Obj([("o", o), ("n", amount)]), Fails("InvalidArgument")
    if amount != amount.to_integral_value():
        return "Objects::divideBy(__V__.o, __V__.n)", Obj([("o", o), ("n", amount)]), Fails("InvalidArgument")
    n = int(amount)
    return ("Objects::divideBy(__V__.o, __V__.n)", Obj([("o", o), ("n", amount)]),
            [Obj(o.items[i:i + n]) for i in range(0, len(o.items), n)])


@kind("objects-takewhile", 2)
def _():
    o = Obj([(R.choice(KEYS), D(R.randint(0, 9))) for _ in range(R.randint(0, 6))])
    out = []
    for k, v in o.items:
        if not (v < 5 and k != "c"):
            break
        out.append((k, v))
    return 'Objects::takeWhile(__V__, (v, k) -> v < 5 && k != "c")', o, Obj(out)


# lina::core::Strings ------------------------------------------------------

@kind("strings-charcode")
def _():
    s = text(0, 4)
    return "Strings::charCode(__V__)", s, D(ord(s[0])) if s else Fails("InvalidArgument")


@kind("strings-hamming")
def _():
    a = small_text()
    b = "".join(c if R.random() < 0.6 else R.choice("abé😀") for c in a) if R.random() < 0.8 else small_text()
    return ("Strings::hammingDistance(__V__.a, __V__.b)", Obj([("a", a), ("b", b)]),
            D(sum(x != y for x, y in zip(a, b))) if len(a) == len(b) else None)


def levenshtein(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        previous, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (x != y))
    return row[-1]


@kind("strings-levenshtein", 2)
def _():
    a, b = small_text(0, 8), small_text(0, 8)
    return "Strings::levenshteinDistance(__V__.a, __V__.b)", Obj([("a", a), ("b", b)]), D(levenshtein(a, b))


@kind("strings-lines", 2)
def _():
    s = "".join(R.choice(["a", "é", " ", "\n", "\r", "\r\n", "😀", ""]) for _ in range(R.randint(0, 8)))
    pieces = re.split(r"\r\n|\r|\n", s)
    # Trailing empty lines are dropped, so empty text has no lines.
    while pieces and pieces[-1] == "":
        pieces.pop()
    return "Strings::lines(__V__)", s, pieces


def predicate_text():
    return text(0, 5, [(ASCII, 4), (LATIN, 1), (DIGITS_OTHER, 2), (NUMBERS_OTHER, 1), (MODIFIERS, 1),
                       (TITLE, 1), (COMBINING, 1), (ASTRAL, 1), ("_ -", 1), (GREEK_CYRILLIC, 1), (CJK, 1)])


@kind("strings-predicates", 4)
def _():
    s = predicate_text()
    function = R.choice(["isNumeric", "isAlpha", "isAlphanumeric", "isLowerCase", "isUpperCase"])
    # Letters are general category L, decimal digits category Nd; case is
    # the Unicode Lowercase and Uppercase properties, which Python's
    # one-character islower and isupper read.
    test = {
        "isNumeric": lambda c: unicodedata.category(c) == "Nd",
        "isAlpha": lambda c: unicodedata.category(c).startswith("L"),
        "isAlphanumeric": lambda c: unicodedata.category(c).startswith("L") or unicodedata.category(c) == "Nd",
        "isLowerCase": lambda c: c.islower(),
        "isUpperCase": lambda c: c.isupper(),
    }[function]
    if R.random() < 0.1:
        return f"Strings::{function}(null)", None, False
    return f"Strings::{function}(__V__)", s, bool(s) and all(test(c) for c in s)


def ordinal(n):
    suffix = "th" if abs(n) % 100 in (11, 12, 13) else {1: "st", 2: "nd", 3: "rd"}.get(abs(n) % 10, "th")
    return f"{n}{suffix}"


@kind("strings-ordinalize", 2)
def _():
    n = R.choice([R.randint(-200, 200), R.randint(-10**20, 10**20)])
    if R.random() < 0.1:
        return "Strings::ordinalize(__V__)", D(n) + D("0.5"), Fails("InvalidArgument")
    return "Strings::ordinalize(__V__)", D(n).scaleb(0) if R.random() < 0.9 else D(f"{n}.00"), ordinal(n)


# The regular English plurals; the reference names the rule only as "the
# English plural of the last word", so the oracle keeps to words whose
# plural no dictionary disputes.
PLURALS = [("order", "orders"), ("box", "boxes"), ("city", "cities"), ("day", "days"), ("church", "churches"),
           ("dish", "dishes"), ("bus", "buses"), ("address", "addresses"), ("category", "categories"),
           ("key", "keys"), ("invoice", "invoices"), ("child", "children"), ("person", "people"),
           ("knife", "knives"), ("quiz", "quizzes"), ("hero", "heroes"), ("sheep", "sheep"),
           ("Box", "Boxes"), ("tax", "taxes"), ("company", "companies")]


@kind("strings-plural-singular", 2)
def _():
    singular, plural = R.choice(PLURALS)
    prefix = R.choice(["", "", "blue ", "big red "])
    if R.random() < 0.5:
        return "Strings::pluralize(__V__)", prefix + singular, prefix + plural
    return "Strings::singularize(__V__)", prefix + plural, prefix + singular


@kind("strings-substringevery", 2)
def _():
    s = text(0, 9)
    n = R.choice([D(1), D(2), D(3), D(4), D(0), D("1.5")])
    if n < 1 or n != n.to_integral_value():
        return "Strings::substringEvery(__V__.s, __V__.n)", Obj([("s", s), ("n", n)]), Fails("InvalidArgument")
    k = int(n)
    return "Strings::substringEvery(__V__.s, __V__.n)", Obj([("s", s), ("n", n)]), [s[i:i + k] for i in range(0, len(s), k)]


@kind("strings-withmaxsize", 2)
def _():
    s = text(0, 9)
    n = R.choice([D(0), D(1), D(3), D(8), D(100), D(-1), D("2.5")])
    if n < 0 or n != n.to_integral_value():
        return "Strings::withMaxSize(__V__.s, __V__.n)", Obj([("s", s), ("n", n)]), Fails("InvalidArgument")
    return "Strings::withMaxSize(__V__.s, __V__.n)", Obj([("s", s), ("n", n)]), s[:int(n)]


def affix_pair():
    s = small_text(0, 6)
    roll = R.random()
    if roll < 0.3 and s:
        w = s[:R.randint(1, len(s))] if R.random() < 0.5 else s[-R.randint(1, len(s)):]
    elif roll < 0.4:
        w = ""
    else:
        w = small_text(1, 3)
    return s, w


@kind("strings-affixes", 4)
def _():
    s, w = affix_pair()
    function = R.choice(["appendIfMissing", "prependIfMissing", "unwrap", "wrapIfMissing", "wrapWith"])
    if function == "appendIfMissing":
        expected = s if s.endswith(w) else s + w
    elif function == "prependIfMissing":
        expected = s if s.startswith(w) else w + s
    elif function == "unwrap":
        # The wrapper is dropped from both ends when both hold it without
        # overlapping; an empty wrapper changes nothing.
        ok = w and len(s) >= 2 * len(w) and s.startswith(w) and s.endswith(w)
        expected = s[len(w):len(s) - len(w)] if ok else s
    elif function == "wrapIfMissing":
        # The start first, then the end of that result.
        t = s if s.startswith(w) else w + s
        expected = t if t.endswith(w) else t + w
    else:
        expected = w + s + w
    return f"Strings::{function}(__V__.s, __V__.w)", Obj([("s", s), ("w", w)]), expected


@kind("strings-collapse", 2)
def _():
    s = small_text(0, 8)
    runs = [m.group(0) for m in re.finditer(r"(.)\1*", s, re.S)]
    return "Strings::collapse(__V__)", s, runs


@kind("strings-character-predicates", 4)
def _():
    s, p = small_text(0, 7), R.choice(["a", "aé", " ", "😀b", "́", ""])
    function = R.choice(["countCharactersBy", "everyCharacter", "someCharacter", "substringBy"])
    args = Obj([("s", s), ("p", p)])
    hits = [c in p for c in s]
    if function == "countCharactersBy":
        return "Strings::countCharactersBy(__V__.s, (c) -> __V__.p contains c)", args, D(sum(hits))
    if function == "everyCharacter":
        return "Strings::everyCharacter(__V__.s, (c) -> __V__.p contains c)", args, all(hits)
    if function == "someCharacter":
        return "Strings::someCharacter(__V__.s, (c) -> __V__.p contains c)", args, any(hits)
    # substringBy splits at every accepted character, dropping it; empty
    # pieces stay, as splitBy keeps them.
    pieces, current = [], ""
    for c in s:
        if c in p:
            pieces.append(current)
            current = ""
        else:
            current += c
    pieces.append(current)
    return "Strings::substringBy(__V__.s, (c, i) -> __V__.p contains c)", args, pieces


@kind("strings-mapstring", 2)
def _():
    s = text(0, 8)
    # Full Unicode case mapping (dynamic.md 4.8): `ß` upper-cases to `SS`.
    expected = "".join(c.upper() if i % 2 == 0 else c + str(i) for i, c in enumerate(s))
    return "Strings::mapString(__V__, (c, i) -> if (isEven(i)) upper(c) else c ++ (i as String))", s, expected


# lina::util::Coercions ----------------------------------------------------

@kind("coercions-toboolean", 2)
def _():
    word = R.choice(["true", "false"])
    s = "".join(c.upper() if R.random() < 0.5 else c for c in word)
    if R.random() < 0.25:
        s = R.choice(["yes", "1", " true", "true ", "", "tru", "falsey", "ＴＲＵＥ"])
        return "Coercions::toBoolean(__V__)", s, Fails("CoercionFailed")
    return "Coercions::toBoolean(__V__)", s, word == "true"


@kind("coercions-toarray")
def _():
    s = text(0, 8)
    return "Coercions::toArray(__V__)", s, list(s)


CHARSETS = {"UTF-8": "utf-8", "UTF-16LE": "utf-16-le", "UTF-16BE": "utf-16-be", "ISO-8859-1": "latin-1",
            "US-ASCII": "ascii"}


@kind("coercions-tobinary", 2)
def _():
    s = text(0, 8)
    name = R.choice(list(CHARSETS))
    try:
        expected = s.encode(CHARSETS[name]).hex().upper()
    except UnicodeEncodeError:
        expected = Fails("CoercionFailed")
    return "Binaries::toHex(Coercions::toBinary(__V__.s, __V__.c))", Obj([("s", s), ("c", name)]), expected


@kind("coercions-toregex", 2)
def _():
    pattern, s = regex(), regex_text()
    if R.random() < 0.05:
        return "__V__.t matches Coercions::toRegex(__V__.p)", Obj([("t", s), ("p", pattern + "(")]), Fails("TypeMismatch")
    return ("__V__.t matches Coercions::toRegex(__V__.p)", Obj([("t", s), ("p", pattern)]),
            re.fullmatch(pattern, s) is not None)


def offset_text(seconds):
    if seconds == 0:
        return "Z"
    sign = "+" if seconds > 0 else "-"
    h, m = divmod(abs(seconds) // 60, 60)
    return f"{sign}{h:02d}:{m:02d}"


@kind("coercions-totimezone", 2)
def _():
    roll = R.random()
    if roll < 0.15:
        zone = R.choice(["Europe/Berlin", "America/New_York", "Asia/Tokyo", "UTC"])
        return "Coercions::toTimeZone(__V__)", zone, Tmp(zone)
    if roll < 0.25:
        bad = R.choice(["+19:00", "Mars/Base", "", "12:00"])
        return "Coercions::toTimeZone(__V__)", bad, Fails("CoercionFailed")
    minutes = R.choice([0, R.randint(-18 * 60, 18 * 60) // 15 * 15])
    sign = "-" if minutes < 0 else "+"
    h, m = divmod(abs(minutes), 60)
    form = R.choice(["{s}{h:02d}:{m:02d}", "{s}{h:02d}{m:02d}"])
    s = form.format(s=sign, h=h, m=m) if minutes or R.random() < 0.5 else "Z"
    return "Coercions::toTimeZone(__V__)", s, Tmp(offset_text(minutes * 60))


def random_date():
    return date(R.randint(1000, 9999), 1, 1) + timedelta(days=R.randint(0, 364))


DATE_PATTERNS = {"yyyy-MM-dd": "%Y-%m-%d", "dd/MM/yyyy": "%d/%m/%Y", "dd.MM.yyyy": "%d.%m.%Y",
                 "yyyyMMdd": "%Y%m%d", "MM-dd-yyyy": "%m-%d-%Y"}
LDT_PATTERNS = {"yyyy-MM-dd HH:mm": "%Y-%m-%d %H:%M", "dd/MM/yyyy HH:mm:ss": "%d/%m/%Y %H:%M:%S",
                "dd.MM.yyyy HH.mm": "%d.%m.%Y %H.%M"}
LT_PATTERNS = {"HH:mm": "%H:%M", "HHmm": "%H%M", "HH:mm:ss": "%H:%M:%S", "HH.mm": "%H.%M"}


def strict_parse(s, pattern):
    """`datetime.strptime` with every field at its full width, as Lina's
    patterns read them."""
    try:
        parsed = datetime.strptime(s, pattern)
    except ValueError:
        return None
    return parsed if parsed.strftime(pattern) == s else None


def or_null_case(patterns, make, expected_text):
    names = R.sample(list(patterns), R.randint(0, min(3, len(patterns))))
    source = R.choice(list(patterns))
    moment = make()
    s = moment.strftime(patterns[source]) if R.random() < 0.8 else R.choice(["n/a", "", "2024-13-45", "99:99"])
    expected = None
    for name in names:
        parsed = strict_parse(s, patterns[name])
        if parsed is not None:
            expected = Tmp(expected_text(parsed))
            break
    formatters = [Obj([("format", name)]) for name in names]
    return Obj([("s", s), ("f", formatters)]), expected


def random_moment():
    return datetime.combine(random_date(), datetime.min.time()) + timedelta(seconds=R.randint(0, 86399))


@kind("coercions-todateornull", 2)
def _():
    operands, expected = or_null_case(DATE_PATTERNS, random_date, lambda p: p.strftime("%Y-%m-%d"))
    return "Coercions::toDateOrNull(__V__.s, __V__.f)", operands, expected


@kind("coercions-tolocaldatetimeornull", 2)
def _():
    operands, expected = or_null_case(LDT_PATTERNS, random_moment, lambda p: p.strftime("%Y-%m-%dT%H:%M:%S"))
    return "Coercions::toLocalDateTimeOrNull(__V__.s, __V__.f)", operands, expected


@kind("coercions-tolocaltimeornull", 2)
def _():
    operands, expected = or_null_case(LT_PATTERNS, random_moment, lambda p: p.strftime("%H:%M:%S"))
    return "Coercions::toLocalTimeOrNull(__V__.s, __V__.f)", operands, expected


@kind("coercions-totimeornull", 2)
def _():
    moment = random_moment()
    offset = R.choice([0, 3600, -18000, 19800, 49500])
    sign = "-" if offset < 0 else "+"
    h, m = divmod(abs(offset) // 60, 60)
    patterns = [("HHmmZ", f"{moment:%H%M}{sign}{h:02d}{m:02d}"), ("HH:mm XXX", f"{moment:%H:%M} {offset_text(offset)}"),
                ("HH:mm:ssZ", f"{moment:%H:%M:%S}{sign}{h:02d}{m:02d}")]
    source, s = R.choice(patterns)
    names = R.sample([name for name, _ in patterns], R.randint(0, 3))
    expected = None
    if source in names:
        seconds = moment.strftime("%S") if source == "HH:mm:ssZ" else "00"
        expected = Tmp(f"{moment:%H:%M}:{seconds}{offset_text(offset)}")
    # The forms differ in their separators, so only the source's pattern
    # fits.
    return "Coercions::toTimeOrNull(__V__.s, __V__.f)", Obj([("s", s), ("f", [Obj([("format", n)]) for n in names])]), expected


# Match each accepted spelling independently of how the test generated it.
NUMBER_PATTERNS = {
    "#": r"-?[0-9]+(?:\.[0-9]+)?",
    "#0.00": r"-?[0-9]+\.[0-9]{2}",
    "#,##0.00": r"-?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)\.[0-9]{2}",
}


@kind("coercions-tonumberornull", 2)
def _():
    n = D(R.randint(-10**7, 10**7)).scaleb(-R.choice([0, 2]))
    plain, grouped = f"{n}", f"{n:,}"
    s = R.choice([plain, grouped]) if R.random() < 0.85 else R.choice(["n/a", "", "12abc", "--1"])
    names = R.sample(list(NUMBER_PATTERNS), R.randint(0, 3))
    expected = None
    if any(re.fullmatch(NUMBER_PATTERNS[name], s) for name in names):
        expected = D(s.replace(",", ""))
    return "Coercions::toNumberOrNull(__V__.s, __V__.f)", Obj([("s", s), ("f", [Obj([("format", m)]) for m in names])]), expected


@kind("coercions-touri", 2)
def _():
    if R.random() < 0.2:
        bad = R.choice(["a b", "http://h/%zz", "x y:z", "http://h/a b"])
        return "Coercions::toUri(__V__)", bad, Fails("InvalidArgument")
    uri, _ = random_uri()
    return "Coercions::toUri(__V__)", uri, uri


# lina::core::URL ----------------------------------------------------------

UNRESERVED = "abcdefghijklmnopqrstuvwxyz0123456789-._~"


def uri_segment(allow_escape=True):
    out, plain = "", ""
    for _ in range(R.randint(0, 5)):
        if allow_escape and R.random() < 0.15:
            c = R.choice([" ", "A", "é", "/"])
            encoded = quote(c, safe="")
            out += encoded
            plain += c
        else:
            c = R.choice(UNRESERVED)
            out += c
            plain += c
    return out, plain


def random_uri():
    """A URI and its parts, decoded, as parseURI gives them."""
    parts = {}
    text_ = ""
    if R.random() < 0.8:
        scheme = R.choice(["http", "https", "ftp"])
        host = R.choice(["shop.example", "h.example", "localhost", "10.0.0.1"])
        parts.update(scheme=scheme, host=host, isAbsolute=True, isOpaque=False)
        authority = host
        if R.random() < 0.2:
            user = R.choice(["ana", "u:p"])
            authority = user + "@" + authority
            parts["user"] = user
        if R.random() < 0.3:
            port = R.randint(1, 65535)
            authority += f":{port}"
            parts["port"] = D(port)
        parts["authority"] = authority
        text_ = f"{scheme}://{authority}"
    else:
        parts.update(isAbsolute=False, isOpaque=False)
    path, plain = "", ""
    for _ in range(R.randint(0, 3)):
        raw, decoded = uri_segment()
        if not raw:
            raw, decoded = "p", "p"  # `//` would start an authority
        path += "/" + raw
        plain += "/" + decoded
    text_ += path
    parts["path"] = plain
    if R.random() < 0.4:
        raw, decoded = uri_segment()
        text_ += "?" + raw
        parts["query"] = decoded
    if R.random() < 0.3:
        raw, decoded = uri_segment()
        text_ += "#" + raw
        parts["fragment"] = decoded
    parts["raw"] = text_
    parts["isValid"] = True
    return text_, parts


@kind("url-parseuri", 3)
def _():
    if R.random() < 0.1:
        bad = R.choice(["not a uri%", "http://h/%zz", "a b"])
        return "URL::parseURI(__V__)", bad, Unordered({"isValid": False, "raw": bad})
    uri, parts = random_uri()
    return "URL::parseURI(__V__)", uri, Unordered(parts)


def encode_component(s):
    return quote(s, safe="-_.!~*'()")


@kind("url-compose", 2)
def _():
    values = [text(0, 5) for _ in range(R.randint(0, 3))]
    parts = [text(0, 5) for _ in range(len(values) + 1)]
    expected = parts[0] + "".join(encode_component(v) + p for v, p in zip(values, parts[1:]))
    if R.random() < 0.1:
        return "URL::compose(__V__.p, __V__.v)", Obj([("p", parts[:len(values)] or ["x"]), ("v", values + ["y"])]), Fails("CoercionFailed")
    return "URL::compose(__V__.p, __V__.v)", Obj([("p", parts), ("v", values)]), expected


# lina::module::Mime -------------------------------------------------------

TSPECIALS = set('()<>@,;:\\"/[]?= ')


def mime_value():
    return R.choice(["UTF-8", "1", "", "x y", 'q"t', "a/b", "é", "a;b", "back\\slash", "tab\there", "v1.2"])


def mime_record():
    kind_ = R.choice(["text", "application", "image", "*"])
    subtype = R.choice(["csv", "json", "plain", "*", "vnd.api+json", "x-www-form-urlencoded"])
    names = R.sample(["charset", "q", "boundary", "x-a"], R.randint(0, 3))
    return Obj([("type", kind_), ("subtype", subtype), ("parameters", Obj([(n, mime_value()) for n in names]))])


def mime_quote(v):
    # A value that is no token (RFC 2045) is quoted, `"` and `\` escaped.
    if v and all(33 <= ord(c) < 127 and c not in TSPECIALS for c in v):
        return v
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'


@kind("mime-tostring", 2)
def _():
    m = mime_record()
    t, s, params = (dict(m.items)[k] for k in ("type", "subtype", "parameters"))
    return "Mime::toString(__V__)", m, f"{t}/{s}" + "".join(f";{k}={mime_quote(v)}" for k, v in params.items)


@kind("mime-roundtrip", 2)
def _():
    m = mime_record()
    t, s, params = (dict(m.items)[k] for k in ("type", "subtype", "parameters"))
    if any(c in v for _, v in params.items for c in "\t"):
        params = Obj([(k, v.replace("\t", " ")) for k, v in params.items])
        m = Obj([("type", t), ("subtype", s), ("parameters", params)])
    # Written with random case and spaces, then read: type, subtype and
    # parameter names are lower-cased, values kept.
    def jumble(x):
        return "".join(c.upper() if R.random() < 0.3 else c for c in x)
    written = f"{jumble(t)}/{jumble(s)}" + "".join(
        f"{R.choice([';', '; ', ' ; '])}{jumble(k)}={mime_quote(v)}" for k, v in params.items)
    return ("Mime::fromString(__V__)", written,
            Obj([("success", True), ("result", Obj([("type", t.lower()), ("subtype", s.lower()), ("parameters", params)]))]))


@kind("mime-ishandledby", 2)
def _():
    a, b = mime_record(), mime_record()
    def parts(m):
        d = dict(m.items)
        return d["type"], d["subtype"]
    (ht, hs), (t, s) = parts(a), parts(b)
    if R.random() < 0.3:
        t, s = R.choice([ht, ht.upper()]), R.choice([s, hs, hs.upper()])
        b = Obj([("type", t), ("subtype", s), ("parameters", Obj())])
    kind_ok = ht == "*" or ht.lower() == t.lower()
    sub_ok = hs == "*" or hs.lower() == s.lower() or (
        hs.startswith("*") and len(hs) > 1 and s.lower().endswith(hs[1:].lower()))
    return "Mime::isHandledBy(__V__.a, __V__.b)", Obj([("a", a), ("b", b)]), kind_ok and sub_ok


# lina::module::Multipart --------------------------------------------------

def part_model(name, v, mime, file_name):
    headers = []
    if mime:
        headers.append(("Content-Type", mime))
    disposition = [("name", name)] + ([("filename", file_name)] if file_name else [])
    headers.append(("Content-Disposition", Obj(disposition)))
    return Obj([("headers", Obj(headers)), ("content", v)])


@kind("multipart-field", 2)
def _():
    name, v = R.choice(["sku", "qty", "a b", "ü"]), value(1)
    mime = R.choice(["", "", "application/json", "text/plain"])
    file_name = R.choice(["", "", "f.json", "a b.txt"])
    if R.random() < 0.5:
        expr = "Multipart::field(__V__.n, __V__.v, __V__.m, __V__.f)"
    else:
        expr = "Multipart::field({name: __V__.n, value: __V__.v, mime: __V__.m, fileName: __V__.f})"
    return expr, Obj([("n", name), ("v", v), ("m", mime), ("f", file_name)]), part_model(name, v, mime, file_name)


@kind("multipart-form")
def _():
    fields = [(R.choice(["a", "b", "sku"]), text(0, 4)) for _ in range(R.randint(0, 4))]
    expr = "Multipart::form(__V__ map (f) -> Multipart::field(f.n, f.v))"
    return (expr, [Obj([("n", n), ("v", v)]) for n, v in fields],
            Obj([("parts", Obj([(n, part_model(n, v, "", "")) for n, v in fields]))]))


# lina::core::Binaries -----------------------------------------------------

@kind("binaries-concatwith", 2)
def _():
    a = None if R.random() < 0.15 else bytes(R.randrange(256) for _ in range(R.randint(0, 6)))
    b = None if R.random() < 0.15 and a is not None else bytes(R.randrange(256) for _ in range(R.randint(0, 6)))
    def operand(x):
        return "null" if x is None else f'Binaries::fromHex("{x.hex()}")'
    return (f"Binaries::toHex(Binaries::concatWith({operand(a)}, {operand(b)}))", None,
            ((a or b"") + (b or b"")).hex().upper())


@kind("binaries-writelines", 2)
def _():
    lines = [text(0, 5) for _ in range(R.randint(0, 4))]
    name = R.choice(["UTF-8", "UTF-16LE", "UTF-16BE", "ISO-8859-1", "UTF-16"])
    data = "".join(line + "\n" for line in lines)
    try:
        # UTF-16 writes a byte order mark, when it writes anything, and
        # big-endian units.
        if name == "UTF-16":
            encoded = (b"\xfe\xff" + data.encode("utf-16-be")) if data else b""
        else:
            encoded = data.encode(CHARSETS[name])
        expected = encoded.hex().upper()
    except UnicodeEncodeError:
        expected = Fails("CoercionFailed")
    return "Binaries::toHex(Binaries::writeLinesWith(__V__.l, __V__.c))", Obj([("l", lines), ("c", name)]), expected


@kind("binaries-readlines", 2)
def _():
    s = "".join(R.choice(["a", "é", " ", "\n", "\r", "\r\n", "😀", "x"]) for _ in range(R.randint(0, 8)))
    name = R.choice(["UTF-8", "UTF-16LE", "UTF-16BE"])
    pieces = re.split(r"\r\n|\r|\n", s)
    # Lines end at a line break: a break at the end ends the last line.
    if pieces and pieces[-1] == "":
        pieces.pop()
    return ("Binaries::readLinesWith(Binaries::fromHex(__V__.h), __V__.c)",
            Obj([("h", s.encode(CHARSETS[name]).hex()), ("c", name)]), pieces)


# lina::core::Dates --------------------------------------------------------

@kind("dates-localdatetime", 2)
def _():
    y, mo, d = R.randint(-9999, 9999), R.randint(1, 12), R.randint(1, 31)
    h, mi = R.randint(0, 23), R.randint(0, 59)
    s = D(R.randint(0, 59)) + (D(R.randint(0, 999999999)).scaleb(-9) if R.random() < 0.4 else 0)
    roll = R.random()
    if roll < 0.05:
        y = R.choice([10000, -10000])
    elif roll < 0.1:
        s = D("1.0000000001")
    elif roll < 0.15:
        mi = 60
    parts = Obj([("year", D(y)), ("month", D(mo)), ("day", D(d)), ("hour", D(h)), ("minutes", D(mi)), ("seconds", s)])
    if abs(y) > 9999 or mi > 59 or s.as_tuple().exponent < -9:
        return "Dates::localDateTime(__V__)", parts, Fails()
    days = [31, 29 if (y % 4 == 0 and (y % 100 != 0 or y % 400 == 0)) else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    if d > days[mo - 1]:
        return "Dates::localDateTime(__V__)", parts, Fails("CoercionFailed", "InvalidArgument")
    year = f"-{abs(y):04d}" if y < 0 else f"{y:04d}"
    whole, fraction = divmod(s, 1)
    fraction_text = ("." + f"{fraction:.9f}"[2:].rstrip("0")) if fraction else ""
    # dynamic.md 4.9.4: fractional seconds are trimmed.
    return "Dates::localDateTime(__V__)", parts, Tmp(f"{year}-{mo:02d}-{d:02d}T{h:02d}:{mi:02d}:{int(whole):02d}{fraction_text}")


# lina::util::Timer ---------------------------------------------------------

@kind("timer-tomilliseconds", 2)
def _():
    moment = datetime(1900, 1, 1, tzinfo=timezone.utc) + timedelta(seconds=R.randint(0, 6 * 10**9))
    offset = R.choice([0, 3600, -18000, 19800])
    nanos = R.choice([0, R.randint(0, 999999999)])
    local = moment + timedelta(seconds=offset)
    fraction = f".{nanos:09d}".rstrip("0").rstrip(".")
    literal = f"{local:%Y-%m-%dT%H:%M:%S}{fraction}{offset_text(offset)}"
    epoch_nanos = int((moment - datetime(1970, 1, 1, tzinfo=timezone.utc)).total_seconds()) * 10**9 + nanos
    # Rounded down, as toNumber rounds epoch seconds down.
    return f"Timer::toMilliseconds(|{literal}|)", None, D(epoch_nanos // 10**6)


# lina::util::Math ---------------------------------------------------------

def reference_trig(function, x):
    # Some system tan implementations miss the nearest binary64 by two
    # steps. Sum the sine and cosine series before rounding to binary64.
    if function not in ("sin", "cos", "tan"):
        return getattr(math, function)(x)
    with localcontext():
        pi = constant_pi()
        a = D.from_float(x).remainder_near(2 * pi)

        def series(term, n):
            total = term
            while True:
                term *= -a * a / ((n + 1) * (n + 2))
                if total + term == total:
                    return total
                total += term
                n += 2

        if function == "sin":
            return float(series(a, 1))
        cosine = series(D(1), 0)
        if function == "cos":
            return float(cosine)
        return float(series(a, 1) / cosine)


@kind("math-trigonometry", 3)
def _():
    function = R.choice(["sin", "cos", "tan", "asin", "acos", "atan"])
    x = D(R.randint(-40000, 40000)).scaleb(-R.randint(0, 4))
    if function in ("asin", "acos") and R.random() < 0.8:
        x = D(R.randint(-10000, 10000)).scaleb(-4)
    f = float(x)
    if function in ("asin", "acos") and abs(f) > 1:
        # The reference: null outside -1..1.
        return f"Math::{function}(__V__)", x, None
    result = reference_trig(function, f)
    def close(got):
        """The reference result to one unit in the last place."""
        return isinstance(got, Decimal) and abs(float(got) - result) <= math.ulp(result)
    close.__doc__ = f"{result!r} to one ulp"
    return f"Math::{function}(__V__)", x, close


def constant_e(digits=40):
    getcontext().prec = digits + 10
    total, term, n = D(1), D(1), 1
    while term > D(10) ** -(digits + 5):
        term /= n
        total += term
        n += 1
    return total


def constant_pi(digits=40):
    getcontext().prec = digits + 10
    def arctan_inverse(x):
        x = D(x)
        total, power, n, sign = D(0), 1 / x, 1, 1
        while power > D(10) ** -(digits + 5):
            total += sign * power / n
            power /= x * x
            n += 2
            sign = -sign
        return total
    return 16 * arctan_inverse(5) - 4 * arctan_inverse(239)


def round34(x):
    getcontext().prec = 34
    return +x


@kind("math-constants")
def _():
    # The reference: π and e to 34 significant digits, the precision of `/`.
    name = R.choice(["PI", "E"])
    expected = round34(constant_pi() if name == "PI" else constant_e())
    getcontext().prec = 28
    return f"Math::{name}", None, expected


# lina::util::Diff ---------------------------------------------------------

def mutate(v):
    """`v` with one change, and the paths where diff reports it."""
    if isinstance(v, Obj) and v.items and R.random() < 0.7:
        i = R.randrange(len(v.items))
        k, child = v.items[i]
        changed, paths = mutate(child)
        items = list(v.items)
        items[i] = (k, changed)
        return Obj(items), [f".{k}" + p for p in paths]
    if isinstance(v, list) and v and R.random() < 0.7:
        i = R.randrange(len(v))
        changed, paths = mutate(v[i])
        items = list(v)
        items[i] = changed
        return items, [f"[{i}]" + p for p in paths]
    if isinstance(v, list) and R.random() < 0.5:
        return v + [D(1)], [""]
    other = R.choice([D(7), "x7", True, None, [], Obj()])
    if equal(other, v):
        other = D(8)
    return other, [""]


@kind("diff-diff", 3)
def _():
    base = unique_obj(["a", "b", "c", "d"], 2)
    if R.random() < 0.3:
        return "Diff::diff(__V__, __V__)", base, Obj([("matches", True), ("diffs", [])])
    changed, paths = mutate(base)
    if R.random() < 0.2 and len(base.items) > 1:
        # Entries in another order differ, unless `unordered` is true.
        shuffled = Obj(list(reversed(base.items)))
        return ("Diff::diff(__V__.a, __V__.b, {unordered: true})", Obj([("a", base), ("b", shuffled)]),
                Obj([("matches", True), ("diffs", [])]))
    expected_paths = sorted("(root)" + p for p in paths)
    def check(result):
        """matches false, with a diff at each changed path"""
        if not isinstance(result, Obj):
            return False
        fields = dict(result.items)
        found = sorted(dict(d.items)["path"] for d in fields.get("diffs", []))
        return fields.get("matches") is False and found == expected_paths
    return "Diff::diff(__V__.a, __V__.b)", Obj([("a", changed), ("b", base)]), check


# lina::util::Tree ---------------------------------------------------------

def selector_name(key):
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
        return key
    escaped = key.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$")
    return f'"{escaped}"'


def path_string(path):
    out = ""
    for kind_, selector in path:
        if kind_ == "Object":
            out += "." + selector_name(selector)
        elif kind_ == "Attribute":
            out += ".@" + selector_name(selector)
        else:
            out += f"[{selector}]"
    return out


def map_leaves(v, f, path=()):
    if isinstance(v, Obj):
        return Obj([(k, map_leaves(c, f, path + (("Object", str(k)),))) for k, c in v.items])
    if isinstance(v, list):
        return [map_leaves(c, f, path + (("Array", i),)) for i, c in enumerate(v)]
    return f(v, path)


@kind("tree-mapleafvalues", 3)
def _():
    v = value(3, KEYS + ODD_KEYS)
    return ("Tree::mapLeafValues(__V__, (v, p) -> Tree::asExpressionString(p))", v,
            map_leaves(v, lambda leaf, path: path_string(path)))


def path_element(kind_, selector):
    return Obj([("kind", kind_), ("selector", selector), ("namespace", None)])


@kind("tree-path-functions", 2)
def _():
    path = []
    for _ in range(R.randint(0, 4)):
        roll = R.random()
        if roll < 0.5:
            path.append(("Object", R.choice(KEYS + ODD_KEYS)))
        elif roll < 0.8:
            path.append(("Array", R.randint(0, 12)))
        else:
            path.append(("Attribute", R.choice(KEYS + ODD_KEYS)))
    operand = [path_element(k, D(s) if k == "Array" else s) for k, s in path]
    function = R.choice(["asExpressionString", "isArrayType", "isObjectType", "isAttributeType"])
    if function == "asExpressionString":
        return "Tree::asExpressionString(__V__)", operand, path_string(path)
    wanted = {"isArrayType": "Array", "isObjectType": "Object", "isAttributeType": "Attribute"}[function]
    return f"Tree::{function}(__V__)", operand, bool(path) and path[-1][0] == wanted


def keep(v):
    """The criteria `(v, p) -> !(v is Number) || v > 0`."""
    return not isinstance(v, Decimal) or v > 0


def filter_tree(v):
    # Every node, container or leaf, for which the criteria is false goes,
    # with what it holds; the root always stays.
    if isinstance(v, Obj):
        return Obj([(k, filter_tree(c)) for k, c in v.items if keep(c)])
    if isinstance(v, list):
        return [filter_tree(c) for c in v if keep(c)]
    return v


def filter_leaves(v, in_kind):
    if isinstance(v, Obj):
        return Obj([(k, filter_leaves(c, in_kind)) for k, c in v.items
                    if in_kind != "object" or is_container(c) or keep(c)])
    if isinstance(v, list):
        return [filter_leaves(c, in_kind) for c in v if in_kind != "array" or is_container(c) or keep(c)]
    return v


def number_tree(depth=3):
    roll = R.random()
    if depth <= 0 or roll < 0.45:
        return R.choice([D(R.randint(-2, 3)), D(R.randint(-2, 3)), "x", None])
    if roll < 0.75:
        return [number_tree(depth - 1) for _ in range(R.randint(0, 3))]
    return Obj([(R.choice(KEYS), number_tree(depth - 1)) for _ in range(R.randint(0, 3))])


@kind("tree-filters", 3)
def _():
    v = number_tree()
    function = R.choice(["filterTree", "filterArrayLeafs", "filterObjectLeafs"])
    expected = {"filterTree": filter_tree, "filterArrayLeafs": lambda x: filter_leaves(x, "array"),
                "filterObjectLeafs": lambda x: filter_leaves(x, "object")}[function](v)
    return f"Tree::{function}(__V__, (v, p) -> !(v is Number) || v > 0)", v, expected


def nodes_below(v):
    for c in (v.items if isinstance(v, Obj) else enumerate(v) if isinstance(v, list) else []):
        child = c[1]
        yield child
        yield from nodes_below(child)


@kind("tree-nodeexists", 2)
def _():
    v = number_tree()
    target = R.choice([D(1), D(3), "x", None])
    # True when the criteria holds below the root, or for a scalar root.
    candidates = list(nodes_below(v)) if is_container(v) else [v]
    return ("Tree::nodeExists(__V__.v, (v, p) -> v == __V__.t)", Obj([("v", v), ("t", target)]),
            any(equal(c, target) for c in candidates))


# lina::util::Values -------------------------------------------------------

@kind("values-elements")
def _():
    roll = R.random()
    name = R.choice(KEYS + ODD_KEYS)
    if roll < 0.33:
        return "Values::attr(__V__)", name, Obj([("kind", "Attribute"), ("namespace", None), ("selector", name)])
    if roll < 0.66:
        return "Values::field(__V__)", name, Obj([("kind", "Object"), ("namespace", None), ("selector", name)])
    n = R.choice([D(0), D(3), D(-1), D("1.5")])
    if n != n.to_integral_value():
        return "Values::index(__V__)", n, Fails("InvalidArgument")
    return "Values::index(__V__)", n, Obj([("kind", "Array"), ("namespace", None), ("selector", n)])


def mask_model(v, selector, last=None):
    if isinstance(v, Obj):
        return Obj([(k, mask_model(c, selector, str(k))) for k, c in v.items])
    if isinstance(v, list):
        return [mask_model(c, selector, i) for i, c in enumerate(v)]
    return "*" if last is not None and type(last) is type(selector) and last == selector else v


@kind("values-mask", 2)
def _():
    v = value(3)
    selector = R.choice(KEYS[:4] + [0, 1])
    operand = D(selector) if isinstance(selector, int) else selector
    return 'Values::mask(__V__.v, __V__.s) with "*"', Obj([("v", v), ("s", operand)]), mask_model(v, selector)


class Mismatch(Exception):
    pass


def update_model(v, path):
    if not path:
        return "new"
    step, rest = path[0], path[1:]
    if v is None:
        return None
    if isinstance(v, Obj):
        if not isinstance(step, str):
            return v
        return Obj([(k, update_model(c, rest) if k == step else c) for k, c in v.items])
    if isinstance(v, list):
        if isinstance(step, int):
            index = step + len(v) if step < 0 else step
            return [update_model(c, rest) if i == index else c for i, c in enumerate(v)]
        # A field step applies to every item, which must be an object or null.
        out = []
        for c in v:
            if not (c is None or isinstance(c, Obj)):
                raise Mismatch
            out.append(update_model(c, path))
        return out
    raise Mismatch


@kind("values-update", 3)
def _():
    v = R.choice([unique_obj(KEYS[:4], 2), [unique_obj(KEYS[:4], 1) for _ in range(R.randint(0, 3))], value(3, KEYS[:4])])
    if not (v is None or is_container(v)):
        v = [v]
    path = [R.choice(KEYS[:4] + [0, 1, -1]) for _ in range(R.randint(1, 3))]
    operand = [D(s) if isinstance(s, int) else s for s in path]
    try:
        expected = update_model(v, path)
    except Mismatch:
        expected = Fails("TypeMismatch")
    return 'Values::update(__V__.v, __V__.p) with "new"', Obj([("v", v), ("p", operand)]), expected


# lina::Runtime and lina::Test ---------------------------------------------

@kind("runtime-fail", 2)
def _():
    message = text(0, 8)
    roll = R.random()
    if roll < 0.3:
        return "Runtime::fail(__V__)", message, Fails("UserFailure")
    if roll < 0.5:
        expected = Obj([("success", False), ("error", Obj([("kind", "UserFailure"), ("message", message)]))])
        return ("do { var r = try(() -> Runtime::fail(__V__)) --- {success: r.success, error: {kind: r.error.kind, message: r.error.message}} }",
                message, expected)
    if roll < 0.8:
        v, flag = value(1), R.random() < 0.5
        return ("Runtime::failIf(__V__.v, (x) -> __V__.f, __V__.m)", Obj([("v", v), ("f", flag), ("m", message)]),
                Fails("UserFailure") if flag else v)
    first_ok, v = R.random() < 0.5, value(1)
    expr = ("Runtime::orElseTry(try(() -> if (__V__.f) __V__.v else Runtime::fail(__V__.m)), () -> [__V__.v])")
    expected = Obj([("success", True), ("result", v if first_ok else [v])])
    return expr, Obj([("f", first_ok), ("v", v), ("m", message)]), expected


@kind("runtime-eval", 2)
def _():
    a, b, c = (D(R.randint(-50, 50)) for _ in range(3))
    source = f"{a} + {b} * {c}"
    expected = Obj([("success", True), ("result", Obj([("value", a + b * c), ("logs", [])]))])
    return 'Runtime::eval("main.lina", {"main.lina": __V__})', source, expected


# `run`: the nested script's output, written in the format of its `output`
# directive (application/lina without one, formats.md 5.1.4), as a Binary
# with the media type and the encoding it was written in.
RUN_VIEW = ("do {{ var r = Runtime::run(\"main.lina\", {{\"main.lina\": __V__.src}}, {inputs}) --- "
            "if (r.success) {{ok: true, mime: r.result.mimeType, encoding: r.result.encoding, "
            "hex: Binaries::toHex(r.result.value)}} else {{ok: false, kind: r.error.kind}} }}")


def run_expr(inputs="null"):
    return RUN_VIEW.format(inputs=inputs)


def entries(o):
    return {str(k): v for k, v in o.items}


class JsonPairs(list):
    """A JSON object read back by Python's json, its pairs in order."""


def json_same(model, got):
    """A model value and the value Python's json reads from Lina's JSON:
    numbers by value, objects pair by pair in order."""
    if isinstance(model, Obj):
        return isinstance(got, JsonPairs) and len(model.items) == len(got) and all(
            str(k) == gk and json_same(v, gv) for (k, v), (gk, gv) in zip(model.items, got))
    if isinstance(model, list):
        return isinstance(got, list) and not isinstance(got, JsonPairs) and len(model) == len(got) and all(
            json_same(m, g) for m, g in zip(model, got))
    if isinstance(model, bool) or model is None:
        return got is model
    if isinstance(model, Decimal):
        return isinstance(got, Decimal) and got == model
    return isinstance(got, str) and got == str(model)


def decode(data, name):
    """Text in the named charset (formats.md 5.1.6): only UTF-16 writes a
    byte order mark, big endian, before the first character."""
    if name == "UTF-16":
        if data and data[:2] != b"\xfe\xff":
            raise ValueError("no big-endian byte order mark")
        return data[2:].decode("utf-16-be")
    return data.decode(CHARSETS[name])


def run_checker(mime, encoding, read_back, doc):
    """A check of `run`'s result: ok, the media type and encoding, and the
    decoded output as `read_back` judges it."""
    def check(result):
        if not isinstance(result, Obj):
            return False
        r = entries(result)
        if r.get("ok") is not True or r.get("mime") != mime or r.get("encoding") != encoding:
            return False
        try:
            return read_back(bytes.fromhex(r["hex"]))
        except (ValueError, UnicodeDecodeError):
            return False
    check.__doc__ = doc
    return check


@kind("runtime-run-json", 2)
def _():
    v = value(2, KEYS + ODD_KEYS)
    name = R.choice([None, "UTF-8", "UTF-16", "UTF-16LE", "UTF-16BE", "ISO-8859-1"])
    indent = R.choice([None, True, False])
    props = ([f'encoding="{name}"'] if name else []) + ([f"indent={str(indent).lower()}"] if indent is not None else [])
    source = "%lina 0.1\noutput application/json" + (" " + ", ".join(props) if props else "") + "\n---\n" + literal(v)
    encoding = name or "UTF-8"

    def read_back(data):
        text = decode(data, encoding)
        if indent is False and "\n" in text:
            return False
        return json_same(v, json.loads(text, parse_float=D, parse_int=D, object_pairs_hook=JsonPairs))
    return run_expr(), Obj([("src", source)]), run_checker("application/json", encoding, read_back,
                                                           f"the JSON of {show(v)} in {encoding}")


@kind("runtime-run-csv", 2)
def _():
    keys = R.sample(KEYS + ODD_KEYS[:4], R.randint(2, 4))
    rows = [[text(0, 5) for _ in keys] for _ in range(R.randint(1, 4))]
    separator = R.choice([None, ",", ";", "|", "\t"])
    v = [Obj(list(zip(keys, row))) for row in rows]
    prop = f' separator="{separator}"'.replace("\t", "\\t") if separator else ""
    source = "%lina 0.1\noutput application/csv" + prop + "\n---\n" + literal(v)

    def read_back(data):
        # The output reads back with the same separator (formats.md 5.4.3).
        parsed = list(csv.reader(io.StringIO(data.decode("utf-8"), newline=""), delimiter=separator or ","))
        return parsed == [keys] + rows
    return run_expr(), Obj([("src", source)]), run_checker("application/csv", "UTF-8", read_back,
                                                           f"the CSV of {show(v)}")


@kind("runtime-run-default", 2)
def _():
    v = value(2, KEYS + ODD_KEYS)
    source = "%lina 0.1\n---\n" + literal(v)

    def read_back(data):
        return same(v, read(data.decode("utf-8")))
    return run_expr(), Obj([("src", source)]), run_checker("application/lina", "UTF-8", read_back,
                                                           f"{show(v)} in the Lina format")


@kind("runtime-run-text")
def _():
    s = text(0, 8)
    name = R.choice(["UTF-8", "UTF-16", "UTF-16LE", "ISO-8859-1"])
    source = f'%lina 0.1\noutput text/plain encoding="{name}"\n---\n' + literal(s)
    try:
        if name == "UTF-16":
            want = (b"\xfe\xff" + s.encode("utf-16-be")) if s else b""
        else:
            want = s.encode(CHARSETS[name])
    except UnicodeEncodeError:
        # A character the charset lacks is an error in plain text (5.1.6).
        return run_expr(), Obj([("src", source)]), lambda r: isinstance(r, Obj) and entries(r).get("ok") is False
    return run_expr(), Obj([("src", source)]), run_checker("text/plain", name, lambda data: data == want,
                                                           f"{want.hex()} ({name})")


@kind("runtime-run-failure")
def _():
    source, error = R.choice([
        # dynamic.md, error kinds: a name that is not bound fails when it is
        # evaluated, as it may name an input.
        ('%lina 0.1\n---\nfail("no")', "UnresolvedReference"),
        ("%lina 0.1\nimport fail from lina::Runtime\n---\nfail(\"no\")", "UserFailure"),
        ("%lina 0.1\n---\n1 / 0", "DivisionByZero"),
        ("%lina 0.1\n---\n[1, ", "CompileFailed"),
        ("%lina 0.1\n---\nnope + 1", "UnresolvedReference"),
    ])
    return run_expr(), Obj([("src", source)]), Obj([("ok", False), ("kind", error)])


@kind("runtime-run-inputs", 2)
def _():
    # A reader input is read in its media type; input values are given as
    # they are.
    p, x = value(2), value(1)
    pairs = Obj([("p", p), ("x", x)])
    source = "%lina 0.1\ninput payload application/json\noutput application/json\n---\n{p: payload, x: x}"
    payload = to_json_text(p).encode("utf-8")
    inputs = '{payload: {value: Binaries::fromHex(__V__.hex), mimeType: "application/json"}}, {x: __V__.x}'
    return (run_expr(inputs), Obj([("src", source), ("hex", payload.hex()), ("x", x)]),
            run_checker("application/json", "UTF-8",
                        lambda data: json_same(pairs, json.loads(data, parse_float=D, parse_int=D, object_pairs_hook=JsonPairs)),
                        f"the JSON of {show(pairs)}"))


def to_json_text(v):
    if isinstance(v, Obj):
        return "{" + ",".join(json.dumps(str(k), ensure_ascii=False) + ":" + to_json_text(x) for k, x in v.items) + "}"
    if isinstance(v, list):
        return "[" + ",".join(to_json_text(x) for x in v) + "]"
    if isinstance(v, Decimal):
        return str(v)
    return json.dumps(v, ensure_ascii=False)


@kind("test-assertions", 3)
def _():
    a = value(2)
    b = a if R.random() < 0.5 else value(2)
    function = R.choice(["assertEquals", "assertNotEquals", "assert", "assertFails", "test"])
    pair = Obj([("a", a), ("b", b)])
    if function == "assertEquals":
        return "Test::assertEquals(__V__.a, __V__.b)", pair, True if equal(a, b) else Fails()
    if function == "assertNotEquals":
        return "Test::assertNotEquals(__V__.a, __V__.b)", pair, Fails() if equal(a, b) else True
    if function == "assert":
        flag = R.random() < 0.5
        return "Test::assert(__V__)", flag, True if flag else Fails()
    message = text(0, 6)
    if function == "assertFails":
        part = message[:R.randint(0, len(message))]
        return "Test::assertFails(() -> Runtime::fail(__V__.m), __V__.p)", Obj([("m", message), ("p", part)]), message
    passes = R.random() < 0.5
    expected = Obj([("name", message), ("passed", passes), ("message", None if passes else message)])
    return ("Test::test(__V__.m, () -> if (__V__.p) 1 else Runtime::fail(__V__.m))",
            Obj([("m", message), ("p", passes)]), expected)


# lina::core::Types --------------------------------------------------------
# A type is (kind, data); `decl` writes it as Lina type syntax and `name`
# gives what nameOf gives for its base type.

PRIMITIVES = ["String", "Number", "Boolean", "Null", "Date", "DateTime", "LocalDateTime", "LocalTime", "Time",
              "TimeZone", "Period", "Binary", "Regex", "Range", "Key", "Uri", "Namespace", "Any", "Nothing", "Type"]
CHECKS = {"isStringType": "String", "isNumberType": "Number", "isBooleanType": "Boolean", "isNullType": "Null",
          "isDateType": "Date", "isDateTimeType": "DateTime", "isLocalDateTimeType": "LocalDateTime",
          "isLocalTimeType": "LocalTime", "isTimeType": "Time", "isTimeZoneType": "TimeZone",
          "isPeriodType": "Period", "isBinaryType": "Binary", "isRegexType": "Regex", "isRangeType": "Range",
          "isKeyType": "Key", "isUriType": "Uri", "isNamespaceType": "Namespace", "isAnyType": "Any",
          "isNothingType": "Nothing", "isTypeType": "Type", "isArrayType": "array", "isObjectType": "object",
          "isUnionType": "union", "isIntersectionType": "intersection", "isLiteralType": "literal",
          "isFunctionType": "function"}


def random_type(aliases, depth=2):
    roll = R.random()
    if aliases and roll < 0.15:
        return ("alias", R.choice(aliases))
    if depth <= 0 or roll < 0.45:
        return ("prim", R.choice(PRIMITIVES))
    if roll < 0.55:
        return ("literal", R.choice(['"paid"', "42", "true", '"ü"']))
    if roll < 0.65:
        return ("array", random_type(aliases, depth - 1))
    if roll < 0.75:
        fields = [(name, R.choice(["", "?", "*"]), random_type(aliases, depth - 1))
                  for name in R.sample(["a", "b", "sku", "qty"], R.randint(0, 3))]
        return ("object", fields)
    if roll < 0.85:
        return ("union", [random_type(aliases, depth - 1) for _ in range(R.randint(2, 3))])
    if roll < 0.92:
        return ("intersection", [("object", [(n, "", ("prim", "Number"))]) for n in R.sample(["a", "b", "c"], 2)])
    params = [(R.choice(["x", "y", "amount"]) + str(i), R.choice(["", "?"]) if i else "", random_type(aliases, depth - 1))
              for i in range(R.randint(0, 2))]
    # Optional parameters come last.
    seen = False
    fixed = []
    for name, opt, t in params:
        seen = seen or opt == "?"
        fixed.append((name, "?" if seen else "", t))
    return ("function", (fixed, random_type(aliases, depth - 1)))


def decl(t, top=True):
    k, data = t
    if k in ("prim", "alias", "literal"):
        return data
    if k == "array":
        return f"Array<{decl(data, False)}>"
    if k == "object":
        return "{" + ", ".join(f"{n}{o}: {decl(v, False)}" for n, o, v in data) + "}"
    if k in ("union", "intersection"):
        text_ = (" | " if k == "union" else " & ").join(decl(m, False) for m in data)
        return text_ if top else f"({text_})"
    params, ret = data
    text_ = "(" + ", ".join(f"{n}{o}: {decl(v, False)}" for n, o, v in params) + ") -> " + decl(ret, False)
    return text_ if top else f"({text_})"


def resolve(t, env):
    while t[0] == "alias":
        t = env[t[1]]
    return t


def flat_members(t, k, env):
    # Parentheses only group: unnamed members of the same kind give their
    # own members; an alias stays one member.
    out = []
    for m in t[1]:
        if m[0] == k:
            out += flat_members(m, k, env)
        else:
            out.append(m)
    return out


def base_name(t, env):
    """nameOf of a type without its alias name: a kind's name, a literal's
    type, or the members' names for unions and intersections."""
    if t[0] == "alias":
        return t[1]
    k, data = t
    if k == "prim":
        return data
    if k == "literal":
        return "String" if data.startswith('"') else "Boolean" if data == "true" else "Number"
    if k in ("union", "intersection"):
        return (" | " if k == "union" else " & ").join(base_name(m, env) for m in flat_members(t, k, env))
    return {"array": "Array", "object": "Object", "function": "Function"}[k]


def literal_value(data):
    if data.startswith('"'):
        return data[1:-1]
    return True if data == "true" else D(data)


@kind("types-reflection", 6)
def _():
    env, lines = {}, []
    for i in range(R.randint(1, 3)):
        t = random_type(list(env))
        name = f"T{i}"
        env[name] = t
        lines.append(f"type {name} = {decl(t)}")
    top = f"T{len(env) - 1}"
    if R.random() < 0.3:
        lines.append(f"type Top = {top}")
        env["Top"] = ("alias", top)
        top = "Top"
    resolved = resolve(env[top], env)
    k = resolved[0]
    checks, expected = [], []
    for function, wanted in CHECKS.items():
        checks.append(f"Types::{function}({top})")
        expected.append(resolved[1] == wanted if k == "prim" else k == wanted)
    checks.append(f"Types::nameOf({top})")
    expected.append(top)
    checks.append(f"Types::nameOf(Types::baseTypeOf({top}))")
    expected.append(base_name(resolved, env))
    if k == "array":
        checks.append(f"Types::nameOf(Types::arrayItem({top}))")
        expected.append(base_name(resolved[1], env))
        checks.append(f"Types::isReferenceType(Types::arrayItem({top}))")
        expected.append(resolved[1][0] == "alias")
    elif k in ("union", "intersection"):
        function = "unionItems" if k == "union" else "intersectionItems"
        checks.append(f"Types::{function}({top}) map Types::nameOf($)")
        expected.append([base_name(m, env) for m in flat_members(resolved, k, env)])
    elif k == "literal":
        checks.append(f"Types::literalValueOf({top})")
        expected.append(literal_value(resolved[1]))
    elif k == "object":
        checks.append(f"Types::objectFields({top}) map {{k: $.key.name.localName, r: $.required, p: $.repeated, v: Types::nameOf($.value)}}")
        expected.append([Obj([("k", n), ("r", o != "?"), ("p", o == "*"), ("v", base_name(v, env))]) for n, o, v in resolved[1]])
    elif k == "function":
        params, ret = resolved[1]
        checks.append(f"Types::functionParamTypes({top}) map {{n: $.name, o: $.optional, t: Types::nameOf($.paramType)}}")
        expected.append([Obj([("n", n), ("o", o == "?"), ("t", base_name(v, env))]) for n, o, v in params])
        checks.append(f"Types::nameOf(Types::functionReturnType({top}))")
        expected.append(base_name(ret, env))
    else:
        checks.append(f"Types::arrayItem({top})")
        return (f"do {{ {' '.join(lines)} --- [{', '.join(checks)}] }}", None,
                lambda result: False)  # replaced below
    return f"do {{ {' '.join(lines)} --- [{', '.join(checks)}] }}", None, expected


@kind("types-metadataof")
def _():
    metadata = Obj([(k, scalar()) for k in R.sample(["label", "n", "class", "unit"], R.randint(0, 3))])
    return "Types::metadataOf(typeOf(__V__.v <~ __V__.m))", Obj([("v", value(1)), ("m", metadata)]), metadata


# Running ----------------------------------------------------------------------

HEADER = "\n".join([
    "import lina::core::Arrays",
    "import lina::core::Objects",
    "import lina::core::Strings",
    "import lina::core::Binaries",
    "import lina::core::Dates",
    "import lina::core::Types",
    "import lina::core::URL",
    "import lina::module::Mime",
    "import lina::module::Multipart",
    "import lina::util::Coercions",
    "import lina::util::Diff",
    "import lina::util::Math",
    "import lina::util::Timer",
    "import lina::util::Tree",
    "import lina::util::Values",
    "import lina::Runtime",
    "import lina::System",
    "import lina::Test",
])


def generate():
    total = sum(weight for _, weight in KINDS.values())
    cases = []
    for name, (make, weight) in KINDS.items():
        for number_ in range(max(3, round(oracle.count * weight / total))):
            expr, operands, expected = make()
            if name == "types-reflection" and callable(expected) and not isinstance(expected, list):
                # A primitive base type has no members to inspect: the last
                # check must fail with TypeMismatch.
                expected = Fails("TypeMismatch")
            cases.append((f"{name}-{number_}", name, expr, operands, expected))
    return cases


# Property checks -------------------------------------------------------------
# One run each; every check is a case of its own kind.

UUID4 = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}")


def run_value(script, **options):
    run = oracle.run("%lina 0.1\n" + HEADER + "\noutput application/lina\n---\n" + script, **options)
    if not run.ok:
        return None, run.stderr.strip()[:300]
    return read(run.stdout.decode("utf-8")), run.stderr


def properties():
    checks = []

    def check(kind_, passed, detail):
        checks.append((kind_, passed, detail))

    script = """{
  uuids: (1 to 50) map (i) -> uuid(),
  randoms: (1 to 50) map (i) -> random(),
  ints: (1 to 50) map (i) -> randomInt(7),
  intOne: randomInt(1),
  badInts: [0, -1, 1.5] map ((b) -> Runtime::try(() -> randomInt(b)).error.kind),
  now: [now(), now()],
  sameNow: now() == now(),
  days: [Dates::today(), Dates::tomorrow(), Dates::yesterday(), now() as Date],
  ms: [Timer::currentMilliseconds(), Timer::toMilliseconds(now())],
  duration: Timer::duration(() -> sum([1, 2])),
  timed: Timer::time(() -> upper("lina")),
  boundary: (1 to 10) map (i) -> Multipart::generateBoundary(),
  boundary24: Multipart::generateBoundary(24),
  badBoundary: [0, 71, 1.5] map ((n) -> Runtime::try(() -> Multipart::generateBoundary(n)).error.kind),
  version: Runtime::version(),
  formats: Runtime::dataFormatsDescriptor() map {name: $.name, mime: $.defaultMimeType},
  logged: [log("oracle-p", {a: 1}), logWarn("oracle-w", 2), logWith("Error", "oracle-e", [3])]
}"""
    values, stderr = run_value(script)
    if values is None:
        check("properties-run", False, f"the property script failed: {stderr}")
        return checks
    v = {str(k): x for k, x in values.items}
    uuids = v["uuids"]
    check("uuid-v4", all(isinstance(u, str) and UUID4.fullmatch(u) for u in uuids) and len(set(uuids)) == len(uuids),
          f"uuid() gave {show(uuids[:3])}")
    randoms = v["randoms"]
    check("random-range", all(isinstance(x, Decimal) and 0 <= x < 1 for x in randoms) and len(set(randoms)) > 40,
          f"random() gave {show(randoms[:5])}")
    ints = v["ints"]
    check("randomint-range", all(isinstance(x, Decimal) and x == int(x) and 0 <= x < 7 for x in ints)
          and len(set(ints)) > 3 and v["intOne"] == 0, f"randomInt(7) gave {show(ints)}, randomInt(1) {v['intOne']}")
    check("randomint-bound", v["badInts"] == ["InvalidArgument"] * 3, f"randomInt(0, -1, 1.5) failed with {v['badInts']}")
    # dynamic.md 4.9.1: now() is a DateTime fixed for the whole run.
    first, second = v["now"]
    check("now-fixed", v["sameNow"] is True and first.text == second.text and first.kind == "DateTime",
          f"now() gave {first!r} and {second!r}")
    delta = abs((first.instant - datetime.now(timezone.utc)).total_seconds())
    check("now-clock", delta < 300, f"now() was {first!r}, {delta} seconds from this machine's clock")
    today, tomorrow, yesterday, now_date = (date.fromisoformat(d.text) for d in v["days"])
    check("today-relations", tomorrow == today + timedelta(days=1) and yesterday == today - timedelta(days=1)
          and abs((today - now_date).days) <= 1, f"today, tomorrow, yesterday, now() as Date gave {v['days']}")
    current, now_ms = v["ms"]
    check("currentmilliseconds", 0 <= current - now_ms < 300000, f"currentMilliseconds() {current}, now() {now_ms}")
    duration = {str(k): x for k, x in v["duration"].items}
    check("timer-duration", duration.get("result") == 3 and isinstance(duration.get("time"), Decimal) and duration["time"] >= 0,
          f"duration gave {show(v['duration'])}")
    timed = {str(k): x for k, x in v["timed"].items}
    check("timer-time", timed.get("result") == "LINA" and timed["start"].instant <= timed["end"].instant,
          f"time gave {show(v['timed'])}")
    boundaries = v["boundary"] + [v["boundary24"]]
    check("generateboundary", all(re.fullmatch(r"[A-Za-z0-9_-]+", b) for b in boundaries)
          and all(len(b) == 70 for b in v["boundary"]) and len(v["boundary24"]) == 24
          and len(set(v["boundary"])) == 10 and v["badBoundary"] == ["InvalidArgument"] * 3,
          f"boundaries {show(boundaries[:2])}, errors {v['badBoundary']}")
    check("runtime-version", v["version"] == "0.1", f"version() gave {v['version']!r}, the level of `%lina 0.1`")
    formats = {dict(f.items)["name"]: dict(f.items)["mime"] for f in v["formats"]}
    check("dataformats", formats.get("json") == "application/json" and formats.get("xml") == "application/xml"
          and formats.get("csv") == "application/csv", f"dataFormatsDescriptor gave {show(formats)}")
    check("log-returns", show(v["logged"]) == show([Obj([("a", D(1))]), D(2), [D(3)]]), f"logs gave {show(v['logged'])}")
    # Each log prints `prefix - value`, the value in the Lina format.
    starts = [line for line in stderr.splitlines() if "oracle-" in line]
    check("log-text", starts == ["oracle-p - {", "oracle-w - 2", "oracle-e - ["] and "a: 1" in stderr,
          f"the log output was {stderr!r}")

    # System: the variable this run sets, only with the Environment privilege.
    secret = "orácle 😀 " + str(R.randint(0, 10**9))
    values, stderr = run_value('[System::envVar("LINA_ORACLE_VAR"), System::envVar("LINA_ORACLE_UNSET"), '
                               'System::envVars().LINA_ORACLE_VAR]',
                               args=["--privileges", "Environment"], env={"LINA_ORACLE_VAR": secret})
    check("system-envvar", values == [secret, None, secret], f"envVar gave {show(values) if values else stderr}")
    values, stderr = run_value('Runtime::try(() -> System::envVar("LINA_ORACLE_VAR")).error.kind', env={"LINA_ORACLE_VAR": secret})
    check("system-privilege", values == "PermissionDenied", f"without the privilege envVar gave {values or stderr}")

    # Properties from a file, for prop and props.
    entries = {f"oracle.k{i}": text(1, 6, [(ASCII, 3), (LATIN, 1)]) for i in range(R.randint(1, 4))}
    properties_text = "".join(f"{k}={v}\n" for k, v in entries.items())
    keys = list(entries)
    values, stderr = run_value(f"[{', '.join(f'Runtime::prop({json.dumps(k)})' for k in keys)}, Runtime::prop(\"oracle.none\"), Runtime::props()]",
                               args=["--properties", "oracle.properties"], files=[("oracle.properties", properties_text)])
    expected = [entries[k] for k in keys] + [None]
    ok = values is not None and values[:-1] == expected and {str(k): x for k, x in values[-1].items} == entries
    check("runtime-props", ok, f"prop and props gave {show(values) if values else stderr}, expected {entries}")

    # locationString: the trimmed source line of the value's literal.
    literals = [show(value(2)) for _ in range(5)]
    body = "\n".join(f"var v{i} =   {lit}  " for i, lit in enumerate(literals))
    run = oracle.run("%lina 0.1\nimport lina::Runtime\noutput application/lina\n" + body + "\n---\n[" +
                     ", ".join(f"Runtime::locationString(v{i})" for i in range(len(literals))) + "]\n")
    got_lines = read(run.stdout.decode("utf-8")) if run.ok else run.stderr
    want = [f"var v{i} =   {lit}".strip() for i, lit in enumerate(literals)]
    check("runtime-locationstring", got_lines == want, f"locationString gave {show(got_lines)}, expected {show(want)}")
    return checks


# Resources ---------------------------------------------------------------------
# `evalUrl`, `runUrl` and `Multipart::file` read files the host grants
# (hosts.md, "Files scripts read"): `classpath:` URLs from the module roots
# (`--path`), the first root that has the file, and `file:` URLs from the
# file root (`--file-root`). Each case gets its own directory under two
# module roots and a file root, and the cases run in batches, one per host
# configuration.


def share(weight):
    total = sum(w for _, w in KINDS.values())
    return max(3, round(oracle.count * weight / total))


class Resources:
    def __init__(self):
        self.base = (oracle.scratch / f"resources-{oracle.seed}").resolve()
        shutil.rmtree(self.base, ignore_errors=True)
        self.m1, self.m2, self.files = self.base / "m1", self.base / "m2", self.base / "files"
        for d in (self.m1, self.m2, self.files):
            d.mkdir(parents=True)
        # A file outside every granted directory, which no URL may reach.
        self.outside = self.base / "outside.lina"
        self.outside.write_text("%lina 0.1\n---\n\"outside\"", encoding="utf-8")
        self.count = 0

    def put(self, root, path, data):
        target = root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data.encode("utf-8") if isinstance(data, str) else data)

    def fresh(self):
        self.count += 1
        return f"c{self.count}"

    def args(self):
        return ["--path", f"{self.m1}:{self.m2}", "--file-root", str(self.files)]


EVAL_VIEW = ("do { var r = Runtime::evalUrl(__V__) --- "
             "if (r.success) {ok: true, value: r.result.value} else {ok: false, kind: r.error.kind} }")
RUN_URL_VIEW = ("do { var r = Runtime::runUrl(__V__) --- "
                "if (r.success) {ok: true, mime: r.result.mimeType, encoding: r.result.encoding, "
                "hex: Binaries::toHex(r.result.value)} else {ok: false, kind: r.error.kind} }")
PART_VIEW = "do {{ var p = {call} --- {{headers: p.headers, hex: Binaries::toHex(p.content)}} }}"
DENIED = Fails("PermissionDenied")
MISSING = Fails("ResourceUnavailable")


def script_of(v):
    return "%lina 0.1\n---\n" + literal(v)


def url_case(res, c, v):
    """A URL to the script `%lina 0.1 --- v` (written by this function),
    and what reading it gives: the value, or the refusal hosts.md names."""
    source = script_of(v)
    ok = Obj([("ok", True), ("value", v)])
    roll = R.randrange(15)
    if roll == 0:
        res.put(res.m1, f"{c}/s.lina", source)
        return R.choice([f"classpath://{c}/s.lina", f"classpath:{c}/s.lina"]), ok
    if roll == 1:
        # Only the second root has it.
        res.put(res.m2, f"{c}/s.lina", source)
        return f"classpath://{c}/s.lina", ok
    if roll == 2:
        # The first root that has the file wins.
        res.put(res.m1, f"{c}/s.lina", source)
        res.put(res.m2, f"{c}/s.lina", script_of("second"))
        return f"classpath://{c}/s.lina", ok
    if roll == 3:
        return R.choice([f"classpath://{c}/none.lina", f"file:{c}/none.lina"]), MISSING
    if roll == 4:
        # A classpath path has no `..` at all, even one that stays inside.
        res.put(res.m1, f"{c}/s.lina", source)
        return R.choice([f"classpath://{c}/x/../s.lina", f"classpath://../m1/{c}/s.lina"]), DENIED
    if roll == 5:
        # Other schemes, and `CLASSPATH:` in capitals, are refused unread.
        res.put(res.m1, f"{c}/s.lina", source)
        return R.choice([f"CLASSPATH://{c}/s.lina", f"https://example.invalid/{c}/s.lina", f"ftp://example.invalid/{c}",
                         "data:text/plain,1", f"jar:file:{c}/s.lina!/a", f"jndi:ldap://example.invalid/{c}",
                         f"{c}/s.lina"]), DENIED
    if roll in (6, 7):
        res.put(res.files, f"{c}/s.lina", source)
        return R.choice([f"file:{c}/s.lina", f"file://{res.files}/{c}/s.lina", f"file://localhost{res.files}/{c}/s.lina",
                         f"file:{res.files}/{c}/s.lina", f"file:{c}/sub/../s.lina", f"file:{c}/sub/%2e%2e/s.lina"]), ok
    if roll == 8:
        # Percent escapes are decoded once, in file URLs only.
        name = R.choice(["a b.lina", "%2e.lina", "ü.lina"])
        res.put(res.files, f"{c}/{name}", source)
        escaped = {"a b.lina": "a%20b.lina", "%2e.lina": "%252e.lina", "ü.lina": "%C3%BC.lina"}[name]
        return f"file:{c}/{escaped}", ok
    if roll == 9:
        # Outside the file root: refused whether or not the file exists.
        res.put(res.files, f"{c}/s.lina", source)
        return R.choice(["file:../outside.lina", "file:%2e%2e/outside.lina", "file:%2E%2E%2Foutside.lina",
                         f"file:{res.outside}", f"file://{res.outside}", f"file:{c}/../../outside.lina",
                         f"file://example.invalid{res.files}/{c}/s.lina", f"file:{c}/%c0%ae.lina"]), DENIED
    if roll in (10, 11):
        # Input values reach the script as variables.
        res.put(res.m1, f"{c}/s.lina", "%lina 0.1\n---\n{got: given}")
        return f"classpath://{c}/s.lina", ("inputs", Obj([("ok", True), ("value", Obj([("got", v)]))]))
    if roll == 12:
        res.put(res.m1, f"{c}/s.lina", '%lina 0.1\nimport fail from lina::Runtime\n---\nfail("from the script")')
        return f"classpath://{c}/s.lina", Obj([("ok", False), ("kind", "UserFailure")])
    if roll == 13:
        res.put(res.m1, f"{c}/s.lina", "%lina 0.1\n---\n{a: ")
        return f"classpath://{c}/s.lina", Obj([("ok", False), ("kind", "CompileFailed")])
    res.put(res.m1, f"{c}/s.lina", source)
    return f"classpath:{c}/s.lina", ok


def eval_url_cases(res):
    cases = []
    for n in range(share(3)):
        c = res.fresh()
        v = value(2, KEYS + ODD_KEYS)
        url, expected = url_case(res, c, v)
        if isinstance(expected, tuple):
            cases.append((f"evalurl-{n}", "evalurl", EVAL_VIEW.replace("evalUrl(__V__)", "evalUrl(__V__.u, {}, {given: __V__.v})"),
                          Obj([("u", url), ("v", v)]), expected[1]))
        else:
            cases.append((f"evalurl-{n}", "evalurl", EVAL_VIEW, url, expected))
    return cases


def run_url_cases(res):
    cases = []
    for n in range(share(2)):
        c = res.fresh()
        v = value(2, KEYS + ODD_KEYS)
        roll = R.randrange(4)
        if roll < 2:
            # The script's output directive decides the format; without one
            # it is application/lina.
            if roll == 0:
                source = "%lina 0.1\noutput application/json\n---\n" + literal(v)
                check = run_checker("application/json", "UTF-8", lambda data, v=v: json_same(
                    v, json.loads(data, parse_float=D, parse_int=D, object_pairs_hook=JsonPairs)), f"the JSON of {show(v)}")
            else:
                source = script_of(v)
                check = run_checker("application/lina", "UTF-8", lambda data, v=v: same(v, read(data.decode("utf-8"))),
                                    f"{show(v)} in the Lina format")
            if R.random() < 0.5:
                res.put(res.m2, f"{c}/s.lina", source)
                url = f"classpath://{c}/s.lina"
            else:
                res.put(res.files, f"{c}/s.lina", source)
                url = R.choice([f"file:{c}/s.lina", f"file://{res.files}/{c}/s.lina"])
            cases.append((f"runurl-{n}", "runurl", RUN_URL_VIEW, url, check))
            continue
        url, expected = url_case(res, c, v)
        if isinstance(expected, (Fails,)):
            cases.append((f"runurl-{n}", "runurl", RUN_URL_VIEW, url, expected))
    return cases


def part_obj(name, mime, file_name, data):
    disposition = [("name", name)] + ([("filename", file_name)] if file_name else [])
    headers = ([("Content-Type", mime)] if mime else []) + [("Content-Disposition", Obj(disposition))]
    return Obj([("headers", Obj(headers)), ("hex", data.hex().upper())])


def multipart_file_cases(res):
    cases = []
    for n in range(share(3)):
        c = res.fresh()
        data = bytes(R.randrange(256) for _ in range(R.randint(0, 24)))
        file_name = R.choice(["f.bin", "invoice.pdf", "a b.txt", "ü.csv"])
        res.put(R.choice([res.m1, res.m2]), f"{c}/{file_name}", data)
        roll = R.random()
        if roll < 0.75:
            path = R.choice([f"{c}/{file_name}", f"classpath:{c}/{file_name}", f"classpath://{c}/{file_name}"])
            expected_data = data
        else:
            # Every path it cannot read is not found, `..` included.
            path = R.choice([f"{c}/none.bin", f"../{c}/{file_name}", f"{c}/../{c}/{file_name}", f"/{c}/../{file_name}",
                             f"classpath://../m1/{c}/{file_name}", f"file:{c}/{file_name}"])
            expected_data = None
        name = R.choice(["upload", "doc", "a b", "ü"])
        mime = R.choice([None, "application/pdf", "text/plain; charset=UTF-8"])
        given_name = R.choice([None, None, "renamed.bin", "x y.txt"])
        operands = Obj([("n", name), ("p", path), ("m", mime or "application/octet-stream"), ("f", given_name or "")])
        form = R.randrange(3)
        if form == 0:
            args = ["__V__.n", "__V__.p"] + (["__V__.m"] if mime or given_name else []) + (["__V__.f"] if given_name else [])
            call = f"Multipart::file({', '.join(args)})"
        else:
            fields = ["name: __V__.n", "path: __V__.p"] + (["mime: __V__.m"] if mime else []) + (["fileName: __V__.f"] if given_name else [])
            call = "Multipart::file({" + ", ".join(fields) + "})"
        expected = MISSING if expected_data is None else part_obj(
            name, mime or "application/octet-stream", given_name or file_name, expected_data)
        cases.append((f"multipart-file-{n}", "multipart-file", PART_VIEW.format(call=call), operands, expected))
    return cases


def privilege_cases(res):
    """The same reads under hosts that grant less: without `Resource` or
    `Execution`, and without module roots or a file root."""
    c = res.fresh()
    res.put(res.m1, f"{c}/s.lina", script_of("read"))
    res.put(res.files, f"{c}/s.lina", script_of("read"))
    res.put(res.m1, f"{c}/f.bin", b"\x01\x02")
    ok = Obj([("ok", True), ("value", "read")])
    part = part_obj("p", "application/octet-stream", "f.bin", b"\x01\x02")
    file_call = PART_VIEW.format(call="Multipart::file(\"p\", __V__)")
    roots = res.args()
    configs = [
        # (name, arguments, [(expression, operand, expected)])
        ("no-resource", ["--privileges", "Execution", *roots],
         [(EVAL_VIEW, f"classpath://{c}/s.lina", DENIED), (RUN_URL_VIEW, f"file:{c}/s.lina", DENIED),
          (file_call, f"{c}/f.bin", DENIED), (file_call, f"{c}/none.bin", DENIED)]),
        ("no-execution", ["--privileges", "Resource", *roots],
         [(EVAL_VIEW, f"classpath://{c}/s.lina", DENIED), (RUN_URL_VIEW, f"classpath://{c}/s.lina", DENIED),
          (file_call, f"{c}/f.bin", part)]),
        ("untrusted", ["--untrusted", *roots],
         [(EVAL_VIEW, f"file:{c}/s.lina", DENIED), (file_call, f"{c}/f.bin", DENIED)]),
        ("no-roots", [],
         [(EVAL_VIEW, f"classpath://{c}/s.lina", DENIED), (EVAL_VIEW, f"file:{c}/s.lina", DENIED),
          (file_call, f"{c}/f.bin", MISSING)]),
        ("granted", roots,
         [(EVAL_VIEW, f"classpath://{c}/s.lina", ok), (EVAL_VIEW, f"file:{c}/s.lina", ok), (file_call, f"{c}/f.bin", part)]),
    ]
    out = []
    for name, args, checks in configs:
        out.append((args, [(f"privileges-{name}-{i}", "resource-privileges", expr, operand, expected)
                           for i, (expr, operand, expected) in enumerate(checks)]))
    return out


def resource_runs():
    res = Resources()
    groups = [(res.args(), eval_url_cases(res) + run_url_cases(res) + multipart_file_cases(res))]
    groups += privilege_cases(res)
    reports = []
    for args, cases in groups:
        results = batch(oracle, [(expr, operands) for _, _, expr, operands, _ in cases], header=HEADER, args=args)
        for (case_id, name, expr, operands, expected), result in zip(cases, results):
            passed = judge(result, expected)
            detail = "" if passed else (f"{expr} with __V__ = {show(operands)} and {' '.join(args) or 'no arguments'}: "
                                        f"got {got(result)}, expected {describe(expected)}")
            reports.append((case_id, name, passed, detail))
    shutil.rmtree(res.base, ignore_errors=True)
    return reports


# xsiType through the XML writer -------------------------------------------------
# The writer declares the type's namespace and the instance namespace, so a
# namespace-aware parser resolves the attribute to the instance namespace's
# `type` and its value's prefix to the type's namespace (formats.md 5.3.4).

def xsitype_xml():
    reports = []
    number = 0
    for _ in range(max(1, share(2) // 20)):
        cases = []
        prefixes = set()
        while len(cases) < 20:
            # Prefixes are names a script can write; none is `xsi` or
            # starts with `xml`.
            prefix = R.choice(["inv", "a", "t1", "ns", "_u", "Shop"]) + R.choice(["", "", "2", "z", "_b"])
            if prefix in prefixes:
                continue
            prefixes.add(prefix)
            uri = R.choice(["http://example.com/", "urn:acme:", "http://shop.example/v1/", "https://a.example/x?y="]) + \
                "".join(R.choice("abcxyz019-.") for _ in range(R.randint(1, 4)))
            cases.append((prefix, uri, ncname()))
        header = "".join(f"ns {prefix} {uri}\n" for prefix, uri, _ in cases)
        elements = ", ".join(f'e @((xsiType({json.dumps(name)}, {prefix}))): {i}' for i, (prefix, _, name) in enumerate(cases))
        run = oracle.run("%lina 0.1\noutput application/xml\n" + header + "---\n{root: {" + elements + "}}\n")
        found, problem = [], None
        if run.ok:
            stack = [{"xml": "http://www.w3.org/XML/1998/namespace"}]
            parser = xml.parsers.expat.ParserCreate()

            def start(tag, attrs):
                scope = dict(stack[-1])
                for key, uri in attrs.items():
                    if key.startswith("xmlns:"):
                        scope[key[6:]] = uri
                stack.append(scope)
                if tag == "e":
                    types = [(k, v) for k, v in attrs.items() if k.endswith(":type") and scope.get(k.split(":")[0]) == XSI]
                    if len(types) == 1 and ":" in types[0][1]:
                        prefix, local = types[0][1].split(":", 1)
                        found.append((scope.get(prefix), local))
                    else:
                        found.append(None)
            parser.StartElementHandler = start
            parser.EndElementHandler = lambda tag: stack.pop()
            try:
                parser.Parse(run.stdout, True)
            except xml.parsers.expat.ExpatError as error:
                problem = f"the output is not XML: {error}"
        else:
            problem = f"the run failed: {run.stderr.strip()[:300]}"
        for i, (prefix, uri, name) in enumerate(cases):
            got_ = found[i] if i < len(found) else None
            passed = problem is None and got_ == (uri, name)
            detail = "" if passed else (f"xsiType({json.dumps(name)}, {prefix}) with ns {prefix} {uri}, written as XML: "
                                        f"{problem or f'the attribute resolves to {got_}'}, expected ({uri}, {name})")
            reports.append((f"xsitype-xml-{number}", "xsitype-xml", passed, detail))
            number += 1
    return reports


def main():
    cases = generate()
    results = batch(oracle, [(expr, operands) for _, _, expr, operands, _ in cases], header=HEADER)
    for (case_id, name, expr, operands, expected), result in zip(cases, results):
        passed = judge(result, expected)
        detail = "" if passed else f"{expr} with __V__ = {show(operands)}: got {got(result)}, expected {describe(expected)}"
        oracle.report(case_id, name, passed, detail)
    for case_id, name, passed, detail in resource_runs() + xsitype_xml():
        oracle.report(case_id, name, passed, detail)
    for number_, (name, passed, detail) in enumerate(properties()):
        oracle.report(f"{name}-{number_}", name, passed, "" if passed else detail)


main()
