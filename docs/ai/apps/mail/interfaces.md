# mail: command line, messages, environment, test hook

Read this when you launch Plume Mail from elsewhere, pass it a `mailto:` link, drive it from a test, or need its build features and variables.

## Program

`plume-mail.exe`, package `plume-mail` (`apps/mail/Cargo.toml`), version in that file. Resources (icon `assets/brand/plume-mail.ico`, version info, manifest) by `build.rs` through `tools/icon_res.rs`. Release builds use the Windows subsystem (no console).

## Command line

| Argument | Effect |
|---|---|
| none | open (or bring the running window forward) |
| `mailto:...` (first argument, longer than 7 chars, case-insensitive prefix) | open a compose dialog filled from the link (`message::mailto`: to, cc, subject, body only) |

Anything else in the first argument is ignored. No code in `apps/suite`, `crates/plume-defaults` or `launcher` registers Plume Mail as the `mailto:` handler: the link arrives only when something launches the program with it.

## Single instance

- Named mutex `Local\PlumeMail-<16 hex>` (hash of the lower-cased profile path, `store::stable_hash`).
- The window is found by the same mark (`Window::mark`, a window property; `window::find`).
- A second launch sends `"open"` or the link with `WM_COPYDATA` (`Window::send_text`, 5 s timeout, also grants foreground rights). The first window gets `Event::Opened(text)` → bring to front, `App::compose_to`.
- A window that is closing answers no: the second launch waits for the mutex and opens its own window. After 10 s without either, it opens too.

## Hosts contacted

The account's IMAP and SMTP servers; DNS MX and `https://autoconfig.<domain>` / `https://<domain>/.well-known/...` only while adding an account with an unknown domain (MX automatically when leaving the address field, autoconfig only on "Look them up"); `login.microsoftonline.com` for Microsoft sign-in (only in builds with a client ID); the release check of `plume-update` (when `plume_update::should_check` allows it). Links open in the default browser only on click. See [mail-core interfaces](../../crates/mail-core/interfaces.md).

## Cargo features

| Feature | Effect |
|---|---|
| `test-hook` | enables `mail-core/test-hook` and `plume-ui/test-hook`, compiles `src/test_hook.rs`, `App::opened`, `PLUME_MAIL_TEST_SECURITY`. Never in a release. |

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_MAIL_MS_CLIENT_ID` | build time, all | Microsoft client ID compiled into `mail-core` (`MS_CLIENT_ID`); absent: Microsoft accounts shown as unsupported |
| `PLUME_MAIL_PROFILE` | test builds for the folder; all builds for `Settings::load` | test profile folder; also stops reading `plume.json`; in test builds `App::open_url` records URLs in `opened` instead of opening them |
| `PLUME_MAIL_NOACTIVATE` | all | window opens without focus; never brought to front (OAuth return, second launch) |
| `PLUME_MAIL_NO_PUSH` | all | no IDLE watcher thread (polling only) |
| `PLUME_MAIL_TEST_PORT` | test | port of the test hook on `127.0.0.1` |
| `PLUME_MAIL_TEST_SECURITY` | test | `plain` or `tls` for every server typed in the account form, whatever the port |
| `PLUME_MAIL_TEST_TRUST`, `PLUME_MAIL_TEST_VAULT`, `PLUME_MAIL_TEST_MX`, `PLUME_MAIL_TEST_AUTOCONFIG`, `PLUME_MAIL_TEST_OAUTH` | test | engine test sources; see mail-core interfaces |
| `PLUME_MAIL_TEST_SLOW_READ` | test | milliseconds before attached files are read |
| `PLUME_TEST_SAVE`, `PLUME_TEST_FILES` | test (`plume-ui`) | answers of the Save As and Open dialogs |

## Test hook protocol (`src/test_hook.rs`)

One JSON object per line on `127.0.0.1:<PLUME_MAIL_TEST_PORT>`, one JSON line back. Each command runs on the UI thread; 15 s timeout (`{"error":"timeout"}`).

| `cmd` | Arguments | Effect |
|---|---|---|
| `state` | | the whole state: accounts (email, servers, folders, work, error text, unread, pins), `cur`, rows, messages, `sel`, `reading`, `links`, `filter`, `edit`, `edit_text`, `sheet` (account fields with the password masked, provider, advice, lookup, oauth and its URL; compose fields, bcc, files, `arriving`...), `unread_kept`, `suggest`, `found`, `threads`, `signature`, `menu` (labels, without the lines), `page`, `outgoing` (`[subject, can be undone]`), `parting` (ids of the accounts to remove), `picked`, `older`, `leaving`, `undoable`, `told` (notifications: title, text), `icon`, `shown_window`, `no_accounts`, `undo_send`, `previews`, `quotes`, `opened`, `toast`, `hover`, `dark`, `lang`, `ui_lang`, `lay` |
| `hits` | | every hit rectangle with its `Id` as text |
| `mouse` | `id` (an `Id` as `Debug` text, e.g. `"Row(0)"`) or `x`,`y`; `type`: `move`, `wheel` (`dy`), `right`, else click; `ctrl`/`shift`/`alt` | synthesized events |
| `key` | `vk`, modifiers | `Event::Key` |
| `edit` | `text` | sets the edit control text and sends `EditChanged` |
| `editkey` | `vk`, modifiers | `Event::EditKey` |
| `field` | `i` | opens dialog field `i` |
| `page` | `page`: `mail` or `settings` | shows that page without closing anything |
| `size` | `w`, `h` | resizes the window |
| `update` | `text` | pretends a newer suite exists |
| `close` | | closes the window |
| `notice` | | as a click on the notification |
| `quit` | | as Quit in the icon's menu |
| `active` | `on` | the window is told it is in front, or not |
| `end_session` | | as the end of the Windows session |

The Python driver is `apps/mail/tests/ui/mail.py`; see [tests.md](tests.md).

## Shared with the suite

- Theme, accent and language follow `plume_ui::look` / `plume_ui::lang` and `%LOCALAPPDATA%\Plume\plume.json` unless set in Plume Mail.
- Update button: `plume_update::newer_release`, `plume_update::open_suite_update`.
- Today page line: `plume_ui::today::publish_keyed`.
