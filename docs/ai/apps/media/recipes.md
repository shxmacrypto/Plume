# media: recipes
Read this when you are about to make a usual change in Plume Media and want every place to touch.

Paths start at `apps/media/src/`. After a change: `cargo test -p plume-media`, `python tools\versions.py bump media patch`, `python tools\ai_docs.py maps`.

## Add a photo or video extension

1. `image::PHOTO_EXT` or `image::VIDEO_EXT` (used by the scan, the sequence, drops, subtitles and "Open with").
2. `plume_defaults::MEDIA` in `crates/plume-defaults` (ProgID lists, `needs_codec` if Windows needs an extension) so default-app registration offers it.
3. If WIC cannot decode it, decoding fails with "no codec": nothing else to do. A format WIC writes and that should rotate in the file: add it to the `match ext(path)` in `image::rotate_file_with` and to `Format`.
4. Test `kinds` / `formats`.

## Add a setting

Field in `settings::Settings` with default (struct is `#[serde(default)]`; validate in `Settings::load` if it has a fixed set of values) → control in `ui/settings_view.rs` with a new `Hit` variant → its case in `App::act` (`ui/mod.rs`) calling `settings_changed` (saves and repaints) → use it. Add a `set` key in `test_hook.rs` if tests need it.

## Add a viewer button or shortcut

`Hit` variant → drawn in `ui/viewer.rs` (top bar `btn`, or the player's controls) → `App::act` → key in `App::key` (photos or videos branch) → the shortcuts text in `ui/settings_view.rs` (two translated lines).

## Add something remembered per file

`library::Store` field (`#[serde(default)]` comes from the struct attribute), keyed by `library::norm(path)` (lowercase). Save with `Store::save` after changing it. If it can grow without bound, bound it like `bound_resume`. Extend `take_missing` so a held file's values are merged.

## Add a library page

`Page` variant → `App::refresh_list` (which items) → sidebar entry in `ui/library_view.rs` → `test_hook` `go` page name.

## Add a context-menu action

`MenuAct` variant → `App::context_menu` (which element) → `App::menu_act`.

## Add an interface text

English in code through `i18n::tr` / `fill`; French and the other languages through the translation tools (see the global i18n docs). Never edit `i18n_more.rs` by hand. Month names: `i18n::month_year`.

## Mistakes people make

- Writing a user's file without the temp-file-then-check-then-rename pattern of `rotate_file_with` (a failure must leave the original untouched).
- Forgetting to drop the thumbnail (`thumbs2\<key>.jpg`, `bitmaps`, `thumb_px`, `thumbs`) after changing a file whose date is kept: the key does not change by itself.
- Using a result from a worker without checking it is still current (`vgen`, same open path, same scan `Progress`).
- Making a sound in tests: always go through `App::sound` / `settings::sound_allowed`.
- Reading the user's real Pictures/Videos in tests: set `PLUME_MEDIA_DIR` (and `PLUME_MEDIA_LIBRARY` for the folders).
