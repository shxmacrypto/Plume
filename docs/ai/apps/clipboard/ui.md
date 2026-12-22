# clipboard: windows, pages, controls, keys

Read this when you change painting or input of the main window (`src/ui/mod.rs`, `src/ui/paint.rs`, `src/ui/settings_view.rs`) or the panel (`src/ui/panel.rs`).

## Main window layout

Constant: `LIST_TOP` 112. Everything is drawn with the kit (`plume_ui::parts`). Paint order (`App::paint_all`): header, page content (clipped, its hits too), sidebar, caption buttons, language menu, dialog, toast, then `place_edit` (one native edit control over the field in `edit_for`; placeholders "Search the history", `;sig`, `app.exe`; multiline for the snippet body).

- Sidebar (`paint_sidebar`): pages All, Text, Links, Pictures, Files, Pinned (counts), Snippets (count); at the bottom a card "Open the panel" (`Hit::OpenPanel`) with the shortcut and a status line ("Paused: nothing new is kept" in orange, "Shortcut unavailable: pick another one in Settings" in red, or "Opens the panel in any app"), then Settings.
- Header (`paint_header`): page title; subline "{n} items, newest first", "{n} found", "Kept forever. The arrows change their order." (Pinned), snippets and settings texts; on history pages a search box (`Hit::Search`) and "Clear" (`Hit::Clear`, needs a second click within 4 s: "Click again to clear"); on Snippets "New snippet".
- History (`paint_history`): `paint::cells` places the items, computed again only when they, the width or the day changed (`App::place_rows`). Lines of `ROW_H` 64 under the titles Today, Yesterday, Earlier (none on Pinned); the Pictures page shows cards side by side. A line (`paint_row`): picture or kind tile; `paint::words` gives the title and the line under it (first line and the rest of a text, host and path of a link, names and folder of files, kind and mask of a sensitive item); on the right the source app (`draw::origin`) and when (`paint::when`). Under the pointer or the arrow keys its buttons replace the right part: delete, copy, pin, open, and for a picture "Copy its text"; the eye of a sensitive item and the arrows of the Pinned page are always there. Click: copy back ("Copied"). Right click: pin/unpin.
- Empty pages: "Nothing found" + "Clear the search"; "No pins yet" + "Show all"; "Nothing copied yet" + "Open the panel"; "No snippets yet" + "New snippet".
- Snippets page: list of snippets; the editor (`paint_editor`) with Name, Trigger ("Type it in the panel to find this snippet."), Text, Save, Cancel, Delete (existing), "Ctrl+Enter saves." A snippet without a name takes the first 40 chars of its first line.
- Settings (`paint_settings`) groups: Shortcut (Open the panel: capture button; Paste after picking), History (Keep up to; Keep for; Largest picture; Keep pictures; Keep copied files; Encrypt the history; Pause; Clear the history), Sensitive copies (Hide passwords; Hide IP addresses; Hide keys and tokens; Keep them for; Never keep sensitive items; Clear sensitive items), Privacy (explanation; Ignored apps chips with remove `Hit::IgnoredRemove`, field + "Add"), General (Start with Windows; Theme; Language: the kit's menu, `paint_lang_menu`, arrows/Enter/Space/Esc).
- Dialog (`paint_dialog`): "Pin this sensitive item?" over a scrim (`Hit::Scrim`), "Pin it" / "Cancel"; Enter and Esc work.
- Toast at the bottom (`Hit::Toast` closes it; after a deletion, `Hit::Undo`).

## Main window input

| Input | Action |
|---|---|
| typing a character on a history page with no field open | goes to the search |
| Ctrl+F | search field |
| Esc | close dialog, cancel snippet editor; in the search: clear, then leave |
| Home / End / PageUp / PageDown | scroll |
| Up / Down (and Left / Right among pictures) | choose an item (`App::sel`); the list is one Tab stop |
| Enter or Space / Ctrl+Enter / Del / Ctrl+P on it | copy / open / delete / pin |
| Ctrl+Z | bring back what was just deleted |
| Down or Enter in the search | to the list |
| Enter / Tab in Name → Trigger → Body (Shift+Tab back) | next field; Ctrl+Enter in Body saves |
| Enter in the ignored-app field | add it |
| wheel | 96 px per notch; closes the open language list |
| clicks | fire on release over the same hit; a press elsewhere closes the open field |
| eye | press reveals while held; a short click reveals 5 s |

Caption: Min, Max (`Area::MaxButton`), Close (hides). Title area below 44 px is the drag caption.

## Panel (`src/ui/panel.rs`)

- Opens below the caret or mouse (`panel::place`: inside the monitor work area, 8 px margins, flipped above when no room), topmost, takes the focus unless `PLUME_CLIPBOARD_NOACTIVATE`. Hides when it loses activation, on Esc, on pick, on Alt+F4.
- 680 x 470. Search line with a blinking caret, hint "Search, or type a snippet's ;trigger"; the kinds (`KINDS`); on the left the list, rows `ROW_H` 48 from `LIST_Y` 106, numbers 1-9 on the first nine; on the right the chosen item whole (`paint_whole`), where it comes from, when, its size, its pin and, if sensitive, the eye. Empty: "Nothing copied yet" / "Nothing found". Footer (`paint_foot`): the keys that do something for the chosen item, or a notice ("Deleted" with Undo).
- Keys: Up/Down, PageUp/PageDown (7 rows), Home/End, Left/Right (kind), Enter (paste), Shift+Enter (plain text), Ctrl+Enter (open the link or folder), Del (remove), Ctrl+Z (bring back), Backspace (Ctrl: clear query), Ctrl+P (pin/unpin), Ctrl+Space (mark the line, to paste several together; Esc forgets the marks first), Ctrl+T (copy the text of a picture), Ctrl+E (paste changed: a small menu with its own arrows, Enter, 1-5 and Esc, `Panel::changes`), digits 1-9 with an empty query and Ctrl+1-9 always (paste that row), other characters typed into the query. `access::say` tells the chosen row.
- Mouse: hover selects (not while the mouse has not moved since the panel opened: `Panel::moved`); click pastes (Shift: plain; Ctrl: marks the line); right click pins; wheel scrolls 2 rows per notch.
- `Handler::area` is `Area::Control` everywhere (no caption, no resize).
