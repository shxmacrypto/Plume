# mail: interface

Read this when you change what the window shows, a dialog, a menu, a shortcut, a hit zone, or the layout of Plume Mail.

## Painting model

`App::paint_all` (`src/app/view.rs`) repaints everything from state each frame and registers clickable rectangles in `App::hits` (`Hits<Id>`) while painting. Controls are those of the kit ([parts](../../crates/plume-ui/parts.md)): `App::button`, `App::field`, `App::bar` and `App::st` are the small bridges. Order: sidebar, then the page (`Page::Mail`: list, actions, message; `Page::Settings`), caption buttons, dialog (`paint_sheet` in `src/app/forms.rs`), menu, toast. Later layers are hit first; the caption buttons are registered again over a dialog. `Handler::area` maps `Id::Max` to the maximize button area, `Min`/`Close` to controls, an empty title bar (also over a dialog's veil) to caption.

## Layout (`Lay`)

- Sidebar: `parts::SIDEBAR_W`. List: 37 % of the rest, clamped 264..380. Message: the rest, under the title bar.
- The title bar row holds the search field (over the list) and the actions on the message (over the message).
- List rows `ROW_H` = 70: sender and date, subject, first words.
- On the settings page `Lay::read` is the page's scrolled area and `Lay::list` is empty.

## Sidebar (`paint_nav`)

New message (`Id::New`, off without an account); per account a heading (`Id::Account(b)`, opens its inbox): soft circle with its initial, address, red dot with the error as tooltip, "…" on hover (`Id::AccountMore(b)`, same menu with a right click); its folders (`Id::Folder(b, f)`, `Canvas::nav`, indented by `depth`; a `no_select` folder is only text), unread count except Drafts/Sent/Trash; "Add an account" (`Id::AddAccount`). This part scrolls (`nav_scroll`, `Id::NavBar`). At the bottom: the update button when `App::update` is set (`Id::Update`), Settings (`Id::Settings`).

## List (`paint_list`, `paint_row`)

Search (`Id::Search`, `Id::SearchClear`), folder name, line with the counts or the account's `Work`, Sync (`Id::Sync`). When the account has an error and is idle, a red card gives it in full (`Id::StatusError`: opens the account settings with the error). Rows are `Canvas::list_row` (one Tab stop): unread dot, initial on a colour that depends on the address (`soft_color`), sender (recipients in Sent/Drafts), date (`date_text`: time, "Yesterday", weekday, day and month, full date), subject, paperclip, star, first words when known (`App::previews`). `Id::Row(row)` selects; `Id::RowFlag(row)` (star, shown when flagged or hovered) flags without opening; `Id::ThreadToggle(row)` (count pill) opens or closes a conversation. Right click: `message_menu` without opening the message. Empty states: `Canvas::empty`.

## Message (`paint_actions`, `paint_message`)

Actions: Reply (with its word when there is room), Reply all, Forward, Archive (when `archive_of()` finds a folder), Move to (`Id::MoveTo`), Delete, Unread, Flag, and "…" (`Id::More`, everything again). What does not fit leaves by the end of a fixed order of usefulness. Names and shortcuts: `App::hint_of` (tooltips).

Then, in a column of 680 at most: subject, `paint_people` (initial, name, address, full date, To/Cc), attachment cards (`Id::Attachment(i)`, a warning sign when `can_run`), the text, `paint_foot` ("Edit the draft" in Drafts, "Links (n)" when there are some, "Copy the text", "Shown as plain text" with the full sentence as tooltip for HTML mail). Quoted passages (`quotes`, `Quote`) are folded behind `Id::Quote(k)`; quoted lines lose their `>` and get a bar per depth (`unquote`). Heights are recomputed only when the width changes (`laid_for`).

## Settings page (`src/app/settings_view.rs`)

Accounts (`AccountEdit`, `AccountSign`, `AccountRemove`, `AddAccountHere`: its own id, two controls of one image must not share one), New mail (`Toggle("notices")`, `Toggle("notice_names")`, `Toggle("tray")`), Messages (`Toggle("threads")`, `Choice("undo_send", k)` over `DELAYS`), Appearance (`LangMenu`, `Choice("theme", k)`), version. The names "Theme" / "Language" and their choices are cut from the existing texts "Theme: dark" by `split`.

## Menus (`Menu`, `Item`, `paint_menu`)

`Item { label, action, icon, keys, ticked, danger }`; `action: None` is a separation line (it counts in `Id::Menu(i)`). Menus: a message (`message_menu`), folders to move to (`move_menu`), an account (`account_items`), languages, links (`links_menu`: `host — full URL`, "Write to <address>"), senders (`sender_menu`). `Id::MenuDim` or Esc closes; Up/Down and Enter choose (`Menu::at_key`). In the compose dialog the native edit is hidden while the menu is open and comes back with `close_menu`.

## Dialogs (`Sheet`)

One Windows edit control is moved onto the active field (`open_field`, `field_box`, `place_edit`, called at the end of each paint); other fields are painted as text. Buttons are at the bottom right (`foot`), Tab goes on to them after the last field.

| Sheet | Fields (index) | Buttons |
|---|---|---|
| `Sheet::Account` | 0 name, 1 address, 2 password (masked; `Id::SheetReveal`), 3 incoming `host:port`, 4 outgoing `host:port` | Cancel, Add/Save (off while checking or blocked), provider page (`Id::Page`), "Change" the known servers (`Id::Servers`), Look them up / Use them (`Id::LookUp`, `Id::UseFound`), Add anyway (`Id::SheetAnyway`), Sign in with Microsoft in place of field 2 (`Id::SignIn`) |
| `Sheet::Compose` | 0 To, 1 Cc, 4 Bcc (beside Cc), 2 Subject, 3 body (multi-line) | From (`Id::From`, menu, with 2+ accounts), Attach (`Id::Attach`), Save draft (`Id::SaveDraft`), file chips (`Id::Chip(i)` removes), Cancel, Send; suggestions (`Id::Suggest(k)`) under the address field |
| `Sheet::Signature` | 0 text (multi-line) | Cancel, Save |
| `Sheet::Confirm` | none | Cancel, action (red when `danger`) |

Account dialog: fields 3 and 4 are shown only when `AccountForm::shows_servers()` (unknown provider, or asked for); otherwise one line says the servers. `open_field(3 | 4)` opens them. Texts of the advice and of a confirmation are measured after the first paint (`App::measure`) and the layout re-placed. A blocked Microsoft account hides fields 2–4.

## Keyboard (`App::key`, `App::edit_key`, `App::field_key`)

| Keys | Action |
|---|---|
| Up / Down / Home / End | previous / next / first / last row (opens it) |
| Left / Right | close / open the conversation of the selected row |
| Space, Page Down / Page Up | scroll the message |
| Delete, Backspace | delete |
| Enter (nothing chosen) | open the first message |
| Ctrl+Shift+A, Ctrl+Shift+V | archive, move to a folder |
| Menu key | the menu of the chosen message |
| Shift+Up / Shift+Down, Ctrl+A | choose several messages; all of them |
| Ctrl+Z | bring back the message that has not left yet, else what was just deleted, archived or moved |
| Ctrl+, | settings page |
| F5 | sync now |
| Esc (main) | leave the settings page, else the choice of several messages, else clear the filter |
| Ctrl+N, Ctrl+R, Ctrl+Shift+R, Ctrl+L | new, reply, reply all, forward |
| Ctrl+F / Ctrl+E / Ctrl+K | search box |
| Ctrl+U, Ctrl+D | read/unread, flag |
| In search: Esc / Enter, Down, Tab | clear and close / go to first row |
| In dialogs: Tab, Shift+Tab | next / previous field (compose order To, Cc, Bcc, Subject, body: `COMPOSE_ORDER`); past the last or the first one, the dialog's buttons |
| Enter | next field (a new line in a message); in a message nothing is sent without Ctrl; validates on the last field, with Ctrl, or on the password when both servers are valid (`enter_is_enough`) |
| Esc | close the dialog (compose: saves a draft first; account check in progress: stop the check) |
| Suggestions open: Up/Down, Enter/Tab, Esc | move, accept, hide |

While a menu or dialog is open, other keys are swallowed (Tab goes to the kit). The settings page keeps Ctrl+N, F5, Esc and Tab.

## Mouse

Click = press and release on the same `Id`. Ctrl+click and Shift+click on a row choose several (`App::pick`, `pick_to`). Wheel scrolls the pane under the pointer; ignored while a dialog or menu is open. Scroll bars (`NavBar`, `ListBar`, `ReadBar`, `PageBar`) are dragged (`App::drag`, `pull`). A click outside the search box closes it.

## Toasts

`App::toast(text)`: 4.5 s, `Canvas::toast`. While a sent message waits (`App::pending`), "Sending…" with Undo (`Id::UndoSend`) takes its place; else, while messages taken out can come back (`App::undoable`), what was done with Undo (`Id::UndoMove`).

## Window title

`<folder label> - <account address> - Plume Mail`, or `Plume Mail`.
