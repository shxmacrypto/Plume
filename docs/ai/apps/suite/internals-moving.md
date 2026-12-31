# suite: Move to another PC (`.plumepack` save, restore, undo)

Read this when you change what an app carries to a new PC, the `.plumepack` file format, the encryption, or restoring
and undoing.

Code: `src/pages/moving_core.rs` (no drawing; format and rules documented at its top), `src/pages/moving.rs` (page,
threads). Crates: `aes-gcm` (STREAM), `argon2`, `miniz_oxide`, `sha2`, `zeroize`.

## What each app carries (`TABLE: &[AppData]`)

One line per app plus `suite`. Fields: `key`, `app`, `dir` (under `%LOCALAPPDATA%\Plume`; "" = that folder, Web),
`scope` (`Scope::Folder`, or `Scope::Root(subs)` for Web: the root's files and only the `reading`, `extensions`
sub-folders), `include`, `exclude`, `locked` (protected by Windows for this user on this PC: never read nor copied),
`tied` (locked files moved aside with the data on restore), `aside_all`, texts `what` / `not` / `locked_note` /
`always_note` (English, shown through `tr`), `extras` (optional patterns, `Extra { id, label, patterns }`), `cache`
(what the app makes again by itself: never saved, left out of a file that holds some, never touched by a restore),
`stays` (`Stays`: what a restore leaves where it is; `Nothing` for most):

- `Stays::Unless(first, group)` (Clipboard): the group goes aside, and is taken from the file, only when the file brings
  `first`. A file without `history.json` leaves this PC's history, pinned items and snippets alone.
- `Stays::OtherNames(dir)` (Web, `extensions`): an entry of that folder that the file does not bring stays; one that it
  brings is replaced whole. The browser's profile stays on this PC and loads its extensions from these folders.

| Key | Dir | Carried | Left out / locked | Extras |
|---|---|---|---|---|
| web | (root) | `plume.json`, `archive.json`, `sessions.json`, `todo.json`, `custom.json`, `stats.json`, `reading.json`, `reading/**`, `notes.json`, `notes.bin`, `vault.bin`, `extensions/**`, `ntp-bg.*` | locked `EBWebView/**` (WebView2 profile, DPAPI), `hello.bin` (tied) | |
| fex | FEx | all | `index.bin` | |
| mail | Mail | `accounts.json`, `settings.json`, `unsent`, `unsent/**`, `unsent-*/**` (messages waiting to be sent); `aside_all` | always note: passwords stay in Windows' Credential Manager | `messages`: `*/**` |
| viewer | Viewer | all | locked `viewer.json` (PC id, token, DPAPI key) | |
| music | Music | all | `cache/**`, `covers/**`, `motion/**`, `captions/**`; `cache`: `link.json` (linked phones), `jam.json`, `visitor.json`, `page-reader-*/**`, `account/**` (sign-in to the Plume account): this PC's own, neither saved nor replaced; `account/music.bin` is locked and tied: put aside with the library it was compared with, so the next exchange joins both and removes nothing; `waves/**`: made again. `accounts.json` goes with the library it speaks of; its sign-ins (DPAPI) open on this PC only | `offline`: `cache/**` |
| launcher | Launcher | all | `files.bin` | |
| passwords | Passwords | all (vault stays locked by its master password) | locked+tied `hello.bin` | |
| media | Media | all | `library.tsv`, cache `thumbs*/**` | |
| backup | Backup | all | `cli/**` | |
| clipboard | Clipboard | all | locked+tied `history.dat`, `images/*.dat` (the history, the pinned items and the snippets, when encrypted) | |
| boost | Boost | `settings.json` only | snapshots, undo list, graphics profiles | |
| snap | Snap | `settings.json` only | the history, the captures not saved elsewhere, the links | |
| replay | Replay | `settings.json`, `stars.json` (favourites: they find their clips again once these are copied to the new PC) | the clips (ordinary videos, in the Videos folder unless another was chosen), `library.json`, `thumbs` | |
| suite | Suite | `settings.json` (shared language and look) | | |
| drop, task, clean, pdf, calendar, convert, notepad, create | own name | all (`settings_only`) | | |
| cut | Cut | all | cache `Stills/**` (pictures turned into PNG) | |

`COMMON_OUT` never carried: `**/*.tmp`, `**/*.part`, `**/*.lock`, `**/*.log`, `**/*.old`, `**/desktop.ini`,
`**/Thumbs.db`. `NOTHING` (apps with nothing to carry) is empty; a test checks every app is in one of the two.

Patterns (`glob`): relative paths with `/`, `*` and `?` inside one name, `**` any number of folders, case ignored.
`AppData::class(rel)`: Locked first, then In (include, not exclude, not common), then Extra(k), else Out; `cache` is Out before all of them. `scan(root)`
walks the folder (never follows links; a locked folder is noted, not walked), collects `Found { rel, size, class }`,
empty folders that would be In (`dirs`), and `locked` (a locked file or folder exists).

## The file, format 1 (`FORMAT`), extension `EXT` = `plumepack`

```text
header   "PLUMEPACK" | format u8 (1) | mode u8 (0 plain, 1 password) | 0 u8         (HEAD_PLAIN = 12 bytes)
         mode 1: Argon2id memory KiB u32 | passes u32 | lanes u32 | salt 16 | nonce 7 (HEAD_SEALED = 47 bytes)
body     mode 0: the logical stream as is
         mode 1: 64 KiB pieces (PIECE), each AES-256-GCM in the STREAM construction (StreamBE32: piece number
         and "last" flag in the nonce), associated data = the whole header, each piece +16 bytes (TAG)
logical  file bytes one after another (stored, or deflate level 6 when more than 64 bytes smaller), then the
         manifest (JSON), then the trailer: manifest offset u64 | length u64 | SHA-256 of manifest 32 | "PLUMEEND"
```

Manifest: `{"format":1,"plume":"<SUITE_VERSION>","date":"YYYY-MM-DD HH:MM","created":<unix s>,"pc":"<COMPUTERNAME>",
"apps":[{"key","dir","extras":[ids],"left":bool,"dirs":[…],"files":[{"path","size","sha256","offset","stored",
"method":"deflate"|"store","time":<unix ms>}]}]}`. Little endian throughout. `time` is the date of the file, set again when
it is unpacked (Plume Passwords opens the newer of `vault.ppw` and `vault-unsaved.ppw`). Files from before 2.3.1 have
none: theirs are the dates of the restore, `vault-unsaved.ppw` last. A date of 0 or in the future is ignored.

Constants: `DEFLATE_MAX` = 8 MiB (larger files are stored, read in `BLOCK` = 1 MiB blocks), `KDF` = (65536 KiB, 3
passes, 1 lane) = Plume Passwords' vault setting (tests: 1024, 1, 1), `KDF_MAX` = (256 MiB, 8, 4): a file asking more is
`Damaged`. `MIN_PASSWORD` = 8 characters. Salt 16 and nonce 7 bytes from `OsRng`; the key is `Zeroizing`.

## A copy of the settings only (`part`)

`weekly.rs` writes ordinary Plume files whose manifest says `"part":true` and `"format":2` (an older Plume Suite answers "made by a newer version" instead of replacing whole apps). Restoring one replaces the files it brings and nothing else (`plan_moves`), keeps the ones before like any restore, and can be undone. The page shows "Its settings only" for each app. None is made while the last restore is `unfinished`: its settings are half of one PC, half of another.

Before its files are moved in, `keep_here` (`moving_core`, then `weekly`) completes each unpacked `settings.json` from the one of this PC: the secrets the copy was made without (Plume Drop's code: the phones stay linked), and what describes this PC rather than a choice (`weekly::of_this_pc`: a graphics profile blocked after a crash and the kept undo lists already told about in Boost, Print Screen in Snap, what opened folders before FEx).

`without_secrets` takes out of the copy every value whose name holds a word such as `password`, `token`, `pin`, `auth` or `key`. A yes or no and a number stay. So does a `key` that is a keyboard shortcut, or none (`"key_save": "Alt+F8"`): `autostart_core::Keys::parse` must understand it, or the person's keys are lost when the copy is put back.

## Saving (`save`)

Writes `<dest>.plumepack.part` (`part_of`), renames to `dest` only when complete; any error or cancel deletes the part.
A file gone since the scan is skipped; any other open error stops the save (a file missing data would only be found
out on the new PC). Closing the window cancels
the save (`apps::finish_or_stop`), and the program ends once the part is deleted. A manifest larger than `MANIFEST_MAX` stops the save too (`Error::Io`), so every file written can
be opened. The page first asks the save dialog (`plume_ui::dialogs::save_as`, default name
`Plume-YYYY-MM-DD.plumepack`), then requires the apps concerned to be closed (`open_apps`, also counting their `.old`
programs); "Wait for them to close" polls every 700 ms.

## Opening (`Pack::open`)

`read_head`: no magic → `Foreign`; format > 1 → `Newer`; format 0 or byte 11 not 0 → `Damaged`. Sealed without a
password → `NeedPassword`. Reading the trailer (the last piece) fails to decrypt → `WrongPassword` (cannot be told
from damage). Then: trailer end mark, offsets consistent, manifest ≤ `MANIFEST_MAX` (256 MiB, about a million files;
read block by block, so what is held grows only with what was really read and opened), manifest hash, `format`, and `plume`
newer than this hub → `Newer`. Every app: known key, listed once; extras known; dirs safe and In. Every file: `safe_rel`
(no `..`, no drive, no `\`, no `:*?"<>|`, no control chars, no name ending in dot or space, no device names `con prn
aux nul conin$ conout$ com0-9 lpt0-9`), allowed by the app's line with the file's extras, offsets contiguous from 0
up to the manifest (no gap or overlap), deflate sizes ≤ 8 MiB, stored = size for "store", no two names equal under
Windows' upper-casing (`name_key` with `LCMapStringEx` invariant). Anything wrong → `Damaged`. What is in the app's
`cache` is checked like the rest, then left out of `files` and `dirs`: files made by 2.3.0 hold thumbnails.

## Restoring (`restore`)

1. Free space check: needed bytes + `SPARE` (256 MiB) on the Plume folder's disk, else `NoRoom(need)`. Then the turn
   (`Turn`, a named mutex per Plume folder: one restore or undo at a time, whichever hub does it). A restore that was cut
   before is undone first; one of its apps open → `Error::Open`.
2. Unpack every chosen app into `%LOCALAPPDATA%\Plume\.restoring\<key>\…`, each file checked against size and SHA-256
   while written (`extract`). Closing the window cancels it, and the program ends once the folder is deleted.
   When Plume Suite opens, `tidy` deletes a `.restoring` that a power cut left, unless an unfinished record needs it or
   another Plume Suite has the turn.
3. `swap`: per app, move aside (rename) every current file that is In, a chosen extra, tied-locked, everything when
   `aside_all`, or that the pack brings (except what `stays`), into `<Dir> (before restore YYYY-MM-DD HH-MM-SS)` next to the app's folder
   (Web: `Web (…)`); empty folders left behind removed; then move the new files in and create empty `dirs`.
   `plan_moves` works all of it out first, and refuses a place that is taken (a kept folder of the same name, a file it
   would not move aside); `carry_out` then moves. `move_file` never overwrites. Any failure puts every move back in
   reverse order, removes the folders it created, and writes the record of the restore before again. From the first move
   to the last, `apps::must_finish()` is held: closing the window does not cut it.
   Just before the first move, `restore_closed` asks again which apps concerned are open (the page passes
   `open_apps`; `restore` passes none): one opened during the unpacking stops the restore with `Error::Open(apps)`,
   nothing replaced, and the page goes back to "Close {apps} first" with its "Wait for them to close" button. Undo
   asks the same right before it moves anything.
4. Record `Suite\moving\last-restore.json` (`{stamp, apps:[{key, aside, moved, written, dirs, made}], older}`), flushed
   to the disk (`place::write_file`), written twice: the plan before the first move, with `"unfinished": true`, and what
   was done after the last one, without it (records from before 2.3.1 never have it). `older` keeps folders of earlier
   restores still present.
5. The staging folder is deleted, except when a restore could be neither ended nor put back whole (its record stays
   unfinished): an undo looks in it for the files that never moved. The page lists notes: app not installed, `locked_note` when files were
   left on the old PC, `always_note`.

## Undo and forget

`undo(root)`: for each app of the record: delete what it wrote (except a replaced file whose kept copy is gone:
already put back), remove its empty `dirs` and the empty folders it made inside the
app's folder (first: a file of this PC may have the name of one), move kept files back, delete the kept folder. Of an unfinished record, a planned file with no kept copy is passed over, and so is a new file
still in `.restoring` (what is in the app's folder under that name was not brought by the restore); the page then says that
the last restore was interrupted, and offers the undo but not "Delete the kept copy" (nothing of it is shown while a restore is
still moving its files, in this hub or in one whose window is closed: `at_work`). Then the record keeps only `older` folders (or is deleted). `forget_kept(root)`: takes the
turn, writes a record that only lists the folders to delete (a copy deleted in part is never put back), deletes them, then
the record. Both ask for confirmation in the page and run on a thread (`Job::Undoing`, `Job::Forgetting`: every button of the page waits); for the
undo, apps must be closed. The size of the kept folders is added up on the thread of `rescan` ("…" until then).

After a restore or an undo the page calls `Hub::take_settings` before it writes its notes: `settings.json` may have been
replaced, so the window takes its language (`Hub::speak`) and its look (`look::apply`) again.

Test variables: `PLUME_SUITE_RUNNING_FILE` (file listing app keys treated as open), `PLUME_SUITE_TEST_PASSWORD`
(test-hook build: password used when the field is empty).
