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
| FFmpeg | `FFMPEG_URL` (gyan.dev 9.1 essentials, pinned) | `FFMPEG_SHA256`, checked in memory before writing. Only missing `ffmpeg.exe`/`ffprobe.exe` are extracted (`zip::extract_only`); `ffmpeg.pinned` written when both came from the pinned archive. An older FFmpeg already there is used until the pinned one has replaced it (`renew_ffmpeg`, below). Same pin in Convert, Cut, Web (a test in Convert compares them). |
| QuickJS-NG (`qjs.exe`, 2 MB, MIT) | `plume_update::tools::QUICKJS` (GitHub release, pinned) | SHA-256 pinned with it; run once before it is put in place; `quickjs.pinned`. Only yt-dlp uses it (`Way::Script`). Fetched after yt-dlp and at launch, on a thread; missing or refused: nothing else changes, nothing is shown. |

- No SUMS available or mismatch → nothing installed, message `YTDLP_UNCHECKED`; FFmpeg mismatch → `BAD_DOWNLOAD`. Both are translated.
- Locks: `plume_update::tools::lock(dir, "yt-dlp" | "ffmpeg")` (one program at a time across apps), plus a process-local mutex in `install_folder`. `tools::writing()` guard while writing.
- `--install-tools [--check] [--hub]` (`yt::command`, run by Plume Suite after installing the app, no window): tools `yt-dlp` (25 MB) and `ffmpeg` (120 MB); lines and exit codes are defined by `plume_update::tools`.
- `install(with_ffmpeg)`: used by the window's install buttons (blocking, on a thread).
- Tests: `PLUME_MUSIC_YTDLP_URL` (local server; a `.zip` URL is used for the folder build), `PLUME_TEST_FFMPEG_URL` + `PLUME_TEST_FFMPEG_SHA256`, `PLUME_TEST_QUICKJS_URL` + `PLUME_TEST_QUICKJS_SHA256` (test-hook builds only). Test builds never reach GitHub (`ytdlp_zip_url` returns `None` unless a zip URL is given).

### Weekly update (`update_tools_weekly`, at launch)

- Folder build: replaced from the latest release at most once per 7 days (stamp `yt-dlp_win.updated`, content = unix time); skipped when the release SUMS equals `plume.sha256`. A failed attempt writes `yt-dlp_win.tried` and is not retried for 24 h. yt-dlp's own `-U` is not used for the folder build (comment: it would put the one-file exe in its place).
- Someone with only the one-file exe gets the folder build in the background at launch.
- No folder build possible: the one-file exe runs `-U` weekly (stamp `yt-dlp.updated`).
- Sooner when YouTube refuses every way: `renew_ytdlp` looks at the release at once, at most once in 6 h (stamp `yt-dlp_win.asked`).
- At launch too, on another thread: `renew_quickjs`, then `renew_ffmpeg` (only where an FFmpeg is already there). Both go through `plume_update::tools::renew`: see [internals-tools.md](../../crates/plume-update/internals-tools.md).

## Fetching a song into the cache (`yt::fetch`)

Returns `(path, Arc<Growth>)` as soon as `FIRST_BYTES` = 64 KiB are on disk (MP4 header + first moments), so playback starts while the download continues (see `GrowingFile` in [internals-audio.md](internals-audio.md)).

1. Already cached (`cached(t)`: `<cache>/<name>.{m4a,mp3,aac,ogg,opus,webm}` without `<name>.downloading`) → done Growth.
2. `cache_name(t)`: `yt-<safe id>` for YouTube, `sc-<fnv64 hex of url>` for SoundCloud (`fnv` = FNV-1a 64).
3. One fetch per song: `RUNNING` map by name; a second ask waits on the first (`first_bytes`, 240 s: the first always ends, well or not).
4. YouTube: asked directly (`fetch_direct`, below), usually 0.1 to 0.3 s to the address. When that fails, yt-dlp by one way after the other (`by_ytdlp`, below); SoundCloud: one run of yt-dlp. Each run is started by `first_run`:
   - YouTube: URL `https://music.youtube.com/watch?v=<id>`, format `SONG_FORMAT` = `140/bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]` (YouTube's AAC as served, no re-encode), ext `m4a`.
   - SoundCloud: page URL, format `http_mp3_128/hls_mp3_128/bestaudio[ext=mp3]/bestaudio[acodec^=mp4a]/bestaudio`, ext `mp3`.
   - Args `--no-part --no-mtime --no-continue --force-overwrites --fixup never -o <file>`. A `<name>.downloading` marker exists while writing.
   - Waits `Way::patience` for 64 KiB (40 s, 100 s for the script's way); on exit failure returns the last `ERROR` line of stderr (200 chars, `error_line`). Then a thread reads the child's words to the end and waits for it: success → marker removed, `done`; failure → file and marker deleted, `failed` (and when YouTube cut a plain way there, the script's way is the next one tried). Then `cache::request(Job::Trim)`.

### The ways of yt-dlp (`by_ytdlp`, `through`)

`Way::Known` (the visitor songs are served to) → `Own` (one yt-dlp draws) → `V4` (`--force-ipv4`) → `Script` (as a television: QuickJS runs YouTube's own script, `--js-runtimes quickjs:<path>`, `player_client=default,-visionos`) → a newer yt-dlp (`renew_ytdlp`), then once more.

- The next plain way is tried only on a refusal (`refusal`: 403, "not a bot"). Any other failure goes to the script's way, unless it is the song (`about_the_song`), this PC (`about_this_pc`: disk, too slow) or the network (`youtube_answers`).
- Why the script's way is not the usual one: 14 to 19 s a song against 2.7 s (measured on 2026-12-28; 11 to 14 s of it is the script, run again for each song). Why it is there: the direct way and yt-dlp's plain ways all ask as one same player. That player refused, only the script's way plays: the first song after about 15 s, the next ones ahead of time as usual.
- `WORKED` remembers for 1 h which kind gave the last file; a run asked before the last lesson does not change it (`known_since`: the next song's first moments come even by a way that was just cut); the script's way goes first when it did, or while the direct way rests because every new visitor was refused (`direct::refuses_all`).
- What is said: `ADULTS`, `ELSEWHERE`, `GONE` (the song: the next one plays) or `REFUSED` (every way: `song_failed` stops there instead of going through the whole queue; Play asks again). "Unavailable" is believed only from a way that gives other songs: a player YouTube withdraws is told so of every video.
- An age-limited song is given by no way, with or without the script. A children's song is refused directly, given by yt-dlp's plain way.
- `to_file` (a clip's picture, a sound to compare) takes the same ways.

### YouTube asked directly (`direct.rs`)

- A write the disk refuses ends the download (tried again, the same bytes would follow the half-written ones).

- `direct::find(id, Want::Sound | Want::Picture(lines))` asks `/youtubei/v1/player` as the `VISION` client (the one that gets plain addresses, no script to run) and returns `Sound { url, len, made, visitor }`: AAC 140 first (never a dubbed or flattened track), or H.264 at the height closest below.
- **The visitor decides, not the song nor the age of the address.** Measured on 2026-12-23 (16 visitors, 4 songs each): with some of the anonymous ids YouTube hands out every song is served, with the others every song is refused (403) after its first megabyte. yt-dlp draws a new one at each run: 5 runs out of 16 were refused. So `serves` asks one byte behind `BEHIND` (1.2 MB); a refused visitor is dropped (`refused`), at most `TRIES` = 6 are tried; a good one is `proven`, kept `KEEP` = 5 h in `visitor.json`, and given to yt-dlp too (`cmd_youtube`, `--extractor-args youtube:visitor_data=…`).
- No answer from the sound's server (`serves` = None) is not a refusal: the download starts and tells.
- `Fail::Song` (this song cannot be had this way) or `Fail::Way` (the way does not work now). Every visitor refused: rests `REST` = 10 min; but when one of them had been served other songs, it is this song that is refused (`Fail::Song`), and that visitor is kept.
- `loudness(id)`: the `QUEST` client says `loudnessDb` (its addresses are refused, only that number is used). It asks as a visitor of its own (`ear`), never the one songs are served to; that one refused: no question for `DEAF` = 10 min, songs are measured (`loud::measure`). See [internals-playback-queue.md](internals-playback-queue.md).
- `captions(id)` and `search(q)`: caption tracks and videos, without yt-dlp.
- `yt::can_ask()` / `can_fetch(t)`: what the window asks before it shows the tools dialog (yt-dlp, or the direct way for a YouTube song). `NO_YTDLP` is the error that opens the dialog later.
- `yt::to_file(id, want, file)`: a whole file (a clip's picture, a sound to compare), direct then yt-dlp.
- Test server: `PLUME_MUSIC_YOUTUBE`. With the test port and no such server, the direct way is closed: no test reaches YouTube by accident.

### Addresses ahead (direct download)

- YouTube gives an address for ~6 h. `resolve_ahead(tracks)` (called by the UI for the rows likely to be played) resolves at most 4 uncached ids, one at a time on a worker thread, directly, else with `yt-dlp -f SONG_FORMAT -g` at `BELOW_NORMAL_PRIORITY_CLASS` (about 2 s). A new wish replaces the waiting ones.
- `addr_from`: only `https://…/videoplayback` URLs; kept until `expire` − 15 min (`expire` missing: 3600 s); `clen` gives the size.
- `take_addr`: the address found ahead (waits up to 6 s if that id is being resolved; used once), else `direct::find` now.
- `download_direct`: ranged GETs of `CHUNK` = 10 MiB (`206`, or `200` only from byte 0), file created at the first bytes. A request the network fails is tried again (2 times before the first bytes, 7 after, 0.4 to 8 s apart). A refusal (403, 404, 410) asks `another` address as another visitor, at most `ADDRESSES` = 3, and goes on **at the same byte** only when it is the very same file (`same_file`: length and `lastModified`).
- `fetch_now` (Play pressed) marks the song as awaited: the other downloads pause (`after_you`, `MANNERS` = 8 s at most in all for each song awaited) until its first bytes are there. On a slow line, songs skipped a moment ago held it back.
- Ownership of the file between the asking thread and the download thread is a one-time state: `WAITING` → `HANDED` (asker got 64 KiB; thread finishes the song) / `FAILED_EARLY` (asker cleans up and runs yt-dlp) / `ABANDONED` (no byte in 8 s, or no 64 KiB in 40 s; thread only stops). Before yt-dlp rewrites the file, the asker waits up to 20 s for the direct thread to release it.
- A direct failure → `direct_failed`: addresses forgotten; after `DIRECT_FAILURES` = 2 in a row the direct way rests `DIRECT_REST` = 10 min (yt-dlp alone). Not counted when YouTube does not answer at all (`youtube_answers`): a network that was away says nothing of the way.
- Test switches: `PLUME_MUSIC_NO_AHEAD` (disable), `PLUME_MUSIC_DIRECT_BROKEN` (break the signature to test the fallback).

## Saving a song for good (`yt::download`)

- Waits for the cached copy (600 s max), destination `<folder>/<first artist> - <title>.<ext>` (`library::safe_name`), ` (2)`, ` (3)`… when taken.
- `format` setting `mp3`: FFmpeg `-vn -c:a libmp3lame -b:a 320k` (error "FFmpeg missing" without it). `m4a` with FFmpeg: remux `-c:a copy -movflags +faststart` (YouTube's fragmented MP4 to a plain M4A); without FFmpeg or on failure: plain copy.
- `write_tags` (lofty): title, artist, album, comment `plume:yt:<id>` (so a folder scan recognises the song), front cover JPEG when given. Tag errors are only printed.

## Listing a playlist through yt-dlp (`yt::list`)

`yt-dlp -J [--flat-playlist] -- <url>` (no `--flat-playlist` for SoundCloud: its flat listing has no titles). `list_entries`: SoundCloud entries become `sc:<page>` tracks with `url`; YouTube entries need a valid video id (`community::yt_id_ok`, drops channels/playlists), artist without ` - Topic`, cover `https://i.ytimg.com/vi/<id>/hqdefault.jpg`. A single song (no `entries`) gives itself.

## Captions and video info

- Asked directly first (`direct::captions`), yt-dlp when that way does not answer.
- `video_info(id)`: `yt-dlp -J --skip-download` (language, caption list).
- `caption(id, code)`: the code must pass `lang_code_ok` (1–24 chars of letters, digits, `-`, `_`, not starting with `-`), else nothing is asked; `--skip-download --write-subs --no-write-auto-subs --sub-langs <code> --sub-format vtt` into `<data>\captions\cc-<id>.<code>.vtt`, read then deleted. Only captions people wrote, never automatic ones (those are read elsewhere for word timing: [internals-lyrics-timing.md](internals-lyrics-timing.md)).

## `zip.rs`

Minimal ZIP reader (stored and deflate via `miniz_oxide`), refuses `../` paths. `extract_only(data, dir, names)` for FFmpeg, `extract_all(data, dir)` for the yt-dlp folder build.
