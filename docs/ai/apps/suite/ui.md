# suite: interface

Read this when you change what is drawn, where, its clickable places (`Id`), dialogs, keys or animations.

## Painting and hits

Controls come from the kit ([parts](../../crates/plume-ui/parts.md)); the hub registers their rectangles. Everything is
painted each frame in `Handler::paint` (`src/ui.rs`); `hits.clear()` first, then each control calls `hits.add(rect, Id)`
(through `Hub::btn`, `button`, `link`, `place`, `page_hit`). Later registrations win (menus and dialogs add a full-window
`MenuDim`/`LangDim`/`DialogDim`). While `scrolled` is true, `place` keeps only what shows in `view`. A click = `MouseDown`
and `MouseUp` on the same `Id`, then `act(id)`. `area`: above `TITLE_H` everything free is `Caption`.

Paint order:
- welcome screen: `paint_welcome`, head, toast.
- what's new screen: `video_poll`, `paint_screen`, head, toast; `cx.animate` while a video plays.
- else: the page (`paint_list` in `list.rs`, or `paint_tab`: title, `Page::intro`, the page in a column of at most
  860 px), then `frame.rs`: sidebar, window buttons, app menu, foot menu, languages, dialog, report, toast; then Windows'
  text field of the search (`place_find`).

Sidebar (`paint_side`): Apps, Today, then under "Settings" its four pages; `SIDEBAR_W`, or icons only (`NARROW_W` 60)
under 820 px. The title of a page does not scroll. `again` = a card was drawn with the height of the image before (Move,
welcome): one more image at once.

## `Id` (clickable places)

`Tab(0)` Apps, `Tab(1)` Today, `Sub(i)` (Settings pages 0 Appearance, 1 Startup and shortcuts, 2 Move to another PC, 3
Repair), `Page(n)` (a place of the current page or the welcome screen), `Scroll`, `Foot` (the narrow sidebar's menu),
`Language`, `Lang(i)`, `LangDim`, `Min`, `Max`, `Close`, `Find`, `FindClear`, `Install(i)`, `InstallAll`, `Tools(i)`,
`Open(i)` (the whole tile), `More(i)`; only in an open app menu: `SetDefault(i)`, `Remove(i)`, `MenuLine(k)`, `MenuDim`;
`AppUpdate(i)` (tile and menu), `Update`, `UpdateKept`, `Stale`, `Check`, `Site`, `Notes`, `Startup` (what's new screen),
`WhatsNew`, `Prev`, `Next`, `Dot(k)`, `Slide`, `Later`, `Skip`, `GotIt`, `Back`, `FullNotes`, `Missed`, `MissedMore`,
`VideoPlay`, `VideoSeek`, `VideoMute`, `VideoVolume`, `VideoLarge`, `VideoStage`, `DialogOk`, `DialogCancel`, `DialogDim`,
`GetStarted`, `ReportSend`, `ReportProblem`, `ReportIdea`, `ReportCopy`, `ReportSave`, `ReportDiscord`, `ReportClose`.
`i` is the app's index in `ALL`. The test hook clicks by these names (`{"cmd":"click","id":"Install(1)"}`); to press
Remove or Set as default, open the menu first (`{"cmd":"card","app":i}`).

## Menus, dialogs, messages

App menu (`card_menu.rs`): `menu_lines` gives the lines `MenuLine(k)` stands for (desktop, start, data folder); the
version, Update, Set as default and Remove are around them. Under the dots, or at the pointer (`menu_at`, right click).

One dialog (`paint_confirm`): title, empty line, text (split on `"\n\n"`), Cancel and OK (red when `danger`). Sources by
priority: `asking` (a page's `hub.ask(text, ok, danger, n)`; OK acts on the page's place `n`), `confirm` (removal),
`explain` (first "Set as default"). Esc cancels. `covered()`: a menu or a dialog is over the page. Toast: `say`, 5 s.

## Pages (`src/pages/*.rs`)

`Page` trait: `intro`, `shown`, `hidden`, `paint(hub, c, x, y, w) -> height`, `act(n)`, `event`, `state` (test hook),
`as_any`. Cards of rows: `pages/rows.rs` (`card`, `group`). Helpers on `Hub`: `page_button`, `page_switch`,
`page_choices`, `toggle` (switch + label), `page_hit`, `page_st`, `ask`, `say`. Each tab keeps its scroll; changing Settings page resets it. Place numbers per page: see the internals files
(Repair: `CHECK` 1, `REPAIR_ALL` 2, `DOWNLOAD` 3, `GO_BACK` 4, `GO_BACK_SURE` 5, `RETRY_ALL` 6, `REPORT` 7, `LINE`
100 + line, `RETRY` 300 + line; Move: `SAVE` 1 … `OPEN_FIELD` 17, `ROW` 100, `EXTRA` 200 + line × 4 + extra, `PACK_ROW`
400). Move's password field is the window's native edit (`win.edit_show`, password style, "Show" switch).

## Keys

| Key | Where | Action |
|---|---|---|
| F5 | list | refresh + check |
| a letter, Ctrl+F | Apps | search; Enter opens the first installed app, Esc clears |
| Tab, arrows, Enter, Space, menu key | everywhere | the kit's ring; the menu key opens an app's menu |
| PgUp/PgDn/Home/End | list and pages | scroll by a view − 60 px |
| Esc | anywhere | closes the language list, a menu, a dialog, the report; on the what's new screen: back (at start-up: postpone + close) |
| Enter, Esc | welcome screen | Get started |
| ←→↑↓ PgUp PgDn Space Home End | what's new | slides or page scroll |
| Space K M F J L (+ ←→↑↓ Home Esc in large view) | video slide | play, mute, large, seek |

## Animations

Feather ([internals-splash.md](internals-splash.md)); slides 340 ms ease-out cubic, automatic advance 7 s; video
frames at the screen's pace; the kit's own movements.
