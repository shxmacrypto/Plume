# music: recipes for usual changes

Read this when you are about to make a common change to Plume Music and want every place to touch and the usual mistake. General rules: [AGENTS.md](../../../../AGENTS.md) (version bump, 11 languages, tests never touch the real PC).

## Before and after any change

1. `python tools\versions.py bump music patch` (Plume Music's own `version` in `apps/music/Cargo.toml`; `build.ps1` refuses an app folder that changed without it).
2. `cargo test -p plume-music`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets`.
3. `python tools\ai_docs.py maps` and `check`; update the file of `docs/ai/apps/music/` that describes what you changed.
4. New network address: say it in `apps/music/README.md` "What goes online" and on the website (rule 4 of AGENTS.md), and in [interfaces.md](interfaces.md).

## Add a setting

1. `src/settings.rs`: field in `Settings` (with a doc comment), default in `impl Default`. `#[serde(default)]` makes old files load. If an old key existed with another meaning, use `#[serde(rename = "...")]` with a new name (see `discord`).
2. Effect: read `self.set.<field>` where needed; if the engine needs it, send a `Cmd` in `App::settings_changed` (`ui/mod.rs`) and at start in `App::new`.
3. UI: `src/ui/settings_view.rs` `paint_settings`: a `SetRow::new(label, line, Ctl::…)` in the card of its group (`Ctl::Toggle(Hit::Toggle("name"), on)`, `Ctl::one(&[labels], chosen, "name")`, `Ctl::Slider("name", v, written)`, `Ctl::Buttons`); handle it in `settings_act` (`Hit::Toggle(name)` / `Hit::Choice(name, i)` match arms) or `set_slider`, then `settings_changed(cx)`.
4. Texts: English `tr("…")` with its French arm in `src/i18n.rs`, then `tools/i18n` (see `docs/ai/global/i18n.md`).
5. Test: a serde test in `settings.rs` (an old file without the field gets the default).
6. Mistake: forgetting `settings_changed` (not saved, engine not told), or a default that changes behaviour for existing users.

## Add a page

1. `View` variant in `ui/mod.rs`; sidebar entry in `ui/paint.rs` `paint_sidebar` (`navs`) if it is a main page.
2. Painting: a `paint_<page>` function (in `ui/views.rs` or a new `ui/<page>.rs` with `impl App`), dispatched in `paint_page`; `page_title` and `page_keys` if it lists songs (so Play, Enter and `ahead_tick` work).
3. Clicks: new `Hit` variants handled in `App::act` (`ui/views.rs`).
4. Test hook: add it to the `go` command's view names (`src/test_hook.rs`).
5. Mistake: forgetting `self.cards.clear()` / `rows_for = None` when the page's content changes (stale rows).

## Add a button or a menu entry

- Button: `self.pill` / `self.button` (words) or `self.icon_btn` (icon; its name in `App::name_of`): they draw, register the click and squeeze with Liquid glass (`liquid::squishy` lists what does not). Handle the `Hit` in `act`.
- Menu entry: `MenuAct` variant (`ui/mod.rs`), push `(tr("Label").into(), MenuAct::…)` in the menu builder (`track_menu`, `playlist_menu`, `sleep_items`, `lyrics_menu`…), handle it in the `MenuAct` match in `ui/views.rs`; its icon in `Line::of` (`ui/paint.rs`).
- Keyboard shortcut: `App::key` in `ui/mod.rs`, and the list in `settings_view.rs` "Keyboard shortcuts" and the app README.

## Add a lyrics source

1. A module in `src/lyrics/` returning `Vec<Found>` with an honest `fit` from `names::judge`.
2. Call it in `best_online` in the right order (timed same recording first) and in `others` (the chooser).
3. Base URL overridable in test builds (`PLUME_MUSIC_…`), and listed in README/interfaces.
4. Mistake: returning timed lyrics of another recording as `Match::Same`.

## Add a visualizer style

1. Name in `settings::VISUALIZERS`, label in `ui/settings_view.rs` `backgrounds()` (keep the index ranges used by `choice_row` slices `[..4]`, `[5..10]`, `[10..]` in mind).
2. Drawing function in `impl Res` in `ui/viz.rs` and its arm in `App::paint_viz`. Use `Motion` values so nothing moves in silence.

## Add a Jam message

1. Server: `jam-server/src/jam.js` `handle` (and a rate bucket kind), validation in `limits.js`; tests in `test/jam.test.mjs`; the README protocol table.
2. Client: `src/jam/proto.rs` (`Cmd` to JSON, `Server` parsing), `sync.rs` (state and actions), `ui/jam.rs` (UI).
3. Mistake: a field from other people used without cleaning (`proto::clean`) or validation (`good_yt`, `good_sc`).

## Add an import service

`import::service` (recognise the link), a reader returning `Found { name, cover, tracks, service, declared }`, `read` dispatch, `same_source` id rule, label in `ui/views.rs` (source line), `needs_match` in `App::start_import` if its songs must be found on YouTube Music, test with a fake server (`PLUME_MUSIC_…`).

## Change what is cached or deleted

Only in `cache.rs` (`value`, `plan`, `OneOffs`) and `ui/keep.rs` (`cache_protected`, `cache_snapshot`). New cache files must start with the song's cache name (`yt-…`, `sc-…`) so they are grouped and deleted with it. Never delete with `remove_file` a file that may be open: use `cache::delete_unused`.

## Add an interface text

English in `tr("…")`, French arm in `src/i18n.rs` (a text with several `{holes}` goes through `i18n::filled`, by name: a translation may move them; a test checks), `python tools/i18n/extract.py`, nine translations in `tools/i18n/<code>/music.json`, `generate.py`. Never edit `i18n_more.rs` by hand.
