# fex: archives (extract, compress, passwords)

Read this when you change archive extraction or creation (`src/shell/archive.rs`) or the actions and dialog that call it (`src/app/actions.rs`, `src/app/sheet.rs`).

## Tools

| Case | Done by |
|---|---|
| Any archive without password whose names are plain ASCII, and every non-ZIP/7z/RAR format | `tar.exe` of Windows (`%SystemRoot%\System32\tar.exe`, bsdtar/libarchive, Windows 10 1803+). Missing → message "tar.exe is missing ..." |
| Creating a ZIP; a ZIP without password holding a non-ASCII name; ZIP with password (AES or ZipCrypto) | crate `zip` 9.10 (features `deflate-flate2-zlib-rs`, `aes-crypto`), in process |
| 7z without password holding a non-ASCII name; 7z with password (content or names) | crate `sevenz-rust2` 0.30 (features `aes256`, `compress`, `util`, `bzip2`, `ppmd`), in process |
| RAR with password | WinRAR's `UnRAR.exe` / `Rar.exe`, looked for in `WinRAR` under `ProgramFiles`, `ProgramW6432`, `ProgramFiles(x86)` (`winrar`); both must exist |

`tar.exe` reads names given as arguments in the PC's code page: an archive whose path is not ASCII is given to it on stdin (`-f -`), a destination that is not ASCII is its working directory. A ZIP or 7z the crates cannot read (another compression method) falls back to tar (`or_tar`). Known limit: `.tar.gz`, RAR, CAB or ISO holding names outside the PC's code page fail (nothing is kept).

Tools run hidden (`CREATE_NO_WINDOW` 0x0800_0000), stderr captured, stdout kept only when it is read (`run`). The password reaches WinRAR on stdin followed by `\n`; only a non-ASCII password goes on the command line (`-p<pw>` / `-hp<pw>`) because stdin would mangle it (comment in `extract_rar`).

## Names (`is_archive`, `stem`)

Extractable extensions (`SINGLE`): zip 7z rar tar gz tgz bz2 tbz2 tbz xz txz zst tzst cab iso lzh lha jar. The stem must be non-empty. Folder name for "Extract to": the name without `.tar.gz`, `.tar.bz2`, `.tar.xz`, `.tar.zst`, `.tar.lz4` (`DOUBLE`), else without the last extension.

Format detection (`kind`) uses the first bytes: `PK\3\4` or `PK\5\6` → ZIP, `Rar!\x1a\x07` → RAR, `7z\xBC\xAF\x27\x1C` → 7z, else other.

## Progress and Cancel (`src/shell/work.rs`, `src/app/jobs.rs`)

`Work { total, done, running, started, stop }` and what was left out (`leave_out`), shared by the window and the job. In process, every block read or written adds to `done` (`Counted`, `Capped`) and looks at `stop` → `Failure::Stopped`; for a tool, `run` looks every 100 ms, takes the size of the destination as `done`, and kills it on `stop`. RAR creation shows no percentage. The status bar shows the percentage and a Cancel button (`Id::StopWork`); closing the window during a job asks first (`SheetKind::Closing`), and the end of the Windows session stops the jobs and waits for them up to 3 s (`finish_jobs`). `App::job` holds a `plume_ui::awake::pc` guard.

## Nothing half made (`Draft`, `made`)

- Extraction works in `<parent>\.plume-extract-<pid>-<n>`; compression writes `<name>.part` (`ops::part_name`). The result takes its name only when complete, by a rename that never overwrites (`ops::move_new`).
- Any failure or Cancel removes the draft. Drafts of a process that no longer runs (`abandoned`) go to the Recycle Bin at the next job in that folder.
- Disk full (errors 112 and 39) is `Failure::DiskFull` everywhere.
- The `Zone.Identifier` mark of the archive goes to every extracted file (`ops::internet_mark`, `mark_with`: dates and read-only attribute kept).
- Names in an archive become names Windows accepts (`Names::place`: `ops::windows_name`, no `..`, no drive, two entries Windows takes for the same name are both kept).

## Extraction flow (`extract_new`, `extract_here`, `extract_any`)

1. Free space: `room_for` (`GetDiskFreeSpaceExW` of the destination or its parent; failure = unlimited). `Room::usable` keeps back a quarter of the free space, at most 100 MiB.
2. Announced size (`announced`): sum of entry sizes from the ZIP central directory, the 7z header, or `tar -tvf` parsed by `listing_total` (size = the number just before the month word). Unknown → `None`.
3. `Cap::limit` = announced + announced/64 + 1 MiB, capped by usable space; no announce → usable space. Announced > usable → `Failure::TooBig` before anything is written.
4. By kind:
   - ZIP: not readable by `zip` → tar (a tar "encrypted" message becomes `Failure::Locked`). No encrypted entry → tar, or here (`unzip`) when a name is not ASCII. Encrypted with a method other than Stored/Deflated → `Failure::LockedMethod` (said before asking a password). No password → `Failure::NeedPassword`. Else each entry: `by_index_decrypt` (`InvalidPassword` → `WrongPassword`), its place from `Names::place` (never outside the folder), directories created, file written through `Capped` (shared byte budget), read errors mentioning auth/checksum/crc/corrupt → `WrongPassword`, modification time restored from the ZIP local time (`file_time`).
   - 7z: header needs a password → `NeedPassword` or `WrongPassword`; not readable → tar; not encrypted → tar, or here when a name is not ASCII; encrypted → each entry through `Capped`, placed by `Names::place`. Errors mapped by `seven_failure`.
   - RAR: no password → tar; a tar "encrypted"/"passphrase" message → `NeedPassword` if WinRAR exists, else `NeedWinRar`. With password: `UnRAR x -idq -y -o+ [-p..] <archive> <dest>\`. Exit 11 or 12 → `WrongPassword`, 3 → `DamagedOrWrong` (cannot tell a damaged archive from a wrong old-format password), other → `WinRar(code)`.
   - Symbolic links: Windows creates them only for an administrator or in developer mode. When tar's only complaints are links it could not create (`refused_names`, checked against the type `l` in `tar -tvf`: `listed_links`), the extraction succeeds and a toast names what was left out. Hard links, and names outside ASCII in tar's message, stay errors.
   - Other: tar; if tar says locked and the file opens as a ZIP (self-extracting archive renamed), empty the folder and extract as ZIP.
5. External tools are watched (`run`): every 100 ms the bytes in the destination are summed (`dir_size`, links not followed; the size of the newest file is asked to the file, the listing of its folder is late while it is written); above the limit the tool is killed. Over-limit gives `Grew` (more than announced + slack) or `DiskFull`.

`extract_new(archive, dest, pw, work)` (menu "Extract to <name>\"): `dest` appears only when everything is out. The folder name comes from `ops::free_name`, so an existing folder gets ` (2)`, ` (3)`...

`extract_here(archive, dir, pw, work, ask)` (menu "Extract here"): extracts into the draft, then lists the names already taken (`clashes`: files, and anything facing a folder; two real folders merge). If there are some, `ask(names)` opens `SheetKind::Taken` and waits: Replace (`Clash::Replace`: the file in place goes to the Recycle Bin first, never a folder nor a link), Keep both (free name), Skip, or give up (nothing is added). `merge` then moves each entry. A name taken while the question was open is not replaced. A link or junction is never entered. A file that cannot be replaced (in use) does not stop the others; the message names it.

## Password dialog loop

`App::extract` → `job` (background thread) → `job_done`: `NeedPassword` opens the sheet `SheetKind::Unlock`; `WrongPassword` opens it again with an error; `Ok(name)` reloads the folder's tab with the new item selected. Other failures become toasts (texts `need_winrar`, `too_big`, `grew`, `disk_full`, `locked_method`, `locked_kind`, `damaged_or_wrong`, `winrar_failed`, `winrar_create_failed`, or the tool's message).

## Compression

Items must share one folder: for a selection of several folders (search results) the menu has no entry to compress, and `archive_plan` returns None. Archive name: the stem of the single item, or the folder's name for several; ` (2)`, ` (3)`... until free.

| Command | Function | Result |
|---|---|---|
| "Compress to ZIP file" (`cmd::COMPRESS`) | `archive::compress` | `zip_make`: Deflate, names in UTF-8, folder links stored as empty folders, ZIP64 for big files. A file that cannot be read (in use) fails the whole archive, named in the message |
| "Compress with a password..." (`cmd::COMPRESS_LOCKED`) | sheet `SheetKind::Lock`, then `compress_locked` | ZIP: AES-256, Deflate, folders recursed in name order, links and junctions not followed, ZIP64 for files >= 4 GiB, times in local time. 7z: AES-256 + LZMA2, header (names) encrypted. RAR (offered only if WinRAR is installed): `Rar a -idq -y -hp -- <out> <names>` run in `dir`, password on stdin |

## Tests (`src/shell/archive.rs`)

`an_archive_that_lies_about_its_size_is_stopped`, `an_archive_bigger_than_the_free_space_is_refused`, `tar_listing_sizes`, `names`, `compress_then_extract`, `the_mark_of_a_downloaded_archive_goes_to_what_comes_out_of_it`, `names_in_any_script_go_in_and_come_out`, `every_entry_gets_a_name_windows_accepts`, `names_already_taken_are_asked_about`, `a_locked_file_does_not_stop_the_others`, `a_file_being_written_counts`, `a_job_stopped_half_way_leaves_nothing`, `a_locked_entry_cut_before_its_proof_is_refused`, `a_locked_7z_is_as_strong_as_7_zips`, `a_wrong_password_of_an_old_zip_is_told_as_wrong`, `a_full_drive_while_compressing_leaves_nothing`, `a_junction_does_not_stop_a_compression`, `only_abandoned_drafts_are_cleaned`, `zip_with_a_password`, `seven_z_with_a_password`, `seven_z_with_visible_names`, `every_kind_of_locked_archive_gets_the_right_answer`, `extract_here_never_goes_through_a_junction`, `nothing_escapes_the_folder_it_is_extracted_to` (absolute paths, `..`, hard links to outside files), `a_link_that_cannot_be_made_does_not_lose_the_files`, `what_tar_refused`, `damaged_archives_never_crash`, `rar_with_a_password_when_winrar_is_installed` (skipped without WinRAR). UI: `tests/ui/test_archives.py`, `tests/ui/test_archive_passwords.py`, `tests/ui/test_jobs.py`.
