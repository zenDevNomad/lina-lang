"""Repackage the static Linux binaries and verify their installed contents."""

import json
from pathlib import Path
import platform
import subprocess
from tempfile import TemporaryDirectory
from urllib.request import urlretrieve

from archive import check, output, unpack, version

machine = platform.machine()
arch, tool, digest = {
    "x86_64": ("amd64", "x86_64", "494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15"),
    "aarch64": ("arm64", "arm64", "c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde"),
}[machine]
root = unpack(f"{machine}-unknown-linux-musl")
contents = []
for file in root.iterdir():
    if file.name in ("lina", "lina-lsp"):
        dest = "/usr/bin"
    elif file.name in ("LICENSE", "NOTICE") or file.suffix in (".html", ".txt"):
        dest = "/usr/share/licenses/lina-lang"
    else:
        continue
    contents.append({"src": str(file), "dst": f"{dest}/{file.name}"})

config = {
    "name": "lina-lang",
    "arch": arch,
    "platform": "linux",
    "version_schema": "none",
    "maintainer": "Maximilian Ralser <maximilian@ralser.business>",
    "homepage": "https://lina-lang.up.railway.app/",
    "description": "Lina data transformation language, CLI and language server",
    "license": "Apache-2.0",
    "contents": contents,
}


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


with TemporaryDirectory() as temp:
    archive = Path(temp, "nfpm.tar.gz")
    urlretrieve(f"https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_{tool}.tar.gz", archive)
    check(archive, digest)
    run("tar", "-xzf", archive, "-C", temp, "nfpm")
    spec = Path(temp, "nfpm.yaml")
    for kind, suffix in [("deb", "deb"), ("rpm", "rpm"), ("archlinux", "pkg.tar.zst")]:
        # A tilde sorts before the final version in Debian and RPM.
        config["version"] = version.replace("-", "" if kind == "archlinux" else "~", 1)
        spec.write_text(json.dumps(config))
        package = output / f"lina-lang-{version}-{arch}.{suffix}"
        run(Path(temp, "nfpm"), "pkg", "-p", kind, "-f", spec, "-t", package)
        install = Path(temp, kind)
        install.mkdir()
        if kind == "deb":
            run("dpkg-deb", "-x", package, install)
        elif kind == "rpm":
            run("rpm", "-qp", package)
            run("bsdtar", "-xf", package, "-C", install)
        else:
            run("tar", "-xf", package, "-C", install)
        for entry in contents:
            if (install / entry["dst"].lstrip("/")).read_bytes() != Path(entry["src"]).read_bytes():
                raise ValueError(f"{kind} modified {entry['src']}")
        run(install / "usr/bin/lina-lsp", "--version")
        if subprocess.check_output([install / "usr/bin/lina", "run", "6 * 7"]).strip() != b"42":
            raise ValueError(f"{kind} CLI test failed")
