# apps/launcher (Plume Launcher app): recipes
Read this when you make a usual change to Plume Launcher: a setting, a result source, a unit, a settings page, a text, a key.

## Add a setting

1. Field in `Settings` (`settings.rs`) and its value in `Default` (`#[serde(default)]` makes old files work).
2. A row in `SettingsApp::paint_content` (`settings_ui.rs`) with a `Control`; handle its `Hit` in `SettingsApp::click`, then `save()`.
3. If a source switch: add it to `ui::enabled` and the matching block of `ui::results`.
4. Texts: `tr("…")` + French in `i18n.rs` `fr` + translations (see `docs/ai/global`; never edit `i18n_more.rs`).
5. Test hook `set` works for any serde field automatically.

## Add a kind of result

1. Variant in `rank::Kind`; decide `remembered()` and `kind_bonus`.
2. Produce `Item`s in `ui::results` (score with `rank::score` on folded text), add its group cap.
3. `App::open_selected`: what Enter and Ctrl+Enter do; `kind_label`, its group in `group_of`, its actions in `actions::of` (the foot shows their keys), fallback icon in `draw_icon`.
4. Old `history.json` files must still parse: a new variant is fine; a renamed or removed one makes the whole file fail to parse, and `ui::load_history` then starts with an empty history.
5. A test in `ui.rs` like `sources_together`.

## Add a command of Windows

A variant of `commands::Command`, in `ALL`, `title`, `icon`, `words` (the words people type, in the 11 languages) and `run`. If it closes something, add it to `confirm()`. `run` must do nothing but `sys::test_note` in test mode.

## Add a unit or a word to the calculator

Units: add `(&[names…], Dim::X, size in base unit)` to `UNITS` in `calc.rs` (first name = shown name). Words of other languages: `UNIT_WORDS` keyed by that first name. A new separator: `INTO` (with spaces) or `INTO_CJK`. Add cases to `units` or the `lang_*` test, and to `other_languages_do_not_make_noise` if a short word could catch ordinary text.

## Add a Windows settings page

See [internals-settings-pages.md](internals-settings-pages.md) (all nine `MORE_WORDS` tables must get a line).

## Change the default shortcut

`Settings::default` `hotkey`. Existing users keep their saved value. Names accepted: `Hotkey::parse` / `key_name` in `sys.rs`.

## Add a site to those a new launcher knows

A line in `settings::SEARCHES` (`{q}`, `{lang}`). Only a new launcher gets it: the settings of the others hold their own list.

## Index another folder

Add the known folder id to `roots()` in `files.rs` and the folder list text "Desktop, Documents, …" in `settings_ui.rs`. The saved `files.bin` no longer matches the root list and is rebuilt at the next start.

## Mistakes people make

- Showing the box with `ShowWindow`: refused while `MAY_SHOW` is false; use `sys::place`.
- Doing slow work (COM shell calls, disk) on the UI thread: apps, icons and files each have a worker.
- Forgetting French for a new `tr(` string: `every_string_is_translated` fails.
- Testing with the real Alt+Space or Run key: use the test variables.
- Confusing this app with the installer in `launcher/` ([../../launcher/README.md](../../launcher/README.md)).
