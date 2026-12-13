"""Fetch the reviewed release assets without rebuilding or modifying the binaries."""

import hashlib
import json
from pathlib import Path
import subprocess
from urllib.request import urlretrieve

manifest = json.loads(Path("website/src/generated/downloads.json").read_text())
version = manifest["version"]
output = Path("packages").resolve()
output.mkdir(exist_ok=True)


def check(path, expected):
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
        raise ValueError(f"Unexpected digest for {path}")


def unpack(target):
    item = next(d for d in manifest["downloads"] if d["target"] == target)
    folder = Path("target/preview", target).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    file = folder / item["file"]
    url = f"https://github.com/zenDevNomad/lina-lang/releases/download/cli-{version}/{file.name}"
    urlretrieve(url, file)
    check(file, item["sha256"])
    if file.suffix == ".zip":
        subprocess.run(["unzip", "-qo", file, "-d", folder], check=True)
    else:
        subprocess.run(["tar", "-xzf", file, "-C", folder], check=True)
    root = folder / file.name.removesuffix(".tar.gz").removesuffix(".zip")
    for name, digest in item["binaries"].items():
        check(root / name, digest)
    return root
