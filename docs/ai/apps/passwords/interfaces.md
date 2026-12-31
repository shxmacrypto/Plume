# passwords: interfaces

Read this when you need the command line, window messages, what other programs and the browser see, environment variables, features and the test socket.

## Command line (`src/main.rs`)

| Argument | Effect |
|---|---|
| none | open the window (or bring the running one forward with `launch::start(MARK, Some("open"))`) |
| `--background` | start hidden with only the tray icon (the Run value uses it); a running instance is left as is |
| `--unregister` | remove the Run value, tell a running instance `quit`, exit. The installer (`launcher/src/main.rs`, entry `passwords`) and Plume Suite call it on removal |

Arguments are lowercased before matching.

## Between processes

- Window mark `PlumePasswordsWindow` (`plume_ui::window::find`, `Window::mark`, `send_text`): texts `open` and `quit` arrive as `Event::Opened`.
- The update system lists it as `("passwords", "plume-passwords.exe")` (`crates/plume-update/src/catalog.rs`) and as a background app (`crates/plume-update/src/startup.rs`).

## Windows interfaces used

| What | API | Where |
|---|---|---|
| global shortcut | `RegisterHotKey`, id `0x5050`, `MOD_NOREPEAT` | `sys::set_hotkey` |
| lock notice | `WTSRegisterSessionNotification(NOTIFY_FOR_THIS_SESSION)` | `sys::watch_session` |
| tray icon | `Shell_NotifyIconW`, uID 1, `WM_TRAY` = `WM_APP + 61`, icon resource 1 | `sys::tray_add` |
| foreground tracking | `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` out of context | `autotype::watch_foreground` |
| rights of the target's program | `OpenProcessToken`, `TokenIntegrityLevel` | `autotype::out_of_reach` |
| what is over the bar of a 2FA code | `WindowFromPoint` | `sys::seen` |
| typing | `SendInput` with `KEYEVENTF_UNICODE` | `autotype::send_step` |
| clipboard | `OpenClipboard`, `SetClipboardData`, registered exclusion formats | `src/clip.rs` |
| Hello | `UserConsentVerifier`, `IUserConsentVerifierInterop` | `src/hello.rs` |
| DPAPI | `CryptProtectData`, `CryptUnprotectData` | `src/hello.rs` |
| pictures | WIC | `src/qr.rs` |
| open site | `Window::open` (default browser), only `http://` and `https://`; an address without `://` gets `https://` | `Hit::OpenUrl` |

## Network

None. The app opens no socket except the test socket of test-hook builds, bound to `127.0.0.1`.

## Link with Plume Web (the browser) and Plume Clipboard

- No direct channel: Plume Web keeps its own saved passwords. The link is a CSV export from Plume Web imported here (`csv::parse` reads its `name,url,username,password,note` layout).
- Copied secrets carry `CanIncludeInClipboardHistory`=0, `CanUploadToCloudClipboard`=0 and `ExcludeClipboardContentFromMonitorProcessing`; Plume Clipboard skips such copies and also ignores `plume-passwords.exe` in its default list (`apps/clipboard/src/settings.rs`).
- Theme and language "system" follow Plume Suite, then Plume Web (`plume_ui::look`, `plume_ui::lang`).

## Cargo

Package and binary `plume-passwords`. Feature `test-hook` (enables `plume-ui/test-hook` and `src/test_hook.rs`); never in a released build. Crypto crates: `aes-gcm` 0.10, `argon2` 0.5, `hmac`, `sha1`, `sha2`, `zeroize`; QR: `rqrr`. Dev: `qrcode`.

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_PASSWORDS_DIR` | all | data folder |
| `PLUME_PASSWORDS_TEST_PORT` | test-hook (read in all builds by the single-instance check) | test socket port; no global shortcut; a second instance may start |
| `PLUME_PASSWORDS_NOACTIVATE` | all | never take the focus (`SW_SHOWNOACTIVATE`) |
| `PLUME_PASSWORDS_FAKE_INPUT` | test-hook | auto-type writes lengths to this file instead of typing |
| `PLUME_PASSWORDS_FAKE_ADMIN` | test-hook | every window counts as run as administrator (`autotype::out_of_reach`) |
| `PLUME_PASSWORDS_FAKE_CLIPBOARD` | test-hook | copy and clear only logged; `held:N`: the first N clearings find it held by another program |
| `PLUME_PASSWORDS_ALTGR` | test-hook | pairs key + letter (`Aą`): what Ctrl+Alt with a key writes |
| `PLUME_PASSWORDS_FAKE_HELLO` | test-hook | `yes` verifies; any other value refuses; set means "available" |
| `PLUME_PASSWORDS_RUN_KEY` | test-hook | registry key instead of the Run key |
| `PLUME_PASSWORDS_CLIPBOARD_TEST` | unit tests | run the real clipboard test |
| `PLUME_PW_NEWER_OUT` | unit test `write_newer_backup` (ignored) | where to write a "newer version" backup (password "newer master 3333") |

## Test socket (`src/test_hook.rs`)

One JSON object per line on `127.0.0.1:<PLUME_PASSWORDS_TEST_PORT>`, one JSON answer per line, 30 s timeout. Answers never contain a secret (lengths only).

| `cmd` | Fields | Does |
|---|---|---|
| `state` | | screen, view, busy, error, unlocked, entries (id, kind, title, folder, favorite, has_password, has_totp, tags count), visible, folders, selected (code_digits, password_len), form, modal, modal_error, restoring, changing, locks, edit_for, edit_shown, masked, pick, bin, folder_scroll (scroll, its end), copies, offer_copy, unsaved, rescued, hotkey_used, pending_autotype, query, type_target, shown, generated_len, generated_strength, report, toast, clip_pending, hello_on, hello_ok, subs, settings, dark, page_h, log, search_field, hwnd, paints, menu_lang, lang_list, lang, text |
| `hits` | | every hit as `{id: "<Debug of Hit>", rect}` |
| `click`, `rclick` | `id` | press the hit whose Debug text equals `id` (e.g. `Nav(Generator)`) |
| `type` | `text` | set the open field (`error: "wait"` if the field has not moved yet) |
| `key` | `vk`, `ctrl`, `shift` | Enter, Esc, Tab go to the open field; other keys to the window |
| `hotkey` | `title` | `App::on_hotkey(0, title)` |
| `other` | `title` or null | fake last other window |
| `set` | `key`, `value` | change one setting through JSON, then `settings_changed` |
| `import` | `path` | CSV import |
| `restore` | `path` | open the Restore dialog for that file |
| `select` | `i` | select the i-th visible row |
| `scroll` | `y` | page scroll |
| `wheel` | `x`, `y`, `dy` | the mouse wheel at a point of the window |
| `clipboard_now` | | the time to clear a copied password has come |
| `hide` | | as if the close button had hidden the window |
| `end_session` | | as if Windows were closing |
| `lock`, `quit`, `repaint` | | |
| `shot` | `file` | a picture of the window (.bmp), taken where it is drawn: works on an invisible desktop too; the native field is not in it |
