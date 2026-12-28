# global: what the apps share (files, registry, messages)

Read this when an app reads or writes something another Plume program also uses, or when you look for where a shared value is stored.

## Folders

| Folder | Content | Owner |
|---|---|---|
| `%LOCALAPPDATA%\Programs\Plume` | the programs, `PlumeSetup.exe`, `WebView2Loader.dll`; `*.old*` = programs set aside by an update while open | installer |
| `%LOCALAPPDATA%\Plume` | Plume Web's data (`plume.json`...) and one folder per other app | each app |
| `%LOCALAPPDATA%\Plume\Suite\settings.json` | `lang`, `theme`, `accent`, `scale`, `glass`, `splash`: read by every app, written only by the hub | [suite](../apps/suite/internals-settings.md) |
| `%LOCALAPPDATA%\Plume\tools` | FFmpeg and yt-dlp, one copy for Web, Music, Convert, Cut | [lock](../crates/plume-update/internals-tools.md) |
| `%LOCALAPPDATA%\Plume\<App>\today.json` | what the Today page shows | [format](../crates/plume-ui/data.md) |
| `%LOCALAPPDATA%\Plume\<App>\settings.json` of Launcher, Clipboard, Passwords, Snap, Replay | the hub reads their shortcuts there (`hotkey`, `key_area`, `key_save`): a renamed setting or another way to write a key must be followed in the hub | [start-up](../apps/suite/internals-startup.md) |
| `%LOCALAPPDATA%\Plume\crashes.log` | one line per fault that closed an app of the kit; nothing sends it | [kit](../crates/plume-ui/data.md) |

The exact files of each app are in its `data.md`. In tests every folder is replaced: `PLUME_<APP>_DIR`, `PLUME_TOOLS_DIR`, `PLUME_SETUP_SANDBOX` ([ENV.md](ENV.md)).

## Order of precedence (same for language, theme, accent, size, glass)

The app's own setting when it is not "system" → the hub's `settings.json` → Plume Web's `plume.json` (language, theme, accent) → Windows.
Code: `crates/plume-ui/src/look.rs`, `crates/plume-ui/src/lang.rs`. Values are read when the program starts; the hub alone applies a change at once.
An app keeps its own accent colour when none was chosen. Details and exceptions: [api-look](../crates/plume-ui/api-look.md).

## Registry (HKCU unless said)

| Key | Written by |
|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Run` | hub and apps that can start with Windows; value names in `STARTERS` (`crates/plume-update/src/startup.rs`). Windows' own switch is `Explorer\StartupApproved\Run`: turning on must delete the mark there. Apps use `plume_ui::startup` ([data](../crates/plume-ui/data.md)) |
| `Software\Microsoft\Windows\CurrentVersion\Uninstall\...` | hub (`--register`), installer, Plume Web when alone |
| `Software\Classes\<ProgID>`, `Software\RegisteredApplications`, `Software\Plume\<App>\Capabilities` | `plume-defaults`, Plume Web, FEx, Media, Notepad, Convert. `UserChoice` is never written: only the person can choose a default app |
| HKLM `...\Image File Execution Options\notepad.exe` | Plume Notepad, elevated, only when the person replaces Windows Notepad |
| HKLM and HKCU values of the tweaks | Plume Boost, with the old value saved first |

Tests use other roots (`PLUME_DEFAULTS_ROOT`, `PLUME_SUITE_TEST_KEY`, `PLUME_TASK_STARTUP_KEY`, `PLUME_NOTEPAD_TEST_HKLM`...).

## Messages between programs

- **Second launch → open window**. `plume_ui::launch::start` holds a named mutex during startup and checks the window mark. It passes text through `WM_COPYDATA` to `Event::Opened(text)`. Pass `None` for a silent background start. Apps that keep data in memory open only on `Start::Open`. See [the window API](../crates/plume-ui/api-window.md) for `Start::Given` and `Start::Silent`. Convert, FEx, Mail, Music, Notepad, Replay and Web use their own startup logic.
  Text = the paths quoted, a word (`open`, `quit`, `panel`, `pad`...), or the arguments one per line (Replay: `--save`, `--quit`...), as each app's `interfaces.md` says. Plume Web has its own version of it in `apps/web/src/defbrowser.rs`.
  Windows drops messages sent up to a program that runs as administrator: `send_text` returns false, and the caller must cope.
- **Uninstaller → app**: the switch in the table `ONES` of `launcher/src/main.rs` (`--unregister`, `--undo-all`, `--unregister-open-with`), plus `--unregister-defaults`.
- **Hub → app**: `--install-tools [--check] [--hub]`, only for apps of 1.9.1 or later (lines on standard output); `--register-defaults`.
- **App → hub**: `--update-now`.
- **Browser extension or web page → app**: none. Links `plume-music://` open Plume Music, which asks before joining.

## Network servers on this PC

None listens on the network except Plume Drop (while its window shares) and, for media, WebRTC in Viewer and Music's phone link. Test hooks listen on 127.0.0.1 and exist only in test builds.
Addresses contacted: [HOSTS.md](HOSTS.md), with the reason in each app's `interfaces.md`.
