# suite: installing, removing, updating everything, restarting stale apps

Read this when you change what Install, Remove or "Update everything" do, the update states, the restart after an
update, or "Restart them".

## Install and remove one app (`Hub::run` in `src/ui.rs`)

1. Refused while `installing()` (`busy`, `Upd::Downloading`/`Installing`, or `apps::installer_running()`), or when
   `installer_turn()` is taken.
2. `busy = Some((i, install))`; the card's button shows "Installing…"/"Removing…".
3. Thread: `apps::run_setup(&["--install", key])` or `["--uninstall", key]` with the kept `PlumeSetup.exe` (no
   download: the installer carries every app). The turn is dropped, then back on the window thread:
   `busy = None`, `refresh()`.
4. Exit 0 after an install: `fetch_tools(i, false)` (FFmpeg/yt-dlp, see [internals-tools.md](internals-tools.md)). Exit
   0 after a removal that really removed: the card's fetch state and `tools-pending` line are cleared (the tools folder
   stays, other apps share it).
5. Messages (toast): FEx installed → `s.fex_default` (folders and Win+E now open in FEx). Removal exit 1 (the person
   cancelled Plume Web's own questions), 4 (app still open) or 6 (Plume Notepad still replaces Windows Notepad): no
   toast, the installer already said it. Other codes: `s.failed` with the code. `missing-setup`: `s.missing_setup`.

Remove asks first (`confirm`, dialog `s.confirm_remove`, or `s.confirm_remove_needed` naming the installed apps that
need it), except Plume Web which asks its own questions (bookmarks, history) and is removed at once.

## The update state (`Upd`)

`Dev` (not installed and no feed: nothing checked), `Checking`, `UpToDate`, `Offline`, `Available(tag)`,
`Downloading(tag, percent)`, `Installing`, `Done`, `Failed(text)`.

`checks_updates()` = `apps::running_installed()` or `PLUME_UPDATE_FEED` is set (note: set at all, unlike
`plume_update`'s local-only rule; a non-local value then fails the request or uses GitHub).

`Hub::check()` (window open, F5, "Check now", a failed update's Retry): ignored while Downloading/Installing/Done. On a
thread: `plume_update::latest_tag()`; when the tag is newer than `SUITE_VERSION`, also `versions::fetch_release(tag)`
(the release's `apps.json`). Back: `versions.release`, `upd` = Available / UpToDate / Offline (any error). Available
calls `offer(tag)` (what's new screen, once per launch) and, if `update_when_found` (another app's "Update" button,
`--update-now`), starts the update.

## Update everything (`update_apps(keys)`; `update()` = no keys)

Only from `Upd::Available(tag)`, not while `busy`, with the installer turn. `upd = Downloading(tag, 0)`. Thread runs
`run_update` (a function with injected steps, unit-tested):
1. `plume_update::latest()` (the API). The API's tag must equal the offered tag (neither newer) and be newer than
   `SUITE_VERSION`; else error "version {v} is not ready to download yet. Try again in a few minutes" (minutes after a
   release the API can still name the version before; a "latest" moved back must never take the suite down).
2. `plume_update::download(asset, tag, data_dir()\updates, progress)` (SHA-256 checked); no installer asset: "no
   installer in this release". Progress updates `Upd::Downloading(tag, p)`.
   From here to the end, `apps::must_finish()` is held: closing the window does not cut what follows.
3. `Upd::Installing`; `plume_update::install_apps(file, keys)` = `PlumeSetup-<v>.exe --update [keys]`, waits, through `outcome::after`: it worked when Plume Suite itself is in place, even if an app was not written (the card says which).
4. Only if it worked: the kept installer's bytes, read before anything ran, are kept as the version before
   (`repair_core::keep_previous`, failure ignored; the installer does the same itself since 2.3.1). See [internals-repair.md](internals-repair.md).
5. Ok: `Upd::Done`, `refresh()`, and if `running_installed()`, `restart`: `reopen`: `apps::relaunch_after_close(&["--updated"], in front?)` (`--behind` is added when it is not)
   and the window closes. When the window's loop has ended (the window destroyed), `main` calls `apps::relaunch()`,
   which starts `<install>\plume-suite.exe --updated` directly (no shell). Since the old window no longer exists, the
   new program cannot find it and hand itself over to it; this holds whatever the new program's version. The new hub opens with `--updated`: no feather, `Upd::Done`, and its what's new screen at once
   (`after_update(true)`). Error: `Upd::Failed(e)`, `versions.updating = None`; the button becomes "Try again", which
   checks again then updates.

Keys: none from "Update everything" (every installed app); `[key]` from a card's Update when the newer version comes
from the release (Plume Suite and that app only). Per-app updates: [internals-versions.md](internals-versions.md).

The installer replaces programs even while they run: a running program is renamed to `<name>.old`…`.old9` and the new
file written (comment in `src/stale.rs`; the installer side is in the launcher area).

## The result of an update (`src/outcome.rs`)

The installer writes `last-update.json`; the hub reads it at the opening of its window (`outcome_open`) and after each installation it started (`outcome_add`), and shows it in the card at the top (`list.rs`, `outcome_notices`):
- "Updated: Music 1.9.0 → 1.10.0…", closed by its cross;
- the apps not written and why (used by another program, disk full, damaged installer, refused by Windows), "Try again";
- an update that never reached its end (`finished` false, and the kept installer is already that version): "Finish".
Both buttons run the kept installer with `--update <what is left>` (`outcome_finish`), no download; the hub restarts if it was replaced itself. An app updated or removed since is no longer named (`settle`).

At each start `apps::tidy` first puts back what a cut left half done (`plume_update::place::recover`), and touches nothing while an installer runs (`another_installer`).

## Apps still on the version before (`src/stale.rs`)

- `scan()` (only when `enabled()`: installed hub, or a test-hook build with `PLUME_SUITE_STALE`): every process (not
  pid ≤ 4, not this hub) whose image path (`QueryFullProcessImageNameW`, which gives the renamed name) is directly in
  `install_dir()` and named like `plume-<app>.old[0-9]` or `plume.old` (`app_of`; `plume-suite.old` is not an app),
  for installed apps. `windowed`: it has a visible, non-cloaked window of at least 2×2 px (a window cloaked by the
  shell, another virtual desktop, counts as visible). The word Plume Replay lays over the screen for a few seconds
  (class `PlumeReplayWord`) is not one: it was taken for the person's window, and Replay stayed on its old version.
- Checked at window creation, on `Event::Active(true)`, after an app update and after a restart. The Apps tab shows a
  card "Still running the version before: …" with "Restart it"/"Restart them" (`list.rs`, `notices`).
- `restart(list)` (thread):
  1. Re-opens each pid with terminate rights and checks it still runs the same old file (else `Gone`, untouched).
  2. A background process (no window) whose app has no background start (`background_args` None) is `Left`, untouched. So
     is Plume Passwords while it shows its window (`WRITTEN_IN`): a login being filled is only in its memory, and closing
     its window only hides it. Once the person closed the window, it is offered again (`Status::update`).
  3. Posts `WM_CLOSE` to its visible windows, its own `PlumeWindow` windows and its message-only windows whose class
     starts with "Plume" (all processes at once), then waits up to `CLOSE_WAIT` = 4 s in total. An app whose
     processes are all gone goes on to step 5 at once, without waiting for the others.
  4. Still there, no window shown, and not in `NEVER_FORCE` (Backup, Viewer, Music, Cut, Convert, Snap, Web): sends
     `WM_QUERYENDSESSION` (2 s) and `WM_ENDSESSION` (5 s) with `ENDSESSION_CLOSEAPP` to its Plume windows (so it saves,
     as at sign-out; one that answers no to the first message is told that nothing ends and stays, `Left`: Plume Notepad
     when its texts cannot be kept), then `TerminateProcess`, waits `END_WAIT` = 2 s → `Ended` or `Left`.
  5. Each app with a `Closed`/`Ended` process starts again once from its new file: no argument if one of its processes
     had a window, else `--background` (apps with a Run start) or `--hotkey` (FEx).
  6. `apps::tidy_old()`.
  `stale_restart` holds `apps::must_finish()` meanwhile: the apps start again even if the hub is closed.
- Tried pids are remembered; what is left shows "To finish the update, close {app} and open it again".
