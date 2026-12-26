import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

export function checksum(binary) {
  return createHash("sha256").update(readFileSync(binary)).digest("hex");
}

// Only link to a commit when it contains the measured code and fixtures.
export function connectorRevision(directory) {
  const git = (...args) => execFileSync("git", args, { cwd: directory, encoding: "utf8" }).trim();
  return git("status", "--porcelain", "--", "src", "pom.xml", ".mvn", "mvnw", "icon")
    ? null : git("rev-parse", "HEAD");
}

// The benchmark flow may select a local release candidate instead of the
// packaged worker. Never attribute that binary to the bundle's Git revision.
export function benchmarkWorker(connector, xml, cliDirectory) {
  const config = xml.match(/<lina:config\b[^>]*\/>/)?.[0];
  if (!config) throw new Error("Missing benchmark connector configuration");
  if (/\bserveBinary\s*=/.test(config)) {
    const binary = config.match(/\bserveBinary\s*=\s*["']([^"'&]+)["']/)?.[1];
    if (!binary || !isAbsolute(binary)) throw new Error("Use an absolute serveBinary path in the benchmark flow");
    const version = execFileSync(binary, ["--version"], { encoding: "utf8" }).match(/^lina (\S+)/)?.[1];
    if (!version) throw new Error("Unknown worker version");
    return { revision: null, workerVersion: version, workerSha256: checksum(binary) };
  }
  const root = join(connector, "src/main/resources/META-INF/lina-native");
  const { revision, version, sha256, sourceSha256 } = JSON.parse(readFileSync(join(root, "workers.json"), "utf8"));
  const os = { darwin: "macos", linux: "linux", win32: "windows" }[process.platform];
  const arch = { arm64: "aarch64", x64: "x86_64" }[process.arch];
  const name = process.platform === "win32" ? "lina.exe" : "lina";
  const path = `${os}-${arch}/${name}`;
  const pinned = revision ? /^[a-f0-9]{40}$/.test(revision) && !sourceSha256
    : revision === null && /^[a-f0-9]{64}$/.test(sourceSha256);
  if (!version || !sha256?.[path] || !pinned) throw new Error(`Missing worker metadata for ${path}`);
  const bytes = readFileSync(join(root, path));
  const workerSha256 = createHash("sha256").update(bytes).digest("hex");
  if (workerSha256 !== sha256[path]) throw new Error(`Bundled worker checksum mismatch for ${path}`);
  // The full suite runs this same executable as its CLI, even if PATH has an older release.
  if (cliDirectory) writeFileSync(join(cliDirectory, name), bytes, { mode: 0o700, flag: "wx" });
  return { revision, workerVersion: version, workerSha256, bundled: true, sourceSha256 };
}
