# apps/drop: a folder sent as one ZIP
Read this when you change how a folder is offered to phones: the walk, the limits, the ZIP format written on the fly.

Code: `zip.rs` (tests in `zip_tests.rs`). A phone's browser can only save single files; a ZIP keeps the folder's paths (and two files of the same name in different folders). Files are **stored, not compressed** (photos and videos are compressed already). Nothing is written on disk, nothing held whole in memory; the folder is walked again for each download, so a phone gets it as it is now (module comment).

## Walk (`walk(root)` = `walk_within(root, MAX_ITEMS, MAX_DEPTH)`)

- `MAX_ITEMS` = 10,000 files and folders, `MAX_DEPTH` = 64 levels: over → `Refusal::TooBig` ("{} is too big to send as one folder. Send the folders inside it instead.").
- The root may itself be a link (the person chose it); **links inside (symbolic links, junctions) are never followed** and are counted in `left_out` (they could lead out of the folder or loop).
- Explicit stack, no recursion; entries sorted by name; folders read in name order.
- A file is opened to check it can be read now; a locked or forbidden one is left out and counted.
- Unreadable root → `Refusal::Unreadable` ("Can't read {}"); no file but some left out → `Unreadable`; no file at all → `Refusal::Empty` ("{} is empty: nothing to send.").
- Names in the ZIP: `<root>/sub/file.ext`, folders end with `/`; root name = folder name, or the letters/digits of a drive path ("E"), or `Folder`. A name already used in any case gets ` (2)`, ` (3)`… before the extension (`unique`): phones' disks often ignore case. A path longer than 65,535 bytes → `TooBig`.
- Dates: last write time in local time as MS-DOS time/date; before 1980 → 1980-01-01 00:00 (`DOS_START`); year capped at 2107.
- `left_out > 0` with files → offered anyway, toast "Some items in {} are left out: links, or files that can't be read."

## Size before sending (`Tree::len`)

Headers do not depend on checksums, so the exact length is computed from names and sizes (local headers + data + central directory + end records) and sent as `Content-Length` before any byte.

## Writing (`Tree::write(w)`)

For each item: read the file once for its CRC-32 (`pass` without output), write the local header with that CRC, then read it again while sending (`pass` with output). If the second CRC differs, or the file is shorter than when walked → error "changed while it was sent" / "shorter than when the folder was read": the download stops short and the phone sees it failed rather than a damaged ZIP. Then the central directory and end records. Returns bytes written; `download_folder` reports a save as done only if it equals `len()`.

What is written waits in `serve`'s buffer: `download_folder` sends the head at once, and `write` flushes before the checksum of a file of 4 MB or more (`FLUSH_FROM`), so that the phone sees its download begin.

## Format details

| Record | Fields worth knowing |
|---|---|
| Local header `0x04034b50` | version 20 (45 when the size needs ZIP64); flags `0x0800` (UTF-8 names); method 0 (stored); sizes; extra = ZIP64 (id 1, both sizes) when size ≥ limit |
| Central header | ZIP64 extra holds only the full fields (sizes, then offset) |
| End | ZIP64 end record + locator first when count ≥ 0xFFFF, or directory size or offset ≥ limit; classic end record always last |

Limit `LIMIT32` = 0xFFFFFFFF (`Tree::zip64_from`; tests lower it to exercise ZIP64). CRC-32 is computed eight bytes at a time with eight tables built at compile time (`crc_tables`).

## Tests (`zip_tests.rs`)

`checksums`, `a_folder_keeps_its_paths`, `too_many_files_or_too_deep_is_said`, `nothing_to_send_is_said`, `links_inside_are_left_out_never_followed`, `a_file_that_cannot_be_read_is_left_out_and_counted`, `a_file_that_shrinks_or_gets_locked_after_the_walk_fails_the_download`, `names_that_clash_in_any_case_get_a_number`, `names_and_dates`, `zip_samples` (ZIPs read back the way an unzipper reads them). Wire test `a_folder_arrives_as_one_zip_with_its_paths` in `hub_wire_tests.rs`.
