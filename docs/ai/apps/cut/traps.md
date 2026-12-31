# cut: traps
Read this when something in Plume Cut looks wrong or odd before you "fix" it, or before a change that might break an invariant.

Paths start at `apps/cut/src/`.

## Invariants

- **Clips of a track are sorted by start and never overlap.** Every edit in `model.rs` checks with `Project::fits` and re-sorts; moves are all or nothing.
- **Positions are whole frames.** Converting the frame rate goes through `Project::set_fps` (rounding then removing overlaps), and the playhead through `props::frame_at_rate`.
- **Ids only grow.** `History::undo`/`redo` keep the larger `next_id`; `project::from_json` raises it. Thumbnails, filmstrips, waveforms and frames are cached by media id; a reused id would show another file's pictures (test `undone_ids_are_never_given_again`).
- **The mouse may hold the project.** During a drag `App::project` is made again from `Drag::before` at each move: what is saved is `before`, and an answer that edits the project waits for the end of the drag (`App::later`), else the next move takes it away.
- **The disk is not asked on the window's thread** for a project: `project::load` and `project::card` run on threads (a network disk that is off answers after many seconds). `Hit::Recent(i)` is a place in `App::cards`, which does not move while the start screen shows.
- **Every file of the person is given with `ffmpeg::MEDIA`** before its `-i`.
- **Worker results check `generation`.** Media ids restart in every project, so `asset_workers` results from a project closed meanwhile are dropped.
- **The preview and the export must agree.** Paused frames are drawn by the window (`compose`, `draw_text_layer`, `preview::adjust`), playing and export by FFmpeg (`render::plan`). Ramps (the `fade` filters vs `Project::layers`), text motion (`render::text_motion` vs `motion_expr`) and placement (`render::place`) are shared or mirrored; change both sides together.
- **Nothing the user typed goes inside the filter graph.** Texts are pictures drawn by `title.rs`, numbers pass `render::n`; media paths are separate arguments.
- **Main track.** The first `TrackKind::Video` track is the main one (`is_main`); it can be neither removed nor duplicated (`ONE_MAIN`). A dip on it goes through black; on other tracks the picture fades.
- **Read a media through `source::input`, not `Media::path`,** wherever FFmpeg is given a file: a HEIC, a photo turned by its camera or one in Display P3 is read from its PNG. `source::look` must have run for it (`App::asset_workers`, `export::run`).
- **A command line stays short.** Windows takes 32 767 characters: a run holds at most 48 clips (`render::CLIPS`, `play_to`, `parts`). Never plan the whole of a project for a run without going through them.
- **A photo is read once and repeated by the graph** (`render::still`), never with `-loop 1`, which some picture readers do not know.
- **A sound is never read from its middle alone** (`render::LEAD`), else each cut has a small hole.
- **`setpts` drops what follows the point.** 1.333333 s at 30 frames a second is frame 39.99999: a clip moved without `round` (`render::moved`) comes one frame early and leaves a black one before the next cut; and what is laid over the film is enabled half a frame early (`render::since`). Test `a_film_made_in_parts_is_whole` looks at every frame.
- **The box of a text on screen is what was drawn** (`App::text_boxes`), so a click finds the text it sees.
- **Late answers are dropped**: `imported`, `found_media` and `asset_workers` compare `generation`.
- **An export never overwrites** (`reserve` creates the file) and never leaves a half-made file (deleted on error, cancel, and by `Ctl::abandon` at close).

## Decisions and their reason

| Decision | Reason (source) |
|---|---|
| FFmpeg for preview and export, not Media Foundation | same decoders and filters as the export, out of process, simple pipes (`preview.rs` module comment) |
| Paused preview = one exact frame per clip composed by the window | handles and sliders answer at once (README) |
| Newest frame request replaces the queue (`Grabber::want`) | scrubbing never queues up (module comment) |
| Sound clock paces the pictures while playing | `Player::elapsed` uses waveOut's played bytes; without sound, the PC's clock from the first picture (`Player::tick`), as FFmpeg may be long to start |
| Each FFmpeg run in its own temp folder with `graph.txt` | nothing needs escaping (`render.rs` module comment) |
| Media paths saved relative and absolute | a project folder can be moved to another PC (`project.rs` module comment) |
| Paths on foreign shares or device paths never probed | opening a received project must not make Windows connect to a server and offer the sign-in (`trusted` comment) |
| FFmpeg pinned by SHA-256, checked in memory before writing | a different file is refused and nothing is written (`tools.rs` comments) |
| FFmpeg already in the tools folder is reused, never replaced | shared with other Plume apps (`tools.rs` module comment) |
| Hardware encoder failure retries on the CPU | `export::run` loop |
| No unsaved-changes question while saving works | projects save by themselves 1.5 s after a change; asked only when the file cannot be written |

## Looks wrong, is right

- `Media::path` and `Media::missing` are `#[serde(skip)]`: the file holds `rel` and `abs`; `path` is resolved on load.
- A missing media keeps its clips; they are simply skipped by the preview and the export.
- Splitting drops the right half's transition and fade in, and the left half's fade out: a cut in the middle must not fade.
- `sub_range` turns off a text's in-animation when the text was already on screen at the cut: playing from the playhead must not replay it.
- `plan_play` may start the FFmpeg run before the playhead and skip with `-ss`, to keep a transition or fade under way.
- `set_speed` changes the clip's length (it keeps the same moment of media); its model clamp is 0.1..10 but the UI offers 0.25..4.
- The export reserves "Name.mp4" as an empty file, then FFmpeg writes it with `-y`.
- One window only (`MARK`): files opened from Explorer or Plume Media go to the running window.
- The film is played without its sound while a voice is recorded: the microphone would hear it.
- `Take::lead`: the recording begins before the film moves; what comes before is skipped by the clip's `src_in`, not cut from the file.
- Hidden video tracks still give their sound to the export (only `muted` removes it).

## Windows quirks handled

- `WM_DROPFILES` point is physical pixels: divided by `cx.scale`.
- FFmpeg spawned with `CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS`.
- `Ctl::abandon` retries deleting the output for 3 s while FFmpeg still holds the file.
- waveOut buffers are unprepared after `waveOutReset` before closing.
