# apps/boost: window, hits, dialogs, keys

Read this when you add a control, a page or a dialog, or change painting, scrolling or keyboard handling.

## Frame

- Drawn by hand with plume-ui (Direct2D). `App` implements `Handler` (`paint`, `event`, `area`, `cursor`).
- Controls are drawn by plume-ui's `parts` ([parts.md](../../crates/plume-ui/parts.md)): `App::button`, `toggle`, `choices`, `folds`, `begin_scroll` / `end_scroll` in `src/ui/paint.rs` wrap them and register the clicks, cut to the scrolled area (`App.sight`). Caption: any point with no hit and y < 44 is `Area::Caption` (drag) unless a dialog is open; `Hit::Max` → `Area::MaxButton` (snap layouts), Min/Close → `Area::Control`.
- Colours: `Pal::new(dark)` from `plume_ui::Theme` with Boost's accent `ACCENT_DARK` 0x22d3ee / `ACCENT_LIGHT` 0x0891b2, unless Plume Suite's Appearance picked another accent; `Pal.skin` is the `Theme` given to `Canvas::skin`.
- `paint_all` (`src/ui/paint.rs`): background, sidebar, page, caption buttons, modal, toast, language list on top.
- Icons: `src/ui/draw.rs` (`ic::...`, 16×16 strokes) plus plume-ui icons. `draw::graph`: the last readings as a line, filled underneath.

## Hits

`enum Hit` in `src/ui/mod.rs`. Each paint rebuilds `App.hits`; a click outside the part of a page in sight is not registered (test builds keep it, so that a script can click by name). A click is MouseDown + MouseUp on the same hit (`act`). The test hook clicks by `format!("{:?}", hit)`.
Main groups: navigation (`Nav`), Tweaks (`Profile`, `Tick` = the switch, `Expand`, `Apply`, `Discard`, `UndoAll`), `Fold(id)` (a folded paragraph), Changes (`UndoTweak`, `ApplyAgain`, `SnapRestore`, `SnapOpen`, `BackupInstall`, `BackupWithout`), Overview (`Measure`, `StartProfile`), settings (`Choice(key, i)`, `Toggle(key)`, `LangOpen`, `LangShut`, `Lang`), Processor (`Choice("min_ac"...)` keys from `LIMIT_ROWS`, `CpuAttrib`), Graphics (`Card`, `KnobStep`, `Slider`, `FanMode`, `FanFixed`, `FanPoint`, `GpuTry`, `GpuStock`, `GpuDiscard`, `GpuTest`, `Profile*`, `Monitor`), dialogs (`ModalOk`, `ModalCancel`, `ModalSwitch`, `Inert` covering the page), `Toast`, `Scrollbar`.
`Hit::Choice(key, i)` goes to the Processor page when `key` starts with `min_`, `max_`, `boost_`, `epp_` or `park_`, or is one of `MODE_ROWS` (`mode_ac`, `mode_dc`: the power mode); else to `settings_act` (`theme`).

## Scrolling and dragging

Per-page scroll in `App.scroll` (`HashMap<Page, f32>`), clamped to `content_h − view_h`. Wheel: 56 px per notch (no scrolling while a dialog is open). Scrollbar thumb drag (`drag_scroll`). Slider drag (`drag_knob` → `slide_to`) with mouse capture.

## Keyboard

- Dialog open: Esc = `ModalCancel`, Enter = `ModalOk`.
- Language list open: arrows, Home, End, Enter or Space (choose), Esc (`lang_key`); the wheel closes it.
- Tab, Enter, Space, arrows in choices and sliders: plume-ui. No other shortcuts.

## Dialogs (`enum Modal`, painted in `paint_modal`)

| Modal | OK | Cancel / other |
|---|---|---|
| `Confirm { ids, offs, restore }` | undo `offs`, apply `ids` (restore point needs admin → `Elevate(RestorePoint)`) | switch = `ModalSwitch` (saves `restore_point`) |
| `Elevate(Why)` | `App::elevate` (Restart as administrator) | close |
| `RestoreFailed { ids, offs, reason }` | apply without restore point | close |
| `UndoAll` | undo everything (admin needed → `Elevate(Undo)`) | close |
| `Done { applied, back, failed, after, older_point }` | close | `older_point`: says that Windows kept an earlier restore point |
| `BackupMissing { pending }` | Install Plume Backup | middle button "Apply without Plume Backup"; Cancel |
| `Keep` | Keep | Revert; middle "Stability test"; shows "Going back in {} s" |
| `Stress` | Stop | Stop; progress "{} s of {} s" |
| `StressDone { result, reverted }` | close | |
| `Restore { dir, lines, admin }` | restore (nothing to change → toast) | close |
| `GpuReverted { reason }` | close | |
| `Waiver { stock }` | accept Intel's waiver, then Try (`stock`: Stock settings) | close |

## Timers

`TOAST` = 2 (4500 ms; hides after 4400 ms), `flows::KEEP_TIMER` = 3 (every 250 ms during Keep).

## Other events

`Event::SystemTheme` re-themes when `theme` is `system`; `Event::Opened` (second launch) brings the window to front; `Event::EndSession` puts an unanswered try back and saves; `Event::Close` see [architecture.md](architecture.md).

## Monitor window (`src/ui/monitor.rs`)

330×420 (min 280×300), always dark, topmost (`SetWindowPos` `HWND_TOPMOST`, no activate), own caption (y < 34) and close button; graphs from `Live.hist`. Closing it is noticed at the next live tick.
