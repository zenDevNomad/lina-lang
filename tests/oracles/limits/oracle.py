"""The limits oracle: every run stays inside its documented resource limits.

A host runs Lina scripts it does not trust on inputs it does not trust, and
relies on every run ending, in bounded time and memory, with the documented
error (docs/spec/dynamic.md 4.10, docs/spec/formats.md 5.1.8, docs/hosts.md).
Each case runs one attack, a script or an input built to exceed one limit,
with that limit set low, and checks that:

1. it ends in bounded time: within the deadline plus SLACK for `--timeout`,
   within QUICK when a step, depth, size or reader limit should stop it;
2. it ends with exit code 1 and the documented error code and message, not
   a crash, a panic, a signal or another code;
3. its peak resident memory stays under MEMORY. The specification promises
   no memory bound, so MEMORY is a generous 512 MiB; every attack keeps its
   limits so low that a run inside them needs a few tens of MiB.

A control case runs the same script with the limit high enough, or with the
attack scaled down, and checks that it succeeds, so the limit is what stopped
the attack.

Every run is a single Lina process under `nice -n 15`, watched every 20 ms:
a run that exceeds KILL_MEMORY or HARD_TIMEOUT is killed and fails its case.
Peak memory comes from the run's own rusage (os.wait4), not from a sample.

`--count` is the number of attacks per kind (default 2).
"""

import ctypes
import io
import os
import re
import signal
import subprocess
import sys
import threading
import time
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common import ANSI, ENV, ERROR_LINE, Oracle  # noqa: E402

MiB = 1024 * 1024
# The time a run may take past its deadline: the deadline is checked every
# 4,096 steps (dynamic.md 4.10), plus process start and exit on a busy machine.
SLACK = 0.75
# A step, depth, size or reader limit set low stops a run in milliseconds.
QUICK = 2.0
# No memory bound is documented; 512 MiB is generous for limits this low.
MEMORY = 512 * MiB
KILL_MEMORY = 1024 * MiB
HARD_TIMEOUT = 15.0
HEAD = 64 * 1024

HEADER = "%lina 0.1\n"
# docs/error-codes.md: `lina run` exits with 1 for a runtime error, 3 for a
# malformed input or output (LR007).
EXIT = {"LR003": (1,), "LR007": (1, 3), "LR010": (1,), "LR011": (1,), "LR012": (1,)}

oracle = Oracle(default_count=2, description=__doc__)
rnd = oracle.random


# Measuring ---------------------------------------------------------------------


class _RusageInfo(ctypes.Structure):
    # struct rusage_info_v0 of <sys/resource.h> on macOS
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in ("user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups", "pageins",
                     "wired_size", "resident_size", "phys_footprint", "proc_start_abstime", "proc_exit_abstime")
    ]


_libproc = None
if sys.platform == "darwin":
    try:
        _libproc = ctypes.CDLL("/usr/lib/libproc.dylib")
    except OSError:
        _libproc = None


def resident(pid):
    """The current resident memory of a process in bytes, or 0 if unknown."""
    if _libproc is not None:
        info = _RusageInfo()
        if _libproc.proc_pid_rusage(pid, 0, ctypes.byref(info)) == 0:
            return max(info.resident_size, info.phys_footprint)
        return 0
    try:
        with open(f"/proc/{pid}/statm") as statm:
            return int(statm.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")
    except (OSError, ValueError, IndexError):
        return 0


def max_rss(usage):
    # ru_maxrss is in bytes on macOS and in KiB on Linux.
    return usage.ru_maxrss if sys.platform == "darwin" else usage.ru_maxrss * 1024


class Outcome:
    def __init__(self):
        self.status = None   # exit code; negative for a signal
        self.elapsed = 0.0
        self.peak = 0        # bytes
        self.killed = None   # why the harness killed it
        self.stdout = b""    # the first HEAD bytes
        self.stdout_size = 0
        self.stderr = ""
        self.code = None
        self.message = ""

    def summary(self):
        text = f"exit {self.status}, {self.elapsed:.2f} s, peak {self.peak / MiB:.0f} MiB"
        if self.killed:
            text += f", killed: {self.killed}"
        if self.code:
            text += f", error[{self.code}]: {self.message[:160]}"
        elif self.status not in (0, None):
            text += f", stderr {self.stderr.strip()[:200]!r}"
        if self.status == 0:
            text += f", {self.stdout_size} bytes out {self.stdout[:60]!r}"
        return text


def _drain(stream, keep, sink):
    total = 0
    while True:
        chunk = stream.read(65536)
        if not chunk:
            break
        total += len(chunk)
        if len(sink) < keep:
            sink.extend(chunk[:keep - len(sink)])
    sink.total = total


class _Sink(bytearray):
    total = 0


_runs = 0


def execute(script, inputs=(), flags=(), hard_timeout=HARD_TIMEOUT):
    """Runs one script alone, watched, and measures it."""
    global _runs
    _runs += 1
    work = oracle.scratch / f"run-{_runs}"
    work.mkdir()
    (work / "script.lina").write_text(script, encoding="utf-8")
    command = ["nice", "-n", "15", oracle.lina, "run", "-f", "script.lina", *flags]
    for name, file_name, content in inputs:
        (work / file_name).write_bytes(content.encode("utf-8") if isinstance(content, str) else content)
        command += ["-i", f"{name}={file_name}"]
    out = Outcome()
    start = time.monotonic()
    child = subprocess.Popen(command, cwd=work, env=ENV, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    stdout, stderr = _Sink(), _Sink()
    readers = [threading.Thread(target=_drain, args=(child.stdout, HEAD, stdout)),
               threading.Thread(target=_drain, args=(child.stderr, HEAD, stderr))]
    for reader in readers:
        reader.start()
    usage = None
    while True:
        pid, status, usage = os.wait4(child.pid, os.WNOHANG)
        if pid:
            break
        elapsed = time.monotonic() - start
        memory = resident(child.pid)
        if memory > KILL_MEMORY:
            out.killed = f"resident memory {memory / MiB:.0f} MiB after {elapsed:.2f} s"
        elif elapsed > hard_timeout:
            out.killed = f"still running after {hard_timeout:.0f} s"
        if out.killed:
            child.send_signal(signal.SIGKILL)
            _, status, usage = os.wait4(child.pid, 0)
            break
        time.sleep(0.02)
    out.elapsed = time.monotonic() - start
    child.returncode = os.waitstatus_to_exitcode(status)
    for reader in readers:
        reader.join()
    child.stdout.close()
    child.stderr.close()
    out.status = child.returncode
    out.peak = max_rss(usage)
    out.stdout = bytes(stdout)
    out.stdout_size = stdout.total
    out.stderr = bytes(stderr).decode("utf-8", "replace")
    for line in ANSI.sub("", out.stderr).splitlines():
        match = ERROR_LINE.match(line.strip())
        if match:
            out.code, out.message = match["code"], match["message"]
            break
    for path in work.iterdir():
        path.unlink()
    work.rmdir()
    return out


# Cases ------------------------------------------------------------------------


class Attack:
    """One script and inputs that exceed a limit, with what must happen.

    `code` and `message` (a regex) are the documented error; `deadline` is
    the `--timeout` in seconds when the deadline must stop the run, None when
    another limit must stop it within QUICK. `control` is a list of
    (script, inputs, flags, expected stdout or None) that must succeed.
    `max_output` bounds the bytes written before the error. `alternative`
    is another (code, message) that may stop the run first, as the string
    size limit may stop a writer before the deadline does.
    """

    def __init__(self, kind, what, script, inputs=(), flags=(), code="LR010", message="",
                 deadline=None, control=(), max_output=None, memory=MEMORY, alternative=None):
        self.kind = kind
        self.what = what
        self.script = script
        self.inputs = inputs
        self.flags = list(flags)
        self.code = code
        self.message = message
        self.alternative = alternative
        self.deadline = deadline
        self.control = control
        self.max_output = max_output
        self.memory = memory


def hard_timeout(attack):
    # A run its deadline did not stop is killed soon after, to keep the area short.
    return attack.deadline + SLACK + 3 if attack.deadline is not None else HARD_TIMEOUT


def check_attack(attack, out):
    problems = []
    if out.killed:
        problems.append(f"the harness killed it ({out.killed})")
    elif out.status is None or out.status < 0 or "panicked" in out.stderr:
        problems.append("it crashed")
    elif out.status not in EXIT[attack.code]:
        problems.append(f"exit code {out.status}, expected {' or '.join(map(str, EXIT[attack.code]))}")
    if not out.killed:
        expected = [(attack.code, attack.message)] + ([attack.alternative] if attack.alternative else [])
        if all(out.code != code for code, _ in expected):
            problems.append(f"error code {out.code}, expected {' or '.join(code for code, _ in expected)}")
        elif not any(out.code == code and (not message or re.search(message, out.message))
                     for code, message in expected):
            problems.append(f"message {out.message!r} does not match "
                            + " or ".join(repr(message) for code, message in expected if code == out.code))
    bound = attack.deadline + SLACK if attack.deadline is not None else QUICK
    if out.elapsed > bound:
        problems.append(f"took {out.elapsed:.2f} s, bound {bound:.2f} s")
    if attack.deadline is not None and attack.code == "LR011" and out.code == "LR011" and out.elapsed < attack.deadline * 0.9:
        problems.append(f"the deadline of {attack.deadline} s fired after {out.elapsed:.2f} s")
    if out.peak > attack.memory:
        problems.append(f"peak memory {out.peak / MiB:.0f} MiB, bound {attack.memory / MiB:.0f} MiB")
    if attack.max_output is not None and out.stdout_size > attack.max_output:
        problems.append(f"wrote {out.stdout_size} bytes, limit {attack.max_output}")
    return problems


def check_control(out, expected):
    problems = []
    if out.killed:
        problems.append(f"the harness killed it ({out.killed})")
    elif out.status != 0:
        problems.append(f"failed: exit {out.status}")
    elif expected is not None and out.stdout.strip() != expected.encode("utf-8"):
        problems.append(f"gave {out.stdout[:80]!r}, expected {expected[:80]!r}")
    if out.peak > MEMORY:
        problems.append(f"peak memory {out.peak / MiB:.0f} MiB, bound {MEMORY / MiB:.0f} MiB")
    return problems


def shorten(text, size=240):
    text = text.replace("\n", "⏎")
    return text if len(text) <= size else text[:size - 3] + "..."


def describe(script, inputs, flags):
    files = ", ".join(f"{name}={file_name} ({len(content)} bytes: {shorten(content[:60] if isinstance(content, str) else repr(content[:40]), 70)})"
                      for name, file_name, content in inputs)
    return f"lina run {' '.join(flags)} {shorten(script)!r}" + (f" -i {files}" if files else "")


def run_attack(case_id, attack):
    out = execute(attack.script, attack.inputs, attack.flags, hard_timeout(attack))
    problems = check_attack(attack, out)
    oracle.report(case_id, attack.kind, not problems,
                  f"{attack.what}: {describe(attack.script, attack.inputs, attack.flags)} -> {out.summary()}"
                  + (f"; {'; '.join(problems)}" if problems else ""))
    for number, (script, inputs, flags, expected) in enumerate(attack.control):
        out = execute(script, inputs, flags)
        problems = check_control(out, expected)
        oracle.report(f"{case_id}-control{number + 1 if len(attack.control) > 1 else ''}", attack.kind, not problems,
                      f"control of {attack.what}: {describe(script, inputs, flags)} -> {out.summary()}"
                      + (f"; {'; '.join(problems)}" if problems else ""))


def script(body, header=""):
    return HEADER + (header.rstrip("\n") + "\n" if header else "") + "---\n" + body + "\n"


def timeout_flag(seconds):
    return f"--timeout={int(seconds * 1000)}ms"


DEADLINE_MESSAGE = r"the run exceeded its time limit"


def steps_message(n):
    return rf"the run exceeded its limit of {n} evaluation steps"


def depth_message(n):
    return rf"the call depth exceeded its limit of {n}\b"


def string_message(n):
    return rf"a string would exceed the limit of {n} bytes"


def items_message(n):
    return rf"a collection would exceed the limit of {n} items"


def output_message(n):
    return rf"the output exceeds the limit of {n} bytes"


def whole_output_message(n):
    return rf"the output would exceed the string size limit of {n} bytes"


def nesting_message(n):
    return rf"nested more than {n} levels deep"


# Deadline ---------------------------------------------------------------------
# `--timeout` ends the run with LR011, checked every 4,096 steps (4.10).


def deadline():
    return round(rnd.uniform(1.0, 2.0), 1)


def deadline_attacks():
    def attack(kind, what, body, control_body, expected, header="", output=None, alternative=None):
        seconds = deadline()
        flags = [timeout_flag(seconds)]
        head = header + (f"\noutput {output}" if output else "")
        return Attack(kind, what, script(body, head), flags=flags, code="LR011", message=DEADLINE_MESSAGE,
                      deadline=seconds, control=[(script(control_body, head), (), flags, expected)],
                      alternative=alternative)

    n = rnd.randint(3, 9)
    # The control: the same function, stopped by its own condition.
    yield attack("deadline-tail-recursion", "an endless self tail call",
                 "f(1)", "f(-5)", "-5", header=f"var f = (n) -> if (n < 0) n else f(n + {n})")
    fib = rnd.randint(36, 60)
    yield attack("deadline-exponential-recursion", f"naive fib({fib})",
                 f"fib({fib})", "fib(15)", "610",
                 header="var fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)")
    big = rnd.choice(["1000000000000", "1e12", "(10 pow 15)"])
    yield attack("deadline-reduce", f"reduce over 1 to {big}",
                 f"(1 to {big}) reduce (x, acc = 0) -> acc + x mod 7",
                 "(1 to 1000) reduce (x, acc = 0) -> acc + x", "500500")
    inner = rnd.randint(50000, 200000)
    expected = sum(sum(2 * x for x in range(1, 11) if x % 3 == i % 3) for i in range(1, 11))
    yield attack("deadline-map-chain", f"nested map, filter and reduce chains, {inner} squared items",
                 f"(1 to {inner}) map ((i) -> (1 to {inner}) filter (($ mod 3) == (i mod 3)) map ($ * 2) reduce (x, acc = 0) -> acc + x) then sum($)",
                 "(1 to 10) map ((i) -> (1 to 10) filter (($ mod 3) == (i mod 3)) map ($ * 2) reduce (x, acc = 0) -> acc + x) then sum($)",
                 str(expected))
    length = rnd.randint(24, 32)
    pattern = rnd.choice([r"/(?=a)(a|aa)*b/", r"/(a|aa)*(?=b)b/", r"/(?=a)(a+)+b/"])
    yield attack("deadline-regex-backtracking", f"{pattern} tried again and again on {length} a's",
                 f'(1 to 1000000000) reduce (i, acc = 0) -> acc + (if (try(() -> "{"a" * length}!" matches {pattern}).success) 1 else 0)',
                 f'(1 to 3) reduce (i, acc = 0) -> acc + (if (try(() -> "aab" matches {pattern}).success) 1 else 0)',
                 "3", header='import { try } from "lina::Runtime"')
    piece = rnd.choice(["x", "abc", "0123456789"])
    yield attack("deadline-string-building", f"appending {piece!r} a billion times",
                 f'sizeOf((1 to 1000000000) reduce (i, acc = "") -> if (sizeOf(acc) > 100000) "" else acc ++ "{piece}")',
                 f'sizeOf((1 to 1000) reduce (i, acc = "") -> acc ++ "{piece}")', str(1000 * len(piece)))
    yield attack("deadline-match", "an endless self tail call through match",
                 "f(0)", "f(-1000)", '"done"',
                 header='var f = (n) -> match (n) { 0 -> f(1), x if x > 0 -> f(x + 1), x if x < -1 -> f(x + 1), _ -> "done" }')
    wait = rnd.randint(30, 600) * 1000
    yield attack("deadline-wait", f"Runtime::wait for {wait} ms",
                 f"wait(1, {wait})", "wait(1, 10)", "1", header='import { wait } from "lina::Runtime"')
    # The writer streams an exponentially large output from shared parts: the
    # deadline must stop it (its output is unlimited by default). A writer
    # that builds the whole document first is also bounded by the string size
    # limit, 256 MiB by default, which may stop it first (4.10).
    for kind, mimes in (("deadline-shared-output", ["application/json"]),
                        ("deadline-shared-output-buffered", ["application/xml", "application/yaml", "application/lina"])):
        levels = rnd.randint(40, 60)
        mime = rnd.choice(mimes)
        shape = "{a: acc, b: acc}" if mime == "application/xml" else "[acc, acc]"
        seed_value = '{s: "ab"}' if mime == "application/xml" else '"ab"'
        whole = ("LR010", whole_output_message(256 * MiB)) if kind.endswith("-buffered") else None
        yield attack(kind, f"writing 2^{levels} shared leaves as {mime}",
                     f"{{root: (1 to {levels}) reduce (i, acc = {seed_value}) -> {shape}}}",
                     f"{{root: (1 to 3) reduce (i, acc = {seed_value}) -> {shape}}}", None, output=mime,
                     alternative=whole)
    # `write` builds the same output as a string inside the run, bounded by
    # the string size limit too.
    levels = rnd.randint(30, 50)
    mime = rnd.choice(["application/json", "application/lina", "application/yaml"])
    yield attack("deadline-write-shared", f"write() of 2^{levels} shared leaves as {mime}",
                 f'sizeOf(write((1 to {levels}) reduce (i, acc = "ab") -> [acc, acc], "{mime}"))',
                 f'sizeOf(write((1 to 3) reduce (i, acc = "ab") -> [acc, acc], "{mime}")) > 0', "true",
                 alternative=("LR010", string_message(256 * MiB)))


# Steps --------------------------------------------------------------------------
# `--max-steps`: one step per function call and per item a builtin processes.


def steps_attacks():
    def attack(kind, what, body, control_body, expected, header=""):
        limit = rnd.randint(500, 5000)
        flags = [f"--max-steps={limit}"]
        return Attack(kind, what, script(body, header), flags=flags, message=steps_message(limit),
                      control=[(script(control_body, header), (), [f"--max-steps={limit * 1000}"], expected)])

    n = rnd.randint(10 ** 6, 10 ** 9)
    yield attack("steps-calls", f"{n} tail calls", f"f({n}, 0)", "f(20000, 0)", "20000",
                 header="var f = (n, acc) -> if (n == 0) acc else f(n - 1, acc + 1)")
    n = rnd.randint(10 ** 5, 10 ** 7)
    builtin, control = rnd.choice([
        (f"sum(1 to {n})", ("sum(1 to 10000)", "50005000")),
        (f"(1 to {n}) some ($ < 0)", ("(1 to 10000) some ($ < 0)", "false")),
        (f"sizeOf((1 to {n}) filter ($ < 0))", ("sizeOf((1 to 10000) filter ($ < 0))", "0")),
        (f"(1 to {n}) reduce (x, acc = 0) -> acc + 1", ("(1 to 10000) reduce (x, acc = 0) -> acc + 1", "10000")),
        (f"sizeOf((1 to {n}) map ($ as String) joinBy \",\")", ("sizeOf((1 to 10000) map ($ as String) joinBy \",\")", "48893")),
        (f"max(1 to {n})", ("max(1 to 10000)", "10000")),
    ])
    yield attack("steps-builtin-items", f"a builtin over {n} items", builtin, *control)
    width = rnd.randint(1000, 5000)
    yield attack("steps-builtin-input", f"a builtin over a {width}-item input",
                 "sum(payload)", "sum(payload)", None)


def steps_attack_cases():
    for attack in steps_attacks():
        if attack.kind == "steps-builtin-input":
            width = int(re.search(r"(\d+)-item", attack.what)[1])
            data = "[" + ",".join(["1"] * width) + "]"
            limit = int(attack.flags[0].split("=")[1]) // 10
            attack.flags = [f"--max-steps={limit}"]
            attack.message = steps_message(limit)
            attack.inputs = [("payload", "payload.json", data)]
            control_script = attack.control[0][0]
            attack.control = [(control_script, attack.inputs, [f"--max-steps={width * 10}"], str(width))]
        yield attack


# Depth ------------------------------------------------------------------------
# `--max-depth`: every call that is not a self tail call adds a level.


def depth_attacks():
    limit = rnd.randint(50, 500)
    n = rnd.randint(10 ** 5, 10 ** 8)
    header = "var d = (n) -> if (n == 0) 0 else 1 + d(n - 1)"
    yield Attack("depth-recursion", f"non-tail recursion {n} deep", script(f"d({n})", header),
                 flags=[f"--max-depth={limit}"], message=depth_message(limit),
                 control=[(script(f"d({limit // 2})", header), (), [f"--max-depth={limit}"], str(limit // 2))])
    # The default limit of 10,000 must hold without overflowing the stack.
    yield Attack("depth-default", f"non-tail recursion {n} deep under the default limit",
                 script(f"d({n})", header), message=depth_message(10000),
                 control=[(script("d(9000)", header), (), [], "9000")])
    header = "var even = (n) -> if (n == 0) true else odd(n - 1)\nvar odd = (n) -> if (n == 0) false else even(n - 1)"
    yield Attack("depth-mutual-recursion", f"mutual tail recursion {n} deep",
                 script(f"even({n})", header), flags=[f"--max-depth={limit}"], message=depth_message(limit),
                 control=[(script(f"even({limit // 2 * 2 - 10})", header), (), [f"--max-depth={limit}"], "true")])
    # A recursive function walking nested input data.
    nesting = rnd.randint(limit + 50, 900)
    data = "[" * nesting + "1" + "]" * nesting
    header = "var depth = (v) -> if (v is Array) 1 + depth(v[0]) else 0"
    yield Attack("depth-nested-data", f"recursion over input nested {nesting} deep",
                 script("depth(payload)", header + "\ninput payload application/json"),
                 inputs=[("payload", "payload.json", data)], flags=[f"--max-depth={limit}"], message=depth_message(limit),
                 control=[(script("depth(payload)", header + "\ninput payload application/json"),
                           [("payload", "payload.json", data)], [f"--max-depth={nesting + 10}"], str(nesting))])


# Data built deeper than any reader allows, then handed to builtins that walk
# it. The writers limit nesting to 1000 (formats.md 5.1.8, LR007); the other
# builtins must not overflow the stack. A run that ends with any documented
# error passes; the specification names none for `==`, `flatten` and so on.


def deep_data_attacks():
    # Deep enough to overflow a recursive walk, not so deep that dropping the
    # value does (deep-data-drop).
    levels = rnd.randint(60000, 100000)
    build = f"(1 to {levels}) reduce (i, acc = [1]) -> [acc]"
    for mime in ("application/json", "application/lina", "application/yaml", "application/xml"):
        value = build if mime != "application/xml" else f"(1 to {levels}) reduce (i, acc = 1) -> {{a: acc}}"
        if mime == "application/xml":
            value = "{root: " + value + "}"
        yield Attack(f"deep-data-write-{mime.split('/')[1]}", f"writing data built {levels} levels deep as {mime}",
                     script(value, f"output {mime}"), code="LR007", message=nesting_message(1000),
                     control=[(script(value.replace(str(levels), "100"), f"output {mime}"), (), [], None)])
    for name, body, control_body, expected in [
        ("equality", f"var a = {build}\nvar b = {build}\n---\na == b", "var a = (1 to 100) reduce (i, acc = [1]) -> [acc]\n---\na == a", "true"),
        ("flatten", f"sizeOf(flatten({build}))", "sizeOf(flatten((1 to 100) reduce (i, acc = [1]) -> [acc]))", "1"),
        ("tostring", f"sizeOf(write({build}, \"application/json\"))", "sizeOf(write([[1]], \"application/json\", {indent: false}))", "5"),
        ("distinct", f"sizeOf([{build}, {build}] distinctBy $)", "sizeOf([[1], [1]] distinctBy $)", "1"),
    ]:
        def full(text):
            return HEADER + (text if "---" in text else "---\n" + text) + "\n"
        yield Attack(f"deep-data-{name}", f"{name} of data built {levels} levels deep", full(body),
                     code=None, control=[(full(control_body), (), [], expected)])
    levels = rnd.randint(150000, 400000)
    yield Attack("deep-data-drop", f"an array built {levels} levels deep, then dropped",
                 HEADER + f"---\nsizeOf((1 to {levels}) reduce (i, acc = [1]) -> [acc])\n", code=None,
                 control=[(HEADER + "---\nsizeOf((1 to 1000) reduce (i, acc = [1]) -> [acc])\n", (), [], "1")])


# String size ------------------------------------------------------------------
# `--max-string-size`: strings in the script and built by builtins (`++`) and
# by interpolation.


def string_attacks():
    def attack(kind, what, body, control_body, expected, header="", output=None):
        limit = rnd.choice([1024, 4096, 65536, 1048576])
        flag = f"--max-string-size={limit}"
        head = header + (f"\noutput {output}" if output else "")
        return Attack(kind, what, script(body, head), flags=[flag], message=string_message(limit),
                      control=[(script(control_body, head), (), [flag], expected)])

    strings = 'import * from lina::core::Strings'
    piece = rnd.choice(["ab", "xyz", "é", "€uro"])
    yield attack("string-concat", "doubling a string with ++",
                 f'(1 to 64) reduce (i, acc = "{piece}") -> acc ++ acc',
                 f'sizeOf((1 to 3) reduce (i, acc = "{piece}") -> acc ++ acc)', str(8 * len(piece)))
    yield attack("string-interpolation", "doubling a string by interpolation",
                 f'(1 to 64) reduce (i, acc = "{piece}") -> "$(acc)$(acc)"',
                 f'sizeOf((1 to 3) reduce (i, acc = "{piece}") -> "$(acc)$(acc)")', str(8 * len(piece)))
    times = rnd.choice(["1000000000", "1e15", "10 pow 30"])
    yield attack("string-repeat", f"Strings::repeat {times} times",
                 f'repeat("{piece}", {times})', f'sizeOf(repeat("{piece}", 3))', str(3 * len(piece)), header=strings)
    function = rnd.choice(["leftPad", "rightPad"])
    yield attack("string-pad", f"Strings::{function} to {times}",
                 f'{function}("a", {times}, "{piece}")', f'sizeOf({function}("a", 4, "x"))', "4", header=strings)
    yield attack("string-join", "joining a growing array",
                 f'(1 to 64) reduce (i, acc = "{piece}") -> [acc, acc] joinBy ""',
                 f'sizeOf((1 to 3) reduce (i, acc = "{piece}") -> [acc, acc] joinBy "")', str(8 * len(piece)))
    # One replace whose result is the square of a string under the limit.
    limit = rnd.choice([65536, 1048576])
    flag = f"--max-string-size={limit}"
    with_ = rnd.choice(["s", "(m) -> s"])
    yield Attack("string-replace", f"replacing every character of a {limit // 2}-byte string with itself",
                 script(f"sizeOf(s replace /./ with {with_})", f'{strings}\nvar s = repeat("ab", {limit // 4})'),
                 flags=[flag], message=string_message(limit),
                 control=[(script(f"sizeOf(s replace /./ with {with_})", f'{strings}\nvar s = repeat("ab", 8)'), (), [flag], "256")])
    levels = rnd.randint(30, 50)
    yield attack("string-write", f"write() of 2^{levels} shared leaves",
                 f'write((1 to {levels}) reduce (i, acc = "ab") -> [acc, acc], "application/json")',
                 f'sizeOf(write((1 to 3) reduce (i, acc = "ab") -> [acc, acc], "application/json", {{indent: false}}))', "53")
    limit = rnd.choice([16, 64, 256])
    literal = "q" * (limit + rnd.randint(1, 50))
    yield Attack("string-literal", f"a {len(literal)}-byte literal in the script",
                 script(f'"{literal}"'), flags=[f"--max-string-size={limit}"], message=string_message(limit),
                 control=[(script(f'"{literal}"'), (), [f"--max-string-size={len(literal)}"], f'"{literal}"')])


# Collection size -----------------------------------------------------------------
# `--max-items`: array and object literals, and arrays and objects built by
# builtins.


def items_attacks():
    def attack(kind, what, body, control_body, expected, header=""):
        limit = rnd.randint(1000, 10000)
        flag = f"--max-items={limit}"
        return Attack(kind, what, script(body, header), flags=[flag], message=items_message(limit),
                      control=[(script(control_body, header), (), [flag], expected)])

    big = rnd.choice(["1000000000000", "1e12", "(10 pow 18)"])
    builtin = rnd.choice(["map ($ + 1)", "map $", "orderBy -$", "flatMap [$]", "zip (1 to 1e15)"])
    yield attack("items-range", f"(1 to {big}) {builtin}", f"sizeOf((1 to {big}) {builtin})",
                 f"sizeOf((1 to 500) {builtin})", "500")
    # Builtins whose result size is not known in advance must check the limit
    # as the result grows, not once it is complete.
    builtin = rnd.choice(["filter ($ > 0)", "distinctBy $", 'groupBy ((x) -> "k$(x)")'])
    yield attack("items-growing", f"(1 to {big}) {builtin}", f"sizeOf((1 to {big}) {builtin})",
                 f"sizeOf((1 to 500) {builtin})", "500")
    yield attack("items-range-array", f"1 to {big} as an array", f"(1 to {big}) as Array<Number> then sizeOf($)",
                 "(1 to 500) as Array<Number> then sizeOf($)", "500")
    n = rnd.randint(1000, 100000)
    yield attack("items-flatmap", f"nested flatMap of {n} by {n}",
                 f"sizeOf((1 to {n}) flatMap ((i) -> (1 to {n}) flatMap ((j) -> [i, j])))",
                 "sizeOf((1 to 20) flatMap ((i) -> (1 to 20) flatMap ((j) -> [i, j])))", "800")
    yield attack("items-concat", "doubling an array with ++",
                 "sizeOf((1 to 64) reduce (i, acc = [1]) -> acc ++ acc)",
                 "sizeOf((1 to 5) reduce (i, acc = [1]) -> acc ++ acc)", "32")
    yield attack("items-object", "growing an object key by key",
                 'sizeOf((1 to 1000000000) reduce (i, acc = {}) -> acc ++ {("k$(i)"): i})',
                 'sizeOf((1 to 100) reduce (i, acc = {}) -> acc ++ {("k$(i)"): i})', "100")
    yield attack("items-split", "splitting a long string into characters",
                 'sizeOf(repeat("ab", 1000000) splitBy "")', 'sizeOf(repeat("ab", 100) splitBy "")', "200",
                 header="import * from lina::core::Strings")
    limit = rnd.randint(10, 100)
    literal = "[" + ", ".join(str(i) for i in range(limit + rnd.randint(1, 50))) + "]"
    yield Attack("items-literal", f"an array literal of {literal.count(',') + 1} items",
                 script(f"sizeOf({literal})"), flags=[f"--max-items={limit}"], message=items_message(limit),
                 control=[(script(f"sizeOf({literal})"), (), [f"--max-items={limit + 100}"], str(literal.count(",") + 1))])


# Output size ---------------------------------------------------------------------
# `--max-output-size`: the bytes the writer produces, as it writes them; a
# streamed output has been written up to the limit when it stops.


def output_attacks():
    for mime in ("application/json", "application/xml", "application/yaml", "application/csv",
                 "application/lina", "text/plain", "application/x-ndjson"):
        limit = rnd.choice([1024, 8192, 65536])
        # 2^levels leaves: past the limit, but an array of rows this long fits in memory.
        levels = rnd.randint(14, 17)
        if mime == "application/xml":
            body = f'{{root: (1 to {levels}) reduce (i, acc = {{s: "ab"}}) -> {{a: acc, b: acc}}}}'
        elif mime in ("application/csv", "application/x-ndjson"):
            body = f"(1 to {levels}) reduce (i, acc = [{{a: 1, b: \"x\"}}]) -> acc ++ acc"
        elif mime == "text/plain":
            body = f'repeat("ab", {limit})'
        else:
            body = f'(1 to {levels}) reduce (i, acc = "ab") -> [acc, acc]'
        header = f"output {mime}" + ("\nimport * from lina::core::Strings" if mime == "text/plain" else "")
        flag = f"--max-output-size={limit}"
        small = body.replace(str(levels), "3") if mime != "text/plain" else 'repeat("ab", 10)'
        # The CSV writer and the shared-tree writers may hold the whole output;
        # the bound on written bytes is the limit itself.
        yield Attack(f"output-{mime.split('/')[1].replace('x-', '')}", f"{'2^' + str(levels) + ' shared parts' if mime != 'text/plain' else 'a long string'} as {mime}",
                     script(body, header), flags=[flag], message=output_message(limit), max_output=limit,
                     control=[(script(small, header), (), [flag], None)])
    # An output far beyond any limit, from a tree of shared parts: the error
    # must still name the output limit that was set.
    limit = rnd.choice([1024, 8192, 65536])
    levels = rnd.randint(40, 64)
    mime = rnd.choice(["application/xml", "application/yaml", "application/lina", "application/json"])
    body = (f'{{root: (1 to {levels}) reduce (i, acc = {{s: "ab"}}) -> {{a: acc, b: acc}}}}' if mime == "application/xml"
            else f'(1 to {levels}) reduce (i, acc = "ab") -> [acc, acc]')
    yield Attack("output-shared-huge", f"2^{levels} shared parts as {mime}", script(body, f"output {mime}"),
                 flags=[f"--max-output-size={limit}"], message=output_message(limit), max_output=limit,
                 control=[(script(body.replace(f"(1 to {levels})", "(1 to 3)"), f"output {mime}"), (), [f"--max-output-size={limit}"], None)])
    # A streamed pipeline over a large payload.
    limit = rnd.choice([1024, 8192])
    count = rnd.randint(2000, 20000)
    data = "[" + ",".join(f'{{"id":{i},"name":"item {i}"}}' for i in range(count)) + "]"
    yield Attack("output-streamed", f"a streamed map over {count} records", script("payload map {id: $.id, name: $.name}",
                 "input payload application/json\noutput application/json"),
                 inputs=[("payload", "payload.json", data)], flags=["--stream", f"--max-output-size={limit}"],
                 message=output_message(limit), max_output=limit,
                 control=[(script("payload map {id: $.id, name: $.name}", "input payload application/json\noutput application/json"),
                           [("payload", "payload.json", data)], ["--stream"], None)])


# JSON depth ----------------------------------------------------------------------
# `--max-json-depth`: JSON inputs, streamed payloads and `read`; LR007.


def json_attacks():
    def nested(depth, style):
        if style == "arrays":
            return "[" * depth + "]" * depth
        if style == "objects":
            return '{"a":' * depth + "1" + "}" * depth
        text = ""
        for level in range(depth):
            text += '{"a":' if level % 2 else "["
        return text + "1" + "".join("}" if level % 2 else "]" for level in reversed(range(depth)))

    for style in ("arrays", "objects", "mixed"):
        limit = rnd.randint(10, 200)
        depth = limit + rnd.randint(1, 5000)
        flag = f"--max-json-depth={limit}"
        yield Attack(f"json-depth-{style}", f"JSON {style} nested {depth} deep", script("sizeOf(payload)", "input payload application/json"),
                     inputs=[("payload", "payload.json", nested(depth, style))], flags=[flag],
                     code="LR007", message=nesting_message(limit),
                     control=[(script("sizeOf(payload)", "input payload application/json"),
                               [("payload", "payload.json", nested(limit - 1, style))], [flag], "1" if style != "arrays" else ("1" if limit > 2 else "0"))])
    depth = rnd.randint(10 ** 5, 10 ** 6)
    yield Attack("json-depth-default", f"JSON arrays nested {depth} deep under the default limit",
                 script("sizeOf(payload)", "input payload application/json"),
                 inputs=[("payload", "payload.json", nested(depth, rnd.choice(["arrays", "objects"])))],
                 code="LR007", message=nesting_message(1000),
                 control=[(script("sizeOf(payload)", "input payload application/json"),
                           [("payload", "payload.json", nested(999, "objects"))], [], "1")])
    limit = rnd.randint(10, 200)
    depth = limit + rnd.randint(1, 5000)
    yield Attack("json-depth-read", f"read() of JSON nested {depth} deep",
                 script(f'sizeOf(read("{"[" * depth}{"]" * depth}", "application/json"))'),
                 flags=[f"--max-json-depth={limit}"], code="LR007", message=nesting_message(limit),
                 control=[(script(f'sizeOf(read("{"[" * (limit - 1)}{"]" * (limit - 1)}", "application/json"))'),
                           (), [f"--max-json-depth={limit}"], "1")])
    yield Attack("json-depth-stream", f"a streamed payload nested {depth} deep in one record",
                 script("payload map sizeOf($)", "input payload application/json\noutput application/json"),
                 inputs=[("payload", "payload.json", "[[1]," + nested(depth, "arrays") + "]")],
                 flags=["--stream", f"--max-json-depth={limit}"], code="LR007", message=nesting_message(limit),
                 control=[(script("payload map sizeOf($)", "input payload application/json\noutput application/json"),
                           [("payload", "payload.json", "[[1]," + nested(limit - 2, "objects") + "]")],
                           ["--stream", f"--max-json-depth={limit}"], None)])


# Format readers ----------------------------------------------------------------
# formats.md 5.1.8: readers do not recurse without bound and run in linear
# time; nesting deeper than 1000 levels is LR007; XML and YAML limit entity
# and alias expansions with `maxEntityCount`; Excel limits its archive (5.14.2).


def reader_attacks():
    # XML: billion laughs.
    levels = rnd.randint(8, 12)
    fan = rnd.randint(8, 12)
    dtd = '<!ENTITY e0 "lol">' + "".join(
        f'<!ENTITY e{i} "{("&e" + str(i - 1) + ";") * fan}">' for i in range(1, levels + 1))
    bomb = f'<?xml version="1.0"?><!DOCTYPE r [{dtd}]><r>&e{levels};</r>'
    xml_dtd = "input payload application/xml supportDtd=true"
    yield Attack("xml-entity-bomb", f"billion laughs, {fan}^{levels} expansions",
                 script("sizeOf(payload.r)", xml_dtd), inputs=[("payload", "payload.xml", bomb)],
                 code="LR007", message=r"expands more than 1000000 entity references, the limit set by `maxEntityCount`",
                 control=[(script("sizeOf(payload.r)", xml_dtd),
                           [("payload", "payload.xml", f'<?xml version="1.0"?><!DOCTYPE r [{dtd.split("<!ENTITY e2")[0]}]><r>&e1;</r>')],
                           [], str(3 * fan))])
    # XML: quadratic blowup. Few expansions of one large entity: the entity
    # count stays far below maxEntityCount, and maxEntitySize (64 MiB of
    # replacement text by default) stops the expansion (formats.md 5.3.1).
    size = rnd.randint(100000, 400000)
    refs = rnd.randint(2000, 10000)
    blowup = (f'<?xml version="1.0"?><!DOCTYPE r [<!ENTITY a "{"x" * size}">]><r>' + "&a;" * refs + "</r>")
    yield Attack("xml-quadratic-blowup", f"{refs} references to a {size}-byte entity ({size * refs // MiB} MiB of text)",
                 script("sizeOf(payload.r)", xml_dtd), inputs=[("payload", "payload.xml", blowup)],
                 flags=["--max-string-size=16M"], code="LR007",
                 message=r"expansions add more than 67108864 bytes, the limit set by `maxEntitySize`",
                 control=[(script("sizeOf(payload.r)", xml_dtd),
                           [("payload", "payload.xml", blowup.replace("&a;" * refs, "&a;" * 3))], [], str(3 * size))])
    count = rnd.randint(10, 1000)
    yield Attack("xml-entity-count", f"billion laughs with maxEntityCount={count}",
                 script("sizeOf(payload.r)", xml_dtd + f" maxEntityCount={count}"), inputs=[("payload", "payload.xml", bomb)],
                 code="LR007", message=rf"expands more than {count} entity references",
                 control=[])
    depth = rnd.randint(1001, 200000)
    yield Attack("xml-deep", f"XML elements nested {depth} deep", script("sizeOf(payload)", "input payload application/xml"),
                 inputs=[("payload", "payload.xml", "<a>" * depth + "</a>" * depth)],
                 code="LR007", message=nesting_message(1000),
                 control=[(script("sizeOf(payload)", "input payload application/xml"),
                           [("payload", "payload.xml", "<a>" * 999 + "</a>" * 999)], [], "1")])
    size = rnd.randint(524289, 4 * MiB)
    yield Attack("xml-attribute", f"an XML attribute of {size} characters", script("sizeOf(payload)", "input payload application/xml"),
                 inputs=[("payload", "payload.xml", f'<a b="{"y" * size}"/>')], code="LR007", message=r"attribute",
                 control=[(script("sizeOf(payload)", "input payload application/xml"),
                           [("payload", "payload.xml", f'<a b="{"y" * 524288}"/>')], [], "1")])
    # YAML: alias bomb.
    levels = rnd.randint(8, 12)
    fan = rnd.randint(8, 12)
    yaml = "a0: &a0 [lol]\n" + "".join(
        f"a{i}: &a{i} [{', '.join(['*a' + str(i - 1)] * fan)}]\n" for i in range(1, levels + 1))
    yield Attack("yaml-alias-bomb", f"alias bomb, {fan}^{levels} nodes", script("sizeOf(payload)", "input payload application/yaml"),
                 inputs=[("payload", "payload.yaml", yaml)], code="LR007",
                 message=r"aliases expand to more than 1000000 nodes, the limit set by `maxEntityCount`",
                 control=[(script("sizeOf(payload)", "input payload application/yaml"),
                           [("payload", "payload.yaml", "\n".join(yaml.splitlines()[:3]) + "\n")], [], "3")])
    # A flow sequence counts 2 levels (formats.md 5.5.2).
    for style in ("flow", "block"):
        if style == "flow":
            depth = rnd.randint(1101, 100000)
            deep = "[" * depth + "]" * depth
            shallow = "[" * 500 + "]" * 500
        else:
            depth = rnd.randint(1001, 3000)
            deep = "".join(" " * level + "-\n" for level in range(depth)) + " " * depth + "x\n"
            shallow = "".join(" " * level + "-\n" for level in range(1000)) + " " * 1000 + "x\n"
        yield Attack(f"yaml-deep-{style}", f"YAML {style} sequences nested {depth} deep",
                     script("sizeOf(payload)", "input payload application/yaml"), inputs=[("payload", "payload.yaml", deep)],
                     code="LR007", message=r"nested more than 1000 levels deep",
                     control=[(script("sizeOf(payload)", "input payload application/yaml"),
                               [("payload", "payload.yaml", shallow)], [], "1")])
    # CSV has no nesting; a long quoted field and a wide row must read in
    # linear time and bounded memory, so these runs must succeed quickly.
    size = rnd.randint(2, 8) * MiB
    field = '"' + '""' * (size // 2) + '"'
    yield Attack("csv-long-field", f"a quoted CSV field of {size // MiB} MiB of escaped quotes",
                 script("sizeOf(payload[0].a)", "input payload application/csv"),
                 inputs=[("payload", "payload.csv", "a\n" + field + "\n")], code="ok",
                 control=[])
    width = rnd.randint(100000, 400000)
    yield Attack("csv-wide", f"a CSV row of {width} columns", script("sizeOf(payload[0])", "input payload application/csv header=false"),
                 inputs=[("payload", "payload.csv", ",".join(["1"] * width) + "\n")], code="ok", control=[])
    # Huge numbers: the overflow bound of dynamic.md 4.6.3 (LR003).
    # Reading a number of n digits takes time quadratic in n today, so these
    # sizes take seconds where a linear reader takes milliseconds.
    digits = rnd.randint(2000000, 3000000)
    yield Attack("json-huge-number", f"a JSON number of {digits} digits", script("payload + 1", "input payload application/json"),
                 inputs=[("payload", "payload.json", "9" * digits)], code=r"LR003|LR007", message=r"overflow|digits",
                 control=[(script("payload + 1", "input payload application/json"),
                           [("payload", "payload.json", "9" * 1000)], [], "1" + "0" * 1000)])
    exponent = rnd.choice(["1e999999999", "1E-999999999", "1e100001"])
    yield Attack("json-huge-exponent", f"the JSON number {exponent}", script("payload * 3", "input payload application/json"),
                 inputs=[("payload", "payload.json", exponent)], code=r"LR003|LR007", message=r"overflow|out of range",
                 control=[])
    power = rnd.choice(["10 pow 1000000", "9 pow 10000000", "(10 pow 99999) * (10 pow 99999)"])
    yield Attack("number-pow", power, script(power), code="LR003", message=r"numeric overflow",
                 control=[(script("sizeOf((2 pow 300000) as String)"), (), [], "90309")])
    # Excel: a sheet that inflates over 100 times its size.
    yield Attack("excel-zip-bomb", "an xlsx whose sheet inflates over 100 times",
                 script("sizeOf(payload)", "input payload application/xlsx"),
                 inputs=[("payload", "payload.xlsx", xlsx(rnd.randint(4, 32) * MiB))], code="LR007",
                 message=r"looks like a zip bomb",
                 control=[(script("sizeOf(payload)", "input payload application/xlsx"),
                           [("payload", "payload.xlsx", xlsx(0))], [], "1")])
    yield Attack("excel-archive-size", "an xlsx whose entries inflate to over 512 MiB",
                 script("sizeOf(payload)", "input payload application/xlsx zipBombCheck=false"),
                 inputs=[("payload", "payload.xlsx", xlsx(600 * MiB))], code="LR007", message=r"inflates to more than 536870912 bytes",
                 control=[])


def xlsx(padding):
    """A minimal workbook; its sheet carries `padding` bytes of spaces that
    deflate to almost nothing."""
    sheet = ('<?xml version="1.0" encoding="UTF-8"?>'
             '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
             '<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>')
    parts = {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": '<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
        with archive.open("xl/worksheets/sheet1.xml", "w", force_zip64=padding > 0) as entry:
            entry.write(sheet[:-len("</worksheet>")].encode())
            chunk = b" " * MiB
            left = padding
            while left > 0:
                entry.write(chunk[:min(left, MiB)])
                left -= MiB
            entry.write(b"</worksheet>")
    return buffer.getvalue()


# Main ---------------------------------------------------------------------------


def generators():
    yield deadline_attacks
    yield steps_attack_cases
    yield depth_attacks
    yield deep_data_attacks
    yield string_attacks
    yield items_attacks
    yield output_attacks
    yield json_attacks
    yield reader_attacks


def main():
    started = time.monotonic()
    for generator in generators():
        for round_ in range(oracle.count):
            for attack in generator():
                case_id = f"{attack.kind}-{round_ + 1:02d}"
                if attack.code == "ok":
                    run_success(case_id, attack)
                elif attack.code is None:
                    run_any_error(case_id, attack)
                else:
                    if "|" in attack.code:
                        run_codes(case_id, attack)
                    else:
                        run_attack(case_id, attack)
    oracle.log(f"limits: {_runs} runs in {time.monotonic() - started:.0f} s")


def run_success(case_id, attack):
    """An input that must read in linear time and bounded memory."""
    out = execute(attack.script, attack.inputs, attack.flags, hard_timeout(attack))
    problems = check_control(out, None)
    if out.elapsed > QUICK:
        problems.append(f"took {out.elapsed:.2f} s, bound {QUICK:.2f} s")
    oracle.report(case_id, attack.kind, not problems,
                  f"{attack.what}: {describe(attack.script, attack.inputs, attack.flags)} -> {out.summary()}"
                  + (f"; {'; '.join(problems)}" if problems else ""))


def run_any_error(case_id, attack):
    """The specification names no error: any documented end passes (a
    result, or exit 1 with an error code), quickly and in bounded memory."""
    out = execute(attack.script, attack.inputs, attack.flags, hard_timeout(attack))
    problems = []
    if out.killed:
        problems.append(f"the harness killed it ({out.killed})")
    elif out.status is None or out.status < 0 or "panicked" in out.stderr:
        problems.append("it crashed")
    elif out.status not in (0, 1) or (out.status == 1 and not out.code):
        problems.append(f"exit code {out.status} without a documented error")
    elif out.code == "LR099":
        problems.append("an internal error")
    if out.elapsed > QUICK * 2:
        problems.append(f"took {out.elapsed:.2f} s, bound {QUICK * 2:.2f} s")
    if out.peak > attack.memory:
        problems.append(f"peak memory {out.peak / MiB:.0f} MiB, bound {attack.memory / MiB:.0f} MiB")
    oracle.report(case_id, attack.kind, not problems,
                  f"{attack.what}: {describe(attack.script, attack.inputs, attack.flags)} -> {out.summary()}"
                  + (f"; {'; '.join(problems)}" if problems else ""))
    for number, (script_, inputs, flags, expected) in enumerate(attack.control):
        out = execute(script_, inputs, flags)
        problems = check_control(out, expected)
        oracle.report(f"{case_id}-control", attack.kind, not problems,
                      f"control of {attack.what}: {describe(script_, inputs, flags)} -> {out.summary()}"
                      + (f"; {'; '.join(problems)}" if problems else ""))


def run_codes(case_id, attack):
    codes = attack.code.split("|")
    attack.code = codes[0]
    out = execute(attack.script, attack.inputs, attack.flags, hard_timeout(attack))
    if out.code in codes:
        attack.code = out.code
    problems = check_attack(attack, out)
    oracle.report(case_id, attack.kind, not problems,
                  f"{attack.what}: {describe(attack.script, attack.inputs, attack.flags)} -> {out.summary()}"
                  + (f"; {'; '.join(problems)}" if problems else ""))
    for script_, inputs, flags, expected in attack.control:
        out = execute(script_, inputs, flags)
        problems = check_control(out, expected)
        oracle.report(f"{case_id}-control", attack.kind, not problems,
                      f"control of {attack.what}: {describe(script_, inputs, flags)} -> {out.summary()}"
                      + (f"; {'; '.join(problems)}" if problems else ""))


main()
