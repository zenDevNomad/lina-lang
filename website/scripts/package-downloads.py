"""Build the website's CLI previews from a clean Lina tree and index their bytes.

Build with --build-only, sign the Mac executables, then assemble all five
targets with --package-only at the same commit. See website/README.md.
"""

import argparse
import gzip
import hashlib
import io
import json
import os
import subprocess
import tarfile
import tempfile
import time
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
os.chdir(ROOT)
TARGETS = (
    "aarch64-apple-darwin", "x86_64-apple-darwin",
    "x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl",
    "x86_64-pc-windows-gnu",
)
VERSION = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
DEST = ROOT / "target" / "downloads"
INDEX = ROOT / "website" / "src" / "generated" / "downloads.json"
DEVELOPER_ID = ('anchor apple generic and certificate leaf[subject.OU] = "H5URHZH4HJ" '
                'and certificate leaf[field.1.2.840.113635.100.6.1.13] exists')


def read(*cmd):
    return subprocess.check_output(cmd, text=True).strip()


def build(target, revision):
    env = os.environ.copy()
    env["RUSTFLAGS"] = read("python3", "packaging/native.py", "--rustflags")
    env["LINA_GIT_COMMIT"] = revision
    if "musl" in target:
        host = read("rustc", "-vV").split("host: ")[1].splitlines()[0]
        tools = Path(read("rustc", "--print", "sysroot")) / "lib" / "rustlib" / host / "bin"
        env["PATH"] = f'{tools}:{env["PATH"]}'
        env["CC_" + target.replace("-", "_")] = "clang"
        env["AR_" + target.replace("-", "_")] = "llvm-ar"
        env["CARGO_TARGET_" + target.upper().replace("-", "_") + "_LINKER"] = "rust-lld"
    elif "windows" in target:
        env.update(CC_x86_64_pc_windows_gnu="x86_64-w64-mingw32-gcc",
                   AR_x86_64_pc_windows_gnu="x86_64-w64-mingw32-ar",
                   CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="x86_64-w64-mingw32-gcc")
    subprocess.run(["cargo", "auditable", "build", "--locked", "--profile", "dist",
                    "--target", target, "-p", "lina-cli", "-p", "lina-lsp"], env=env, check=True)


def examples(directory):
    """Include the playground's introductory examples, ready to run offline."""
    projects = json.loads(read(
        "node", "--input-type=module", "-e",
        'import { featured } from "./website/src/lib/samples.mjs";'
        'console.log(JSON.stringify(featured.filter(e => ["parcel","mail","flight"].includes(e.id))))',
    ))
    files = [ROOT / "website" / "cli" / "README.md"]
    for sample in projects:
        project = sample["project"]
        script = directory / project["name"]
        script.write_text(project["script"] + "\n")
        files.append(script)
        if sample["id"] == "parcel":
            expected = directory / "expected.json"
            expected.write_text(json.dumps(sample["expected"], indent=2) + "\n")
            files.extend([expected, ROOT / "website" / "cli" / "parcel.case.yaml"])
        for item in project["inputs"]:
            name = "parcels" if sample["id"] in ("parcel", "mail") else item["name"]
            suffix = {"application/csv": ".csv", "application/json": ".json"}[item["mime"]]
            data = directory / (name + suffix)
            data.write_text(item["text"] + "\n")
            files.append(data)
    return files


def binaries(target, revision):
    windows = "windows" in target
    bins = [ROOT / "target" / target / "dist" / (app + (".exe" if windows else ""))
            for app in ("lina", "lina-lsp")]
    subprocess.run(["python3", "packaging/native.py", *bins], check=True)
    stamp = f"{VERSION} (commit {revision[:12]})".encode()
    for binary in bins:
        if stamp not in binary.read_bytes():
            raise SystemExit(f"{binary} does not match {stamp.decode()}")
    return bins


def package(target, bins, revision, timestamp, extras, directory):
    if target.endswith("-apple-darwin"):
        for binary in bins:
            subprocess.run(["codesign", "--verify", "--strict", "-R=" + DEVELOPER_ID, binary], check=True)
    name = f"lina-{VERSION}-{revision[:12]}-{target}-signed"
    runtime = directory / target
    runtime.mkdir()
    subprocess.run(["python3", "packaging/native.py", "--notices", target, runtime], check=True)
    files = [*bins, Path("LICENSE"), Path("NOTICE"), *extras, *sorted(runtime.iterdir())]
    if "windows" in target:
        archive = directory / f"{name}.zip"
        with zipfile.ZipFile(archive, "w") as bundle:
            for file in files:
                info = zipfile.ZipInfo(f"{name}/{file.name}", time.gmtime(timestamp)[:6])
                bundle.writestr(info, file.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    else:
        archive = directory / f"{name}.tar.gz"
        with gzip.GzipFile(archive, "wb", mtime=timestamp) as data, tarfile.open(fileobj=data, mode="w") as bundle:
            for file in files:
                info = tarfile.TarInfo(f"{name}/{file.name}")
                info.mode = 0o755 if file in bins else 0o644
                info.mtime, info.size = timestamp, file.stat().st_size
                bundle.addfile(info, io.BytesIO(file.read_bytes()))
    tools = {binary.name: hashlib.sha256(binary.read_bytes()).hexdigest() for binary in bins}
    return dict(target=target, **metadata(archive), binaries=tools)


def source_archive(revision, directory):
    """Keep the Rust workspace available alongside the binaries built from it."""
    name = f"lina-{VERSION}-{revision[:12]}-source"
    archive = directory / f"{name}.tar.gz"
    subprocess.run([
        "git", "archive", "--format=tar.gz", f"--prefix={name}/", "-o", archive, revision,
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "crates", "xtask", "tree-sitter-lina",
        "fuzz/rust-toolchain.toml", "LICENSE", "NOTICE", "about.toml", "packaging/native.py",
        "packaging/notices", "packaging/about.hbs",
    ], check=True)
    return metadata(archive)


def metadata(archive):
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    print(archive.name, digest)
    return dict(file=archive.name, bytes=archive.stat().st_size, sha256=digest)


def crate_notices(directory):
    for package_name in ("lina-cli", "lina-lsp"):
        suffix = "" if package_name == "lina-cli" else "-lina-lsp"
        notice = directory / f"THIRD-PARTY-LICENSES{suffix}.html"
        subprocess.run(["cargo", "about", "generate", "--locked", "-c", "about.toml",
                        "-m", f"crates/{package_name}/Cargo.toml", "packaging/about.hbs",
                        "-o", notice, *[flag for target in TARGETS for flag in ("--target", target)]],
                       check=True)
        yield notice


def clean_revision():
    if read("git", "status", "--porcelain"):
        raise SystemExit("Preview builds and packaging require a clean checkout")
    return read("git", "rev-parse", "--verify", "HEAD")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--build-only", metavar="TARGET", nargs="+", choices=TARGETS,
                      help="Build just these target pairs: " + ", ".join(TARGETS))
    mode.add_argument("--package-only", action="store_true", help="Use existing binaries built at HEAD")
    args = parser.parse_args()
    revision = clean_revision()
    if args.build_only:
        for target in args.build_only:
            build(target, revision)
            binaries(target, revision)
        if clean_revision() != revision:
            raise SystemExit("HEAD changed while building previews")
        return

    engine = metadata(ROOT / "playground/lina.wasm")
    pairs = {target: binaries(target, revision) for target in TARGETS}
    timestamp = int(read("git", "show", "-s", "--format=%ct", revision))
    DEST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DEST) as tmp:
        directory = Path(tmp)
        extras = [*crate_notices(directory), *examples(directory)]
        downloads = [package(target, bins, revision, timestamp, extras, directory)
                     for target, bins in pairs.items()]
        source = source_archive(revision, directory)
        if clean_revision() != revision:
            raise SystemExit("HEAD changed while packaging previews")
        for item in [*downloads, source]:
            (directory / item["file"]).replace(DEST / item["file"])
    (DEST / "SHA256SUMS").write_text("".join(
        f"{item['sha256']}  {item['file']}\n" for item in [*downloads, source]
    ))
    manifest = dict(version=VERSION, revision=revision, source=source, downloads=downloads,
                    engine=engine)
    INDEX.write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
