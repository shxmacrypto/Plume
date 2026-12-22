# music: the person's files (tags, watched folders, playlist files, safe writing)

Read this when you change "Edit song info", how the music folders are followed, M3U8 lists, or anything that writes a file outside the data folder.

Files: `src/files.rs` (writing), `src/tags.rs` + `src/ui/tags.rs` ("Edit song info"), `src/watch.rs` + `src/ui/folders.rs` (watched folders, lists), `src/m3u.rs` (lists), `src/library.rs` (`changed`, `retag`, `take_in`), `src/header.rs` (what a file says of its sound, checked before it is opened).

## Writing (`files.rs`): never in place

- `part_of(dest)`: the working copy, in the same folder, ending in `.plume-part` (no player and no scan takes it for music).
- `put_new(part, folder, base, ext)`: a finished new file gets its name, "(2)", "(3)"… when taken; never over another file (downloads).
- `replace(part, dest)`: `ReplaceFileW`, so the file keeps its creation date, rights and other streams. An error means `dest` is as it was. A file open in this player can be replaced (Rust opens with delete sharing): the player goes on reading the old sound.
- `save(dest, bytes)`: a file whose name the person chose in a dialog (lists).
- Everything is `sync_all`'d before it takes a name. State files of the app itself use `library::write_atomic`.

## "Edit song info" (`tags::write`)

1. Refused at once: read-only, held by another program, a picture that is not PNG/JPEG/GIF/BMP or over 12 MB, a file Symphonia cannot read.
2. Copy to the working copy; every kind of tag the file has is changed there with lofty (a missing main tag is made from the older one). ID3v2.3 stays 2.3. Items Plume does not show stay (lofty keeps them; a test checks each format).
3. The copy is read again: every field must say what was asked, and **the sound must be the same packet for packet** (`sound`: count, length, hash of every packet). Else `Fail::Check`, the copy is thrown away.
4. `files::replace`. Then `Library::retag(track, true)`, the kept cover of the file is forgotten (`App::forget_cover`), lyrics looked for again if the title or artist changed.

Dialog (`Modal::Tags(TagAsk)`): stages Reading → Ask → Saving(n) → closed, or Failed(text) with only the files that failed left in it. Several songs: no title nor number; a field whose files differ shows "Several values" and is written only when typed in; `edit()` gives only what changed. Fields are the window's single text box (`edit_for` = one of `ui::tags::FIELDS`); Tab / Shift+Tab, Enter saves.

## Watched folders (`watch.rs`)

- One thread per folder of Settings (a folder inside another is watched with it), `ReadDirectoryChangesW` on the whole tree, told after 1.5 s of calm (20 s at most). Too many changes for the 64 KB buffer, or more than 2000: `Change::Whole`, the folder is read again.
- A folder that is not there is looked for every 5 s and read whole when it comes back.
- A folder on a USB or memory-card drive is **not** held open (Windows could not eject it): it is only read when it comes back, and by "Rescan".
- Files are read on the watching thread, then `App::folder_changed` → `Library::changed(found, gone)`: a file moved or renamed (same title, artist, album, number, length; one candidate only) keeps its likes, plays and places in playlists, and the queue follows; nothing is written when nothing is new.
- `App::watch_folders` is called by `rescan` (start, folders added or removed).

## Playlist files (`m3u.rs`)

- Read: `.m3u8` and `.m3u`, UTF-8 else the Windows alphabet; `#PLAYLIST`, `#EXTINF`; places from the list's folder or whole, `file:///`, YouTube and SoundCloud links (validated ids). 8 MB, 10,000 songs at most. Other lines are listed as not found.
- A place on the network is opened only when it is on the share of a music folder of the person or of the list itself; Windows devices and streams never.
- From: "Open a playlist file (M3U8)…" in the import dialog, or a list given on the command line. The result uses the import dialog's `Done` stage. `Library::take_in` finds songs already known by their path whatever its case.
- Write: "Save as a playlist file (M3U8)…" in a playlist's menu; files under the list's folder by their place from it, others whole, streams as links.

## Checks before a file is opened (`header.rs`)

`check` refuses numbers no sound has (rate 0, no channel, blocks of nothing) in WAV, AIFF and MP4 headers, before Symphonia sees them: a damaged file is an error message, never a crash (release builds stop at a panic). Every reader of sound files opens them with `header::source(File)`: it checks, and gives Symphonia an AIFF whose sound length is right (Symphonia counts 8 bytes too many: the start of a tag heard, or the last moments lost).
