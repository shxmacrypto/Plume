# web: recipes for usual changes

Read this when you add a setting, a message, a page function, a panel or internal page, a shortcut, a text, a tab field, a file, or move the uBOL pin.

## Add a setting

1. Add an item to `src/settings.json` `items`: `k`, `s` (section), `t`, `d` or `dm` (both modes), `p` parent, `o`/`min`/`max`/`step`/`u`, `net` if it contacts the network, `rs` if it needs a restart, `free` if shown without a parent switch. `settings::tests::registry_is_valid` checks it.
2. The generic renderer in `src/ui/settings.js` draws it (unless `ui: 0`); add its label texts (`TXT.en`/`TXT.fr` and translations, see the project's i18n guide).
3. Read it where needed: Rust `self.cfg["key"]`, interface `C().key`, a page through `App::cfg_script` + `guard::page_cfg_for` + `src/page_cfg.js` or `guard::page_cfg_code` (all three, and `tests/page_cfg.test.js` / `guard` tests).
4. Immediate effect beyond the interface: add a branch in `App::cfg_effect` (and in `cfg_effect_all`'s list if a mode change must re-apply it). Prefix-based branches exist (`ram*`, `lite*`, `prefetch*`, `sleep*`, `peek*`, `gest*`, `nav*`, `pw*`, `batt*`) — a new key with such a prefix gets those effects too.
5. Mistake to avoid: a key outside the registry is never reset or defaulted; a new registry key appears in old profiles only through `settings::migrate` (automatic).

## Add a message from the interface

1. `send('my-msg', {…})` in the interface.
2. Handle it in `App::on_ui` or the chain (`on_ui07`, `on_ui07b`, `on_ui_site` for `si-*`, `on_ui_look`, `on_ui_tools`); an unknown name is silently ignored.
3. Answer with a global function called by `self.js(&format!("fn({})", json!(…)))`; never format user text into JS without `json!`.
4. Document it in [messages-ui.md](messages-ui.md).

## Add a message from web pages

1. Post from page.js (`post({c: …})`).
2. Decide the gate in `App::on_page`: add to the gated list if it acts beyond the page; or require an `asks.ask(tab, "x")` before and `asks.take(tab, "x", limit)` in the handler.
3. Handle it in `on_page_cmd` or the chain (`on_page07` → `on_page07b` → `on_page_tools`). Validate every field (length, type) as `guard` does.
4. Frames: add to `frames::accepted` only if a frame must use it, and update its test.
5. Mistake: trusting `uri` from the body; use the `uri` argument (from WebView2).

## Add a function Rust calls in pages

Add it to the frozen `window.__plume` object in page.js and call it with `eval_tab(i, "window.__plume&&__plume.fn(…)")`. For PiP-like needs of a user gesture, use `eval_gesture` (CDP). Overlays go in a closed shadow root.

## Add an internal page `plume://name` or a module

In a `feat_*.js`: `FX.pages.name = { title, body(q), actions?, open?, close?, search?, wide? }`; menu rows `FX.menu.push((x, web) => row(...))`, actions `FX.act[m]`, clicks on `data-f` `FX.click[k]`, settings buttons `FX.set[a]` (registry `btn` with `a: "page:name"` opens the page). Add the file to `UI` in `build.rs` in the right order.

## Add a keyboard shortcut

Fixed: `accel` in `src/main.rs` (VK codes) with a `Cmd` variant handled in `App::cmd`. User-editable: a `key` setting, then `App::sync_keys` (and `cfg_effect` list for its keys).

## Add a field to the tab state

`Tab` struct + `Tab::new`, `push` (short key in `tabs[]`), session `save`/restore in `main` and `open_window` if it must persist, `tabExtra`/`renderTabs` in the interface.

## Add a file in the data folder

Write through `tabs07::save_json` (atomic) or `.tmp` + rename. Add its name to `setup::OWN_FILES` (and the `.tmp` name) or `OWN_DIRS`, or `setup::tests::every_file_the_browser_keeps_in_the_plume_folder_is_on_its_list` fails.

## Add a network call

Only behind a setting marked `net` or an explicit action; list the address in [interfaces.md](interfaces.md), the app README and the website (project rule). Use `update::http_get` (or WinINet in `media.rs`) from a worker thread and return with `Ev::Do`.

## Move the uBlock Origin Lite pin

Change `ubol::VERSION` and `ubol::SHA256` (the value GitHub publishes for the `.chromium.zip`, verified by downloading). Existing copies added by Plume are staged at the next run and swapped at the following start. Bump the app version (`python tools\versions.py bump web patch`).

## Add a search engine

Append to `search::ENGINES` (key, template with `%s`), the interface's list in `ui/feat_search.js`, and the `search` options; keep old keys stable (old versions fall back to Google on unknown keys).

## Change the ad list

Edit `assets/adlist.txt` (one domain per line, `#` comments). It is packed at build time.
