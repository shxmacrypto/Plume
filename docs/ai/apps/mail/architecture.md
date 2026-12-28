# mail: architecture

Read this when you change start-up, threads, how engine news reach the window, timers, or shutdown of Plume Mail.

## Start-up (`src/main.rs`, `main`)

1. First argument kept only if it starts with `mailto:` (case-insensitive) and is longer than 7 chars.
2. `Store::open()` (profile folder; see [data.md](data.md)).
3. Window mark: `PlumeMail-<16 hex>` = `stable_hash` of the lower-cased profile path. A test profile gets another mark, and an older version already open is still found (the hash does not depend on the Rust version).
4. `already_open(mark, link)`: named mutex `Local\<mark>`. If it already exists, find the window by its mark and `send_text` the link or `"open"`; this process then exits only if the window answered yes. A window that is closing (or has a `WM_CLOSE` waiting, `close_waits`) refuses: the new start waits for the mutex, which becomes its own when the other process ends, and opens its window (10 s at most).
5. `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, `OleInitialize`.
6. `Settings::load(dir, test)` where `test` = `PLUME_MAIL_PROFILE` is set (then nothing is read from Plume's `plume.json`).
7. `plume_ui::window::create` with title `Plume Mail`, size 1180×760, minimum 780×610, saved placement, `activate` false when `PLUME_MAIL_NOACTIVATE` is set. The handler is `App::new`.
8. `win.mark(&mark)`; a window hook turns `WM_CLOSE` into hiding while something is still leaving (`App::leaving`) or when the icon near the clock is wanted, refuses `WM_COPYDATA` once the window goes, ignores a `WM_CLOSE` asked before the last start it took over (`asked_before`: Windows can deliver the hand-over while it hands out the close), and handles the icon (`sys::WM_TRAY`); then `App::ready` (first launch: account dialog; else bring back an unsent message and those that were leaving) and `App::compose_to(link)`.
9. Test builds: `test_hook::start(win)`. Then `window::run()`.

## `App::new`

Builds the state, starts `watch_updates` (thread: `plume_update::should_check`, `newer_release`; result sets `App::update`), reads the accounts (`start_accounts`; unreadable: `no_accounts`, tried again by `TIMER_ACCOUNTS`), starts one `MailBox` per account (`start_box`), opens the first account's inbox (`open_folder`), sends `Command::Sync` for every other inbox, and arms `TIMER_SYNC` every 180 s.

## Threads

| Thread | Owner | Work |
|---|---|---|
| UI thread | `App` (all state) | painting, input, timers, dialogs; never waits for the network |
| Per account: worker + IDLE watcher | `mail_core::engine::Engine` in `MailBox::engine` | IMAP/SMTP; see the mail-core architecture |
| Account check | spawned by `App::account_ok` | `check::check` |
| MX question | spawned by `App::ask_domain` | `discover::mx` + `providers::of_mx` |
| Autoconfig | spawned by `App::look_up` | `discover::autoconfig` |
| OAuth wait | spawned by `App::sign_in` | `oauth::finish` (600 s) |
| First words | spawned by `App::find_previews` | reads the kept `.eml` of the shown folder |
| Update check | spawned by `App::watch_updates` | `plume_update::newer_release` |
| Test hook | `test_hook::start` | TCP listener on `127.0.0.1:PLUME_MAIL_TEST_PORT` |

Every background thread returns to the UI through `Window::sender()` → `Sender::send(|handler, cx| ...)`, downcasting the handler to `App`. Results that may be stale are checked on arrival: account checks by `checking == Some(id)` (`tries` counter), lookups by the domain still matching, OAuth by `OAuth::Waiting` still being the state.

## Engine news (`App::on_news`)

`start_box` gives each `Engine` a closure that posts `App::on_news(serial, news, cx)`. `serial` (from `App::serials`) identifies this start of the account; news whose `(account id, serial)` matches no live `MailBox` are dropped. This is what makes a removed or re-configured account's late news harmless.

| News | Effect |
|---|---|
| `Folders` | `MailBox::folders`, window title |
| `Messages` | clears `MailBox::error`; unread count; Today line; `look_for_new` (notification); `older`: how many more the server has; if it is the shown folder: `messages`, `regroup`, deselect if the open message left |
| `Left` | the messages moved or removed are gone for good (`App::left`) |
| `NoCopy` | toast: the message left, its copy could not be put in Sent (or the account has no Sent folder) |
| `Message` | fills `Reading` (paragraphs, links) if it is still the open message |
| `Sent` | `App::on_sent_out` (a message of the outbox, matched by account id whatever the serial), else `App::on_sent` |
| `DraftSaved` | re-sync the folder if it is the shown one; `App::on_draft_saved` |
| `Found` | adds older server hits to `messages`, stores `found`, `regroup` (only for the shown folder) |
| `Changed` | queue `(b, folder)` in `pushed`, arm `TIMER_PUSH` 400 ms |
| `Working` | `MailBox::work` (line under the folder's name) |
| `Failed` | `stayed`: messages that did not leave are shown again (`App::stayed`); `MailBox::error`; toast unless it is the same trouble as before or that account is the one shown |

## Timers (`Handler::event`)

| Id | Constant | Period | Action |
|---|---|---|---|
| 1 | `TIMER_SYNC` | 180,000 ms | `sync(false)` |
| 2 | `TIMER_TOAST` | 4,500 ms once | hide toast |
| 3 | `TIMER_SEARCH` | 450 ms once | `search_text` (server text search) |
| 4 | `TIMER_PUSH` | 400 ms once | `Command::Sync` for each queued pushed folder |
| 5 | `TIMER_KEEP` | 15,000 ms | `keep_unsent`; stopped when no compose dialog |
| 6 | `TIMER_SEND` | `Settings::undo_send` s once | `App::release`: the waiting message leaves |
| 7 | `TIMER_LEAVE` | 2,000 ms | `wait_to_leave`: the hidden window closes when all is done, or when nothing moves any more |
| 8 | `TIMER_MOVE` | 500 ms | `commit_moves`: moves whose time to undo has passed go to the server |
| 9 | `TIMER_ACCOUNTS` | while needed | reads or writes `accounts.json` again |

## Other window events

- `Event::Opened(text)`: a second launch sent `"open"` or a `mailto:` link: bring to front (unless `PLUME_MAIL_NOACTIVATE`) and `compose_to`.
- `Event::EndSession` (Windows ends): `keep_unsent` and the settings at once. `Event::TaskbarCreated`: the icon comes back.
- `Event::SystemTheme`: rebuild `Theme`.
- `Event::Resized` / `Scale`: `place_edit` so the shared edit control follows its field.
- `Event::EditChanged`, `EditKey`, `EditBlur`: the single Windows edit control lent by `plume-ui` (search box or the active dialog field).

## Re-configuring an account (`App::account_done`)

The secret is written first (`Store::set_password`; failure keeps the dialog with `password_not_kept`). Editing: the old `MailBox` is removed (dropping its `Engine` stops its threads and makes its store writes no-ops), a new one is started and put back at the same index. Then `accounts.json` is saved and the inbox opened.

## Shutdown

`WM_CLOSE` first asks `App::leaving`: messages waiting in the outbox are released, moves are asked, and the window hides and closes when the servers have done it all (`Engine::owes`); what a server did not answer stays on disk with the doubt. A second launch meanwhile shows the window again (`App::come_back`, `App::stay`). With `Settings::tray` closing only hides; Quit in the icon's menu ends the program. `Event::Close` → `App::on_close`: `keep_unsent`, save window placement in `settings.json`. Dropping `App` drops every `Engine`; workers log out on their own threads.
