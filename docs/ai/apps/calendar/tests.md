# calendar: tests

Read this when you add or run tests of Plume Calendar, or need to know what is covered.

## Run

```powershell
cargo test -p plume-calendar
cargo clippy -p plume-calendar --all-targets --features test-hook
cargo build --profile fast -p plume-calendar --features test-hook   # for driving the window
```

Unit tests never touch the real profile: `model::data_dir` returns a temp folder under `cfg(test)`; time-zone tests set the zone per thread (`tz::set_local_for_test`); quick-add tests use a fixed today (Wednesday 2026-11-11); `net` tests run a local TCP server on `127.0.0.1:47431` and nearby ports with a 3 s deadline.

## Unit tests by subject

| Subject | Tests (file) |
|---|---|
| Dates | `round_trip`, `weekdays_and_weeks`, `months` (`src/date.rs`) |
| Time zones | `paris_offsets_and_dst`, `names`, `summer_time_in_many_countries`, `clock_changes_round_trip`, `a_described_zone_is_recognised` (`src/tz.rs`) |
| RRULE | `parse_and_write`, `non_ascii_rules_are_refused`, `daily`, `count_and_until`, `weekly_byday_and_interval`, `monthly`, `yearly`, `dst_keeps_the_wall_clock`, `until_in_utc_against_local_times`, `multi_day_occurrences_touch_the_range`, `max_limits_output` (`src/recur.rs`) |
| .ics | `unknown_lines_are_written_back`, `reads_a_calendar`, `non_ascii_dates_and_rules_are_skipped`, `round_trip`, `changed_occurrences_keep_the_form_of_their_series`, `changed_occurrences_in_the_other_form_find_their_own`, `lines_and_values` (`src/ics.rs`) |
| Store and series | `undo_puts_back_only_what_the_delete_took`, `unreadable_calendar_list_is_kept`, `series_exceptions_and_overrides`, `moving_a_series_moves_its_changed_occurrences`, `moving_a_series_keeps_its_last_occurrence`, `counted_rules_from_long_ago_cannot_freeze_the_view`, `exdates_in_the_other_form_still_remove_their_occurrence`, `all_day_series_ending_on_a_utc_time_keep_their_last_day`, `rdates_add_occurrences`, `a_big_import_is_merged_at_once`, `a_series_given_another_form_drops_the_changes_that_no_longer_match`, `an_occurrence_without_its_series_is_an_event_of_its_own`, `a_series_changed_and_sent_elsewhere_at_once`, `all_day_and_hidden`, `urls` (`src/model.rs`) |
| Quick add | `english`, `french`, `times`, `english_and_french_more`, `spanish`, `german`, `italian`, `portuguese`, `dutch`, `polish`, `turkish`, `japanese`, `chinese`, `every_name_of_every_language`, `odd_text_never_stops_the_program`, `any_mix_of_signs_is_read` (`src/quickadd.rs`) |
| Reminders, Today line | `rings_once_at_the_right_time`, `reminders_of_long_before_ring_too`, `a_reminder_put_off_follows_its_event`, `idle_checks_write_little` (`src/reminders.rs`), `several_reminders_make_one_notification` (`src/popup.rs`), `next_events_in_order` (`src/today.rs`) |
| Network | `a_trickling_answer_ends_at_the_deadline`, `a_whole_answer_is_read` (`src/net.rs`) |
| Texts | `holes`, `formats`, `which_number_is_the_day`, `all_translated` (`src/i18n.rs`) |
| UI pieces | `rules_from_the_card`, `a_copy_is_a_new_event`, `describes` (`src/ui/editor.rs`), `lanes_and_columns` (`src/ui/views.rs`), `every_language_is_offered`, `a_month_has_the_weeks_it_needs`, `addresses_from_outside_are_only_offered`, `a_time_to_come_does_not_stop_the_refresh` (`src/ui/mod.rs`), `args`, `a_hidden_start_has_its_icon` (`src/main.rs`) |

## Driving the window

A test build with `PLUME_CALENDAR_TEST_PORT` opens the JSON socket described in [interfaces.md](interfaces.md). Useful environment for such runs: `PLUME_CALENDAR_DIR` (throwaway data), `PLUME_CALENDAR_NOACTIVATE`, `PLUME_CALENDAR_TZ` (fixed zone), `PLUME_CALENDAR_RUN_KEY` (never the real Run key), `PLUME_TEST_FILES` / `PLUME_TEST_SAVE` (file dialogs). Reminders are then quiet (window and `log` only). Subscriptions can point to `file:///` paths so no network is needed.

End to end: `CALENDAR_EXE=<built exe> python apps/calendar/tests/ui/test_calendar.py` (`CALENDAR_PORT` to change the port): quick add and what it understands, next event, duplicate, right-click menu, undo, drags, event card, calendar name and colour, weeks of a month, all-day row, agenda, settings, series (only this, this and following, all) with Ctrl+Z, search, several reminders and snooze, a held calendar file, quitting while it is held, an occurrence without its series, a series changed and sent to another calendar at once, reminders put off, idle writes, a hidden start, a subscription dated in the future; throwaway folder, clock stopped. With `CALENDAR_POPUPS=1` also the popup window and the icon: only on a desktop of its own (they would show on the screen).

## Not covered by unit tests

Painting, drags and the native edit control (only through the socket); the popup window (only through the socket) and Windows notifications; the tray icon and the Run key; WinINet against real HTTPS hosts and proxies.
