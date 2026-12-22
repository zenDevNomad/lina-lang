// Exercise the published install commands in a disposable home on the target OS.
// Pass a downloads directory to check local archives before deploying.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import manifest from "../src/generated/downloads.json" with { type: "json" };
import { installer, verifyArgs } from "../src/lib/install.mjs";
import { production } from "../src/site.mjs";

// Only gh needs the workflow token. Keep it out of the installation and test processes.
const ghEnv = { ...process.env };
delete process.env.GH_TOKEN;

function verifyPublished(path) {
  // Local packages are tested before signing. Check every public download.
  if (process.argv[2]) return;
  execFileSync("gh", verifyArgs(path), { env: ghEnv, stdio: "inherit", timeout: 60000 });
  console.log("Signature verified:", path);
}

const arch = { arm64: "aarch64", x64: "x86_64" }[process.arch];
const system = { darwin: "apple-darwin", linux: "unknown-linux-musl", win32: "pc-windows-gnu" }[process.platform];
const target = `${arch}-${system}`;
if (process.env.DOWNLOAD_TARGET) assert.equal(target, process.env.DOWNLOAD_TARGET);
const item = manifest.downloads.find(entry => entry.target === target);
assert.ok(item, `No download for ${target}`);
const windows = process.platform === "win32";
const revision = manifest.revision.slice(0, 12);
const name = `lina-${manifest.version}-${revision}-${target}-signed`;

// The installer interpolates the archive name and digest into shell commands.
assert.match(manifest.version, /^[0-9A-Za-z.-]+$/);
assert.match(manifest.revision, /^[a-f0-9]{40}$/);
assert.match(item.sha256, /^[a-f0-9]{64}$/);
assert.equal(item.file, name + (windows ? ".zip" : ".tar.gz"));
const bytes = process.argv[2]
  ? readFileSync(join(process.argv[2], item.file))
  : await download();
assert.equal(bytes.length, item.bytes);
assert.equal(createHash("sha256").update(bytes).digest("hex"), item.sha256);
console.log(item.file, item.sha256);

async function download() {
  const response = await fetch(`${production}/cli/${item.file}`, {
    redirect: "error", signal: AbortSignal.timeout(60000),
  });
  assert.equal(response.status, 200);
  return Buffer.from(await response.arrayBuffer());
}

const home = mkdtempSync(join(tmpdir(), "lina-install-"));
try {
  const options = {
    cwd: home, encoding: "utf8", timeout: 60000,
    env: { ...process.env, HOME: home, LOCALAPPDATA: home, NO_COLOR: "1" },
  };
  writeFileSync(join(home, item.file), bytes);
  verifyPublished(join(home, item.file));
  const install = ({ commands }) => windows
    ? execFileSync("pwsh", ["-NoProfile", "-NonInteractive", "-Command", commands], options)
    : execFileSync("sh", ["-ec", commands], options);
  // A valid archive paired with a wrong digest must stop before extraction.
  assert.throws(() => install(installer({ ...item, sha256: "0".repeat(64) })), error => error.status !== 0);
  assert.ok(!existsSync(join(home, name)), "checksum mismatch extracted files");
  console.log("Rejected an incorrect checksum before extraction");
  install(installer(item));
  // A developer toolchain on PATH could hide a missing runtime DLL.
  if (windows) {
    const { SystemRoot } = process.env;
    assert.ok(SystemRoot);
    options.env = {
      SystemRoot, TEMP: home, TMP: home, LOCALAPPDATA: home, NO_COLOR: "1",
      Path: join(SystemRoot, "System32") + ";" + SystemRoot,
    };
  }
  const folder = join(home, name);
  const notices = [
    "LICENSE", "NOTICE", "COPYRIGHT-library.html", "LLVM-exception.txt",
    "THIRD-PARTY-LICENSES.html", "THIRD-PARTY-LICENSES-lina-lsp.html",
  ];
  if (system === "unknown-linux-musl") notices.push("MUSL-COPYRIGHT.txt");
  if (windows) notices.push("COPYING.MinGW-w64-runtime.txt", "GCC-exception-3.1.txt", "GPL-3.0-or-later.txt");
  for (const file of notices) {
    const info = statSync(join(folder, file));
    assert.ok(info.isFile() && info.size > 0, file);
  }
  console.log(notices.length, "notice files checked");
  const bin = windows ? join(home, "Programs", "Lina") : join(home, ".local", "bin");
  const executable = tool => join(bin, tool + (windows ? ".exe" : ""));
  if (process.platform === "darwin") {
    const requirement = 'anchor apple generic and certificate leaf[subject.OU] = "H5URHZH4HJ" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists';
    execFileSync("codesign", ["--verify", "--strict", `-R=${requirement}`, executable("lina"), executable("lina-lsp")], { stdio: "inherit", timeout: 60000 });
    console.log("Apple Developer ID signature verified");
  }
  for (const tool of ["lina", "lina-lsp"]) {
    const digest = createHash("sha256").update(readFileSync(executable(tool))).digest("hex");
    assert.equal(digest, item.binaries[tool + (windows ? ".exe" : "")], tool);
    verifyPublished(executable(tool));
    const version = execFileSync(executable(tool), ["--version"], options).trim();
    assert.equal(version, `${tool} ${manifest.version} (commit ${revision})`);
    console.log(version);
  }
  execFileSync(executable("lina-lsp"), [], { ...options, input: "" });
  console.log("Language server started and exited on EOF");
  const runExample = (...args) => execFileSync(executable("lina"), args, { ...options, cwd: folder });
  runExample("check", "parcel.lina");
  runExample("test", "parcel.case.yaml");
  const parcels = runExample("run", "-f", "parcel.lina", "-i", "payload=parcels.csv");
  assert.deepEqual(JSON.parse(parcels), [{ parcelId: "007", weightKg: 0.75 }]);
  const postage = runExample("run", "-f", "postage.lina", "-i", "payload=payload.json",
    "-i", "vars=vars.json", "-i", "attributes=attributes.json");
  assert.equal(JSON.parse(postage).postage, 38.5);
  const csv = execFileSync(executable("lina"), [
    "run", "--untrusted", "-f", "mail.lina", "-i", "payload=parcels.json",
  ], { ...options, cwd: folder });
  assert.equal(csv.trim().replaceAll("\r\n", "\n"), "city,kg\nOSLO,0.75\nKYOTO,2");
  console.log("Bundled examples passed on", target);
  const cases = join(import.meta.dirname, "../../tests/conformance/cli");
  const report = execFileSync(executable("lina"), ["test", "--json", cases], options);
  const { passed, total } = JSON.parse(report);
  assert.ok(total > 0);
  assert.equal(passed, total);
  console.log(passed, "conformance cases passed");
} finally {
  rmSync(home, { recursive: true, force: true });
}
