# cut: preview, playback, sound, thumbnails
Read this when you change what the preview shows while paused, scrubbing or playing, the frame cache, the sound output, or the bin's thumbnails and waveforms.

Files: `apps/cut/src/preview.rs`, `apps/cut/src/ffmpeg.rs` (`grab`, `filmstrip`, `waveform`), UI side `apps/cut/src/ui/panels.rs` (`paint_preview`, `compose`, `advance_play`), `ui/mod.rs` (`play`, `asset_workers`, `request_frames`).

Why FFmpeg and not Media Foundation (module comment): it reads every file the export can (MKV, VP9, AV1, HEVC without Windows' paid extension), with the same filters, outside the window's process (a broken file cannot crash the editor), with plain pipes.

## Paused or scrubbing: frames composed by the window

`App::compose(c, frame_rect)`:
1. `Project::layers(playhead)` gives clips bottom first with `src`, `alpha`, `black`.
2. Text clips are drawn by Direct2D (`draw_text_layer`, `draw::video_text`) with the same motion and opacity as the export (`render::text_motion`). Where each was drawn is kept in `App::text_boxes` for the clicks.
3. Picture clips: frame size `fit_box(media w, h, max_px)` (even sides, never enlarged); key `preview::Key { media, ms, w, h }` with ms = source time rounded to the media frame; from `Cache`, else asked for, and meanwhile `Cache::last` of that media (same size) stands in.
4. Colour: `preview::adjust` (same formula idea as FFmpeg `eq`: `(v − 0.5) × contrast + 0.5 + brightness`, saturation around Rec.601 luma) on a copy. FFmpeg gives whole colours beside the opacity: `Frame::multiply` puts them as Direct2D draws them, after `adjust` (strips and covers are multiplied when made).
5. Placement `render::place`, crop as a source rectangle, opacity × transition alpha; on the main track a dip draws black over the picture, on other tracks it fades the picture.
6. `max_px` = preview frame long side × DPI rounded up to 64, clamped 256..960.

`Grabber` (two worker threads): `want(list)` replaces everything still waiting (newest request wins, scrubbing never queues). Each request runs `ffmpeg::grab(path, secs, w, h)`: `-ss <secs>` (not for pictures) `-i <path> -frames:v 1 -an -vf scale=w:h:flags=bilinear -f rawvideo -pix_fmt bgra pipe:1`. Result back on the UI thread through `Sender`; kept only if still `pending`.

`Cache`: frames by `Key`, about 50,000,000 bytes, oldest dropped first; `pending`; `last` per media, while the cache holds it; `failed` keys never asked again until `clear` (cleared at 10,000 entries). Cleared on a new project and when the project's aspect changes.

## Playing (`preview::Player`)

`Player::start(project, from, w, h, muted)`:
- Size `App::play_size`: long side = `max_px` clamped 256..640 (so the shorter side is at most 360 for 16:9), even sides.
- Video: `render::plan_play(.., Target::Frames)`, run folder from `export::prepare(.., "play")`, FFmpeg spawned hidden at low priority; a thread reads whole BGRA frames into a `sync_channel(6)`.
- Sound (unless `PLUME_CUT_MUTE`): a second run with `Target::Sound` at 16 × 16 (pictures unused) in a "sound" folder, played by `wave::play` (waveOut, 6 buffers of 50 ms (`CHUNK`), 48 kHz stereo 16-bit).
- Clock: bytes played by waveOut (`waveOutGetPosition`) / (48,000 × 4) once it has started; without sound, wall time. `Player::tick` takes the frames due and returns the timeline frame shown and whether the end is reached.
- `Player::stop`: kills both FFmpeg (so nothing waits for a disk that does not answer), stops the sound thread (`waveOutReset`), deletes its run folders. Any project change while playing stops playback and keeps the playhead (`App::changed`).

Shuttle J/K/L (`App::shuttle_key`): L starts normal play; pressing again or J moves the playhead at a speed (fps × direction, doubled per press up to 8 × fps) without decoding (the window composes frames as when scrubbing); K stops.

## Thumbnails, filmstrips, waveforms (`App::asset_workers`, two workers per window)

- `assets::Assets::ask` queues a file and cancels earlier work for that media ID. Both workers check the source before drawing. The queue gives these short checks priority. Changing projects clears the queue and cancels the running jobs.
- `ffmpeg::filmstrip(path, duration, picture, count, (96, 54), ctl)`: one FFmpeg run, `fps=1/<duration/count>` (pictures: 1 frame), scale to cover and crop to 96 × 54, 24 frames for videos. The thumbnail is the frame at one third.
- `ffmpeg::waveform(path, 20, ctl)`: mono 4 kHz s16le, peaks per 1/20 s (`peaks`).
- A media drawn again: `App::redrawn` makes the timeline forget its old small pictures.
- Results are ignored if the project changed (`App::generation`). Those of a media an undo took away are kept: a redo asks for nothing.
- Timeline: `timeline::wave_band` draws the waveform over the whole clip on sound tracks, as a strip under the filmstrip on picture tracks.

## Hardware encoder detection

`ffmpeg::detect_hw`: tries the H.264 encoder of each family (`Hw::Nvenc`, `Hw::Qsv`, `Hw::Amf`, names `h264_<suffix>`) on a 0.5 s black `lavfi` clip to `-f null`; the first that works wins. Cached once per run (`hw_cached`, `OnceLock`); started on a thread when the Export dialog opens (`App::check_hw`).
