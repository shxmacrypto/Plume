# passwords: auto-type

Read this when you change the global shortcut, how a login is matched to a window, or how keys are sent (`src/autotype.rs`, `App::on_hotkey`, `App::autotype_match`, `App::autotype`).

## Two ways in

| Trigger | Target window | Flow |
|---|---|---|
| Global shortcut (`WM_HOTKEY`) | the foreground window at the moment of the press | `main.rs` hook reads `autotype::foreground()` before anything moves, posts `App::on_hotkey(fg, title)` |
| "Auto-type" button on a login's details | `App.target` if a shortcut chose one, else `App::other_window()` = `autotype::last_other()` | `App::autotype(id)` |

The details pane shows where it will type before the click: "Types into “{w}”." (from `App::type_target`), else "Or press {key} in the other window." when the shortcut is on, else "Types the user name, Tab and the password into the window you used last."

## Remembering the last other window

`autotype::watch_foreground` (called once in `main`) installs `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, …, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)`. `on_foreground` stores the window in the static `LAST_OTHER` when `typable(h)`:

- valid, visible, non-empty title, not `WS_EX_TOOLWINDOW`;
- class not one of `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`, `Progman`, `WorkerW`, `XamlExplorerHostIslandWindow`, `MultitaskingViewFrame`, `TaskSwitcherWnd`, `ForegroundStaging`.

`last_other` returns it only while `IsWindow` and its current title is non-empty.

## Shortcut flow (`App::on_hotkey`)

1. Ignored if the target is this app's own window.
2. Logs `hotkey in "{title}"`, sets `App.target = Some((hwnd, title))`.
3. Vault locked: `pending_autotype = true`, window shown, toast "Enter your master password." (`target` and `pending_autotype` are forgotten on a lock, on another page, when the window hides: a later press of the button never goes to an old window.) After a successful unlock, `App::unlocked` calls `autotype_match` (the pick list).
4. Unlocked: `autotype_match`.

`autotype_match` ranks every `Kind::Login` that has a user name or a password with `autotype::rank(title, logins)`, then `autotype::pick_list` gives the list and the login chosen already: the best match when its score is at least `SURE` (5: its address, the name of its site or its whole title is in the window's title); a word in common only lists it; when none fits, every login is listed and none is chosen, so Enter types nothing until the person picks one. A dialog, a form or a menu left open is closed first (Enter must be for this list alone). Result: `App.pick = Some((title, ids))`, view `All`, window shown. The list shows a card "Choose the login to type into:" with the window title, "Enter types the chosen login.", and "Cancel" (`Hit::CancelPick`). While `pick` is set, `App::visible` shows only those ids and login rows show "user · host".

**Never typed without a choice** (doc comment of `rank`, changelog): a browser window title is written by the page, so a phishing page can copy a real site's title. The person confirms (Enter types the selected one; Up/Down move the selection).

## Matching (`score`, `rank`)

`page_title` first takes the browser's own name off the end of the title (`BROWSERS`). `holds` finds whole words only, and an address only when it is not part of a longer one (`example.com` is not in `example.com.evil.test`). `COMMON` words (login, account, shop…, in the suite's languages) match nothing.

`score(window_title, entry_title, url)`, all lowercase:

| Condition | Points |
|---|---|
| `csv::host_of(url)` appears in the title | `10 + min(host.len(), 40) / 4` (longer host = more precise) |
| else the name of the site (`site_name`: `bank` for `bank.com.br`; none for a number), 3+ chars, is in the title | 6 |
| entry title (3+ chars) is in the window title as whole words | 5 |
| else any word (3+ alphanumeric chars, `words`, none of `COMMON`) of the entry title is a word of the window title | 2 (listed, never chosen already) |

`rank` keeps scores > 0, sorts by score, then favorites first, and returns indices with their scores.

## Typing (`App::autotype`, `autotype::type_into`)

Steps: `Step::Text(username)` and `Step::Tab` if the user name is not empty; `Step::Text(password)`; `Step::Enter` if `set.autotype_enter`. `App.pick` cleared, `target` taken.

`type_into` runs on a new thread:

1. `SetForegroundWindow(target)`.
2. Up to 100 × 20 ms (2 s) waiting for Ctrl, Alt, Shift, LWin, RWin to be released (`GetAsyncKeyState`), so held shortcut keys do not turn letters into shortcuts; still held after that: nothing is typed; then 120 ms.
3. `send_steps`: before **each** step, checks `GetForegroundWindow() == target`; stops and returns false if not (a pop-up or click elsewhere never receives the password). After each step, 60 ms (lets a page move focus after Tab).
4. `send_step`: text as `KEYEVENTF_UNICODE` down/up pairs per UTF-16 unit (layout independent); Tab and Enter as virtual keys. False if `SendInput` took fewer inputs than given. `wScan` overwritten afterwards.
5. `done(ok)` posts back; failure toast "Could not type into that window."; log "autotype done" or "autotype failed".

Windows drops what `SendInput` sends to a window with more rights (run as administrator, its own questions), and the call still succeeds. So `App::autotype` asks `autotype::out_of_reach(target)` first: `rights(pid)` reads the integrity level of the program (`TokenIntegrityLevel`; a token that may not be opened counts as more), compared with ours. More: nothing is typed, the message says why. Rights that cannot be read: it types, as before.

## Shortcut registration (`sys::set_hotkey`)

- `HOTKEY_ID` = `0x5050`; `RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk)`; unregister first every time.
- Choices `settings::HOTKEYS`: `("Ctrl+Alt+A", 3, 'A')`, `("Ctrl+Shift+L", 6, 'L')`, `("Ctrl+Alt+P", 3, 'P')`, `("Ctrl+Alt+G", 3, 'G')` (modifiers: `MOD_ALT` 1, `MOD_CONTROL` 2, `MOD_SHIFT` 4). Index in `Settings.hotkey`, default 0.
- Registered when `set.autotype` (default true) by `App::apply_hotkey`, called at start and on every settings change. A choice with Ctrl+Alt that writes a character on the keyboard in use is replaced by the first that does not of Ctrl+Alt+G, P, A, then Ctrl+Shift+L (`settings::free_hotkey`, `INSTEAD`; Plume Music has Ctrl+Shift+L too), and the settings page says which. Failure sets `hotkey_ok = false`: the setting line says "Another program uses this shortcut: choose another one".
- Never registered in test runs (`sys::testing`: test-hook build and `PLUME_PASSWORDS_TEST_PORT` set).
- Plume Suite's startup page lists the same keys in the same order (`PASSWORDS_KEYS` in `apps/suite/src/pages/autostart_core.rs`): keep both in step.

## Test switch

`PLUME_PASSWORDS_FAKE_INPUT=<file>` (test-hook builds): nothing is typed; a line `into "{title}": {describe(steps)}` is appended, e.g. `text:4 key:tab text:7 key:enter` (lengths only). `PLUME_PASSWORDS_FAKE_ADMIN=1`: every target counts as out of reach.
