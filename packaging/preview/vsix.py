"""Package pre-release extensions and check every bundled executable and notice."""

import subprocess
from zipfile import ZipFile

from archive import output, unpack, version

targets = {
    "aarch64-apple-darwin": ["darwin-arm64"],
    "x86_64-apple-darwin": ["darwin-x64"],
    "x86_64-pc-windows-gnu": ["win32-x64"],
    "x86_64-unknown-linux-musl": ["linux-x64", "alpine-x64"],
    "aarch64-unknown-linux-musl": ["linux-arm64", "alpine-arm64"],
}

for triple, platforms in targets.items():
    root = unpack(triple)
    ext = ".exe" if "windows" in triple else ""
    for platform in platforms:
        vsix = output / f"lina-vscode-{version}-{platform}.vsix"
        subprocess.run([
            "npm", "run", "package", "--", "--pre-release", "--target", platform,
            "--server", root / f"lina-lsp{ext}", "--cli", root / f"lina{ext}", "--out", vsix,
        ], cwd="editors/vscode", check=True)
        with ZipFile(vsix) as package:
            for file in root.iterdir():
                if file.name == "LICENSE":
                    member = "extension/LICENSE.txt"
                elif file.name.startswith("lina") or file.name == "NOTICE" or file.suffix in (".html", ".txt"):
                    member = f"extension/server/{file.name}"
                else:
                    continue
                if package.read(member) != file.read_bytes():
                    raise ValueError(f"{vsix.name} does not match {file.name}")
