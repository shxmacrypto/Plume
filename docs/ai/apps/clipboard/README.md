# clipboard: card

Read this when you start any work on Plume Clipboard: what it is, where each thing lives, which file to read next.

Plume Clipboard is a clipboard history: text (with HTML/RTF), links, pictures and file lists, pins, snippets with triggers, and a panel (Ctrl+Shift+V) that pastes into the previous app. Sensitive copies are masked, sealed and short-lived; private content is never read.

- Program `plume-clipboard.exe`, crate `plume-clipboard` (`apps/clipboard`), window mark `PlumeClipboardWindow`, two windows (main + popup panel) sharing one `Model`, tray icon, Run value `Plume Clipboard`.
- Data `%LOCALAPPDATA%\Plume\Clipboard\` (`history.dat` or `history.json`, `images\`, `settings.json`); `PLUME_CLIPBOARD_DIR` overrides.
- Threads: UI (both windows, capture, model), "history saver", one worker per copied picture, test socket in test builds. No network.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| what is captured or refused | `src/clip.rs` (`read_open`, `is_private`), `App::read_clipboard`, `Settings::refuse` | [capture and paste](internals-capture-and-paste.md) |
| pasting, the panel shortcut | `Panel::pick`, `src/input.rs`, `src/hotkey.rs` | [capture and paste](internals-capture-and-paste.md) |
| pictures | `src/image.rs`, `App::ingest` | [capture and paste](internals-capture-and-paste.md) |
| sensitive detection and handling | `src/detect.rs`, `Store::for_disk`, `ui::Reveal` | [sensitive](internals-sensitive.md) |
| history format, limits, search, saving | `src/store.rs` (`Store`, `Saver`) | [store](internals-store.md) |
| reading the text of a picture | `src/ocr.rs`, `Model::read_picture`, `App::text_read` | [capture and paste](internals-capture-and-paste.md) |
| pasting several lines together | `Store::together`, `Model::put_together`, `Panel::pick_marks` | [capture and paste](internals-capture-and-paste.md) |
| the site a copy comes from, HTML as text | `src/page.rs`, `clip::site` | [capture and paste](internals-capture-and-paste.md) |
| the limits of the history | `settings::Limit`, `Store::staying`, `App::limit_to`, `App::limit_row` | [store](internals-store.md), [ui](ui.md) |
| a menu (right click, lists of the settings) | `src/ui/menu.rs` | [ui](ui.md) |
| a copied colour | `src/color.rs`, `paint::swatch` | [ui](ui.md) |
| the name and icon of the source app | `src/origin.rs`, `Model::origin` | [ui](ui.md) |
| a setting, a path | `src/settings.rs` | [data](data.md) |
| start-up, hooks, timers, quit | `src/main.rs`, `src/model.rs` | [architecture](architecture.md) |
| a page, a key, the panel's look | `src/ui/paint.rs`, `src/ui/settings_view.rs`, `src/ui/panel.rs` | [ui](ui.md) |
| command line, env vars, test socket | `src/main.rs`, `src/test_hook.rs` | [interfaces](interfaces.md) |

## Other files

[features](features.md) (everything visible, with defaults), [recipes](recipes.md) (usual changes), [tests](tests.md), [traps](traps.md).

## Worst traps

1. Never read content marked private; keep the private check first in `read_open`.
2. Plume knows its own writes by the clipboard's owner: write only through `clip::write_ex` with the main window, or Plume captures its own pastes.
3. Never overwrite a history or settings file that failed to load (`.bad`, `hold`).
4. Sensitive text must stay sealed on disk, masked on screen, out of search and logs.
5. `store::hash` is persisted: do not change it.
6. Of a page's address only the site may leave `clip::site` and `page.rs`.
