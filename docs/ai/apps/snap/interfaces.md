# snap: interfaces

Read this when you need the command line, what Windows is asked, the environment variables or the test socket.

## Command line (`src/cli.rs`)

| Argument | Effect |
|---|---|
| none | the window |
| `--background` | only the icon (start with Windows) |
| `--area`, `--window`, `--screen`, `--all` | freezes the screen; the last two with the area already chosen |
| `--again` | the last area |
| `--text`, `--color`, `--record` | with an area, reads it, picks a colour, records |
| `--stop` | ends the recording |
| `--delay <s>` | waits first, 60 s at most |
| `--history`, `--settings`, `--page=<p>` | the window on a page |
| `<picture>`, `--edit <file>`, `--pin <file>` | draws on a file, pins it |
| `--quit` | quits the one that runs |
| `--unregister` | uninstall: Print Screen given back, no start with Windows, quits |

A second launch gives its arguments to the first and ends.

## Windows

`RegisterHotKey` (no keyboard hook), GDI `BitBlt` per monitor, DWM frame bounds, Windows.Graphics.Capture + Direct3D 11 for videos, Media Foundation (loaded when needed), WASAPI, Windows.Media.Ocr, WIC, `PrintDlgExW`, WinHTTP (sharing only), DPAPI.

## Network

Only `src/share/http.rs`, to `share::BASE` (Plume's server, `apps/snap/share-server`), after a press on Share. HTTPS, no redirect, answers of at most 64 KB. What is sent and why: [sharing](internals-sharing.md).

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_SNAP_DIR` | all | data in `data\`, saved files in `Pictures\Plume Snap\` under it |
| `PLUME_SNAP_TEST_PORT` | test-hook | test socket; no single instance |
| `PLUME_SNAP_NOACTIVATE` | all | windows never take the keyboard |
| `PLUME_SNAP_HOTKEYS=none` | test-hook | no global shortcut |
| `PLUME_SNAP_RUN_KEY`, `PLUME_SNAP_KEYBOARD_KEY` | test-hook | other registry keys |
| `PLUME_SNAP_CLIPBOARD=off` | test-hook | copies are remembered, not made (`copied`) |
| `PLUME_SNAP_FAKE_SCREEN` | test-hook | made-up monitors `x,y,w,h,percent;…` instead of the real ones |
| `PLUME_SNAP_ONLY` | test-hook | only this window title counts |
| `PLUME_SNAP_OCR=none` | test-hook | as if no language was installed |
| `PLUME_SNAP_FAKE_AUDIO` | test-hook | tones instead of the PC's sound and microphone |
| `PLUME_SNAP_FAKE_GONE=<n>` | test-hook | the made-up screen goes away after n pictures |
| `PLUME_SNAP_FAKE_DESK` | test-hook | a recording shows the made-up desktop (texts) instead of flat colours |
| `PLUME_SNAP_HDR=<white>` | test-hook | the made-up screens are in HDR, their white that many times 80 nits |
| `PLUME_SNAP_FAKE_BREAK=<n>` | test-hook | the graphics card's encoder fails after n pictures |
| `PLUME_SNAP_FAKE_MUTE` | test-hook | the graphics card's encoder never gives anything back |
| `PLUME_SNAP_RECORD_PATH=memory` | all | the slower way, without the graphics card's encoder input |
| `PLUME_SNAP_APPS` | test-hook | folder of the other apps |
| `PLUME_SNAP_SHARE` | test-hook | a server on `127.0.0.1` for the tests |

## Test socket

JSON lines on `127.0.0.1:<port>`; the list is at the top of `src/test_hook.rs`: `state`, `hits`, `click`, `key`, `print_key`, `set`, `ask`, `stage`, `mouse`, `press`, `stage_key`, `stage_type`, `card`, `card_press`, `windows`, `with`, `copied`, `printed`.
