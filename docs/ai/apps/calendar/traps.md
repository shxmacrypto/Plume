# calendar: traps and invariants

Read this before changing Plume Calendar: rules that must hold, decisions that look odd, and Windows quirks handled. The reason given comes from a code comment unless said otherwise.

## Invariants

- **All-day values are floating midnights, not instants** (`date.days() * DAY`, end exclusive). Convert to the PC's midnights only for display (`Store::occurrences`), and back with `App::to_store`. Mixing the two shifts all-day events by the UTC offset.
- **Repeating events expand on the wall clock of their own zone** (`Event::zone`), so 09:00 stays 09:00 across DST; never expand in UTC for timed events.
- **EXDATE, RDATE and RECURRENCE-ID must be in the series' form** (date versus time, same time of day), else they match nothing: `ics::form_of` converts on read (RECURRENCE-ID at the end of `parse`, once the series is known), `write` writes RECURRENCE-ID like its series.
- **`Store::version` must change with every edit** (`touch`), or `occs` (cached by range and version) shows stale events.
- **Each change saves its calendar file at once** (`save_cal`); what failed is in `Store::unsaved` and is tried again: never ignore its `false` by clearing that list.
- **Series move on the wall clock** (`shift_series`, `save_series`, `shift_overrides`), never by adding seconds to instants: an hour would be gained or lost across a clock change.
- **`OccRef` names an event by calendar id, UID and occurrence**, not by place: `Store::find` gives the place now.
- **`events` and `cals` share indices**; `Occ.cal`/`Occ.ev` and `OccRef` are indices: recompute after any removal (`save_series` and `send_to` return the new place). Anything kept across user actions names its calendar by id (`Removed::cal` for Undo).
- **Undo puts back only what its delete removed** (`Store::restore`): never a whole-calendar snapshot, which would undo changes made meanwhile.
- **Kept file lines must stay one line each**: `safe_line` refuses CR, LF and other control characters on reading and on writing.
- **An address from the command line or another launch is never subscribed to directly**: it only fills the Subscribe dialog (a subscription contacts that address every hour).
- **A list or event file that could not be read is never written over** (`hold_list`, `held` until `release` could read it or move it aside); unreadable files are moved aside (`.bad`), not deleted.
- **A shared budget limits rule expansion per view** (1,000,000 periods, 2,000 occurrences per series): rules with COUNT from long ago are walked from their start and must not freeze the window.
- **Subscribed calendars are read-only**: editing, moving and deleting their events is refused; their file is replaced by each download.
- **Quick-add words that are ordinary words of another language belong in the `*_OWN` tables**, not the shared ones ("mon", "segunda", "van", "tue", "per", "bis"...).
- **English month names alone may come before the day** (`MONTHS_EN`): otherwise a name like Polish "Mai" before "3 maja" would be read as May 3.
- Texts: English in the code, French in `src/i18n.rs` (`fr`), the others generated in `i18n_more.rs`; `tr` returns the generated text first. Never edit `i18n_more.rs`.

## Looks wrong, is right

- `calendars.json` is rebuilt from `events\*.ics` when it is damaged: subscription addresses are lost but events are not (comment in `Store::load_in`).
- One Windows notification for all the reminders of a check: a click does not say which notification it was on.
- Reminders that fell due before start are shown only if less than 15 minutes late (`App::new` clamps `last_check`).
- The test port disables single-instance hand-off so tests can run beside the user's instance.
- `Zone::Fixed` for a described zone is the last resort: only when no zone of Windows has the same changes this year.
- Saving an event from the card re-writes its times in the PC's zone (`Editor::build` sets `tzid` to `Zone::local().tzid()`), even if it came from another zone (code).
- Etc/GMT signs are inverted on purpose (POSIX): `Etc/GMT-2` is UTC+2 (comment in `Zone::lookup`).
- `refresh_due` moves `refreshed` and saves the list **before** downloading, so a download that crashes the program is not retried in a loop at the next start (comment).
- Imports of three events or fewer go into an existing calendar; more create a new one (README and code).
- The user agent for subscriptions is a desktop Chrome string (`net::UA`), copied from Plume Music's helper (module comment; the reason for that agent is not given).
- Hidden calendars do not ring reminders (code: `occurrences` skips them).
- The native edit control is not shown while the window is inactive under `PLUME_CALENDAR_NOACTIVATE`: showing it would bring the window to the front (comment).

## Windows quirks

- `TzSpecificLocalTimeToSystemTimeEx` / `SystemTimeToTzSpecificLocalTimeEx` work only from 1601; years are clamped to 1601..30000 and the bias alone is used on failure.
- The tray menu calls `SetForegroundWindow` before `TrackPopupMenu`: the menu closes on a click elsewhere only if the window is in front (comment in `sys::tray_menu`); a `WM_NULL` is posted after it (code).
- A notification needs the tray icon: `sys::notify` adds it if missing (it is removed at quit).
- `read_patiently` retries reads 5 times because antivirus or sync programs hold files for a moment (comment).
- WinINet reads only what has arrived, with a 120 s total deadline: a server that trickles bytes would otherwise hold the refresh forever (comment in `net::request`).
