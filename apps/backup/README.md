# Plume Backup

Automatic backups of your folders to a USB drive, another disk or folder, or a network share (`\\PC\Backups`).
A light native Windows app of the Plume Suite, in eleven languages (English, French, Spanish, German, Italian,
Portuguese, Dutch, Polish, Turkish, Japanese and Chinese).

## What it does

- **Plans.** Each plan has its folders to back up, a destination, a schedule and a mode.
- **Schedules.** Every hour, every day from a chosen hour, when the drive is plugged in, or only when you ask.
  A USB drive is recognized by its volume serial number, so it is found again when Windows gives it another letter.
  After a failed or stopped run, a schedule waits 15 minutes, counted from its end, before trying again.
- **Two modes.**
  - *Versions*: each run is a complete dated copy (`versions\2026-11-11 14-30-05\…`). Files that did not change are
    hard links to the previous copy, so they take no extra space (on a drive that can't do hard links, FAT32 or
    exFAT, they are copied). Keep N versions, and/or versions up to X days old; the newest one always stays.
  - *Mirror*: one copy (`current\…`) kept identical to the folders.
- **Incremental.** A file is compared by size and modified time; when only the time differs, a SHA-256 of both copies
  decides (pure Rust, `sha2`).
- **Resumes.** Files are written in the plan's own `temp` folder at the destination and renamed into place once
  complete (a restore writes next to the file, under a name no file has). Only the files of that folder are ever
  taken for leftovers of an interrupted run, so the files you back up may have any name. An interrupted versions run
  stays in `versions\<date>.partial`, never listed as a version, and the next run carries on from it (keeping only the
  files and folders the sources still hold, and finishing the same `deleted` folder). A mirror whose last run was
  interrupted is shown as partly updated in the restore view.
- **Hidden files and folders** stay hidden in the backup and come back hidden. The read-only mark is not kept: a
  read-only copy is a file Windows refuses to replace or delete, so the earlier versions of Plume Backup could no
  longer update or tidy those copies.
- **Leaves out** patterns you choose (`*.iso, node_modules, Videos/Raw`) and, unless you turn it off, temporary files
  (`*.tmp`, Office `~$` files, `Thumbs.db`, unfinished downloads…). Links and junctions are not followed.
- **Makes room** when the destination is full, if you ask for it: the oldest versions go one at a time, never the last
  three. Off by default. A file the drive can never hold (4 GB or more on FAT32, or bigger than the drive) is left out
  and listed; the rest is backed up.
- **Files that are only in the cloud** (OneDrive and others can keep a file online only) are not downloaded behind your
  back: they are left out, counted, and the plan asks once whether to download and back them up or to leave them out.
- **Optional check**: each copied file is read back from the drive and compared with the original.
- **Restore view**: pick a plan, a date (versions, the mirror, and the files removed from the sources), browse, then
  restore a file or a folder to its place or to another folder, with its dates and its empty folders. What could not be
  put back is listed with the reason. Names up to
  Windows' longest (255 characters) are backed up and restored. Progress and Stop. *Previous versions* in Plume FEx
  opens it on a file or folder.
- **Open other backups…** (Restore): the backups of another PC, or of a plan you deleted, from the drive that holds them.
  A new PC gets the files of the old one back without making a plan first. They are only read; *Restore to…* puts them
  where you choose.
- **Encrypted backup**, if you choose it when you make a plan: the files at the destination can only be read with your
  password. Their names, folders, sizes and dates stay visible. On your PC, your Windows account restores them without
  asking; another PC asks for the password. A recovery text, to print or to save, opens the backup if the password is
  forgotten. Without the password and without that text, nobody can open it, and the password cannot be changed later.
  (Argon2id for the password, AES-256-GCM for each file, a new key per file; what is damaged or changed is refused.)
- **In the background**: an icon near the clock (open, back up all now, quit); closing the window keeps it running
  (a setting). Start with Windows is a setting (`--background` in the Run key of the current user).
- **Notifications** on success and on failure (the icon's silent balloon, a toast on Windows 10 and 11). A failure that
  comes back at each try is said once a day. After a week without a backup because the destination is not there, it is
  said once a week.

At the destination:

```
<destination>\Plume Backup\<plan>\
    versions\<date>\<source>\…      versions mode
    current\<source>\…              mirror mode
    deleted\<date>\<source>\…       files that disappeared from the sources
    temp\                           the files a run is writing (removed once the run is over)
```

Each copy holds a small `.plume-backup.json` (date, which source each folder came from), so the backups can be opened
with any file explorer, and restored to their place even after the plan is gone. The files of an encrypted plan open
only in Plume Backup (`.plume-backup-key.json` holds what the password opens; every copy repeats it).

## Safety rules

- The folders being backed up are only ever **read**. Nothing is written, moved or deleted there by a backup.
- A source folder that is missing (renamed, drive unplugged), or goes away during the run, **stops the run**: it is never
  read as "everything was deleted". A folder that can't be read keeps its previous copy.
- A file removed from a source goes to `deleted\<date>` at the destination **before** any cleanup of the mirror; a
  mirror file is never simply erased.
- Only folders inside the plan's own folder at the destination are ever removed (old versions, by the retention
  rules or, when you asked for it, to make room; old `deleted` folders, after the days chosen, 90 by default, or never).
- A plan whose destination is inside one of its sources, or a source inside the backups, is refused.
- Restoring never overwrites: a different file already in place is first renamed
  `name (before restore <date>).ext`, once the restored one is complete; an identical one is left alone.
- Deleting a plan leaves its backups on the destination. A new plan with the same name and other folders gets a folder
  of its own next to them.

## What goes online

Nothing. Plume Backup makes no network request of its own. A network share as destination is reached through
Windows' own file sharing, like any folder.

## Files

`%LOCALAPPDATA%\Plume\Backup\settings.json` (language, theme, background, notifications) and `plans.json` (the plans
and how their last run went). Both are on the disk before they replace the file that was there. One that does not read
as it should is kept aside (`plans.json.bad`); one that another program holds is never written over.

## Command line

```
plume-backup.exe                 the window
plume-backup.exe --background    no window, only the icon near the clock (start with Windows)
plume-backup.exe --run           backs up every plan now (the running Plume Backup does it if there is one)
plume-backup.exe --unregister    no more start with Windows, and the running Plume Backup quits (uninstall)
plume-backup.exe --ensure-plan "<name>" --source "<dir>" --dest "<dir>" [--keep <n>]
plume-backup.exe --run-plan "<name>"
```

`--ensure-plan` and `--run-plan` let other Plume apps keep a copy of their own files without a window (Plume Boost
keeps its snapshots this way, plan "Plume Boost settings"):

- `--ensure-plan` creates the plan (versions mode, "only when asked", `--keep` versions, 30 otherwise) or, when a plan
  of that name exists, makes sure it backs up that folder. An existing plan keeps the destination, schedule and number
  of versions chosen in Plume Backup. Running it twice changes nothing. The source must exist; the destination folder
  is created when missing — after checking it isn't inside the source (the usual safety rules apply).
- `--run-plan` backs up that one plan now and waits: exit code 0 when it worked (a summary on stdout), 1 with the
  reason on stderr (unknown or paused plan, destination missing, `plans.json` held by another program, …), 2 for incomplete arguments. The summary and the
  reasons are in Plume Backup's language (they come from the same tables as the window), since Plume Boost shows them.
- When a Plume Backup window is running, the request is handed to it (it owns plans.json and saves it after every
  change); this process waits for its answer (`<data>\cli\<id>.json`), up to 20 s for a plan and 30 minutes for a run
  (a run may be queued behind another). Otherwise the work is done in this process and plans.json is written the usual
  way (a temporary file, flushed, renamed over the old one); after a run only that plan's state is updated, read fresh.
- A run asked for by another app shows no balloon when it works (a failure still does).
- With `PLUME_BACKUP_DIR` set (tests), the window's mark includes the folder, so a test copy and the real Plume Backup
  never answer each other.

## Tests

```
cargo test -p plume-backup
```

The engine's tests (`src/engine.rs`) run on fresh folders in the system's temp folder: first and incremental runs,
the hash when only the date differs, versions and hard links, mirror and the `deleted` folder, retention by number and
by age, expiry of removed files, resume after an interruption (files and folders gone from the sources meanwhile left
out, the `deleted` folder of the interrupted run finished rather than made twice), an interrupted mirror shown as
such, no half-written file left under its real name, files whose own name ends in `.plume-part`, names of 250
characters, hidden files and folders, excludes and temporary files, a missing source, refused plans, restore to its
place and elsewhere (empty folders included, the backup left exactly as it was), browsing, two
sources with the same name, verification. Also the schedules and the pace of the progress sent to the window (`ui/mod.rs`), dates and drives (`sys.rs`), texts,
and the command line (`cli.rs`: options, messages to the window, a plan created once and left alone the second time,
the user's destination and schedule kept, the safety rules, a run recorded, a paused plan refused, every message
through the translation tables). The encrypted plans (`src/lock.rs`, `src/engine.rs`): every size of file, files changed
or cut, the password and the recovery text on another PC, and months of use by chance with runs cut anywhere, where
every version kept gives back what the folder held.

A `--features test-hook` build can be driven through a JSON socket on 127.0.0.1 (see `src/test_hook.rs`). Variables:

| Variable | What |
|---|---|
| `PLUME_BACKUP_TEST_PORT` | the port of the test socket (test-hook builds only) |
| `PLUME_BACKUP_DIR` | the data folder instead of `%LOCALAPPDATA%\Plume\Backup` |
| `PLUME_BACKUP_RUN_KEY` | the registry key used for "Start with Windows" (test-hook builds only) |
| `PLUME_BACKUP_NOACTIVATE` | the window opens without taking the focus |
| `PLUME_TEST_FOLDER` | what the folder dialog answers (test-hook builds; settable with `{"cmd":"env"}`) |
| `PLUME_TEST_SETTLED` | a destination that is away is told without the wait after the start (test-hook builds, `env` too) |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | `en`/`fr`, `dark`/`light` |

In a test run, notifications are written to the state's log instead of being shown.
