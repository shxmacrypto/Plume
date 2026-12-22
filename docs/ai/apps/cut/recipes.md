# cut: recipes
Read this when you are about to make a usual change in Plume Cut and want every place to touch.

Paths start at `apps/cut/src/`. After a change: `cargo test -p plume-cut` (with `PLUME_TOOLS_DIR` pointing at a copy of FFmpeg to run the FFmpeg tests), `python tools\versions.py bump cut patch`, `python tools\ai_docs.py maps`.

## Add a clip property (a slider)

1. Field in `model::Clip` (the struct is `#[serde(default)]`; add the default in `impl Default for Clip`) so old projects open.
2. `ui::Prop` variant; `Prop::range` (lo, hi, default), `Prop::label`, `Prop::show`; `props::get` and `props::set`.
3. Show it in `paint_clip_props` under the right `Tab` (through `sliders`).
4. Export: use it in `render::plan` (picture chain or sound chain). Preview: use it in `ui/panels.rs` `compose` (or `draw_text_layer`) so paused frames match the export.
5. If the value must survive a split, check `Project::split` (fades and transitions are reset on purpose).
6. Test: a case in `render.rs` tests that the graph contains the filter.

## Add a text animation

`model::Anim` variant + `Anim::ALL`; `render::text_motion` (preview) and `text_fades` / `motion_expr` (graph) with the same curve; the label list in `paint_clip_props` (Motion tab); test `text_motion_matches`.

## Add a transition kind

`model::TransKind` variant; `Project::span` (which windows it sets); `Project::layers` (alpha/black for the preview); `render::plan` picture fades and sound `afade`; bin tile in `paint_trans_presets` and the `trans` chip arrays (`props.rs` `chip`, `timeline.rs` `act` `TransPreset`).

## Add a track kind

`model::TrackKind` variant: `visual`, `sound`, `accepts`, `family`; placement in `Project::add_track`; `timeline::row_h`, `kind_color`, `ui::track_label`; `render::plan` (picture loop skips non-visual, sound loop treats Music separately).

## Add an export choice

`settings::Settings` field (default) → `App::spec` / `export::Spec` → `render::plan` (`Target::File`) or `render::venc` → segmented control in `paint_export` with a `Chip` key handled in `App::chip` (save settings).

## Add a setting

Field in `Settings` with default; control in `paint_settings` (dialog height in `paint_dialog`); handle the `Chip`/`Toggle` and `self.set.save()`.

## Add a keyboard shortcut

`App::key` in `ui/mod.rs` (raw virtual-key codes), and a row in `paint_help` (array length).

## Add an interface text

English in code through `i18n::tr`; French in `i18n.rs` `french_of` (test `every_text_has_its_french` fails otherwise); other languages through the translation tools. Messages built elsewhere (FFmpeg, model errors) go through `i18n::tr_dyn`.

## Change the FFmpeg version

Follow `apps/convert/src/tools.rs`: the URL and SHA-256 must be the same in Convert, Cut, Music and Web (a Convert test compares them).

## Mistakes people make

- Changing `self.project` without `App::edit` / `commit`: no undo step and no autosave.
- Adding a filter only to the export and not to `compose`: the paused preview no longer matches.
- Putting user text or paths inside the graph string: texts are pictures of the run folder (`Plan::titles`), paths are separate arguments.
- Reusing a media id: ids must keep growing (`History` keeps `next_id`), because caches are keyed by media id.
- Forgetting `check_transitions` after a new kind of move.
