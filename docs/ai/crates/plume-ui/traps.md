# plume-ui: traps and common mistakes

Read this before changing the kit or when an app's window behaves oddly: events lost, dialogs freezing, fonts wrong, glass not showing, a second instance not found.

## Mistakes apps make

1. **Opening a modal loop inside `event`** (dialog, `TrackPopupMenu`, OLE drag and drop, a message box). The handler stays borrowed: every message meanwhile is dropped by `dispatch` (re-entrancy guard), `paint` is skipped, tasks wait. Use `Cx::after` (comment of `src/window.rs`).
2. **Forgetting `self.hits.clear()` at the start of `paint`**: old rectangles stay clickable.
3. **`area` returning `Client` for the title bar**: the window cannot be dragged or snapped. Returning `Caption` over a button: the button never gets clicks. The max button must be `Area::MaxButton` for Windows 11 snap layouts.
4. **Expecting `Event::Close` to be cancellable**: the kit destroys the window right after. To keep the app alive (tray), intercept `WM_CLOSE` in a `Window::set_hook` hook and return `Some(LRESULT(0))`.
5. **Touching the handler from another thread**: only `Sender` is `Send`. Everything else (`Window`, `Canvas`, `Gfx`) is UI-thread only.
6. **Drawing a theme surface with a changed colour** (`fade`, `over`, `mix`) and expecting shared glass: only the exact marks of `Theme::glass` are replaced (`glass_class`).
7. **EDIT `bg` not opaque or not the colour drawn under it**: a coloured box appears around the text (GDI has no alpha).
8. **Own `IDWriteTextFormat` without `Gfx::fonts_for(gfx.ui_font)`**: DirectWrite does not find the private Inter and silently uses another font.
9. **`text_block` without `clip`**: wrapped text is not cut to the rect.
10. **Unbalanced `clip`/`unclip`**, or a clip open during `glass_source`: Direct2D errors at `EndDraw`, the target is dropped and rebuilt each frame.
11. **Relying on `Options::background` for a second window**: the class brush is registered once per thread with the first window's colour.
12. **Calling `look::accent` when the user chose a colour inside the app**: Plume Suite's accent would override it. Only call it for the app's default colour.
13. **Setting `PLUME_SUITE_*` after start**: `look::hub` is cached; `look::reload()` is needed.
14. **Using `T` in an icon path**: unsupported command, the path stops there (debug assert).
15. **Two icons with the same `name`**: they share the cached geometry of the first one drawn.
16. **Counting on a timer while a page draws without end** (`cx.animate = true` on every image: a film, a level that moves). Windows hands out `WM_TIMER` only when nothing else waits, `WM_PAINT` included, and here an image always waits: `Event::Timer` may not come for as long as it lasts, and neither do the kit's own timers (tooltips). The kit does nothing about it. Either do the timed work in `paint` from an `Instant`, or let one timer pass before each image, as Plume Replay does in its `WM_PAINT` hook (`apps/replay/src/main.rs`): `PeekMessageW` for `WM_TIMER` only, `DispatchMessageW`, then look whether the window still exists (a timer may have closed it).
17. **Relying on `MouseUp` to end a drag**: it never comes when the button is released on another desktop (a question of Windows, the lock screen) or over another program. Implement `Handler::drag_lost`.
18. **Looking for the open window with `find` alone at the start**: two starts at the same moment both see nobody. `launch::start`. A program that starts itself again as administrator calls `Window::unmark` first.
19. **Calling `Window::rest` on a window that is on the screen**: it stays there with its last image. Hide it first.
20. **Expecting `create_hidden` to open maximised**: `Placement::maximized` is not kept. The app must maximise the window itself when it shows it.
21. **Doing in `paint` something that must go on while the window is minimised** (a film that moves on, a next part to start): `paint` is not called then, and is again, at once, when the window is back (`WM_SIZE`). `Resized` comes in both cases: `Window::is_minimized` says which. Pause there, or use a timer.

## Invariants of the kit

- `GWLP_USERDATA` holds the `State` pointer from `create` until `WM_NCDESTROY`, where it is reset to 0 **first**. After any call that can run a modal loop (`dispatch`), the state is looked up again (`state(hwnd)`) before writing to it: the window may have been destroyed meanwhile (an update restarting the app during a dialog). Tests `a_key_whose_dialog_outlives_the_window_writes_nothing_after` and `a_resize_whose_dialog_outlives_the_window_paints_nothing_after` guard it.
- The state is freed only when neither handler nor canvas is borrowed; otherwise it is leaked on purpose (a few bytes, never a use after free).
- A busy app never makes the thread spin: tasks are queued, not re-posted (test `a_busy_application_does_not_make_the_thread_spin`: at most 3 task messages and at least 10 timer messages in one second of a dialog).
- `wndproc` carries `#[deny(unreachable_patterns, unused_variables)]`: a message constant imported wrongly would become a catch-all binding; the compiler must refuse it (comment).
- Nothing may panic inside `wndproc` in tests (would abort): tests record and assert afterwards.
- `find` only accepts class `PlumeWindow` in a process whose exe is in the same folder as the caller (so another program carrying the same mark never receives the command line, and the `*.old` copy left by an update still counts).

## Windows quirks handled

| Quirk | Where | Handling |
|---|---|---|
| Removing the title bar but keeping shadow and snap | `WM_NCCALCSIZE` | keep Windows' left/right/bottom, restore top; add frame thickness when maximised |
| Old caption redrawn on activation | `WM_NCACTIVATE` | `lParam = -1` |
| Max button hover snap layouts | `WM_NCHITTEST` → `HTMAXBUTTON` | non-client mouse messages turned into normal events |
| Alt+key beep | handled `WM_SYSKEYDOWN` | next `WM_SYSCHAR` swallowed |
| Enter/Esc beep in EDIT | `edit_proc_inner` | matching `WM_CHAR` eaten |
| Emoji typed as two `WM_CHAR` | `State::high` | surrogates joined |
| Empty bands during live resize | `WM_SIZE` | paint at once |
| A minimised window still gets `WM_PAINT`, with a client area of the size of a title: `clamp(a, b)` with b < a in a page ended the program (Music, Create, up to 2.3.1) | `window::paint` | nothing is drawn while `IsIconic` |
| Shell submenus | hook | `IContextMenu2/3::HandleMenuMsg` in FEx |
| The keyboard goes to the window, not to its field, when it is activated | `WM_ACTIVATE` | the field that had it is focused instead of calling `DefWindowProcW` |
| `ReleaseCapture` sends `WM_CAPTURECHANGED` at once | `release` | `left` is cleared first, or every drag would be told lost |
| `WM_SETFONT` gives an EDIT margins of its own | `Edit::set_font` | `EM_SETMARGINS` 0 after it |
| `SetWindowPlacement` towards a screen of another scale resizes | `create_as` | called twice |
| A hidden taskbar cannot come up over a window that covers its edge | `WM_NCCALCSIZE` | 2 pixels left free |
| Flicker of an EDIT on glass | `paint_whole` | double-buffered paint, then `BitBlt` with caret hidden |
| `f32::round`, `powf` slow with the GNU toolchain | `glass/shape.rs` | `round_u8`, `pow_1_2` table |
| Bitmap of another DPI smeared by effects | `Stage` | resize by effects at the surface DPI |
| Device lost, or a surface refused | `Canvas::ready`, `Canvas::end`, `window::paint` | drop target, brush, bitmaps, glass; the frame is asked for again by a timer until one is drawn; the app never ends for it |
| AltGr arrives as Ctrl+Alt | `window::mods_for` | `ctrl` is false when the key writes a character |

## Things that look wrong but are right

- `ValidateRect` at the start of `paint` with no `BeginPaint`: Direct2D draws the whole window anyway.
- `WM_MOUSEWHEEL` positions are screen coordinates, so they use `screen_pt`, unlike buttons (`client_pt`).
- X button messages return 1 (`LRESULT(1)`): required by Windows for `WM_XBUTTON*`.
- `font_path` checks next to the exe first: the installer puts one `InterVariable.ttf` beside all programs instead of embedding 0.86 MB in each (comment of `FONT_FILE`).
- `text` sets the alignment on a shared cached `IDWriteTextFormat` at every call: formats are per `Font`, alignment is per call.
- `shared_pane` does not bend the background: a decision measured (comment cites about 60 MB more GPU memory for Plume Suite's cards).
- The kit has French comments in older files and English ones in newer files (`today.rs`, `dates.rs`, `glass.rs`): both are current.
