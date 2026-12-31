# suite: the what's new screen, its pictures, "What you missed" and the video

Read this when you change when the what's new screen opens, the manifest it reads, how pictures are checked and kept,
the slides, the answers (Update, Later, Skip), or the video slide.

Code: `src/news.rs` (loading, checks), `src/screen.rs` (screen), `src/video_slide.rs` + `src/video.rs` (video),
`src/state.rs` (answers kept). Downloads: [../../crates/plume-update/internals-whatsnew-fetch.md](../../crates/plume-update/internals-whatsnew-fetch.md).
Authoring the manifest: `docs/whatsnew/README.md` and the global what's new document.

## When it opens

- `offer(tag)` after a check finds a newer version: once per launch (`offered`), not over the welcome screen, only if
  `State::offers` (not skipped, not postponed). Loads the news; the screen opens when the first non-picture part
  arrives (`news_wanted`), unless an install or a dialog is under way.
- `after_update(true)` (`--updated`): opens at once for `SUITE_VERSION`. `after_update(false)` (normal open): if
  `State::unseen` (an update installed since the last version shown) it is wanted; if `seen` is empty, sets it.
- `show_found` (`--startup` already loaded it): `from_startup`; closes the window after an answer (`leave_screen`).
- "What's new" link/button (`whats_new`): the offered/downloading version, a failed one's, else this version.
- `set_screen(version)` with `version == SUITE_VERSION` writes `seen`.

## The manifest (`whatsnew.json`, `parse`)

Schema 1 only, `version` equal to the screen's, at most `MANIFEST_MAX`, UTF-8 (BOM stripped). `items`: at most
`MAX_ITEMS` = 12; `title` (`MAX_TITLE` 80) required, `text` (`MAX_TEXT` 240); each text is `{"en","fr"}` or one string
(English replaces a missing French); `app` (a key, unknown/`suite` → None = Plume Suite's logo); `picture` either a
name or `{"dark","light"}` (a name `picture_name` refuses is dropped, the text stays). `apps`: up to 64 keys,
duplicates removed; empty → the items' apps. No item left → refused. Optional `video` (`parse_video`): `file` (must pass
`video_name`, else no video), `poster` (name or dark/light), `title`, `text` (empty → the screen's own words
`s.video_title`, `s.video_text`).

`clean_text`: one line, control characters and bidi/zero-width marks (`U+200B-200F`, `U+202A-202E`, `U+2060-206F`,
`U+FEFF`, `U+FFF9-FFFB`) removed, cut with "…". Text is drawn as text: never interpreted.

No manifest: the release notes text (`remote::notes`, cut to `MAX_NOTES` 8,000 chars, kept as `notes.txt`) shown as
plain text (`plain_notes`: headings, bullets, `**`, backticks stripped; at most 400 lines).

## Loading (`load(version, since, dark, on)`, on a thread)

Budget `BUDGET` 45 s. Folder `Suite\whatsnew\<version>\`; other versions' folders are deleted except this one and
`SUITE_VERSION` (`clean`). Order of `Part`s: `Manifest` (kept copy, else downloaded and kept), `Missed`, the video
`Poster`, then `Picture(i)` for each item (the theme's variant, else the other), then `End`. Pictures are kept as
`p-<name>` (`v-` for videos), so a name like `con.png` never becomes a device. Total downloaded pictures ≤
`TOTAL_MAX`. A part from an older load (`news_gen` changed) is ignored.

## Pictures (`check_picture`)

PNG or JPEG only, ≤ 2 MiB, dimensions read from the header before decoding (`header`): PNG must have IHDR and its
chunks must chain up to `IEND` (a cut file is refused); JPEG must start `FF D8 FF`, contain the end mark, have at
most `MAX_SCANS` = 24 scans, and a SOF0/1/2 frame (others refused). Sides `MIN_SIDE` 32 to `MAX_W` 2560 × `MAX_H` 1600.
Then decoded once completely with the expected WIC decoder only (`CreateDecoder` with the PNG or JPEG container), on
the loading thread; at paint time the size must match again. Published pictures are 16:9 (test `published_sample`).

## "What you missed"

`since(seen, installed, shown)`: the older of the last seen and installed versions, if older than the screen's.
`load_missed`: skipped when the screen's version is the next patch (`next_patch`); `remote::versions` lists
`docs/whatsnew` folders at the tag; `pick_missed` keeps versions strictly between, newest first, deduplicated, at most
`MAX_MISSED` 8 (`more` counts the rest); each manifest downloaded within `MISSED_BUDGET` 15 s. Shown under the slides
as cards (titles and sentences, no pictures); the page then scrolls (`paged`). "All release notes" opens `NOTES`.

## The screen (`paint_screen`)

Header: logo, "Plume Suite {v} is here" (new) or "You now have Plume Suite {v}", sub-line (failure in red, "Updated"
in green), "My apps" (`Id::Back`). Slides: 16:9 frame sized to fit, video first if any, then items; logo, title and
sentence under it; dots (`Id::Dot`), arrows (`Id::Prev`/`Next`). Automatic advance every `pause()` = 7,000 ms
(`PLUME_SUITE_NEWS_MS` in tests), two rounds then stops; stops when touched, when Windows animations are off
(`PLUME_SUITE_REDUCED_MOTION`), waits while hovered, minimized or a video is busy. Slide animation `SLIDE` 340 ms ease
out. Drag more than min(12 % of width, 70 px) turns; a click under 6 px on the video toggles it. Wheel: one slide per
notch (350 ms apart); in a paged screen the wheel scrolls. Keys: ←/↑/PgUp previous, →/↓/PgDn/Space next, Home/End,
Esc (at start-up: postpones a new version and leaves; else back to the list). Row "In this update" with the apps'
logos. Bottom: start-up switch, "Full release notes" (`notes_page`), and the answers:

| Screen | Buttons |
|---|---|
| a newer version | Skip this version (`skipped`), Later (`later` = now), Update now (`Id::Update`) |
| download / install running | progress text and bar |
| update failed | Later, Try again |
| installed version | Got it |

## The video slide

Nothing is downloaded or played before a click (play button, Space, K, a click on the poster). Then
`news::fetch_video`: one at a time (`FETCHING`), the kept `v-<name>` if it still passes the MP4 check, else download to
`v-<name>.part` (≤ `VIDEO_MAX` 128 MiB; tests lower it with `PLUME_SUITE_VIDEO_MAX`), `mp4_file` check (first box
`ftyp` 16-4096 bytes with a known brand from `BRANDS`, boxes chaining exactly to the end, at most `MAX_BOXES` 4096,
both `moov` and `mdat`), rename. Media Foundation (`video.rs`): `mfplat.dll` loaded at first play with
`LOAD_LIBRARY_SEARCH_SYSTEM32` (a static import would stop the hub on N editions), Media Engine in frame-server mode,
B8G8R8A8 frames copied into a WIC bitmap drawn by the hub. Opening has `OPENING` 15 s; frames above 2560×1600, no
video stream, or an engine error → refused, file deleted. Controls: play/pause, seek bar, time, mute, volume, large
view (F, Esc back). Keys: Space/K, M, F, J/L ±5 s; large view also ←/→, ↑/↓ volume 0.1, Home. After a seek the player is `owing` that time's picture (20 s at most, looked
for four times a second by `video_tick`); while paused, `claim` asks for it with a step when the engine says it is there and
gives nothing (a slow processor; without it the old picture stays); a late picture
of another time, as a drag leaves, does not count as this one: `Owed::paid_by`). Pauses when the slide is
left or the window is minimized/hidden; stops when the screen closes. Test builds are silent unless
`PLUME_SUITE_SOUND` (and never with `PLUME_SUITE_SILENT`).
