# Plume Cut

A video editor for Windows, native and drawn by hand (Direct2D) like the rest of Plume. Import clips, pictures and
music, arrange them on a timeline, add texts and transitions, watch the result and export it, all on this PC.
FFmpeg does the reading and the encoding (the same copy as Plume Convert, in `%LOCALAPPDATA%\Plume\tools`,
downloaded once if missing: right after Plume Cut is installed from Plume Suite, or the first time it is needed).

## What goes online

Only FFmpeg, once: gyan.dev's FFmpeg 9.1 "essentials" build, pinned in `src/tools.rs` to its GitHub release address
and its published SHA-256 (checked in memory; a different file is refused and nothing is written). Plume Suite fetches
it right after you click Install there (it runs `plume-cut.exe --install-tools`, this app's own download; on a metered
connection only after a second click; an install by PlumeSetup.exe, winget or an update downloads nothing); otherwise
the app asks for it the first time it needs it. Opened while Plume Suite or another app is fetching it, Plume Cut says
FFmpeg is on its way and uses it as soon as it is there. Exit codes of `--install-tools`: 0 there, 2 connection, 3 not
the expected file, 4 disk, 10 missing (`--check`).

## What it does

- **Start screen:** new project, open a project, recent projects (name, length, folder).
- **Editor:** media bin (Media / Text / Transitions) on the left, preview in the middle, the selected clip's
  properties on the right, the timeline below.
- **Timeline:** Main, Overlay, Text, Sound and Music tracks (more text and music tracks are added when needed).
  Tracks by hand: "Add a track" in the timeline's tools, or a click on a track's name, adds a video, text or sound
  track; that click also removes the track (at once when it is empty, after a question when it holds clips; never
  the Main track). Undo and redo cover both.
  Drag media from the bin or from Explorer, move clips (also between tracks of the same kind), trim both edges,
  split at the playhead (S), delete, delete and close the gap (Shift+Delete; with nothing selected, Delete closes
  the gap under the playhead), snapping to clip edges and the playhead (N), zoom (+/−, Ctrl+wheel, slider), scrub
  on the ruler, frame-accurate playhead, J/K/L and Space, multi-select (Ctrl+click, Ctrl+A), undo/redo for every
  edit (Ctrl+Z / Ctrl+Y). A right click on a clip that has sound cuts out its silences; a right click on a file of the
  project shows it in its folder or takes it out of the project.
- **Per clip:** speed (0.25× to 4×, the clip keeps the same moment of the video), volume, sound fade in/out,
  opacity, size, position, rotation (handles on the preview), crop, brightness, contrast, saturation.
- **Photos:** a slow movement over the picture (closer, farther, left, right, up, down). HEIC, AVIF, photos turned by the
  camera and photos in another colour space are read by Windows; HDR films are brought to ordinary colours.
- **Voice:** the microphone in the timeline's tools (R) records over the film, from the playhead; the recording is a WAV
  file beside the project and goes on a sound track, where it was spoken.
- **Captions:** a `.srt` file comes in as texts, and the texts can be saved as a `.srt`.
- **Texts:** font, bold, size, colour, box behind the text, position, animation in and out (fade, rise, slide).
- **Transitions:** cut, crossfade, dip to black, with their length.
- **Music:** on its own track, optionally lowered under the other sounds.
- **Preview:** paused or scrubbing, each clip's exact frame is decoded by FFmpeg at the preview's size and the
  frame is laid out by the window (so handles and sliders answer at once); playing, FFmpeg renders the edit from
  the playhead with the export's own plan, reduced, and plays its sound through the speakers. The frame shown is saved
  as a picture with the camera button or P.
- **Export:** 720p, 1080p or 4K; the project's frame, 16:9 YouTube, 9:16 TikTok/Reels or 1:1; H.264 or H.265;
  the graphics card's encoder (NVIDIA, Intel, AMD) with a fallback to the processor; progress, time left, cancel;
  never overwrites a file ("Name.mp4", "Name (2).mp4"…). Exports go to `Videos\Plume Cut` (changeable).
- **Projects:** `.plumecut` files (JSON) in `Documents\Plume Cut`, media paths saved relative to the project
  (and absolute as a fallback), saved by themselves a moment after each change. A project that cannot be
  written (read-only folder, drive removed) stays marked unsaved, is tried again, and closing or leaving it asks
  first (save it elsewhere, or leave without the changes). "Save project as…" is in the menu of the project's name.
  Files that were moved are found again with "Find…" on one of them: the others are looked for beside it. One window: files opened from Explorer go to it.
- Eleven languages (English, French, Spanish, German, Italian, Portuguese, Dutch, Polish, Turkish, Japanese, Chinese), dark and light, a keyboard sheet (F1 or the keyboard button).

## Command line

```
plume-cut.exe                        start screen
plume-cut.exe project.plumecut       opens a project
plume-cut.exe --add <files…>         a new project with these clips on the timeline (Plume Media's "Open in Plume Cut")
plume-cut.exe <files…>               the same as --add
```

## Build and test

```bash
export PATH="$USERPROFILE/.mingw-binutils:$PATH"
CARGO_TARGET_DIR=target/cut cargo test --offline -p plume-cut
CARGO_TARGET_DIR=target/cut cargo build --offline --profile fast -p plume-cut --features test-hook
python apps/cut/tests/e2e.py target/cut/fast/plume-cut.exe --shots target/shots-cut
```

The end-to-end test makes its own media with FFmpeg's test sources, opens the window without focus and without
sound (`PLUME_CUT_MUTE`, `PLUME_CUT_NOACTIVATE`), drives it through the test socket (`PLUME_CUT_TEST_PORT`, only in
a `test-hook` build), exports 9:16 and 16:9 (H.264, processor) and 1:1 (H.265, graphics card) and checks the files with ffprobe.
Other test variables: `PLUME_CUT_DIR` (settings), `PLUME_CUT_PROJECTS`, `PLUME_CUT_OUT`, `PLUME_TOOLS_DIR`,
`PLUME_TEST_FFMPEG_URL` and `PLUME_TEST_FFMPEG_SHA256` (a local server's archive, test build only).
