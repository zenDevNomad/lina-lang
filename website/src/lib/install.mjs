// The install commands name the same files and checksums as the download links.
export const platforms = [
  ["mac","macOS","apple-logo"],
  ["linux","Linux","linux-logo"],
  ["windows","Windows","windows-logo"],
];

export function installer({ file, sha256, target, bytes }) {
  const os = target.includes("apple") ? "mac" : target.includes("windows") ? "windows" : "linux";
  const arm = target.startsWith("aarch64");
  const arch = os === "mac" ? arm ? "Apple silicon" : "Intel" : arm ? "ARM64" : "x64";
  const name = file.replace(/\.(zip|tar\.gz)$/, "");
  const checksum = os === "mac" ? "shasum -a 256" : "sha256sum";
  const verifyApple = os === "mac" ? `
  codesign --verify --strict -R='anchor apple generic and certificate leaf[subject.OU] = "H5URHZH4HJ" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists' ${name}/lina ${name}/lina-lsp &&` : "";
  const commands = os === "windows"
    ? `& {
  $archive = ".\\${file}"
  $expected = "${sha256}"
  if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $expected) {
    throw "Checksum mismatch"
  }
  Expand-Archive -Path $archive -DestinationPath .
  $bin = Join-Path $env:LOCALAPPDATA 'Programs\\Lina'
  New-Item -ItemType Directory -Force -Path $bin | Out-Null
  Copy-Item ".\\${name}\\*.exe" $bin
  $env:Path = "$bin;$env:Path"
  lina --version
}`
    : `archive='${file}'
sha='${sha256}'
printf '%s  %s\\n' "$sha" "$archive" | ${checksum} -c - &&
  tar -xzf "$archive" &&${verifyApple}
  mkdir -p "$HOME/.local/bin" &&
  install -m 755 ${name}/lina ${name}/lina-lsp "$HOME/.local/bin/" &&
  export PATH="$HOME/.local/bin:$PATH" &&
  lina --version`;
  return { os, arch, commands, size: (bytes/1048576).toFixed(1)+" MiB", kind: os==="windows" ? "ZIP" : "TAR.GZ" };
}

// Pin the signing workflow and branch as well as the repository.
export function verifyArgs(file) {
  return ["attestation", "verify", file, "--repo", "zenDevNomad/lina-lang",
    "--cert-identity", "https://github.com/zenDevNomad/lina-lang/.github/workflows/sign-downloads.yml@refs/heads/main",
    "--predicate-type", "https://lina-lang.up.railway.app/download/#signature-v1"];
}
