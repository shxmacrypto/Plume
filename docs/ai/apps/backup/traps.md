# backup: invariants, decisions, traps

Read this before changing Plume Backup: the rules that keep backups safe, and choices that look odd.

## Invariants (module comment of `src/engine.rs`, README "Safety rules")

1. **Sources are only read.** No code path writes, moves or deletes in a source.
2. **A missing source stops the run** (`Fail::SourceMissing`) before anything is touched; it is never read as "everything was deleted". An unreadable subfolder keeps its previous copy (`Scan::unreadable` is consulted before every removal).
3. **A file leaving the mirror goes to `deleted\<stamp>` first** (rename), never simply erased.
4. **Only folders inside the plan's own folder are removed** (`prune` checks `path.starts_with(root.join("versions"))`; `deleted` folders by age). The newest version always stays; a full destination never costs a version the plan keeps unless the person asked (`make_room`), and then never the last 3. A folder is renamed `.deleting` before it is emptied.
5. **Files are written under a temporary name and renamed once complete** (`copy_file`, `new_part` with `create_new`): an interrupted copy never sits under its real name. Only files inside `temp` are taken for leftovers, so a source file may be named `*.plume-part`.
6. **No link or junction is followed or written through** at the destination: checked on the fixed folders at run start, on a resumed `.partial` folder, on `current`, on a reused `deleted` folder, and on every component of a restored path (`Fail::Link`).
7. **A restore never overwrites**: identical files are left, different ones renamed aside, once the restored one is whole on the disk.
8. **The snapshot meta is untrusted**: it only feeds what is shown and a choice among this PC's own sources (`origins`); a restore never writes where the meta says.
9. **`Plan::folder` does not follow the plan's name**: renaming a plan must not orphan its backups. A plan folder belongs to one PC (`.plume-backup-owner.json`); another PC's folder is never written: the plan takes a folder of its own before the run (`own_folder`).
10. **One run at a time** in a window (`running`, `queue`), and one per plan folder whoever starts it (window, command line): the lock file `.plume-backup.lock`.
11. **A copy is on the disk (`sync_all`) before it takes its real name.**

## Decisions and their source

| Decision | Source |
|---|---|
| Size + time, SHA-256 only when the time differs | README "Incremental"; `same` |
| Hard links between versions, copy when the drive cannot | comment on `link_or_copy` |
| Read-only attribute not copied | README "Hidden files and folders" (earlier versions could not update or tidy read-only copies) |
| Hidden attribute kept, also on folders | README; `set_hidden` comment |
| 15 min retry delay after a failure | constant `RETRY` comment |
| Plug schedule also every 12 h | comment in `is_due` |
| USB drive identified by volume serial | module comment of `src/sys.rs` |
| `.partial` resumed with the same `deleted` folder | `Meta::deleted` comment (the step must not run twice) |
| CLI requests handed to the running window | module comment of `src/cli.rs` (the window owns `plans.json`) |
| A CLI-requested run that works shows no balloon | comment in `on_done` |
| Plume Boost's plan hidden from the Today page | module comment of `src/today.rs` |
| Bidirectional control characters shown as `�` | comment on `engine::shown` (a name that reads "invoice.pdf" but ends in `.exe`) |
| Meta read capped at 1 MiB | comment in `read_meta` |

## Looks wrong but is right

- `Report::unchanged` already includes `linked`; the CLI summary does not add them (`report_text` comment).
- A versions run with an unreadable source file links the previous copy into the new version so the version stays complete.
- `YesButDate` changes the modification time of a file shared by hard link with older versions: they hold the same content.
- A failed `--ensure-plan` for an existing plan keeps its destination: the overlap is checked against the plan's real destination.
- The aside name of a restore uses the backup's date (`sys::stamp(snap.time)`), not the restore time.
- `Event::Close` hides the window unless quitting: the hook in `main` intercepts `WM_CLOSE`.

## Disagreements between docs and code

None known.
