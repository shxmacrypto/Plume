# Builds the Plume Suite (the browser, Plume Suite and every app in apps\) and its one installer:
# dist\PlumeSetup.exe (+ its SHA-256 checksum) and dist\apps.json (each app's version, size and SHA-256).
#
# Versions (since 2.0.0): Plume Suite has its version ([workspace.package] in Cargo.toml) and each app its own
# (apps\<name>\Cargo.toml). First the guard (tools\versions.py check): an app whose folder changed since the last
# release and whose version did not go up stops the build. Then each app whose version is already in the store of
# published programs (%USERPROFILE%\.plume\released, or $env:PLUME_RELEASED_STORE) is packed as that very file, so an
# update leaves it alone; the others are built. The store is filled from published installers only:
#   python tools\versions.py store-fill <published PlumeSetup.exe>      (release.ps1 does it after publishing)
#
# Requirements (Windows, no Visual Studio needed):
#   - Rust with the x86_64-pc-windows-gnu toolchain  (rustup default stable-x86_64-pc-windows-gnu)
#   - GNU binutils dlltool.exe + windres.exe (+ as.exe and their DLLs) from MSYS2's
#     mingw-w64-x86_64-binutils package, in $env:PLUME_BINUTILS (default: %USERPROFILE%\.mingw-binutils)
#   - Python 3.11 or later (tools\versions.py: standard library only)
#
# Usage:  .\build.ps1
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

$binutils = if ($env:PLUME_BINUTILS) { $env:PLUME_BINUTILS } else { "$env:USERPROFILE\.mingw-binutils" }
foreach ($tool in "dlltool.exe", "windres.exe") {
    if (-not (Test-Path (Join-Path $binutils $tool))) {
        Write-Host "Missing $tool in $binutils (set PLUME_BINUTILS, see README > Building)." -ForegroundColor Red
        exit 1
    }
}
$env:Path = "$binutils;$env:USERPROFILE\.cargo\bin;$env:Path"

# Published builds carry no path of this PC (user name): the cargo registry and the repository are renamed
# inside the exes, and PLUME_RELEASE drops the repository font fallback (plume-ui, apps/web).
$env:PLUME_RELEASE = "1"
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$PSScriptRoot=plume"

# 0. Each app's own version: the guard, then what is packed from the store and what is built
$python = if ($env:PLUME_PYTHON) { $env:PLUME_PYTHON } else { "python" }
& $python tools\versions.py check
if ($LASTEXITCODE -ne 0) { Write-Host "Version check failed: raise the version of the app named above (python tools\versions.py bump <app> patch), then build again." -ForegroundColor Red; exit 1 }
# Plume Mail is part of the suite since 1.3.0; PLUME_WITH_MAIL=0 leaves it out (read by Plume Suite, the launcher, versions.py)
$withMail = $env:PLUME_WITH_MAIL -ne "0"
$plan = (& $python tools\versions.py plan) | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or -not $plan) { Write-Host "tools\versions.py plan failed" -ForegroundColor Red; exit 1 }

# The suite's version, which Plume Suite and the installer must carry: a program of an earlier build is never packed
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
function Stop-OnOtherVersion($exe) {
    $info = (Get-Item $exe).VersionInfo
    $found = "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart)"
    if ($found -ne $version) { Write-Host "$exe says version $found, not $version (Cargo.toml): it is not from this build. Nothing packed." -ForegroundColor Red; exit 1 }
}

# 1. The programs: Plume Suite always (it has the suite's version), and each app whose version is not in the store
$pkgs = "-p plume-suite"
foreach ($p in $plan) {
    if ($p.stored) { Write-Host ("{0,-10} {1,-8} published file  {2}" -f $p.key, $p.version, $p.stored) }
    else { Write-Host ("{0,-10} {1,-8} built" -f $p.key, $p.version); $pkgs += " -p $($p.package)" }
}
# --target-dir: cargo writes where the lines below read, even in a shell where CARGO_TARGET_DIR is set (backslashes: windres)
cmd /c "cargo build --release --target-dir target $pkgs 2>&1"
if ($LASTEXITCODE -ne 0) { Write-Host "Build of the apps failed" -ForegroundColor Red; exit 1 }
Stop-OnOtherVersion target\release\plume-suite.exe

# 2. The installer, which carries the programs + WebView2Loader.dll
$env:PLUME_SUITE_EXE = (Resolve-Path target\release\plume-suite.exe).Path
$exeArgs = @()
foreach ($p in $plan) {
    $path = if ($p.stored) { $p.stored } else { (Resolve-Path "target\release\$($p.exe)").Path }
    # PLUME_CORE_EXE (Plume Web), PLUME_FEX_EXE, PLUME_MUSIC_EXE... read by launcher\build.rs
    $var = if ($p.key -eq "web") { "PLUME_CORE_EXE" } else { "PLUME_$($p.key.ToUpper())_EXE" }
    Set-Item "Env:$var" $path
    $exeArgs += "--exe"; $exeArgs += "$($p.key)=$path"
}
if (-not $withMail) { Remove-Item Env:PLUME_MAIL_EXE -ErrorAction SilentlyContinue }
$env:PLUME_LOADER_DLL = (Get-ChildItem "$env:USERPROFILE\.cargo\registry\src\*\webview2-com-sys-*\x64\WebView2Loader.dll" | Select-Object -Last 1).FullName
if (-not $env:PLUME_LOADER_DLL) { Write-Host "WebView2Loader.dll not found in the cargo registry" -ForegroundColor Red; exit 1 }
cmd /c "cargo build --release --target-dir launcher\target --manifest-path launcher\Cargo.toml 2>&1"
if ($LASTEXITCODE -ne 0) { Write-Host "Installer build failed" -ForegroundColor Red; exit 1 }
Stop-OnOtherVersion launcher\target\release\PlumeSetup.exe

# 3. Output: the installer + its checksum
New-Item -ItemType Directory -Force dist | Out-Null
Get-ChildItem dist | Remove-Item -Force -ErrorAction SilentlyContinue
Copy-Item launcher\target\release\PlumeSetup.exe dist\PlumeSetup.exe -Force
$hash = (Get-FileHash dist\PlumeSetup.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot\dist\PlumeSetup.exe.sha256", "$hash  PlumeSetup.exe`n")
# apps.json, published next to the installer: the hub and Plume Web read each app's version in it
& $python tools\versions.py apps-json dist\apps.json @exeArgs
if ($LASTEXITCODE -ne 0) { Write-Host "apps.json failed" -ForegroundColor Red; exit 1 }
Write-Host "OK -> $PSScriptRoot\dist\PlumeSetup.exe  v$version  ($([math]::Round((Get-Item dist\PlumeSetup.exe).Length / 1KB)) KB)"
