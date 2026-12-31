# snap: card

Read this when you start any work on Plume Snap: what it is, where each thing lives, which file to read next.

Plume Snap captures the screen. A key freezes every screen at once; an area is dragged and drawn on right there, with two small bars beside it; then it is copied, saved, pinned, read (text), printed, recorded as a video, or shared. Secondary: a window with the history, an editor for pictures of the disk, a colour picker.

- Program `plume-snap.exe`, crate `plume-snap` (`apps/snap`), window mark `PlumeSnapWindow`, tray icon (a click captures), Run value `Plume Snap`.
- Data `%LOCALAPPDATA%\Plume\Snap\` (`settings.json`, `history.json`, `captures\`, `thumbs\`, `recording\`); saved pictures and videos in `Pictures\Plume Snap`. `PLUME_SNAP_DIR` moves both.
- Threads: UI (every window), one worker per slow task, the recorder, one listener per sound source, sharing. Network: only `src/share/`, only after a press on Share, and off while `SHARE_LIVE` is false.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| the frozen screen: choosing, moving, keys, magnifier | `src/stage/mod.rs` (`Stage`), `src/stage/over.rs` (`open`) | [frozen screen](internals-frozen-screen.md) |
| the drawing tools, undo, blur | `src/board/` (`Board`, `model::Shape`, `render`), `src/redact.rs` | [frozen screen](internals-frozen-screen.md) |
| the two bars | `src/board/bars.rs` (`place`, `Bars`) | [frozen screen](internals-frozen-screen.md) |
| what is captured, monitors, windows | `src/screen.rs`, `src/light.rs` (HDR) | [frozen screen](internals-frozen-screen.md) |
| what happens after a button | `src/ui/flow.rs` (`did`, `press`, `hear`) | [architecture](architecture.md) |
| video, sound | `src/record/` | [recording](internals-recording.md) |
| sharing | `src/share/` (`share-server/` is the server) | [sharing](internals-sharing.md) |
| Print Screen, shortcuts | `src/prtsc.rs`, `src/keys.rs`, `App::take_print` | [data](data.md) |
| a setting, a path | `src/settings.rs`, `src/files.rs` | [data](data.md) |
| the window's pages, the small cards, pins, editor | `src/ui/` | [ui](ui.md) |
| command line, env vars, test socket | `src/cli.rs`, `src/test_hook.rs` | [interfaces](interfaces.md) |

## Other files

[features](features.md), [recipes](recipes.md), [tests](tests.md), [traps](traps.md).

## Worst traps

1. What is hidden (blur, pixels) must be destroyed in the exported pixels: only `redact::cover` makes them, from averages.
2. The Print Screen setting of Windows is changed only after a yes, and always given back (`prtsc::give_back`).
3. Everything on the frozen screen is in pixels of the desktop; only `View` turns them into the window's units.
4. A window that refuses to be captured stays black or absent: never work around it.
5. A test never looks at the real screen: `PLUME_SNAP_FAKE_SCREEN`.
