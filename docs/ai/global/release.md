# global: releasing a version (release.ps1, what goes where)

Read this when you prepare, run or repair a release: the order of `release.ps1`, the files of a GitHub release, the website, Discord and winget steps that follow.

Only the owner decides to commit, tag, push, publish or announce (`AGENTS.md` rule 8). `release.ps1 <x.y.z> -DryRun` changes nothing and is always safe.

## Before running it

1. Raise the version of every app you changed: `python tools\versions.py bump <key> patch|minor|major`; check with `python tools\versions.py table` (`versions.md`).
2. Write `## <x.y.z> - YYYY-MM-DD` with the notes in `CHANGELOG.md` and the same in French in `CHANGELOG.fr.md`.
3. Optional "what's new" screen: `docs/whatsnew/<x.y.z>/whatsnew.json` and its pictures, committed (`whatsnew.md`). Optional video next to it (never in git).
4. Run `cargo test -p plume-suite published_sample` if `docs/whatsnew` changed.

## `release.ps1 <Version> [-Notes "..."] [-DryRun]`

`Version` must match `^\d+\.\d+\.\d+$` and must stay above the last tag (installed hubs compare the tag with their own). The script runs from its own folder, writes files as UTF-8 without BOM (`Write-Text`, skipped under `-DryRun`).

| Step | What happens |
|---|---|
| repository | `owner/name` from `git remote get-url origin` (GitHub URL), else from `const REPO` in `apps/web/src/main.rs` |
| 1/6 Version | `version = "<Version>"` written in `Cargo.toml` and `launcher\Cargo.toml` (every line that starts with `version = "`: in the root file only `[workspace.package]` has one); `const REPO` in `apps/web/src/main.rs` set to the repository found. Apps' own versions are not touched. Then `python tools\versions.py table`; a non-zero exit stops (except in a dry run) |
| 2/6 Notes | `-Notes`, else the `## <Version>` section of `CHANGELOG.md` (regex `^## \[?<Version>\]?...` up to the next `## `). No section: one is inserted with the placeholder `- (describe the changes)` and the script stops. A warning if `CHANGELOG.fr.md` lacks the section |
| 3/6 Build | `.\build.ps1` (`build.md`); a failure stops with "nothing published" |
| website | if the sister folder of the website exists (`..\..\PlumeSite\js\config.js` from the repository), writes `version: '<Version>'` and `bytes: <size of dist\PlumeSetup.exe>` there, then runs `tools\site-notes.ps1`. It reminds to update the site's "What's new" and push it (`website.md`) |
| video | if `docs\whatsnew\<Version>\whatsnew.json` names `video.file`: name must match `^[a-z0-9_-]{1,60}\.mp4\z`, the file must be in that folder, at most 134217728 bytes (128 MiB), and **not** tracked by git; any failure stops |
| 4/6 Git | untracked files checked again (below), `git add -u` (tracked changes only), `git commit -m "Release v<Version>"`, `git tag -a v<Version> -m "Plume <Version>"`, `git push -u origin HEAD`, `git push origin v<Version>` (on a re-run without change, the commit and tag already made are kept; a tag on an earlier commit stops, before the build and again before the push, with the two commands that delete it; a commit that could not be made stops; a failed push stops). Skipped when the folder is not a git repository |
| 5/6 Publish | with the GitHub CLI: `gh release create v<Version> dist\PlumeSetup.exe dist\PlumeSetup.exe.sha256 dist\apps.json [video] --title "Plume Suite <Version>" --notes-file dist\release-notes-<Version>.md`; if `gh` fails the script stops with exit code 1 and says what to look at. Without `gh`: opens `github.com/<repo>/releases/new?tag=...&title=...&body=...` (body only if the URL stays within 7000 chars; else the notes go to the clipboard, or to `dist\release-notes-<Version>.md`), opens `dist` (and the video folder) in Explorer: the files are dragged by hand |
| 6/6 Store | only if `gh` published: `python tools\versions.py store-fill dist\PlumeSetup.exe` (checks the installer against the release's own `PlumeSetup.exe.sha256` on GitHub; may need a minute). Otherwise the script prints the command to run once the release is online |

Untracked files: right after finding the repository, and again before the commit, `Stop-OnUntracked` lists every file that is neither in git nor ignored (`git ls-files --others --exclude-standard`) and stops (in a dry run it only lists them). Add the wanted ones with `git add <file>` (a new `docs/whatsnew/<version>/` folder, a new app's files), ignore or move the others, then run again. The commit then takes the staged files and the tracked changes (`git add -u`), nothing else.

## Files of a release (GitHub)

| File | Made by | Read by |
|---|---|---|
| `PlumeSetup.exe` | `build.ps1` (`launcher`) | people (`releases/latest/download/PlumeSetup.exe`), every app's update (`crates/plume-update`), winget, Plume Suite's Repair |
| `PlumeSetup.exe.sha256` | `build.ps1` | the update check before installing, `tools/versions.py store-fill` |
| `apps.json` | `tools/versions.py apps-json` | Plume Suite (which apps a release brings, one app's update alone), Plume Web, FEx and Mail (their own update). A release without it (before 2.0.0) is handled by the tag alone |
| `<name>.mp4` (optional) | by hand | Plume Suite's what's new screen, only when the person clicks Play |

Release notes = the English changelog section. The tag `v<Version>` also pins `docs/whatsnew/<Version>/` read through `raw.githubusercontent.com` (so that folder must be committed before the tag).

## After publishing (not done by `release.ps1`)

1. Website (separate repository): `version`/`bytes` and release notes are already written by the script; refresh the "What's new" part, screenshots, sizes (`python tools/sizes.py` in the site), rebuild pages, then commit and push the site (`website.md`).
2. `.\tools\discord-release.ps1 <Version>` (`-DryRun` first): posts the English then French notes to the Discord announcements channel (`docs/ai/tools/release-helpers.md`).
3. `.\tools\winget.ps1 <Version>`: writes the four winget manifests into `target\winget\<Version>\`; copy them into a fork of `microsoft/winget-pkgs` and open a pull request by hand.
4. README screenshots (`docs/screens`) and text when the release changes what they show.
5. A new PC that will build later: `python tools\versions.py store-fill <published PlumeSetup.exe>` once.

## Repair a failed release

- Build failed: nothing was committed; fix and run again.
- Push failed: fix the remote and run again (commit and tag already made are kept, without a correction in between; after a correction the script asks to delete the tag first).
- Published without `apps.json` or a file: upload it to the same release by hand (`gh release upload v<Version> dist\apps.json`). Installed hubs fall back to the tag when `apps.json` is missing.
- Store not filled: `python tools\versions.py store-fill dist\PlumeSetup.exe` later, or with `--sha256 <hex>` copied from the release page.
- Do not re-publish a version with other bytes: `store-fill` refuses to replace a stored program of the same app and version with another SHA-256 ("never replaced"), and installed copies compare versions only. Publish a new patch version instead.
