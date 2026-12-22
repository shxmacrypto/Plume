# music: yt-dlp, FFmpeg, song fetching and saving

Read this when you change how a YouTube/SoundCloud song's sound is fetched into the cache, the direct-address shortcut, saving songs to the download folder (M4A/MP3), tool installation/updates, or playlist listing through yt-dlp.

Files: `src/yt.rs` (tools, "sound", "addresses ahead", `fetch`, `download`, `write_tags`, `list`), `src/zip.rs`, `src/net.rs`, crate `plume-update` (`tools::command`, `tools::lock`, `Fail`). Cache rules: [internals-cache.md](internals-cache.md).

## Tools folder

- `tools_dir()` = `PLUME_TOOLS_DIR` or `%LOCALAPPDATA%\Plume\tools` (shared with Plume Web, Convert, Cut, Suite).
- `ytdlp()`: `tools\yt-dlp_win\yt-dlp.exe` (the folder build, Music's own; starts at once) if present, else `tools\yt-dlp.exe` (one-file exe shared with Plume Web; unpacks itself into %TEMP% at each run, about 1 s per song).
- `ffmpeg()` = `tools\ffmpeg.exe`. FFmpeg is needed for MP3 downloads, animated covers, songs sent to a phone, `ffprobe` logging.
- Every yt-dlp run: `CREATE_NO_WINDOW` (`NO_WINDOW` = 0x0800_0000), stdin null, `--encoding utf-8 --no-warnings --no-playlist`, plus `--ffmpeg-location <tools>` when FFmpeg exists (`cmd()`).

## Installing (verified downloads only)

| Tool | Source | Check |
|---|---|---|
| yt-dlp folder build | `YTDLP_ZIP_URL` (GitHub latest `yt-dlp_win.zip`) | SHA-256 must match the `SHA2-256SUMS` file of the same release (`release_sum`); unpacked to `yt-dlp_win.part`, run with `--version`, then swapped in by renames (`.old` kept until the new one is in place). `plume.sha256` written inside. |
| yt-dlp one-file | `YTDLP_URL` (GitHub latest `yt-dlp.exe`) | Same SUMS check; written as `.part` then renamed. |
| FFmpeg | `FFMPEG_URL` (gyan.dev 9.1 essentials, pinned) | `FFMPEG_SHA256`, checked in memory before writing. Only missing `ffmpeg.exe`/`ffprobe.exe` are extracted (`zip::extract_only`); `ffmpeg.pinned` written when both came from the pinned archive. An older FFmpeg already there is kept and used. Same pin in Convert, Cut, Web (a test in Convert compares them). |

- No SUMS available or mismatch → nothing installed, message `YTDLP_UNCHECKED`; FFmpeg mismatch → `BAD_DOWNLOAD`. Both are translated.
- Locks: `plume_update::tools::lock(dir, "yt-dlp" | "ffmpeg")` (one program at a time across apps), plus a process-local mutex in `install_folder`. `tools::writing()` guard while writing.
- `--install-tools [--check] [--hub]` (`yt::command`, run by Plume Suite after installing the app, no window): tools `yt-dlp` (25 MB) and `ffmpeg` (120 MB); lines and exit codes are defined by `plume_update::tools`.
- `install(with_ffmpeg)`: used by the window's install buttons (blocking, on a thread).
- Tests: `PLUME_MUSIC_YTDLP_URL` (local server; a `.zip` URL is used for the folder build), `PLUME_TEST_FFMPEG_URL` + `PLUME_TEST_FFMPEG_SHA256` (test-hook builds only). Test builds never reach GitHub (`ytdlp_zip_url` returns `None` unless a zip URL is given).

### Weekly update (`update_tools_weekly`, at launch)

- Folder build: replaced from the latest release at most once per 7 days (stamp `yt-dlp_win.updated`, content = unix time); skipped when the release SUMS equals `plume.sha256`. A failed attempt writes `yt-dlp_win.tried` and is not retried for 24 h. yt-dlp's own `-U` is not used for the folder build (comment: it would put the one-file exe in its place).
- Someone with only the one-file exe gets the folder build in the background at launch.
- No folder build possible: the one-file exe runs `-U` weekly (stamp `yt-dlp.updated`).

## Fetching a song into the cache (`yt::fetch`)

Returns `(path, Arc<Growth>)` as soon as `FIRST_BYTES` = 64 KiB are on disk (MP4 header + first moments), so playback starts while the download continues (see `GrowingFile` in [internals-audio.md](internals-audio.md)).

1. Already cached (`cached(t)`: `<cache>/<name>.{m4a,mp3,aac,ogg,opus,webm}` without `<name>.downloading`) → done Growth.
2. `cache_name(t)`: `yt-<safe id>` for YouTube, `sc-<fnv64 hex of url>` for SoundCloud (`fnv` = FNV-1a 64).
3. One fetch per song: `RUNNING` map by name; a second ask waits on the first (`first_bytes`, 40 s).
4. YouTube with a fresh pre-resolved address: `fetch_direct` (below). Otherwise yt-dlp:
   - YouTube: URL `https://music.youtube.com/watch?v=<id>`, format `SONG_FORMAT` = `140/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]` (YouTube's AAC as served, no re-encode), ext `m4a`.
   - SoundCloud: page URL, format `http_mp3_128/hls_mp3_128/bestaudio[ext=mp3]/bestaudio[acodec^=mp4a]/bestaudio`, ext `mp3`.
   - Args `--no-part --no-mtime --no-continue --force-overwrites --fixup never -o <file>`. A `<name>.downloading` marker exists while writing.
   - Waits 40 s at most for 64 KiB; on exit failure returns the last `ERROR` line of stderr (200 chars). Then a thread waits for the child: success → marker removed, `done`; failure → file and marker deleted, `failed`. Then `cache::request(Job::Trim)`.

### Addresses ahead (direct download)

- Comment: yt-dlp needs ~2 s to find an address; YouTube gives it for ~6 h. `resolve_ahead(tracks)` (called by the UI for the rows likely to be played) resolves at most 4 uncached ids, one at a time on a worker thread, with `yt-dlp -f SONG_FORMAT -g` at `BELOW_NORMAL_PRIORITY_CLASS`. A new wish replaces the waiting ones.
- `addr_from`: only `https://…/videoplayback` URLs; kept until `expire` − 15 min (`expire` missing: 3600 s); `clen` gives the size.
- `take_addr`: waits up to 6 s if that id is being resolved; an address is used once.
- `download_direct`: ranged GETs of `CHUNK` = 10 MiB (`206`, or `200` only from byte 0), each retried twice (400 ms), file created at the first bytes.
- Ownership of the file between the asking thread and the download thread is a one-time state: `WAITING` → `HANDED` (asker got 64 KiB; thread finishes the song) / `FAILED_EARLY` (asker cleans up and runs yt-dlp) / `ABANDONED` (no first bytes in 6 s; thread only stops). Before yt-dlp rewrites the file, the asker waits up to 20 s for the direct thread to release it.
- Any direct failure → `direct_failed`: addresses forgotten, direct way rests `DIRECT_REST` = 15 min (yt-dlp alone).
- Test switches: `PLUME_MUSIC_NO_AHEAD` (disable), `PLUME_MUSIC_DIRECT_BROKEN` (break the signature to test the fallback).

## Saving a song for good (`yt::download`)

- Waits for the cached copy (600 s max), destination `<folder>/<first artist> - <title>.<ext>` (`library::safe_name`), ` (2)`, ` (3)`… when taken.
- `format` setting `mp3`: FFmpeg `-vn -c:a libmp3lame -b:a 320k` (error "FFmpeg missing" without it). `m4a` with FFmpeg: remux `-c:a copy -movflags +faststart` (YouTube's fragmented MP4 to a plain M4A); without FFmpeg or on failure: plain copy.
- `write_tags` (lofty): title, artist, album, comment `plume:yt:<id>` (so a folder scan recognises the song), front cover JPEG when given. Tag errors are only printed.

## Listing a playlist through yt-dlp (`yt::list`)

`yt-dlp -J [--flat-playlist] -- <url>` (no `--flat-playlist` for SoundCloud: its flat listing has no titles). `list_entries`: SoundCloud entries become `sc:<page>` tracks with `url`; YouTube entries need a valid video id (`community::yt_id_ok`, drops channels/playlists), artist without ` - Topic`, cover `https://i.ytimg.com/vi/<id>/hqdefault.jpg`. A single song (no `entries`) gives itself.

## Captions and video info

- `video_info(id)`: `yt-dlp -J --skip-download` (language, caption list).
- `caption(id, code)`: the code must pass `lang_code_ok` (1–24 chars of letters, digits, `-`, `_`, not starting with `-`), else nothing is asked; `--skip-download --write-subs --no-write-auto-subs --sub-langs <code> --sub-format vtt` into `<data>\captions\cc-<id>.<code>.vtt`, read then deleted. Only captions people wrote, never automatic ones (those are read elsewhere for word timing: [internals-lyrics-timing.md](internals-lyrics-timing.md)).

## `zip.rs`

Minimal ZIP reader (stored and deflate via `miniz_oxide`), refuses `../` paths. `extract_only(data, dir, names)` for FFmpeg, `extract_all(data, dir)` for the yt-dlp folder build.
