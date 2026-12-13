"""The text oracle: Lina's string functions, URL, Base64 and hex encodings,
hashes and HMAC against Python's str, urllib.parse, base64, binascii,
hashlib and hmac (see ../README.md).

Strings follow docs/spec/dynamic.md 4.8: a string is a sequence of Unicode
scalar values, every position and length counts those (Python's str does
the same), case mapping is full Unicode and comparison is by code point
(4.5). Function rules come from docs/reference/stdlib.md; where a rule is
only pinned down by the conformance corpus (docs/spec/README.md 0.1), the
comment names the corpus case.
"""

import base64
import hashlib
import hmac
import json
import sys
import unicodedata
from pathlib import Path
from urllib.parse import quote

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import Oracle  # noqa: E402

oracle = Oracle(default_count=3000, description=__doc__)
rng = oracle.random

# Alphabets ---------------------------------------------------------------
# Only characters assigned by Unicode 14 whose case mappings have not
# changed since, so every Python and Rust version agrees.

ASCII_LOWER = "abcdefghijklmnopqrstuvwxyz"
DIGITS = "0123456789"
LATIN1_LOWER = "àáâãäåæçèéêëìíîïðñòóôõöøùúûüýþÿ"
LATIN_EXT_LOWER = "āăąćĉċčďđēĕėęěĝğġģĥħĩīĭįĵķĺļľłńņňŋōŏőœŕŗřśŝşšţťŧũūŭůűųŵŷźżž"
GREEK_LOWER = "αβγδεζηθικλμνξοπρστυφχψωάέήίόύώϊϋ"
CYRILLIC_LOWER = "абвгдеёжзийклмнопрстуфхцчшщъыьэюяіїєґў"
CJK = "中文字日本語漢字東京大阪あいうえおかきくけこアイウエオ한국어서울"
COMBINING = "̧́̈̃"
EMOJI = "😀🚀🎉🦀🧪🌍💡"
PUNCT = "-_.,;:!?/()[]{}'\"@#$%&*+=<>|\\^`~"
SPECIAL_CASE = "ßſŉ"  # full mappings: ß -> SS, ŉ -> ʼN; ſ -> S

# Whitespace, one set everywhere (dynamic.md 4.8): the Unicode space, line
# and paragraph separators except the non-breaking ones (U+00A0, U+2007,
# U+202F), plus \t..\r and U+001C..U+001F; not U+0085, U+200B or U+FEFF.
# `isWhitespace`, `trim`, `isBlank` and `words` all use it.
WHITESPACE = (
    "\t\n\u000b\u000c\r\u001c\u001d\u001e\u001f  "
    "          "
    "   　"
)
ASCII_SPACE = " \t\n\r"
NOT_WHITESPACE = "   \u0085​﻿\u0001\u001b"

CASED_LOWER = ASCII_LOWER + LATIN1_LOWER + LATIN_EXT_LOWER + GREEK_LOWER + CYRILLIC_LOWER
CASED_UPPER = "".join(c.upper() for c in CASED_LOWER if len(c.upper()) == 1 and c.upper() != c)
# Letters whose capital is one letter that lower-cases back: they can start
# a camel-case word.
CAMEL_SAFE = [c for c in CASED_LOWER if len(c.upper()) == 1 and c.upper() != c and c.upper().lower() == c]

POOLS = [
    (ASCII_LOWER + ASCII_LOWER.upper() + DIGITS, 6),
    (LATIN1_LOWER + LATIN1_LOWER.upper().replace("Ÿ", ""), 2),
    (LATIN_EXT_LOWER, 1),
    (GREEK_LOWER + "ΑΒΓΔΣΩς", 2),
    (CYRILLIC_LOWER + "АБВГДЖЯ", 2),
    (CJK, 2),
    (EMOJI, 1),
    (COMBINING, 1),
    (PUNCT, 2),
    (" ", 2),
    (WHITESPACE + NOT_WHITESPACE, 1),
    (SPECIAL_CASE, 1),
]
POOL_WEIGHTS = [weight for _, weight in POOLS]


def char():
    pool = rng.choices(POOLS, POOL_WEIGHTS)[0][0]
    return rng.choice(pool)


def text(low=0, high=12):
    return "".join(char() for _ in range(rng.randint(low, high)))


def solid(low=1, high=10):
    """Text without whitespace or control characters at either end."""
    while True:
        value = text(low, high)
        if not value or (value[0] > " " and value[-1] > " " and value[0] not in WHITESPACE + NOT_WHITESPACE
                         and value[-1] not in WHITESPACE + NOT_WHITESPACE):
            return value


def plain(low=1, high=10):
    """Text without any whitespace or control character."""
    return "".join(c for c in text(low, high) if c not in WHITESPACE + NOT_WHITESPACE + " ") or "x"


def needle(haystack):
    """A substring of `haystack` most of the time, else random text."""
    roll = rng.random()
    if haystack and roll < 0.6:
        start = rng.randrange(len(haystack))
        return haystack[start:start + rng.randint(1, 4)]
    if roll < 0.7:
        return ""
    return text(1, 3)


def word(script=None):
    script = script or rng.choice([ASCII_LOWER, ASCII_LOWER, LATIN1_LOWER, LATIN_EXT_LOWER, GREEK_LOWER, CYRILLIC_LOWER])
    letters = [rng.choice(script) for _ in range(rng.randint(2, 6))]
    letters[0] = rng.choice([c for c in script if c in CAMEL_SAFE])
    if script is GREEK_LOWER and letters[-1] == "σ":
        letters[-1] = "ς"
    return "".join(letters)


def hex_bytes(low=0, high=40):
    return bytes(rng.randrange(256) for _ in range(rng.randint(low, high)))


# Expected results ---------------------------------------------------------


class Fails:
    """The case must fail with one of `kinds` (any kind when empty)."""

    def __init__(self, *kinds):
        self.kinds = kinds

    def __repr__(self):
        return "error " + ("/".join(self.kinds) or "(any kind)")


def judge(result, expected):
    if "crash" in result:
        return False
    if isinstance(expected, Fails):
        return not result["success"] and (not expected.kinds or result["error"]["kind"] in expected.kinds)
    return result["success"] and result["result"] == expected


def show(value):
    """Like common.show, but with every space, control and format
    character escaped, so that a failure shows which whitespace it met."""
    text = json.dumps(value, default=str, ensure_ascii=False)
    text = "".join(
        f"\\u{ord(c):04x}" if c != " " and unicodedata.category(c)[0] in "ZC" else c for c in text
    )
    return text if len(text) <= 200 else text[:197] + "..."


def got(result):
    if "crash" in result:
        return "crash: " + result["crash"]
    if result["success"]:
        return show(result["result"])
    return f"error {result['error']['kind']}: {result['error']['message']}"


# Kinds --------------------------------------------------------------------
# Each generator returns (expression, operands, expected).

KINDS = {}


def kind(name, weight=1):
    def register(function):
        KINDS[name] = (function, weight)
        return function
    return register


# Case mapping (dynamic.md 4.8: full Unicode case mapping).

@kind("upper", 2)
def _():
    s = text()
    return "upper(__V__)", s, s.upper()


@kind("lower", 2)
def _():
    s = "".join(c.upper() if rng.random() < 0.4 and len(c.upper()) == 1 else c for c in text())
    return "lower(__V__)", s, s.lower()


def word_list():
    script = rng.choice([None, None, ASCII_LOWER])
    return [word(script) for _ in range(rng.randint(1, 4))]


def joined_words(words):
    """Words joined the ways `underscore` splits: camel case, `_`, `-`,
    a space or another whitespace character."""
    out = words[0] if rng.random() < 0.6 else words[0][0].upper() + words[0][1:]
    for item in words[1:]:
        separator = rng.choice(["camel", "camel", "_", "-", " ", "\t"])
        if separator == "camel":
            out += item[0].upper() + item[1:]
        else:
            out += separator + (item if rng.random() < 0.6 else item[0].upper() + item[1:])
    return out


# stdlib `underscore`: lower-cases and separates words with underscores,
# splitting camel case, dashes and whitespace.
@kind("underscore", 2)
def _():
    words = word_list()
    return "Strings::underscore(__V__)", joined_words(words), "_".join(words)


# stdlib `dasherize`: like `underscore`, with dashes.
@kind("dasherize")
def _():
    words = word_list()
    return "Strings::dasherize(__V__)", joined_words(words), "-".join(words)


# stdlib `capitalize`: the words of `underscore`, joined with spaces, each
# capitalized (title case of its first letter: `ß` gives `Ss`, corpus
# strings/capitalize-unicode), in any script.
@kind("capitalize", 2)
def _():
    words = word_list()
    if rng.random() < 0.2:
        words[rng.randrange(len(words))] = "ß" + word()[1:]
    # A word starting with ß has no one-letter capital, so it cannot be
    # joined in camel case.
    s = "_".join(words) if any(w.startswith("ß") for w in words) else joined_words(words)
    return "Strings::capitalize(__V__)", s, " ".join(w[0].title() + w[1:] for w in words)


# A camel-case boundary after a combining mark: the mark belongs to the
# letter before it (`é` written as e + U+0301), so `caféBar` is the
# words `café` and `bar`.
@kind("underscore-combining")
def _():
    words = word_list()
    if len(words) < 2:
        words.append(word(ASCII_LOWER))
    at = rng.randrange(len(words) - 1)
    words[at] += rng.choice(COMBINING)
    s = words[0] + "".join(w[0].upper() + w[1:] for w in words[1:])
    return "Strings::underscore(__V__)", s, "_".join(words)


def camelize(s):
    # stdlib `camelize`: removes underscores, upper-casing the character
    # after each run, and lower-cases the first character, in that order.
    out = ""
    index = 0
    while index < len(s):
        if s[index] == "_":
            while index < len(s) and s[index] == "_":
                index += 1
            if index < len(s):
                out += s[index].upper()
                index += 1
        else:
            out += s[index]
            index += 1
    return out[:1].lower() + out[1:]


@kind("camelize", 2)
def _():
    parts = [word() if rng.random() < 0.8 else rng.choice(["ßa", "ſx", "ŉa"]) + word(ASCII_LOWER) for _ in range(rng.randint(1, 4))]
    s = "".join(p + "_" * rng.randint(1, 3) for p in parts[:-1]) + parts[-1]
    if rng.random() < 0.3:
        s = s[0].upper() + s[1:]
    return "Strings::camelize(__V__)", s, camelize(s)


@kind("camelize-edges")
def _():
    s = "_" * rng.randint(0, 2) + "_".join(word() for _ in range(rng.randint(1, 3))) + "_" * rng.randint(0, 2)
    if not s.startswith("_") and not s.endswith("_"):
        s = "_" + s
    return "Strings::camelize(__V__)", s, camelize(s)


# Whitespace -----------------------------------------------------------------


@kind("trim-ascii", 2)
def _():
    core = solid(0, 8)
    pad = lambda: "".join(rng.choice(ASCII_SPACE) for _ in range(rng.randint(0, 3)))  # noqa: E731
    s = pad() + core + pad()
    return "trim(__V__)", s, core


# stdlib `trim`: removes leading and trailing whitespace (the set above).
# Unicode spaces beyond ASCII, next to the non-breaking ones and other
# characters that are not whitespace.
@kind("trim-unicode-space", 2)
def _():
    core = solid(0, 8)
    pool = [c for c in WHITESPACE + NOT_WHITESPACE if c > " "] + list(ASCII_SPACE)
    pad = lambda: "".join(rng.choice(pool) for _ in range(rng.randint(0, 3)))  # noqa: E731
    s = pad() + core + pad()
    return "trim(__V__)", s, s.strip(WHITESPACE)


# Control characters: U+001C..U+001F are whitespace, U+0001, U+0007 and
# U+001B are not.
@kind("trim-control")
def _():
    core = solid(0, 8)
    pool = "\u0001\u0007\u001b\u001c\u001d\u001e\u001f\u000b\u000c" + ASCII_SPACE
    pad = lambda: "".join(rng.choice(pool) for _ in range(rng.randint(1, 3)))  # noqa: E731
    s = pad() + core + pad()
    return "trim(__V__)", s, s.strip(WHITESPACE)


@kind("is-whitespace")
def _():
    s = "".join(rng.choice(WHITESPACE) for _ in range(rng.randint(0, 4)))
    if rng.random() < 0.4:
        at = rng.randint(0, len(s))
        s = s[:at] + rng.choice(NOT_WHITESPACE + "a") + s[at:]
    return "Strings::isWhitespace(__V__)", s, all(c in WHITESPACE for c in s)


# stdlib `isBlank`: true for text that is empty or only whitespace.
@kind("is-blank")
def _():
    s = "".join(rng.choice(WHITESPACE) for _ in range(rng.randint(0, 4)))
    if rng.random() < 0.4:
        at = rng.randint(0, len(s))
        s = s[:at] + rng.choice(NOT_WHITESPACE + "a") + s[at:]
    return "isBlank(__V__)", s, all(c in WHITESPACE for c in s)


def split_whitespace(s):
    out, current = [], ""
    for c in s:
        if c in WHITESPACE:
            if current:
                out.append(current)
            current = ""
        else:
            current += c
    return out + ([current] if current else [])


# stdlib `words`: splits the text at runs of whitespace.
@kind("words-ascii")
def _():
    s = "".join(rng.choice([plain(1, 5), rng.choice(ASCII_SPACE) * rng.randint(1, 2)]) for _ in range(rng.randint(0, 5)))
    return "Strings::words(__V__)", s, split_whitespace(s)


@kind("words-unicode")
def _():
    s = "".join(rng.choice([solid(1, 5), rng.choice(WHITESPACE + NOT_WHITESPACE)]) for _ in range(rng.randint(1, 6)))
    return "Strings::words(__V__)", s, split_whitespace(s)


# Length, positions, substrings (dynamic.md 4.8: counted in characters) ------


@kind("size", 2)
def _():
    s = text(0, 16)
    return "sizeOf(__V__)", s, len(s)


@kind("index", 2)
def _():
    s = text(0, 10)
    i = rng.randint(-len(s) - 2, len(s) + 2)
    expected = s[i] if -len(s) <= i < len(s) else None
    return "__V__.s[__V__.i]", {"s": s, "i": i}, expected


# dynamic.md 4.8: a range selector counts characters, a reversed range
# reverses and negative indices count from the end.
@kind("range", 2)
def _():
    s = text(1, 10)
    a, b = rng.randrange(len(s)), rng.randrange(len(s))
    if rng.random() < 0.3:
        a -= len(s)
    if rng.random() < 0.3:
        b -= len(s)
    x, y = a % len(s), b % len(s)
    expected = s[x:y + 1] if x <= y else s[y:x + 1][::-1]
    return "__V__.s[__V__.a to __V__.b]", {"s": s, "a": a, "b": b}, expected


# stdlib `substring`: from `from` up to `until`; out-of-range indexes clamp.
@kind("substring", 2)
def _():
    s = text(0, 10)
    a = rng.randint(0, len(s) + 3)
    b = rng.randint(a, len(s) + 4)
    return "Strings::substring(__V__.s, __V__.a, __V__.b)", {"s": s, "a": a, "b": b}, s[a:b]


@kind("first")
def _():
    s, n = text(0, 10), rng.randint(0, 12)
    return "Strings::first(__V__.s, __V__.n)", {"s": s, "n": n}, s[:n]


@kind("last")
def _():
    s, n = text(0, 10), rng.randint(0, 12)
    return "Strings::last(__V__.s, __V__.n)", {"s": s, "n": n}, s[len(s) - min(n, len(s)):]


@kind("index-of", 2)
def _():
    s = text(0, 12)
    t = needle(s)
    return "indexOf(__V__.s, __V__.t)", {"s": s, "t": t}, s.find(t)


# stdlib `lastIndexOf`: the empty text is found at the end.
@kind("last-index-of", 2)
def _():
    s = text(0, 12)
    t = needle(s)
    return "lastIndexOf(__V__.s, __V__.t)", {"s": s, "t": t}, s.rfind(t)


@kind("contains", 2)
def _():
    s = text(0, 12)
    t = needle(s)
    return "__V__.s contains __V__.t", {"s": s, "t": t}, t in s


@kind("starts-with")
def _():
    s = text(0, 10)
    t = s[:rng.randint(0, len(s))] if rng.random() < 0.6 else needle(s)
    return "startsWith(__V__.s, __V__.t)", {"s": s, "t": t}, s.startswith(t)


@kind("ends-with")
def _():
    s = text(0, 10)
    t = s[rng.randint(0, len(s)):] if rng.random() < 0.6 else needle(s)
    return "endsWith(__V__.s, __V__.t)", {"s": s, "t": t}, s.endswith(t)


@kind("count-matches")
def _():
    s = text(0, 12)
    if rng.random() < 0.5 and s:
        t = s[0]
        s = s.replace(t, t * 2, 2)
    else:
        t = needle(s) or "a"
    return "Strings::countMatches(__V__.s, __V__.t)", {"s": s, "t": t}, s.count(t)


@kind("char-code-at")
def _():
    s = text(1, 8)
    i = rng.randint(-len(s), len(s) - 1)
    return "Strings::charCodeAt(__V__.s, __V__.i)", {"s": s, "i": i}, ord(s[i])


@kind("from-char-code")
def _():
    c = char()
    return "Strings::fromCharCode(__V__)", ord(c), c


def before_after(function, s, t):
    if t not in s:
        return ""
    return {
        "substringBefore": lambda: s.partition(t)[0],
        "substringAfter": lambda: s.partition(t)[2],
        "substringBeforeLast": lambda: s.rpartition(t)[0],
        "substringAfterLast": lambda: s.rpartition(t)[2],
    }[function]()


# stdlib `substringBefore` and friends: empty text when the separator is
# not there. The empty separator is left out: the docs do not say.
for _name in ["substringBefore", "substringAfter", "substringBeforeLast", "substringAfterLast"]:
    def _make(function):
        def generate():
            s = text(0, 12)
            t = needle(s) or "x"
            return f"Strings::{function}(__V__.s, __V__.t)", {"s": s, "t": t}, before_after(function, s, t)
        return generate
    kind("".join("-" + c.lower() if c.isupper() else c for c in _name))(_make(_name))


# Splitting, joining, replacing ----------------------------------------------


# stdlib `splitBy`: splits at each separator; trailing empty parts are
# dropped.
@kind("split-by", 2)
def _():
    sep = rng.choice([",", "-", " ", "::", "é", "😀", "α", text(1, 2)])
    s = sep.join(rng.choice(["", solid(1, 4).replace(sep, "")]) for _ in range(rng.randint(1, 5)))
    parts = s.split(sep)
    # Text without the separator is one part, also when it is empty
    # (corpus core/splitby-string-empty-input); otherwise trailing empty
    # parts are dropped (core/splitby-string-edges).
    while len(parts) > 1 and parts[-1] == "":
        parts.pop()
    if parts == [""] and sep in s:
        parts = []
    return "__V__.s splitBy __V__.sep", {"s": s, "sep": sep}, parts


@kind("join-by", 2)
def _():
    items = [text(0, 5) for _ in range(rng.randint(0, 5))]
    sep = text(0, 2)
    return "__V__.items joinBy __V__.sep", {"items": items, "sep": sep}, sep.join(items)


# `replace` with a String matcher replaces every occurrence (dynamic.md
# 4.2.5: successive matches from left to right).
@kind("replace", 2)
def _():
    s = text(0, 12)
    t = needle(s) or "a"
    r = text(0, 3).replace("$", "").replace("\\", "")
    return "__V__.s replace __V__.t with __V__.r", {"s": s, "t": t, "r": r}, s.replace(t, r)


# stdlib `replaceAll`: every occurrence, taken literally (also `$`, `\`).
@kind("replace-all")
def _():
    s = text(0, 12)
    t = needle(s) or "."
    r = text(0, 3) + rng.choice(["", "$1", "\\", "$"])
    return "Strings::replaceAll(__V__.s, __V__.t, __V__.r)", {"s": s, "t": t, "r": r}, s.replace(t, r)


@kind("remove")
def _():
    s = text(0, 12)
    t = needle(s) or "-"
    return "Strings::remove(__V__.s, __V__.t)", {"s": s, "t": t}, s.replace(t, "")


# Building ---------------------------------------------------------------------


# stdlib `leftPad`/`rightPad`: the pad text once per character the text is
# shorter than `size`.
@kind("left-pad")
def _():
    s, n, p = text(0, 6), rng.randint(0, 10), rng.choice([" ", "0", "·", "😀", char()])
    return "Strings::leftPad(__V__.s, __V__.n, __V__.p)", {"s": s, "n": n, "p": p}, p * max(0, n - len(s)) + s


@kind("right-pad")
def _():
    s, n, p = text(0, 6), rng.randint(0, 10), rng.choice([" ", "0", "·", "😀", char()])
    return "Strings::rightPad(__V__.s, __V__.n, __V__.p)", {"s": s, "n": n, "p": p}, s + p * max(0, n - len(s))


@kind("pad-multi")
def _():
    s, n, p = text(0, 4), rng.randint(0, 8), text(2, 3)
    side = rng.choice(["leftPad", "rightPad"])
    fill = p * max(0, n - len(s))
    return f"Strings::{side}(__V__.s, __V__.n, __V__.p)", {"s": s, "n": n, "p": p}, fill + s if side == "leftPad" else s + fill


@kind("pad-default")
def _():
    s, n = text(0, 6), rng.randint(0, 10)
    side = rng.choice(["leftPad", "rightPad"])
    return f"Strings::{side}(__V__.s, __V__.n)", {"s": s, "n": n}, s.rjust(n) if side == "leftPad" else s.ljust(n)


@kind("repeat")
def _():
    s, n = text(0, 5), rng.randint(0, 5)
    return "Strings::repeat(__V__.s, __V__.n)", {"s": s, "n": n}, s * n


# dynamic.md 4.8: `reverse` reverses characters, so a combining mark moves
# with its position, not its base letter.
@kind("reverse", 2)
def _():
    s = text(0, 12)
    return "Strings::reverse(__V__)", s, s[::-1]


@kind("concat", 2)
def _():
    a, b = text(0, 8), text(0, 8)
    return "__V__.a ++ __V__.b", {"a": a, "b": b}, a + b


# dynamic.md 4.8: interpolation formats each part as `x as String` does;
# Booleans print as true/false.
@kind("interpolation", 2)
def _():
    a = text(0, 8)
    b = rng.choice([text(0, 8), True, False])
    expected = f"«{a}»{str(b).lower() if isinstance(b, bool) else b}"
    return '"«$(__V__.a)»$(__V__.b)"', {"a": a, "b": b}, expected


# Ordering (dynamic.md 4.5: lexicographic by code point, no collation) ------


def related_pair():
    a = text(0, 6)
    roll = rng.random()
    if roll < 0.3:
        return a, a
    if roll < 0.7:
        return a, a[:rng.randint(0, len(a))] + text(0, 3)
    return a, text(0, 6)


@kind("compare", 3)
def _():
    a, b = related_pair()
    if rng.random() < 0.5:
        a, b = b, a
    expr = "[__V__.a < __V__.b, __V__.a <= __V__.b, __V__.a > __V__.b, __V__.a >= __V__.b, __V__.a == __V__.b, __V__.a != __V__.b]"
    return expr, {"a": a, "b": b}, [a < b, a <= b, a > b, a >= b, a == b, a != b]


@kind("order-by", 2)
def _():
    items = [text(0, 5) for _ in range(rng.randint(0, 8))]
    return "__V__ orderBy $", items, sorted(items)


@kind("max-min")
def _():
    items = [text(0, 5) for _ in range(rng.randint(1, 6))]
    return "[max(__V__), min(__V__)]", items, [max(items), min(items)]


# URL encoding -----------------------------------------------------------------
# stdlib `encodeURIComponent` (and `urlEncode`): everything but letters,
# digits and -_.!~*'() is percent-encoded as UTF-8 with upper-case hex.
# "Letters" are the ASCII ones: corpus url/encodeuricomponent-unicode
# encodes `ã`.
COMPONENT_SAFE = "-_.!~*'()"
# stdlib `encodeURI`: keeps reserved characters except `+`; the corpus
# (url/encodeuri-reserved-and-unreserved, url/encodeuri-specials) pins the
# kept set to ;,/?:@&=$#, letters, digits and -_.!~*'(); `[`, `]` and `%`
# are encoded.
URI_SAFE = ";,/?:@&=$#" + COMPONENT_SAFE


def url_text():
    return text(0, 10) + rng.choice(["", " ", "+", "%", "&=?#", "[]"])


@kind("url-encode-component", 2)
def _():
    s = url_text()
    return "URL::encodeURIComponent(__V__)", s, quote(s, safe=COMPONENT_SAFE)


@kind("url-encode")
def _():
    s = url_text()
    return "urlEncode(__V__)", s, quote(s, safe=COMPONENT_SAFE)


@kind("url-encode-uri", 2)
def _():
    s = url_text()
    return "URL::encodeURI(__V__)", s, quote(s, safe=URI_SAFE)


def percent_encode_loosely(s):
    """Some characters raw, others escaped in either case, spaces as `+`."""
    out = ""
    for c in s:
        roll = rng.random()
        if c == " " and roll < 0.5:
            out += "+"
        elif c not in "%+" and roll < 0.5:
            out += c
        else:
            escaped = "".join(f"%{byte:02X}" for byte in c.encode("utf-8"))
            out += escaped.lower() if rng.random() < 0.3 else escaped
    return out


# stdlib `decodeURIComponent`, `decodeURI` and `urlDecode`: decode every
# percent escape, and `+` as a space.
for _name, _function in [("url-decode-component", "URL::decodeURIComponent"), ("url-decode-uri", "URL::decodeURI"), ("url-decode", "urlDecode")]:
    def _make(function):
        def generate():
            s = url_text()
            return f"{function}(__V__)", percent_encode_loosely(s), s
        return generate
    kind(_name, 2)(_make(_function))

BAD_ESCAPES = ["%", "%4", "%G1", "%zz", "%C3", "%C3%28", "%FF", "%80", "%E2%82", "%ED%A0%80", "%C0%AF", "%F4%90%80%80", "%%41"]


# dynamic.md 4.11.1: text that is not valid URL encoding is InvalidEncoding;
# a percent escape must give UTF-8.
@kind("url-decode-invalid", 2)
def _():
    function = rng.choice(["URL::decodeURIComponent", "URL::decodeURI", "urlDecode"])
    s = percent_encode_loosely(text(0, 4)) + rng.choice(BAD_ESCAPES) + percent_encode_loosely(text(0, 4))
    return f"{function}(__V__)", s, Fails("InvalidEncoding")


# Base64 and hex -----------------------------------------------------------


@kind("base64-encode-text", 2)
def _():
    s = text(0, 12)
    expected = base64.b64encode(s.encode("utf-8")).decode()
    if rng.random() < 0.5:
        return "base64Encode(__V__)", s, expected
    return "Binaries::toBase64(__V__ as Binary)", s, expected


@kind("base64-encode-bytes", 2)
def _():
    data = hex_bytes()
    return "Binaries::toBase64(Binaries::fromHex(__V__))", data.hex(), base64.b64encode(data).decode()


def loose_base64(data):
    """Base64 with its padding dropped or not and ASCII whitespace inside
    (stdlib `fromBase64`: whitespace is skipped and padding is optional)."""
    encoded = base64.b64encode(data).decode()
    if rng.random() < 0.4:
        encoded = encoded.rstrip("=")
    if encoded and rng.random() < 0.4:
        at = rng.randint(0, len(encoded))
        encoded = encoded[:at] + rng.choice([" ", "\n", "\r\n", "\t"]) + encoded[at:]
    return encoded


@kind("base64-decode-bytes", 2)
def _():
    data = hex_bytes()
    return "Binaries::toHex(Binaries::fromBase64(__V__))", loose_base64(data), data.hex().upper()


@kind("base64-decode-text", 2)
def _():
    s = text(0, 12)
    return "base64Decode(__V__)", base64.b64encode(s.encode("utf-8")).decode(), s


# dynamic.md 4.11.1: invalid Base64 is InvalidEncoding: a character outside
# the alphabet (corpus binaries/frombase64-invalid-char,
# binaries/frombase64-url-safe-alphabet) or a length no byte count gives.
def bad_base64():
    encoded = base64.b64encode(hex_bytes(1, 20)).decode().rstrip("=")
    if rng.random() < 0.5:
        at = rng.randint(0, len(encoded))
        return encoded[:at] + rng.choice("#-_*.é😀!") + encoded[at:]
    return encoded + "A" * ((1 - len(encoded)) % 4)


@kind("base64-invalid", 2)
def _():
    return "Binaries::fromBase64(__V__)", bad_base64(), Fails("InvalidEncoding")


@kind("base64-decode-invalid")
def _():
    return "base64Decode(__V__)", bad_base64(), Fails("InvalidEncoding")


# stdlib `base64Decode`: an error for bytes that are not UTF-8. The docs
# name no kind for this, so any error passes.
@kind("base64-decode-not-utf8")
def _():
    bad = rng.choice([b"\xff", b"\xc3\x28", b"\xed\xa0\x80", b"\xc0\xaf", b"\x80", b"\xe2\x82"])
    data = text(0, 4).encode("utf-8") + bad + text(0, 4).encode("utf-8")
    return "base64Decode(__V__)", base64.b64encode(data).decode(), Fails()


# stdlib `Binaries::toHex` (and Prelude `toHex` for a Binary): upper-case.
@kind("hex-encode", 2)
def _():
    s = text(0, 10)
    function = rng.choice(["Binaries::toHex", "toHex"])
    return f"{function}(__V__ as Binary)", s, s.encode("utf-8").hex().upper()


# stdlib `fromHex`: hexadecimal text in either case.
@kind("hex-decode", 2)
def _():
    data = hex_bytes()
    encoded = "".join(c.upper() if rng.random() < 0.5 else c for c in data.hex())
    return "Binaries::toBase64(Binaries::fromHex(__V__))", encoded, base64.b64encode(data).decode()


@kind("hex-invalid")
def _():
    encoded = hex_bytes(0, 10).hex()
    if rng.random() < 0.5:
        encoded += rng.choice("0aF")
    else:
        at = rng.randint(0, len(encoded))
        encoded = encoded[:at] + rng.choice(["g", "zz", "é", "0x", "-1"]) + encoded[at:]
        if len(encoded) % 2:
            encoded += "0"
    return "Binaries::fromHex(__V__)", encoded, Fails("InvalidEncoding")


# Hashes and HMAC ----------------------------------------------------------


def content():
    """Content as an operand and a Lina expression: text (UTF-8 by
    dynamic.md 4.2.7) or arbitrary bytes through fromHex."""
    if rng.random() < 0.5:
        s = text(0, 40)
        return s, "(__V__.c as Binary)", s.encode("utf-8")
    data = hex_bytes(0, 200)
    return data.hex(), "Binaries::fromHex(__V__.c)", data


@kind("md5", 2)
def _():
    operand, expr, data = content()
    return f"Crypto::MD5({expr})", {"c": operand}, hashlib.md5(data).hexdigest()


@kind("sha1", 2)
def _():
    operand, expr, data = content()
    return f"Crypto::SHA1({expr})", {"c": operand}, hashlib.sha1(data).hexdigest()


HASHES = {"MD5": "md5", "SHA-1": "sha1", "SHA-224": "sha224", "SHA-256": "sha256", "SHA-384": "sha384",
          "SHA-512": "sha512", "SHA3-224": "sha3_224", "SHA3-256": "sha3_256", "SHA3-384": "sha3_384", "SHA3-512": "sha3_512"}


@kind("hash-with", 4)
def _():
    operand, expr, data = content()
    name = rng.choice(list(HASHES))
    return (f"Binaries::toHex(Crypto::hashWith({expr}, __V__.a))", {"c": operand, "a": name},
            hashlib.new(HASHES[name], data).hexdigest().upper())


@kind("hash-with-default")
def _():
    operand, expr, data = content()
    return f"Binaries::toHex(Crypto::hashWith({expr}))", {"c": operand}, hashlib.sha1(data).hexdigest().upper()


HMACS = {"HmacMD5": "md5", "HmacSHA1": "sha1", "HmacSHA256": "sha256", "HmacSHA384": "sha384", "HmacSHA512": "sha512"}


def hmac_key():
    """Keys shorter and longer than the block size (64 or 128 bytes)."""
    if rng.random() < 0.5:
        s = text(0, rng.choice([8, 70, 140]))
        return s, "(__V__.k as Binary)", s.encode("utf-8")
    data = hex_bytes(0, rng.choice([16, 80, 160]))
    return data.hex(), "Binaries::fromHex(__V__.k)", data


def hmac_expected(key, data, name, upper=False):
    # An empty secret is an InvalidArgument (corpus crypto/hmacwith-empty-key).
    if not key:
        return Fails("InvalidArgument")
    digest = hmac.new(key, data, HMACS[name]).hexdigest()
    return digest.upper() if upper else digest


@kind("hmac-with", 4)
def _():
    k_operand, k_expr, key = hmac_key()
    c_operand, c_expr, data = content()
    name = rng.choice(list(HMACS))
    return (f"Crypto::HMACWith({k_expr}, {c_expr}, __V__.a)", {"k": k_operand, "c": c_operand, "a": name},
            hmac_expected(key, data, name))


@kind("hmac-with-default")
def _():
    k_operand, k_expr, key = hmac_key()
    c_operand, c_expr, data = content()
    return f"Crypto::HMACWith({k_expr}, {c_expr})", {"k": k_operand, "c": c_operand}, hmac_expected(key, data, "HmacSHA1")


@kind("hmac-binary", 2)
def _():
    k_operand, k_expr, key = hmac_key()
    c_operand, c_expr, data = content()
    name = rng.choice(list(HMACS))
    return (f"Binaries::toHex(Crypto::HMACBinary({k_expr}, {c_expr}, __V__.a))", {"k": k_operand, "c": c_operand, "a": name},
            hmac_expected(key, data, name, upper=True))


# Running ----------------------------------------------------------------------

HEADER = "\n".join([
    'import Strings from "lina::core::Strings"',
    'import Binaries from "lina::core::Binaries"',
    'import URL from "lina::core::URL"',
    'import Crypto from "lina::Crypto"',
])


def main():
    total = sum(weight for _, weight in KINDS.values())
    cases = []
    for name, (generate, weight) in KINDS.items():
        for number in range(max(3, round(oracle.count * weight / total))):
            expr, operands, expected = generate()
            cases.append((f"{name}-{number}", name, expr, operands, expected))
    results = oracle.batch([(expr, operands) for _, _, expr, operands, _ in cases], header=HEADER)
    for (case_id, name, expr, operands, expected), result in zip(cases, results):
        passed = judge(result, expected)
        detail = "" if passed else f"{expr} with __V__ = {show(operands)}: got {got(result)}, expected {show(expected)}"
        oracle.report(case_id, name, passed, detail)


main()
