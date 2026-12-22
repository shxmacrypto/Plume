# mail: recipes

Read this when you make a usual change to Plume Mail: a text, a setting, a toolbar button, a shortcut, a menu line, a dialog field, a provider's advice, or something the engine must do.

## Add an interface text

1. Add a field to `Strings` in `src/app/i18n.rs` and fill it in `EN` and `FR` (both, or it does not compile).
2. Other languages: follow the global translation guide under docs/ai/global (the JSON under `tools/i18n/<language>/mail.json`, then regenerate `i18n_more.rs`). Never edit `i18n_more.rs` by hand.
3. Use `s.fill(template, &[..])` for `{}` placeholders and `s.count(n, (one, many))` for counts.
A new text is easier in `src/app/words.rs`: a field added to `Strings` does not compile until the generated tables have it.
Explanations, error texts and the newer labels live in `src/app/words.rs` as `pair(fr, "English", "Français")` literals so `tools/i18n` finds them; their translations go to `words_more.rs` (generated).

## Add a setting

1. `Settings` field, default in `Settings::load`, read from `settings.json`, write in `Settings::save` (only when set by the user if it should otherwise follow Plume).
2. A row in `paint_settings` (`src/app/settings_view.rs`): `Id::Toggle(key)` or `choice_row` with `Id::Choice(key, k)`, handled in `settings_click` (save, then apply).
3. Expose it in `test_hook::state` if tests need it.
Mistake: writing the key always; then Plume-wide changes stop applying.

## Add an action on messages

1. A variant in `Id` (`src/app/mod.rs`), its name and keys in `App::hint_of`.
2. Its place in the groups and in the order of usefulness of `paint_actions` (`src/app/view.rs`), and an `Item` in `message_menu`.
3. Handle it in `App::click`. If it also applies to a message that is not open, give its `uid` through an `Action`.

## Add a keyboard shortcut

`App::key` (main window) or `App::field_key` (dialogs). Return `false` for keys you do not handle so the window keeps default behaviour. Add it to the README key table and to [ui.md](ui.md).

## Add a field to the compose dialog

`ComposeForm::fields` is a fixed array: grow it, update `COMPOSE_ORDER`, `sheet_lay` (`Sheet::Compose`), `field_box`, `paint_sheet`, `save_draft`, `sheet_ok`, `edit_draft`, `keep_unsent` / `bring_back_unsent` (keep reading older `message.json` with fewer fields, as Bcc did) and `test_hook::state`.

## Add advice for a provider

1. Provider in `mail-core` (`Kind`, servers, page) — see [mail-core recipes](../../crates/mail-core/recipes.md).
2. A branch in `words::advice` (title, steps, button, field label) and, if useful, in `words::refused`.
3. `every_provider_is_explained_in_both_languages` must pass; add a case to `test_first.py`.

## Make the engine do something new for the window

1. `Command` / `News` in `crates/mail-core/src/engine.rs` (see mail-core recipes).
2. Send it from the UI with `self.boxes[b].engine.send(...)`.
3. Handle the news in `App::on_news`; always look the account up with `find(&self.boxes, &account)` so a stale thread is ignored.

## Add a background job in the UI

Spawn a thread, then `self.win.sender().send(move |h, cx| { if let Some(app) = h.as_any().downcast_mut::<App>() { ... } })`. Store something in the state that tells whether the answer is still wanted (an id, the domain) and check it on arrival.

## Add a test-hook command

A branch in `exec` (`src/test_hook.rs`), a method in `tests/ui/mail.py`. Keep it on `127.0.0.1` and behind the `test-hook` feature.

## Change a version

Any change under `apps/mail` needs a higher `version` in `apps/mail/Cargo.toml` (`python tools\versions.py bump mail patch`); a change in `crates/mail-core` that should reach users needs a bump of `plume-mail`.
