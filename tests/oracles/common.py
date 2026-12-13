"""Shared helpers for the oracles under tests/oracles (see README.md).

An oracle script does:

    import sys; from pathlib import Path
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from common import Oracle

    oracle = Oracle(default_count=2000)
    cases = [...]                       # generated with oracle.random
    results = oracle.batch([(expr, operands) for ...])
    for case, result in zip(cases, results):
        oracle.report(case_id, kind, passed, detail)

Python standard library only; Python 3.11 or newer.
"""

import argparse
import json
import os
import random
import re
import shutil
import subprocess
import sys
from decimal import Decimal
from pathlib import Path

# The environment of every run: month names, decimal separators and the
# default time zone must not depend on the machine (as in xtask corpus).
ENV = {**os.environ, "LANG": "en_US.UTF-8", "LC_ALL": "en_US.UTF-8", "TZ": "UTC"}
ERROR_LINE = re.compile(r"^error\[(?P<code>[A-Z]+\d+)\]: (?P<message>.*)$")
ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
# Stands for the case's operands in a batch expression: `__V__.a + __V__.b`.
OPERANDS = "__V__"


class Run:
    """The result of one `lina run`."""

    def __init__(self, status, stdout, stderr):
        self.status = status  # None when the run timed out
        self.stdout = stdout
        self.stderr = stderr
        self.code = None
        self.message = ""
        for line in ANSI.sub("", stderr).splitlines():
            match = ERROR_LINE.match(line.strip())
            if match:
                self.code, self.message = match["code"], match["message"]
                break

    @property
    def ok(self):
        return self.status == 0

    @property
    def crashed(self):
        return self.status is None or self.status < 0 or "panicked" in self.stderr


class Oracle:
    def __init__(self, default_count, description=None):
        parser = argparse.ArgumentParser(description=description)
        parser.add_argument("--lina", required=True, help="the lina binary")
        parser.add_argument("--seed", type=int, required=True)
        parser.add_argument("--scratch", required=True, help="a directory for scripts and inputs")
        parser.add_argument("--count", type=int, default=default_count, help="cases per kind or in total, as the oracle defines")
        args = parser.parse_args()
        # Each run starts in a scratch directory, so a relative path must be
        # made absolute here; a bare name is looked up on PATH as usual.
        self.lina = str(Path(args.lina).resolve()) if os.sep in args.lina else args.lina
        self.seed = args.seed
        self.count = args.count
        self.scratch = Path(args.scratch)
        self.scratch.mkdir(parents=True, exist_ok=True)
        self.random = random.Random(args.seed)
        self._files = 0

    # Running Lina ---------------------------------------------------------

    def run(self, script, inputs=(), params=(), stream=False, timeout=120, args=(), files=(), env=None):
        """Runs `script` (text) with `inputs`, a sequence of (name, file name,
        bytes or str): `lina run -f script -i name=file ...`. `args` are more
        arguments of `lina run` (`--privileges`, `--properties`), `files`
        more (file name, bytes or str) in the run's directory, and `env`
        variables added to the environment."""
        self._files += 1
        work = self.scratch / f"run-{self._files}"
        work.mkdir()
        (work / "script.lina").write_text(script, encoding="utf-8")
        command = ["nice", "-n", "15", self.lina, "run", "-f", "script.lina"]
        if stream:
            command.append("--stream")
        for name, file_name, content in inputs:
            data = content.encode("utf-8") if isinstance(content, str) else content
            (work / file_name).write_bytes(data)
            command += ["-i", f"{name}={file_name}"]
        for key, value in params:
            command += ["-p", f"{key}={value}"]
        command += list(args)
        for file_name, content in files:
            data = content.encode("utf-8") if isinstance(content, str) else content
            (work / file_name).write_bytes(data)
        try:
            done = subprocess.run(command, cwd=work, env={**ENV, **(env or {})}, capture_output=True, timeout=timeout)
            run = Run(done.returncode, done.stdout, done.stderr.decode("utf-8", "replace"))
        except subprocess.TimeoutExpired:
            run = Run(None, b"", "timed out")
        for path in work.iterdir():
            path.unlink()
        work.rmdir()
        return run

    def invoke(self, args, files, timeout=60):
        """Runs `lina ARGS...` in a fresh directory holding `files`, a
        mapping from relative path to text, for commands and options `run`
        does not cover (`check`, `analyze`, `--path`)."""
        self._files += 1
        work = self.scratch / f"invoke-{self._files}"
        for name, text in files.items():
            (work / name).parent.mkdir(parents=True, exist_ok=True)
            (work / name).write_text(text, encoding="utf-8")
        try:
            done = subprocess.run(["nice", "-n", "15", self.lina, *args], cwd=work, env=ENV, capture_output=True,
                                  timeout=timeout)
            run = Run(done.returncode, done.stdout, done.stderr.decode("utf-8", "replace"))
        except subprocess.TimeoutExpired:
            run = Run(None, b"", "timed out")
        shutil.rmtree(work)
        return run

    def batch(self, cases, header="", size=400):
        """Evaluates many expressions, one `try` each, in few runs.

        `cases` is a sequence of (expression, operands): the operands (any
        JSON value) reach Lina as JSON, and the expression names them as
        `__V__`, e.g. `__V__.a + __V__.b`. Returns, per case, the `try`
        record as JSON with numbers as Decimal: `{"success": True, "result":
        ...}` or `{"success": False, "error": {"kind", "message", ...}}`, or
        `{"success": False, "crash": text}` when Lina did not finish.
        `header` holds lines for the script's header, such as imports.
        """
        results = []
        for start in range(0, len(cases), size):
            results += self._batch(cases[start:start + size], header)
        return results

    def _batch(self, cases, header):
        payload = to_json([operands for _, operands in cases])
        body = ",\n".join(
            f"  try(() -> {expression.replace(OPERANDS, f'payload[{index}]')})"
            for index, (expression, _) in enumerate(cases)
        )
        script = (
            '%lina 0.1\nimport { try } from "lina::Runtime"\n'
            + (header.rstrip("\n") + "\n" if header else "")
            + "output application/json\n---\n[\n" + body + "\n]\n"
        )
        run = self.run(script, [("payload", "payload.json", payload)])
        if run.ok:
            values = json.loads(run.stdout, parse_float=Decimal, parse_int=Decimal)
            if isinstance(values, list) and len(values) == len(cases):
                return values
        if len(cases) == 1:
            if run.crashed:
                return [{"success": False, "crash": run.stderr.strip()[:300]}]
            return [{"success": False, "error": {"kind": run.code or "compile", "message": run.message or run.stderr.strip()[:300]}}]
        # One case keeps the whole script from compiling: split to isolate it.
        middle = len(cases) // 2
        return self._batch(cases[:middle], header) + self._batch(cases[middle:], header)

    # Reporting ------------------------------------------------------------

    def report(self, case_id, kind, passed, detail=""):
        """One case's outcome, as xtask oracles reads it."""
        print(json.dumps({"id": case_id, "kind": kind, "pass": bool(passed), "detail": detail}), flush=True)

    def log(self, text):
        print(text, file=sys.stderr, flush=True)


def to_json(value):
    """JSON text for `value`, with every Decimal written exactly (`1.50`,
    `1E+400`), which json.dumps cannot do."""
    if value is None:
        return "null"
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, Decimal):
        if not value.is_finite():
            raise ValueError(f"JSON has no {value}")
        return str(value)
    if isinstance(value, (int, float, str)):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(to_json(item) for item in value) + "]"
    if isinstance(value, dict):
        return "{" + ",".join(json.dumps(str(key), ensure_ascii=False) + ":" + to_json(item) for key, item in value.items()) + "}"
    raise TypeError(f"cannot write {type(value).__name__} as JSON")


def show(value):
    """A short, exact rendering of a value for a failure's detail."""
    text = json.dumps(value, default=lambda item: str(item), ensure_ascii=False)
    return text if len(text) <= 160 else text[:157] + "..."
