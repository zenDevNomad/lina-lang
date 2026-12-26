export const brew = "brew install zendevnomad/tap/lina";

// The install commands name the same files and checksums as the download links.
export const platforms = [
  ["mac","macOS","apple-logo"],
  ["linux","Linux","linux-logo"],
  ["windows","Windows","windows-logo"],
];

export function installer({ file, target, bytes, sha256 }) {
  const os = target.includes("apple") ? "mac" : target.includes("windows") ? "windows" : "linux";
  const arm = target.startsWith("aarch64");
  const arch = os === "mac" ? arm ? "Apple silicon" : "Intel" : arm ? "ARM64" : "x64";
  const name = file.replace(/\.(zip|tar\.gz)$/, "");
  const commands = os === "windows"
    ? `& {
  $ErrorActionPreference = 'Stop'
  $dir = '${name}'
  $expected = '${sha256}'
  if ((Get-FileHash -Algorithm SHA256 -LiteralPath "$dir.zip").Hash -ne $expected) {
    throw 'Lina archive checksum mismatch'
  }
  Expand-Archive -Path ".\\$dir.zip" -DestinationPath .
  $bin = Join-Path $env:LOCALAPPDATA 'Programs\\Lina'
  New-Item -ItemType Directory -Force -Path $bin | Out-Null
  Copy-Item ".\\$dir\\*.exe" $bin
  $env:Path = "$bin;$env:Path"
  lina --version
  lina-lsp --version
}`
    : `dir='${name}'
expected='${sha256}'
printf '%s  %s\\n' "$expected" "$dir.tar.gz" | ${os === "mac" ? "shasum -a 256" : "sha256sum"} -c - &&
  tar -xzf "$dir.tar.gz" &&
  mkdir -p "$HOME/.local/bin" &&
  install -m 755 "$dir/lina" "$dir/lina-lsp" "$HOME/.local/bin/" &&
  export PATH="$HOME/.local/bin:$PATH" &&
  lina --version &&
  lina-lsp --version`;
  return { os, arch, commands, size: (bytes/1048576).toFixed(1)+" MiB", kind: os==="windows" ? "ZIP" : "TAR.GZ" };
}

// Pin the signing workflow and branch as well as the repository.
export function verifyArgs(file) {
  return ["attestation", "verify", file, "--repo", "zenDevNomad/lina-lang",
    "--cert-identity", "https://github.com/zenDevNomad/lina-lang/.github/workflows/sign-downloads.yml@refs/heads/main",
    "--predicate-type", "https://lina-lang.up.railway.app/download/signature/v1"];
}
