# Writes the winget manifests of a release, for a pull request to microsoft/winget-pkgs (opened by hand, AFTER the
# release is published on GitHub: winget downloads the installer from the release's address and checks its SHA-256).
#
#   .\tools\winget.ps1 1.6.0
#
# Reads dist\PlumeSetup.exe (built by build.ps1 / release.ps1 for that version), and writes into
# target\winget\<version>\ (never into dist: a sub-folder there breaks build.ps1):
#   shxmacrypto.PlumeSuite.yaml                  version
#   shxmacrypto.PlumeSuite.installer.yaml        installer (address, SHA-256, silent switches, user scope)
#   shxmacrypto.PlumeSuite.locale.en-US.yaml     default locale (English)
#   shxmacrypto.PlumeSuite.locale.fr-FR.yaml     French
# Then, if winget is on this PC: winget validate --manifest <folder>.
# In winget-pkgs the four files go to manifests\s\shxmacrypto\PlumeSuite\<version>\.
param([Parameter(Mandatory = $true)][string]$Version, [switch]$Force)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent

if ($Version -notmatch '^\d+\.\d+\.\d+$') { Write-Host "Usage: .\tools\winget.ps1 1.6.0" -ForegroundColor Red; exit 1 }
$exe = Join-Path $root "dist\PlumeSetup.exe"
if (-not (Test-Path $exe)) { Write-Host "Missing $exe (run build.ps1 or release.ps1 first)" -ForegroundColor Red; exit 1 }
# the installer must be the one of this version (its version resource: a.b.c.0)
$fileVersion = (Get-Item $exe).VersionInfo.FileVersion
if (-not $Force -and $fileVersion -and -not ($fileVersion -eq $Version -or $fileVersion -eq "$Version.0" -or $fileVersion -eq ($Version -replace '\.', ', ') + ", 0")) {
    Write-Host "dist\PlumeSetup.exe is version $fileVersion, not $Version (-Force to write the files anyway)" -ForegroundColor Red
    exit 1
}

$id = "shxmacrypto.PlumeSuite"
$schema = "1.28.0"
$repo = "https://github.com/shxmacrypto/plume"
$url = "$repo/releases/download/v$Version/PlumeSetup.exe"
$sha = (Get-FileHash $exe -Algorithm SHA256).Hash.ToUpper()
$out = Join-Path $root "target\winget\$Version"
New-Item -ItemType Directory -Force $out | Out-Null

# French text is written with \u escapes: this file stays ASCII
function Text([string]$s) { [regex]::Unescape($s) }
function Save([string]$name, [string[]]$lines) {
    $text = ($lines -join "`n") + "`n"
    [IO.File]::WriteAllText((Join-Path $out $name), $text, (New-Object Text.UTF8Encoding($false)))
}
$head = "# Created with tools/winget.ps1 (Plume Suite repository)"

Save "$id.yaml" @(
    $head
    "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.$schema.schema.json"
    ""
    "PackageIdentifier: $id"
    "PackageVersion: $Version"
    "DefaultLocale: en-US"
    "ManifestType: version"
    "ManifestVersion: $schema"
)

# PlumeSetup.exe: --quiet (or /s) installs or updates with no window at all and returns 0 (2: files not written,
# 3: shortcuts or the Installed apps entry not written). Per user, in %LOCALAPPDATA%\Programs\Plume, no admin rights.
# Its entry in Installed apps is HKCU\...\Uninstall\Plume: DisplayName "Plume Suite", Publisher "shxmacrypto",
# DisplayVersion = the version, QuietUninstallString = PlumeSetup.exe --uninstall-all --quiet.
Save "$id.installer.yaml" @(
    $head
    "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json"
    ""
    "PackageIdentifier: $id"
    "PackageVersion: $Version"
    "Platform:"
    "- Windows.Desktop"
    "MinimumOSVersion: 10.0.17763.0"
    "InstallerType: exe"
    "Scope: user"
    "InstallModes:"
    "- interactive"
    "- silent"
    "- silentWithProgress"
    "InstallerSwitches:"
    "  Silent: --quiet"
    "  SilentWithProgress: --quiet"
    "UpgradeBehavior: install"
    "ProductCode: Plume"
    "AppsAndFeaturesEntries:"
    "- DisplayName: Plume Suite"
    "  Publisher: shxmacrypto"
    "  ProductCode: Plume"
    "InstallationMetadata:"
    "  DefaultInstallLocation: '%LOCALAPPDATA%\Programs\Plume'"
    "Installers:"
    "- Architecture: x64"
    "  InstallerUrl: $url"
    "  InstallerSha256: $sha"
    "ManifestType: installer"
    "ManifestVersion: $schema"
)

$tags = "browser", "file-explorer", "music-player", "video-editor", "photo-editor", "pdf", "remote-control", "notepad", "lightweight", "rust"
Save "$id.locale.en-US.yaml" (@(
    $head
    "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json"
    ""
    "PackageIdentifier: $id"
    "PackageVersion: $Version"
    "PackageLocale: en-US"
    "Publisher: shxmacrypto"
    "PublisherUrl: https://github.com/shxmacrypto"
    "PublisherSupportUrl: $repo/issues"
    "Author: shxmacrypto"
    "PackageName: Plume Suite"
    "PackageUrl: $repo"
    "License: MIT"
    "LicenseUrl: $repo/blob/main/LICENSE"
    "Copyright: Copyright (c) 2026 shxmacrypto"
    "ShortDescription: Light, native apps for Windows, with one look."
    "Description: |-"
    "  A web browser, a file explorer, a music player, a video editor, a photo editor, remote control from your phone"
    "  and more, written in Rust, installed and updated together. Plume Suite installs, opens, updates and removes the"
    "  apps, for your account only, without administrator rights."
    "Moniker: plume-suite"
    "Tags:"
) + ($tags | ForEach-Object { "- $_" }) + @(
    "ReleaseNotesUrl: $repo/releases/tag/v$Version"
    "ManifestType: defaultLocale"
    "ManifestVersion: $schema"
))

Save "$id.locale.fr-FR.yaml" @(
    $head
    "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.locale.$schema.schema.json"
    ""
    "PackageIdentifier: $id"
    "PackageVersion: $Version"
    "PackageLocale: fr-FR"
    "Publisher: shxmacrypto"
    "PackageName: Plume Suite"
    "License: MIT"
    (Text "ShortDescription: Des applications l\u00e9g\u00e8res et natives pour Windows, avec un seul style.")
    "Description: |-"
    (Text "  Un navigateur, un explorateur de fichiers, un lecteur de musique, un \u00e9diteur vid\u00e9o, un \u00e9diteur photo, le")
    (Text "  contr\u00f4le du PC depuis le t\u00e9l\u00e9phone et plus, \u00e9crits en Rust, install\u00e9s et mis \u00e0 jour ensemble. Plume Suite")
    (Text "  installe, ouvre, met \u00e0 jour et retire les applications, pour votre compte seulement, sans droits administrateur.")
    "ReleaseNotesUrl: $repo/releases/tag/v$Version"
    "ManifestType: locale"
    "ManifestVersion: $schema"
)

Write-Host "Manifests of $Version -> $out  (SHA-256 $sha)"
if (Get-Command winget -ErrorAction SilentlyContinue) {
    winget validate --manifest $out
    if ($LASTEXITCODE -ne 0) { Write-Host "winget validate failed" -ForegroundColor Red; exit 1 }
} else {
    Write-Host "winget is not on this PC: not validated"
}
Write-Host "After the release is published: copy the four files to manifests\s\shxmacrypto\PlumeSuite\$Version\ in a fork of microsoft/winget-pkgs and open a pull request."
