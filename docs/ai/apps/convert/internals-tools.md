# apps/convert: getting FFmpeg (download, check, ZIP)

Read this when you change where FFmpeg comes from, how it is checked and extracted, or the `--install-tools` command.

Code: `src/tools.rs`, with shared pieces in `crates/plume-update/src/tools.rs` (lock, exit codes, `Fail`).

## Where

`tools::tools_dir()` = `PLUME_TOOLS_DIR`, else `%LOCALAPPDATA%\Plume\tools` (shared with Plume Web, Music and Cut). `ffmpeg.exe`, `ffprobe.exe`; `tools::ready()` = both are files. Whatever is already there is used, never replaced and never hash-checked again.

## Pinned source

- `FFMPEG_URL` = `https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip` (gyan.dev's 9.1 "essentials" build, a fixed-tag GitHub release asset).
- `FFMPEG_SHA256` = `b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`.
- `FFMPEG_MARK` = `ffmpeg.pinned`: written in the tools folder (holding the SHA-256) only when both programs came from this pinned archive. An FFmpeg without the mark came from an older Plume (unpinned download) and is still used.
- How to move to a new version: the comment above `FFMPEG_URL` in `src/tools.rs` gives the steps (release build on gyan.dev, its `.sha256`, compare with the GitHub asset digest). The test `every_app_pins_the_same_ffmpeg` requires the same three constants in `apps/cut/src/tools.rs`, `apps/music/src/yt.rs` and `apps/web/src/media.rs`.
- Test builds only (`test-hook`): `PLUME_TEST_FFMPEG_URL` + `PLUME_TEST_FFMPEG_SHA256` (both) replace the pinned pair (`source`).

## Steps (`install_steps`)

1. Already ready → done.
2. `plume_update::tools::lock(dir, "ffmpeg")`: one program at a time (a lock in the folder, freed by Windows on crash). Ready again after waiting → done.
3. `download`: WinINet (`InternetOpenW` with user agent `UA` = `"Mozilla/5.0 (Windows NT 10.0; Win64; x64) PlumeConvert"`, system proxy, connect/send/receive timeouts 30 s, flags reload, no cache write, no UI, no cookies; redirects followed). HTTP status must be 200. Body kept in memory, at most `MAX` = 400 MiB (`"download too large"`); shorter than `Content-Length` → `"download cut short"`. Progress 0..1 when the length is known.
4. SHA-256 of the bytes (`plume_update::sha256_hex`) must equal the pin, else `Fail::Check(BAD_DOWNLOAD)` ("The downloaded file is not the expected one, so nothing was installed"): nothing was written.
5. `tools::writing()` guard; create the folder; `extract_only` the missing ones of `ffmpeg.exe` / `ffprobe.exe`.
6. Both present → write the mark if both came from this archive. Else `"ffmpeg.exe not found in the archive"`.

## ZIP reader (`extract_only`)

Minimal: finds the end-of-central-directory record, walks the central directory, takes only entries whose file name (any folder) is one of the wanted names. Entries with a non-normal path component (`..`, root, prefix) or ending in `/` are skipped. Methods: stored (0) and deflate (8, `miniz_oxide::inflate::decompress_to_vec`); others → error. A target that exists is left alone. Each file is written to `<name>.part` and renamed; on error the `.part` is removed. Files are written flat into the folder. No ZIP64.

## When it runs

- From the window: `App::pump` when a job needs FFmpeg and it is missing (then the queue continues), or "Download now" in settings (`Hit::Action("install")`). Progress shown in the bottom bar and the settings row.
- `plume-convert.exe --install-tools [--check] [--hub]` (no window; checked first in `main`): `plume_update::tools::command` with one tool `{ name: "ffmpeg", mb: 120 }`. Prints `missing`/`have`/`wait` lines; exit codes from that crate: `EXIT_DONE` 0, `EXIT_OTHER` 1, `EXIT_NET` 2, `EXIT_CHECK` 3 (not the expected file), `EXIT_DISK` 4, `EXIT_STOPPED` 5, `EXIT_MISSING` 10 (with `--check`). `--hub`: stops when stdin closes (run by Plume Suite right after installing the app).

## Messages

`Fail::into_message` gives the text; the window translates known ones (`paint::tr_dyn`, `i18n::tr_known`) and shows `"FFmpeg could not be downloaded: <reason>"`.
