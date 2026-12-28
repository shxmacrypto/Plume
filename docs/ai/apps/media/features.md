# media: features
Read this when you need to know what Plume Media does for the user, which code does it, and its limits and defaults.

Paths start at `apps/media/src/`. `App` is `ui/mod.rs`.

## Photo viewer (`ui/viewer.rs`, `ui/mod.rs`)

| Feature | Code | Limits / defaults |
|---|---|---|
| Instant open from Explorer | `main` decodes on a thread before the window exists | screen-size version first |
| Sequence ← → | `App::open_file` → `library::folder_files` (Explorer's natural order); from the library: the page's list | wraps around; Home/End first/last; Space next. The window waits 150 ms at most for the folder's list (`soon`); a longer one comes by itself (`App::folder_listed`), the file shows alone meanwhile |
| Neighbours decoded ahead | `App::preload` | next and previous |
| Zoom | wheel ×1.2 per notch, Ctrl+wheel (pinch) ×1.1, +/− ×1.25/0.8, 0 fit, 1 actual size, double click fit ↔ 100 % at the pointer | from the smaller of 5 % and the fit zoom up to 3200 %; full-size decode past the screen version |
| Pan | drag (`Drag::Pan`) | kept inside the stage (`clamp_pan`), centred when smaller |
| Opening zoom | setting `zoom` fit / fill / actual | fit default; margin 16 px out of full screen |
| Rotate | R (Shift+R or L: left), buttons | JPEG lossless, PNG/BMP/TIFF rewritten and checked, others in-app only; see [internals-images.md](internals-images.md) |
| Favorite | Ctrl+D, star button | `store.json` |
| Info panel | I, info button | 320 px (`INFO_W`): name; date taken or modified; dimensions, format, MP or duration, size; folder (with "Show in File Explorer"); location; tracks and subtitles; a card for the camera, the lens and the exposure values |
| Film strip | T, its button (setting `strip`, on) | thumbnails of the neighbours under the photo, the shown one larger; click or wheel to go; not in a slideshow |
| Delete | Delete, its button | to the Recycle Bin, after a question; the next file takes its place |
| Full screen | F, F11, double click (videos) | borderless popup over the monitor; Esc leaves |
| Slideshow | S, button | 3/5/8/12/20 s (default 5), videos skipped, goes full screen, Esc stops. A photo reached by hand has its whole time; a video reached by hand is seen to its end; a file opened from elsewhere ends it |
| Animated GIF | `image::gif_frames` | ≤ ~300 MiB of frames |
| Colours | `image::to_srgb` | a profile (Display P3, Adobe RGB, CMYK…) converted to sRGB; none, or one Windows cannot follow: as they are |
| Screen kept on | `App::hold_screen` | while a film plays or a slideshow runs; asked at every event, every image and every news of the player (nobody touches the mouse during a film) |
| Errors | "Windows has no codec…" / "This picture can't be opened." | |

Top bar in the viewer: back, name and position on the left; on the right, from the edge: full screen, slideshow and film strip (photos), info, Recycle Bin, favorite, then for photos rotate right/left and the zoom pill (−, percentage: click fit ↔ 100 %, +). Arrows at the stage's sides (`Hit::Prev`/`Hit::Next`) when the pointer is near. Video controls: play/pause, previous/next file, mute and volume, seek bar, speed, audio tracks, subtitles, full screen. In full screen the bars slide away when the mouse is still (1.5 s in a slideshow). The viewer is always dark. Mouse "back" button closes the viewer.

## Video player

Play/pause (Space, K, click on the picture), seek bar with a frame preview above it, ← → 5 s (Shift 30 s), Home to start, ↑ ↓ / wheel volume ±5 %, M mute, speed menu 0.5..2 and [ ] ±0.25, C subtitles (`.srt`, `.vtt`), G / H subtitles 0.5 s sooner / later, audio track menu (files with several), Page Up/Down previous/next file, full screen, resume where stopped (toast "Resuming at …"). Details: [internals-video.md](internals-video.md).

## Library (`ui/library_view.rs`)

- Sidebar: logo, pinned folders (only when there are some), Timeline, Videos, Folders, Favorites, "Add a folder", "Pin a folder", Settings; scan progress.
- Timeline/Videos/Favorites/folder pages: by month, newest first; photos keep their proportions in rows that fill the width (`ui/justify.rs`); size setting; date rail on the right (years, a mark per month, the month's name while scrolling); durations on videos, star on favorites (offered on hover), a tick to select.
- Search (`ui/search.rs`; Ctrl+F or the field at the top; not on Folders and Settings): every word typed must be in the name, a folder of the path, the date ("2024", "June", "2024-06-15", in the interface's language and in English), the camera or the place written in the photo (city, country… of its XMP; GPS positions are not turned into names); case and accents do not count. Esc clears it.
- A folder out of reach (disk unplugged, network) keeps its photos, shown faded with "Its folder can't be reached right now."
- Selection (tick, Ctrl+click, Shift+click, Ctrl+A): add to favorites together, copy the files (CF_HDROP, to paste in a folder or a message), move to the Recycle Bin.
- Folders: one card per folder holding items (its newest picture and three more), natural order; drag a card onto the sidebar to pin it.
- Right click: tile → Open, Select, Copy, Move to the Recycle Bin, Add to / Remove from favorites, Open in Plume Cut (videos, when installed), Pin its folder to the sidebar, Show in File Explorer; folder card → Open, Pin/Unpin, Show in File Explorer; pin → Rename, Move up/down, Show in File Explorer, Unpin.
- Keyboard on the library: Page Up/Down, Home/End, ↑/↓, F5 rescan.
- Empty library: "Add a folder" (`Hit::EmptyAdd`).
- Pinned folder page: All/Photos/Videos/Favorites, Date taken/Date modified, Include subfolders.

## Settings page (`ui/settings_view.rs`)

Appearance (theme System/Dark/Light, Language list), Library folders (Remove, Add a folder, Rescan), Photos (opening zoom Fit/Fill/Actual size, slideshow speed, thumbnail size Small/Medium/Large), Open with (add/remove), Thumbnails (size on disk, Clear), Keyboard shortcuts (a card of keys), About ("Nothing goes online…").

## Formats

Photos: everything WIC decodes among `image::PHOTO_EXT`. Videos: what Media Foundation plays among `image::VIDEO_EXT` (codecs such as HEVC, AV1 depend on Windows' extensions).

## Not in the code

No search of what a photo shows, no names for GPS positions, no editing other than rotation, no renaming or moving files, no network, no printing.
