# plume-ui: files, registry, Today contract and system helpers

Read this when you need what the kit reads or writes on disk or in the registry, the `today.json` contract between apps and Plume Suite's Today page, the Windows file dialogs, or "show in folder".

## What the kit reads (never writes)

| Source | Read by | What |
|---|---|---|
| `%LOCALAPPDATA%\Plume\Suite\settings.json` | `look::hub` (cached), `Lang::system` (each call) | `theme`, `accent`, `scale`, `glass`, `lang` (written by Plume Suite) |
| `%LOCALAPPDATA%\Plume\plume.json` | `look::web` (cached), `Lang::system` | Plume Web's `cfg.theme`, `cfg.accent`, `"lang"` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` `AppsUseLightTheme` | `look::windows_dark` | 0 = dark |
| `HKCU\Software\Microsoft\Windows\DWM` `AccentColor`, else `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent` `AccentColorMenu` | `look::windows_accent` | `0xAABBGGRR` |
| `HKCU\Software\Classes\Directory\shell` (default value) and `...\Directory\shell\PlumeFEx\command` | `folder::fex` | whether Plume FEx opens folders, and its exe |
| `InterVariable.ttf` next to the exe (or the repository copy in non-release builds) | `Gfx::new` | interface font |
| exe resource 1 | `window::create` | window icon |

`LOCALAPPDATA` missing: paths become relative `Plume\...` (no file found, defaults used).

## What the kit writes

- `%LOCALAPPDATA%\Plume\crashes.log` (`src/crash.rs`), only when a fault closes an app: one line with the time, the app, its version, the place in Plume's code, the kind of fault and the thread; the last 60 lines are kept. Never a text of the person's: a message that could hold one (a file name, a line of a mail) is left out. Nothing sends the file. `Gfx::new` starts the watch; an app that works before it calls `plume_ui::crash::watch()` first in `main`.
- "Start with Windows" (`src/startup.rs`), only when an app asks: `startup::on(run, name)` and `startup::set(run, name, Option<command>)` with `run` = `startup::RUN`, or a key of the test's own. They count Windows' own switch (`Explorer\StartupApproved\Run`; for a test's key, `<key>Approved` beside it): off there means off, and turning it on again removes that mark.

`src/program.rs` `description(path)`: the name written in a program ("Microsoft Edge"); it reads the file, so not on the interface's thread.

## `today.json` (the Today page contract, `src/today.rs`)

Written by each app into its own data folder (`%LOCALAPPDATA%\Plume\<App>\`, or the folder its test variable gives); read only by Plume Suite (`today::read`). Users: `apps/backup`, `apps/calendar`, `apps/convert`, `apps/cut`, `apps/drop`, `apps/mail`, `apps/music`, `apps/notepad`, `apps/viewer` publish; `apps/suite` reads.

```json
{"v":1,"pid":1234,"written":1765000000,"lines":[{"kind":"music.playing","title":"Song","text":"Artist","at":1765000000,"until":1765000200}]}
```

| Field | Type | Meaning |
|---|---|---|
| `v` | int | `VERSION` = 1; another value: the file is ignored |
| `pid` | int | writer's process id (a `live` line is dropped by the hub when that process is gone) |
| `written` | int | Unix seconds |
| `lines[]` | array | in order of preference; at most 16 read; unknown `kind` skipped |
| `kind` | string | see table below |
| `title`, `text` | string | the person's own names only; cleaned to one line, control chars to spaces, at most 160 chars (`MAX_TEXT`), cut before a combining mark, ZWJ or half a flag, then "…" |
| `at`, `until`, `due`, `next` | int | Unix seconds |
| `all_day` | bool | written only when true |
| `ok` | bool | |
| `n` | uint | |
| `progress` | float 0..1 | rounded to 2 decimals when written |
| `arg` | string | passed to the app when the line is clicked: an existing command-line argument that opens something, max 1024 chars (`MAX_ARG`); the hub refuses an empty value, one starting with `-` or `/`, or one containing `"` (`apps/suite/src/pages/today_core.rs`) |

Kinds (`Kind`, `KINDS`): `music.playing`, `music.paused`, `music.played`, `calendar.event`, `backup.running`, `backup.done`, `mail.unread`, `drop.received`, `viewer.connected`, `notepad.unsaved`, `cut.exporting`, `cut.exported`, `convert.running`, `convert.done`. `Kind::live` (true only while the writer runs): `MusicPlaying`, `MusicPaused`, `BackupRunning`, `ViewerConnected`, `CutExporting`, `ConvertRunning`. The doc comment of each variant says which fields it uses.

Writing (`today::publish(dir, &lines) -> bool`):
- builder: `Line::new(Kind::..).title(..).text(..).at(..).until(..).due(..).next(..).all_day(..).ok(..).n(..).progress(f64).arg(..)`;
- compared with what this process last wrote for that folder (`LAST`): identical → nothing; only `progress` changed → written at most every `PROGRESS_EVERY` = 15 s;
- empty `lines` removes the file;
- atomic: `today.json.<pid>.tmp` then `std::fs::rename` (replace); the folder is created if missing;
- `today::publish_keyed(dir, key, make)`: `make` is called only when `key` changed since the last successful call (for hooks called at each tick); a failed write is retried next call.

Reading: `today::read(dir)` (files over 64 KiB, broken JSON or other version → `None`), `today::parse(text)`, `today::when(at, now, utc_offset) -> When` (`Now`, `MinAgo`, `HoursAgo`, `Yesterday(h, m)`, `DaysAgo`, `InMin` (rounded up), `InHours` (under 3 h, same day), `TodayAt`, `TomorrowAt`, `InDays`), `today::now()`.

**Privacy rule** (module comment, a contract for every app): never a password, nothing about Plume Passwords, no mail subject or sender, no clipboard content, no message text. Counts and the names of the person's own songs, events, files, projects and devices only. The file never leaves the PC.

## Windows dialogs (`src/dialogs.rs`)

| Function | Returns | Test build (`test-hook` feature) |
|---|---|---|
| `save_as(owner, title, name, ext, kinds: &[(label, "*.ext")])` | `Option<PathBuf>` (None: cancelled) | `PLUME_TEST_SAVE` |
| `save_as_in(.., folder: Option<&Path>)` | same, opening in `folder` first | `PLUME_TEST_SAVE` |
| `pick_folder(owner, title)` | `Option<PathBuf>` | `PLUME_TEST_FOLDER` |
| `pick_files(owner, title)` | `Vec<PathBuf>` (empty: cancelled; multi-select) | `PLUME_TEST_FILES` (a `;`-separated list, `std::env::split_paths`) |

Real builds use `IFileSaveDialog` / `IFileOpenDialog` with `FOS_FORCEFILESYSTEM` (and `FOS_PICKFOLDERS` or `FOS_ALLOWMULTISELECT`), modal to `owner`. They run a modal loop: call them from `Cx::after`, never inside `event`. In a test build no dialog ever opens; an unset variable behaves as Cancel.

## Show in folder (`src/folder.rs`)

`folder::show(path)`: if Plume FEx is the default folder opener (`folder::fex()`: the default verb of `HKCU\Software\Classes\Directory\shell` is `PlumeFEx` (case-insensitive) and its command starts with a quoted path ending in `.exe` that exists), runs `plume-fex.exe <path>`; otherwise `explorer.exe "<dir>"` or `explorer.exe /select,"<file>"` (passed with `raw_arg`, explorer needs its quotes as is). `PLUME_FEX_CLASSES_ROOT` replaces `Software\Classes` for tests, as in Plume FEx. Used by Clean, Convert, Cut, Drop, Launcher, Media, Music, Task.
