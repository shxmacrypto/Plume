# clipboard: traps and invariants

Read this when a change touches capture, storage or the panel: these hold for a reason.

## Invariants

- **Private content is never read**: the private-format check comes before any data is fetched (`clip::read_open`, module comment of `src/clip.rs`).
- **Plume's own writes are not new copies**: `clip::read` knows them by the clipboard's owner, the main window. Write only through `clip::write_ex` with that window.
- **Of a page's address only its site is kept**: an address can hold a search, a name or a key (`clip::site`, `page::without_address`; tests look for the query in the files).
- **No limit is lowered silently**: `App::limit_to` asks with the number of items that would go.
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

- `OpenClipboard` fails while another program holds it: reads retry by timer (8 tries in about 3 s), writes retry 10 × 15 ms.
- Keys of the shortcut still held at paste time would turn Ctrl+V into Ctrl+Shift+V: `input::paste` releases Shift, Alt, Win first.
- The paste target must get the keyboard back before Ctrl+V: `SetForegroundWindow` then a 60 ms timer.
- Some apps put a DIB with all-zero alpha: made opaque (`image::fix_alpha`).
- DIBs with `BI_BITFIELDS`/`BI_ALPHABITFIELDS` need the masks counted in the BMP pixel offset (`image::dib_to_bmp`).
- Explorer restarts drop the tray icon: re-added on `TaskbarCreated`.
- A tray menu closes on outside click only if the window is foreground (`sys::tray_menu`).
- A settings or history file briefly locked by an antivirus or sync tool is retried (`read_patiently`).

- A program can announce a text and give it only when asked, or not at all while it is busy: `Read::Late`, tried again.
- **Never read an OLE copy at once** (`clip::in_two_steps`, `SETTLE`): it makes the copy of the other program fail. `dotnet_counts_once` in `test_copies.py` checks it with a program started again eight times.
- WebView2 copies for the app that shows it: the owner is `msedgewebview2.exe`, its parent is the app.

## Looks wrong but is right

- The close button hides the window; only the tray's Quit really quits (the panel shortcut must keep working).
- Right click opens a menu in the window but pins in the panel, which has no room for a menu and closes at once.
- The panel opened from Plume's own window or tray only puts the item on the clipboard (target 0), no Ctrl+V.
- `PLUME_CLIPBOARD_HOTKEY=none` in a test build still shows the configured shortcut as working (pictures of the window).
- Win cannot be captured as a modifier from the settings' capture, though `Hotkey::parse` accepts it in the file.
- Sensitive items get `hash` 0 on disk; the hash is recomputed from the unsealed text at load.
- Clearing the history keeps pins and snippets; "Clear sensitive items" removes pinned sensitive items too.
