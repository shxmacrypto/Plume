# apps/convert: every feature

Read this when you need to know whether Plume Convert does something, where, its default and its limits.

| Feature | Where | Default, limits |
|---|---|---|
| Add files: drop, picker (Ctrl+O), command line, Explorer menu, second launch | `App::add_paths`, `naming::walk`, `main` | a folder adds the videos, sounds and pictures it holds, sub-folders too (at most 5,000 files, links not followed); a file already waiting is not added twice |
| Paste files (Ctrl+V) | `clipboard_files` | files copied in Explorer |
| Presets that fit the files | `opts::media`, `Preset::fits`, `App::suggest`, `App::presets` | a preset that makes nothing of the files gives way to one that does; files that do not fit are not started and say why |
| End of the queue | `App::summary`, `App::call` | how many, before → after; taskbar button when the window is behind |
| Queue, one job at a time | `App::pump`, `queue::run` | progress, time left, notes; cancel one/all, retry, remove, clear finished, open the result, show it in its folder, change in size |
| For phone | `ffmpeg::plan` `Phone` | MP4 H.264 CRF 23 high profile + AAC 160k, shorter side ≤ 1080, ≤ 60 fps, faststart |
| For Discord (size target) | `Discord`, `ffmpeg::budget` | 10 / 20 / 50 MB (default 20); two-pass x264; up to 3 attempts; never a higher bitrate than the film has |
| Smaller file | `Smaller` | H.264 CRF 28 + AAC 128k, ≤ 1080, never more than 75 % of the bitrate the file has |
| Audio only | `Audio` | mp3 (default, VBR q2), m4a (AAC 192k), wav, flac, ogg (q5) |
| GIF from a video | `Gif` | 10/15/24 fps (15), longer side 320–800 (480), own palette (two passes: the memory does not grow with the length), loops |
| GIF from photos | `queue::run_photo_gif` | one photo = still GIF; several = slideshow in natural name order, 0.5–5 s each (1), loop or once, on black at the largest size; "One GIF each" = still GIF per photo |
| Images | `image::convert` | WebP (default, via FFmpeg), JPEG, PNG, BMP, TIFF, ICO; an icon is read at its largest size; quality 60–100 (85); longest side cap; EXIF orientation applied; colours of another space (Display P3, Adobe RGB, CMYK) brought to sRGB; metadata dropped; transparency on white for JPEG/BMP; HEIC and AVIF photos on a PC without their Windows codec are read by FFmpeg |
| Extract frames | `Frames` | every frame, 10/s, 1/s (default), every 5 s, every 10 s; PNG (default) or JPEG; into a new folder |
| Trim | `Trim`, `ui/preview.rs` | the film is shown: the first and the last picture kept, eight small ones over its length with two handles to drag; start/end also typed (`1:23`, seconds); a text that is not a time is said and starts nothing; exact (re-encode, default) or fast (stream copy, cuts at key frames) |
| Mute | `Mute` | video copied, sound removed; in MKV when FFmpeg cannot write the source's kind (a camera's .lrv or .mod) |
| Rotate | `Rotate` | 90° right (default), 180°, 90° left; re-encodes H.264 CRF 18 |
| Advanced | `Custom` | container mp4/mkv/webm/mov; video h264/hevc/vp9/av1/copy; audio aac/mp3/opus/flac/copy/none; resolution, fps, quality or bitrate, audio bitrate, sample rate; invalid pairs refused with a message |
| Graphics card encoding | `ffmpeg::detect_hw`, `queue::encode` | on; NVENC, then QSV, then AMF; automatic software rerun on failure; never for size targets |
| Keep metadata | `ffmpeg::meta` | on (videos and sounds); the place of an iPhone film follows to MP4 and MOV |
| Films with wide pixels (DVD, DV, HDV) | `Info.stretched` | made with square pixels, at the shape seen on the screen |
| Keep the file's date | `queue::same_dates` | off |
| Output naming | `src/naming.rs` | next to the original or a chosen folder; `name (converted).ext`, `(converted 2)`…; never overwrites; cleanup of a failed or cancelled job's own output |
| Folders keep their structure | `Spec.sub`, `naming::out_dir` | with a results folder chosen, the results of a dropped folder go in the same sub-folders there (made when needed, removed again if nothing was made) |
| HDR films | `ffmpeg::Hdr`, `scale_filter` | brought to ordinary colours whenever the picture is encoded again |
| Cover of a song | `ffmpeg::cover` | follows to MP3, M4A and FLAC when metadata is kept |
| Closing while converting | `App::ask_close`, `paint_ask` | asks: stop and close, or keep converting |
| PC kept awake | `plume_ui::awake::pc` | while a file is converted |
| FFmpeg download | `src/tools.rs` | pinned 9.1 essentials, SHA-256 checked in memory, shared tools folder, on first need or "Download now" or `--install-tools`; pictures that do without it do not wait for it |
| Explorer menu "Convert with Plume" | `src/shell.rs` | off; HKCU, every file type |
| Today page line | `src/today.rs` | running file and last result for Plume Suite |
| Settings page | `src/ui/settings_view.rs` | theme, language (11), output folder, metadata, file's date, graphics card, Explorer menu, FFmpeg state |

Not offered (no code for it): batch rename, concatenating videos, subtitles, choosing which audio or video stream (always the first of each), audio normalisation, picture metadata copy, multi-page TIFF/PDF input, running several jobs at once.
