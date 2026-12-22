# calendar: interface

Read this when you change the window of Plume Calendar: layout, views, overlays, dialogs, hit ids, keys, mouse and drags.

Controls are those of the kit ([parts](../../crates/plume-ui/parts.md)); `App::button`, `App::choices`, `App::field_box`, `App::sheet`, `App::foot`, `App::bar_of` are the small bridges.

## Layout (`src/ui/paint.rs`)

- Title bar row (`parts::TITLE_H`): the **quick-add box** (`Field::Quick`), min/max/close. While typing, `paint_understood` shows under it the event the sentence makes (`App::understood`) with an Add button (`Id::QuickAdd`).
- Toolbar (`TOOLBAR_H` 52): period title (`period_title`: "November 2026", "Nov 9 – 15, 2026"…; smaller when it does not fit), Prev/Today/Next (`Id::Prev`, `Id::Today`, `Id::Next`), view choices (`Id::Tab(View)`).
- Sidebar (`parts::SIDEBAR_W` 216): New event (`Id::NewEvent`), mini month (`Id::MiniPrev`, `Id::MiniNext`, `Id::Mini(day number)`, a band over the week shown), "Calendars" with "+" (`Id::CalAdd`) and one row per calendar (`paint_cal`: `Id::CalToggle(i)`, more button `Id::CalMore(i)`, sign and tooltip for read-only, downloading, error); the rows scroll (`side_scroll`). At the bottom the next event (`paint_next`, `Id::NextEvent`) and Settings (`Id::Settings`).
- Main area: the view or the settings page.

## Views (`src/ui/views.rs`)

An event on one line is always drawn by `bar`: its colour on the left edge, its name, then its time when both fit; filled for whole days, plain for one with an hour.

| View | Hit ids | Notes |
|---|---|---|
| Month | `Id::Cell(day)`, `Id::More(day)`, `Id::Occ(i)` | as many weeks as the month needs (`weeks_of`, 4 to 6); bars for all-day/multi-day (lanes, cut where a column is full, to the edge when they go on), lines for single-day events, "N more" as a pill |
| Week / Day | `Id::DayHead(day)`, `Id::AllDay(day)`, `Id::AllDayMore`, `Id::Grid(day)`, `Id::Occ(i)`, `Id::Resize(i)` | all-day row up to 3 lanes, "N more" shows them all (`allday_open`); today's column tinted from its name down; the time it is in the margin; `block`: the name takes the lines it needs, the time and the place what is left; an event takes the free columns beside it (`spread`) |
| Agenda | `Id::AgendaRow(i)` | date on the left, card of events on the right; an event of several days is said once ("until …"); calendar names only when several are shown |

Scroll bars `Id::Bar(k)` (0 hours, 1 agenda, 2 settings, 3 calendars) are dragged (`drag_bar`, `pull`).

`App::geo` (`Geo`) keeps the last layout so the pointer maps to a day (`day_at`) or an instant snapped to 15 minutes (`grid_instant`).

## Overlays (drawn above, in this order of priority for Esc)

| Overlay | State | Ids |
|---|---|---|
| Scope question "only this / this and following / all" | `App::scope` | `Id::ScopeThis`, `Id::ScopeNext`, `Id::ScopeAll`, `Id::ScopeCancel` |
| Search | `App::search` (`src/ui/search.rs`) | `Field::Search`, `Id::Search` (opens it), `Id::SearchRow(k)`; arrows and Enter from the box |
| Confirm (remove a calendar, quit while something is not saved) | `App::confirm` | `Id::ConfirmOk`, `Id::ConfirmCancel` |
| Dialog (new calendar, subscribe, name and colour) | `App::dialog` (`DlgKind`; `Rename(i)` also shows the colours, `Id::MenuColor(k)`) | `Field::Dialog`, `Id::DlgOk`, `Id::DlgCancel` |
| Event card | `App::editor` | `Field::Title`, `Location`, `Notes` (several lines), `StartDate`, `StartTime`, `EndDate`, `EndTime`, `Interval`, `Count`, `Until`; `Id::EdAllDay`, `EdFreq(0..4)`, `EdDay(wd)`, `EdMonthBy(bool)`, `EdEnds(0..2)`, `EdCal` and `EdReminder` (menus, `editor_menu`), `EdColor(Option)`, `EdStep(field, ±1)`, `EdSave`, `EdCancel`, `EdDelete` |
| Menu (also over the event card; closed first by Esc) | `App::menu` (`Menu`, `MenuAct`) | `Id::MenuItem(k)`; calendars, "+", an event (right click: Edit, Duplicate, Delete), languages, the card's calendar and reminder |
| Details card | `App::peek` (`Peek`) | `Id::PeekEdit`, `Id::PeekCopy`, `Id::PeekDelete`, `Id::PeekClose`; lines: time, repetition (`editor::describe`), place, reminders, calendar, notes |
| Toast | `App::toast` | `Id::Undo` when it offers Undo |
| Reminder cards | `App::alerts` | `Id::AlertSnooze(i, minutes)`, `Id::AlertDismiss(i)`, `Id::AlertOpen(i)` |
| Behind modals | | `Id::Scrim` closes light overlays |

Settings page (`paint_settings`): choices and switches `Id::Set(key, value)`, `Id::LangMenu`, `Id::OpenData`, back `Id::SetBack`; scrolls with the wheel (`settings_scroll`).

## Text fields

One native edit control (`plume-ui`) at a time: `App::edit_for` says which `Field` should be open; `sync_edit` (after each paint) shows it at `edit_rect` with the field's text selected. Date, time and number fields are typed into `Editor::buf` and read when the field is left (`commit_field` → `Editor::commit`). Clicking elsewhere commits the field (the quick-add box just closes, keeping its text). With `PLUME_CALENDAR_NOACTIVATE` and the window inactive, the control is not shown (tests type through the socket). It is hidden while a menu is open over the event card.

## Keyboard (`App::key`, `App::edit_key`)

| Key | Action |
|---|---|
| Left / Page Up, Right / Page Down | previous / next period |
| Up / Down | month: selected day ±7; week/day: scroll 48 px; agenda: scroll 72 px |
| T | Today |
| M, W, D, A | month, week, day, agenda |
| N | new event |
| Q | quick-add box |
| Ctrl+F | search |
| Ctrl+Z | undo the last delete, move or change |
| Ctrl+, | settings |
| Enter | open the card of the event whose details are shown |
| Delete | delete the event whose details are shown |
| Ctrl+D | duplicate the event whose details are shown |
| Esc | closes, in order: menu, scope, confirm, dialog, card, menu/details, settings |
| Menu open: Up, Down, Home, End, Enter | move, choose |
| Quick-add: Enter / Esc | add the event and clear / clear and close |
| Dialog: Enter / Esc | OK / cancel |
| Card: Tab, Shift+Tab, Enter | next, previous field; past the ends, the other controls (kit); Enter saves after the last ( title, start date, start time, end date, end time, place, notes; all-day skips times); in the notes Enter is a new line |
| Card: Ctrl+Enter | save |

While a modal (card, dialog, scope, confirm) is open, other keys are ignored (Tab and the arrows of choices are the kit's).

## Mouse

| Gesture | Result |
|---|---|
| Click | `act(id, 1)` when press and release hit the same id |
| Double click on an event / agenda row | event card |
| Double click on a month cell or all-day row | new all-day event |
| Double click on the hour grid | new one-hour event at the half hour |
| Drag on the hour grid | new timed event (15 min steps) |
| Drag on month cells / all-day row | new all-day event over the days |
| Drag an event (> 5 px) | move (grid: 15 min; elsewhere: whole days) |
| Drag a block's bottom edge | resize (min 15 min), cursor `SizeNS` |
| Right click on a calendar row / an event | their menus |
| Wheel | week/day grid or all-day row: scroll 72 px per notch; agenda: scroll; month grid: previous/next month; settings, calendars: scroll |
| Mouse Back / Forward | previous / next period |

The title bar is a caption except where a hit is (`Handler::area`); maximize button is `Area::MaxButton`.

## Theme and colours

`theme_for(set)`: dark from the setting or `plume_ui::look`; accent `#0ea5e9` (dark) / `#0284c7` (light) unless Plume Suite's look gives one. Event colours: the event's own, else its calendar's (`Store::color`); fills from `event_colors`.

## Popup window (`src/popup.rs`)

Separate small window (see [internals-reminders.md](internals-reminders.md)): ids `Close`, `Open(i)` (the card), `Snooze(i, minutes)`, `Dismiss(i)`.
