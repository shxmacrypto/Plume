# calendar: features

Read this when you need to know what Plume Calendar does for the user, which code does it, its limits and defaults.

## Views (`src/ui/views.rs`, `App::range`)

| View | Range | Content |
|---|---|---|
| Month (`paint_month`) | the weeks the month needs (4 to 6) from the one holding the 1st | all-day and multi-day events as bars in lanes (`lanes`), single-day events as lines, "N more" opens the day; optional week numbers column |
| Week (`paint_week`) | 7 days from `Settings::week_start` | day heads (click: day view), all-day row (3 lanes, "N more" shows the others), hour grid (`HOUR_H` 52 px per hour, `GUTTER` 58), overlapping events side by side (`columns`), now line, drag preview |
| Day | 1 day | same as week, one column |
| Agenda (`paint_agenda`) | `AGENDA_DAYS` = 60 days from the anchor | day by day, an event of several days once; empty state with an add button |

Navigation: Prev/Next step a month, a week, a day, or 30 days (agenda); Today; the mini month in the sidebar; mouse Back/Forward buttons; wheel over the month grid changes month. The last view is remembered (`Settings::view`). Week and day views open scrolled to `day_start` (default 7:00).

## Events

| Feature | Where | Behaviour |
|---|---|---|
| New event button / N | `Id::NewEvent` | selected day; next hour when it is today, else 9:00; one hour |
| Drag on the hour grid | `Drag::Create` → `new_event` | 15-minute steps |
| Double click on the grid | `mouse_down` (`Id::Grid`) | one hour from the half hour |
| Drag or double click on month cells / all-day row | `Drag::CreateDays`, `Id::Cell`, `Id::AllDay` | all-day event over those days |
| Click an event | `Id::Occ` → `Peek` | details card: time, place, notes, calendar (read-only marked), repetition, reminder; Edit, Duplicate, Delete |
| Duplicate (details, right click, Ctrl+D) | `App::copy_occ`, `Editor::copy_of` | the event card for a new event with the same name, times, place, notes, colour and reminders, on its date field; it does not repeat; from a read-only calendar it goes to the default one |
| Next event (sidebar) | `App::next_event`, `soon` | the timed event running or coming within 7 days; one starting within 2 hours comes before one already running; a click shows its day and details |
| Double click / Enter | `edit_occ` | event card (read-only calendars only show details) |
| Move (week/day grid) | `Drag::Move` | 15-minute steps; timed events shorter than a day |
| Move to other days (month, all-day row, long events) | `Drag::MoveDays` | same wall-clock times |
| Resize (bottom edge) | `Drag::Resize` | at least 15 minutes |
| Delete (Delete key while its details are open, card, details) | `delete_occ` | Undo in the toast for 6 s, or Ctrl+Z later (the last action): `Store::restore` puts back only what that delete removed (`Removed`, calendar found by id); changes made meanwhile stay; nothing happens if that calendar was removed |
| Move, resize, save of an existing event | `App::changed` (`Undo::Change`) | the same Undo, with "Event moved" or "Event saved" (`Store::changes_since`, `Store::undo_change`) |
| Search (Ctrl+F, the magnifier) | `src/ui/search.rs`, `Store::search` | every word, without capitals or accents, in the title, place or notes of the calendars shown; one line per series (its next occurrence, else its last one); "Upcoming" then "Past"; Enter or a click shows the day and the details |
| Series | `Scope` | "this event / this and following / all events" for save, move, delete ([internals-recurrence.md](internals-recurrence.md)) |
| Read-only calendars | `delete_occ`, `move_occ` | toast "This calendar is read-only" |

## Event card (`src/ui/editor.rs`)

Title, all day toggle, start date and time, end date and time (steppers: a day, 15 minutes), repetition (none, daily, weekly with days, monthly by day or by weekday, yearly; every N; ends never / after N times / on a date), place, notes (several lines), calendar (menu of the writable ones), reminders (menu: none, or several of: at start, 5, 10, 15, 30 min, 1 h, 2 h, 1 day, 2 days and the ones the event came with; the menu stays open, a click adds or removes), colour (calendar's or one of 10). Date fields accept the quick-add date forms (`quickadd::parse_date`), time fields `14:30`, `2pm`, `14h`, `9` (`parse_time`); errors "Not a date" / "Not a time". An end before the start moves to the next day (if within 24 h) or start + 1 hour. Ctrl+Enter saves; Enter moves to the next field and saves after the last. Empty title: "Untitled".

## Quick add (title bar box, Q)

While typing, the event understood is shown under the box (name, day, hours, place) before it is added, with an Add button.

Typed sentence → event in the default calendar, in any of the 11 languages: see [internals-quickadd.md](internals-quickadd.md). The view jumps to the event's date and scrolls to its hour; toast "Event added: …". Timed events get the default reminder; all-day ones none.

## Calendars (sidebar)

| Feature | Where | Notes |
|---|---|---|
| Show / hide | `Id::CalToggle` | hidden calendars ring no reminders |
| Menu (… or right click) | `Id::CalMore` | Edit (name and colour), Export .ics, Refresh (subscriptions), Remove (confirmation) |
| New calendar | "+" → `MenuAct::NewCalendar` | name dialog |
| Subscribe | "+" → `MenuAct::Subscribe` | URL dialog; `webcal://` accepted |
| Import | "+" → `MenuAct::Import` | several files; ≤ 3 events go to the default calendar, more make a new calendar |
| Remove | `ConfirmAct::RemoveCalendar` | deletes `events\<id>.ics` at once; a new `Personal` if none is left |

Subscriptions: read-only, downloaded at subscribe time then every hour while running; error shown in the sidebar. See [internals-ics.md](internals-ics.md).

## Reminders

In the window (cards with Snooze 5 min / 30 min / 1 h, Dismiss, Open), else Plume popup in the screen corner or a Windows notification (setting). Reminders missed while closed ring if less than 15 minutes late. What was put off is kept in `reminders.json` and comes back after a restart. See [internals-reminders.md](internals-reminders.md).

## Background and start with Windows

Closing the window keeps the app near the clock (setting `background`, default on); tray menu Open / Quit. "Start with Windows" writes the Run value (`--background`).

## Settings page (`src/ui/settings_view.rs`, sidebar or Ctrl+,)

General: Language (menu: System + 11 languages), Theme (System / Dark / Light), First day of the week (Automatic / Monday / Sunday / Saturday), Time format (Automatic / 24-hour / 12-hour), First hour shown (0, 6, 7, 8, 9), Week numbers. Reminders: Default reminder (None, 0, 5, 10, 30 min, 1 h), Reminder style (Plume popup / Windows notification), Keep running near the clock, Start with Windows. About: what goes online, the time zone in use (`tzid` and Windows name), "Open the data folder".

## Command line and second launch

`.ics` files are imported, `webcal://` or `http…ics` open the Subscribe dialog filled in (the person confirms), `--background` starts hidden, `--unregister` removes start with Windows and quits a running instance. A second launch hands its arguments to the running one.

## Today page

Next events of today and tomorrow (title, times, first reminder) for Plume Suite's Today page.

## Limits

No accounts (Google, Outlook): `model::Provider` is the hook for them, only `IcsUrl` exists. No invitations, attendees or attachments. HOURLY and finer rules are not repeated. Unknown zones without a VTIMEZONE fall back to the PC's zone; a VTIMEZONE whose changes are those of no zone of Windows keeps only its standard offset. Ctrl+Z undoes one action, not several.

## What cannot be written

A full disk or a held file: a red line in the sidebar and a message (`App::trouble`), a new try at every tick (`Store::retry`), "Everything is saved again" when it works, and a question before quitting (`App::quit_unsaved`).
