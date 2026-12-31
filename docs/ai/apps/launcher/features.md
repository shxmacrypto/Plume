# apps/launcher (Plume Launcher app): features
Read this when you need everything the Alt+Space search box does for the person, which code does it, and its limits and defaults.

Paths start at `apps/launcher/src/`. `App` is `ui.rs`.

## Sources of results (`ui::results`)

| Source | Setting (default on) | Code | Limits |
|---|---|---|---|
| Calculator | `calc` | `calc::eval` | always first (score 1,000,000), one large row; shown cut to six decimals with "≈" (`calc::short`), the whole value copied on Enter ([internals-calc.md](internals-calc.md)) |
| Apps | `apps` | `apps::load` (Start menu `.lnk` of user then all users, depth ≤ 6; then `shell:AppsFolder`) | name matched with `rank::score`; at most 8 app rows; shortcuts named like uninstall/readme/licence/website/help/documentation skipped (`apps::unwanted`); Apps-folder entries ending `.txt .chm .url .htm .html .pdf .rtf` or starting `http` skipped; each app once, even when Windows shows it under another name than its shortcut's ("File Explorer" / "Explorateur de fichiers"): the shown name is the interface's, both are searched (`merge`, `App::also`) |
| Open windows | `windows` | `open_windows::list` when the box comes up | title or app's name, at most 5; Enter brings the window forward; windows without a taskbar button, on another desktop or the launcher's own are left out |
| Commands | `commands` | `commands::search`: Lock, Sleep, Hibernate (if the PC can), Turn off the screen, Sign out, Restart, Shut down, Empty the Recycle Bin | at most 3; words of the 11 languages whatever the launcher's; Sign out, Restart and Shut down show "Restart now / Cancel" first, on Cancel; Windows asks for the Recycle Bin |
| Windows settings pages | `settings` | `pages::search` (67 `ms-settings:` entries in `PAGES`) | at most 5 rows ([internals-settings-pages.md](internals-settings-pages.md)) |
| Files and folders | `files` | file index (`files.rs`) | user folders only; query ≥ 2 characters; hits by name and the most recent ones; at most 10 rows; +25 for files changed in the last 7 days ([internals-file-index.md](internals-file-index.md)) |
| History picks matching the query | any source on | `History::picks` | shown even before the file search answers |
| A place typed whole | `files` (paths), `web` (addresses) | `typed::place` | first (score 900,000): `C:\…` or `%VAR%\…` that exists on a local drive (network drives left out: they could make the box wait) → folder or file; a host with a known ending (`typed::ENDINGS`), an IPv4 address, `.local`, `.lan`, `localhost` or `http(s)://…` → "Open example.com" in the browser |
| A short name of one's own | that of the result's kind | `History::names` | typed whole: first (score 2,000,000, before a calculation); begun: at least 880. It shows on the result as a chip |
| A site searched by its short name | `web` | `typed::site`, `Settings::searched` | "yt cats" → "YouTube · cats", score 860: an app whose name begins so stays before it. The short name, a space, then words; `yt` alone is an ordinary search |
| Web search | `web` | `Settings::search_url` | always the last row when the query is not empty: "Search the web for "q"" with the engine name under it |

Overall at most 24 rows before the web row. The best result stays first ("Best match"), the others are grouped by kind, the group of the best of them first. The letters that made a name match are in the accent colour (`rank::marks`). Empty box: what is pinned under "Pinned", all of it and in the order it was pinned, then recent picks under "Recent", 8 lines in all (`History::recent`), only of enabled kinds. Clearing the history keeps what is pinned. Ranking: [internals-ranking.md](internals-ranking.md).

## Actions

| Action | Key / mouse | Code | Result |
|---|---|---|---|
| Open selected | Enter, click a row | `open_selected(false)` | app/file/folder/settings page/web search opened by the shell; calculation copied |
| Open its folder | Ctrl+Enter, Ctrl+click | `open_selected(true)`, `can_reveal` | file or folder selected in its folder; app: its Start menu shortcut selected. Not offered for Apps-folder apps (`shell:AppsFolder\…`), settings pages, calculations, web: the key does nothing and the foot does not mention it |
| Move | Up, Down, Shift+Tab (up), Page Up/Down (7 rows) | `on_key`, `move_sel` | wraps around (a page stops at the ends) |
| Actions of the result | Tab, right arrow at the end of the text, the menu key, right click | `open_actions`, `actions::of` | a list over the box: Open; Open its folder (Ctrl+Enter); Run as administrator (Ctrl+Shift+Enter: shortcuts and programs); Open with… (files); Copy its path (Ctrl+Shift+C; for an app, the program its shortcut opens); Pin to the top / Unpin (`History::pin`); Give it a short name / Remove its short name (`begin_name`: the field takes the name, Enter keeps it, Esc or a click elsewhere gives it up, the search comes back); Remove from recent items; for an open window, Close the window (it may ask to save); for a calculation, Copy the whole calculation; for a web search, the other engines. Up/Down, Enter; Esc, Tab or left arrow close it |
| Scroll | wheel | `Event::Wheel` | 2 rows per notch |
| Close | Esc, click elsewhere, the shortcut again, Alt+F4 | `hide` | the launcher keeps running |
| Settings | gear in the foot, Ctrl+comma, tray menu, `--settings` | `open_settings`, `settings_ui::open` | one settings window at most |
| Quit | tray menu Quit, `--unregister` | `App::quit` | |

The foot (`paint_foot`) draws the keys of the selected result as keys: the first two actions that have one, then "Tab Actions"; for the empty box without history "Type to search apps, files and settings, or to calculate", "Nothing found" when there is nothing; and "Indexing files…" while the index builds. What went wrong ("It is no longer there", "This window is closed", "Windows refused", "Not copied: another program is using the clipboard") takes its place until the next key. When another app owns the shortcut, the box (opened from its icon) says it there: it is tried again each time, and a click on the words opens the settings.

## Background and start

- Runs hidden with an icon near the clock (`sys::tray_add`, tip "Plume Launcher"). Left click: shows the box. Right click: menu Open / Settings / Quit (`sys::tray_menu`).
- Start with Windows: Run value `Plume Launcher` = `"<exe>" --background`, turned on at the very first start, a toggle in settings (`sys::set_autostart`).
- A second launch hands its command to the running one.

## Settings window (`settings_ui.rs`), all saved at once to `settings.json`

| Row | Default | Effect |
|---|---|---|
| Shortcut "Open Plume Launcher" | `Alt+Space` | click, then press keys; needs Ctrl, Alt or Win; Esc cancels; an arrow, Home or a key of the numeric pad is refused; refused if these keys write a sign on the keyboard in use (AltGr); error line if another app owns it |
| Apps / Open windows / Files and folders / Windows settings / Commands / Calculator / Web search | all on | sources; turning Files on builds the index, off deletes it |
| Search engine | Google | Google, Bing, DuckDuckGo, Ecosia |
| Web shortcuts (only with Web search on) | yt, w, maps, gh | short name, site, address; Change, Remove, Add (a sheet: short name of one word, address with `{q}` or `%s` where the words go; what is wrong is outlined). At most 60 |
| File index | — | Rebuild button; line shows "N items, updated … ago" (a folder watched counts as read when the box opens) or "Indexing your folders…"; with Files off, no button and "Off: their names are not read nor kept" |
| Theme | System | System / Dark / Light |
| Language | System | System + the 11 languages of Plume, each under its own name |
| Start with Windows | on after first start | Run key value |
| History | — | "N results remembered…", Clear button (no confirmation) |

The settings window also shows "Plume Launcher <version>" (`plume_update::VERSION`).

## Look

Theme from the setting, else Plume Suite / Plume Web / Windows; accent from Plume Suite, else indigo `#6366f1` (`ui::theme_for`). With Plume Suite's Glass look, the box uses the window background and draws the search bar as a frosted field (`ui::surface`, `paint_box`). Size follows Plume Suite's interface zoom (`plume_ui::window::zoom`). A change made in Plume Suite shows the next time the box opens (`Shared::follow_suite`).

## Network

None of its own. The web row opens the default browser on the engine's address; the settings pages open `ms-settings:` links. No update check (the hub does it).
