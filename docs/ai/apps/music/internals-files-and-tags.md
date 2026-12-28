# music: the person's files (tags, watched folders, playlist files, safe writing)

Read this when you change "Edit song info", how the music folders are followed, M3U8 lists, or anything that writes a file outside the data folder.

Files: `src/files.rs` (writing), `src/tags.rs` + `src/ui/tags.rs` ("Edit song info"), `src/watch.rs` + `src/ui/folders.rs` (watched folders, lists), `src/m3u.rs` (lists), `src/library.rs` (`changed`, `retag`, `take_in`), `src/header.rs` (what a file says of its sound, checked before it is opened).

## Writing (`files.rs`): never in place

- `part_of(dest)`: the working copy, in the same folder, ending in `.plume-part` (no player and no scan takes it for music).
- `put_new(part, folder, base, ext)`: a finished new file gets its name, "(2)", "(3)"… when taken; never over another file (downloads).
- `replace(part, dest)`: `ReplaceFileW`, so the file keeps its creation date, rights and other streams. Windows does it in two steps: the old file is `<name>.old.plume-part` between them, takes its name back if the second one fails, and goes after a success. An error means `dest` is as it was. A file open in this player can be replaced (Rust opens with delete sharing): the player goes on reading the old sound.
- `save(dest, bytes)`: a file whose name the person chose in a dialog (lists).
- Everything is `sync_all`'d before it takes a name. State files of the app itself use `library::write_atomic`.

## "Edit song info" (`tags::write`)

1. Refused at once: read-only, held by another program, a picture that is not PNG/JPEG/GIF/BMP or over 12 MB, a file Symphonia cannot read.
2. Copy to the working copy; every kind of tag the file has is changed there with lofty (a missing main tag is made from the older one). ID3v2.3 stays 2.3. Items Plume does not show stay (lofty keeps them; a test checks each format).
3. The copy is read again: every field must say what was asked, and **the sound must be the same packet for packet** (`sound`: count, length, hash of every packet). Else `Fail::Check`, the copy is thrown away.
4. `files::replace`. Then `Library::retag(track, true)`, the kept cover of the file is forgotten (`App::forget_cover`), lyrics looked for again if the title or artist changed, now for the song playing, at the next play for the others (`lyrics::renamed`: the text kept is shown until a search with the new names answers; what the person chose stays).

Dialog (`Modal::Tags(TagAsk)`): stages Reading → Ask → Saving(n) → closed, or Failed(text) with only the files that failed left in it. Several songs: no title nor number; a field whose files differ shows "Several values" and is written only when typed in; `edit()` gives only what changed. Fields are the window's single text box (`edit_for` = one of `ui::tags::FIELDS`); Tab / Shift+Tab, Enter saves.

## Watched folders (`watch.rs`)

- One thread per folder of Settings (a folder inside another is watched with it), `ReadDirectoryChangesW` on the whole tree, told after 1.5 s of calm (20 s at most). Too many changes for the 64 KB buffer, or more than 2000: `Change::Whole`, the folder is read again.
- A folder that is not there is looked for every 5 s and read whole when it comes back.
- A folder on a USB or memory-card drive is **not** held open (Windows could not eject it): it is only read when it comes back, and by "Rescan".
- Files are read on the watching thread (`ui/folders.rs` `Told::read`; a path is first spelled as the disk writes it, `library::spelled`), then `App::folder_changed`.
- `App::watch_folders` is called by `rescan` (start, "Rescan", folders added or removed).

## One way in for what the disk says (`library::Seen` → `App::disk_told` → `Library::changed`)

- The scan of `rescan` and the watch both fill a `Seen` on a thread: `found` (files read), `named` (files only online, `library::online`: known by their name, never opened, since opening one would download it), `missing` (`library::missing`: sure answers only; away is not gone), `covers` (kept pictures that are out of date).
- `Seen::only_in`: a folder removed from the list during the look gives nothing.
- A file moved or renamed (same title, artist, album, number, length) is recognised whatever the order in which the two places are told, app open or closed (`Library::twins`: the only song like it that has its file and that the person did nothing with). Its likes, plays, dates and places in playlists go to the new entry. Capitals alone changed: the same song.
- A file gone with the app open is forgotten 30 s later only (`HOLD`, `Seen.wait`): another folder may tell its new place.
- `App::keys_moved` gives the new key to all that holds the old one: queue, player, undo, Jam, words and their times (`lyrics::rekey`), listening history (`History::rekey`), the songs kept whole in the Home mixes and "For you" (`songs_moved`). **Anything new that keeps a song's key must be added there.**
- "Remove" on a folder: `Library::drop_folder`. Its songs go, except those of another folder of the list, the liked ones and those of a playlist. Songs of the queue stay until the next launch with `added = 0` (`Track::left`), out of every list. An empty list of folders is a choice and stays empty.
- Nothing is written when nothing is new.

## Network shares (`there.rs`)

`Track::local` and `art::source` ask `there::file`. For a file on a share (or a drive letter that leads to one), the window's thread takes the last answer known and a thread asks again; a share that is away is asked once every 5 s, not once per song. Other threads ask the disk. Never call `Path::is_file` for a song on the window's thread.

## Playlist files (`m3u.rs`)

- Read: `.m3u8` and `.m3u`, UTF-8 else the Windows alphabet; `#PLAYLIST`, `#EXTINF`; places from the list's folder or whole, `file:///`, YouTube and SoundCloud links (validated ids). 8 MB, 10,000 songs at most. Other lines are listed as not found.
- A place on the network is opened only when it is on the share of a music folder of the person or of the list itself; Windows devices and streams never.
- From: "Open a playlist file (M3U8)…" in the import dialog, or a list given on the command line. The result uses the import dialog's `Done` stage. `Library::take_in` finds songs already known by their path whatever its case, or by their link: those stay as they are (a list says less of a song than what is known of it).
- Write: "Save as a playlist file (M3U8)…" in a playlist's menu; files under the list's folder by their place from it, others whole, streams as links.

## Checks before a file is opened (`header.rs`)

`check` refuses what no sound has, before Symphonia sees it: a damaged file is an error message, like any other unreadable one.

- WAV, AIFF: rate 0, no channel, blocks of nothing.
- MP4 (`mp4`): a time scale of 0; tables of `stbl` that say more entries than their box holds (`table`); a sample entry shorter than its fixed part, an AAC description (`esds`, also inside `wave`) without its first descriptor (`sample_entry`, `descriptors`); a track without its handler; a fragment that says of its first sample what it does not hold (`run`).
- Ogg Vorbis (`ogg`): the setup of each sound is put together from its pages (within the first 64 MB) and its codebooks are read bit by bit (`codebooks`): no dimension, more numbers than the format allows or than there are, code lengths over 32.

What it does not understand is let through: the decoder says the rest. Fragmented files (empty tables), samples of one size, files without chunk offsets and entries that are not sound are all fine (tests `unusual_files_are_let_through`).

Every reader of sound files opens them with `header::source(File)`: it checks, and gives Symphonia the file with a few bytes read otherwise when needed (`Corrected`): an AIFF whose sound length is right (Symphonia counts 8 bytes too many: the start of a tag heard, or the last moments lost), and an MP4 whose list of tags has a broken value without that list (Symphonia only gives the sound here; the tags are read by `lofty`). A song still downloading has its first boxes looked at by `check_start`, no further than the decoder must read to begin.
