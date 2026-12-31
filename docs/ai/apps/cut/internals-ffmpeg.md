# cut: FFmpeg install, probing, running
Read this when you change how Plume Cut finds, downloads, verifies or runs FFmpeg and ffprobe, or how a file is probed.

Files: `apps/cut/src/tools.rs`, `apps/cut/src/ffmpeg.rs`; shared helpers in `crates/plume-update` (`tools::command`, `tools::lock`, `tools::busy`, `tools::writing`, `sha256_hex`).

## Where FFmpeg lives

`tools::tools_dir()` = `PLUME_TOOLS_DIR`, else `%LOCALAPPDATA%\Plume\tools` (shared with Plume Convert, Web, Music). `tools::ffmpeg()` / `ffprobe()` = `ffmpeg.exe` / `ffprobe.exe` there; `tools::ready()` = both files exist. A file already there is used and never replaced (an older FFmpeg without the pin mark stays).

## Download (`tools::install` → `install_steps`)

1. Both exes present → done.
2. Cross-process lock `tools::lock(dir, "ffmpeg")` (Suite, Convert, Music, Web share the folder); check again after waiting.
3. `download(url)`: WinINet, preconfigured proxy, user agent `UA`, 30 s connect/send/receive timeouts, `INTERNET_FLAG_RELOAD | NO_CACHE_WRITE | NO_UI | NO_COOKIES`, redirects followed, HTTP 200 only, at most `MAX` = 400 MiB, length checked against Content-Length. Kept in memory.
4. SHA-256 compared with `FFMPEG_SHA256`; mismatch → `Fail::Check` with `BAD_DOWNLOAD` ("The downloaded file is not the expected one, so nothing was installed"); nothing written.
5. `extract_only(zip, dir, missing)`: own ZIP reader (EOCD → central directory), only the named files, flat; entries whose path is not all normal components are skipped; methods stored (0) and deflate (8) only; existing targets left alone; each written as `<name>.part` then renamed (a failed write removes the part).
6. Both extracted → `ffmpeg.pinned` (`FFMPEG_MARK`) written with the SHA-256.

Pinned source: `FFMPEG_URL` = FFmpeg 9.1 "essentials" build on its publisher's GitHub release; the four apps pin the same one (a test in Plume Convert compares them; how to move to a later version: `apps/convert/src/tools.rs`). Test builds (`test-hook`) may use `PLUME_TEST_FFMPEG_URL` + `PLUME_TEST_FFMPEG_SHA256` (both required).

Entry points: the Install FFmpeg button (`Hit::InstallTools` → `App::install_tools`, thread, progress 0..1 in `Tools::Installing`), import or export when missing, and `plume-cut.exe --install-tools [--check] [--hub]` (`tools::command` → `plume_update::tools::command` with one `Tool { name: "ffmpeg", mb: 120 }`). Exit codes (README): 0 there, 2 connection, 3 not the expected file, 4 disk, 10 missing (`--check`). `tools::coming()` = another program holds the fetch (`Tools::Coming`); the 250 ms tick re-checks `ready()` / `coming()` while not ready.

## Running

`ffmpeg::command(exe)`: `CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS` (`SPAWN_FLAGS`), stdin null. Media paths are always separate arguments after `-i`.

`ffmpeg::MEDIA` (`-format_whitelist` and the readers of films, sounds and pictures, by their names in `ffmpeg -demuxers`) goes before the `-i` of every file of the person, and to ffprobe: a file is read as a media or not at all. Playlists and lists of files (`hls`, `dash`, `concat`…) are not in it. Never on the app's own inputs (`list.txt`, `sound.pcm`, `lavfi`). A new kind of file to import: add its reader's name there and a sample to the test `only_media_are_read`.

`ffmpeg::run(args, dir, ctl, at)`: spawns in `dir`, stderr read on a thread, stdout parsed by `progress_line` (`out_time_us`/`out_time_ms`, a block ends at `progress=`), child kept in `Ctl` so `Ctl::cancel` kills it. Errors: `last_error` = the last non-empty stderr line, 240 chars max, else "FFmpeg stopped with an error". `CANCELLED` = "cancelled".

`Ctl`: `cancel` flag + child + `out` (the export file being written). `Ctl::abandon(wait)` (window closing): cancel, then delete `out`, retrying up to `wait` (3 s at close) while FFmpeg still holds it.

## Probing (`ffmpeg::probe`)

`ffprobe -v error -print_format json -show_format -show_streams <file>`; `parse_probe(json, picture)`:
- First video stream that is not an attached picture: width, height, fps (`avg_frame_rate`, else `r_frame_rate`, "a/b" parsed by `rate`); width and height swapped when the rotation (tag `rotate` or side data `rotation`) is ±90/270.
- First audio stream sets `has_audio`.
- Duration from format, else stream.
- Kind: `Image` if video and (extension is a picture per `ffmpeg::is_picture`, or no duration and no audio); else `Video`, else `Audio`; neither → "No picture or sound in this file". Unknown length (non-image) → "The length of this file is unknown". Images get duration 0 and no audio; one without a size is refused.
- Picture extensions: png jpg jpeg jpe jfif bmp tif tiff webp heic heif avif (no `-ss` when grabbing them).
- A picture is then looked at by Windows (`source::look`): still to be turned (`plume_ui::colour::turn`), in another colour space, or of a kind FFmpeg cannot repeat → decoded once into `Stills`, and its size is that of the PNG. An HDR film (transfer `smpte2084` or `arib-std-b67`) is remembered as such (`source::film`): the grabs, the filmstrip and the graph bring it to the ordinary range. So is an HD film (from 1280 wide or over 576 high) that does not say its colours (`source::Light`, `ffmpeg::light`): it is read as BT.709, as players do, where FFmpeg would take BT.601.

Probing runs on a thread, in the order the files were given (`App::import`); a dropped folder imports its files (not sub-folders), sorted by name. The same path twice is one media: imported again when it was missing or has changed (`Media::same_file`, or its length and date in `source.rs`), it takes the place of the old one under the same id (`App::replace_media`), if it is of the same kind.

Files given before FFmpeg is there wait in `App::waiting` and are imported by `App::tools_ready`, if their project is still open.
