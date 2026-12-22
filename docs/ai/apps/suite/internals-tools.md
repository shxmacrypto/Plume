# suite: fetching FFmpeg and yt-dlp after an install

Read this when you change what happens on a card after Music, Convert or Cut is installed, the "Getting FFmpeg…" line,
the metered-connection question or "Try again".

Code: `src/tools.rs` (the hub's side) and `Hub::fetch_tools`, `Hub::resume_tools`, `Hub::borrowed_percent` in
`src/ui.rs`. The app's side and the lines/exit codes: [../../crates/plume-update/internals-tools.md](../../crates/plume-update/internals-tools.md).

The hub knows no download address and no checksum: it runs the app's own windowless
`<app exe> --install-tools …` (cwd = install folder, `CREATE_NO_WINDOW`), which uses the app's download code and
integrity check.

## Which apps

`has_tools(app)`: Music, Convert, Cut. Plume Web's video download fetches its tools on first use (about 140 MB, most
people never use it).

## Flow (`fetch_tools(i, clicked)`)

1. Skipped if the app has no tools, is not installed, or its command already runs.
2. Card state `Fetch::Checking`; the key is added to `tools-pending` (file `%LOCALAPPDATA%\Plume\Suite\tools-pending`,
   one key per line; empty list deletes the file).
3. Thread: `missing(app)`: refuses apps older than 1.9.1 (`knows_the_command`), runs `--install-tools --check`
   (stdin and stderr null), collects `missing <tool> <MB>` lines. Exit 0 → nothing missing; exit 10 with lines → the
   list; anything else → error. Nothing missing or error: state cleared, pending removed, no message (the app fetches
   its tools itself later, as before).
4. Not `clicked` and `startup::metered()`: `Fetch::Metered { tools, mb }` (sum of MB); the card asks "… You are on a
   metered connection: download now?" with a "Download" button (`Id::Tools`), which calls `fetch_tools(i, true)`.
5. `Fetch::Getting { tool: first, percent: None }`, then `fetch(app, on_line)`: `--install-tools --hub` with stdin and
   stdout piped. The stdin handle is held until the child ends (closing it, or the hub dying, stops the child between
   two writes). Each parsed line: `get` → percent; `wait` → `waiting: true` (another program fetches it); `fail` →
   tool noted.
6. Exit 0: state cleared, pending removed, toast "{app} is ready: everything it needs is installed.". Otherwise
   `Fetch::Failed { tools (failed ones, or all), why: why_of(code) }`: 2 Offline, 3 Refused, 4 Disk, 5 Unfinished,
   else Other; pending stays.

`resume_tools()` at window creation: for each pending app still installed, `missing()` on a thread; still missing →
`Failed { why: Unfinished }` ("{tools}: not downloaded yet. …"); else pending cleared.

## What the page shows

`tools::line(app, fetch, borrowed, tr)` is the app's line in the card at the top (`notices`), or replaces the description on the
card of an app just installed: "Getting {tool}… {p} % · You can already
open {app}." (no percent while unknown; while waiting, `borrowed_percent` shows the percent of another card that gets
the same tool), the metered question, or "{tools}: download failed ({why}). {app} will fetch what it needs when you
use it." A progress bar runs under it, and the app's tile says it in short. Buttons: "Try again" (Failed) or "Download"
(Metered), both `Id::Tools(i)`. Remove is disabled while the app's own command runs. `shown("ffmpeg")` = "FFmpeg".

Two fetches of the same tool (Music then Cut, or the hub and the open app) wait for each other through the tools
folder's lock, so each tool is downloaded once.
