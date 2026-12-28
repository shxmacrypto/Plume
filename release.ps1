# Publishes a new version of Plume on GitHub Releases - one command.
#
# First write what's new under "## 0.6.0" in CHANGELOG.md: those lines become the release notes.
# (If the section is missing, the script adds it with a placeholder and stops so you can fill it in.)
#
#   .\release.ps1 0.6.0                      # bump, build, commit, tag, push, publish
#   .\release.ps1 0.6.0 -Notes "Fixes ..."     # custom release notes (default: the CHANGELOG section)
#   .\release.ps1 0.6.0 -DryRun              # show what would happen, change nothing
#
# The download link https://github.com/<owner>/<repo>/releases/latest/download/PlumeSetup.exe
# always points to the newest release, so the website never needs to change.
# Plume itself checks for it at every start and installs it in one click.
#
# Versions (since 2.0.0): the version given here is Plume Suite's, the release's tag (it must stay above the last
# one: installed hubs compare the tag with their own). Each app has its own version in apps\<name>\Cargo.toml: raise
# it for every app you changed before releasing (python tools\versions.py bump music minor; python tools\versions.py
# table shows them all). build.ps1 stops when an app changed without a new version, packs each app whose version
# was already published as that very file (the store, %USERPROFILE%\.plume\released), and writes dist\apps.json,
# uploaded with the installer: the hub and Plume Web read each app's version in it. Once published, the new
# installer's programs go into the store (step 6), so the next release can pack the apps it does not change.
param(
    [Parameter(Mandatory = $true, Position = 0)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$Notes = "",
    [switch]$DryRun
)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$tag = "v$Version"
$utf8 = New-Object System.Text.UTF8Encoding($false)
function Read-Text($p) { [IO.File]::ReadAllText((Join-Path $PSScriptRoot $p)) }
function Write-Text($p, $s) { if (-not $DryRun) { [IO.File]::WriteAllText((Join-Path $PSScriptRoot $p), $s, $utf8) } }
function Step($s) { Write-Host "`n==> $s" -ForegroundColor Cyan }

# GitHub repository: taken from the git remote, otherwise from apps/web/src/main.rs (const REPO)
$repo = ([regex]::Match((Read-Text "apps\web\src\main.rs"), 'const REPO: &str = "([^"]+)"')).Groups[1].Value
$isGit = Test-Path (Join-Path $PSScriptRoot ".git")
$published = $false
# git runs through cmd (like cargo in build.ps1): it prints progress on stderr, which
# Windows PowerShell would otherwise turn into a terminating error under "Stop".
if ($isGit) {
    $remote = cmd /c "git remote get-url origin 2>nul"
    if ("$remote" -match 'github\.com[:/]([^/]+/[^/.]+?)(\.git)?$') { $repo = $Matches[1] }
}
Write-Host "Plume $tag  ->  github.com/$repo$(if ($DryRun) { '   (dry run: nothing is changed)' })" -ForegroundColor Green

# Only files chosen on purpose go into the release commit: a file that is not in git yet (and not ignored) stops the
# release until it is added with git add (or ignored, or moved away). Checked now, before the build, and again
# before the commit, which stages tracked changes only (git add -u).
function Stop-OnUntracked {
    $untracked = @(cmd /c "git ls-files --others --exclude-standard 2>nul" | Where-Object { $_ })
    if ($untracked.Count -eq 0) { return }
    Write-Host "These files are not in git yet, so they would not be part of the release:" -ForegroundColor Red
    $untracked | ForEach-Object { Write-Host "  $_" }
    Write-Host "Add the ones that belong to it (git add <file>), ignore or move the others, then run this again." -ForegroundColor Red
    if (-not $DryRun) { exit 1 }
}
# The release's tag must be on the commit being released. After a correction it is still on the earlier commit, and
# git would push it as "up to date": the release would then be the old files. Checked now and again before the push.
function Stop-OnEarlierTag {
    $tagged = cmd /c "git rev-list -n 1 refs/tags/$tag 2>nul"
    if (-not $tagged) { return }
    cmd /c "git diff --quiet HEAD >nul 2>nul"
    if (-not $LASTEXITCODE -and $tagged -eq (cmd /c "git rev-parse HEAD")) { return }
    Write-Host "The tag $tag is already there, on an earlier commit ($($tagged.Substring(0, 7))): what changed since would not be in the release." -ForegroundColor Red
    Write-Host "If $tag is already published (https://github.com/$repo/releases), leave the tag and release a new version instead."
    Write-Host "If it is not, delete the tag here and on GitHub, then run this again (it makes the tag on the new commit):"
    Write-Host "  git tag -d $tag"
    Write-Host "  git push origin :refs/tags/$tag"
    if (-not $DryRun) { exit 1 }
}
if ($isGit) { Stop-OnUntracked; Stop-OnEarlierTag }

Step "1/6 Version $Version in Cargo.toml + launcher/Cargo.toml (+ REPO in apps/web/src/main.rs)"
# Cargo.toml holds Plume Suite's version ([workspace.package]); each app has its own (apps\<name>\Cargo.toml, not
# changed here); the launcher has its own
foreach ($f in "Cargo.toml", "launcher\Cargo.toml") {
    $re = [regex]'(?m)^version = "[^"]+"'
    Write-Text $f ($re.Replace((Read-Text $f), "version = `"$Version`""))
}
Write-Text "apps\web\src\main.rs" ([regex]::Replace((Read-Text "apps\web\src\main.rs"), 'const REPO: &str = "[^"]+"', "const REPO: &str = `"$repo`""))
# each app's version since the last release (the guard itself runs in build.ps1)
$python = if ($env:PLUME_PYTHON) { $env:PLUME_PYTHON } else { "python" }
& $python tools\versions.py table
if ($LASTEXITCODE -ne 0) {
    Write-Host "An app changed without a new version (see above): python tools\versions.py bump <app> patch, then run this again." -ForegroundColor Red
    if (-not $DryRun) { exit 1 }
}

Step "2/6 Release notes"
$placeholder = "- (describe the changes)"
$changelog = Read-Text "CHANGELOG.md"
$section = [regex]::Match($changelog, "(?ms)^## \[?$([regex]::Escape($Version))\]?[^\n]*\n(.*?)(?=^## |\z)")
if (-not $Notes -and -not $section.Success) {
    # No section yet: add one for the user to fill in
    $date = Get-Date -Format "yyyy-MM-dd"
    Write-Text "CHANGELOG.md" (([regex]'(?m)^## ').Replace($changelog, "## $Version - $date`n`n$placeholder`n`n## ", 1))
    $Notes = $placeholder
} elseif (-not $Notes) { $Notes = $section.Groups[1].Value.Trim() }
if ($Notes.Contains($placeholder)) {
    Write-Host "Write what's new under '## $Version' in CHANGELOG.md (replace the placeholder line), then run this again." -ForegroundColor Yellow
    if (-not $DryRun) { exit 1 }
}
# French notes (CHANGELOG.fr.md) feed the website's release notes page in French
$frNotes = Join-Path $PSScriptRoot "CHANGELOG.fr.md"
if ((Test-Path $frNotes) -and -not ([IO.File]::ReadAllText($frNotes) -match "(?m)^## \[?$([regex]::Escape($Version))\]?")) {
    Write-Host "CHANGELOG.fr.md has no '## $Version' section yet: the French release notes page will not show this version." -ForegroundColor Yellow
}
Write-Host $Notes

Step "3/6 Build"
if (-not $DryRun) {
    & "$PSScriptRoot\build.ps1"
    if ($LASTEXITCODE) { Write-Host "Build failed, nothing published." -ForegroundColor Red; exit 1 }
} else { Write-Host "(skipped) .\build.ps1 -> dist\PlumeSetup.exe + dist\PlumeSetup.exe.sha256 + dist\apps.json" }

# Website (web\PlumeSite, its own repository): the version and size it shows when GitHub does not answer
$siteCfg = "..\..\PlumeSite\js\config.js"
if (Test-Path (Join-Path $PSScriptRoot $siteCfg)) {
    $setup = Join-Path $PSScriptRoot "dist\PlumeSetup.exe"
    $bytes = if (Test-Path $setup) { (Get-Item $setup).Length } else { 0 }
    $js = ([regex]"version: '[^']*'").Replace((Read-Text $siteCfg), "version: '$Version'", 1)
    if ($bytes) { $js = ([regex]"bytes: \d+").Replace($js, "bytes: $bytes", 1) }
    Write-Text $siteCfg $js
    Write-Host "$(if ($DryRun) { '(skipped) ' })Website js\config.js -> $Version, $bytes bytes. Also update its What's new section, then commit and push PlumeSite with GitHub Desktop." -ForegroundColor Yellow
    # its "Release notes" page: CHANGELOG.md + CHANGELOG.fr.md (write the French notes before releasing)
    & (Join-Path $PSScriptRoot "tools\site-notes.ps1") -DryRun:$DryRun
}

# Video of "what's new" (optional): docs\whatsnew\<version>\whatsnew.json may name one in video.file.
# It is a file of the GitHub release (step 5), never in git (.gitignore): check it before committing.
$video = $null
$wnJson = "docs\whatsnew\$Version\whatsnew.json"
if (Test-Path (Join-Path $PSScriptRoot $wnJson)) {
    try { $wn = (Read-Text $wnJson) | ConvertFrom-Json }
    catch { Write-Host "$wnJson is not valid JSON: $($_.Exception.Message)" -ForegroundColor Red; exit 1 }
    if ($wn.video -and $wn.video.file) {
        $videoFile = "$($wn.video.file)"
        $videoMax = 134217728   # 128 MiB, as the app refuses above
        if ($videoFile -cnotmatch '^[a-z0-9_-]{1,60}\.mp4\z') {
            Write-Host "Video name '$videoFile' in $wnJson is not allowed: small letters, digits, - and _ (60 at most), then .mp4." -ForegroundColor Red; exit 1
        }
        $video = "docs\whatsnew\$Version\$videoFile"
        $videoPath = Join-Path $PSScriptRoot $video
        if (-not (Test-Path $videoPath -PathType Leaf)) {
            Write-Host "The video named in whatsnew.json is missing: put $videoFile in docs\whatsnew\$Version\ (next to whatsnew.json), then run this again." -ForegroundColor Red; exit 1
        }
        $videoBytes = (Get-Item $videoPath).Length
        if ($videoBytes -gt $videoMax) {
            Write-Host "The video $video is $videoBytes bytes: more than 128 MB ($videoMax bytes), the app would refuse it. Export it smaller, then run this again." -ForegroundColor Red; exit 1
        }
        if ($isGit) {
            cmd /c "git ls-files --error-unmatch -- `"docs/whatsnew/$Version/$videoFile`" >nul 2>nul"
            if (-not $LASTEXITCODE) {
                Write-Host "The video $video is in git: it must not be (git rm --cached `"$video`", check .gitignore), then run this again." -ForegroundColor Red; exit 1
            }
        }
        Write-Host "Video of what's new: $video ($videoBytes bytes), uploaded to the release in step 5." -ForegroundColor Green
    }
}

Step "4/6 Commit, tag, push"
if (-not $isGit) {
    Write-Host "Not a git repository yet: skipped. (git init; git remote add origin https://github.com/$repo.git)" -ForegroundColor Yellow
} elseif ($DryRun) {
    Write-Host "(skipped) git add -u; git commit -m 'Release $tag'; git tag $tag; git push -u origin HEAD; git push origin $tag"
} else {
    Stop-OnUntracked
    cmd /c "git add -u 2>&1"
    cmd /c "git commit -m `"Release $tag`" 2>&1"          # nothing to commit on a re-run: fine
    cmd /c "git diff --quiet HEAD >nul 2>nul"             # but then nothing may be left to commit
    if ($LASTEXITCODE) { Write-Host "The commit was not made, or not completely (see above): nothing pushed, nothing published. Fix it, then run this again." -ForegroundColor Red; exit 1 }
    Stop-OnEarlierTag
    cmd /c "git tag -a $tag -m `"Plume $Version`" 2>&1"   # already there, on this commit, on a re-run: fine
    cmd /c "git push -u origin HEAD 2>&1"
    if ($LASTEXITCODE) { Write-Host "git push failed: does github.com/$repo exist, and is it 'origin' (git remote -v)? Fix it, then run this again." -ForegroundColor Red; exit 1 }
    cmd /c "git push origin $tag 2>&1"
    if ($LASTEXITCODE) { Write-Host "Pushing the tag $tag failed, nothing published." -ForegroundColor Red; exit 1 }
}

Step "5/6 Publish on GitHub Releases"
# apps.json: each app's version (the hub and Plume Web read it; without it they fall back to the tag alone)
$assets = "dist\PlumeSetup.exe", "dist\PlumeSetup.exe.sha256", "dist\apps.json"
if ($video) { $assets += $video }   # uploaded under its file name, which is video.file
if ($DryRun) {
    Write-Host "(skipped) gh release create $tag $($assets -join ' ') --title 'Plume Suite $Version'"
} elseif (Get-Command gh -ErrorAction SilentlyContinue) {
    # the notes go through a file: Windows PowerShell cuts an argument that holds a double quote
    $notesFile = Join-Path $PSScriptRoot "dist\release-notes-$Version.md"
    [IO.File]::WriteAllText($notesFile, $Notes, $utf8)
    gh release create $tag @assets --repo $repo --title "Plume Suite $Version" --notes-file $notesFile
    if ($LASTEXITCODE) {
        Write-Host "gh failed (see above): the tag $tag is pushed, but the release is not published, or not completely." -ForegroundColor Red
        Write-Host "Look at https://github.com/$repo/releases before anything else:"
        Write-Host "- $tag is not there, or only as a draft (delete it): fix what gh says, then run this again."
        Write-Host "- $tag is published: do not run this again (it would build other files). Only the store is left (step 6):"
        Write-Host "  python tools\versions.py store-fill <the PlumeSetup.exe of that release>"
        exit 1
    }
    Write-Host "Published: https://github.com/$repo/releases/tag/$tag" -ForegroundColor Green
    $published = $true
} else {
    # Without the GitHub CLI: open the prefilled release page, the user drops the files from dist\ (and the video)
    $url = "https://github.com/$repo/releases/new?tag=$tag&title=" + [uri]::EscapeDataString("Plume Suite $Version")
    $full = $null
    try { $full = $url + "&body=" + [uri]::EscapeDataString($Notes) } catch { }   # .NET refuses very long strings
    if ($full -and $full.Length -le 7000) {
        $url = $full
    } else {
        # Notes too long for an address (GitHub refuses it): tag + title in the page, notes on the clipboard
        try {
            Set-Clipboard -Value $Notes
            Write-Host "The release notes are too long for the page address, so they are NOT in the page." -ForegroundColor Yellow
            Write-Host "They are on the clipboard: click in the description box and press Ctrl+V." -ForegroundColor Yellow
        } catch {
            $nf = Join-Path $PSScriptRoot "dist\release-notes-$Version.md"
            [IO.File]::WriteAllText($nf, $Notes, $utf8)
            Write-Host "The release notes are too long for the page address and the clipboard is not available." -ForegroundColor Yellow
            Write-Host "Copy them from $nf into the description box." -ForegroundColor Yellow
        }
    }
    Start-Process $url
    Start-Process explorer.exe (Join-Path $PSScriptRoot "dist")
    Write-Host "GitHub CLI (gh) not installed: the release page is open - drag PlumeSetup.exe, PlumeSetup.exe.sha256 and apps.json from the dist folder, then click 'Publish release'." -ForegroundColor Yellow
    if ($video) {
        Start-Process explorer.exe (Split-Path $videoPath)
        Write-Host "Also drag the video $videoFile from docs\whatsnew\$Version\ (folder open) into the same page, before 'Publish release': keep its name." -ForegroundColor Yellow
    }
}

Step "6/6 The store of published programs"
# The programs of the installer just published, for the next build to pack the apps it does not change. Checked
# against the PlumeSetup.exe.sha256 of the GitHub release: only a published installer goes in.
if ($DryRun) {
    Write-Host "(skipped) python tools\versions.py store-fill dist\PlumeSetup.exe"
} elseif ($published) {
    & $python tools\versions.py store-fill dist\PlumeSetup.exe
    if ($LASTEXITCODE) { Write-Host "The store was not filled (GitHub may need a minute): run  python tools\versions.py store-fill dist\PlumeSetup.exe  once the release is online." -ForegroundColor Yellow }
} else {
    Write-Host "Once the release is published, run  python tools\versions.py store-fill dist\PlumeSetup.exe  (the next build then packs the apps it does not change as these very files)." -ForegroundColor Yellow
}
