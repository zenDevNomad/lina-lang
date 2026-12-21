"""Check incremental CLI output separately from timed regular-file benchmarks."""
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time


def timeout(signum, frame):
    raise TimeoutError("Timed out feeding the benchmark input or waiting for the CLI")


def check(directory, binary, flags, script, source, expected):
    fifo = directory / "orders.json"
    output = directory / "result.json"
    os.mkfifo(fifo)
    command = [binary, "run", *flags, "-f", str(script), "-i", f"payload={fifo}"]
    with output.open("wb") as target, subprocess.Popen(command, stdout=target) as process:
        # Bound open/write as well as wait if a reader exits before opening the FIFO.
        signal.alarm(60)
        try:
            with fifo.open("wb") as writer:
                writer.write(source[:8_000_000])
                writer.flush()
                time.sleep(2)
                early = output.read_bytes()
                writer.write(source[8_000_000:])
            if process.wait():
                raise RuntimeError(f"{binary} exited with status {process.returncode}")
        finally:
            signal.alarm(0)
            if process.poll() is None:
                process.kill()
    fifo.unlink()
    if json.loads(output.read_bytes()) != expected:
        raise ValueError(f"{binary} returned different rows")
    # Require complete records, not just a JSON opening bracket or a writer header.
    end = early.rfind(b"}") + 1
    rows = json.loads(early[:end] + b"]") if end else []
    if not rows or rows != expected[:len(rows)]:
        raise ValueError(f"{binary} did not emit a valid prefix during the pause")
    print(f"{binary}: {len(rows):,} complete rows before EOF, {len(expected):,} matching rows")


if __name__ == "__main__":
    signal.signal(signal.SIGALRM, timeout)
    here = Path(__file__).resolve().parent
    bench = json.loads((here / "../src/generated/benchmarks.json").read_bytes())
    scripts = next(w["scripts"] for w in bench["workloads"] if w["id"] == "json-stream")
    source = subprocess.check_output([
        "node", "--input-type=module", "-e",
        "import {generateOrders} from './benchmark-orders.mjs';"
        "process.stdout.write(JSON.stringify(generateOrders(250000)))",
    ], cwd=here)
    expected = [
        {key: order[key] for key in ("id", "region", "total")}
        for order in json.loads(source) if order["status"] == "paid" and order["total"] >= 100
    ]
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for engine, binary, flags, extension in [
            ("lina", os.environ.get("LINA_BIN", "lina"), ["--stream"], "lina"),
            ("dataweave", "dw", [], "dwl"),
        ]:
            script = root / f"stream.{extension}"
            script.write_text(scripts[engine])
            check(root, binary, flags, script, source, expected)
