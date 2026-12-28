# apps/drop: transfers (uploads, downloads, offers, names)
Read this when you change how files and texts come in from a phone or go out to it, how names are made safe, or how crashes are cleaned up.

Code: `hub.rs` (`upload`, `begin`, `receive`, `upload_at`, `upload_cancel`, `drop_halves`, `text`, `download`, `download_folder`, `offer_files`, `offer_folder`, `offer_text`, `withdraw`, `clean_parts`, `is_part_name`), `util.rs` (`safe_name`, `claim_name`, `free_space`, `human_size`, `is_link`, `mime`, `is_image`).

## Phone → PC: a file (`upload` → `begin` → `receive`)

1. `Content-Length` required (411). Name = `safe_name(query "name", default "file")`; a name that `is_part_name` (like this app's own transfer files) gets a leading `_`, so the start-up cleaning never takes it.
2. Inbox folder (`Settings::folder`, default `Downloads\Plume Drop`) created if needed (500 `folder`, `HubEvent::NoFolder`, toast "Can't save {}: the folder for received files can't be opened").
3. Free space: refused (413 `space`, window toast "Not enough free space on this PC for {} ({})") unless length + bytes of uploads in progress (`Inner::incoming`) + `FREE_RESERVE` (2 GiB) ≤ free space for this user (`GetDiskFreeSpaceExW`). Unknown free space → accepted. `incoming` holds what is still to come: what is written is taken off every 200 ms, the rest at the end. Steps 2, 3 and 5 ask the disk without the server's lock; `half_at` looks at the lists before and after.
4. `HubEvent::Incoming` → a history row in state `Running`.
5. Temporary file `.plumedrop-<id>-<8 random>.part` in the inbox, created only if absent (`create_new`), opened without `FILE_SHARE_DELETE` (nobody can delete it while open; another Drop's start-up clean-up never takes it).
6. Body copied in 64 KiB reads (`CHUNK`) through a 256 KiB buffered writer, never whole in memory; `HubEvent::Progress` at most every 200 ms, and at the same time a check that the device is still let in with the key it started with (`still_in`): disconnected → the transfer stops.
7. Complete (bytes = length): the temp file is flushed to the disk (`sync_all`) first; if the phone cancelled meanwhile, it is removed (400 `cut`); else `claim_name` creates the final name empty, only if free (`name`, then `name (2).ext` … `name (9999).ext`), then the temp file is renamed onto it. Two uploads of the same name get two names; an existing file is never replaced. Then `:Zone.Identifier` = `[ZoneTransfer]\r\nZoneId=3\r\n`; `HubEvent::Received`; 200 with the saved name.
8. The disk refuses: the temp file is deleted, `HubEvent::Failed`, 500 `save`.
9. The body stops short: 400 `cut` (best effort: the phone may be gone). An upload that can go on (below) is kept, `HubEvent::Waiting`; any other is deleted, `HubEvent::Failed`.
10. `plume_ui::awake::pc` is held from the first byte to the last, for downloads too: the PC does not fall asleep under a transfer.

### An upload that goes on after a cut (`Half`)

The page names each sending with a random id (`up`) and says where it starts (`at`) and the whole size (`size`); the body is the rest of the file. `Inner::halves` lists, per (device, `up`), the uploads that run (`file: None`, `live` = their connection) and those that wait (`file: Some`, still open without delete sharing, so nobody can put another file in its place).

- `GET /api/upload?up=` (`upload_at`) says from which byte the phone goes on. If the PC still waits for bytes on the connection the phone lost, `stop_running` closes it (`close_now`: `shutdown` alone does not wake a read that already waits, `CancelIoEx` does) and waits until what came is put away (at most 5 s).
- `begin` accepts the rest only from exactly that byte, for the same size, device and id; anything else is 409 `from` with the right `at`, nothing written. The window keeps the same line (`Incoming` only once).
- Cancelled, or its phone disconnected, before it is listed (the disk is slow to answer `begin`): `Inner::asking` holds the uploads at that step, by connection, and `begin` answers `cut`.
- Kept while the device stays let in, at most `HALF_FOR` (15 min, checked by `prune`, each second) and `HALVES_PER_DEVICE` (8, the oldest gives way). Cancelled on the phone (`/api/upload/cancel`), disconnected at the PC, or the window closed (`Hub::close`): deleted at once.
- `Inner::ended` remembers the last 200 finished ones with their names: a phone that lost only the answer learns that its file is there, and never sends it twice.
- Without `up` (another client than the page), the body is the whole file and a cut loses it.

## Phone → PC: a text (`text`)

JSON `{"text": …}` ≤ `TEXT_MAX` 1 MiB; blank → 400. `HubEvent::Text` → the window: a link (`is_link`: starts with `http://`/`https://`, longer than 8, no whitespace) is stored trimmed as `Kind::Link`, opened in the browser only with "Open them in the browser" on (default off), toast "Link received"; other text is copied to the clipboard if "Copy it to the clipboard" is on (default on), toast "Text copied to the clipboard" or "Received text". Both go to history.

## PC → phones: offers

| Source | Code |
|---|---|
| "Send files…" (`dialogs::pick_files`), drop on the window (`WM_DROPFILES`), Ctrl+V of files copied in Explorer (`CF_HDROP`), command line, second launch | `App::share` |
| "Send text…" (compose field; Enter sends, Esc cancels) | `App::share_text` → `Hub::offer_text` (kind `Link` if `is_link`) |

`share` sorts paths: folders go to a worker thread (`zip::walk`), then `share_folders` → `Hub::offer_folder` (one ZIP each, name `<folder>.zip`); files → `Hub::offer_files`, which keeps only the first `OFFERS_MAX` (60) regular files of the call (toast "Only {} files can be offered at once. Left out: {}. Send their folder instead."); a missing path → "Can't read {}". After each offer the list keeps the newest 60 (`drain`); history rows of offers pushed out leave the `Shared` state (`pushed_out`). "Stop" withdraws one (`Hub::withdraw`) and stops the phones that are saving it (`Inner::stopped`, looked at by `Guarded`); an offer pushed out by newer ones is saved to its end. Offers live only in memory: at the next start, `load_history` turns `Shared` into `Done`.

## PC → phone: a download (`download`)

The offer is looked up by id (404 `gone` if withdrawn, file missing, or not a file). A file is opened, its length taken then, streamed in 64 KiB pieces through `Guarded` (every 200 ms: stops once the device is disconnected or the offer stopped, else keeps the device and its Save ticket alive). A `Range` header gets that piece (206, `http::range`; 416 outside; several pieces at once: the whole file); `ETag` = length and date of the file, so a browser that says `If-Range` never glues two versions together. The Save link: see `ticket_download` in [internals-security.md](internals-security.md). Preview (`inline=1` and `is_image`: jpg, png, gif, webp, bmp) is inline and not counted. Otherwise `HubEvent::Saved{done:false}` at start and `{done:true}` when every byte went: the history row shows "saved by <device>" and counts saves (once per ticket, however many pieces). A ZIP has no ranges. A folder offer goes to `download_folder`: walked again now, its exact ZIP size announced, then written ([internals-zip.md](internals-zip.md)); a file that changed cuts the transfer.

## Names (`safe_name`)

1. Keep only the part after the last `/` or `\`.
2. Drop characters that change how a name looks (`deceiving`: U+200B, U+200E, U+200F, U+202A–U+202E, U+2060–U+2069, U+FEFF, U+00AD, U+061C, U+180E; the same list as Plume Mail's).
3. Control characters and `< > : " | ? *` → `_`.
4. Trailing dots and spaces removed (Windows would drop them itself); leading spaces trimmed; empty → `file`.
5. Reserved stems `CON PRN AUX NUL CONIN$ CONOUT$ COM0-9 COM¹²³ LPT0-9 LPT¹²³` get a leading `_`.
6. Longer than 150 chars → first 140 chars + its extension if ≤ 12 chars.

## Crash leftovers (`clean_parts`, at `Hub::new`, on its own thread)

In the inbox, regular files (not links, not folders) whose name is exactly `.plumedrop-<1–20 digits>-<8 letters/digits>.part` and unchanged for `STALE_PART` (24 h) are deleted. A transfer in progress keeps its file open without delete sharing, so it cannot be deleted (age is a second guard; test `a_transfer_in_progress_is_never_removed_even_when_its_file_looks_old`). Other files, even `.plumedrop-N.part`, stay (test `a_file_already_named_like_a_transfer_in_progress_is_left_alone`); a phone's file of such a name is saved as `_<name>` (test `a_file_named_like_a_transfer_is_saved_under_another_name`).

## Sizes (`human_size`)

1024-based, `B KB MB GB TB`: "512 B", "1.5 KB" (one decimal under 10), "15 MB".
