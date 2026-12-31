# clipboard: interfaces

Read this when you need the command line, inter-process messages, Windows interfaces, environment variables or the test socket.

## Command line (`src/main.rs`)

| Argument | Effect |
|---|---|
| none | open the window; a running one is shown (`open`) |
| `--background` | start hidden, tray icon only; a running one is left alone |
| `--panel` | a running instance opens its panel (`panel`); with none running, starts normally |
| `--unregister` | remove the Run value, `quit` the running instance and wait up to 5 s, exit (installer, Plume Suite) |

## Between processes

Window mark `PlumeClipboardWindow`; texts `open`, `panel`, `quit` via `plume_ui::window` (`Event::Opened`). The installer entry is in `launcher/src/main.rs`; the update catalog in `crates/plume-update/src/catalog.rs`.

## Windows interfaces

| What | API |
|---|---|
| clipboard notices | `AddClipboardFormatListener`, `WM_CLIPBOARDUPDATE` |
| read/write | `OpenClipboard`, `GetClipboardData`, `SetClipboardData`, `GetClipboardSequenceNumber`, `GetClipboardOwner` |
| owner exe | `QueryFullProcessImageNameW`; `CreateToolhelp32Snapshot` for the app that started a WebView2 |
| site of a web page | the formats `Chromium internal source URL`, `text/x-moz-url-priv`, `SourceURL` of `HTML Format` (read only) |
| shortcut | `RegisterHotKey` id 1 |
| paste | `SendInput` (Ctrl+V), `SetForegroundWindow` |
| caret position | `GetGUIThreadInfo` |
| sealing | `CryptProtectData` / `CryptUnprotectData` (`src/crypto.rs`, description "Plume Clipboard", no entropy, `CRYPTPROTECT_UI_FORBIDDEN`) |
| pictures | WIC |
| text of a picture | `Windows.Media.Ocr.OcrEngine` (the languages of the person's Windows) |
| name and icon of an app | `App Paths` (read), `GetFileVersionInfoW`, `IShellItemImageFactory` |
| opening a link, a folder | `ShellExecuteExW` on a thread, `plume_ui::folder::show` (`sys::Open`) |
| tray | `Shell_NotifyIconW`, `WM_TRAY` = `WM_APP + 60`, `TaskbarCreated` |

No network.

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_CLIPBOARD_DIR` | all | data folder |
| `PLUME_CLIPBOARD_TEST_PORT` | test socket in test-hook; single-instance skip in all | port |
| `PLUME_CLIPBOARD_HOTKEY` | all | shortcut instead of the setting; `none` = no shortcut (test builds still show the configured one as working: `hotkey::off_for_test`) |
| `PLUME_CLIPBOARD_FAKE_INPUT` | test-hook | clipboard writes, Ctrl+V and what would be opened logged to this file instead |
| `PLUME_CLIPBOARD_RUN_KEY` | test-hook | registry key for start with Windows |
| `PLUME_CLIPBOARD_NOACTIVATE` | all | window and panel never take the focus |
| `PLUME_CLIPBOARD_OPEN` | test-hook | with the fake input: how opening a link or a folder ends, `2000` (after that many milliseconds) or `2000 fails` |
| `PLUME_CLIPBOARD_OCR` | test-hook | `none`: as if Windows could read no language |
| `PLUME_CLIPBOARD_LISTEN` | all | `0`: do not watch the clipboard |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG` | all (plume-ui) | theme/language when "system" |

## Cargo

Package and binary `plume-clipboard`; feature `test-hook` (with `plume-ui/test-hook`), never released.

## Test socket (`src/test_hook.rs`)

JSON lines on `127.0.0.1:<PLUME_CLIPBOARD_TEST_PORT>`; `"win":"panel"` routes to the panel. 30 s answer timeout.

| `cmd` | Window | Fields / effect |
|---|---|---|
| `state` | main | page, query, rows, items (id, kind, preview, pin, app, site, count, html, secret, shown), dialog, menu (its lines), menu_at, only, banner, typing, days (the titles), used, snippets, settings, autostart, hotkey, hotkey_ok, edit_for, draft, capturing, toast, dark, visible, hwnd, panel_hwnd, dir, dirty, content_h, scroll, log |
| `state` | panel | panel state |
| `ui_lang` | main | language in use |
| `hits`, `click`, `rclick`, `press`, `release` | both | hit list; click by Debug name; `press`/`release` hold and let go (the eye) |
| `type`, `key` | both | text into the open field / panel query; a key with `ctrl`, `shift` |
| `open` | panel | open at `x`,`y` with `target` |
| `open_panel` | main | same from the main window |
| `add` | main | `kind` text/link/image/files, `text`, `html`, `files`, `w`, `h`, `hue`, `app`, `site`, `ago` (backdate) |
| `fill` | main | `n` texts at once, to measure a long history |
| `shot` | both | `file`: a .bmp of the window, taken where it is drawn (nothing on the screen is needed) |
| `snippet`, `pin` | main | |
| `capture` | main | `text`, `app`, `site`, `private`: the real keep/skip decision without the clipboard; answers `kept` |
| `capture_image` | main | a generated DIB through the real picture path |
| `roundtrip` | main | saves the real clipboard, writes item `id` (private), reads it back, restores and compares (`same_as_before`) |
| `set` | main | one setting by key |
| `prune`, `go`, `scroll`, `show`, `repaint`, `quit` | main | |
