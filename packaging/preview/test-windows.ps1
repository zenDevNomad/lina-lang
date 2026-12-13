param([ValidateSet("winget", "scoop", "chocolatey")][string]$Manager)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$manifest = Get-Content -Raw website/src/generated/downloads.json | ConvertFrom-Json
$expected = "$($manifest.version) (commit $($manifest.revision.Substring(0,12)))"

switch ($Manager) {
    "winget" {
        if (!(Get-Command winget -ErrorAction SilentlyContinue)) {
            Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe
        }
        winget --version
        winget validate --manifest target/windows/winget
        winget settings --enable LocalManifestFiles
        winget install --manifest target/windows/winget --scope user --disable-interactivity
        $bin = "$env:LOCALAPPDATA/Microsoft/WinGet/Links"
    }
    "scoop" {
        $scoop = "$HOME/scoop/apps/scoop/current"
        git clone --quiet https://github.com/ScoopInstaller/Scoop.git $scoop
        git -C $scoop checkout --quiet fdd8f6a77e42e9650a53b0a6f033b92f263e6dc5
        & "$scoop/bin/scoop.ps1" bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
        & "$scoop/bin/scoop.ps1" install zendevnomad/lina
        $bin = "$HOME/scoop/shims"
    }
    "chocolatey" {
        $packages = New-Item -ItemType Directory packages
        choco pack target/windows/chocolatey/lina-lang.nuspec --output-directory $packages.FullName
        choco install lina-lang --pre --source $packages.FullName -y --no-progress
        $bin = "$env:ChocolateyInstall/bin"
    }
}
foreach ($name in "lina", "lina-lsp") {
    $version = & "$bin/$name.exe" --version
    Write-Output $version
    if ($version -ne "$name $expected") { throw "Unexpected version for $name" }
}
if ((& "$bin/lina.exe" run '6 * 7') -ne "42") { throw "CLI smoke test failed" }
