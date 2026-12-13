param([ValidateSet("winget", "scoop", "chocolatey")][string]$Manager)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$manifest = Get-Content -Raw website/src/generated/downloads.json | ConvertFrom-Json
$expected = "$($manifest.version) (commit $($manifest.revision.Substring(0,12)))"

switch ($Manager) {
    "winget" {
        # The runner image ships WinGet 1.11, which predates schema 1.28.
        $release = "https://github.com/microsoft/winget-cli/releases/download/v1.30.320"
        $bundle = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle"
        Invoke-WebRequest "$release/$bundle" -OutFile $bundle
        if ((Get-FileHash $bundle).Hash -ne "b2e5161a4e767b18965712a709ddb1b9c01e277a315deb0e125637fa2e627a3c") {
            throw "Incorrect App Installer digest"
        }
        $deps = "DesktopAppInstaller_Dependencies.zip"
        Invoke-WebRequest "$release/$deps" -OutFile $deps
        if ((Get-FileHash $deps).Hash -ne "30201a7a84d2204ec2f22729794f86f726cde5c6f33437d1e54a2bc113b500a0") {
            throw "Incorrect App Installer dependencies digest"
        }
        Expand-Archive $deps -DestinationPath dependencies
        $frameworks = (Get-ChildItem dependencies/x64/*.appx).FullName
        Add-AppxPackage -Path $bundle -DependencyPath $frameworks -ForceApplicationShutdown
        winget --version
        winget validate --manifest target/windows/winget
        winget settings --enable LocalManifestFiles
        winget install --manifest target/windows/winget --scope user --disable-interactivity
        $bin = "$env:LOCALAPPDATA/Microsoft/WinGet/Links"
    }
    "scoop" {
        $installer = "https://raw.githubusercontent.com/ScoopInstaller/Install/e983215f03f87e63e341337fe106fb5fc9c35bd1/install.ps1"
        Invoke-WebRequest $installer -OutFile install.ps1
        if ((Get-FileHash install.ps1).Hash -ne "4d2e09ddc6deba5268dc8125f5234c16327cc3f39b104172e91fe3838ac9c639") {
            throw "Incorrect Scoop installer digest"
        }
        pwsh -NoProfile -File ./install.ps1 -RunAsAdmin
        $bin = "$HOME/scoop/shims"
        & "$bin/scoop.cmd" bucket add zendevnomad https://github.com/zenDevNomad/scoop-bucket
        & "$bin/scoop.cmd" install zendevnomad/lina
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
