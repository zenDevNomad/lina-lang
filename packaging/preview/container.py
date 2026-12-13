"""Prepare the release Dockerfile's context with verified Linux executables."""

import shutil
from pathlib import Path

from archive import unpack

context = Path("context")
for arch, machine in [("amd64", "x86_64"), ("arm64", "aarch64")]:
    root = unpack(f"{machine}-unknown-linux-musl")
    dest = context / f"linux-{arch}"
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy(root / "lina", dest)
    for name in ("LICENSE", "NOTICE", "THIRD-PARTY-LICENSES.html", "COPYRIGHT-library.html",
                 "LLVM-exception.txt", "MUSL-COPYRIGHT.txt"):
        notice = context / name
        if notice.exists() and notice.read_bytes() != (root / name).read_bytes():
            raise ValueError(f"Different {name} across architectures")
        shutil.copy(root / name, notice)
