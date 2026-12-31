# music: memory, where it goes and what to respect

Read this before you keep pictures, start threads, or hold anything per song or per page in Plume Music.

Files: `src/ui/covers.rs` (which covers the graphics card holds), `src/art.rs` (`decode_file`, `Prepared`), `src/ui/mod.rs` (`forget_old_bitmaps`, `upload_art`, `arts_keep`, `away_tick`), `src/wave.rs` (`want`, `wanted`), `src/ui/clips.rs` (`CLOSE_AFTER`), `src/ui/stage.rs` (`stage_tick`, `Stage::rest`), plume-ui `Window::forget_images`, `Window::glass_rest`.

## How to count

- On a PC whose graphics are part of the processor, a Direct2D bitmap is ordinary memory and is **already in the private bytes** of the process: never add the two.
- The graphics driver gives released pictures back only when the window **draws an image after the release**, and 3 to 6 s later. A window that draws nothing (minimised, tray) keeps them for ever: that is why `Window::forget_images` draws an empty image in that case. Measure 10 s after a release.
- Emptying the working set only moves memory out of sight for a moment: not used here.

## Where it goes (private MB, window of 1600 × 1000, integrated graphics, 2026-12-30)

| State (median of 3 runs) | 2.3.1 | 2.4.0 |
|---|---|---|
| empty library | 59 | 59 |
| 5,000 songs, just started | 73 | 74 to 78 |
| the albums scrolled | 233 | 216 |
| the same page, still for 15 s | 221 | 102 |
| 20,000 songs, albums scrolled, then still for 15 s | 233 | 117 |
| minimised for 1 minute | 101 | 81 |
| in the tray for 1 minute | 106 | 85 |
| playing a FLAC file | 81 | 78 |
| playing a streamed song | 57 | 62 |
| "Now playing" over its cover | 101 | 95 |
| the stage left 30 s ago, after a music video | 222 | 84 |
| 200 songs played one after the other | 114 | 100 |

An empty Direct2D window of that size costs about 37 MB by itself; an empty Plume Music 56 to 59. The strings of a library are small (20,000 songs: 16 MB more than 500). A music video costs 350 to 500 MB while it plays (Media Foundation and Direct2D's effects for the glass words): hardware decoding, NV12, the real-time mode and a smaller texture cache were tried and changed nothing.

## Rules

- **Pictures of covers are bounded in bytes and in number** (`Covers::done`, `KEPT` = 104 MB, `COUNT` = 300, while pages are scrolled), and most go once no new one was shown for 5 s (`Covers::still`, 12 MB). What the last image showed is never dropped: it would be decoded again at each image. A new place that shows covers calls `cover`, `cover_wide` or `cover_plain`: no bitmap of its own that nobody forgets.
- Covers are made larger than the cards show them on purpose (320 px): cards are not placed on whole pixels, and a cover made at the exact size, or a little above, is visibly softer (measured).
- A cover prepared for "Now playing" (`Prepared`) gives its 720 px pixels to the graphics card and forgets them; three are kept, those on screen first (`arts_keep`).
- **No thread per song that only waits.** What reads a whole song asks `wave::wanted` while it waits and while it reads: a song skipped leaves no thread, no open file and no work behind it. The list is made at each tick (`waves_wanted`: on screen, played, next).
- Nobody sees the window (`away_tick`): after 10 s minimised or in the tray, or 60 s behind another window, every cover but those of the last image, the visualizer's resources and the prepared covers go; the window comes back as it was, nothing is decoded. Its drawing surface stays even in the tray: giving it back won 3 MB and cost 0.2 s at the return.
- A music video nobody sees is closed after 20 s (`CLOSE_AFTER`): paused, Windows still keeps its pictures. The stage's glass (word shapes, frosted copies, and what Direct2D itself keeps for its effects) goes 5 s after the stage is left.
