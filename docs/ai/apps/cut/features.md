# cut: features
Read this when you need to know what Plume Cut does for the user, which code does it, and its limits and defaults.

Paths start at `apps/cut/src/`. `App` is `ui/mod.rs`.

## Start screen (`ui/panels.rs` `paint_start`)

New project (Ctrl+N, `App::new_project`: "Project N.plumecut" in the projects folder, created at once), Open project (Ctrl+O, first `.plumecut` picked), FFmpeg banner (missing / coming / downloading % / failed, with "Install FFmpeg"), Recent projects (up to 12, as cards, looked at on threads (`App::ask_cards`): the name of the file until its project is read, those that are gone taken away; a frame of the first clip made by `preview::cover` and kept in memory, length, name, "x min/h/days ago", the path as tooltip), F1 shortcuts.

## Media bin (left, `paint_bin`, tabs Media / Text / Transitions)

- Media: Import (Ctrl+I) or drop; 2-column tiles with thumbnail, length badge, "(missing)" for files not found; hover buttons: add at the end of its track (`Hit::MediaAdd` → `App::append_media`), and for sounds add as music at the playhead (`Hit::MediaMusic` → `Project::add_music`). Drag a tile onto the timeline (`Drag::FromBin`; drop frame snaps the start or end within 10 px). A missing file has a "Find…" button (`Hit::MediaFind` → `App::find_media`): the file chosen must be of the same kind, and the other missing ones are looked for beside it, where they were beside the first (`project::beside`). A right click on a tile (`Menu::Media`, `Hit::MediaMenu`): add it, add it as music, show it in its folder (or find it), remove it from the project with its clips (`App::remove_media`; the file stays on the disk). The files of one import are one step of undo (`App::as_one`).
- Text presets (`text_presets`): Title (size 0.1), Subtitle (0.055, regular), Caption on a box (0.05, box 0.65, rises in), Big and bold (Impact, 0.16, yellow `#ffd60a`, slides in). A click adds a 3 s text at the playhead. Below, captions: "Import captions (.srt)" and "Export the texts as captions (.srt)" (`captions.rs`; a dropped `.srt` too): each caption is a text of a new text track on top; the texts of every shown text track are written back in time order.
- Transitions: Cut, Crossfade, Dip to black, applied to the selected clip (needs a clip right before it). Default length: the current one, else fps / 2 frames.

## Preview (centre, `paint_preview`)

Frame letterboxed in the project's aspect; paused: exact frames per clip (see [internals-preview.md](internals-preview.md)); playing: FFmpeg render. Handles on the selected visual clip at the playhead: body drag moves (snaps to centre lines within 1.2 % unless Alt or snapping off), corners scale 0.1..4 from the centre, turn knob rotates (Shift: 15° steps; snaps to multiples of 90° within 3 %). A click on a picture selects its clip. Controls: step back / play / step forward, timecode "now / total", the camera (P: the frame shown is saved as a PNG beside the exports, in the shape of the project and the size of the next export: `App::save_picture`, `export::picture`; the message has "Show in folder"), a menu of the frame's shape (`props::ASPECTS`).

## Properties (right, `ui/props.rs`)

Nothing selected → project: name field, aspect (16:9, 9:16, 1:1, 4:5), frame rate (24, 25, 30, 60; clips keep their times, `Project::set_fps`), "Lower the music under voices" switch (`duck`). Several selected → Delete, Delete and close the gaps. One clip → tabs by kind (`props::tabs_of`): texts Text / Style / Motion; sounds Sound / Speed; pictures Picture / Colour (+ Sound if it has audio, + Speed for videos). A picture's Picture tab also has Movement: Still, Closer, Farther, Left, Right, Up, Down (`model::Motion`): the view crosses 18 % of the photo over the time the clip is shown; a split keeps the movement whole over both halves (`Project::motion_window`).

| Slider (`Prop`) | Range | Default | Shown |
|---|---|---|---|
| Size (`Scale`) | 0.1..4 | 1 | % |
| Left/right, Up/down (`X`,`Y`) | −1..1 | 0 | % |
| Rotation | −180..180 | 0 | ° |
| Opacity | 0..1 | 1 | % |
| Crop left/top/right/bottom | 0..0.9 | 0 | % |
| Volume | 0..2 | 1 | % |
| Fade in / out | 0..5 s | 0 | s |
| Speed | 0.25..4 | 1 | × (presets 0.25, 0.5, 1, 1.5, 2, 3) |
| Brightness | −0.5..0.5 | 0 | ±(×200) |
| Contrast, Saturation | 0..2 | 1 | % |
| Text size | 0.02..0.3 | 0.08 | % |
| Box opacity | 0..1 | 0 | % |
| Animation length | 0.1..2 s | 0.4 | s |
| Transition length | 0.1..3 s | 0.5 | s |

Double-click a slider, or the arrow shown when it is changed: back to its default. A click on the number types another ("12,5", "40 %"). Sliders pull to the default within 1.5 % of the range. Picture tab buttons Fit, Fill (scale to cover the frame), Reset (position, size, rotation, opacity, crop); Colour Reset. Text tab: multi-line text field, 8 fonts (`render::FONTS`, each written in itself), Bold, Size. Style: 10 colour swatches (`SWATCHES`) for text and box (a box colour turns its opacity to 0.6 if it was below 0.05), Box opacity, Position, Centre. Motion: in/out animation None/Fade/Rise/Slide, length, Transition in. Sound tab on the Music track shows the duck switch.

## Timeline (bottom, `ui/timeline.rs`)

- Tools: Split (S), Delete, Delete and close gap, Add text (T), Snapping (N, magnet), "Add a track" menu (Video track = Overlay, Text track, Sound track); zoom out / bar / zoom in / fit (Z). The microphone (R) records a voice at the playhead over the film, played without its sound (`App::toggle_voice`, `voice.rs`): a WAV beside the project ("Trip - voice 1.wav"), placed where it was spoken on a sound track with room. Space, Enter, Esc, K, R or a click ends it. Undo takes the clip away, never the recording.
- Track headers (140 px): name (opens the track menu, which also offers "Remove this track"; empty tracks go at once, tracks with clips ask; the main track stays), eye (visual tracks: hide pictures), speaker (not text tracks: mute). Row heights: main 70, overlay 52, text 34, sound/music 42.
- Clips: filmstrip, waveform, text preview; trim handles 8 px at both edges (clips wider than 18 px); transition mark on the cut (click selects the clip and its tab).
- Mouse: click/drag on the ruler or empty lanes scrubs (an empty-lane click clears the selection unless Ctrl); drag clips to move (also to a track of the same family; on refusal, tries the same track; release unchanged → "No room there"); Ctrl+click adds/removes; drag edges to trim; snapping to 0, the playhead and clip edges within 8 px (Alt disables).
- A press that moves less than 3 px is a click: nothing is trimmed, moved or turned (`App::still`). An edge keeps its distance to the mouse.
- The timeline follows the playhead when it is moved by the keys or plays out of sight (`App::show_playhead`; not when the person has scrolled elsewhere), and goes on by itself while the mouse holds a clip, an edge or the playhead past one of its ends (`App::edge_watch`, timer `EDGE`).
- Wheel: vertical scroll 40 px/notch; Shift or horizontal wheel scrolls time 80 px; Ctrl zooms ×1.2 around the pointer. Zoom range 0.02..40 px per frame; fit shows the edit (at least 10 s).

## Editing commands

Copy, cut, paste (`App::clipboard`, `Project::paste`: on the clip's own track where there is room, else another of its kind, else a new one; kept for this project only) and duplicate (`Project::duplicate`: right after, what follows moves on). While an edge is dragged, its new length and the difference show beside the pointer; the playhead and the snap line show their time. "Cut out the silences" in the menu of a clip that has a sound (`App::cut_silences`): `quiet::silences` finds them on the outline the timeline draws (22 dB under the voice of the clip, or a little over its noise; from 0.8 s on; 0.25 s stays after a word, 0.15 s before the next), `Project::cut_out` takes them out and closes the holes of that track; the other tracks do not move. When its noise covers its silences, nothing is cut and it is said. Split at the playhead (selected clips only, if any); Delete / Backspace; Shift+Delete ripple delete; with nothing selected Delete closes the gap under the playhead on the main track ("Gap closed"); Ctrl+A select all; Esc clears; Undo/Redo (Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y; 200 steps, also covering track add/remove).

## Playback

Space play/pause (from the start when at the end), J/K/L shuttle, ←/→ one frame (Shift: one second), ↑/↓ previous/next clip edge, Home/End.

## Export (Ctrl+E or the Export button, `paint_export`)

Resolution 720p / 1080p / 4K; format Project / 16:9 YouTube / 9:16 TikTok, Reels / 1:1 Square; codec H.264 (everywhere) / H.265; graphics card switch with the detected encoder (NVIDIA NVENC, Intel Quick Sync, AMD AMF, or "None found: the processor encodes"); summary "W × H · fps · length", folder and Change; "About {size}, made in about {time}" (`export::guess`: from what past exports of this PC weighed and took by encoder, `Settings::learned`; before the first one, only the size, from usual figures). Running: progress bar, "about … left", note, Cancel (Esc and the backdrop do not close it). Done: file name and size, Show in folder, Done. Failed: the error. A project whose clips use files that are not there says so in the dialog (`Project::holes`): the film would be made without them. The PC stays awake meanwhile (`plume_ui::awake`). Closing the window while a video is being exported asks first (`Dialog::Exporting`). An edit of more than 48 clips is made in parts, joined without a trace ([internals-render.md](internals-render.md)).

## Settings dialog (gear)

Appearance Like Windows / Dark / Light; Language list (arrows, Home, End, Enter, Esc); graphics card switch; FFmpeg folder or state with Install; export folder with Change.

## The project menu (its name in the title bar, `Menu::Project`)

New project, Open…, Save project as… (Ctrl+Shift+S, `App::save_as`: the new file is the one worked on from then on, a project named after its file takes the new name), Import captions, Export the texts as captions.

## Not in the code

No keyframes, no effects other than those listed; captions keep neither the colours nor the places some `.srt` files give.
