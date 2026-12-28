# suite: features

Read this when you need the full list of what Plume Suite does for the person, each with where it lives.

## Apps page (default, `src/list.rs`)

| Feature | Where | Notes / limits / default |
|---|---|---|
| Installed apps as tiles (logo, short name, two or three words), 1 to 4 side by side, in the 4 groups `GROUPS` (no group titles under 8 installed apps) | `paint_list`, `paint_tiles`, `paint_tile`, `what` | a press opens the app; the full description is the tooltip; tile 64 px high, at least 200 wide |
| Second line of a tile: Removing…, Opening… (Set as default), Updating…, tools being fetched or missing, Update + version, Broken, else what it is | `paint_tile` | first that applies |
| Menu of an app (three dots, right click, menu key): version, Update, Set as default (ticked when Windows uses it), Add to / Remove from desktop, Start with Windows (9 apps), Open its data folder, Remove | `src/card_menu.rs` | data folder from `autostart_core::data_folder`; "has not saved anything yet" when missing |
| Apps not installed: a card with what each does, what it also installs, what does not work, Install | `paint_others`, `paint_other`, `other_words` | 2 side by side from 680 px; an app just installed stays there with Open until the page shows again (`fresh`) |
| Install (no download: the kept installer); several asked in a row wait for each other ("Waiting…", pressed again: no longer); "Install all" (all but broken ones and those that get no more updates) | `ask_install`, `install_all`, `next_install`, `queue` | a failure gives up the ones waiting |
| "No longer updated": the apps of `apps::RETIRED`, in a section at the end, closed at each start (its heading opens and closes it); the installed ones as tiles, the others with Install | `paint_retired`, `Hub::retired_open`, `Id::Retired` | the search finds them like the others |
| Search field: name, words of the tile, description; without accents; a letter typed in the page or Ctrl+F starts it, Enter opens the first installed app, Esc clears | `found`, `rank`, `find_event`, `place_find` | Windows' text field only while typing |
| Card at the top, only when there is something to do, a line each: update (available, downloading, installing, done, failed), the result of the last update (each app updated, those that kept their version and why, or an update that was cut) with "Try again" / "Finish" (`outcome.rs`, the kept installer, no download), updates the kept installer has ("Update everything", `update_kept`), "Still running the version before" + Restart them, tools coming or missing | `notices`, `paint_notices` | their number is the badge of "Apps" in the sidebar on the other pages |
| Remove with confirmation (Web asks its own questions) | `Hub::run`, `act` | [internals-install-and-update.md](internals-install-and-update.md) |
| Tools after install (FFmpeg, yt-dlp) for Music, Convert, Cut; metered question; Try again | `src/tools.rs`, `fetch_tools` | [internals-tools.md](internals-tools.md) |
| "Set as default" (Media, Music, PDF, Notepad, Cut, Create): runs `<app> --register-defaults`, then opens Windows' Default apps page for it; first time an explanation dialog | `set_default` | explanation remembered by `Suite\defaults-explained` |

Foot of the sidebar (`src/frame.rs`, `paint_foot`): version and update status, "Check now", links What's new, Release
notes, Website, language list; in a narrow window all of it is the menu of its "More" button.

## Other pages

| Page | Where | What |
|---|---|---|
| Today | `src/pages/today.rs`, `today_core.rs` | one line per installed app that publishes a `today.json` (`PUBLISHERS`: Music, Calendar, Backup, Mail, Drop, Viewer, Notepad, Cut, Convert): now, soon, past; free space of the system disk when Clean is installed (low below 10 GiB or 10 %); an update line. Read every 3 s (`POLL`) on a thread only while the page shows and the window is not minimized. A click opens the app with the line's argument, never a switch (`safe_arg`). Passwords' folder is never read |
| Settings › Appearance | `src/pages/look.rs` | theme, glass, feather at start, accent, size, language, back to defaults: [internals-settings.md](internals-settings.md) |
| Settings › Startup and shortcuts | `src/pages/autostart.rs` | what starts with Windows, "Install updates by itself" (off by default, `auto_update.rs`), global shortcuts and conflicts: [internals-startup.md](internals-startup.md) |
| Settings › Move to another PC | `src/pages/moving.rs` | `.plumepack` save, restore, undo; the weekly copy of the settings and putting one back (`weekly.rs`): [internals-moving.md](internals-moving.md) |
| Settings › Repair | `src/pages/repair.rs` | check, repair, download installer, go back, report a problem: [internals-repair.md](internals-repair.md) |

## Report a problem (`src/report.rs`)

Dialog from Settings › Repair: kind Problem or Idea, the person's words (at most `MAX_WORDS` 1500 characters), and the
facts shown in full (problem: versions, Windows, display, look, hardware; idea: versions and language), in English,
passed through `scrub` (masks the user folder, other `X:\Users\<name>` paths with either slash and names with spaces, the PC and user names as whole words, e-mail addresses). Send posts JSON
`{"kind","message","report","version","lang","id"}` to `RELAY` (the website's relay, which holds the Discord
webhook; the hub never knows it) with `plume_update::http_post`, at most once every `EVERY` 30 s, 15 s per step, 20 s
in all. Also Copy, Save as `plume-report-<date>.txt` in Downloads (shown in Explorer), Open Discord (`DISCORD`
invitation). Esc closes. Nothing leaves before Send.

## Other behaviour

- What's new screen, answers, video: [internals-whatsnew.md](internals-whatsnew.md).
- Feather at start: [internals-splash.md](internals-splash.md).
- First-launch screen (language, theme, glass): [internals-settings.md](internals-settings.md).
- `--startup` at sign-in: waits quietly, opens only when something is new: [internals-startup.md](internals-startup.md).
- A second launch brings the open window forward and passes its command line (`--update-now` starts the update).
- Another app's "Update" button runs `plume-suite.exe --update-now` (`plume_update::open_suite_update`).
- Keys: F5 refresh + check, PgUp/PgDn/Home/End scroll, Esc closes a dialog, the language list or a menu, clears the search.
- `Event::Active(true)`: installed apps, versions and stale apps read again, and the page's `shown`.
