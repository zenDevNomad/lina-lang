"""Runs corpus cases through the Python binding for `xtask hosts`.

`python3 python.py <dir holding the lina package>`. Reads one JSON request
per line on standard input and writes one JSON response per line; the
protocol is described in xtask/src/hosts.rs.
"""

import base64
import json
import os
import sys

sys.path.insert(0, sys.argv[1])

import lina  # noqa: E402

# The run options of the limits a request passes.
LIMITS = {
    "maxCallDepth": "max_call_depth",
    "maxSteps": "max_steps",
    "maxStringBytes": "max_string_bytes",
    "maxCollectionLen": "max_collection_len",
    "maxOutputBytes": "max_output_bytes",
    "maxJsonDepth": "max_json_depth",
    "maxMemoryBytes": "max_memory_bytes",
}


def run_case(request):
    os.chdir(request["dir"])
    inputs = {}
    for item in request["inputs"]:
        with open(item["file"], "rb") as file:
            inputs[item["name"]] = (file.read(), item["mime"])
    inputs["params"] = dict(request["params"])
    roots = request["roots"] or None
    options = {LIMITS[name]: value for name, value in request["limits"].items() if name in LIMITS}
    if "timeoutMs" in request["limits"]:
        options["timeout"] = request["limits"]["timeoutMs"] / 1000
    # What the script logs is shown, as `lina run` shows it.
    options["log"] = lambda level, prefix, text: None
    try:
        script = lina.Engine(module_roots=roots).compile(request["script"], name=request["name"])
        result = script.run(inputs, **options)
        return {"id": request["id"], "out": base64.b64encode(result.bytes).decode("ascii")}
    except lina.LinaError as error:
        return {"id": request["id"], "code": error.code, "rendered": error.rendered}
    except Exception as error:  # noqa: BLE001 - every failure is a result
        return {"id": request["id"], "code": "HOST", "rendered": f"{type(error).__name__}: {error}"}


def main():
    for line in sys.stdin:
        if not line.strip():
            continue
        response = run_case(json.loads(line))
        sys.stdout.write(json.dumps(response) + "\n")
        sys.stdout.flush()


main()
