"""Random programs over scopes, closures and evaluation order, with a Python
interpreter of their meaning (docs/spec/dynamic.md#dyn.eval).

A program is a tree of nodes, each a tuple whose first item names it. `src`
writes it as one Lina expression, on one line, and `run` evaluates it as
dyn.eval defines:

- dyn.eval.order: operands, arguments, array items and object members are
  evaluated left to right, all of them, before the operation; an argument
  the function never uses, a `do` variable the body never reads and an
  object member that is not selected still fail;
- dyn.eval.laziness: `&&`, `||`, `if`, `default` and the fallback of
  `orElse` evaluate their other operand only when needed, and so does a
  conditional array item;
- dyn.eval.scoping: a `do` block's declarations are visible in the rest of
  the block and its body, an inner declaration shadows an outer one, a
  parameter default sees the parameters before it and otherwise the names
  outside the function;
- dyn.eval.functions: a lambda captures the variables it refers to when it
  is created, and the functions of one block may call each other.

Values are Python ints, bools, None and lists, and `Closure`s.
"""

from model import LinaError

NAMES = ["x", "y", "z", "n"]
FUNCS = ["f", "g", "h"]


class Closure:
    def __init__(self, params, body, env):
        self.params, self.body, self.env = params, body, env


# Failures: each node gives one runtime error kind (dyn.errors.model). Which
# of them `default` replaces is dyn.errors.catching: a coercion error, and an
# error caused by a null operand.
BOOMS = {
    "div": ("(1 / 0)", "DivisionByZero"),
    "fail": ('fail("boom")', "UserFailure"),
    "bang": ("{a: 1}.zz!", "MissingValue"),
    "number": ('("x" as Number)', "InvalidNumber"),
    "unbound": ("zzUnbound", "UnresolvedReference"),
    "type": ('("a" + 1)', "TypeMismatch"),
    "null": ("({}.zz + 1)", "TypeMismatch"),
}
DEFAULT_CATCHES = {"number", "null"}
# `as Number` gives a declared type (static.gating.typed), so as an operand
# of `&&`, `||`, `!` or `if` it is a typed LC017 error before the run.
BOOL_BOOMS = [b for b in BOOMS if b != "number"]


class Failure(LinaError):
    def __init__(self, boom):
        super().__init__(BOOMS[boom][1])
        self.boom = boom


def src(node):
    tag = node[0]
    if tag == "num":
        return str(node[1]) if node[1] >= 0 else f"({node[1]})"
    if tag == "bool":
        return "true" if node[1] else "false"
    if tag == "missing":
        return "{}.zz"
    if tag == "var":
        return node[1]
    if tag == "boom":
        return BOOMS[node[1]][0]
    if tag in ("add", "sub", "mul", "lt", "eq", "and", "or"):
        op = {"add": "+", "sub": "-", "mul": "*", "lt": "<", "eq": "==", "and": "&&", "or": "||"}[tag]
        return f"({src(node[1])} {op} {src(node[2])})"
    if tag == "not":
        return f"!({src(node[1])})"
    if tag == "if":
        return f"(if ({src(node[1])}) {src(node[2])} else {src(node[3])})"
    if tag == "default":
        return f"({src(node[1])} default {src(node[2])})"
    if tag == "orelse":
        return f"(try(() -> {src(node[1])}) orElse (() -> {src(node[2])}))"
    if tag == "do":
        decls = " ".join(f"var {name} = {src(value)}" for name, value in node[1])
        return f"do {{ {decls} --- {src(node[2])} }}"
    if tag == "lam":
        params = ", ".join(p if d is None else f"{p} = {src(d)}" for p, d in node[1])
        return f"(({params}) -> ({src(node[2])}))"
    if tag == "call":
        return f"{node[1]}({', '.join(src(a) for a in node[2])})"
    if tag == "arr":
        items = ", ".join(src(e) if c is None else f"({src(e)}) if {src(c)}" for e, c in node[1])
        return f"[{items}]"
    if tag == "pick":
        members = ", ".join(f"{k}: {src(e)}" for k, e in node[1])
        return f"{{{members}}}.{node[2]}"
    raise ValueError(tag)


def run(node, env):
    tag = node[0]
    if tag in ("num", "bool"):
        return node[1]
    if tag == "missing":
        return None
    if tag == "var":
        return env[node[1]]
    if tag == "boom":
        raise Failure(node[1])
    if tag in ("add", "sub", "mul"):
        a, b = run(node[1], env), run(node[2], env)
        return {"add": a + b, "sub": a - b, "mul": a * b}[tag]
    if tag == "lt":
        return run(node[1], env) < run(node[2], env)
    if tag == "eq":
        return run(node[1], env) == run(node[2], env)
    if tag == "and":
        return run(node[1], env) and run(node[2], env)
    if tag == "or":
        return run(node[1], env) or run(node[2], env)
    if tag == "not":
        return not run(node[1], env)
    if tag == "if":
        return run(node[2], env) if run(node[1], env) else run(node[3], env)
    if tag == "default":
        try:
            left = run(node[1], env)
        except Failure as e:
            if e.boom not in DEFAULT_CATCHES:
                raise
            left = None
        return run(node[2], env) if left is None else left
    if tag == "orelse":
        try:
            return run(node[1], env)
        except Failure:
            return run(node[2], env)
    if tag == "do":
        # Every declaration sees the ones before it; the functions of one
        # block also see each other, the later ones too.
        inner, closures = dict(env), []
        for name, value in node[1]:
            inner[name] = run(value, inner)
            if value[0] == "lam":
                closures.append(inner[name])
        functions = {name: inner[name] for name, value in node[1] if value[0] == "lam"}
        for closure in closures:
            closure.env.update(functions)
        return run(node[2], inner)
    if tag == "lam":
        return Closure(node[1], node[2], dict(env))
    if tag == "call":
        fn = env[node[1]]
        args = [run(a, env) for a in node[2]]
        scope = dict(fn.env)
        for i, (p, default) in enumerate(fn.params):
            scope[p] = args[i] if i < len(args) else run(default, scope)
        return run(fn.body, scope)
    if tag == "arr":
        out = []
        for e, c in node[1]:
            if c is None or run(c, env):
                out.append(run(e, env))
        return out
    if tag == "pick":
        values = {k: run(e, env) for k, e in node[1]}
        return values[node[2]]
    raise ValueError(tag)


class Gen:
    """Generates well-typed programs: ints, bools and functions of known
    arity, with failures placed where the meaning decides whether they are
    reached."""

    def __init__(self, rng):
        self.r = rng

    def int_expr(self, env, depth):
        r = self.r
        ints = [n for n, t in env.items() if t == "int"]
        funcs = [n for n, t in env.items() if isinstance(t, tuple)]
        k = r.random()
        if depth <= 0 or k < 0.18:
            if ints and r.random() < 0.7:
                return ("var", r.choice(ints))
            return ("num", r.randint(-5, 20))
        if k < 0.24:
            return ("boom", r.choice(list(BOOMS)))
        if k < 0.38:
            op = r.choice(["add", "sub", "mul"])
            return (op, self.int_expr(env, depth - 1), self.int_expr(env, depth - 1))
        if k < 0.50:
            return ("if", self.bool_expr(env, depth - 1), self.int_expr(env, depth - 1), self.int_expr(env, depth - 1))
        if k < 0.66:
            return self.do_block(env, depth - 1)
        if k < 0.76 and funcs:
            name = r.choice(funcs)
            required, total = env[name]
            n = r.randint(required, total)
            return ("call", name, [self.int_expr(env, depth - 1) for _ in range(n)])
        if k < 0.84:
            left = ("missing",) if r.random() < 0.4 else self.int_expr(env, depth - 1)
            return ("default", left, self.int_expr(env, depth - 1))
        if k < 0.90:
            return ("orelse", self.int_expr(env, depth - 1), self.int_expr(env, depth - 1))
        if k < 0.95:
            members = [(key, self.int_expr(env, depth - 1)) for key in r.sample(["a", "b", "c"], r.randint(1, 3))]
            return ("pick", members, r.choice(members)[0])
        return ("num", r.randint(0, 9))

    def bool_expr(self, env, depth):
        r = self.r
        k = r.random()
        if depth <= 0 or k < 0.2:
            return ("bool", r.random() < 0.5)
        if k < 0.5:
            return (r.choice(["lt", "eq"]), self.int_expr(env, depth - 1), self.int_expr(env, depth - 1))
        if k < 0.85:
            # The right operand is often a failure: whether it runs is the
            # point (dyn.eval.laziness).
            right = ("boom", r.choice(BOOL_BOOMS)) if r.random() < 0.4 else self.bool_expr(env, depth - 1)
            return (r.choice(["and", "or"]), self.bool_expr(env, depth - 1), right)
        if k < 0.93:
            return ("not", self.bool_expr(env, depth - 1))
        return ("boom", r.choice(BOOL_BOOMS))

    def lambda_expr(self, env, depth):
        r = self.r
        names = r.sample(NAMES, r.randint(0, 3))
        params, scope = [], dict(env)
        required = None
        for i, p in enumerate(names):
            default = None
            # Defaults only on trailing parameters; a default sees the
            # parameters before it and the names outside (dyn.eval.scoping).
            if (required is not None or r.random() < 0.35) and i > 0:
                required = i if required is None else required
                default = self.int_expr(scope, 1)
            params.append((p, default))
            scope[p] = "int"
        if required is None:
            required = len(params)
        return ("lam", params, self.int_expr(scope, depth - 1)), (required, len(params))

    def do_block(self, env, depth):
        r = self.r
        decls, inner = [], dict(env)
        used = set()
        for _ in range(r.randint(1, 3)):
            if r.random() < 0.35:
                # A block's functions are visible in the whole block, so a
                # function never shadows one outside, which a declaration
                # before it may have called.
                name = r.choice([f for f in FUNCS if f not in used and f not in env] or [None])
                if name is None:
                    continue
                lam, arity = self.lambda_expr(inner, depth)
                decls.append((name, lam))
                inner[name] = arity
            else:
                name = r.choice([n for n in NAMES if n not in used] or [None])
                if name is None:
                    continue
                decls.append((name, self.int_expr(inner, depth - 1)))
                inner[name] = "int"
            used.add(name)
        body = self.int_expr(inner, depth)
        return ("do", decls, body) if decls else body


def expected(node):
    """("value", v) or ("error", {kind})."""
    try:
        return ("value", run(node, {}))
    except LinaError as e:
        return ("error", e.kinds)
