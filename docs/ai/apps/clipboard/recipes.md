# clipboard: recipes

Read this when you make a usual change: a setting, a kind of sensitive copy, a clipboard format, a panel key, a text.

## Add a setting

1. `Settings` field and its default in `impl Default` (`src/settings.rs`); old files get the default through `#[serde(default)]`.
2. A row in `paint_settings` (`src/ui/settings_view.rs`): `self.switch(…)`, `self.choices(…)`, or a list: a `MenuOf` in `src/ui/menu.rs`.
3. The arm in `App::toggle` or `App::choose` (`src/ui/mod.rs`); both go through `App::change_setting`.
4. If something must follow the change (re-register, reseal, prune, reclassify), add it to `App::settings_changed`, which compares with the old settings and saves.
5. Texts with `tr("…")`; French in `french_of` in `src/i18n.rs` (test `all_translated`).

## Add a sensitive kind or a key prefix

- A new token prefix: one line in `PREFIXES` of `detect::is_key` (and raise the array length). Add positive and negative cases to the tests of `src/detect.rs` (`keys`, `normal_texts_are_left_alone`).
- A new kind: `Secret` variant, a `Wanted` field and `Wanted::allows`, a `hide_*` setting and `Settings::wanted`, `detect::detect`, `paint::secret_label` and `paint::secret_icon`, `Item::label` (search words), a settings row.
Mistake: matching common code or paths; check against `normal_texts_are_left_alone`.

## Keep a new clipboard format

1. Register it in `clip::formats()` (`Formats`).
2. Read it in `clip::content` at the right priority (files, then text, then pictures) with a size bound.
3. Carry it in `Captured` and `Item` (a new optional field; `#[serde(default)]`).
4. Write it back in `Model::put_item` / `clip::write_ex` (`Put`).
5. If it can hold secrets, handle it in `Store::for_disk` and on reclassify.

## Add a line to the right-click menu

`menu::item_lines`: `Line::new(words, Hit::…)`, the `Hit` being one `App::act` already does. Update `what_a_right_click_offers` in `tests/ui/test_clipboard.py`.

## Add a panel key

`Panel::key` (keys) or `Panel::char` (characters); update the footer text and the panel doc comment.

## Add a page or a sidebar entry

`Page` variant, the list in `paint_sidebar`, `paint_header` title/subline, the dispatch in `paint_all`, and `go` in the test hook.

## Change the history format

Add fields with defaults only. A renamed or removed field breaks older versions reading a newer file (they would set it aside as `.bad`, not lose it). Keep `hash` stable: it is saved.

## Version

Bump `apps/clipboard/Cargo.toml` (`python tools/versions.py bump clipboard patch`).
