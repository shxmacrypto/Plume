# cut: the FFmpeg plan (export graph and playback graph)
Read this when you change how the edit becomes FFmpeg arguments and a filter graph: pictures, texts, transitions, sounds, ducking, encoders.

File: `apps/cut/src/render.rs`. Runner: `apps/cut/src/export.rs` (`prepare`, `run`), `apps/cut/src/ffmpeg.rs` (`run`).

## Shape of a run

`render::plan(project, w, h, target) -> Plan { args, graph, titles, duration }`. `Target::File { path, codec, hw }` (MP4 with sound), `Target::Part { path, codec, hw }` (pictures only, a part of a long export), `Target::Picture { path }` (one frame as a PNG: `export::picture`), `Target::Frames` (raw BGRA on stdout, preview), `Target::Sound` (s16le 48 kHz stereo on stdout, preview and long exports).

`export::prepare(plan, tag)` makes `%TEMP%\plume-cut\<tag>-<pid>-<seq>\`, writes `graph.txt` (`render::GRAPH`) and draws every text as `t<k>.png` (`title::Painter`, DirectWrite: the letters, emoji, line spacing and box of the preview). FFmpeg runs with that folder as its working directory and `-/filter_complex graph.txt` (the graph is read from the file): nothing in the graph needs escaping. All numbers go through `render::n` (6 decimals, trimmed, dot decimal).

## Inputs (`use_of`)

One input per visual clip (and per sound-only clip), never shared between clips. Missing media (`Media::missing`) or empty paths are skipped.
(`ffmpeg::MEDIA` goes before each `-i`: [internals-ffmpeg.md](internals-ffmpeg.md).)
- Image: `-framerate <fps> -i <path>`: read once, repeated by the graph (`still`: `loop=-1:size=1`, `trim=end_frame`).
- Video/audio: `-ss <s0> -t <need> -i <path>` where `s0` = `src_in` minus the crossfade handle before the clip (× speed), clamped ≥ 0; the part of the handle before the media's start is `missing` (filled by repeating the first frame); `need` = span × speed − missing + 0.5 s. When its sound is used, up to `LEAD` (0.2 s) more is read before `s0` and dropped by both chains (`trim`, `atrim`): begun in the middle, AAC, MP3 and Opus are nearly silent for some hundredths of a second (FFmpeg 9.1 gives that block, 9.0 threw it away), which was heard at each cut.
- The file read is `source::input(path)`: the PNG of `Stills` for a picture FFmpeg cannot read upright and in sRGB by itself, else the file.
A video clip's sound reuses its picture's input (`uses`), so one decode serves both.

## Pictures (bottom track first; hidden tracks skipped)

Base: `color=c=black:s=WxH:r=fps:d=total,format=rgba[base]`. Per picture clip k, chain on `[input:v]`:
`source::colours` (an HD film that does not say its colours is BT.709), `paced` (each picture at its time in the file ÷ speed, the first one held from 0), `tpad=start_duration=<missing>:start_mode=clone` (if any), `tpad=stop_mode=clone:stop_duration=2`, `trim=end_frame=<span frames>` (videos), `crop` (if any, from `crop_of`: each side ≤ 0.95, opposite sides scaled to sum ≤ 0.95), `scale=<w>:<h>:flags=bicubic` (from `place`), the tone mapping of an HDR film (`source::Hdr::filter`: linear light, BT.2020 → BT.709, `tonemap=hable`), `eq=brightness:contrast:saturation` (if `has_color`; clamps −1..1, 0..2, 0..3; `eq` knows no transparency, so that of a picture or of a film that has some (`source::clear`) goes beside it: `split`, `alphaextract`, `alphamerge`), `format=rgba`, `colorchannelmixer=aa=<opacity>` (if < 0.999), `rotate=<rad>:c=none:ow=rotw:oh=roth` (if any), `still` (pictures), `setpts=round(PTS+<at>/TB)` (`moved`), fades. A picture with a movement is scaled 1.25 times larger, repeated, then `perspective` shows a moving part of it (`motion_filter`, the same `Motion::path` as the preview). The fades:
- crossfade in: `fade=t=in:...:alpha=1`;
- dip: `fade=t=in` / `fade=t=out` on the main track (through black); on other tracks with `:alpha=1` (the picture fades out instead).

Then `overlay=x=<cx>-overlay_w/2:y=<cy>-overlay_h/2:eof_action=pass:enable='between(t,at-0.5/fps,end-0.5/fps)'`.

`render::place(clip, sw, sh, w, h)`: fit = min(w/sw, h/sh) × max(scale, 0.01); cropped size = full × (1 − l − r), (1 − t − b); centre = frame centre + (x·w, y·h).

## Texts

Each non-empty text clip is a picture input `t<k>.png`, repeated for its span, with `fade` filters for its animation and its transitions (`text_fades`; done `LATER` = 60 s later in its own chain because `fade` takes no time before 0), then `overlay` at the frame's middle + (x·w, y·h) + the motion. Motion: Slide moves ±`SLIDE` (0.08) of the width, Rise ±`RISE` (0.04) of the height over `anim_len`; `render::text_motion` is the same curve for the preview.

Fonts: `render::FONTS` = Segoe UI, Arial, Georgia, Impact, Consolas, Comic Sans MS, Times New Roman, Verdana, by their Windows names; what a font lacks (emoji, Arabic, Japanese…) comes from Windows' own fallback, as on screen.

## Sounds

Every non-text track that is not muted (hidden video tracks still give their sound); clips with `has_audio`, not images, volume > 0.001. Chain on `[input:a]`: `aformat=sample_rates=48000:channel_layouts=stereo`, `heard` (the sound at its time in the file, silence before it when it begins after the picture; a delay as small as a block of sound where a part begins is taken off, else each cut would be heard), `atempo` chain (`render::atempo`: factors kept within 0.5..2 by chaining), `atrim=end=<len − missing>`, `adelay=<ms>:all=1`, `volume=` (if ≠ 1, clamp 0..4), `afade` in/out from the clip's fades, then `afade` for each transition window (crossfade in, dip in, crossfade out, dip out).

Mix: voices (Audio + sound of video tracks) and music (Music tracks) each `amix=...:normalize=0:dropout_transition=0` (or `anull` for one). With `duck` and both present: `[voice]asplit=2[vk][vs]`, `[music][vs]sidechaincompress=threshold=0.02:ratio=8:attack=20:release=400[duck]`. Final: `anullsrc` silence of the full length + parts → `amix=...:duration=first`, `CEILING` (`alimiter` at full scale: loud sounds added together are turned down for a moment instead of being cut off flat; what is not too loud comes out sample for sample), 48 kHz stereo `[aout]`.

## Colours

The films made are BT.709, limited range, and say so (`BT709`, the last filter of the pictures), whatever was read: without it FFmpeg wrote the photos and texts as BT.601 with no tag, and players showed other colours. What is read must therefore be read right: tests `films_have_the_colours_of_their_photos_and_say_which`, `hdr_films_are_not_washed_out`.

## Command line

Common: `-hide_banner -nostdin -v error`; files add `-y -progress pipe:1 -nostats`. File output: `-map [vout] -map [aout]`, video encoder (`venc`), `-c:a aac -b:a 192k -ar 48000 -r <fps> -t <total> -movflags +faststart <path>`.

`venc(codec, hw)`:
| Encoder | Arguments |
|---|---|
| NVENC | `<codec>_nvenc -preset p5 -rc vbr -cq 21` (H.265: 24) `-b:v 0 -pix_fmt yuv420p` |
| Quick Sync | `<codec>_qsv -preset medium -global_quality 22` (25) `-pix_fmt nv12` |
| AMF | `<codec>_amf -quality balanced -rc cqp -qp_i 21 -qp_p 23 -qp_b 25 -pix_fmt nv12` |
| CPU H.264 | `libx264 -preset medium -crf 20 -pix_fmt yuv420p` |
| CPU H.265 | `libx265 -preset medium -crf 23 -x265-params log-level=error -pix_fmt yuv420p` |
H.265 adds `-tag:v hvc1`; H.264 adds `-profile:v high`.

Output size `out_size(aspect, short)`: the shorter side = 720 / 1080 / 2160, sides rounded to even.

## Playing from the playhead (`plan_play`)

Starts earlier when a transition, a sound fade in or a text's in-animation is under way at `from` (so it is not lost or restarted), plans `sub_range(start, end)` (`plan_range`), then inserts `-ss <skip>` before the output `-t` and shortens `-t`. Test `playing_from_a_frame_is_the_export_from_there` checks it matches the export. Playing stops at `play_to` when more than 48 clips would have begun; `App::advance_play` starts the next run from there.

## Export job (`export::run`)

1. Empty timeline → "The timeline is empty".
2. `reserve(dir, name, "mp4")`: name cleaned (`<>:"/\|?*` and control chars → `_`, trailing dots and spaces trimmed, empty → "Plume Cut"), then "Name.mp4", "Name (2).mp4"… taken by creating the file (`create_new`), up to 9999.
3. `Ctl.out` = that path (so a closing window can delete it, `Ctl::abandon`).
4. One part (`render::parts`): plan → `prepare` → `ffmpeg::run` (progress = `out_time_us` / total) → remove the run folder. Several: the pictures of each part (`plan_range`, `Target::Part`), their sounds as raw samples cut to the exact sample, then one last run that joins the pictures without encoding them again and encodes the whole sound once. If the hardware encoder fails (and not cancelled), it retries with the CPU, after a note "Graphics card encoder failed: using the processor". The PC stays awake (`plume_ui::awake::pc`).
5. Error or cancel: the output file is deleted. Success: size reported.
