# suite: traps, invariants and why

Read this before changing Plume Suite: things that must stay true, and things that look wrong but are right. The
source of each reason is given (comment, test, or code).

## Updates and installers

1. **One installer at a time** (`apps::installer_turn`, `Hub::installing`): two would write the same programs and
   `.new` files (comment on `INSTALLER`). Every new path that runs `PlumeSetup.exe` or an app's
   `--register-defaults` must take the turn.
2. **Update only to the version offered, never down** (`run_update`; comment and test): minutes after a release the
   API can still name the previous version.
3. **The hub keeps the previous installer only after the update worked**, from bytes read before it ran (test
   `the_installer_of_the_version_before_is_kept_only_once_the_update_worked`). Since 2.3.1 the installer itself keeps it
   too, when it replaces an older one (`keep_before` in `launcher/src/main.rs`), for the updates no hub started (Plume
   Web, `PlumeSetup.exe` run by hand). It does so before it writes: after an update that failed, the copy kept is of the
   version still installed, which `Repair::previous` does not offer, and the one before that is gone.
4. **Tidy runs before the window can download** (`main`: `apps::tidy()` before the window): it deletes every file in
   `Suite\updates`. After "Restart them" only `.old` files go (`tidy_old`), since a download may be under way.
5. **An app's version is not the suite's** since 2.0.0: per-app offers come from the kept installer's `--list` or the
   release's `apps.json`; no `apps.json` keeps the pre-2.0.0 sentence (code, `release_line`).
6. **Apps older than 1.9.1 do not know `--install-tools`** and would open their window (`tools::SINCE`).
7. **Installer exit codes 1, 4, 6, 8 on removal are not errors to show**: the installer already said why (comment in
   `Hub::run`).
8. **`checks_updates()` accepts any `PLUME_UPDATE_FEED`**, while plume-update only honours a local one; with a
   non-local value the hub of a development build checks the real GitHub.

## Start with Windows

9. **The registry is the truth** for Plume Suite's own start (`reconcile`): added elsewhere = on, removed elsewhere
   after being written = off, and it stays off through updates (`registered`). A damaged `whatsnew.json` means off
   (comment in `State::parse`: never re-enable what was perhaps switched off).
10. **Switching on deletes Windows' StartupApproved mark** too, or the value would exist and still not start (test
    `windows_off_mark_counts`).
11. **The hub writes exactly the value each app writes** (`plume_update::startup::STARTERS`); the nine background
    apps read the Run key back as their own setting (module comment of `autostart_core.rs`). FEx's Win+E watcher is
    shown, never switched here (it also changes what opens folders).
12. **`--startup` uses no CPU while waiting**: it waits on its own named event; `--register`/`--unregister` signal it
    so files can be replaced.
13. **A full-screen check compares rectangles exactly** (`covers`): a maximized window overflows by a few pixels and
    keeps the taskbar, it is not "busy" (test `whole_screen`).

## Window and feather

14. **The hub's window is cloaked, not hidden, during the feather** (DWM cloak): it is created and painted normally;
    a watchdog uncloaks it after the hard limit even if the feather thread is stuck, and a drop guard on the
    feather thread reveals on panic.
15. **Never put the feather on an update start** (`Launch::AfterUpdate`) or with animations off: the person asked
    Windows for a still screen (comment on `shows`).
16. **Feather blur loads `CoreMessaging.dll` at run time, from System32 only** (like `mfplat.dll`), and only works on Windows 11; any failure is silent (halo
    alone).
17. **`mfplat.dll` is loaded on first play only**: a static import would stop the hub from starting on N editions
    without the Media Feature Pack (module comment of `video.rs`).

## What's new

18. **Everything from the network is hostile**: texts cleaned and cut, pictures limited and fully decoded off the
    window thread with the expected decoder only, kept files prefixed `p-`/`v-` (device names), MP4 frame checked
    before Media Foundation reads it (module comments of `news.rs`).
19. **The video never downloads or plays before a click**, and test builds are silent.
20. **Keep every `docs/whatsnew/<version>` folder**: installed hubs read them at their tag; `published_sample` checks
    each manifest and picture of the repository.

## Repair and Move

21. **Repair compares nothing when the kept installer is another version** than the installed hub (every file would
    differ) and **never reports files the installer does not carry**; a newer whole program written > 2 min after
    the installer is "replaced", an older whole program is "update available" (module comment of `repair_core.rs`).
22. **An installer older than 1.6.0 must never get `--list` or `--repair`**: it would install itself.
23. **Go back runs exactly the bytes it verified** (copied after the hash check), then skips the version left. It worked
    once Plume Suite itself is back (`outcome::after`), and the apps that did not go back are said before the restart:
    the older hub that opens next takes their newer programs for updated ones and says nothing.
24. **A restore unpacks and checks everything before moving anything**, never overwrites (`move_file`), and rolls back
    every move on failure; locked (DPAPI/Hello) files are never read.
25. **Opening a `.plumepack` checks every path against the app's table**: changing a table pattern changes which old
    files open. What must no longer be carried goes to `cache`, not to `exclude`: files that hold some still open.

## Settings

26. **`settings.json` is compact JSON**: apps search `"lang":"fr"` without spaces (comment on `pages::settings`).
    Absence of a key is the default (`glass`, `splash`, `accent`): keep that when adding a choice.
27. **The welcome screen writes `settings.json` the moment it opens**, so it never shows twice; an update's
    `--register` creates it when missing.
28. **`settings.json` is never written from a reading that failed**: a file held by another program is left alone, a
    damaged one is kept as `settings.damaged.json`, and the new file goes through `settings.json.tmp` + rename
    (`set_setting_in`). Every Plume app reads this file; an empty one would reset all their looks and languages.
29. **The restart after an update or a go-back starts the program itself only once the window is destroyed**
    (`apps::relaunch` at the end of `main`), never through a shell: an older version started by "Go back" knows no
    waiting argument, and its single-instance check must not find the closing window.
30. **A restore asks again which apps are open just before it moves anything** (`restore_closed`): unpacking can take
    minutes, and an app opened meanwhile would write its old data over what came back.
31. **A closed window does not end the work under way**: `main` calls `apps::finish_work()` between the end of the
    window's loop and `apps::relaunch()`, and waits for whoever holds `apps::must_finish()`: a restore's moves, an undo,
    an installer and what follows it, "Restart them". Not a removal: the installer asks its questions there, goes on
    without the window, and its own lock keeps a second one out; a hub that waited for the answer stayed without a window
    and kept another from opening. Take it when the short part begins, never during a download (the
    program would stay for minutes without a window). Long work that must clean up behind it (a save, an unpacking) takes
    `apps::finish_or_stop(&cancel)` instead: the close raises `cancel`. Give up before touching anything when it answers
    None. The thread does the end of the work itself: a task sent to a window that is gone never runs.
32. **The list of a restore's moves is on the disk before the first move** (`"unfinished": true`): the files of the apps
    are found again only through it. An undo of such a record passes over what was planned and not done.
