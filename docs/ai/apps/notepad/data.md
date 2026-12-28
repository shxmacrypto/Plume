# apps/notepad: files, settings and registry keys

Read this when you add a setting or need every file and registry value Plume Notepad reads or writes.

## Folder

`store::dir()` = `PLUME_NOTEPAD_DIR`, else `%LOCALAPPDATA%\Plume\Notepad` (temp folder if `LOCALAPPDATA` is missing). Held by one process at a time (`store::hold`): a second one, elevated or not, keeps its session, backups, pads and later settings writes in `<dir>\second` (`second-3`… for a third). JSON files are written with `store::write_atomic` (temp `<name>.tmp`, `sync_all`, rename).

| File | Content | Written |
|---|---|---|
| `settings.json` | `store::Settings` (below) | each settings change; window placement at flush |
| `session.json` | `Session { tabs: [TabInfo], active }` | `App::flush` when changed |
| `tabs\<id>.txt` | UTF-8 text of an unsaved or dirty tab | `App::flush` (1.5 s after changes, focus loss, close, session end) |
| `pads.json` | `Pads { list: [Pad], next_id }` | `pads::flush`, delete, quit |
| `session.json.bad`, `pads.json.bad` (`.bad2`…) | an unreadable file kept aside | at start / before the next save |
| `in-use` | empty; held open by the Plume Notepad that works in the folder | start |
| Today page file | unsaved tab count for Plume Suite (`plume_ui::today::publish`) | after a session write |

Formats: [internals-files.md](internals-files.md) (session, backups), [internals-pads.md](internals-pads.md) (pads). `TabInfo.enc`/`eol` are serde names of `Encoding` / `Eol` (`Utf8`, `Utf8Bom`, `Utf16Le`, `Utf16Be`, `Ansi`; `Crlf`, `Lf`, `Cr`).

## Settings (`store::Settings`, `#[serde(default)]`)

| Key | Type | Default | Effect |
|---|---|---|---|
| `theme` | string | `"system"` | `system`, `dark`, `light` |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL` |
| `wrap` | bool | `true` | word wrap (Alt+Z) |
| `numbers` | bool | `false` | line numbers |
| `zoom` | f32 | `1.0` | text size factor, 14 px × zoom; clamped 0.5..4.0 on load and on change, steps of 0.1 |
| `font` | string | `"mono"` | `mono` (Cascadia Mono, else Consolas) or `sans` (the UI font) |
| `status` | bool | `true` | status bar |
| `spell` | bool | `true` | wrong words underlined, in notes and text files |
| `placement` | `[x, y, w, h, maximized]` or null | null | main window place |
| `recent` | list of paths | absent when empty | the 12 files opened or saved last, newest first (`Settings::used`; written with the session, `App::flush`) |

Not in settings.json (read from the registry each time): the IFEO redirection, the Run value, the file-type registration.

## Registry

| Where | Value | When |
|---|---|---|
| `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe` (+ its notepad.exe filter subkeys) | `Debugger` = `"%ProgramFiles%\Plume\Notepad\plume-notepad.exe" --ifeo` (the protected copy) | switch "Open Plume Notepad instead of Windows Notepad" (admin) |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` | `Plume Notepad` = `"<exe>" --background` | switch "Open my pads when I sign in" |
| `HKCU\Software\Classes\PlumeNotepad.txt`, `…\Applications\plume-notepad.exe`, `…\<ext>\OpenWithProgids`, `HKCU\Software\Plume\Notepad\Capabilities`, `HKCU\Software\RegisteredApplications` | ProgID, verbs open/print/printto, capabilities | "Default app for text files › Choose…" (and `--register-defaults`) |

All removed by `--unregister` (IFEO through a UAC prompt if needed). Details: [internals-registry.md](internals-registry.md). Test builds write only under `HKCU\Software\PlumeNotepadTest\…` (`PLUME_NOTEPAD_TEST_HKLM`, `PLUME_NOTEPAD_TEST_HKCU`).

## Protected copy

`%ProgramFiles%\Plume\Notepad\plume-notepad.exe` while the replacement is on (Administrators own it, ordinary users only read and run it). See [internals-registry.md](internals-registry.md).

## Files beside a saved document

During a save: `~<name>.<pid>-<n>.plume-tmp` (new text) and `~<name>.<pid>-<n>.plume-old` (the replaced file, deleted at once). Neither stays after a normal save.

## Limits

Files over 512 MB are not opened (`MAX_FILE`). Pads in the tray menu: first 20. Undo history: unbounded per tab (a file read again adds only the lines that differ), not saved across restarts.
