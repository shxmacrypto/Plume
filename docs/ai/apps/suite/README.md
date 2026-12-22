# suite: card

Read this first for anything about Plume Suite, the hub that installs, opens, removes and updates the Plume apps and
holds the settings they share.

Program `plume-suite.exe`, crate `plume-suite` (`apps/suite`), window mark `PlumeSuiteWindow`. Threads: the window
thread owns all state; background threads (update check, installer runs, tools, news, page work, feather) report back
through `win.sender()`. Network and per-app versions come from `crates/plume-update`.

| To change | Open | Read |
|---|---|---|
| the Apps page: tiles, groups, search, what is to do, installs in a row | `src/list.rs` (`GROUPS`, `what`, `notices`, `ask_install`) | [ui.md](ui.md) |
| sidebar, dialogs, language list, toast | `src/frame.rs` | [ui.md](ui.md) |
| the list of apps, their order, Broken/Coming soon, shortcuts, uninstall entry | `src/apps.rs` (`ALL`, `SHOWN`, `INFO`, `BROKEN`, `register`) | [internals-app-table.md](internals-app-table.md) |
| Install, Remove, Update everything, restart after update, "Restart them" | `src/ui.rs` (`run`, `check`, `update_apps`, `run_update`), `src/stale.rs` | [internals-install-and-update.md](internals-install-and-update.md) |
| an app's version, its own Update, `apps.json` use | `src/versions.rs` | [internals-versions.md](internals-versions.md) |
| FFmpeg/yt-dlp after install | `src/tools.rs`, `Hub::fetch_tools` | [internals-tools.md](internals-tools.md) |
| Repair, download the installer again, go back a version | `src/pages/repair_core.rs`, `src/pages/repair.rs` | [internals-repair.md](internals-repair.md) |
| Move to another PC (`.plumepack`) | `src/pages/moving_core.rs`, `src/pages/moving.rs` | [internals-moving.md](internals-moving.md) |
| start with Windows, `--startup`, Startup and shortcuts page | `src/startup.rs`, `src/state.rs`, `src/pages/autostart_core.rs` | [internals-startup.md](internals-startup.md) |
| the result of an update, finishing one that was cut | `src/outcome.rs` | [internals-install-and-update.md](internals-install-and-update.md) |
| updates installed by themselves | `src/auto_update.rs`, `src/startup.rs` | [internals-startup.md](internals-startup.md) |
| the weekly copy of the settings | `src/weekly.rs`, `src/pages/moving.rs` | [internals-moving.md](internals-moving.md) |
| the feather at start, its blur | `src/splash.rs`, `src/splash_blur.rs` | [internals-splash.md](internals-splash.md) |
| what's new screen, pictures, video | `src/news.rs`, `src/screen.rs`, `src/video_slide.rs`, `src/video.rs` | [internals-whatsnew.md](internals-whatsnew.md) |
| language, theme, accent, size, glass, welcome screen | `src/pages/mod.rs`, `src/pages/look.rs`, `src/welcome.rs` | [internals-settings.md](internals-settings.md) |
| a text | `src/i18n.rs` (`Strings`), `src/pages/i18n.rs` (`tr`) | [recipes.md](recipes.md) |

Other files: [features.md](features.md) (everything the person sees), [architecture.md](architecture.md) (start,
threads, state, events), [ui.md](ui.md) (drawing, `Id`s, dialogs, keys), [data.md](data.md) (files, registry),
[interfaces.md](interfaces.md) (command line, programs started, env vars, test hook), [recipes.md](recipes.md),
[tests.md](tests.md), [traps.md](traps.md). Library: [../../crates/plume-update/README.md](../../crates/plume-update/README.md).

Worst traps:
1. Every installer run must take `apps::installer_turn()` and respect `Hub::installing()`.
2. Never compare the suite's version with an app's own; per-app offers come from `--list` or `apps.json`.
3. The Run key is the truth for start-up; switching on must also delete Windows' StartupApproved mark.
4. Every per-app array is indexed by `app as usize` in `ALL` order: adding an app touches many tables
   ([recipes.md](recipes.md)).
5. Never send `--list`/`--repair` to an installer older than 1.6.0, nor `--install-tools` to an app older than 1.9.1.
