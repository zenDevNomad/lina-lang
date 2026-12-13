"""Generate WinGet and Chocolatey manifests from the reviewed Windows ZIP."""

import json
from pathlib import Path

manifest = json.loads(Path("website/src/generated/downloads.json").read_text())
version = manifest["version"]
item = next(d for d in manifest["downloads"] if d["target"] == "x86_64-pc-windows-gnu")
repo = "https://github.com/zenDevNomad/lina-lang"
url = f"{repo}/releases/download/cli-{version}/{item['file']}"
folder = Path(item["file"]).stem
digest = item["sha256"]
package = "MaximilianRalser.Lina"
schema = "1.28.0"
root = Path("target/windows")
winget = root / "winget"
tools = root / "chocolatey/tools"
winget.mkdir(parents=True, exist_ok=True)
tools.mkdir(parents=True, exist_ok=True)


def write(kind, suffix, fields):
    source = f"https://aka.ms/winget-manifest.{kind}.{schema}.schema.json"
    (winget / f"{package}{suffix}.yaml").write_text(
        f"""# yaml-language-server: $schema={source}

PackageIdentifier: {package}
PackageVersion: {version}
{fields}
ManifestType: {kind}
ManifestVersion: {schema}
""", encoding="utf-8"
    )


write("version", "", "DefaultLocale: en-US")
write("defaultLocale", ".locale.en-US", f"""PackageLocale: en-US
Publisher: Maximilian Ralser
PublisherUrl: https://ralser.me/
PublisherSupportUrl: {repo}/issues
PackageName: Lina
PackageUrl: https://lina-lang.up.railway.app/
License: Apache-2.0
LicenseUrl: {repo}/blob/cli-{version}/LICENSE
ShortDescription: Data transformation language, command-line tool and language server.
Tags:
- cli
- data-transformation
- json
- language-server
ReleaseNotesUrl: {repo}/releases/tag/cli-{version}""")
write("installer", ".installer", f"""InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: {folder}\\lina.exe
  PortableCommandAlias: lina
- RelativeFilePath: {folder}\\lina-lsp.exe
  PortableCommandAlias: lina-lsp
Commands:
- lina
- lina-lsp
Installers:
- Architecture: x64
  InstallerUrl: {url}
  InstallerSha256: {digest.upper()}""")

(tools.parent / "lina-lang.nuspec").write_text(f"""<?xml version="1.0"?>
<package xmlns="http://schemas.microsoft.com/packaging/2015/06/nuspec.xsd">
  <metadata>
    <id>lina-lang</id>
    <version>{version}</version>
    <authors>Maximilian Ralser</authors>
    <title>Lina</title>
    <projectUrl>https://lina-lang.up.railway.app/</projectUrl>
    <licenseUrl>{repo}/blob/cli-{version}/LICENSE</licenseUrl>
    <description>Lina data transformation language, CLI and language server for Windows x64.</description>
    <tags>lina cli data-transformation</tags>
  </metadata>
  <files><file src="tools\\**" target="tools" /></files>
</package>
""", encoding="utf-8")
(tools / "chocolateyinstall.ps1").write_text(f"""$ErrorActionPreference = 'Stop'
Install-ChocolateyZipPackage -PackageName 'lina-lang' -UnzipLocation $PSScriptRoot `
    -Url64bit '{url}' `
    -Checksum64 '{digest}' -ChecksumType64 'sha256'
""", encoding="utf-8")
