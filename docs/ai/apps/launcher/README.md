# apps/launcher: Plume Launcher, the Alt+Space search app (card)
Read this when you touch the Plume Launcher app: the search box, its sources, ranking, calculator, settings pages, file index or settings window.

**This is the app Plume Launcher, not the installer.** The installer `PlumeSetup.exe` is in `launcher/` (also a crate named `plume-launcher`) and documented in [../../launcher/README.md](../../launcher/README.md).

Program `plume-launcher.exe`, crate `plume-launcher` in `apps/launcher`, window mark `PlumeLauncherWindow`. Runs in the background with a tray icon; Alt+Space (setting) pops a borderless topmost box that searches apps (Start menu + Apps folder), files of the user's folders (own index built with fex-core), 67 Windows settings pages in 11 languages, a calculator with units, and the web; recent picks rank first (frecency), and a result can be given a short name of one's own ("vs"). Sites are searched by a short name too ("yt cats"). It also finds the windows that are open and Windows' own commands (lock, sleep, restart…). Threads: UI; apps loader; open windows (each show); icon worker; one per thing opened; file index service + watch + rebuild; test socket (test-hook). Data in `%LOCALAPPDATA%\Plume\Launcher`. No network of its own.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| order of results, caps, history | `rank.rs` (`score`, `History`), `ui.rs` `results` | [internals-ranking.md](internals-ranking.md) |
| the calculator, units, words | `calc.rs` (`eval`, `Parser`, `UNITS`, `UNIT_WORDS`) | [internals-calc.md](internals-calc.md) |
| Windows settings pages | `pages.rs` (`PAGES`, `MORE_WORDS`, `search`) | [internals-settings-pages.md](internals-settings-pages.md) |
| which folders are indexed, watched, read again | `files.rs` (`roots`, `build`, `catch_up`, `service`), `watch.rs` | [internals-file-index.md](internals-file-index.md) |
| which apps are found, under which name | `apps.rs` (`load`, `shown_name`, `merge`, `unwanted`) | [features.md](features.md) |
| the box: look, keys, size, placement | `ui.rs` `App`, `sys.rs` `place`, `make_popup` | [ui.md](ui.md) |
| the actions of a result (Tab) | `actions.rs` `of`, `ui.rs` `run` | [features.md](features.md) |
| the open windows | `open_windows.rs` (`list`, `score`, `switch_to`) | [features.md](features.md) |
| Windows' commands | `commands.rs` (`Command`, `run`) | [features.md](features.md), [recipes.md](recipes.md) |
| a path or an address typed, a site searched by its short name | `typed.rs` (`place`, `site`), `settings.rs` `Search` | [features.md](features.md), [data.md](data.md) |
| the short name of a result | `rank.rs` `History::name`, `ui.rs` `begin_name`, `end_name` | [features.md](features.md), [internals-ranking.md](internals-ranking.md) |
| the settings window | `settings_ui.rs` `SettingsApp` | [ui.md](ui.md), [recipes.md](recipes.md) |
| a setting, its default | `settings.rs` `Settings` | [data.md](data.md) |
| shortcut, tray, start with Windows | `sys.rs` (`Hotkey`, `tray_menu`, `set_autostart`) | [ui.md](ui.md), [data.md](data.md) |
| start-up, threads, messages | `main.rs` | [architecture.md](architecture.md), [interfaces.md](interfaces.md) |
| test driving | `test_hook.rs` | [interfaces.md](interfaces.md), [tests.md](tests.md) |

## Other files

- [features.md](features.md): every source, action and setting the person sees.
- [architecture.md](architecture.md): start order, threads, typing → results, show/hide, open, quit.
- [ui.md](ui.md): box layout and painting, settings window, tray, texts.
- [data.md](data.md): files, settings keys, Run key.
- [interfaces.md](interfaces.md): command line, messages, env variables, test socket, cargo.
- [internals-ranking.md](internals-ranking.md), [internals-calc.md](internals-calc.md), [internals-file-index.md](internals-file-index.md), [internals-settings-pages.md](internals-settings-pages.md).
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Worst traps

1. App ≠ installer: `apps/launcher` is the search box; `launcher/` is `PlumeSetup.exe`.
2. Only `sys::place` may show the box (`MAY_SHOW` guard); closing only hides it.
3. Tests must not take Alt+Space or the real Run key: use `PLUME_LAUNCHER_HOTKEY`, `PLUME_LAUNCHER_RUN_KEY`, a test-hook build.
4. Never run a command of `commands.rs` for real: they lock or shut down the PC. A test-hook build in test mode only notes them.
5. A new settings page needs a word line in all nine `MORE_WORDS` tables, and a new `tr(` string a French text.
6. Renaming a `rank::Kind` variant makes old `history.json` files unreadable (history starts empty).
