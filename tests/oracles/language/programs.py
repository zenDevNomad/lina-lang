"""Kinds of the language oracle that need a process each: what an uncaught
error gives on the command line, modules and imports, and what `lina check`
and strict mode report (docs/spec/static.md, dynamic.md#dyn.errors.cli,
errors.md#errors.exit).

`KINDS` maps a kind to (weight, generate): `generate(r)` returns a
`Program`, whose `expect` is one of

- ("value", v): `lina run` succeeds and writes the JSON value v;
- ("error", code, exit): the command fails with that code and exit code;
- ("ok", warnings): the command succeeds with exactly these warning codes.
"""

import re

from model import from_json, lit, same, show
from semantics import FAILURES

DIAGNOSTIC = re.compile(r"\b(warning|error)\[(L[A-Z]\d{3})\]")

KINDS = {}


def kind(name, weight):
    def register(fn):
        KINDS[name] = (weight, fn)
        return fn
    return register


class Program:
    def __init__(self, args, files, expect):
        self.args, self.files, self.expect = args, files, expect


def run_script(script, expect, extra=()):
    return Program(["run", "-f", "main.lina", *extra], {"main.lina": script}, expect)


def check(program, run):
    """(passed, what Lina gave)."""
    if run.crashed:
        return False, f"crash: {run.stderr.strip()[:300]}"
    found = DIAGNOSTIC.findall(run.stderr + run.stdout.decode("utf-8", "replace"))
    errors = [code for severity, code in found if severity == "error"]
    warnings = {code for severity, code in found if severity == "warning"}
    if run.ok:
        got = f"exit 0, warnings {sorted(warnings)}"
        if program.expect[0] == "value":
            try:
                value = from_json(run.stdout)
            except ValueError:
                return False, f"unreadable output {run.stdout[:200]!r}"
            return same(value, program.expect[1]), show(value)
        return program.expect == ("ok", warnings), got
    got = f"exit {run.status}, error {errors[0] if errors else None}: {run.message}"
    return program.expect[0] == "error" and program.expect[1:] == ((errors or [None])[0], run.status), got


def describe(expect):
    if expect[0] == "value":
        return show(expect[1])
    if expect[0] == "error":
        return f"exit {expect[2]}, error {expect[1]}"
    return f"exit 0, warnings {sorted(expect[1])}"


# Uncaught errors: dyn.errors.cli, errors.exit ---------------------------------

CODES = {
    "TypeMismatch": "LR001", "WrongArgumentCount": "LR001", "InvalidArgument": "LR001",
    "CoercionFailed": "LR002", "InvalidNumber": "LR002", "InvalidEncoding": "LR002",
    "DivisionByZero": "LR003", "ArithmeticFailed": "LR003", "UnresolvedReference": "LR004",
    "MissingValue": "LR005", "UserFailure": "LR006", "InvalidData": "LR007",
}
HEADER = "%lina 0.1\nimport fail, failIf from lina::Runtime\noutput application/json\n"


@kind("exit-code", 40)
def _exit_code(r):
    # Each runtime error kind belongs to one code (dyn.errors.model); an
    # uncaught one exits with 1, also `LR007` raised by `read` inside the
    # script; writing the output fails with exit 3 and a compile error with 4.
    k = r.random()
    if k < 0.6:
        src, kind_name, _ = r.choice(FAILURES)
        return run_script(HEADER + "---\n" + src.replace("__V__", '"f"') + "\n", ("error", CODES[kind_name], 1))
    if k < 0.7:
        # A call that is not in tail position adds depth: past the limit the
        # run ends with LR010, which `try` does not catch (dyn.limits).
        n = r.randint(20_000, 40_000)
        body = r.choice([f"count({n})", f"try(() -> count({n}))"])
        return run_script(HEADER + "import try from lina::Runtime\n"
                          "var count = (n) -> if (n == 0) 0 else 1 + count(n - 1)\n---\n" + body + "\n",
                          ("error", "LR010", 1))
    if k < 0.8:
        # dyn.eval.functions: a function value cannot be written as JSON.
        body = r.choice(["{f: (x) -> x}", "[1, upper]", "(x) -> x"])
        return run_script(HEADER + "---\n" + body + "\n", ("error", "LR007", 3))
    if k < 0.9:
        body = r.choice(["1 +", "[1, 2", "{a: }", "if (true) 1", "var = 1"])
        return run_script(HEADER + "---\n" + body + "\n", ("error", "LP001", 4))
    # An input the run does not give is LR004 when it is read.
    name = r.choice(["vars", "lookup", "zz"])
    return run_script(HEADER + f"---\n{name}.a\n", ("error", "LR004", 1))


# Modules and imports: static.modules ---------------------------------------------

def module_tree(r):
    """Two module roots and the main script's directory, with values drawn
    for this case."""
    v = {"k1": r.randint(1, 9), "k2": r.randint(10, 99), "k3": r.randint(2, 9), "k4": r.randint(1, 9),
         "l1": r.choice(["U", "u1", "é"]), "l2": r.choice(["V", "v2", "😀"]), "l3": r.choice(["U2", "second"])}
    files = {
        "r1/acme/U.lina": (f"export var f = (x) -> x + {v['k1']}\nexport var label = {lit(v['l1'])}\n"
                           f"var hidden = {v['k2']}\nexport var useHidden = () -> hidden\nexport type T = Number\n"
                           "type Secret = String\n"),
        "r1/acme/V.lina": f"export var label = {lit(v['l2'])}\nexport var g = (x) -> x * {v['k3']}\n",
        "r2/acme/U.lina": f"export var f = (x) -> x - {v['k4']}\nexport var label = {lit(v['l3'])}\n",
        "r2/acme/W.lina": f"export var w = {v['k4']}\n",
        "r1/acme/Ca.lina": "import * from acme::Cb\nexport var a = 1\n",
        "r1/acme/Cb.lina": "import * from acme::Ca\nexport var b = 2\n",
        "r1/acme/Bad.lina": "export var bad = (x) -> x +\n",
        "r1/acme/In.lina": "export var usesInput = () -> payload\n",
        "m/util.lina": f"export var twice = (n) -> n * 2\nexport var label = {lit(v['l1'] + 'u')}\n",
        "m/sub/deep.lina": "import u from \"../util.lina\"\nexport var four = u.twice(2)\n",
        "outside.lina": "export var x = 1\n",
    }
    return v, files


def module_case(r, v):
    """(main script after the header, path roots, expected)."""
    x = r.randint(-5, 20)
    k1, k2, k3, k4 = v["k1"], v["k2"], v["k3"], v["k4"]
    l1, l2, l3 = v["l1"], v["l2"], v["l3"]
    forms = [
        # static.modules.forms
        (f"import acme::U\n---\n[U.f({x}), U::f({x}), U.label]", ["r1"], ("value", [x + k1, x + k1, l1])),
        (f"import acme::U as A\n---\n[A::f({x}), A.label]", ["r1"], ("value", [x + k1, l1])),
        (f"import * from acme::U\n---\n[f({x}), label, U::label]", ["r1"], ("value", [x + k1, l1, l1])),
        (f"import f, label as l from acme::U\n---\n[f({x}), l]", ["r1"], ("value", [x + k1, l1])),
        (f"import {{ f, label as l }} from acme::U\n---\n[f({x}), l]", ["r1"], ("value", [x + k1, l1])),
        (f"---\n[acme::U::f({x}), acme::V::g({x})]", ["r1"], ("value", [x + k1, x * k3])),
        ("import acme::U\n---\n1 is U::T", ["r1"], ("value", True)),
        # The first import of a name wins; a local declaration wins over it.
        ("import * from acme::U\nimport * from acme::V\n---\nlabel", ["r1"], ("value", l1)),
        ("import * from acme::V\nimport * from acme::U\n---\nlabel", ["r1"], ("value", l2)),
        ("import * from acme::U\nvar label = \"own\"\n---\nlabel", ["r1"], ("value", "own")),
        # An import in a `do` block wins over the imports outside it.
        ("import * from acme::U\n---\ndo { import * from acme::V\n--- label }", ["r1"], ("value", l2)),
        # An exported function uses the module's private declarations.
        ("import acme::U\n---\nU.useHidden()", ["r1"], ("value", k2)),
        # static.modules.paths: roots in order, the first file wins.
        (f"import acme::U\n---\n[U.f({x}), U.label]", ["r1", "r2"], ("value", [x + k1, l1])),
        (f"import acme::U\n---\n[U.f({x}), U.label]", ["r2", "r1"], ("value", [x - k4, l3])),
        ("import acme::W\n---\nW.w", ["r1", "r2"], ("value", k4)),
        # Quoted paths are relative to the importing file.
        ("import util from \"./util.lina\"\n---\n[util.twice(3), util::label]", ["r1"], ("value", [6, l1 + "u"])),
        ("import { twice as t } from \"./util.lina\"\n---\nt(5)", ["r1"], ("value", 10)),
        ("import * from \"./sub/deep.lina\"\n---\nfour", ["r1"], ("value", 4)),
        # static.modules.errors and the LC014 rule of static.modules.forms
        ("import hidden from acme::U\n---\nhidden", ["r1"], ("error", "LC014", 4)),
        ("import nope from acme::U\n---\nnope", ["r1"], ("error", "LC014", 4)),
        ("import acme::U\n---\nU.hidden", ["r1"], ("error", "LC014", 4)),
        ("import acme::U\n---\nU::hidden", ["r1"], ("error", "LC014", 4)),
        ("import acme::U\n---\nacme::U::hidden", ["r1"], ("error", "LC014", 4)),
        ("---\nacme::U::nope", ["r1"], ("error", "LC014", 4)),
        ("import acme::U\n---\n1 is U::Secret", ["r1"], ("error", "LC014", 4)),
        ("---\nacme::Nope::f(1)", ["r1"], ("error", "LC003", 4)),
        ("import acme::Nope\n---\n1", ["r1"], ("error", "LC013", 4)),
        ("import x from \"./nope.lina\"\n---\n1", ["r1"], ("error", "LC013", 4)),
        ("import acme::W\n---\nW.w", ["r1"], ("error", "LC013", 4)),
        ("import * from acme::Ca\n---\na", ["r1"], ("error", "LC010", 4)),
        ("import * from acme::Bad\n---\n1", ["r1"], ("error", "LC011", 4)),
        ("import x from \"../outside.lina\"\n---\nx.x", ["r1"], ("error", "LC011", 4)),
        ("import * from acme::In\n---\nusesInput()", ["r1"], ("error", "LC003", 4)),
    ]
    return r.choice(forms)


@kind("modules", 60)
def _modules(r):
    v, files = module_tree(r)
    body, roots, want = module_case(r, v)
    files["m/main.lina"] = "%lina 0.1\noutput application/json\n" + body + "\n"
    if want[0] == "error" and r.random() < 0.4:
        # `lina check` reports the same compile errors.
        args = ["check", "--path", ":".join(roots), "m/main.lina"]
    else:
        args = ["run", "-f", "m/main.lina", "--path", ":".join(roots)]
    return Program(args, files, want)


# The checker and gating: static.check, static.gating ---------------------------

CHECKER = {"LC017", "LC018", "LC019"}   # the codes strict mode makes errors
NAMES = ["n", "total", "qty", "v"]


def rand_other_literal(r, t):
    """A literal that is not of type `t`."""
    pool = {"Number": ['"a"', "true", "[1]", "{}"], "String": ["1", "true", "null", "[]"],
            "Boolean": ["1", '"true"', "null"]}
    return r.choice(pool[t])


def rand_literal(r, t):
    return {"Number": str(r.randint(-9, 99)), "String": lit(r.choice(["", "a", "é😀"])),
            "Boolean": r.choice(["true", "false"])}[t]


def checker_case(r):
    """(script, what `lina check` gives)."""
    name = r.choice(NAMES)
    t = r.choice(["Number", "String", "Boolean"])
    n = r.randint(0, 9)
    form = r.randrange(19)
    if form == 0:
        # static.gating.lina: a doubtful operation on literals is a warning.
        return f'---\n{lit(r.choice(["a", "3", ""]))} {r.choice(["*", "-", "/", "+"])} {n}', ("ok", {"LC017"})
    if form == 1:
        return f"---\nif ({r.choice([str(n), lit('true')])}) 1 else 2", ("ok", {"LC017"})
    if form == 2:
        return f'---\n{lit(str(n))} {r.choice([">", "<", ">=", "<="])} {n}', ("ok", {"LC017"})
    if form == 3:
        return f"---\n-{r.choice([lit(str(n)), 'true'])}", ("ok", {"LC017"})
    if form == 4:
        # static.check.declared: a declared type is checked exactly.
        return f"var {name}: {t} = {rand_other_literal(r, t)}\n---\n{name}", ("error", "LC017", 4)
    if form == 5:
        return f"var {name}: {t} = {rand_literal(r, t)}\n---\n{name}", ("ok", set())
    if form == 6:
        # static.check.narrowing: a guard removes Null from `m`.
        fn = r.choice(["max", "min"])
        guarded = r.choice(["if (m != null) f(m) else 0", "if (m == null) 0 else f(m)",
                            "match (m) { null -> 0, k -> f(k) }", "if (m is Number) f(m) else 0",
                            "if (m != null && m > 0) f(m) else 0",
                            "if (!(m == null)) f(m) else 0"])
        unguarded = r.choice(["f(m)", "if (m == null) f(m) else 0", "if (m is String) 0 else f(m)"])
        ok = r.random() < 0.5
        return (f"var f = (x: Number) -> x + 1\nvar m = {fn}([{n}, 2])\n---\n{guarded if ok else unguarded}",
                ("ok", set()) if ok else ("error", "LC017", 4))
    if form == 7:
        # static.check.calls: arity.
        k = r.choice([0, 1, 2, 3])
        args = ", ".join(str(i) for i in range(k))
        return f"var g = (a, b = 1) -> a\n---\ng({args})", ("ok", set()) if k in (1, 2) else ("error", "LC018", 4)
    if form == 8:
        k = r.choice([0, 1, 2])
        args = ", ".join(lit("a") for _ in range(k))
        return f"---\nupper({args})", ("ok", set()) if k == 1 else ("error", "LC018", 4)
    if form == 9:
        # static.check.selectors: an undeclared field of an open object type
        # stays a warning in typed code.
        field = r.choice(["id", "name", "total"])
        return (f"input payload: {{ id: Number }}\n---\npayload.{field}",
                ("ok", set()) if field == "id" else ("ok", {"LC019"}))
    if form == 10:
        return f"input payload: {t}\n---\npayload.{name}", ("error", "LC019", 4)
    if form == 11:
        # static.gating.lina: LC023 is always a warning.
        cases = r.choice([['"open" -> 1'], ['"open" -> 1', '"closed" -> 2'], ['"open" -> 1', "_ -> 2"]])
        want = ("ok", {"LC023"}) if len(cases) == 1 else ("ok", set())
        return f'input payload: "open" | "closed"\n---\nmatch (payload) {{ {", ".join(cases)} }}', want
    if form == 12:
        # static.check.compile: @TailRec.
        tail = r.random() < 0.5
        body = "if (n == 0) acc else f(n - 1, acc + 1)" if tail else "if (n == 0) 0 else 1 + f(n - 1, acc)"
        return f"@TailRec()\nvar f = (n, acc) -> {body}\n---\nf(3, 0)", ("ok", set()) if tail else ("error", "LC016", 4)
    if form == 13:
        return f"---\n[1, 2] {r.choice(['map', 'filter', 'orderBy'])} {r.choice(['5', lit('x'), '[1]'])}", \
            ("error", "LC024", 4)
    if form == 14:
        return f"---\n{r.choice(['null..x', '1..x', 'null[?($ > 1)]', '[1][null]'])}", ("error", "LC015", 4)
    if form == 15:
        # static.modules.names: declaring a var twice is LC001 unless every
        # declaration is an untyped lambda (overloads).
        overload = r.random() < 0.5
        decls = (f"var {name} = (x: Number) -> 1\nvar {name} = (x: String) -> 2" if overload
                 else f"var {name} = {n}\nvar {name} = {n + 1}")
        return f"{decls}\n---\n1", ("ok", set()) if overload else ("error", "LC001", 4)
    if form == 16:
        # static.levels; a quoted level is deprecated, a warning outside the
        # checker (static.levels.deprecation).
        level = r.choice(["0.1", "0.2", "1.0", "0.0", "latest", '"0.1"'])
        want = {"0.1": ("ok", set()), '"0.1"': ("ok", {"LC022"})}.get(level, ("error", "LC021", 4))
        return f"%lina {level}\n---\n1", want
    if form == 17:
        word = r.choice(["a", "b", "c"])
        return f'var f = (x: "a" | "b") -> x\n---\nf({lit(word)})', ("ok", set()) if word != "c" else ("error", "LC017", 4)
    guarded = r.random() < 0.5
    body = "if (payload.a != null) payload.a + 1 else 0" if guarded else "payload.a + 1"
    return f"input payload: {{ a?: Number }}\n---\n{body}", ("ok", set()) if guarded else ("error", "LC017", 4)


@kind("check", 50)
def _check(r):
    script, want = checker_case(r)
    return Program(["check", "main.lina"], {"main.lina": script + "\n"}, want)


@kind("strict", 30)
def _strict(r):
    # static.gating.strict: strict mode turns every warning of the checker
    # into an error; LC023 stays a warning (static.gating.lina) and so do the
    # warnings outside the checker (LC022).
    script, want = checker_case(r)
    if want[0] == "ok" and want[1] & CHECKER:
        want = ("error", sorted(want[1] & CHECKER)[0], 4)
    return Program(["analyze", "main.lina", "--strict"], {"main.lina": script + "\n"}, want)
