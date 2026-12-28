# suite: recipes

Read this when you make one of the usual changes to Plume Suite; each lists every place to touch.

## Add an app to the suite

1. `src/apps.rs`: `App` variant at the end, `COUNT`, `ALL`, `INFO` (key, name, program, shortcut), `SHOWN` and
   `list::GROUPS` (its place in a group, the same order in both), `list::what` (two or three words, EN + FR), `needs()` / `defaults()` if it applies.
2. `src/ui.rs` `LOGOS`: its 256 px PNG in `assets/brand/` at the same index (the suite logo stays last).
3. `src/i18n.rs`: `desc` in EN and FR; the other languages through `tools/i18n` (see the global i18n document).
4. `src/pages/autostart_core.rs` `TABLE` (in `ALL` order; test `table`), `src/pages/moving_core.rs` `TABLE` or
   `NOTHING` (a test requires one), the French of their texts in `src/pages/i18n.rs`, `src/pages/today_core.rs` `PUBLISHERS` if it writes `today.json`,
   `src/stale.rs` `NEVER_FORCE` if it must never be killed, `src/tools.rs` `has_tools` if it needs FFmpeg/yt-dlp.
5. `crates/plume-update/src/catalog.rs` `KEYS` and `src/startup.rs` `STARTERS` (tests compare them; the installer
   in `launcher/` has its own copy of names: its test compares too).
6. The installer must carry it (launcher area) and `build.ps1` must put it in `apps.json`.
7. `tests/test_setup.py`: `NEW` and `COUNT`. All the places, outside the hub too: [new-app](../../global/new-app.md).
Mistake: another place in one of the per-app arrays: they are indexed by `app as usize`. A missing item does not compile; a wrong order is only seen at run time (another app's logo or text).

## Stop updating an app

1. `src/apps.rs` `RETIRED`: add it, and move it to the end of `SHOWN`, in the same order; take it out of `list::GROUPS`.
2. `tools/versions.py` `RETIRED`: its last version (publish that version first, or in the same release).
3. README (its line of the table goes to "No longer updated"), its own README, the changelogs, the website.
Leave it in every other table, in the installer and in `apps.json`: whoever has it must still be able to open, repair,
move and remove it, and Plume Suite never takes an installed app away.

## Add a setting shared with every app

Write it with `pages::set_setting(key, value)` (null removes; keep "default = key absent"), read it in the apps
through `plume_ui` (look or lang). Add it to Move's `suite` line only if it lives in `Suite\settings.json` (it does
automatically: the line carries the whole file). Document the key in [data.md](data.md).

## Add a place (button) to a Settings page

Pick a free number in the page's constants, draw with `hub.page_button(c, rect, label, primary, Some(n))` or
`hub.toggle(…, n)`, handle `n` in the page's `act`. For a confirmation: `hub.ask(text, ok_label, danger, n2)` and
handle `n2`. Long work: take `hub.win.sender()`, spawn a thread, come back with `pages::later::<Page>(&sender, k, f)`.
If it runs an installer, take `apps::installer_turn()` and refuse while `hub.installing()`.

## Add a window text

Main texts: a field in `Strings` (`src/i18n.rs`) with EN and FR, then the generated languages. Page texts: write
`tr("English text")` and add `"English text" => "French"` in `src/pages/i18n.rs`; other languages through
`tools/i18n/<code>/suite-pages.json` and the generator (never edit `i18n_more.rs`). Placeholders `{app}`, `{v}`…
are filled with `fill`.

## Change the update flow

Steps are in `run_update` (`src/ui.rs`), injected so `an_update_only_goes_to_the_version_offered_and_never_down` can
test them; keep "the API tag must equal the offered tag and be newer" and "keep the previous installer only after a
successful install". Network and hashing live in `plume-update`.

## Make an app "Broken" or fixed

Add or remove its line in `apps::BROKEN` with a `Strings` field for the reason (EN, FR, generated languages); the
test `broken_reason_follows_the_language` checks translations exist.

## Add a file kind to Move

Edit the app's `AppData` in `moving_core::TABLE`: `include`/`exclude` patterns, `locked` for anything sealed by
Windows (DPAPI, Hello), `tied` if it must move aside with the data, an `Extra` for optional bulky data, `cache` for what the app
makes again by itself, `stays` for what a restore must leave alone. Old
`.plumepack` files are checked against the new table when opened: removing a pattern makes older files that carry it
`Damaged` (moving it to `cache` does not).

## Add a what's new field

`news::parse` (schema stays 1; older hubs ignore unknown keys), `Manifest`/`Item`, drawing in `screen.rs`, and the
authoring README in `docs/whatsnew/`. Keep every `docs/whatsnew/<version>` folder: installed versions read them.

## Add a test-hook command

`src/test_hook.rs` match on `cmd["cmd"]`, document it in the file's top comment; state for tests goes in a
`state()`/`*_json()` function marked `#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]`.
