# apps/drop: recipes
Read this when you make a usual change to Plume Drop: an endpoint, a setting, a window text, a page text, a file type, a history action.

## Add an API endpoint

1. Add the `(method, path)` arm in `Hub::route` (`hub.rs`) **after** the code/device/key checks, inside the `Allowed && Proof::Key` branch unless it must work before the OK (only `hello` and `poll` do).
2. Bodies: `http::read_body(body, req, max)` with a small max, or stream with `body.take(len)` for files. Answer with `http::json` (status word in `"status"`).
3. If the window must know: add a `HubEvent` variant and handle it in `App::on_hub`.
4. If phones must see a change: `Inner::bump()` then `Hub::changed()`.
5. Call it from `src/web/app.js` with `headers()`; handle 401 (`setStatus('badcode')`) and 403 `rekey` (`startOver`).
6. Add a wire test in `hub_wire_tests.rs` (real HTTP), including what a stranger without the code or key gets.

## Add a setting

1. Field in `Settings` (`settings.rs`) with its default (`#[serde(default)]` keeps old files working).
2. A row in `paint::paint_settings` (`setting_row` + a switch or button) and an `Id` in `ui/mod.rs`; handle it in `App::act`, then `settings.save()`.
3. If the server needs it, a setter on `Hub` (like `set_folder`).
4. Test hook `set` lists its keys by hand: add it there if tests need it.

## Add a window text

Write it in English with `tr("…")`; add the French in `i18n.rs` `tr`'s match; regenerate the nine other languages with the project's i18n tools (never edit `i18n_more.rs` by hand). Holes are `{}`, filled in order by `fill`.

## Add a phone page text

Add the key to `TEXTS.en` and every other language in `src/web/app.js` (same `{holes}`), use it as `L.<key>` with `textContent`. `phone_page.test.js` fails if a language misses it or leaves it in English.

## Show another file type as a preview / play it

`util::mime` (content type) and `util::is_image` (inline preview on the phone). Keep `nosniff` in mind: the type must be right.

## Add a history action

In `paint_history`, add `(label, Id::X(e.id))` to the `acts` match for the right (dir, kind, state); add `Id::X(u64)` and its arm in `App::act`.

## Mistakes people make

- Putting the code, id or key in a URL (history, logs, Referer): headers only.
- Using `innerHTML` with text from the PC or a phone in the page.
- Writing a received file directly under its final name (overwrites, half files): go through `receive`.
- Holding a file or folder in memory: stream it.
- Forgetting `Hub::changed()` after a change phones must see: their long polls wait 20 s.
