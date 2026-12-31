# passwords: window, pages, controls, keys

Read this when you change painting (`src/ui/paint.rs`, `src/ui/views.rs`, `src/ui/draw.rs`), hits, the edit field or keyboard handling (`impl Handler for App` in `src/ui/mod.rs`).

## Layout constants (`src/ui/mod.rs`)

`LIST_W` 320, `ROW_H` 52, `TICK` 1, `GLIDE` 2; the others are `plume_ui::parts`' (`SIDEBAR_W`, `TITLE_H`, `PAGE_PAD`). Controls are drawn by `parts` ([parts.md](../../crates/plume-ui/parts.md)); `App::button`, `choices`, `field`, `bar` wrap them and register the clicks, cut to the page or list being drawn (`App.sight`).

## Painting order (`App::paint_all`)

Clear hits and field rects; `paint_main` or `paint_lock`; Lock and the caption buttons; `paint_menus` (new item, languages); `paint_modal`; `paint_toast`; `place_edit`. Hits are rebuilt every frame; later-added hits win (`Hits::at`).

## Title bar

Logo and "Plume Passwords" over the sidebar; on `Main`, a "Lock" button left of the caption buttons, and "Not saved yet" (`paint_unsaved`, `Hit::SaveNow`: tries again) while a change is not on the disk, on the lock screen too. `Handler::area`: Max → `Area::MaxButton` (snap layouts), other hits in the bar → control, empty bar → caption.

## Lock screen (`paint_lock`)

Centred card (max 420 px): logo, "Create your vault" / "Unlock your vault", explanation, master field with an eye button (`Hit::Reveal(F::Master)`), second field "Type it again" when creating, red error line, main button (`Hit::Submit`: "Create vault", "Unlock", or the busy label), "Unlock with Windows Hello" (`Hit::HelloUnlock`, only if Hello is on and not creating), footer "Your vault is encrypted and never leaves this PC."

## Main screen (`paint_main`)

- Sidebar (`paint_sidebar`): All items, Favorites, Logins, 2FA codes, Secure notes, Cards with counts; "FOLDERS" with a "+" (`Hit::AddFolder`) and each folder (right click: remove dialog); Bin (with its count) after Cards when it holds something; Generator, Security report, Settings at the bottom. The folders scroll between the title and the bottom rows when they do not fit (`folder_scroll`, `folder_max`; `Bar::Folders`); all are drawn, cut to that area, so that Tab and screen readers reach them; the one just opened is brought in sight (`folder_seek`).
- Bin page: each item with when it was deleted and until when it stays, "Put back", "Delete for good", and "Empty the bin".
- List (`paint_list`): search field, accent "+" (`Hit::New`, opens the kind menu under it); the pick card when the shortcut was pressed; rows with a round colour badge (`draw::badge_color` from the title, 8 colours; letter for logins, icon otherwise), title, subline (user name, host, kind name, or masked card), the live 2FA code, a yellow star for favorites. Empty texts: "Nothing here yet.", "Nothing matches your search."
- Details (`paint_detail_pane`/`paint_detail`): empty vault "Your vault is empty" + "New login"; nothing selected "Nothing selected". Header: badge, title, kind, folder and tags, star, "Edit", trash. Card of rows (`detail_rows`) each with "Copy" (its tooltip gives the keys), an eye for a secret, a link for the website, the 2FA code with its countdown (the seconds, and a bar that glides: `time_bar`, timer `GLIDE`, 31 to 62 ms, orange during the last five seconds after a fade of one; a step a second when Windows shows no animations), notes; then the login's security (`paint_health`) and the "Auto-type" card with its target line (logins with a password); "Edited {date}". Secrets are drawn in `c.secret`: never given to screen readers.
- Form (`paint_form`): title "New login"/"New 2FA code"/"New secure note"/"New card"/"Edit"; kind segmented control (new only); labelled fields; password field has eye and dice; card number and CVV have an eye; 2FA field has "From a QR picture…"; folder field followed by chips of existing folders (`Hit::FolderChip`, click again clears); strength bar under the password; "Save", "Cancel" and the error line stay at the bottom while the fields scroll.
- Generator, Security report, Settings pages (`src/ui/views.rs`): cards of rows built by `rows_card` with controls `Ctl::Toggle`, `Ctl::Choices` (segmented), `Ctl::Button`, `Ctl::Slider`, `Ctl::Drop` (language drop-down). A long subline wraps and the row grows.

Settings groups and rows: Security (Lock after; Lock when Windows locks; Clear the clipboard after; Unlock with Windows Hello; Master password "Change…"), Auto-type (Auto-type shortcut; Shortcut choice; Press Enter after the password), Your data (Import…, Export…, Restore…, Move to another password manager "Export…", Automatic copies "Go back…"), App (Keep running near the clock; Start with Windows; Theme; Language).

## Dialogs (`paint_modal`)

A backdrop over everything below the title bar (`Hit::Backdrop`, does nothing). Delete item (to the bin), Delete for good, Empty the bin, Automatic copies (a list to choose from), New folder (Name), Remove folder, Change the master password (three masked fields with one eye), Export to a CSV file (the master password; a warning), Restore from a backup (the backup's master password; while opening, the OK button reads "Opening the backup…").

## Toast (`paint_toast`)

Bottom message, wraps to two lines when long, gone after 5 s.

## The single edit control (`place_edit`)

The window has one native edit control (plume-ui). The field in `App.edit_for` gets it, placed over the field's inner rect, with `EditStyle { password: masked, multiline: Notes }`. Other fields are painted as text, dots (`DOTS`) or hint. When nothing is edited the control's text is set to `""` and hidden. `field::watch` tells it whether it holds a secret (its copies then go through `App::copy`), and `field::empty` empties the other native control (Notes has one of several lines). A field scrolled out of sight puts the control outside the window. `App.field_bg` is the colour behind it (page, lock card or dialog). Changing reveal calls `edit_mask`. Setting `edit_shown = None` forces the control to be re-created with fresh text.

## Mouse

- Actions fire on button up over the same hit as the press (`pressed`).
- Pressing outside fields on `Main` (no dialog) closes the open field.
- Slider drag (`drag`) moves continuously, saves settings on release.
- Wheel: 60 px per notch; over the sidebar, the folders when they do not all fit; else the list scrolls when the pointer is left of `SIDEBAR_W + LIST_W` on list views; otherwise the page scrolls.
- Right click on a folder: remove-folder dialog.
- Cursor: hand over hits except fields and caption buttons.

## Keyboard

| Key | Where | Action |
|---|---|---|
| Enter | edit field | dialog OK; create (moves to 2nd field first) / unlock; type the picked login; save form; in search, copy the selected password |
| Enter | window | dialog OK; type the picked login |
| Esc | anywhere | close language menu, new menu, dialog, form (asks once when something was typed), pick list, clear search, leave the field (in that order) |
| Tab / Shift+Tab | everywhere | next/previous control, in the order of drawing (plume-ui; a field reached opens at once) |
| Up, Down, Page Up, Page Down, Home, End | list, pick list, open menu | move the selection (`list_step`); Up/Down also from the search |
| Enter | on a row of the list | copy what the item is kept for |
| Ctrl+C, Ctrl+B, Ctrl+T | list | copy the password (or card number, code), the user name, the 2FA code |
| Ctrl+F | Main | focus search (leaves Generator/Report/Settings) |
| Ctrl+N | Main | new login |
| Ctrl+L | anywhere | lock |

## Language menu (`paint_menus`)

Drop-down list under (or above) the control, "System" then each language under its own name (`views::lang_choices`), check mark on the current one.
