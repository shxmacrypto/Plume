# apps/notepad: sticky pads and the icon near the clock

Read this when you change sticky pads (their windows, colours, saving, deletion), the tray icon and its menu, the Ctrl+Alt+N hotkey, or the background mode at sign-in.

Code: `src/pads.rs` (`PadView`, pad functions), `src/store.rs` (`Pad`, `Pads`), `src/sys.rs` (tray, hotkey, window styles), `src/main.rs` (hook on the main window).

## Data (`pads.json`)

`Pads { list: Vec<Pad>, next_id }`; `Pad { id, text, color (index into COLORS), rect: (x, y, w, h) screen pixels, on_top, open }`. `Pads.held` (not saved): the file existed but could not be read or parsed and could not yet be moved aside; while set, saving first moves the bad file to `pads.json.bad` (`.bad2`…) and never writes over it (test `unreadable_pads_are_not_written_over`). Reads retry 5 × 150 ms. `next_id` is at least max id + 1. `Pad::title()`: first non-empty trimmed line, 40 chars max with `…`.

## Windows

- Each pad is its own plume-ui window, `PadView` handler, created by `pads::open_pad`: title = pad title or "Sticky pad", size `PAD_W` × `PAD_H` = 290 × 270 (min 200 × 140), `sys::make_pad_window` (not in taskbar nor Alt+Tab, rounded corners), placed at its saved rect if larger than 50 × 50 (moved into the nearest screen when its bar could not be seen there any more: `fit`; set twice, as Windows changes the size on the way to a screen of another scale), else `place_new` (top-right of the work area under the cursor, 24 px margin, stepped 28 px per open pad, cycling every 8), `sys::set_on_top(on_top)`, accepts dropped files (they open in the main window).
- Bar `BAR_H = 34`: "+" new pad, palette, pin (on top), "…" menu (New pad Ctrl+N, Open in Plume Notepad, Delete pad Ctrl+D), close. The bar is the window's drag area. Palette mode replaces the buttons by the 6 colours.
- `COLORS`: Yellow `0xfff6bf`/`0xffe680`, Green `0xe0f5d8`/`0xbde6ad`, Pink `0xffe1ec`/`0xffbfd5`, Blue `0xdeecff`/`0xb7d3fb`, Purple `0xece3ff`/`0xd5c3ff`, Sand `0xf4e6d2`/`0xe4c9a4` (body / bar). `pad_colors`: light theme = pastel body; dark theme = dark body tinted by the bar colour, pastel bar. Bar ink `BAR_INK = 0x1d1d1f`. A new pad takes the colour after the last pad's.
- Body: an `Editor` (wrap on, no numbers, the pads' shared `Measure`, UI font 15 px), placeholder "Write something…". Keys: Ctrl+N new pad, Ctrl+D delete (asks "Delete this pad?" if not empty; Enter deletes, Escape keeps), Ctrl+W close, Escape closes the palette; others go to the editor.
- Right click in the text: Cut, Copy, Paste, Select all (Windows' own menu, `PadView::text_menu`).
- "Open in Plume Notepad": a new tab in the main window with the pad's text (the pad stays).

## Life cycle

- `pads::new_pad`: new id, on top, open, placed, shown; tray refreshed. Sources: pad "+", Ctrl+N in a pad, toolbar pad button, Ctrl+Shift+N in the main window, "… › New sticky pad", settings "New pad", tray menu, Ctrl+Alt+N anywhere (`sys::register_hotkey`; the first of N, P, J, K, H, T that AltGr does not write a character with on the person's keyboards, `sys::pick_hotkey`; its name everywhere is `sys::hotkey_name`; id `HOTKEY_ID` = `0x504E`, `MOD_NOREPEAT`; disabled with `PLUME_NOTEPAD_HOTKEY=0`; if taken by another app, a log line only), `plume-notepad.exe --pad` (sent as `pad` to a running copy).
- Typing: `PadView::sync` copies the text to `Shared.pads` and arms the 1.5 s save; `pads::flush` (called by the main window's flush) reads every open pad's text and window rect and writes `pads.json` when something changed.
- Close (X, Ctrl+W, Alt+F4): `open = false` (`Event::Close`, unless all is quitting), window closed, the pad stays in the tray list.
- Delete: removed from the list, window closed, `pads.json` written at once. No recycle bin. The last pad deleted while the main window is hidden and the Run value off: the main window is closed, so the program ends (its hook keeps the texts first).
- `pads::reopen` at start opens every pad marked open. `pads::close_all_windows` at quit closes the windows but keeps them marked open for next time.
- `pads::show_all` (tray click, settings "Show all", `pads` message) opens every pad (or makes one when there is none); `hide_all` closes them all.

## Tray icon and background mode

- `pads::refresh_tray`: the icon (`sys::tray_add` on the main window, message `WM_TRAY` = `WM_APP + 60`) is there while at least one pad exists or the Run value is set; tooltip "Plume Notepad: n pads".
- Left click: show all pads. Double click: show the main window. Right click: menu (`pads::tray_items`): New pad (Ctrl+Alt+N), up to 20 pads by title (checked when open; click toggles open/closed), Show all pads, Hide all pads, Open Plume Notepad, Quit. Commands handled by `pads::tray_command`, then `flush`.
- The icon is added again when Explorer restarts (`Event::TaskbarCreated`).
- `--background` (Run value at sign-in): the main window is created hidden, pads reopened, tray shown. A second `--background` launch while one runs does nothing.
- Closing the main window while `Shared::keep_alive()` (a pad open, or Run value on): the window flushes and hides instead of closing (tabs stay). "Quit" (tray) sets `quitting`, removes the icon and closes for real.
