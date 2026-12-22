# apps/notepad: recipes

Read this when you are about to make a usual change to Plume Notepad and want every place to touch.

After any change: `python tools/versions.py bump notepad patch`, `cargo test -p plume-notepad`, clippy, then update these documents.

## Add a setting

1. Field + default in `store::Settings` (`#[serde(default)]` keeps old files loading; clamp numbers in `Settings::load` if needed).
2. A `Row` in `App::paint_settings` (`Row::Switch(name, label, sub, on)`, `Row::Choice(name, label, labels, index)`, `Row::Button`, `Row::Drop`).
3. Handle it: `App::toggle(name)` / `App::choice(name, i)` / `App::button(name)` (`src/ui/settings_view.rs`), through `App::change_setting(|s| …)` so it is saved and the view, theme, font and pads follow.
4. If the editor uses it, apply it in `App::apply_view` / `App::rebuild_font`.
Mistake: labels in `Row` are English keys translated at paint time; a new label needs its translations (see below).

## Add a toolbar button or a "…" menu item

Tool bar: a `Tool` variant, its icon in `tool_icon` (icons in `src/ui/draw.rs`), its word and shortcut in `tool_words`, its group (and its place among those that get a word) in `paint_tools`, its action in `App::tool`. Menu: an item with a new id in `App::more_menu` and its arm in `App::menu_command` (the test socket's `menu` uses the same ids).

## Add a shortcut

An arm in `App::key` before the editor gets the key (return handled), or in `Editor::key` if pads should have it too.

## Add an encoding

`Encoding` variant, `ENCODINGS`, `label`, `key`, detection in `decode_page`, decoding in `decode_as_page`, encoding in `encode_with`; status-bar menu ids are `100 + k` and `200 + k` with `k < ENCODINGS.len()` (update the ranges `100..=104`, `200..=204` in `App::enc_menu`). Tests in `src/codec.rs`.

## Add a dialog

A `DialogKind` variant, build a `Dialog { kind, title, text, buttons }` (kind 0 secondary, 1 primary, 2 red; the last is the Enter default), handle indices in `App::dialog_choose`.

## Change something written in the registry

Write it as a plan in `src/registry.rs` (`Op` list) and its undo in the `on = false` branch; apply it on a `Root::test` in a unit test; make `--unregister` (`main::unregister`) undo it; keep `plume_defaults::NOTEPAD` and the launcher's IFEO check in step if the ProgID, extensions or Debugger form change.

## Add a test-socket command

An arm in `run` (or `pad_cmd`) in `src/test_hook.rs` and a line in its header comment and in [interfaces.md](interfaces.md).

## Add an interface text

`tr("English")` in the code; French in `src/i18n.rs`; other languages through the project's translation tools; never edit `i18n_more.rs` by hand.
