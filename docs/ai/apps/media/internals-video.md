# media: video playback, frames, audio tracks, subtitles
Read this when you change how Plume Media plays a video, draws its frames, seeks, previews the seek bar, picks audio tracks, resumes, or shows subtitles.

Files: `apps/media/src/video.rs`, `apps/media/src/srt.rs`; UI side `apps/media/src/ui/mod.rs` (`open_video`, `video_event`, `toggle_play`, `seek_by`, `ask_preview`, `preview_thread`, `choose_audio`, `choose_subs`) and `ui/viewer.rs` (drawing).

## Playback (`video::Player`)

Media Foundation Media Engine in frame-server mode (`MFStartup` once, `video::startup`):
- `Player::open(path, on, volume, muted)`: `IMFMediaEngineClassFactory::CreateInstance` with `MF_MEDIA_ENGINE_CALLBACK` (a `Notify` implementing `IMFMediaEngineNotify`) and `MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT` = `DXGI_FORMAT_B8G8R8A8_UNORM`; mute and volume set before anything can be heard; `SetAutoPlay(false)`; `SetSource(path)`, or, for a path of 248 characters or more, the file opened by `MFCreateFile` in its raw form (`video::stream`, `files::long`) and `SetSourceFromByteStream`.
- Events from the engine's threads → `video::Ev` (`Loaded`, `Playing`, `Paused`, `Ended`, `Error(hresult)`, `Other`) posted to the UI thread with the video's generation `vgen` (events of a video already left are ignored).
- `Player::tick`: `OnVideoStreamTick`; a new presentation time → `TransferVideoFrame` into a WIC bitmap (`GUID_WICPixelFormat32bppPBGRA`, recreated when the size changes), black border; `fresh` set. `with_pixels` locks it and checks the lock holds `h` rows of `stride` before handing the bytes to the window, which makes a Direct2D bitmap. No child window, so controls and subtitles are drawn over the picture.
- `seek` uses `IMFMediaEngineEx::SetCurrentTimeEx` normal mode; `seek_fast` (while dragging the bar) approximate mode (nearest key frame); `set_rate` sets default and current rate; `Player` drop → `Shutdown`.

Window side:
- `Ev::Loaded`: picks the selected audio track, seeks to the remembered point if any (and earlier than duration − 10 s, toast "Resuming at m:ss"), applies the rate, plays.
- `Ev::Ended`: remembers the end (so the point is forgotten). Error: the code is kept in `Video::error` and the stage shows "This video can't be played."
- Pause, leaving the video (`leave_current`), and closing the window save the point (`Store::set_resume`, only for a loaded video without error).
- Speed menu 0.5, 0.75, 1 ("Normal"), 1.25, 1.5, 1.75, 2; `[`/`]` ∓0.25; clamped 0.5..2.
- Volume: settings `volume` (0..1, default 0.8) and `muted`; ↑/↓ ±0.05, wheel ±0.05 per notch; a volume above 0 unmutes. `settings::sound_allowed` is false in `test-hook` builds and with `PLUME_MEDIA_MUTE` (then volume 0, muted).
- Controls (`CONTROLS_H` 104) show while the mouse moved in the last 2.6 s, when paused or ended, with a menu open or while dragging.

## Single frames (`video::Frames`)

Source Reader (`MFCreateSourceReaderFromURL`, or `…FromByteStream` for a long path, video processing on) with only the first video stream, output `MFVideoFormat_RGB32`. `Frames::at(t, max)`: `SetCurrentPosition`, up to 12 reads (first samples after a seek can be empty), end of stream → None; the shown part of the frame from `MF_MT_MINIMUM_DISPLAY_APERTURE` or `MF_MT_GEOMETRIC_APERTURE`, frame sizes over `FRAME_MAX_PX` (2²⁶) refused, rows copied with bounds checks (`rows`, `IMF2DBuffer2::Lock2DSize` pitch, negative pitch for bottom-up), alpha forced to 255, scaled to `max`.

- `video::thumbnail(path, max)`: the frame at a tenth of the length (at most 30 s; 0 for videos of 2 s or less), else at 0; also the duration.
- Seek bar preview (`App::ask_preview`): times rounded to 1/150 of the video (≥ 1 s); one thread (`preview_thread`) keeps the file open and only does the newest request; 320 px frames. `leave_current` sends it `None`: it lets the file go.
- `video::duration(path)` from `MF_PD_DURATION`.

## Audio tracks (`video::audio_tracks`)

Every native audio stream (up to 64 streams scanned): label = stream name and language, or the language name (`language_name`: en, fr, de, es, it, pt, ja, ko, zh, ru, ar, nl, und in 2- or 3-letter codes, translated), or "Track N". `Player::choose_audio(index, all)`: `SetStreamSelection` on every audio stream, then `ApplyStreamSelections`. Listed on a pool thread when the video opens.

## Subtitles (`srt.rs`)

- `srt::find(video)`: `.srt` and `.vtt` files in the same folder whose name starts with "<stem>." (case-insensitive), except those that belong to another video whose stem starts with this one plus more ("Movie.part2.srt" is not for "Movie.mp4"); sorted.
- Found and read on a thread (`subtitles`); the window waits 150 ms at most (`soon`), and later ones come by themselves (`App::subtitles_found`).
- `srt::label(video, srt)`: what follows the stem ("fr", "" for "Movie.srt").
- First shown (`default_subs`): the one whose label's first part is the interface language, else the plain "<name>.srt", else the first. Shown only when the setting `subtitles` is on; choosing "Off" turns the setting off, choosing one turns it on.
- `srt::load`: UTF-16 with BOM (LE/BE), UTF-8, else Windows-1252 (`CP1252` table for 0x80..0x9F). `parse`: BOM removed, CR/LF normalised; a timing line "a --> b" starts a cue (a number line before it is dropped), a blank line ends it; `<…>` tags and `{…}` marks removed, WebVTT's `&lt;`, `&amp;`… decoded (its heading, notes and styles hold no timing line: skipped); empty cues and end ≤ start dropped; sorted. Times "h:m:s,ms" or "m:s.ms".
- `srt::at(cues, t)`: every cue on screen at `t`, joined by new lines (overlaps allowed). Drawn above the controls when they show.
- `Video::sub_delay` (`App::shift_subs`, G / H or the Subtitles menu, ±0.5 s, at most 60 s): for the film open, not kept.
- C cycles Off → first → … → Off (nothing happens for a video without subtitle files).
