# calendar: repeating events (RRULE, exceptions, series edits)

Read this when you change how repeating events are parsed, expanded, shown, edited or moved: `src/recur.rs`, the series parts of `src/model.rs`, and the repetition controls of the event card.

## Supported RRULE subset (`RRule::parse`)

| Part | Field | Accepted |
|---|---|---|
| `FREQ` | `freq: Freq` | `DAILY`, `WEEKLY`, `MONTHLY`, `YEARLY`. Anything else (HOURLY, MINUTELY, SECONDLY) makes the whole rule `None` (the event is then a single event) |
| `INTERVAL` | `interval` | ≥ 1; default 1 |
| `COUNT` | `count` | number |
| `UNTIL` | `until: Until` | `Until::Date` (8 chars), `Until::Utc` (`...Z`), `Until::Local` (wall time in the event's zone). Time part must be all digits |
| `BYDAY` | `by_day: Vec<(i32, u32)>` | `MO`…`SU` with optional ordinal (`2TU`, `-1FR`, `+1MO`); weekday 0 = Monday |
| `BYMONTHDAY` | `by_month_day` | ±1..31, not 0 |
| `BYMONTH` | `by_month` | 1..12 |
| `BYSETPOS` | `by_set_pos` | non-zero |
| `WKST` | `wkst` | `MO`…`SU` (0 = Monday) |
| anything else | `extra` | kept verbatim and written back |

A malformed known part makes the whole rule `None` (the `RRULE` line is then kept as written, see [internals-ics.md](internals-ics.md), and the event shows on its own date). `RRule::understood` is false when `extra` holds `BYYEARDAY`, `BYWEEKNO`, `BYHOUR`, `BYMINUTE`, `BYSECOND` or `RSCALE`: such a rule yields only the event's own start (never dates it does not mean) and is written back unchanged. Optional leading `RRULE:` is stripped. `RRule::to_ics` writes parts in a fixed order (`FREQ`, `INTERVAL` if > 1, `COUNT`, `UNTIL`, `BYDAY`, `BYMONTHDAY`, `BYMONTH`, `BYSETPOS`, `WKST` if not Monday, then `extra`).

## Expansion (`RRule::expand_within`)

Signature: `(start: Wall, zone: &Zone, dur, (from, to), max, budget: &mut u32) -> Vec<i64>`. Works on **wall-clock dates in the event's zone**: each candidate day keeps the start's time of day (`Wall { date, secs: start.secs }`) and is converted with `zone.to_utc`, so a 09:00 meeting stays at 09:00 across daylight saving changes. All-day events use `Zone::Utc` on floating midnights.

1. The start itself is always the first occurrence (counted toward `COUNT`), kept if it touches the range.
2. Without `COUNT`, jump to the period just before `from - dur - 2 days` (`periods_until`) instead of walking from the start. With `COUNT` every period from the start is walked (needed to count).
3. For each period `k` (`period`): candidate days, sorted:
   - Daily: `start + k*interval` days, filtered by `day_allowed` (BYMONTH, BYMONTHDAY, BYDAY as filters).
   - Weekly: the week (`week_start(wkst)`) `k*interval` weeks later; BYDAY days in it (or the start's weekday); BYMONTH filter; BYSETPOS.
   - Monthly: month `k*interval` after the start's; skipped if BYMONTH excludes it; `month_days` = BYMONTHDAY days (filtered by BYDAY weekday), else BYDAY with ordinals (`nth_weekdays`: 0 = all, n-th, -1 = last), else the start's day number (skipped when the month is too short); BYSETPOS.
   - Yearly: year `k*interval` later. BYDAY alone (no BYMONTH, no BYMONTHDAY) counts weekdays over the whole year (`nth_weekdays_of_year`); otherwise `month_days` in the months of BYMONTH, or in every month when BYMONTHDAY is given without BYMONTH (RFC 5545), or in the start's month; BYSETPOS.
4. Days not after the start are skipped. Stop at UNTIL (`passed_until`: date, UTC instant or local wall time), at `to`, at year 9999, at `COUNT`, or at `max` results.
5. Kept when `s < to && s + max(dur, 1) > from` (multi-day occurrences that started before the range still show).

Safety limits: `guard` 200,000 periods; 2,000 empty periods in a row ends a rule that never matches (31 February); a shared `budget` of periods per view (`Store::occurrences` starts it at 1,000,000; `occurrences_within` takes the caller's) so a calendar full of old COUNT rules cannot freeze the window. Each series returns at most 2,000 occurrences per view.

## Occurrences on screen (`Store::occurrences`)

For each visible calendar and event:
- A changed occurrence (`recurrence_id` set) is shown as itself, with `rid = recurrence_id`.
- A series (`Event::repeats`: rule or RDATE): rule expansion plus `rdates` touching the range (RDATE alone: the start counts as first), deduplicated; minus `exdates` and minus starts replaced by a changed occurrence of the same UID (`overridden`).
- `Occ { cal, ev, start, end, all_day, rid }`: all-day occurrences become local midnights of the PC's zone (`tz::day_start`).
- Sorted: all-day first, then by start, longer first.

## Editing a series

The UI asks "only this / this and following / all" (`Span::This | Following | All`; `Scope`, `ScopeAct::Save | Move | Delete`) when the occurrence belongs to a series (`Store::in_series`) and has an `rid`. A changed occurrence whose series is not in the calendar (an invitation to that one alone) is an event like any other: `replace_event`, `delete_event`, no question; given a repetition on the card it becomes a series of its own, with a new UID.

| Action | This event | All events |
|---|---|---|
| Delete (`apply_scope`) | `Store::skip_occurrence`: adds an EXDATE; a changed occurrence is removed and its rid added as EXDATE to the master | `Store::delete_event` on the master: removes the series and every changed occurrence of the UID |
| Move by drag | `Store::change_occurrence(master, rid, moved copy)` | `Store::shift_series(master, by, longer)` |
| Save from the card | `Store::change_occurrence` | `Store::save_series(master, ev, occ_start)` |

**This and following** (`Span::Following`): `Store::split_series(cal, master, rid)` ends the series before `rid` (UNTIL, or COUNT less what came before) and makes a new one from `rid` on, with a new UID, the rest of the count, and the exceptions and changed occurrences from then on; the action is then done to the whole new series. `None` when nothing comes before `rid`: the action is for all.

- `change_occurrence`: new event with the master's UID, no rule, no EXDATE/RDATE, `recurrence_id = rid`, fresh `stamp`; replaces an earlier change of the same rid.
- `shift_series`: on the wall clock of the series' zone, so that an hour stays the same hour on both sides of a clock change; moves start, end, every EXDATE and RDATE; the days of the rule follow a change of day (`RRule::moved`: BYDAY, BYMONTHDAY); UNTIL follows; changed occurrences move with their rid (`shift_overrides`).
- `save_series`: the card was built for occurrence `occ_start`; the series moves by `ev.start - occ_start` and takes the new details. RDATEs stay (shifted) unless the series loses its rule. If the series stops repeating or switches all-day/timed, all its changed occurrences are dropped; otherwise they shift. When the form or the rule changed, `drop_unmatched_overrides` removes changed occurrences whose rid is no longer an occurrence (kept when the budget ran out). It returns where the series is now: the occurrences that went may have been before it in the list.
- Dragging an occurrence that is already a changed occurrence moves it without asking.

## The card's repetition controls (`src/ui/editor.rs`)

`Editor.freq` 0 none / 1 daily / 2 weekly / 3 monthly / 4 yearly; `interval` (1..999, stepper); weekly `days` (at least one kept); monthly by day of month or by weekday (`month_by_weekday`: `rank_in_month` gives 1..5 or -1 for the last); ends never / after `count` (1..9,999) / on `until` date (not before the start). `Editor::rule` starts from the original rule (`keep_rule`) when the frequency is unchanged so parts the card does not show (BYMONTH, BYSETPOS, extra) survive; a weekly BYDAY equal to the start's weekday alone is written without BYDAY. UNTIL is written as a date for all-day events, else as the UTC instant of 23:59:59 local on that date. `describe` gives the summary line ("Every week on Monday, Wednesday", "Every weekday", "Every month on the second Tuesday", ", 5 times", ", until …").

## Reading from files

See [internals-ics.md](internals-ics.md): EXDATE/RDATE are converted to the series' form (date versus time), RECURRENCE-ID too, cancelled changed occurrences become EXDATEs, and an all-day series with a UTC UNTIL keeps its last day.

## Tests

`src/recur.rs`: `parse_and_write`, `non_ascii_rules_are_refused`, `daily`, `count_and_until`, `weekly_byday_and_interval`, `monthly`, `yearly`, `dst_keeps_the_wall_clock`, `until_in_utc_against_local_times`, `multi_day_occurrences_touch_the_range`, `max_limits_output`. `src/model.rs`: `series_exceptions_and_overrides`, `moving_a_series_moves_its_changed_occurrences`, `moving_a_series_keeps_its_last_occurrence`, `counted_rules_from_long_ago_cannot_freeze_the_view`, `exdates_in_the_other_form_still_remove_their_occurrence`, `rdates_add_occurrences`, `a_series_given_another_form_drops_the_changes_that_no_longer_match`, `an_occurrence_without_its_series_is_an_event_of_its_own`, `a_series_changed_and_sent_elsewhere_at_once`. `src/ui/editor.rs`: `rules_from_the_card`, `describes`.
