# music: cache of streamed songs

Read this when you change what stays in or leaves the cache of streamed songs and music videos, the room limit, "heard once" deletion, or "Clear the cache".

Files: `src/cache.rs` (rules, scan, delete, worker thread `cache`), `src/ui/keep.rs` (`cache_snapshot`, `cache_started`, `cache_clear`). Settings `cache_mb` (default 2048), `cache_keep_plays` (default 3), `cache_drop_after` (default 0). Fetching: [internals-ytdlp-ffmpeg.md](internals-ytdlp-ffmpeg.md).

## Folder and names

- `cache::dir()` = `<data_dir>\cache` (`%LOCALAPPDATA%\Plume\Music\cache`, or `PLUME_MUSIC_DIR\cache` in tests).
- Only files starting with `yt-` or `sc-` are looked at (`scan`). A song's files are grouped by the part of the name before the first dot: `yt-<id>.m4a`, `sc-<fnv>.mp3`, `<name>.downloading` (marker), `<name>.clip.<height>.mp4`, `<name>.clip.id` (clip memo), `<name>.clip.sync` (clip offsets), `<name>.clip.sound.m4a` (temporary), clip pictures. Music videos thus go with their song.
- Songs downloaded for good live in the download folder and are never touched. A library file that lies inside the cache folder is protected.

## What a song is worth (`value`)

(1 + plays + bonus) × 0.5^(days since last play / 30), the bonus for a liked song being `keep_plays` (min 1). A song saved for good (`Info.saved` = the track has a local file) is worth -1 (goes first). A file the library does not know is worth 0.

## Trim to the room (`plan`)

When the total of all entries exceeds `limit` (`cache_mb` × 1 MiB; 0 = no limit): sort non-busy, non-protected entries by value, then oldest `mtime`, then name; delete until under the limit.

## Heard once (`OneOffs`, counted in songs started, not in time)

- `cache_started` (each new song; not during a Jam, which only trims): the previous song goes on the waiting list if it is a one-off: not local, streamed (`yt` or `url`), not liked, `plays < cache_keep_plays`.
- `due(after)`: waiting songs heard `after` songs ago (`cache_drop_after`; 0 = off, list cleared) are deleted (`Job::Drop`), unless protected; a song played again or liked meanwhile leaves the list.

## Protection

`cache_protected` (library keys → cache names): current, prepared, loading, `OneOffs.current`/`before`, queue positions qpos−1, qpos, qpos+1 and the next index, songs queued/running in "download for good". Entries marked busy: a `.downloading` marker younger than 2 h (older ones are crash leftovers).

## Deleting safely

- `delete_unused(p)`: opens the file with `DELETE` access, share mode 0 and `FILE_FLAG_DELETE_ON_CLOSE`. If anyone holds it open (player, yt-dlp, a copy), the open fails and nothing is deleted.
- `delete_entry`: sound first, then `.clip.` files, then markers; stops at the first file in use, so a song is never half-deleted below its sound.

## Worker

- `cache::request(Job)` starts thread `cache` once (`OnceLock`) and sends `Trim`, `Drop(names)` or `Clear`. Jobs that piled up are merged into one run (`run`: drops/clear first, then trim when asked).
- `cache::update(Snapshot)`: the window's latest view (`infos`, `protect`, `limit`, `keep_plays`); refreshed at each song start and when settings change.
- After each run: `Report { bytes, songs, freed }` (songs = entries with a sound file; `freed` kept from the last Clear), then the `on_report` callback repaints the window. `size_text` formats "1.4 GB"/"650 MB" (French "Go"/"Mo" with a comma; other languages use the English units).
- Triggers of `Trim`: end of every fetch (sound or clip), song start, settings.

## Other folders

The same thread trims the data folder's other growing folders once a launch (`Job::Folders`, `trim_folders`, limits `FOLDERS`): see [data.md](data.md).

## Settings page

"Clear the cache" (`Hit::Action("clear_cache")` → `App::cache_clear`) deletes everything not in use and shows what was freed.
