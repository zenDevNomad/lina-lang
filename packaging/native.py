"""Remap build paths, check native binaries and collect runtime notices."""

import os
import shutil
import subprocess
import sys
from pathlib import Path


def roots():
    return {
        Path.cwd(): "/lina",
        Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve(): "/cargo",
    }


def check(binary):
    data = binary.read_bytes()
    if b".dep-v0" not in data:
        raise SystemExit(f"{binary} lacks the cargo-auditable dependency section")
    # Windows debug information can use either path separator and UTF-16.
    data = data.lower().replace(b"\\", b"/")
    for root in roots():
        path = root.as_posix().lower()
        if path.encode() in data or path.encode("utf-16le") in data:
            raise SystemExit(f"{binary} contains the build path {root}")


def copy_notices(target, directory):
    """Include the standard library and runtimes outside Cargo's crate graph."""
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    rust = Path(sysroot) / "share" / "doc" / "rust"
    licenses = rust / "licenses"
    native = Path(__file__).parent / "notices"
    sources = [rust / "COPYRIGHT-library.html", licenses / "LLVM-exception.txt"]
    if target.endswith("-linux-musl"):
        sources.append(native / "MUSL-COPYRIGHT.txt")
    if target.endswith("-windows-gnu"):
        sources.extend([
            native / "COPYING.MinGW-w64-runtime.txt",
            licenses / "GPL-3.0-or-later.txt",
            licenses / "GCC-exception-3.1.txt",
        ])
    for source in sources:
        shutil.copyfile(source, directory / source.name)


if __name__ == "__main__":
    if sys.argv[1:] == ["--rustflags"]:
        print(" ".join(f"--remap-path-prefix={src}={dest}" for src, dest in roots().items()))
    elif len(sys.argv) == 4 and sys.argv[1] == "--notices":
        copy_notices(sys.argv[2], Path(sys.argv[3]))
    elif sys.argv[1:]:
        for name in sys.argv[1:]:
            check(Path(name))
    else:
        raise SystemExit("usage: native.py --rustflags | --notices TARGET DIR | BINARY ...")
