# backup: the engine (snapshot format, a run, retention)

Read this when you change how Plume Backup copies, compares, resumes or cleans (`src/engine.rs`). Restore and browsing: [internals-restore.md](internals-restore.md).

The engine is files only (no window; of the Windows API only `SetFileAttributesW` for hidden folders and `CompareStringOrdinal` for names), so every rule is unit-tested.

## Layout at the destination

```text
<dest>\Plume Backup\<plan folder>\
    .plume-backup-owner.json                 which PC and which plan the folder belongs to (Owner)
    .plume-backup.lock                       held without sharing while a run works here
    versions\<stamp>\<source key>\...        one complete copy per run (Mode::Versions)
    versions\<stamp>.partial\                a run cut short; the next run carries on in it
    current\<source key>\...                 the mirror (Mode::Mirror)
    deleted\<stamp>\<source key>\...         files gone from the sources, kept before any cleanup
    temp\                                    files being written; emptied at start, removed after the run
```

Constants: `ROOT` = `Plume Backup`, `META` = `.plume-backup.json`, `OWNER` = `.plume-backup-owner.json`, `LOCK` = `.plume-backup.lock`, `PART` = `.plume-part`, `PARTIAL` = `.partial`, folders `versions`, `current`, `deleted`, `temp` (`SCRATCH`). `NAME_MAX` = 255 UTF-16 units.

- `<plan folder>` = `Plan::folder`, set once when the plan is saved (`free_folder`: `safe_name` of the name, ` (2)`... if another plan of this PC uses it, or it holds other backups), so renaming a plan keeps its backups. Empty → `safe_name(name)` (`Plan::root`).
- `<stamp>` = local time `YYYY-MM-DD HH-MM-SS` (`sys::stamp`); a taken name gets ` (2)`... (`free_name`).
- `<source key>` (`source_keys`): the source folder's name through `safe_name`; a whole drive gives its letter (`C`); duplicates (case-insensitive) get ` (2)`... `known` = the keys of the newest snapshot: a source keeps the folder it already had, so taking one out of the plan never moves another into its folder.
- `safe_name`: control characters and `<>:"/\|?*` → `_`, trimmed, trailing dots removed, empty → `Backup`.

`Meta` (`.plume-backup.json`, pretty JSON, in each snapshot root and each `deleted\<stamp>`): `plan`, `stamp`, `time` (unix seconds), `sources` (list of `[key, original path]`), `files`, `bytes`, `complete`, `changed` and `removed` (finished versions, since 2.0: files written, files gone from the sources; absent when not known), and `deleted` (only while a versions run is unfinished: the name of the `deleted` folder it fills). `write_meta` flushes it to the disk. `read_meta` reads at most 1 MiB; the content is trusted only for display and for choosing among this PC's own sources.

## A run (`run(plan, dest, stamp, now, stop, progress)`)

1. `check`: no sources → `NoSources`; empty dest → `NoDest`; the plan root inside a source, or a source inside `<dest>\Plume Backup` (paths compared component by component, lower case, after `std::path::absolute`) → `Overlap`; dest not a folder → `DestMissing`. `check_paths` is the same without that last look: it reads no disk, for the window's thread.
2. `scan` every source (progress phase `Scanning`): a source that is not a folder, or whose top cannot be read → `SourceMissing` (nothing is touched). Depth-first walk with `fs::read_dir`; links and junctions are skipped; excluded names skipped (below); unreadable subfolders (or a folder whose reading fails midway: it is not asked further) recorded in `unreadable` with an error (their previous copy is kept); hidden folders recorded. Files sorted by path. When something did not read and a source is not there any more → `SourceMissing`.
3. Refuse a link or junction at `<dest>\Plume Backup`, the plan root, `versions`, `current`, `deleted`, `temp` (`Fail::Link`). Refuse a plan folder of another PC (`usable`, below: `Fail::OtherPc`, nothing touched). Create the root, take the lock (`lock`: `.plume-backup.lock` opened without sharing; while another run holds it, wait, checking the stop flag every 300 ms), create `temp`; delete every **file** in `temp` (leftovers of a run cut short; only this folder is treated so); write the owner file when it does not name this plan yet (`sign`, through `temp`). `Ctx::most` = the biggest file the drive can hold (`sys::biggest_file`: its whole size, and 4 GB less one byte on FAT and FAT32).
4. Mode-specific step (phase `Copying`), then remove `temp` if empty.
5. `prune` (phase `Cleaning`); `Report::pruned`.

Fatal errors: `Stopped`, `OtherPc`, `DestFull` (Win32 112 or 39, or `StorageFull`), `Link`, `Io` from creating folders, and from any file once the destination is gone (`Ctx::gone`: the run's own `temp` folder is not there any more; asked after each write that fails). A source file that cannot be read, or a destination write error other than disk full with the destination still there, is added to `Report::errors` and the run goes on. So is a file that can never fit (`TOO_BIG`): over `Ctx::most` before anything is written, or, on a drive that does not name its file system, a file of 4 GB or more refused as "full" with more free space than its size. No room is made for it.

### The file as it is now (`Ctx::now`)

`scan` reads the size and date of each file from the list of its folder. NTFS updates that list only when a handle is closed, and only under the name the program used: a file kept open for days (a database, a mail file) or changed through another hard link would pass for unchanged. So each file is asked itself (`fs::metadata`) just before it is compared; the sizes of the list only feed the progress. A file gone since the look is not an error (`Ctx::miss`); when its whole source is gone the run fails with `SourceMissing` (`Ctx::source_there`, also asked when reading a source file fails).

### Files only in the cloud (`CLOUD`, `Ctx::left`)

`Item::cloud` = one of the attributes OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS. Reading such a file downloads it, and it stays on the PC. Unless `Plan::cloud` is `Some(true)`, it is never opened: `Ctx::same` compares size and date only (same → the previous copy is linked in), `Ctx::copy` counts it in `Report::cloud` and leaves it; its previous copy, if any, stays in the version.

### Two names that are one (`Ctx::taken`)

A folder that tells capitals apart (WSL, git) may hold `a.txt` and `A.txt`. The first in the order of the paths is backed up, the other is an error (`CAPITALS`). `one_name` asks Windows' own table (`CompareStringOrdinal`).

### Comparing (`same`)

Destination missing, not a file, different size, or different hidden attribute (when it counts) → different. Same size and same modification time (two seconds apart at most on a drive that rounds the dates, FAT32/exFAT: `sys::coarse_dates`) → same. Same size, other time → SHA-256 of both (`hash_file`, 1 MiB buffer); equal → `YesButDate` (only the date is fixed), else different.

### Writing (`copy_file`)

Source opened, a new file created with `create_new` in `temp` as `<n>.plume-part` (n = 0, 1... up to 10,000 if taken), or for a restore next to the target as `<name>.plume-part` (a name over 255 units, or a taken one, becomes `~<16 hex FNV-1a>-<n>.plume-part`). Created hidden when the source is. Copy with a 1 MiB buffer and SHA-256; stop flag checked per block; `sync_data` every 64 MiB (`SETTLE`: the progress is true and Stop answers at once); flush; set the modification time; `sync_all` (the data is on the disk before the file takes its real name, so a power cut or a pulled drive never leaves a file under its real name with its size and date but not its content); then rename over the target (`rename`: asked again for two seconds while another program, an antivirus, reads the file; a folder of that name in the way → error, the part is removed). The read-only attribute is not copied (README: a read-only copy could not be replaced or tidied).

`verify` on: after a copy the target is hashed again and compared; a mismatch removes it and records an error. `hash_disk` reads with FILE_FLAG_NO_BUFFERING, from the drive: `hash_file` would read back what Windows still holds in memory. Where that way is refused (error 87) it falls back to `hash_file`.

### Versions mode (`run_versions`)

1. `prev` = newest complete version (`versions` lists folders not ending in `.partial` nor `.deleting`, in the order they were made: time of the meta, then name; the names hold a local time, which goes back at the end of summer time).
2. An existing `*.partial` folder (a real folder; a link → `Fail::Link`) is resumed: it must hold no link (`no_link_under`), `Report::resumed`, and the `deleted` folder named in its meta is reused if it is one plain existing folder without links. Otherwise a new `<stamp>.partial`.
3. Write the working meta (`complete: false`), create every scanned folder (a file the resumed run wrote where a folder now is goes first) and set its hidden attribute.
4. Each file: when resuming, a copy already right is kept (`unchanged`), a wrong one removed. Compared with `prev`: same → `link_or_copy` from `prev` (hard link; a copy where hard links fail, FAT32/exFAT) counted `unchanged` and `linked`; `YesButDate` also sets the date on the shared copy. Different → copy from the source; if the source cannot be read now, the previous copy is linked in so the version stays complete (where hard links fail it is a copy: a stop or a full drive ends the run there, the `.partial` is carried on).
5. Resumed run: files and (empty) folders in the working folder that the sources no longer hold, outside unreadable folders, are removed.
6. Files of `prev` not seen now: under an unreadable folder → linked into this version (`Ctx::carry`: what cannot be is added to `Report::errors`); else "removed". A folder of `prev` that cannot be read is added to `Report::errors` too. If any removed (or a deleted folder was already started): name the `deleted\<stamp>` folder in the working meta first, then link or copy each removed file there (`Report::removed`), and write its meta with `complete: true`.
7. Final meta `complete: true` (`Ctx::describe`: makes room when the drive is full), rename `<stamp>.partial` to a free `<stamp>` (asked again for ten seconds: Windows refuses to rename a folder while a program has a file of it open); `Report::stamp` = final name. `Ctx::holds`: the counts of the meta and of the report leave out what the copy does not hold (`Ctx::less`).

### Mirror mode (`run_mirror`)

1. `current` must hold no link. `Report::resumed` = its meta says `complete: false`. Write meta (`complete: false`). A file of `current` where the sources now have a folder is moved to `deleted\<stamp>` first, so the folder is backed up in the same run.
2. Each file: same → nothing (`YesButDate` fixes the date); different → if a folder sits at that path it is first moved into `deleted\<stamp>`, then copy.
3. Files of `current` not seen and not under an unreadable folder → moved (rename, same drive) to `deleted\<stamp>\...` — never simply erased. `Aside` makes that folder with the first file that goes there and writes its meta at once (`complete: false`), so a run cut short leaves files that can go back to their place; the next mirror run counts the folders left so (`count_asides`; one that is or holds a link is left alone).
4. Empty folders no source has any more are removed (deepest first); hidden attributes of folders follow the sources.
5. Meta of the `deleted` folder (`complete: true`, count; a stopped or failed run writes the count too), then `current` meta `complete: true`: if that cannot be written, the run failed.

## Which PC, and which plan, a plan folder belongs to

`Owner { machine, plan }` in `.plume-backup-owner.json`, `plan` = the plan's id (0 or absent: folders made before 2.3.1), `machine` = `engine::machine()`: Windows' `MachineGuid` (`HKLM\SOFTWARE\Microsoft\Cryptography`, 64-bit view), else `COMPUTERNAME`. `usable(root, sources, me)`: true when the owner file names this PC; with no owner file (folders made by 1.9.0 and before, or a new folder), true when the folder holds no snapshot meta, or one of its metas (versions, `current`, `deleted`) names one of the plan's sources (`made_here`, paths compared case-insensitively). The first run writes the owner and the plan.

`mine(root, id, sources, me, runs)` is the stricter question: `usable`, and either the owner names this plan; or it names no plan and one of the plan's own runs is found there (`runs` = `PlanState::runs`, compared with the time of the metas: a plan of an older version keeps its folder whatever its sources became); or every copy there (versions, `.partial`, `current`, `deleted`) comes only from sources of the plan. A new plan with the name of a deleted one and other sources therefore never takes its folder, where the old files would count as removed and go with the oldest versions.

`free_folder(dest, base, sources, me, taken)` picks a folder name for a new plan: `base`, then `base (2)`... while this PC's plans use it or the folder at the destination is not `mine` (no id, no run). A destination absent at that moment is not looked at. Before every run, the window (`start_next`) and the command line (`cli::run_once`) call `own_folder(plan, dest, me, others, runs)`: when the plan's folder is not `mine` (a second PC on the same drive, this PC's id changed with a new Windows, a deleted plan's folder on a drive that was away when the plan was saved), the plan takes a folder of its own (`free_folder`, avoiding this PC's other plans' folders), saves it in `plans.json` at once (`App::set_folder`, or the CLI's reload-then-record), and the run starts there as a first backup; the other folder is not touched and stays in Restore. `Fail::OtherPc` remains only as the engine's guard (shown as "Error: other_pc").

## Excludes (`Excludes`, `glob`, `parse_patterns`)

The editor's text is split on `,` `;` and new lines, trimmed, `\` → `/`. A pattern with `/` matches the path inside a source (leading `/` ignored), otherwise the name alone. `*` and `?`, case-insensitive. `META` is always excluded. With `skip_temp` (default on) `TEMP` is added: `*.tmp`, `*.temp`, `~$*`, `*.crdownload`, `*.part`, `*.partial`, `*.swp`, `Thumbs.db`, `desktop.ini`, `.DS_Store`, `$RECYCLE.BIN`, `System Volume Information`.

## A full destination (`make_room`)

When a copy or a link meets `DestFull`, `Ctx::make_room` first runs `prune` (what the plan no longer keeps), then, only if `Plan::make_room` and in versions mode, removes the oldest version (`Report::room`), and the same file is tried again; one at a time, until it fits. `KEPT` = 3 versions always stay. Otherwise the run ends with `DestFull`. `make_room` is off by default; it is turned on in the editor or by "Remove the oldest versions" on a plan that failed for lack of space, which asks first.

A removal (`remove_snapshot`) first renames the folder to `<name>.deleting`: cut short, it never passes for a version; the next run ends it (`finish_removals`). A snapshot being restored (`IN_USE`, held by `restore`) is not removed: the next run does it.

## Retention (`prune`)

Versions mode: for each complete version except the newest, remove it (`remove_dir_all`, only paths under `versions`) when `keep_versions > 0` and at least `keep_versions` newer versions exist, or `keep_days > 0` and its meta time is older than that many days (no meta → counts as now). `deleted_days > 0` (any mode): every folder of `deleted` whose meta time is older is removed. 0 means no limit / forever.

## Plan defaults (`Plan::default`)

`schedule` Daily, `hour` 12, `mode` Versions, `keep_versions` 30, `keep_days` 0, `deleted_days` 90, `skip_temp` true, `verify` false, `paused` false. Editor steppers (`src/ui/mod.rs`): `KEEP` = 3 5 7 10 14 20 30 50 100 0(all); `DAYS` = 0(no limit) 7 14 30 60 90 180 365; `DELETED_DAYS` = 7 14 30 60 90 180 365 0(forever).

## Progress

`Progress { phase, done, total, bytes_done, bytes_total, current }`, called per file. The window receives at most one per 120 ms plus the end of each phase once (`ui::forward`); percent by bytes, else by files (`ui::percent`).
