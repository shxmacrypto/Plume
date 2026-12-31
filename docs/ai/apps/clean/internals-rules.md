# apps/clean: the cleaning rules (every suggestion and its folders)

Read this when you need exactly which folders or files a suggestion takes, when it is blocked, or how its size is measured.

Source: `src/clean.rs` (`Kind`, `ALL`, `Places`, `suggest`, `contents`, `browser_folders`, `old_downloads`, `large_files`, `empty_folders`, `duplicate_candidates`, `with_duplicates`). Removal safety: [internals-removal.md](internals-removal.md).

## The suggestions (`Kind`, order of `ALL`)

| `Kind` | `key` | Takes | Admin | Picked one by one (`review`) | From the scan (`scan_based`) |
|---|---|---|---|---|---|
| `Temp` | `temp` | every entry directly inside `%TEMP%` (`std::env::temp_dir()`) that nothing touched for 24 hours (`old_temp`), only if it passes `temp_folder_ok` (see below) | no | no | no |
| `RecycleBin` | `recycle_bin` | the whole Recycle Bin of all drives (`SHEmptyRecycleBinW`) | no | no | no |
| `Browser(Edge)` | `edge` | `%LOCALAPPDATA%\Microsoft\Edge\User Data\` `ShaderCache`, `GrShaderCache`, and in each profile folder that has `Cache` or `Code Cache`: `Cache`, `Code Cache`, `GPUCache` | no | no | no |
| `Browser(Chrome)` | `chrome` | same layout under `%LOCALAPPDATA%\Google\Chrome\User Data` | no | no | no |
| `Browser(Firefox)` | `firefox` | each `%LOCALAPPDATA%\Mozilla\Firefox\Profiles\<profile>\cache2` and `startupCache` | no | no | no |
| `Browser(PlumeWeb)` | `plume_web` | Chromium layout under `%LOCALAPPDATA%\Plume\EBWebView` | no | no | no |
| `Thumbnails` | `thumbnails` | files `thumbcache_*.db` in `%LOCALAPPDATA%\Microsoft\Windows\Explorer` | no | no | no |
| `CrashDumps` | `crash_dumps` | `%LOCALAPPDATA%\CrashDumps`, `%LOCALAPPDATA%\Microsoft\Windows\WER\ReportArchive`, `...\WER\ReportQueue` | no | no | no |
| `SystemTemp` | `system_temp` | `%SystemRoot%\Temp`, same 24 hours | yes | no | no |
| `SystemDumps` | `system_dumps` | `%SystemRoot%\Minidump`, `%SystemRoot%\LiveKernelReports`, `%ProgramData%\Microsoft\Windows\WER\ReportArchive` and `ReportQueue`, and the file `%SystemRoot%\MEMORY.DMP` | yes | no | no |
| `UpdateLeftovers` | `update` | `%SystemRoot%\SoftwareDistribution\Download` | yes | no | no |
| `OldDownloads` | `old_downloads` | top-level entries of the Downloads known folder whose newest file is older than `old_days` | no | yes | no |
| `Large` | `large` | files ≥ `large_mb` MB of the last scan, biggest 500 | no | yes | yes |
| `Duplicates` | `duplicates` | groups of identical files of the last scan (see [internals-dupes.md](internals-dupes.md)) | no | yes | yes |
| `EmptyFolders` | `empty_folders` | outermost folders of the last scan holding no file at all | no | yes | yes |

For folder kinds, the folders themselves stay; each direct child (file or whole subfolder) is one `Item`, measured with `scan::size_of` (links not followed, cloud-only files count 0). `selected` is true for every item of a non-review kind and false for review kinds.

`old_temp` (both temp kinds): the date of an entry is the newest of its own creation and modification times and of everything inside (`last_touched`): what was unpacked today keeps old dates but was put there today.

`kinds(places)`: the suggestions made; only the three admin kinds when `Places::other`. After every kind, what `Rules::alone` keeps (`Settings::never`) is dropped.

## Where things are (`Places`)

`Places::real()`: `local` = `LOCALAPPDATA`, `temp` = `std::env::temp_dir()`, `windows` = `SystemRoot` (default `C:\Windows`), `program_data` = `ProgramData` (default `C:\ProgramData`), `downloads` = `FOLDERID_Downloads` (fallback `USERPROFILE\Downloads`).
`Places::sandbox(dir)` (when `PLUME_CLEAN_SANDBOX` is set, `Places::current`): `dir\LocalAppData`, `dir\LocalAppData\Temp`, `dir\Windows`, `dir\ProgramData`, `dir\Downloads`, Recycle Bin stand-in `dir\RecycleBin` (`fake_bin`).

## `Temp` is offered only when the folder is clearly a temp folder

`Places::folders(Kind::Temp)` returns nothing unless both the path and its canonical path (`std::fs::canonicalize`, `\\?\` removed by `plain_path`) pass `temp_folder_ok(temp, guarded)`:
- absolute, no `..`;
- last component `temp` or `tmp` (case-insensitive), or a numbered folder (digits only) inside one (Remote Desktop per-session folders);
- not equal to, nor a parent of, any `guarded()` folder: `local`, `windows`, `program_data`, `downloads`, and (real) `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `ProgramFiles`, `ProgramFiles(x86)`, `PUBLIC`, `OneDrive` env values plus the known folders (Profile, Desktop, Documents, Downloads, Pictures, Music, Videos, LocalAppData, RoamingAppData, ProgramData, Windows, ProgramFiles, ProgramFilesX86, Public, SkyDrive, UserProfiles); in the sandbox the sandbox folder itself.
Reason (comment): a TMP pointing to Documents, or a Temp that is a junction to a guarded folder, must offer nothing.

## Blocked suggestions (`Blocked`)

Computed in `suggest`, in this order:
1. `NeedScan`: scan-based and no scan yet.
2. `Close(name)`: a browser kind whose exe is running (`running()`: Toolhelp snapshot, lowercase names; exes `msedge.exe`, `chrome.exe`, `firefox.exe`, `plume.exe`) and it holds something.
3. `Admin`: `needs_admin` kind, not elevated (`IsUserAnAdmin`), and it holds something.
A blocked suggestion cannot be ticked and frees 0.

## Scan-based rules

- `root_protected(root, places)`: if the scanned folder is inside (or is) `places.system()` (`windows`, `program_data`, `local`, plus real `APPDATA`, `ProgramFiles`, `ProgramFiles(x86)`, `ProgramW6432`, `USERPROFILE\AppData`) or any of its components starts with `.`, `Large`, `Duplicates` and `EmptyFolders` offer nothing.
- `protected(path, root)`: any component of the path below the scan root that starts with `.` or is one of `windows`, `program files`, `program files (x86)`, `programdata`, `appdata`, `$recycle.bin`, `system volume information`, `recovery`, `$windows.~bt`, `$windows.~ws` (case-insensitive).
- `Large`: `files_at_least(large_bytes)` minus nodes flagged `SYSTEM`, `LINK` or `CLOUD`, minus protected; biggest first; at most 500; `id` read after truncation.
- `EmptyFolders`: `Tree::empty_dirs` (no file inside, not `LINK`, `DENIED`, `UNSURE`, `HIDDEN`, `SYSTEM`, not protected, nor holding a protected folder), outermost only; size 0.
- `Duplicates` candidates: files ≥ max(`dup_mb` MB, 1 byte), same flag and protection filters.

- `Large`, `Duplicates`, `EmptyFolders` also leave out the profiles of the PC's other users (`Users::other`; `Public` is shared), and what is left alone (`Alone::keeps`: one of them, in one, or a folder that holds one).
- `EmptyFolders` never takes the user's own folders (`Places::guarded`, `made_by_windows`: Videos, Saved Games…), even empty, nor a folder that holds one.

## Old downloads

`old_downloads(dir, days, now)`: top-level entries of Downloads, `desktop.ini` skipped, and files that are online only (OneDrive); `last_touched`: the later of its modified and created times (a copy keeps the date of the original, but was put there today); a folder is scanned (2 threads) and also uses the newest time inside. Offered when that time is older than now − days (FILETIME units). Choices of `old_days`: 30, 90 (default), 180, 365.

## Sizes and counts

`Suggestion.size` = sum of item sizes (Recycle Bin: `SHQueryRecycleBinW` totals; sandbox: `size_of(fake_bin)`). Duplicates: size of all copies but one per group. Items sorted biggest first, then path. `App::measured` sorts suggestions holding nothing (except Duplicates) to the end and keeps the user's ticks (review items: only when path and file id are the same).
