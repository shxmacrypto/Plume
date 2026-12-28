# snap: tests

Read this when you run or add tests.

## Run

```
cargo test -p plume-snap
cargo build --profile fast -p plume-snap --features test-hook
python apps\snap\tests\ui\test_snap.py      the frozen screen, the bars, drawing, copying, saving, the first question
python apps\snap\tests\ui\test_record.py    recording, both ways, pause, a PC that stops (ffprobe reads the files when present)
python apps\snap\tests\ui\test_share.py     sharing, against a small server of its own on 127.0.0.1
python apps\snap\tests\ui\test_more.py      reading text, colours, pins, the editor, the delay, the history
python apps\snap\tests\ui\test_kept.py      nothing is lost when a file cannot be written; the window during a recording; shortcuts being typed
python apps\snap\tests\ui\pictures.py       pictures of every window, themes, languages and scales
```

`PLUME_SNAP_EXE` gives another program, `PLUME_SNAP_SHOTS` another folder for the pictures (default `%TEMP%\plume-snap-shots`).

## Unit tests by file

| File | What they hold |
|---|---|
| `src/area.rs` | rectangles, negative coordinates, handles, arrows, attraction of the windows' edges |
| `src/board/*.rs` | tools, undo, typing, bars always whole, hidden parts destroyed in the export |
| `src/stage/mod.rs` | the main flow without a window: drag, click on a window, keys, double and right click |
| `src/redact.rs` | nothing of the detail is left under blur and pixels |
| `src/screen.rs`, `src/pic.rs` | monitors, several screens in one picture, sizes refused |
| `src/history.rs`, `src/settings.rs`, `src/files.rs` | limit, search, damaged files, defaults |
| `src/keys.rs`, `src/prtsc.rs`, `src/cli.rs` | shortcuts, Print Screen taken and given back (a test registry key), command line |
| `src/record/*.rs` | clock, mixer, sizes, a file written, tidied and rescued with the real encoder, pictures that wait for the encoder, a real window (it needs the visible desktop: on another one Windows refuses to capture it) |
| `src/share/*.rs` | index first, addresses, redirects refused, links checked, key sealed, off by default |
| `src/i18n.rs` | every text has its French |

## Rules of the scripts

The screens are made up (`PLUME_SNAP_FAKE_SCREEN`, just above the real desktop), and so are the windows on them and the sound. The pictures are asked to the program's own windows (`PrintWindow`). The real screen, clipboard, registry, folders, microphone and network are never used.

## Not covered

The real global shortcut and Print Screen, real windows recorded by Windows.Graphics.Capture on several GPUs, a screen really unplugged, a PC really put to sleep, another default sound device, screens of different scales side by side on a real desktop, a real printer, a real microphone, whether Windows needs a new session to let Print Screen go.
