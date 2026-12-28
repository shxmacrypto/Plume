# cut: architecture
Read this when you change Plume Cut's start-up, threads, the window's state, how edits are kept and saved, or how worker results come back.

Paths start at `apps/cut/src/`.

## Modules

| Module | Role |
|---|---|
| `model.rs` | the edit: `Project`, tracks, clips, every edit, `History` |
| `project.rs` | `.plumecut` files, relative media paths, new file names |
| `render.rs` | the FFmpeg plan for export and playback |
| `source.rs` | what FFmpeg is given for a media: the file, its PNG (HEIC, turned photo, other colour space), its HDR kind |
| `title.rs` | the texts of the film as pictures (DirectWrite) |
| `assets.rs` | the queue of what is drawn of each media (filmstrip, thumbnail, waveform), two files at a time |
| `captions.rs` | `.srt` read into texts and written back |
| `voice.rs` | the microphone (waveIn) to a WAV file; a made-up one in tests |
| `export.rs` | export job: reserve name, run, hardware fallback, cleanup |
| `ffmpeg.rs` | probe, single frames, filmstrips, waveforms, hardware detection, a run with progress and cancel |
| `preview.rs` | frame grabber + cache, `Player` (FFmpeg pictures + waveOut sound) |
| `tools.rs` | FFmpeg download and verification |
| `settings.rs`, `today.rs`, `i18n.rs` | settings file, Today line, English/French + generated languages |
| `ui/` | `mod.rs` (state, actions), `panels.rs` (title, start, bin, preview, dialogs), `props.rs`, `timeline.rs` (also mouse handling), `draw.rs` (Direct2D/DirectWrite helpers, icons `draw::ic`) |

## Start-up (`main`)

1. `plume_defaults::switch(&CUT)`, then `tools::command` (`--install-tools`): both exit without a window.
2. DPI awareness per-monitor v2, `OleInitialize`, `CoInitializeEx(APARTMENTTHREADED)`.
3. `Gfx::new()`, window "Plume Cut" 1440 × 900, min 1180 × 720, `activate` false with `PLUME_CUT_NOACTIVATE`; theme from `plume_ui::look::dark("system")` before settings are read (the App then applies its own setting).
4. `App::new`: `Settings::load`, `i18n::set`, WIC factory, `Grabber` (2 threads), timer `TICK` every 250 ms.
5. `DragAcceptFiles` + hook for `WM_DROPFILES`; arguments → `App::open_args`; `test_hook::start`; `window::run`.

## Threads

| Thread | Started by | Returns through |
|---|---|---|
| UI | | |
| 2 frame grabbers | `Grabber::new` | `Sender::send` → `Cache::put` / `failed` |
| probe (one per import batch) | `App::import` | `App::imported` |
| a project being read | `App::open_project` | `App::opened`: at once when it is read within `READ_WAIT` (250 ms), else `read_late` (the last project asked for is the one that opens) |
| recent projects (one each) | `App::ask_cards` | `App::cards` (`Look`) |
| their pictures (one thread) | `App::ask_covers` | `App::covers` |
| assets (two workers) | `App::asset_workers` and `assets::Assets` | thumbnails, filmstrips and waveforms if the project is still the same (`generation`) |
| export | `App::start_export` | `ExportState`, Today line |
| hardware detection | `App::check_hw` | `hw_label` |
| FFmpeg download | `App::install_tools` | `Tools` state |
| player frame reader, sound (waveOut) | `Player::start` | channel polled in `advance_play` each paint |
| voice recording | `voice::Recorder::start` | read each paint (`seconds`, `level`, `ended`), joined by `finish` |
| FFmpeg stderr reader | `ffmpeg::run` | joined |
| test socket | `test_hook::start` | |

All results come back with `cx.sender()` closures run on the UI thread with `with_app(h)`.

## State (`ui::App`)

`screen` (Start/Edit), `dialog` (Export, Help, Settings, RemoveTrack), `project`, `file`, `history`, `dirty: Option<Instant>`, `selected` (clip ids), `media_sel`, `playhead` (frame), `tools` (FFmpeg state), `importing`, caches (`thumbs`, `strips`, `waves`, `cache`), `grabber`, `player`, `shuttle`, `drag` (Scrub, Move, TrimL/R, FromBin, Slider, Handle, ZoomBar), timeline view (`zoom` px/frame default 3, `tl_scroll`, `tl_vscroll`, `tl_rows`), `edit_for` (field being typed: "text" or "name"), `typing`, `export`, `export_ctl`, `generation`, `lang_menu`, `track_menu`.

## Edits, undo, save

- `App::edit(f)`: clone, run, if changed `history.push(before)` + `changed()`.
- Drags change `project` live from a saved `before` and `commit(before)` on release (moves commit only if something changed; a refused move says "No room there").
- During a drag `App::project` is only what is shown; `Drag::before` is the person's project: that one is saved, and what a thread brings for the project (`imported`, `found_media`) waits in `App::later` until the mouse lets go (`do_later`, from `end_drag` and `cancel_drag`).
- A drag whose release never comes (`Handler::drag_lost`) ends as with Esc. Leaving the project (`may_leave`) puts back what is held first.
- Typing: first change of a session commits, later ones only `changed()` (one undo step per typing session; `typing` reset when the field closes or another opens).
- `changed()`: `dirty = now`, drop selected ids that vanished, stop playback (playhead kept).
- Autosave: `tick` → `save_now` when `dirty` is older than 1.5 s. Also on home, open, new, export start, Ctrl+S, close.

## Painting (`panels.rs` `paint_all`)

Each frame: `advance_play` (moves the playhead from the player or shuttle), then start screen or editor layout (timeline 44 % of the height clamped 250..480 at the bottom; bin 300 left; properties 320 right; preview in between; padding 16, gap 12), title bar, caption buttons, dialog, language list, track menu, toast, then `place_edit` (the single Win32 edit box over the active field). Hit rectangles rebuilt each paint; later wins.

## Shutdown (`Event::Close`)

Put back what the mouse holds, stop playback, `Ctl::abandon(3 s)` on a running export (deletes the half-made file), `save_now`, `Settings::save`, drop the grabber (its threads end on the stop flag).
