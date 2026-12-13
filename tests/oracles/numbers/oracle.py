"""The numbers oracle: Lina's exact decimals against Python's `decimal`.

Every case is one Lina expression over operands passed as exact JSON. The
expected result is computed with `decimal` (exact arithmetic, or the context
Lina's specification gives) or, for the functions Lina computes in binary
floating point, with Python's `math` on the same doubles. Where Lina's rule
differs from Python's default, the rule is encoded here with the section of
`docs/spec/` or `docs/reference/stdlib.md` that states it.

`--count` is the total number of cases, shared out over the kinds by weight.
"""

import math
import sys
from decimal import (
    ROUND_CEILING,
    ROUND_DOWN,
    ROUND_FLOOR,
    ROUND_HALF_DOWN,
    ROUND_HALF_EVEN,
    ROUND_HALF_UP,
    ROUND_UP,
    Context,
    Decimal,
    DivisionByZero,
    Inexact,
    InvalidOperation,
    Overflow,
)
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import Oracle, show, to_json  # noqa: E402

oracle = Oracle(default_count=3000, description="Lina numbers against Python decimal")
R = oracle.random

E_LIMIT = 999_999_999
# Exact arithmetic: a result that would need rounding is an oracle bug.
EXACT = Context(prec=400_000, Emax=E_LIMIT, Emin=-E_LIMIT, rounding=ROUND_HALF_EVEN,
                traps=[InvalidOperation, DivisionByZero, Overflow, Inexact])
# dynamic.md#dyn.numbers.division: 34 significant digits, half to even.
DIV = Context(prec=34, Emax=E_LIMIT, Emin=-E_LIMIT, rounding=ROUND_HALF_EVEN,
              traps=[InvalidOperation, DivisionByZero, Overflow])
# Rounding to a scale (quantize), where losing digits is the point.
ROUNDING = Context(prec=400_000, Emax=E_LIMIT, Emin=-E_LIMIT, rounding=ROUND_HALF_EVEN,
                   traps=[InvalidOperation, DivisionByZero, Overflow])
I64 = 2 ** 63
INT32 = 2 ** 31
# π to 80 digits: stdlib.md, lina::util::Math toDegrees and toRadians round
# to 34 significant digits, every one of them right.
PI = Decimal("3.1415926535897932384626433832795028841971693993751058209749445923078164062862090")
MODES = {"up": ROUND_UP, "down": ROUND_DOWN, "ceiling": ROUND_CEILING, "floor": ROUND_FLOOR,
         "halfUp": ROUND_HALF_UP, "halfDown": ROUND_HALF_DOWN, "halfEven": ROUND_HALF_EVEN}


# Lina's rules ------------------------------------------------------------

def canon(d):
    """dynamic.md#dyn.numbers.printing: trailing fractional zeros removed;
    scientific notation when the scale is negative or the adjusted exponent
    is below -6. That second part is Python's to-sci-string rule, so only the
    stripping is done here. Zero prints `0`, without a sign."""
    if d.is_zero():
        return "0"
    sign, digits, exp = d.as_tuple()
    digits = list(digits)
    while exp < 0 and len(digits) > 1 and digits[-1] == 0:
        digits.pop()
        exp += 1
    return str(Decimal((sign, tuple(digits), exp)))


def integral_i64(d):
    return d == d.to_integral_value() and -I64 <= d < I64


def arith(op, a, b):
    """`+`, `-`, `*`: exact. dynamic.md#dyn.numbers.printing: on two integral
    values that fit in 64 bits they compute with integers (`1e2 * 1` is 100,
    `2.0 * 1e2` is 200), so the result has scale 0."""
    result = {"+": EXACT.add, "-": EXACT.subtract, "*": EXACT.multiply}[op](a, b)
    if integral_i64(a) and integral_i64(b):
        result = result.quantize(Decimal(1), context=ROUNDING)
    return result


def divide(a, b):
    """dynamic.md#dyn.numbers.division: round to 34 significant digits, half
    to even, then remove trailing zeros down to the preferred scale (the
    dividend's minus the divisor's). Python strips them only from exact
    quotients, so they are stripped here for inexact ones too.

    Two integers that fit in 32 bits divide as integers, so their quotient
    has the preferred scale 0 even when they are written with an exponent
    (`-3.836E+6 / 1E+2` is -38360), as `+`, `-` and `*` compute integral
    values with integers (dyn.numbers.printing)."""
    if all(x == x.to_integral_value() and -INT32 <= x < INT32 for x in (a, b)):
        a, b = Decimal(int(a)), Decimal(int(b))
    q = DIV.divide(a, b)
    ideal = a.as_tuple().exponent - b.as_tuple().exponent
    sign, digits, exp = q.as_tuple()
    digits = list(digits)
    while exp < ideal and len(digits) > 1 and digits[-1] == 0:
        digits.pop()
        exp += 1
    return Decimal((sign, tuple(digits), exp))


def remainder(a, b):
    """dynamic.md#dyn.numbers.ops: `mod` has the sign of the dividend, which
    is Python's Decimal `%` (a truncating remainder)."""
    return EXACT.remainder(a, b)


def power(a, n):
    """dynamic.md#dyn.numbers.ops: exact for a non-negative integer exponent;
    `0 pow 0` is 1 (Python's decimal calls it undefined)."""
    if n == 0:
        return Decimal(1)
    return EXACT.power(a, n)


def double(value):
    """The shortest decimal of a double (dynamic.md#dyn.numbers.overflow)."""
    return Decimal(repr(value))


def fold_add(values):
    total = values[0]
    for value in values[1:]:
        total = arith("+", total, value)
    return total


def pattern_format(d, pattern):
    """dynamic.md#dyn.numbers.ops and #dyn.coercion.explicit: a decimal
    pattern rounds half up on the exact decimal. Patterns used here: `0` and
    `#` digits, `,` grouping by three, `.` the decimal point."""
    whole, _, frac = pattern.partition(".")
    grouping = "," in whole
    min_int = whole.count("0")
    min_frac = frac.count("0")
    max_frac = len(frac)
    q = d.quantize(Decimal(1).scaleb(-max_frac), rounding=ROUND_HALF_UP, context=ROUNDING)
    text = format(abs(q), "f")
    int_part, _, frac_part = text.partition(".")
    frac_part = frac_part.rstrip("0")
    frac_part += "0" * (min_frac - len(frac_part))
    int_part = int_part.lstrip("0")
    int_part = "0" * (max(min_int, 1 if not frac_part else min_int) - len(int_part)) + int_part
    if grouping:
        int_part = f"{int(int_part):,}" if int_part else int_part
    out = int_part + ("." + frac_part if frac_part else "")
    # dyn.numbers.ops: a negative value rounded to zero prints no sign.
    return ("-" if q < 0 else "") + out


# Operands ------------------------------------------------------------------

SPECIAL = ["0", "-0", "1", "-1", "0.1", "0.5", "2.5", "-2.5", "0.00", "1.0", "1.50", "100", "1E+2",
           "1E+3", "1.0E+2", "10", "3", "7", "0.3", "999999999", "2147483647", "-2147483648",
           "2147483648", "9223372036854775807", "-9223372036854775808", "9223372036854775808",
           "0.000001", "0.0000001", "1E-7", "123456789012345678901234567890", "0.125", "-0.125"]


def digits(n, lead=True):
    first = str(R.randint(1, 9)) if lead else str(R.randint(0, 9))
    return first + "".join(str(R.randint(0, 9)) for _ in range(n - 1))


def num(max_digits=25):
    """A random operand: small and large integers, decimals with trailing
    zeros, scientific forms and long decimals."""
    k = R.random()
    sign = 1 if R.random() < 0.6 else -1
    if k < 0.12:
        return Decimal(R.choice(SPECIAL))
    if k < 0.40:
        coef, exp = int(digits(R.randint(1, 19))), 0
    elif k < 0.78:
        coef, exp = int(digits(R.randint(1, max_digits))), -R.randint(0, 12)
    elif k < 0.92:
        coef, exp = int(digits(R.randint(1, 20))), R.randint(-30, 30)
    else:
        coef, exp = int(digits(R.randint(26, max(26, max_digits + 40)))), -R.randint(0, 40)
    return Decimal(sign * coef).scaleb(exp)


def plain_num():
    """An operand written without an exponent."""
    sign = 1 if R.random() < 0.6 else -1
    return Decimal(sign * int(digits(R.randint(1, 18)))).scaleb(-R.randint(0, 8))


def small_num(max_scale=4):
    sign = 1 if R.random() < 0.6 else -1
    return Decimal(sign * R.randint(0, 10 ** R.randint(1, 7))).scaleb(-R.randint(0, max_scale))


def rescaled(d):
    """The same value with another scale: trailing zeros added, or a
    scientific form."""
    sign, ds, exp = d.as_tuple()
    if R.random() < 0.5:
        extra = R.randint(1, 5)
        return Decimal((sign, tuple(ds) + (0,) * extra, exp - extra))
    stripped = d.normalize(context=EXACT) if not d.is_zero() else Decimal((sign, (0,), R.randint(-3, 3)))
    return stripped


def neighbour(d):
    """A value a few units in the last place away from `d`."""
    step = Decimal((R.randint(0, 1), (1,), d.as_tuple().exponent - R.randint(0, 3)))
    return EXACT.add(d, step)


def half_value():
    """A value exactly halfway between two candidates for rounding."""
    scale = R.randint(0, 4)
    sign = 1 if R.random() < 0.5 else -1
    return Decimal(sign * (R.randint(0, 10 ** 6) * 10 + 5)).scaleb(-scale - 1)


# Cases ---------------------------------------------------------------------

class Case:
    def __init__(self, kind, expr, operands, expect, header=""):
        self.kind, self.expr, self.operands, self.expect, self.header = kind, expr, operands, expect, header


def number(d, text="canon"):
    """Expect the number `d`; `text` is "canon" (the canonical text of `d`),
    "value" (any text) or a set of accepted texts."""
    return ("number", d, text)


def same(value):
    return ("same", value)


def error(*kinds):
    return ("error", set(kinds))


def double_result(value, ulp=False):
    """A function computed in floating point: the result must be a shortest
    decimal of the double (when two decimals of that length convert back to
    it, either one). With `ulp`, a double one unit in the last place away also
    passes: the spec does not require log and pow to be correctly rounded, and
    math libraries differ by one ulp (sqrt is exact in IEEE 754)."""
    return ("number", double(value), ("float", value, 1 if ulp else 0))


def significant_digits(d):
    return 1 if d.is_zero() else len(d.normalize(context=EXACT).as_tuple().digits)


def check(expect, result):
    """(passed, what Lina gave, what was expected)."""
    if "crash" in result:
        return False, "crash: " + result["crash"], describe(expect)
    if not result.get("success"):
        err = result.get("error", {})
        got = f"error {err.get('kind')}: {err.get('message', '')[:120]}"
        if expect[0] == "error":
            return err.get("kind") in expect[1], got, describe(expect)
        return False, got, describe(expect)
    value = result["result"]
    got = show(value) if not isinstance(value, Decimal) else str(value)
    if expect[0] == "error":
        return False, got, describe(expect)
    if expect[0] == "same":
        want = expect[1]
        ok = type(value) is type(want) and value == want
        return ok, got, describe(expect)
    _, want, text = expect
    if isinstance(text, tuple) and isinstance(value, Decimal):
        _, want_float, ulps = text
        near = abs(float(value) - want_float) <= ulps * math.ulp(want_float)
        shortest = significant_digits(value) == significant_digits(double(float(value)))
        return near and shortest, got, describe(expect)
    if not isinstance(value, Decimal) or value != want:
        return False, got, describe(expect)
    if text == "canon":
        return str(value) == canon(want), got, describe(expect)
    if isinstance(text, (set, frozenset)):
        return str(value) in text, got, describe(expect)
    return True, got, describe(expect)


def describe(expect):
    if expect[0] == "error":
        return "an error of kind " + " or ".join(sorted(expect[1]))
    if expect[0] == "same":
        return show(expect[1])
    _, want, text = expect
    if isinstance(text, tuple):
        return f"{want}" + (" within one ulp" if text[2] else "") + " (shortest digits, any scale)"
    if text == "canon":
        return canon(want)
    if isinstance(text, (set, frozenset)):
        return " or ".join(sorted(text))
    return f"{want} (any scale)"


GEN = {}


def kind(name, weight):
    def register(fn):
        GEN[name] = (weight, fn)
        return fn
    return register


# Arithmetic: dynamic.md#dyn.numbers, #dyn.numbers.printing.

for _op, _name in (("+", "add"), ("-", "sub"), ("*", "mul")):
    def _arith(op=_op, name=_name):
        a, b = num(), num()
        return Case(name, f"__V__.a {op} __V__.b", {"a": a, "b": b}, number(arith(op, a, b)))
    kind(_name, 220)(_arith)


@kind("neg", 70)
def _neg():
    a = num()
    return Case("neg", "-__V__.a", {"a": a}, number(EXACT.minus(a)))


@kind("int-fast-path", 60)
def _int_fast_path():
    # dynamic.md#dyn.numbers.printing: integral operands that fit in 64 bits,
    # some written with an exponent or trailing zeros.
    op = R.choice("+-*")
    def operand():
        d = Decimal(R.randint(-10 ** R.randint(1, 9), 10 ** R.randint(1, 9)))
        return rescaled(d) if R.random() < 0.6 else d
    a, b = operand(), operand()
    return Case("int-fast-path", f"__V__.a {op} __V__.b", {"a": a, "b": b}, number(arith(op, a, b)))


# Comparison: dynamic.md#dyn.equality.rules, #dyn.ordering.

CMP = {"<": lambda a, b: a < b, "<=": lambda a, b: a <= b, ">": lambda a, b: a > b,
       ">=": lambda a, b: a >= b, "==": lambda a, b: a == b, "!=": lambda a, b: a != b}
CMP_NAMES = {"<": "lt", "<=": "le", ">": "gt", ">=": "ge", "==": "eq", "!=": "ne"}

for _op, _short in CMP_NAMES.items():
    def _cmp(op=_op, name=f"cmp-{_short}"):
        a = num()
        r = R.random()
        b = a if r < 0.15 else rescaled(a) if r < 0.3 else neighbour(a) if r < 0.4 else num()
        return Case(name, f"__V__.a {op} __V__.b", {"a": a, "b": b}, same(CMP[op](a, b)))
    kind(f"cmp-{_short}", 45)(_cmp)


@kind("cmp-equal-scale", 100)
def _cmp_equal_scale():
    # `1 == 1.0`, `1.20 == 1.2`, `1e2 == 100`: numbers compare by value.
    a = num()
    b = rescaled(a)
    op = R.choice(list(CMP))
    pair = {"a": a, "b": b} if R.random() < 0.5 else {"a": b, "b": a}
    return Case("cmp-equal-scale", f"__V__.a {op} __V__.b", pair, same(CMP[op](pair["a"], pair["b"])))


# Division: dynamic.md#dyn.numbers.division.

@kind("div", 280)
def _div():
    a, b = num(), num()
    while b.is_zero():
        b = num()
    return Case("div", "__V__.a / __V__.b", {"a": a, "b": b}, number(divide(a, b)))


@kind("div-int32-exact", 90)
def _div_int32():
    # Two integers that fit in 32 bits: the exact quotient when it has a
    # finite expansion.
    b = 2 ** R.randint(0, 20) * 5 ** R.randint(0, 9)
    while b >= INT32:
        b //= 5
    b = Decimal(b * R.choice([1, -1]))
    a = Decimal(R.randint(-INT32, INT32 - 1))
    return Case("div-int32-exact", "__V__.a / __V__.b", {"a": a, "b": b}, number(EXACT.divide(a, b)))


@kind("div-by-zero", 30)
def _div_zero():
    a = num()
    z = Decimal(R.choice(["0", "-0", "0.00", "0E+3"]))
    return Case("div-by-zero", "__V__.a / __V__.b", {"a": a, "b": z}, error("DivisionByZero"))


# Remainder: dynamic.md#dyn.numbers.ops. Lina has no integer division
# operator or function (syntax.md#syntax.prec, stdlib.md).

def mod_operands():
    a = num(max_digits=20)
    b = num(max_digits=12)
    while b.is_zero() or a.adjusted() - b.adjusted() > 300:
        b = num(max_digits=12)
    return a, b


for _name, _expr in (("mod-op", "__V__.a mod __V__.b"), ("rem-op", "__V__.a % __V__.b"),
                     ("mod-fn", "mod(__V__.a, __V__.b)")):
    def _mod(name=_name, expr=_expr):
        a, b = mod_operands()
        return Case(name, expr, {"a": a, "b": b}, number(remainder(a, b)))
    kind(_name, 100 if _name != "mod-fn" else 50)(_mod)


@kind("mod-by-zero", 25)
def _mod_zero():
    a = num()
    z = Decimal(R.choice(["0", "-0", "0.0"]))
    expr = R.choice(["__V__.a mod __V__.b", "__V__.a % __V__.b", "mod(__V__.a, __V__.b)"])
    # errors.md / dynamic.md#dyn.errors.model: remainder by zero is DivisionByZero.
    return Case("mod-by-zero", expr, {"a": a, "b": z}, error("DivisionByZero"))


# Rounding and related builtins: dynamic.md#dyn.numbers.ops, stdlib.md lina::Core.

def round_operand():
    return half_value() if R.random() < 0.4 else num()


@kind("round", 100)
def _round():
    # Half away from zero: Python's ROUND_HALF_UP.
    a = round_operand()
    return Case("round", "round(__V__.a)", {"a": a}, number(a.quantize(Decimal(1), ROUND_HALF_UP, ROUNDING)))


@kind("ceil", 70)
def _ceil():
    a = round_operand()
    return Case("ceil", "ceil(__V__.a)", {"a": a}, number(a.quantize(Decimal(1), ROUND_CEILING, ROUNDING)))


@kind("floor", 70)
def _floor():
    a = round_operand()
    return Case("floor", "floor(__V__.a)", {"a": a}, number(a.quantize(Decimal(1), ROUND_FLOOR, ROUNDING)))


@kind("abs", 50)
def _abs():
    a = num()
    return Case("abs", "abs(__V__.a)", {"a": a}, number(EXACT.abs(a)))


@kind("with-scale", 110)
def _with_scale():
    # stdlib.md lina::Prelude withScale: rounded to `scale` fraction digits
    # with `mode`; trailing zeros are not kept.
    a = half_value() if R.random() < 0.4 else small_num(8)
    scale = R.randint(0, 5)
    mode = R.choice(list(MODES))
    q = a.quantize(Decimal(1).scaleb(-scale), MODES[mode], ROUNDING)
    return Case("with-scale", f'withScale(__V__.a, {scale}, "{mode}")', {"a": a}, number(q))


@kind("format-number", 110)
def _format_number():
    # stdlib.md lina::Prelude formatNumber: plain text with exactly `scale`
    # fraction digits. A zero result has no sign (dyn.numbers.printing: `-0`
    # prints `0`).
    a = half_value() if R.random() < 0.4 else small_num(8)
    scale = R.randint(0, 5)
    mode = R.choice(list(MODES))
    q = a.quantize(Decimal(1).scaleb(-scale), MODES[mode], ROUNDING)
    text = format(q.copy_abs() if q.is_zero() else q, "f")
    return Case("format-number", f'formatNumber(__V__.a, {scale}, "{mode}")', {"a": a}, same(text))


PATTERNS = ["0.00", "0.0", "0", "0.0000", "#,##0.00", "#,##0", "0.###", "#,##0.0#"]


@kind("format-pattern", 100)
def _format_pattern():
    a = half_value() if R.random() < 0.4 else small_num(6)
    pattern = R.choice(PATTERNS)
    return Case("format-pattern", f'__V__.a as String {{format: "{pattern}"}}', {"a": a}, same(pattern_format(a, pattern)))


@kind("format-pattern-negative-zero", 10)
def _format_negative_zero():
    # dyn.numbers.ops: a negative value that a pattern rounds to zero prints
    # no sign, as formatNumber and `-0` print none.
    pattern = R.choice(["0.00", "0.0", "0", "#,##0.00"])
    places = len(pattern.partition(".")[2])
    a = -Decimal(R.randint(1, 4)).scaleb(-places - 1 - R.randint(0, 3))
    return Case("format-pattern-negative-zero", f'__V__.a as String {{format: "{pattern}"}}', {"a": a},
                same(pattern_format(a, pattern)))


@kind("pow-int", 110)
def _pow_int():
    a = small_num(3) if R.random() < 0.8 else Decimal(R.choice(["2", "-2", "10", "0.1", "1E+2", "1.5", "-0.5"]))
    n = R.randint(0, 12) if R.random() < 0.85 else R.randint(50, 300)
    if abs(a) > 100 and n > 12:
        n = 12
    expr = R.choice(["__V__.a pow __V__.n", "pow(__V__.a, __V__.n)"])
    return Case("pow-int", expr, {"a": a, "n": Decimal(n)}, number(power(a, n)))


@kind("pow-negative", 20)
def _pow_negative():
    # dyn.numbers.ops: a negative integer exponent fails with LR003
    # (ArithmeticFailed).
    a = small_num(2)
    if a.is_zero():
        a = Decimal(2)
    n = Decimal(-R.randint(1, 20))
    return Case("pow-negative", "__V__.a pow __V__.n", {"a": a, "n": n}, error("ArithmeticFailed"))


@kind("pow-fraction", 60)
def _pow_fraction():
    # A fractional exponent is computed in floating point; the result is the
    # shortest decimal of the double (dyn.numbers.overflow). Its scale is not
    # specified, so only the value is compared.
    a = Decimal(R.randint(1, 10 ** 6)).scaleb(-R.randint(0, 3))
    b = Decimal(R.randint(1, 40) * 2 + 1).scaleb(-R.choice([1, 2])) if R.random() < 0.7 else Decimal(R.choice(["0.5", "1.5", "0.25", "2.5", "0.75"]))
    if b == b.to_integral_value():
        b += Decimal("0.5")
    return Case("pow-fraction", "__V__.a pow __V__.b", {"a": a, "b": b}, double_result(math.pow(float(a), float(b)), ulp=True))


@kind("pow-fraction-negative-base", 15)
def _pow_fraction_negative():
    # A NaN result fails with LR003 (dyn.numbers.overflow).
    a = -Decimal(R.randint(1, 10 ** 4)).scaleb(-R.randint(0, 2))
    b = Decimal(R.choice(["0.5", "1.5", "0.25", "2.5"]))
    return Case("pow-fraction-negative-base", "__V__.a pow __V__.b", {"a": a, "b": b}, error("ArithmeticFailed"))


def float_range_num():
    if R.random() < 0.3:
        r = R.randint(0, 10 ** 6)
        return Decimal(r * r)  # a perfect square
    return Decimal(R.randint(1, 10 ** R.randint(1, 15))).scaleb(R.randint(-12, 12))


@kind("sqrt", 70)
def _sqrt():
    # Floating point, the shortest decimal of the double (dyn.numbers.overflow).
    a = float_range_num()
    return Case("sqrt", "sqrt(__V__.a)", {"a": a}, double_result(math.sqrt(float(a))))


@kind("sqrt-negative", 15)
def _sqrt_negative():
    a = -float_range_num()
    if a.is_zero():
        a = Decimal(-1)
    return Case("sqrt-negative", "sqrt(__V__.a)", {"a": a}, error("ArithmeticFailed"))


@kind("log10", 45)
def _log10():
    a = float_range_num() or Decimal(1)
    if a.is_zero():
        a = Decimal(10)
    return Case("log10", "Math::log10(__V__.a)", {"a": a}, double_result(math.log10(float(a)), ulp=True),
                'import lina::util::Math as Math')


@kind("logn", 45)
def _logn():
    a = float_range_num()
    if a.is_zero():
        a = Decimal(1)
    return Case("logn", "Math::logn(__V__.a)", {"a": a}, double_result(math.log(float(a)), ulp=True),
                'import lina::util::Math as Math')


@kind("log-nonpositive", 15)
def _log_nonpositive():
    # stdlib.md lina::util::Math: null for zero and negatives.
    a = -float_range_num()
    fn = R.choice(["log10", "logn"])
    return Case("log-nonpositive", f"Math::{fn}(__V__.a)", {"a": a}, same(None),
                'import lina::util::Math as Math')


@kind("to-degrees-radians", 30)
def _degrees_radians():
    # stdlib.md lina::util::Math: toDegrees(x) is x * 180 / π and
    # toRadians(x) is x * π / 180, rounded once as `/` rounds
    # (dyn.numbers.division), with every printed digit right. π has 80
    # digits here, so the expected digits are the true ones.
    a = small_num(3) if R.random() < 0.8 else num()
    header = "import lina::util::Math as Math"
    if R.random() < 0.5:
        return Case("to-degrees-radians", "Math::toDegrees(__V__.a)", {"a": a},
                    number(true_quotient(EXACT.multiply(a, Decimal(180)), PI, exponent(arith("*", a, Decimal(180))) + 50)), header)
    return Case("to-degrees-radians", "Math::toRadians(__V__.a)", {"a": a},
                number(true_quotient(EXACT.multiply(a, PI), Decimal(180), exponent(a) - 50)), header)


def exponent(d):
    return d.as_tuple().exponent


def true_quotient(a, b, ideal):
    """`divide` of the true values: 34 significant digits, the trailing zeros
    removed down to the preferred exponent `ideal` of Lina's operands (π has
    50 fractional digits there)."""
    sign, digits, exp = DIV.divide(a, b).as_tuple()
    digits = list(digits)
    while exp < ideal and len(digits) > 1 and digits[-1] == 0:
        digits.pop()
        exp += 1
    return Decimal((sign, tuple(digits), exp))


@kind("math-beyond-double", 1)
def _math_beyond_double():
    # dyn.numbers.overflow: the functions computed in floating point fail
    # with numeric overflow (LR003) when an argument or the result is
    # outside the range of a double; null is only for zero and negatives
    # (stdlib.md lina::util::Math log10, logn).
    header = "import lina::util::Math as Math"
    step = MATH_BEYOND_STEP[0] = MATH_BEYOND_STEP[0] + 1
    expr, a, want = MATH_BEYOND[(step - 1) % len(MATH_BEYOND)]
    return Case("math-beyond-double", expr, {"a": Decimal(a)}, want, header)


MATH_BEYOND_STEP = [0]
OVERFLOW = error("ArithmeticFailed")
MATH_BEYOND = [
    ("sqrt(__V__.a)", "1E+400", OVERFLOW),
    ("sqrt(__V__.a)", "1E-400", OVERFLOW),
    ("__V__.a pow 0.5", "1E+400", OVERFLOW),
    ("__V__.a pow -0.5", "1E-400", OVERFLOW),
    ("10 pow __V__.a", "400.5", OVERFLOW),
    ("10 pow __V__.a", "-400.5", OVERFLOW),
    ("Math::log10(__V__.a)", "1E+400", OVERFLOW),
    ("Math::log10(__V__.a)", "1E-400", OVERFLOW),
    ("Math::logn(__V__.a)", "1E+400", OVERFLOW),
    ("Math::logn(__V__.a)", "-1E+400", OVERFLOW),
    ("Math::sin(__V__.a)", "1E+400", OVERFLOW),
    ("Math::atan(__V__.a)", "-1E-400", OVERFLOW),
    ("sqrt(__V__.a)", "1E+300", number(Decimal("1E+150"), "value")),
    ("Math::log10(__V__.a)", "1E-300", number(Decimal(-300), "value")),
]


@kind("pow-negative-fraction", 10)
def _pow_negative_fraction():
    # dyn.numbers.ops: a fractional exponent, positive or negative, is
    # computed in floating point; only a negative integer exponent fails.
    a = Decimal(R.randint(1, 10 ** 4)).scaleb(-R.randint(0, 2))
    b = -Decimal(R.choice(["0.5", "1.5", "0.25", "2.5"]))
    return Case("pow-negative-fraction", "__V__.a pow __V__.b", {"a": a, "b": b},
                double_result(math.pow(float(a), float(b)), ulp=True))


@kind("is-predicates", 80)
def _is_predicates():
    # stdlib.md lina::Core: isInteger "no fractional part", isDecimal "has a
    # fractional part", isEven "true for even integers", isOdd "true for
    # numbers that are not even" (so 1.5 is odd).
    a = num() if R.random() < 0.5 else rescaled(Decimal(R.randint(-1000, 1000)))
    integral = a == a.to_integral_value()
    even = integral and int(a) % 2 == 0
    fn, want = R.choice([("isInteger", integral), ("isDecimal", not integral), ("isEven", even), ("isOdd", not even)])
    return Case("is-predicates", f"{fn}(__V__.a)", {"a": a}, same(want))


@kind("scale-of", 50)
def _scale_of():
    # stdlib.md lina::Prelude scaleOf: digits after the point as written or
    # computed. Computed: `+` of two values that are not both integral keeps
    # the larger scale (exact decimal addition).
    a = plain_num()
    if R.random() < 0.5:
        return Case("scale-of", "scaleOf(__V__.a)", {"a": a}, same(Decimal(-a.as_tuple().exponent)))
    b = plain_num()
    while integral_i64(a) and integral_i64(b):
        b = plain_num()
    return Case("scale-of", "scaleOf(__V__.a + __V__.b)", {"a": a, "b": b},
                same(Decimal(-arith("+", a, b).as_tuple().exponent)))


# Aggregates: stdlib.md lina::Core sum, avg, max, min; lina::core::Arrays sumBy.

def num_list():
    n = R.randint(1, 15)
    pool = num if R.random() < 0.5 else (lambda: small_num(4))
    return [pool() for _ in range(n)]


@kind("sum", 70)
def _sum():
    # Exact; the text follows `+` folded left (dyn.numbers.printing).
    values = num_list()
    while len(values) < 2:
        values.append(num())
    return Case("sum", "sum(__V__)", values, number(fold_add(values)))


@kind("sum-single", 10)
def _sum_single():
    # The sum of one number is a computation, so it has no source text
    # (formats.md#formats.json.numbers, dyn.numbers.printing): the canonical
    # text is expected, not the JSON text of the item, which is written with
    # trailing zeros.
    sign, ds, exp = (small_num(4) or Decimal(7)).as_tuple()
    zeros = R.randint(1, 3)
    a = Decimal((sign, tuple(ds) + (0,) * zeros, exp - zeros))
    return Case("sum-single", "sum(__V__)", [a], number(a))


@kind("sum-by", 25)
def _sum_by():
    values = num_list()
    return Case("sum-by", "Arrays::sumBy(__V__, (x) -> x.v)", [{"v": v} for v in values], number(fold_add(values), "value"),
                'import lina::core::Arrays as Arrays')


@kind("avg", 70)
def _avg():
    # stdlib.md lina::Core avg: `0` plus each number in turn, divided by the
    # count with `/` (34 digits, half to even, dyn.numbers.division), so the
    # result has the scale `/` gives.
    values = num_list()
    return Case("avg", "avg(__V__)", values, number(divide(fold_add([Decimal(0)] + values), Decimal(len(values)))))


@kind("aggregate-empty", 6)
def _aggregate_empty():
    # dyn.ordering: max and min of [] are null; dyn.errors.model: the average
    # of an empty array is DivisionByZero.
    fn, want = R.choice([("sum", number(Decimal(0))), ("max", same(None)), ("min", same(None)),
                         ("avg", error("DivisionByZero"))])
    return Case("aggregate-empty", f"{fn}(__V__)", [], want)


for _fn, _pick in (("max", max), ("min", min)):
    def _extreme(fn=_fn, pick=_pick):
        # The item itself comes back, so it may keep its JSON text
        # (formats.md#formats.json.numbers).
        values = num_list()
        best = pick(values)
        texts = {str(v) for v in values if v == best} | {canon(best)}
        return Case(fn, f"{fn}(__V__)", values, number(best, texts))
    kind(_fn, 45)(_extreme)


# Nested equality and `~=`: dynamic.md#dyn.equality.rules, #dyn.equality.similar.

@kind("eq-nested", 60)
def _eq_nested():
    # Arrays and objects compare their numbers by value; `distinct` keeps one
    # of equal values (dyn.ordering, canonical order: agrees with `==`).
    a = num()
    b = rescaled(a) if R.random() < 0.6 else num()
    expr, want = R.choice([
        ("[__V__.a] == [__V__.b]", a == b),
        ("{x: __V__.a} == {x: __V__.b}", a == b),
        ("[__V__.a, 1] != [__V__.b, 1]", a != b),
        ("sizeOf(distinct([__V__.a, __V__.b]))", Decimal(1 if a == b else 2)),
    ])
    return Case("eq-nested", expr, {"a": a, "b": b}, same(want))


@kind("similar", 50)
def _similar():
    # `n ~= s` coerces the String to a Number and compares by value.
    a = num()
    text = R.choice([canon(a), str(rescaled(a)), format(a, "f") if abs(a.adjusted()) < 40 else str(a), str(num())])
    return Case("similar", "__V__.a ~= __V__.s", {"a": a, "s": text}, same(Decimal(text) == a))


# Literals in the script: lexical.md#lex.literals.number.

def literal_text(d):
    """`d` as a Lina literal (no sign; a lower-case `e` at times)."""
    text = str(d.copy_abs())
    return text.replace("E", "e") if R.random() < 0.3 else text


@kind("literal-arith", 120)
def _literal_arith():
    a, b = num(), num()
    while abs(a.adjusted()) > 60 or abs(b.adjusted()) > 60:
        a, b = num(), num()
    op = R.choice(["+", "-", "*", "/", "<", "=="])
    def lit(d):
        return f"(-{literal_text(d)})" if d.is_signed() else literal_text(d)
    expr = f"{lit(a)} {op} {lit(b)}"
    if op in CMP:
        return Case("literal-arith", expr, None, same(CMP[op](a, b)))
    if op == "/":
        if b.is_zero():
            return Case("literal-arith", expr, None, error("DivisionByZero"))
        return Case("literal-arith", expr, None, number(divide(a, b)))
    # The value of `-x` for a literal x is -x exactly, so the operands keep
    # their scale.
    return Case("literal-arith", expr, None, number(arith(op, a, b)))


@kind("literal-print", 50)
def _literal_print():
    # dyn.numbers.printing: a literal prints canonically (`1.50` prints
    # `1.5`); one in exponent form keeps its digits (`1.0E+20`).
    d = num().copy_abs()
    while abs(d.adjusted()) > 60:
        d = num().copy_abs()
    return Case("literal-print", literal_text(d), None, number(d))


# Radix conversions: stdlib.md lina::core::Numbers.

DIGITS36 = "0123456789abcdefghijklmnopqrstuvwxyz"


def to_radix(n, radix):
    if n == 0:
        return "0"
    out = []
    m = abs(n)
    while m:
        m, r = divmod(m, radix)
        out.append(DIGITS36[r])
    return ("-" if n < 0 else "") + "".join(reversed(out))


def radix_int():
    n = R.randint(0, 10 ** R.randint(1, 40))
    return -n if R.random() < 0.2 else n


@kind("radix-to", 60)
def _radix_to():
    n = radix_int()
    operand = rescaled(Decimal(n)) if R.random() < 0.3 else Decimal(n)
    fn, radix = R.choice([("toHex", 16), ("toBinary", 2), ("toRadixNumber", R.randint(2, 36))])
    expr = f"toRadixNumber(__V__.n, {radix})" if fn == "toRadixNumber" else f"{fn}(__V__.n)"
    return Case("radix-to", expr, {"n": operand}, same(to_radix(n, radix)))


@kind("radix-from", 60)
def _radix_from():
    n = radix_int()
    fn, radix = R.choice([("fromHex", 16), ("fromBinary", 2), ("fromRadixNumber", R.randint(2, 36))])
    text = to_radix(n, radix)
    if R.random() < 0.5:
        text = text.upper()
    expr = f"fromRadixNumber(__V__.s, {radix})" if fn == "fromRadixNumber" else f"{fn}(__V__.s)"
    return Case("radix-from", expr, {"s": text}, number(Decimal(n)))


@kind("radix-invalid", 25)
def _radix_invalid():
    # A fraction, a digit outside the radix, no digits or a radix outside
    # 2..36 fail (dyn.errors.model: InvalidArgument; a fraction may also be
    # reported as ArithmeticFailed).
    choice = R.randint(0, 3)
    if choice == 0:
        d = Decimal(R.randint(1, 10 ** 6) * 10 + R.randint(1, 9)).scaleb(-R.randint(1, 3))
        fn = R.choice(["toHex(__V__.n)", "toBinary(__V__.n)", "toRadixNumber(__V__.n, 8)"])
        return Case("radix-invalid", fn, {"n": d}, error("InvalidArgument", "ArithmeticFailed"))
    if choice == 1:
        text = R.choice(["", "0x1f", "g", "1.5", " 1", "1 ", "+"])
        return Case("radix-invalid", "fromHex(__V__.s)", {"s": text}, error("InvalidArgument"))
    if choice == 2:
        text = R.choice(["2", "102", "1.0", ""])
        return Case("radix-invalid", "fromBinary(__V__.s)", {"s": text}, error("InvalidArgument"))
    radix = R.choice([0, 1, 37, 100, -2])
    return Case("radix-invalid", f"toRadixNumber(10, {radix})", None, error("InvalidArgument"))


# Conversions: dynamic.md#dyn.coercion.table, #dyn.numbers.printing.

def number_text():
    sign = R.choice(["", "", "+", "-"])
    form = R.random()
    whole = ("0" * R.randint(0, 2) if R.random() < 0.2 else "") + digits(R.randint(1, 20), lead=R.random() < 0.9)
    frac = digits(R.randint(1, 15), lead=False)
    if form < 0.35:
        body = whole
    elif form < 0.8:
        body = whole + "." + frac
    else:
        body = "." + frac
    if R.random() < 0.35:
        body += R.choice("eE") + R.choice(["", "+", "-"]) + str(R.randint(0, 400))
    return sign + body


@kind("as-number", 180)
def _as_number():
    text = number_text() if R.random() < 0.9 else R.choice(["12", "+5", ".5", "007", "1e3", "-0", "0.00", "1.0E+20", "1E-7", "0.0000001"])
    return Case("as-number", "__V__ as Number", text, number(Decimal(text)))


INVALID = [" 15 ", " 1", "1 ", "\t1", "1\n", "0x1F", "Infinity", "-Infinity", "NaN", "inf", "", "+", "-", ".",
           "1e", "e5", "1e+", "1.2.3", "--1", "+-1", "1,000", "1_000", "١٢", "１２", "1 000", "1 000",
           "$1", "1%", "one", "true", "1e1.5", "1E--3", "0b101", "1d", "1f", "..5", "1..5"]


@kind("as-number-invalid", 90)
def _as_number_invalid():
    # Padding, hex and Infinity fail with LR002, kind InvalidNumber.
    if R.random() < 0.5:
        text = R.choice(INVALID)
    else:
        text = number_text()
        pos = R.randint(0, len(text))
        text = text[:pos] + R.choice([" ", "x", "..", ",", "_", "e", "++", "#"]) + text[pos:]
        try:
            Decimal(text)
            if text.strip() == text and text.isascii():
                text += "x"
        except Exception:
            pass
    return Case("as-number-invalid", "__V__ as Number", text, error("InvalidNumber"))


@kind("as-number-trailing-point", 6)
def _as_number_trailing_point():
    # dyn.coercion.table: "5." is 5.
    whole = digits(R.randint(1, 6))
    return Case("as-number-trailing-point", "__V__ as Number", whole + ".", number(Decimal(whole)))


@kind("to-number", 40)
def _to_number():
    # stdlib.md lina::util::Coercions toNumber, the same rule as `as Number`.
    header = 'import lina::util::Coercions as Coercions'
    if R.random() < 0.75:
        text = number_text()
        return Case("to-number", "Coercions::toNumber(__V__)", text, number(Decimal(text)), header)
    text = R.choice([t for t in INVALID if t not in NO_DIGITS])
    return Case("to-number", "Coercions::toNumber(__V__)", text, error("InvalidNumber"), header)


NO_DIGITS = [".", "+.", "-.", ".e5", "+.E-2"]


@kind("to-number-no-digits", 1)
def _to_number_no_digits():
    # Text without a digit is not decimal text (dyn.coercion.table), and
    # `"." as Number` fails; toNumber parses a number the same way.
    step = NO_DIGITS_STEP[0] = NO_DIGITS_STEP[0] + 1
    text = NO_DIGITS[(step - 1) % len(NO_DIGITS)]
    return Case("to-number-no-digits", "Coercions::toNumber(__V__)", text, error("InvalidNumber"),
                "import lina::util::Coercions as Coercions")


NO_DIGITS_STEP = [0]


@kind("as-string", 150)
def _as_string():
    # `as String` is a computation: canonical text, whatever text the JSON
    # input had (formats.md#formats.json.numbers).
    a = num() if R.random() < 0.85 else Decimal(R.choice(SPECIAL + ["1.20E+5", "1.0E+20", "1E+30", "1.5E-7"]))
    return Case("as-string", "__V__.a as String", {"a": a}, same(canon(a)))


@kind("as-string-computed", 120)
def _as_string_computed():
    a, b = num(), num()
    op = R.choice(["+", "-", "*", "/"])
    if op == "/":
        while b.is_zero():
            b = num()
        want = divide(a, b)
    else:
        want = arith(op, a, b)
    return Case("as-string-computed", f"(__V__.a {op} __V__.b) as String", {"a": a, "b": b}, same(canon(want)))


@kind("to-string", 50)
def _to_string():
    a = num()
    return Case("to-string", "toString(__V__.a)", {"a": a}, same(canon(a)))


@kind("interpolate", 50)
def _interpolate():
    a = num()
    return Case("interpolate", '"<$(__V__.a)>"', {"a": a}, same(f"<{canon(a)}>"))


# Extremes: dynamic.md#dyn.numbers, #dyn.numbers.overflow.

def long_num():
    sign = 1 if R.random() < 0.6 else -1
    return Decimal(sign * int(digits(R.randint(100, 400)))).scaleb(-R.randint(0, 200))


@kind("extreme-digits", 60)
def _extreme_digits():
    a, b = long_num(), long_num()
    op = R.choice(["+", "-", "*", "/", "<", "=="])
    if op in CMP:
        if op == "==" and R.random() < 0.5:
            b = rescaled(a)
        return Case("extreme-digits", f"__V__.a {op} __V__.b", {"a": a, "b": b}, same(CMP[op](a, b)))
    want = divide(a, b) if op == "/" else arith(op, a, b)
    return Case("extreme-digits", f"__V__.a {op} __V__.b", {"a": a, "b": b}, number(want))


def huge_exp():
    sign = 1 if R.random() < 0.7 else -1
    return Decimal(sign * int(digits(R.randint(1, 10)))).scaleb(R.choice([1, -1]) * R.randint(300, 2000))


@kind("extreme-exponent", 60)
def _extreme_exponent():
    a = huge_exp()
    b = huge_exp() if R.random() < 0.6 else num()
    op = R.choice(["+", "-", "*", "/", "<", ">=", "==", "str"])
    if op == "str":
        return Case("extreme-exponent", "__V__.a as String", {"a": a, "b": b}, same(canon(a)))
    if op in CMP:
        return Case("extreme-exponent", f"__V__.a {op} __V__.b", {"a": a, "b": b}, same(CMP[op](a, b)))
    if op == "/" and b.is_zero():
        b = Decimal(3)
    if op in "+-" and abs(a.adjusted() - b.adjusted()) > 4000:
        op = "*"
    want = divide(a, b) if op == "/" else arith(op, a, b)
    return Case("extreme-exponent", f"__V__.a {op} __V__.b", {"a": a, "b": b}, number(want))


def cycle(name, table):
    """A kind whose cases are the rows of `table`, each in turn."""
    step = [0]

    def generate():
        step[0] += 1
        expr, operands, want = table[(step[0] - 1) % len(table)]
        return Case(name, expr, operands, want)
    kind(name, 1)(generate)
    FIXED[name] = len(table)


FIXED = {"math-beyond-double": len(MATH_BEYOND), "to-number-no-digits": len(NO_DIGITS)}

# dyn.numbers.overflow: a magnitude over 100,000 digits or a scale over
# 10,000,000 fails with LR003 ("numeric overflow"); results at the bound are
# fine.
cycle("overflow-limit", [
    ("10 pow __V__.n", {"n": Decimal(100000)}, error("ArithmeticFailed")),
    ("(__V__.a * 9) > 0", {"a": Decimal("1E+99998")}, same(True)),
    ("(__V__.a + 1) > 0", {"a": Decimal("1E+99999")}, same(True)),
    ("(__V__.a * __V__.a + 1) > 0", {"a": Decimal("1E+60000")}, error("ArithmeticFailed")),
    ("__V__.a * 0.1", {"a": Decimal("1E-9999999")}, number(Decimal("1E-10000000"))),
    ("__V__.a * 0.01", {"a": Decimal("1E-9999999")}, error("ArithmeticFailed")),
    ('("1e99999" as Number) > 0', None, same(True)),
    ("(7 pow __V__.n) > 0", {"n": Decimal(100000)}, same(True)),
])
# `pow` with an integer exponent: results under the bound.
cycle("overflow-pow-bound", [
    ("(10 pow __V__.n) > 0", {"n": Decimal(99999)}, same(True)),
    ("(10 pow __V__.n) > 0", {"n": Decimal(50001)}, same(True)),
    ("(2 pow __V__.n) > 0", {"n": Decimal(300000)}, same(True)),
    ("(__V__.a pow 2) > 0", {"a": Decimal("1E+40000")}, same(True)),
])
# Results over the bound written with an exponent.
cycle("overflow-magnitude", [
    ("__V__.a * 10", {"a": Decimal("1E+99999")}, error("ArithmeticFailed")),
    ("__V__.a * __V__.a", {"a": Decimal("1E+60000")}, error("ArithmeticFailed")),
    ("__V__.a pow 2", {"a": Decimal("1E+60000")}, error("ArithmeticFailed")),
    ('"1e100000" as Number', None, error("InvalidNumber", "ArithmeticFailed")),
])
# `x * 1.0` keeps the scale of the exact product (dyn.numbers: an unscaled
# integer and a scale; dyn.numbers.printing: `1e2 * 1.5` is `1.5E+2`), as
# `x * 2.00` does.
def product_row(a, b):
    a, b = Decimal(a), Decimal(b)
    return ("__V__.a * __V__.b", {"a": a, "b": b}, number(EXACT.multiply(a, b)))


cycle("mul-by-one", [
    product_row("1.5E+30", "1.0"),
    product_row("1.0", "1.5E+30"),
    product_row("1E+30", "1.000"),
    product_row("4.2896279883714918041E+21", "1.0"),
    product_row("1.5E+30", "-1.0"),
    product_row("1.5E+30", "2.00"),
])
# Results over the scale bound.
cycle("overflow-scale", [
    ("__V__.a / 1000", {"a": Decimal("1E-9999999")}, error("ArithmeticFailed")),
    ("__V__.a / 7", {"a": Decimal("1E-9999990")}, error("ArithmeticFailed")),
    ("__V__.a * 0.001", {"a": Decimal("1E-9999999")}, error("ArithmeticFailed")),
])


# Running -------------------------------------------------------------------

def main():
    total = sum(weight for weight, _ in GEN.values())
    cases = []
    for name, (weight, fn) in GEN.items():
        n = FIXED.get(name) or max(1, round(weight * oracle.count / total))
        for index in range(n):
            case = fn()
            case.id = f"{name}-{index:04d}"
            cases.append(case)
    by_header = {}
    for case in cases:
        by_header.setdefault(case.header, []).append(case)
    for header, group in by_header.items():
        results = oracle.batch([(case.expr, case.operands) for case in group], header=header)
        for case, result in zip(group, results):
            passed, got, want = check(case.expect, result)
            detail = f"{case.expr} with __V__ = {show_operands(case.operands)}: gave {got}, expected {want}"
            oracle.report(case.id, case.kind, passed, detail)


def show_operands(operands):
    text = to_json(operands)
    return text if len(text) <= 300 else text[:297] + "..."


main()
