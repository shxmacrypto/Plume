# apps/drop: the window
Read this when you change Plume Drop's window: views, cards, buttons, keys, drag and drop, painting and hits.

Paths start at `apps/drop/src/ui/`. `mod.rs`: state (`App`), actions (`App::act`), events; `paint.rs`: drawing from the state with plume-ui's shared controls ([parts.md](../../crates/plume-ui/parts.md)). Hits are `plume_ui::Hits<Id>`; an action runs on mouse-up over the same `Id` as mouse-down. What is scrolled out of its area is not clickable (`clip_hits`).

## Layout

Wide window (≥ `WIDE` = 760): a column `PANE_W` = 304 on the left (`paint_pane`, scrolls by itself: `pane_scroll`) and the page on the right (`scroll`, scroll bar that can be held). Narrower: everything in one page, and the gear (or the way back) in the title bar. Views (`View`): `Home`, `Settings`.

| Part | Painter | Contents | Ids |
|---|---|---|---|
| Connect | `paint_connect` | "Scan with your phone", QR code (a card saying why when there is none), address, Copy link, New code; one line about the firewall until a first device has come | `CopyLink`, `NewCode` |
| Devices | `paint_devices` | name, state, round button Disconnect / Forget; nothing when there is none | `Disconnect(i)`, `DevRow(i)` |
| What arrives | `paint_arrival` | see below | `GotOpen`, `GotFolder`, `GotCopy`, `GotClose` |
| Send | `paint_send` | dashed zone, Send files…, Send text…; while composing the text field, Send / Cancel | `SendFiles`, `SendText`, `ComposeSend`, `ComposeCancel` |
| History | `paint_history`, `paint_row` | up to 200 rows: picture or sign, name, state line, one direct action, "More" | `Open(id)`, `Copy(id)`, `Folder(id)`, `Stop(id)`, `More(id)`, `Row(id)`, `ClearHistory` |

## What arrives (`App.got: Option<Arrival>`)

Files from one phone that follow each other (one still running, or less than 20 s after the last) are one arrival: "Receiving from {}" with progress, then "Received · from {}": the name (or "{} files received"), up to three pictures, Open / Show in folder. A text or a link is an arrival too (Copy; Open and Copy). It stays until it is closed or replaced. `App::call` has a screen reader say it and the taskbar button flash when the window is not in front (never under `PLUME_DROP_NOACTIVATE`). In the settings, a toast says it instead (`say_away`).

## Actions of a row (`row_acts`)

The first one is what a click on the row does. Received or sent file: Open, Show in folder, "Send to your phone" / "Send again", "Remove from history"; link: Open, Copy…; text: Copy…; an offer still live: Stop (a button of the row) instead of the last two. All are in the menu (`More(id)` or a right click): `App.menu`, items `MenuItem(k)`.

## Pictures (`src/thumb.rs`)

Windows' own thumbnail of a received picture, video or PDF, asked on one thread, made no bigger than needed (`thumb::needed`: sharp on a plate of 64 DIP at the scale of the window), kept by line of the history (`App.thumbs`, a `Shelf`): the 100 drawn last, and all those of the image on screen; one let go is asked again when its line is drawn again. Lines removed or cleared take theirs with them, on the graphics card too (`forget_image`).

## Settings (`paint_settings`)

Received (folder with Open folder / Change…, text to the clipboard, links in the browser), Language, Security (text), About (text, version).

## Overlays (drawn last, in this order)

Title bar; menu (`MenuShut` under it); toast, 4 s; the connect question (`paint_ask`): while it is up, only Allow, Refuse and the window buttons answer, and Esc refuses. The field of a text being written is hidden meanwhile and comes back with its text (`compose_kept`).

## Keys and input

| Input | Effect |
|---|---|
| Ctrl+V on Home | files copied in Explorer (`CF_HDROP`, `clipboard_files`) are offered |
| Enter / Esc in the compose field | send / cancel (`Event::EditKey`) |
| Esc | close a menu; refuse a waiting device; leave Settings |
| Arrows, Home, End, Enter in a menu | `App::menu_key` |
| Files dropped on the window | `WM_DROPFILES` hook in `main.rs` → `dropped_files` → `App::share` |

## Texts

English in the code (`i18n::tr`), French in `i18n.rs`, other languages generated in `i18n_more.rs`. Holes `{}` filled in order by `fill`. Dates in rows by `paint::when` (local time).
