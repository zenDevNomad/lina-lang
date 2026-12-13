// Packages platform-specific VSIX files with `lina-lsp` and `lina` bundled
// in `server/`. It never publishes; see PUBLISHING.md.
//
// One target, from explicit binaries:
//
//   npm run package -- --target linux-x64 \
//     --server ../../target/release/lina-lsp --cli ../../target/release/lina
//
// Every target, from a directory of release archives or cargo builds:
//
//   npm run package -- --all --bin-dir ../../dist --out-dir ../../dist/vsix
//
// `--bin-dir` is searched per target for `<triple>/release/`,
// `<triple>/dist/`, `<triple>/`, `<vscode-target>/`, unpacked archives
// `lina-<version>-<triple>/`, and archives `lina-<version>-<triple>.tar.gz`
// or `.zip` (also `lina-lsp-…`), which are unpacked into a temporary
// directory. With `--bin-dir` both binaries are required; `--skip-missing`
// skips a target that lacks one instead of failing. With only `--server`
// the CLI is not bundled and the extension uses `lina.cliPath` or `lina` on
// PATH. Without any of these options the VSIX contains whatever `server/`
// holds already.
//
// Other options: `--target` may be repeated or comma-separated, `--out`
// names the file for a single target, `--pre-release` marks a pre-release.

import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  statSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import {
  BINARIES,
  TARGETS,
  archivesFor,
  binaryDirs,
  executableFor,
  findBinary,
  planPackaging,
} from "./targets.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const serverDir = path.join(root, "server");

const { values } = parseArgs({
  options: {
    target: { type: "string", multiple: true },
    all: { type: "boolean" },
    server: { type: "string" },
    cli: { type: "string" },
    "bin-dir": { type: "string" },
    out: { type: "string" },
    "out-dir": { type: "string" },
    "pre-release": { type: "boolean" },
    "skip-missing": { type: "boolean" },
  },
});

const plan = planPackaging(values);
if (plan.error) {
  console.error(plan.error);
  process.exit(2);
}

function isFile(candidate) {
  try {
    return statSync(candidate).isFile();
  } catch {
    return false;
  }
}

function listNames(dir) {
  try {
    return readdirSync(dir);
  } catch {
    return [];
  }
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    stdio: "inherit",
    shell: process.platform === "win32" && command.endsWith(".cmd"),
    ...options,
  });
  return result.status ?? 1;
}

// Unpacks the target's release archives into a temporary directory and
// returns the directories that may hold the binaries.
function unpackArchives(binDir, triple, scratch) {
  const dirs = [];
  for (const archive of archivesFor(listNames(binDir), triple)) {
    const destination = path.join(scratch, archive.replace(/\.(tar\.gz|tgz|tar\.xz|zip)$/, ""));
    mkdirSync(destination, { recursive: true });
    const source = path.join(binDir, archive);
    const status =
      archive.endsWith(".zip") && process.platform === "linux"
        ? run("unzip", ["-q", "-o", source, "-d", destination])
        : run("tar", ["-xf", source, "-C", destination]);
    if (status !== 0) {
      throw new Error(`cannot unpack ${source}`);
    }
    dirs.push(destination);
    // Archives hold one top-level directory, `lina-<version>-<triple>/`.
    for (const name of listNames(destination)) {
      dirs.push(path.join(destination, name));
    }
  }
  return dirs;
}

// The binaries to bundle for a target: `{ "lina-lsp": path, lina: path }`,
// with entries left out when not given.
function binariesFor(target, scratch) {
  const found = {};
  if (plan.server) {
    found["lina-lsp"] = path.resolve(plan.server);
  }
  if (plan.cli) {
    found.lina = path.resolve(plan.cli);
  }
  if (plan.binDir) {
    const binDir = path.resolve(plan.binDir);
    const dirs = [
      ...binaryDirs(binDir, target, listNames(binDir)),
      ...unpackArchives(binDir, TARGETS[target], scratch),
    ];
    for (const base of BINARIES) {
      if (!found[base]) {
        const binary = findBinary(dirs, executableFor(base, target), isFile);
        if (binary) {
          found[base] = binary;
        }
      }
    }
  }
  for (const [base, file] of Object.entries(found)) {
    if (!isFile(file)) {
      throw new Error(`${base} for ${target}: ${file} is not a file`);
    }
  }
  return found;
}

// Preserve the crate and native runtime notices from release archives.
const NOTICES = [
  "NOTICE", "THIRD-PARTY-LICENSES.html", "THIRD-PARTY-LICENSES-lina-lsp.html",
  "COPYRIGHT-library.html", "LLVM-exception.txt", "MUSL-COPYRIGHT.txt",
  "COPYING.MinGW-w64-runtime.txt", "GCC-exception-3.1.txt", "GPL-3.0-or-later.txt",
];

function bundle(target, binaries) {
  rmSync(serverDir, { recursive: true, force: true });
  mkdirSync(serverDir, { recursive: true });
  for (const [base, file] of Object.entries(binaries)) {
    const name = executableFor(base, target);
    const destination = path.join(serverDir, name);
    copyFileSync(file, destination);
    chmodSync(destination, 0o755);
    console.log(`${target}: bundled ${file} as server/${name}`);
  }
  // A VSIX that ships the binaries ships their notices too.
  const dirs = [...new Set(Object.values(binaries).map((file) => path.dirname(file)))];
  for (const notice of NOTICES) {
    const source = dirs.map((dir) => path.join(dir, notice)).find(isFile);
    if (source) {
      copyFileSync(source, path.join(serverDir, notice));
      console.log(`${target}: bundled ${source} as server/${notice}`);
    } else if (notice.startsWith("THIRD-PARTY")) {
      console.warn(`${target}: no ${notice} next to the binaries; the VSIX lacks it`);
    }
  }
}

const vsce = path.join(root, "node_modules", ".bin", process.platform === "win32" ? "vsce.cmd" : "vsce");
if (!existsSync(vsce)) {
  console.error("vsce is not installed; run `npm ci` first");
  process.exit(2);
}
const outDir = path.resolve(plan.outDir);
mkdirSync(outDir, { recursive: true });
const touchesServer = Boolean(plan.server || plan.cli || plan.binDir);
const scratch = mkdtempSync(path.join(os.tmpdir(), "lina-vsix-"));
const written = [];
const skipped = [];
let failed = false;
try {
  for (const target of plan.targets) {
    let binaries;
    try {
      binaries = touchesServer ? binariesFor(target, scratch) : undefined;
    } catch (error) {
      console.error(error.message);
      failed = true;
      continue;
    }
    if (binaries) {
      const missing = plan.binDir ? BINARIES.filter((base) => !binaries[base]) : [];
      if (missing.length > 0) {
        const message = `${target}: no ${missing.join(" or ")} (${executableFor(missing[0], target)}) for ${TARGETS[target]} in ${plan.binDir}`;
        if (plan.skipMissing) {
          console.warn(`${message}; skipped`);
          skipped.push(target);
          continue;
        }
        console.error(message);
        failed = true;
        continue;
      }
      if (!binaries.lina) {
        console.warn(`${target}: lina is not bundled; Run with Sample Data uses lina.cliPath or lina on PATH`);
      }
      bundle(target, binaries);
    }
    const out = path.resolve(plan.out ?? path.join(outDir, `lina-vscode-${target}.vsix`));
    const args = ["package", "--target", target, "--out", out];
    if (plan.preRelease) {
      args.push("--pre-release");
    }
    if (run(vsce, args, { cwd: root }) !== 0) {
      console.error(`${target}: vsce package failed`);
      failed = true;
      continue;
    }
    written.push(out);
  }
} finally {
  rmSync(scratch, { recursive: true, force: true });
  if (touchesServer && plan.targets.length > 1) {
    rmSync(serverDir, { recursive: true, force: true });
  }
}

for (const file of written) {
  console.log(`wrote ${file}`);
}
if (skipped.length > 0) {
  console.log(`skipped ${skipped.join(", ")}`);
}
process.exit(failed || written.length === 0 ? 1 : 0);
