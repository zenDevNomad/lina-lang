"""Check which tools write records before their input ends, separately from the timed benchmarks."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time

PAUSE_AFTER, PAUSE = 8_000_000, 2
HERE = Path(__file__).resolve().parent
LINA = os.environ.get("LINA_BIN", "lina")
MILLER = ["filter", '$status == "paid" && $total >= 100', "then", "cut", "-f", "id,region,total"]


def commands(scripts, folder, miller):
    """The benchmark commands, reading standard input."""
    found = {}
    for tool, script in scripts.items():
        if tool in ("lina", "dataweave"):
            path = folder/f"{tool}-{miller[0]}.{'lina' if tool == 'lina' else 'dwl'}"
            path.write_text(script)
            start = [LINA, "run", "--stream"] if tool == "lina" else ["dw", "run"]
            found[tool] = [*start, "-f", str(path), "-i", "payload=/dev/stdin"]
        elif tool == "miller":
            found[tool] = ["mlr", *miller, *MILLER]
        elif tool in ("jaq", "jq"):
            found[tool] = [tool, "-c", script]
    return found


def check(tool, command, source, expected, lines):
    """Pauses the input and counts the records that the tool has already written."""
    written = bytearray()
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
        limit = threading.Timer(60, process.kill)
        reader = threading.Thread(target=lambda: [written.extend(part) for part in iter(lambda: process.stdout.read1(1 << 16), b"")])
        limit.start()
        reader.start()
        process.stdin.write(source[:PAUSE_AFTER])
        process.stdin.flush()
        time.sleep(PAUSE)
        early = bytes(written).count(b'"id"')
        process.stdin.write(source[PAUSE_AFTER:])
        process.stdin.close()
        reader.join()
        limit.cancel()
        if process.wait():
            raise RuntimeError(f"{tool} exited with status {process.returncode}")
    rows = [json.loads(line) for line in written.splitlines()] if lines else json.loads(written)
    if rows != expected:
        raise ValueError(f"{tool} returned different rows")
    print(f"  {tool}: {early:,} of {len(rows):,} rows before the input ended")
    return early


if __name__ == "__main__":
    bench = json.loads((HERE/"../src/generated/benchmarks.json").read_bytes())
    scripts = {workload["id"]: workload["scripts"] for workload in bench["workloads"]}
    array = subprocess.check_output([
        "node", "--input-type=module", "-e",
        "import {generateOrders} from './benchmark-orders.mjs';"
        "process.stdout.write(JSON.stringify(generateOrders(250000)))",
    ], cwd=HERE)
    orders = json.loads(array)
    records = "".join(json.dumps(order, separators=(",", ":"))+"\n" for order in orders).encode()
    expected = [{key: order[key] for key in ("id", "region", "total")}
                for order in orders if order["status"] == "paid" and order["total"] >= 100]
    result = {"pauseAfterBytes": PAUSE_AFTER, "pauseSeconds": PAUSE, "matchingRows": len(expected), "rowsBeforeEnd": {}}
    with tempfile.TemporaryDirectory() as folder:
        for case, source, miller in [("json-stream", array, ["--ijson", "--ojson"]), ("ndjson-stream", records, ["--ijsonl", "--ojsonl"])]:
            print(case)
            result["rowsBeforeEnd"][case] = {
                tool: check(tool, command, source, expected, case == "ndjson-stream")
                for tool, command in commands(scripts[case], Path(folder), miller).items()
            }
    print(json.dumps(result))
