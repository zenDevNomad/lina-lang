// Platform targets of the VSIX packages and where to find their binaries.
// Pure logic, tested by test/package.test.mjs.

import path from "node:path";

// VS Code target -> Rust target triple. `npm run package -- --all` builds
// the first eight; linux-armhf is accepted with an explicit --target.
export const TARGETS = {
  "linux-x64": "x86_64-unknown-linux-gnu",
  "linux-arm64": "aarch64-unknown-linux-gnu",
  "alpine-x64": "x86_64-unknown-linux-musl",
  "alpine-arm64": "aarch64-unknown-linux-musl",
  "darwin-x64": "x86_64-apple-darwin",
  "darwin-arm64": "aarch64-apple-darwin",
  "win32-x64": "x86_64-pc-windows-msvc",
  "win32-arm64": "aarch64-pc-windows-msvc",
  "linux-armhf": "armv7-unknown-linux-gnueabihf",
};

export const DEFAULT_TARGETS = Object.keys(TARGETS).filter((target) => target !== "linux-armhf");

export const BINARIES = ["lina-lsp", "lina"];

export function executableFor(base, target) {
  return target.startsWith("win32") ? `${base}.exe` : base;
}

// Release archives that may hold a target's binaries:
// `lina-<version>-<triple>.tar.gz`, `lina-lsp-<version>-<triple>.zip`, …
export function archivesFor(fileNames, triple) {
  return fileNames
    .filter((name) => {
      const match = /^(.+)\.(tar\.gz|tgz|tar\.xz|zip)$/.exec(name);
      return match && match[1].startsWith("lina") && match[1].endsWith(`-${triple}`);
    })
    .sort();
}

// Directories under `binDir` that may hold a target's binaries, in order:
// cargo's layout (`<triple>/release`, `<triple>/dist`), a directory per
// triple or per VS Code target, and unpacked release archives
// (`lina-<version>-<triple>/`).
export function binaryDirs(binDir, target, dirNames) {
  const triple = TARGETS[target];
  const dirs = [
    path.join(binDir, triple, "release"),
    path.join(binDir, triple, "dist"),
    path.join(binDir, triple),
    path.join(binDir, target),
  ];
  for (const name of [...dirNames].sort()) {
    if (name.startsWith("lina") && name.endsWith(`-${triple}`)) {
      dirs.push(path.join(binDir, name));
    }
  }
  return dirs;
}

// The first existing file named `executable` in `dirs`, or undefined.
export function findBinary(dirs, executable, isFile) {
  for (const dir of dirs) {
    const candidate = path.join(dir, executable);
    if (isFile(candidate)) {
      return candidate;
    }
  }
  return undefined;
}

// Parses the command line into a plan: `{ targets, out, outDir, preRelease,
// skipMissing, binDir, server, cli }`, or `{ error }`.
export function planPackaging(values) {
  let targets;
  if (values.all) {
    targets = [...DEFAULT_TARGETS];
  } else {
    targets = (values.target || []).flatMap((value) => value.split(",")).map((value) => value.trim()).filter(Boolean);
  }
  if (targets.length === 0) {
    return { error: `pass --all or --target <target> (one of: ${Object.keys(TARGETS).join(", ")})` };
  }
  const unknown = targets.filter((target) => !(target in TARGETS));
  if (unknown.length > 0) {
    return { error: `unknown target ${unknown.join(", ")}; use one of: ${Object.keys(TARGETS).join(", ")}` };
  }
  if ((values.server || values.cli || values.out) && targets.length > 1) {
    return { error: "--server, --cli and --out apply to a single --target; use --bin-dir for several targets" };
  }
  return {
    targets: [...new Set(targets)],
    out: values.out,
    outDir: values["out-dir"] || ".",
    preRelease: Boolean(values["pre-release"]),
    skipMissing: Boolean(values["skip-missing"]),
    binDir: values["bin-dir"],
    server: values.server,
    cli: values.cli,
  };
}
