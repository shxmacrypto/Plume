# web: internals of downloads and video/audio downloads

Read this when you change the download list and panel, "Save as", what happens to a tab that only triggered a download, or the yt-dlp/FFmpeg media downloader.

## Web downloads (`hook_tab` › `DownloadStarting`, `track_dl` in `src/main.rs`)

1. `ICoreWebView2_4::add_DownloadStarting`: `SetHandled(true)` (no Edge bubble). In the installer/test sandbox the file is redirected to `setup::sandbox_downloads()` with `setup::free_file` (name only, `name (2).ext`…).
2. Entry `{id (DL_ID), name, path, url, total, recv: 0, state: "run", t, tab}`.
3. With `dlAsk` (`DL_ASK`): a deferral is taken, the args are stored in thread-local `DL_WAIT`, `Ev::DlAsk(id)` → `App::dl_ask` opens the Save-as dialog from the loop (`tools07::save_dialog`, in `cfg.dlLastDir` or the default folder, filter by extension). OK → `SetResultFilePath`, remember the folder (not for private tabs), `track_dl`; Cancel → `SetCancel(true)` and `dl_tab_cleanup`. Then `Complete()` the deferral.
4. `track_dl`: sends the start entry (`Ev::Dl`), progress at most every 300 ms (`add_BytesReceivedChanged`), state `done` (final path, which Windows may have renamed) or `fail` (`add_StateChanged`); the operation is kept in thread-local `DLS` for cancelling (a list per id: see 6).
5. `Ev::Dl` in `on_event`: merges into `downloads` by id (an update for a removed id is ignored); a new entry from a private tab or window gets `priv: true`; on `done`/`fail` frees kept pages (`dl_keep`) and private finished entries when no private window is left; pushes `D(list)`; first time: `dl_tab_cleanup` then `dlStarted(name, id)` (the interface opens a bubble under the download button that closes by itself).
6. Connection cut: the engine asks for the file again by itself, up to five times, and announces each try as a new `DownloadStarting` with a new operation; the previous one goes silent (state still "in progress", `InterruptReason` set: `dl_cut`). `dl_resumed` recognises it by its address, so the same list entry and the same file go on, without a second "Save as". The previous operations are kept until the end: releasing one silences the new one. When all tries fail the last operation reports `fail`. `dl_give_up` (every minute) marks as failed a download that stays cut from one minute to the next.
7. Link that opens a new tab (`target=_blank`, `window.open`): the file is downloaded, but the operation given for it never reports anything (state in progress, 0 bytes, for good). `App::dl_watch` (`src/dlwatch.rs`) looks at the file every second until the operation speaks: size = progress; complete and no longer held by the engine, seen twice = `done`; gone, seen twice = `fail`. It opens the file alone only when it looks complete, so the engine never finds it taken. Such an entry gets `mute: true`: `Pause()` fails on its operation, so the interface shows no pause button. `Cancel()` fails too: the entry becomes `fail` and its hidden page closes, but the engine still writes the file to its end (no known way to stop it).

Keeping the page alive: a download stops being tracked if its page goes away. So a tab with `dl_running` is never put to sleep, unloaded, auto-closed or dropped on a space switch; closing it keeps its view hidden and muted in `dl_keep` (moved to the next window when its window closes) until the download ends.

`dl_tab_cleanup`: a tab opened by a link (`opener` ≠ 0) that shows no document of its own (no back history, same URL or empty title) and only produced a download is closed and its opener re-activated; not added to "closed tabs".

Quit/restart with running downloads asks first (`confirm_quit`, Yes/No, No by default).

Panel actions: `dl-cancel` (media job, or `Cancel()` on the operation; if the operation is gone the entry is marked `fail`), `dl-pause` (`Pause()`), `dl-go` (`dl_go`: `Resume()`; a paused entry has `paused: true`, `dlwatch` and `dl_give_up` leave it alone; the video jobs cannot pause), `dl-open` (`ShellExecuteW open`), `dl-show` (Plume FEx or Explorer `/select`), `dl-clear` (keeps running and other-window-kind entries), `dl-rm` (one finished line), `dl-retry` (goes on with the kept operation when the engine can resume it; else `guard::dl_can_retry`: a failed http(s) download that is not a media job; its address opens in a tab that `dl_tab_cleanup` closes when the download starts). Downloads are not saved across restarts.

## Video and audio (`src/media.rs`)

- The media button shows on known video sites (`VIDEO_SITES` in `ui/app.js`); the panel works for any http(s) page from the menu. Hovering the button starts the probe; recent probes are cached (8) in the interface.
- Tools in `%LOCALAPPDATA%\Plume\tools` (shared with Music, Convert, Cut; `plume_update::tools::lock` per tool so two apps do not download at once):
  - yt-dlp: `SHA2-256SUMS` of the latest release fetched first, then `yt-dlp.exe`; kept only if its SHA-256 matches; written via `.part`. Without the sums list nothing is installed (`YTDLP_UNCHECKED`).
  - FFmpeg: pinned `FFMPEG_URL` (gyan.dev essentials 9.1) and `FFMPEG_SHA256`, checked in memory, only the missing `ffmpeg.exe`/`ffprobe.exe` extracted; `ffmpeg.pinned` written when both came from the pinned archive.
  - `fetch`: WinINet, 30 s timeouts, no cache, no cookies, max `MAX` 400 MiB, rejects short downloads.
  - `self_update`: `yt-dlp -U` at most once a day (stamp `yt-dlp.updated`), after a probe.
- `probe(url)`: `yt-dlp --encoding utf-8 --no-playlist [--ffmpeg-location tools] -J --no-warnings -- <url>` → title, thumbnail, duration, uploader, site, formats (no mhtml), max height.
- `start(url, kind, fmt, h, title)`: new download id, entry `{media: true, name: "<title> (<KIND>)"}`, output `%USERPROFILE%\Downloads\%(title).120B [%(id)s].%(ext)s`, `--windows-filenames --no-mtime`, progress template `P|downloaded|total`, final path printed `F|path`. `format_args`: audio kinds `mp3 wav flac opus m4a aac ogg` (`-x --audio-format`, `ogg` → vorbis), `mp4` (prefers mp4+m4a, remux), `webm`, `mkv`, `mov`/`avi` (recode), else an exact format id `fmt+ba/fmt`. Height 0 = 4320.
- Each tool runs in a job object (kill on close): Cancel, or the end of Plume Web, also stops the processes it started. Errors: the last `ERROR` line of stderr.
