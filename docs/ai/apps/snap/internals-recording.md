# snap: recording

Read this when you change the video, its sound, or what happens when a recording goes wrong.

| Part | File |
|---|---|
| the loop, disk watch, finish, rescue | `src/record/mod.rs` |
| pictures: Windows.Graphics.Capture, crop, conversion | `src/record/video.rs` |
| Media Foundation (loaded when a recording starts) | `src/record/mf.rs` |
| time without the pauses | `src/record/clock.rs` |
| sound: WASAPI, one thread per source | `src/record/audio.rs` |
| the two sounds in one track, silence included | `src/record/mix.rs` |
| red frame, bar with the timer | `src/ui/bar.rs` |

## How it goes

1. `record::start` → `run`: needs 500 MB free in both folders. Two ways are tried: `Way::Card` (the picture stays on the graphics card up to the encoder), then `Way::Memory` (plain pixels) when nothing could be written.
2. `take`: at each step of the clock, the last picture seen is converted (NV12, BT.709) and written with its place in time. A picture that comes too late is left out, never shifted; so is one that comes while too many wait for the encoder in the way without the graphics card (`late`, `Sink::waiting`: 400 MB and 12 pictures). The sound is written up to 0.2 s behind the picture.
3. The file is fragmented MP4 in `recording\`: what is written can be read even if the PC stops.
4. `finish`: rewritten as an ordinary MP4 with its index first (`mf::tidy`, `share/front.rs`), in the person's folder; when that fails the pieces are moved there as they are.
5. `rescue`, at the next start: unfinished files are finished and shown in the history. One that Windows cannot read but that holds a whole piece (`holds_a_piece`) is saved as it is; one without any is deleted.

It ends by itself, keeping what was recorded, when less than 300 MB remain, when the window is closed or the screen unplugged (`Source::alive`: the `Closed` event of the capture, and the names of the screens), or when writing fails (`Trouble`).

The time the PC sleeps is left out like a pause: every thread that uses the clock calls `Clock::look` at each turn, which compares the time gone by with the time awake. While it records, the PC does not go to sleep by itself, nor its screen when a screen is recorded (`plume_ui::awake`).

The main window, hidden for a capture asked from it, stays hidden until the end of the recording (`App::away_for_video`).

Sizes: even, 160 to 4096 × 2304 (`video::layout`): larger is scaled, smaller gets black around it. A window that changes size is drawn whole inside the size of the start.

Sound: both sources are off until chosen. The mixer places each piece by its Windows timestamp; a gap is silence, a piece within 40 ms of the previous end simply follows it. Once a second the listener looks whether another device became the default one (`audio::moved`) and opens it.
