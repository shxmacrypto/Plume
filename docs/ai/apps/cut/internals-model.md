# cut: timeline model and edits
Read this when you change how clips, tracks, transitions, speed, trimming, splitting, moving or undo work in Plume Cut.

File: `apps/cut/src/model.rs` (no screen, no FFmpeg; read by the window, the preview and the export).

## Units

- Timeline positions and lengths: whole frames (`i64`) at `Project::fps` (u32; `Project::fps()` = max(fps,1) as f64). A cut always falls on a frame.
- Source positions: seconds (`f64`) into the media file (`Clip::src_in`).
- `Clip::src_at(frame, fps)` = `src_in + (frame − start)/fps × speed`; `Clip::src_len` = `len/fps × speed`.

## Types

| Type | Fields (default) |
|---|---|
| `Project` | `version` (1), `name` ("Untitled"), `fps` (30), `aspect` ([16,9]), `media`, `tracks`, `next_id`, `duck` (false) |
| `Media` | `id`, `path` (skipped in JSON), `rel`, `abs`, `kind` (`video`/`image`/`audio`), `duration` s (0 for images), `width`, `height`, `fps`, `has_audio`, `missing` (skipped) |
| `Track` | `id`, `kind`, `muted`, `hidden`, `clips` (sorted by start, never overlapping) |
| `Clip` | `id`, `media` (None = text), `start`, `len` (1), `src_in`, `speed` (1), `volume` (1, up to 2), `fade_in`/`fade_out` s, `opacity` (1), `x`/`y` (centre offset in frame widths/heights), `scale` (1 = fit), `rotation` (deg clockwise), `crop` [l,t,r,b] parts, `brightness` (0, −1..1), `contrast` (1, 0..2), `saturation` (1, 0..2), `text: Option<TextStyle>`, `trans: Option<Transition>` |
| `TextStyle` | `text` ("Title"), `font` ("Segoe UI"), `bold` (true), `size` (0.08 of frame height), `color` ("#ffffff"), `bg` ("#000000"), `bg_opacity` (0), `anim_in`/`anim_out` (`Anim::Fade`), `anim_len` (0.4 s) |
| `Transition` | `kind` (`TransKind::Crossfade` / `Dip`), `len` frames |

`TrackKind`: `Video` (the main track), `Overlay`, `Text`, `Audio` ("Sound"), `Music`. `visual()` = Video/Overlay/Text; `sound()` = Audio/Music; `accepts(media)`: Text ← texts, Video/Overlay ← video or image, Audio/Music ← audio; `family()` 0 pictures, 1 text, 2 sound (a clip may be dragged between tracks of one family).

Default project tracks, top to bottom: Text, Overlay, Video, Audio, Music (ids 1..5, `next_id` 6). Pictures stack from the bottom track up.

## Ids

`Project::new_id` is monotonic. `History::undo`/`redo` keep `next_id` at the max of before and after, so an id once given is never given again (the window caches thumbnails and frames by media id; test `undone_ids_are_never_given_again`). `project::from_json` raises `next_id` above every media, track and clip id.

## Edits (all on `Project`)

| Method | Behaviour |
|---|---|
| `natural_len(media)` | image: 3 s × fps; else floor(duration × fps), ≥ 1 |
| `add_media(media, track, start)` | refuses a wrong kind ("That track does not take this kind of file") or an overlap (`NO_ROOM` "No room there") |
| `home_track(kind)` / `home_or_new` | audio → first Audio track, else Music; others → main track; creates one if none |
| `append(media)` | at the end of its home track |
| `add_text(at, style)` | 3 s; first Text track with room, else a new Text track inserted at the top |
| `add_music(media, at)` | first Music track with room, else a new Music track at the bottom |
| `add_voice(media, lead, at, len)` | adds the recording to the bin and a clip of it at `at`, `src_in` = `lead`: first Sound track with room, else a new one |
| `split(at, among)` | every clip strictly containing `at` (only `among` if given); right half: new id, `src_in` advanced by cut/fps × speed, no transition, no fade in; left half: no fade out, transition clipped to its length |
| `trim_start(id, f)` | limited by the previous clip, the media's start (`source_bounds`), 0, and end − 1; moves `src_in`; transition clipped |
| `trim_end(id, f)` | limited by the next clip, the media's end, start + 1. Frames worked out from seconds go through `whole` (99.9999999 is 100). Images have no source limit |
| `move_clips(ids, delta, shift)` | all or nothing; delta never takes a clip below 0; target track must be of the same family and accept the media; no overlap with others or among the moved; then `check_transitions` |
| `cut_out(id, gaps)` | takes pieces out of a clip (splits, then a ripple delete); returns what is left of it |
| `remove_media(id)`, `clips_of(id)`, `holes()` | a file out of the project with its clips; the clips of a file; how many files used are missing |
| `delete(ids)` / `ripple_delete(ids)` | ripple shifts later clips of the same track left by the deleted lengths |
| `close_gap(track, at)` | the gap under `at` closes by moving every clip after it |
| `set_speed(id, s)` | clamp 0.1..10; keeps the same media stretch, so `len` = round(src_len / s × fps), clamped 1..room to the next clip (UI range 0.25..4) |
| `set_transition(id, t)` | needs `prev_adjacent` (the previous clip ending exactly at its start) else "A transition needs a clip right before this one"; `len` clamped 2..min(both lengths) |
| `add_track(kind)` / `insert_track` / `remove_track` | see below |
| `set_fps(new)` | every start/end converted and rounded; clips shorter than a frame of the new rate last one and push what follows; transitions as below |
| `sub_range(from, to)` | a copy starting at 0 for playing from the playhead: clips cut at `from` lose transition, fade in and their text's `anim_in`; cut at `to` lose fade out |

Tracks by hand (`add_track`): one main track only (`ONE_MAIN` "There is only one main track"); Text goes on top; Overlay just above the first Overlay/Video track; Audio below the last Audio (else above the first Music); Music at the bottom. `remove_track` refuses the main track (`MAIN_STAYS` "The main track cannot be removed"). `is_main(t)` = first Video track.

## Transitions and what shows at a frame

`Project::span(track, index) -> Span` with `halves(len)` = (len/2, len − len/2):
- Crossfade into clip B (from A): B is seen from `B.start − h1` (`alpha_in` = (B.start − h1, len)), A is seen until `A.end + h2` (`xfade_out` = (A.end − h1, len), for its sound). The media before B's in point is read (a handle); before the media's start, the first frame is repeated.
- Dip: `black_in` = (B.start, h2) on B; `black_out` = (A.end − h1, h1) on A.

`Project::layers(frame) -> Vec<Layer>` (bottom first; hidden tracks and sound tracks skipped): `alpha` = ramp of `alpha_in`, `black` = max(1 − ramp(black_in), ramp(black_out)), `src` clamped to [0, duration − 1/max(fps, media fps)] (0 for images). Ramp = clamp(((frame − a) + 0.5)/n, 0, 1). The export graph uses the same ramp (`fade` filters, `render::text_fades`).

`check_transitions`: after a move, a delete, a trim, a change of speed or of frame rate, a clip that no longer touches its previous clip loses its transition, and one longer than the clips it joins is shortened.

## Snapping

`snap_points(exclude, playhead)` = 0, playhead, start and end of every other clip (sorted, deduplicated). `snap(v, points, thr)` = nearest point within `thr`. The timeline uses thr = ceil(8 px / zoom) for moves and trims, 10 px for drops from the bin.

## Undo (`model::History`)

Whole `Project` copies, `HISTORY` = 200 steps. `push(before)` ignores a copy equal to the last one, clears redo. Window side: `App::edit(f)` pushes only when the project changed; drags keep `before` and call `App::commit` on release.

## Text helpers

`timecode(frame, fps)` "HH:MM:SS:FF"; `clock(secs)` "m:ss" or "h:mm:ss".
