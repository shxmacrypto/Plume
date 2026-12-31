# apps/launcher (Plume Launcher app): traps and invariants
Read this before changing Plume Launcher: what must hold, why, and what looks wrong but is right.

## Invariants

- **The box is created once and never destroyed.** Showing only places, shows and paints it; `sys::warm_up` draws it once off screen at start so the first call is as fast as the next ones (comment on `warm_up`). Do not create the window on demand.
- **Nothing may show the box except `sys::place`.** `popup_proc` strips `SWP_SHOWWINDOW` while `MAY_SHOW` is false (the window kit would show it on creation). `hide` resets the flag.
- **Closing hides.** `WM_CLOSE` is swallowed unless `App::quitting`; only the tray Quit, `"quit"` or `--unregister` end the process.
- **What asks the disk or Windows runs apart** (`sys::apart`): a disk asleep or a server that does not answer must not hold the box, which answers to the shortcut.
- **Nothing is held open on a drive that can be unplugged** (`watch::stays`).
- **Only the latest file search counts.** `file_gen` + the service draining its queue; never deliver stale hits.
- **Tests never register the real Alt+Space or the real Run key** (`PLUME_LAUNCHER_HOTKEY`, `run_key`, test mode).
- **Every `tr("…")` string needs a French text** in `i18n.rs` `fr` (test) and translations for the nine other languages.
- **Open windows and commands are never remembered** (`Kind::remembered`): titles are private, and a double Enter must not restart the PC (the question opens on Cancel).
- **"Files and folders" off keeps nothing**: neither in memory nor `files.bin`; a running build stops.
- **`MORE_WORDS` has exactly one entry per page in each language** (test).

## Decisions and reasons

| Decision | Reason (source) |
|---|---|
| Start with Windows turned on at the first start | "a launcher that is not running does nothing" (comment in `main`) |
| Own small index, not Plume FEx's | FEx's covers whole disks and needs its service (comment in `files.rs`) |
| FEx search syntax neutralised (`sanitize`) | not something a launcher user means to type (comment) |
| `process::exit(0)` after the loop | releasing COM objects one by one can stall the exit for seconds (comment) |
| Selection resets to the top on late results unless moved | late file/app answers must not leave the top row unselected (comment in `refresh`) |
| Settings pages: no letters-inside or initials matching for keywords | with eleven languages it sent everyday words to wrong pages (comment on `keyword_score`) |
| Calculator: `%` is never modulo | `mod` is the modulo; "50 % 3" stays a percentage (comment in `postfix`) |
| Parser depth limit 200 and memo | stack overflow on pasted `((((`; exponential time on `1+(1+(…` (comments, tests) |
| Shortcut needs Ctrl, Alt or Win | a lone letter would be taken from every app (comment on `Hotkey::valid`) |

## Things that look wrong but are right

- Both this app and the installer are crates named `plume-launcher`; the installer lives in `launcher/` and builds `PlumeSetup.exe`.
- `Shift` alone with a key is refused as a shortcut (`valid` ignores Shift).
- `results` adds history picks after the sources: a remembered file appears before the index answers; duplicates are dropped by key.
- `Settings::load` on a damaged file returns defaults but `existed = true`, and saves these defaults at once: without a file, the next start would be taken for the first one and turn the start with Windows on again.
- "It is no longer there" is said for a deleted file and for one whose disk is not there; only the first is forgotten (`apps::whereabouts`: `Gone`, `Away`).
- The file index is put right when the box opens, not when the disk changes: nothing is done for a box that nobody opens.

## Traps

- `Event::Active(false)` hides the box only after an `Active(true)` was seen (`active_seen`) and not in a quiet (test) show.
- AltGr is Ctrl+Alt for Windows; the kit's `mods_for` tells them apart. A shortcut that writes a sign on the keyboard in use is refused.
- `open_windows::switch_to` must run while the box is in front: hidden first, Windows refuses the change of window.
- While a short name is typed (`App::naming`), the field is not the search: `EditChanged` goes to the name, and results that arrive wait (`late`).
- The settings window changes the theme of the box only at its next show (`App::show` re-reads it). What is changed in Plume Suite is read at the same moment (`Shared::follow_suite`): the launcher runs for weeks and nothing tells it.
- A new size of the interface needs `Window::rezoom` **before** `sys::place`, or the box comes up at the old scale.
- `Hotkey::label` is what `settings.json` keeps, the same on every keyboard; `Hotkey::shown` is only for the eye (the key called `'` has the sign `²` on a French keyboard).
- `history.json` keeps full paths of opened files: it is personal data in the user's profile.
- `icons` and `asked` are cut down together (`keep_icons`, when the box hides): a name left in `asked` alone would never get its icon again.
- A folder that OneDrive keeps in step has the reparse attribute like a junction: the tag tells them apart (`files::entered`, `Entry::is_link`).
- `--unregister` returns after 5 s even if the running instance did not quit.
