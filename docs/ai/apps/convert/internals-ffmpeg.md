# apps/convert: FFmpeg command lines of every preset

Read this when you change what FFmpeg is asked to do: the exact arguments of each preset, output extensions, hardware encoders, the size-target math, probing or progress parsing.

All in `src/ffmpeg.rs`. `ffmpeg::plan(preset, opts, ctx) -> Vec<Pass>` builds the runs; `Pass { args, weight, span }` (weights add up to 1; `span` = seconds of media the pass goes through, for the percentage). `Ctx { input, output, info, hw, keep_meta, passlog, squeeze }`.

## Process

`ffmpeg::command(exe)`: `creation_flags(SPAWN_FLAGS)` with `SPAWN_FLAGS = 0x0800_0000 | 0x0000_4000` (CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS), stdin null. Arguments are passed as a vector (no shell, no quoting issue).

## Probe (`ffmpeg::probe`, `ffmpeg::parse_probe`)

`ffprobe -format_whitelist <FORMATS> -v error -print_format json -show_format -show_streams <file>`. Non-zero exit → last stderr line, or `"Not a video or audio file"` (also for a kind that is not in the list, like a playlist). Parsed into `Info { duration, width, height, fps, has_video, has_audio, vcodec, acodec, size }`:
- first video stream that is not `disposition.attached_pic == 1` (a cover in a song is not a video); `fps` from `avg_frame_rate`, else `r_frame_rate` (`"30000/1001"` form);
- rotation from `tags.rotate` or any `side_data_list[].rotation`; ±90 or ±270 swaps width and height (sizes "as shown");
- first audio stream; duration from the format, else from the streams.
- Neither video nor audio → `"No picture or sound found in this file"`.

## Common head (`head`)

`-hide_banner -nostdin -y -v error -progress pipe:1 -nostats -format_whitelist <FORMATS> -i <input>` (`MEDIA`: the names of FFmpeg's readers of films, sounds and pictures). Metadata (`meta`): kept → `-map_metadata 0`, and `-metadata location=…` for the place an iPhone writes under its own name (`Info.place`), which FFmpeg does not give back to MP4 and MOV; stripped → `-map_metadata -1 -map_chapters -1`. `maps`: `-map 0:v:0` (if video) and `-map 0:a:0?` (if audio). Scaling (`scale_filter`) only when the size changes: `scale=W:H`, or when the pixels of the film are not square (`Info.stretched`, a DVD or a DV tape): `scale=W:H,setsar=1`. `Info.width` is the width as shown.

Sizes: `fit_short(w, h, max)` caps the shorter side ("1080p" for portrait and landscape), sides rounded to even numbers (≥ 2), and makes odd sizes even even when not scaling. `fit_long(w, h, max)` caps the longer side, any parity (pictures, GIF).

## Encoders (`venc`, `aenc`)

| Codec | Hardware (`Hw`) | Software |
|---|---|---|
| `h264` | h264_nvenc, h264_qsv, h264_amf | `libx264 -preset medium -crf N` (or `-b:v Kk`), `-pix_fmt yuv420p` |
| `hevc` | hevc_nvenc/qsv/amf, plus `-tag:v hvc1` in mp4/mov/m4v | `libx265 -preset medium -x265-params log-level=error -crf N`, `yuv420p`, `-tag:v hvc1` in mp4-like |
| `av1` | av1_nvenc/qsv/amf | `libaom-av1 -cpu-used 6 -row-mt 1 -crf N+10 (≤63) -b:v 0` |
| `vp9` | never | `libvpx-vp9 -deadline good -cpu-used 4 -row-mt 1 -crf N+10 (≤63) -b:v 0` |
| `copy` | – | `-c:v copy` |

Hardware quality for constant-quality runs: NVENC `-preset p5 -rc vbr -cq N -b:v 0`; QSV `-preset medium -global_quality N`; AMF `-quality balanced -rc cqp -qp_i N -qp_p N -qp_b N`; bitrate runs `-b:v Kk`. Pixel format `yuv420p` (NVENC) or `nv12` (QSV, AMF).

Audio (`aenc`): `none` → `-an`; `copy`; `mp3` → `libmp3lame -b:a`; `opus` → `-af aformat=channel_layouts=…` (libopus refuses 5.1 with side channels, that of most films) and `libopus`, never with `-ar` (it refuses 44.1 kHz and goes to 48 by itself); `vorbis` → `libvorbis`; `flac`; `pcm` → `pcm_s16le`; default `aac -b:a`. `-ar R` when a sample rate is set. `audio_for_mp4`: copy when the source is aac/mp3/alac/ac3, else AAC.

## Presets

| Preset | Output ext (`out_ext`) | Arguments after the head |
|---|---|---|
| `Phone` | mp4 | maps; `-vf scale` to shorter side ≤ 1080 (+`fps=60` when source > 60.5 fps); h264 CRF 23 (25 on hardware); `-profile:v high`; AAC 160k if audio; meta; `-movflags +faststart` |
| `Smaller` | mp4 | as Phone with CRF 28 (30 on hardware), AAC 128k, no profile; in software and with NVENC, `-maxrate` and `-bufsize` from `lighter`: at most 75 % of what the file weighs a second, sound included (128, 96 or 48k), so that a film already light does not come out heavier |
| `Discord` | mp4 | two passes, software x264 only (exact bitrate). Pass 1 (weight 0.4): `-map 0:v:0 [-vf …] libx264 -b:v Vk -pass 1 -passlogfile <log> -an -f null NUL`. Pass 2 (0.6): maps, same filters, `-b:v Vk -pass 2 -passlogfile <log>`, AAC `Ak`, meta, faststart. The bitrate is at most the one the film has (twice for a codec newer than H.264): filling the size would only make it heavier. Filters: scale to `Budget.short`; `fps=30` when source > 30.5 fps and video < 2500 kbps |
| `Audio` | mp3, m4a, wav, flac, ogg (else mp3) | `-map 0:a:0`, the cover (`ffmpeg::cover`: `-map 0:<its stream> -c:v copy -disposition:v:0 attached_pic`) for mp3, m4a and flac when metadata is kept, then mp3: `libmp3lame -q:a 2 -id3v2_version 3`; m4a: AAC 192k; wav: `pcm_s16le`; flac; ogg: `libvorbis -q:a 5`; meta. No audio → `"This file has no sound"` |
| `Gif` (video) | gif | two passes of 0.5. Pass 1: `fps=F,scale=W:H:flags=lanczos,split[a][b];[a]palettegen=max_colors=256:stats_mode=diff[p]`, `[p]` to a PNG in `%TEMP%` (`ffmpeg::palette`), `[b]` to nowhere with `-stats_enc_pre:v pipe:1` (the only way to get a progress before the palette is there). Pass 2: the same small pictures and that PNG in `paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle`, `-loop 0 -f gif`. HDR: even sides, the tone mapping after the scale; F = `gif_fps` clamped 1..50; longer side `gif_width` (≥ 16) |
| `Frames` | a folder | `-map 0:v:0 [-vf fps=fps=1/N:eof_action=pass] -fps_mode vfr [-q:v 2 for jpeg] <folder>\frame_%05d.png` (or `.jpg`); `N` = `frames_every` (0 = every frame); `scale_filter` when the pixels are not square, or to even sides for an HDR film; `pass` keeps the last picture due, and the first of a film shorter than N |
| `Trim` | fast: source ext if FFmpeg writes it, else mkv, mka for a sound (`copy_ext`); exact audio-only: same ext if mp3/m4a/wav/flac/ogg/opus else m4a; exact video: same ext if mp4/mov/m4v/mkv/webm else mp4 | `-ss START` inserted before `-i` (fast seek, exact when re-encoding); `-t LEN` when an end is set; maps; fast: `-c copy -avoid_negative_ts make_zero`; audio only: codec by extension (`audio_codec_for_ext`) 192k; webm: vp9 CRF 20 + opus 160k (`scale_filter` for an HDR film only); else `scale_filter` to even sides, h264 CRF 18 (hardware allowed) + AAC 192k; meta; faststart for mp4-like. Errors: start after the end of the file, end not after start; a FLAC file is always made again (lossless): a copy keeps the old length written at its start |
| `Mute` | source ext, else mkv (`copy_ext`) | `-map 0:v:0 -c:v copy -an`, meta |
| `Rotate` | mkv/mov kept, else mp4 | maps; `scale_filter` to even sides, then `-vf transpose=1` (90), `hflip,vflip` (180), `transpose=2` (270); h264 CRF 18 (hardware allowed); audio copied in mkv, `audio_for_mp4` 192k otherwise; meta; faststart for mp4-like |
| `Custom` | `container` mp4/mkv/webm/mov (else mp4) | maps; if video and not copy: scale to `height` (shorter side), `fps=N` when set and different; `Q::Kbps(vbitrate)` if > 0 else `Q::Crf(crf clamped 0..51)`; `venc(vcodec)`; video copy otherwise (H.265 in mp4 or mov with `-tag:v hvc1`, the only name Apple's players read); audio `aenc(acodec, max(abitrate, 32), sample_rate)`; meta; faststart for mp4-like. Refused, a copied stream counting as what it is: webm without vp8/vp9/av1 (`"WebM needs VP9 or AV1"`), webm audio not opus/vorbis/none (`"WebM needs Opus sound"`), mov with vp9 or av1 (`"MOV cannot hold VP9 or AV1"`), with opus or flac (`"MOV cannot hold Opus sound"`, `"MOV cannot hold FLAC sound"`) |
| `Images` | webp, jpg, png, bmp, tif, ico | not FFmpeg (WIC), see [internals-images.md](internals-images.md) |

HDR films (`Info.hdr`, transfer `smpte2084` or `arib-std-b67`): every preset that encodes the picture adds the tone mapping of `Hdr::filter` after its scale; copies keep the film as it is.

Presets needing video (`need_video`) fail with `"This needs a video"`: Phone, Smaller, Discord, Gif, Frames, Mute, Rotate.

`numbered(dir, name)`: a `%` in the folder path is doubled so FFmpeg does not read it as a placeholder (test `percent_in_folder_names`).

`ffmpeg::uses_hw`: hardware may be used for Phone, Smaller, Rotate, Trim (exact), Custom with h264/hevc/av1; never Discord, Gif, Audio, Frames, Mute.

## Photos → GIF (`photo_gif_args`)

Input `frame_%04d.png` from a temp folder with `-framerate 100/CS -start_number 1` before `-i`; `CS = gif_delay_cs(secs)` = hundredths, clamped 2..6000. Graph `[0:v]split[a][b];[a]palettegen=max_colors=256:stats_mode=single[p];[b][p]paletteuse=new=1:dither=sierra2_4a[gif]` (one palette per frame), `-map [gif] -frames:v N`; several photos: `-loop 0` (loop) or `-loop -1` (once) and `-final_delay CS`; one photo: `-loop -1`; `-f gif`.

## One picture of a film (`frame_args`, `queue::picture`)

For the preview of "Trim": `-ss T` before `-i`, `-map 0:v:0 -frames:v 1`, `scale_filter` (so HDR and wide pixels are right), `-f rawvideo -pix_fmt bgra pipe:1`. `Seek::Exact`: the picture at T; `Before`: `-noaccurate_seek`, the key picture where a copy begins (`-fps_mode passthrough` keeps it: FFmpeg drops what comes before T otherwise); `Key`: the same with `-skip_frame nokey`, for the small pictures (a 4K film stays quick). When nothing is shown at T, `queue::picture` looks 0.5 to 8 s before; `Info.pictures` says when the last picture ends (the sound may go on).

## WebP (`webp_args`)

Head without `-progress pipe:1`, `-frames:v 1 -c:v libwebp`, `-lossless 1` when quality ≥ 100, else `-quality Q` (1..100), `-f webp` (the name alone could be read as a numbered series).

## Size target ("For Discord")

- `target_bytes(mb) = mb × 1_000_000` (decimal MB, what upload limits count).
- `budget(bytes, duration, has_audio, squeeze)`: total kbps = `floor(bytes × 8 / duration / 1000 × 0.95 × squeeze)` (5 % for the container). Audio 128k if total ≥ 1500, 96k if ≥ 500, else 64k (0 without audio). Video = rest, refused under 80 kbps (`"Too long to fit in that size"`), capped 12 000. Shorter side 480 if video < 700, 720 if < 1800, else 1080. Unknown duration → `"The video's length is unknown"`.
- After the passes, `queue::encode` checks the file size; if over the target, `squeeze *= 0.85 × target / size` and both passes run again; after 3 attempts → `"Still <size> after 3 tries"`.
- Choices offered: 10, 20, 50 MB (default 20).

## Hardware detection (`detect_hw`, `hw_cached`)

For NVENC, QSV, AMF in that order: `ffmpeg -hide_banner -v error -f lavfi -i color=c=black:s=320x240:r=30:d=0.5 -frames:v 8 -c:v h264_<x> -f null -`; the first that exits 0 is the PC's. Done once per process (`OnceLock` `HW`), on a worker thread (about a second). When a hardware run fails, the job switches to software and reruns (see [internals-queue.md](internals-queue.md)).

## Progress (`progress_line`, `fraction`, `time_left`)

Reads `-progress pipe:1` lines: `out_time_us` and `out_time_ms` (both microseconds), `out_time` (clock), `speed` (`1.5x`); a `progress=` line ends a block (`end` when finished). `fraction(passes, i, t)` = weights of finished passes + weight × `t/span` (clamped). `time_left(elapsed, frac)` only once `frac > 0.02` and `elapsed > 0.8` s: `elapsed × (1 − frac) / frac`.
