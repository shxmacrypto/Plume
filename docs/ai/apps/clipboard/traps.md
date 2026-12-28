# clipboard: traps and invariants

Read this when a change touches capture, storage or the panel: these hold for a reason.

## Invariants

- **Private content is never read**: the private-format check comes before any data is fetched (`clip::read_open`, module comment of `src/clip.rs`).
- **Plume's own writes are not new copies**: `Model.own_seq` must be set from every `write_ex` result, or each paste would be captured again.
- **A history or settings file that cannot be read is never overwritten**: moved aside as `.bad…`, or `hold` stops saving for the session (comments of `Store::load_from`, `Settings::load`; tests `unreadable_history_is_kept`, `locked_settings_are_not_written_over`).
- **Picture numbers never reuse a file's number**: `next_id` is raised past `images\` (comment in `Store::load_from`, test `kept_history_keeps_its_pictures`).
- **Orphan pictures are only deleted when it is safe** (a history read, nothing set aside or held).
- **Sensitive items are sealed on disk whatever the encrypt setting**, never searched by content, never logged in clear; pasting them back marks the copy for exclusion from Windows' history.
- **Every file is written through `store::write_synced`** (flushed before the rename): a power cut never leaves an empty history.
- **A write that failed is said** (`Model.unsaved`, `NotKept`): never a silent loss when the disk is full.
- **Paste goes only to the window the panel was opened over** (checked again at the `PASTE` timer).
- **The window never waits for a save**: the saver thread writes, the pictures of the "encrypt" setting too; only quit and sign-out wait (`Saver` doc comment).
- **Nothing that can run Windows' message loop is called with the `Model` borrowed or in an event** (opening a link, a disk that may not answer): a second borrow ends the app.
- **The `hash` format is saved**: changing `store::hash` would break dedupe with old items (comment "stays the same from one version of Plume to the next").

## Windows quirks handled

- `OpenClipboard` fails while another program holds it: reads retry by timer (6 × 80 ms), writes retry 10 × 15 ms.
- Keys of the shortcut still held at paste time would turn Ctrl+V into Ctrl+Shift+V: `input::paste` releases Shift, Alt, Win first.
- The paste target must get the keyboard back before Ctrl+V: `SetForegroundWindow` then a 60 ms timer.
- Some apps put a DIB with all-zero alpha: made opaque (`image::fix_alpha`).
- DIBs with `BI_BITFIELDS`/`BI_ALPHABITFIELDS` need the masks counted in the BMP pixel offset (`image::dib_to_bmp`).
- Explorer restarts drop the tray icon: re-added on `TaskbarCreated`.
- A tray menu closes on outside click only if the window is foreground (`sys::tray_menu`).
- A settings or history file briefly locked by an antivirus or sync tool is retried (`read_patiently`).

## Looks wrong but is right

- The close button hides the window; only the tray's Quit really quits (the panel shortcut must keep working).
- The panel opened from Plume's own window or tray only puts the item on the clipboard (target 0), no Ctrl+V.
- `PLUME_CLIPBOARD_HOTKEY=none` in a test build still shows the configured shortcut as working (pictures of the window).
- Win cannot be captured as a modifier from the settings' capture, though `Hotkey::parse` accepts it in the file.
- Sensitive items get `hash` 0 on disk; the hash is recomputed from the unsealed text at load.
- Clearing the history keeps pins and snippets; "Clear sensitive items" removes pinned sensitive items too.
