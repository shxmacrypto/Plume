# calendar: recipes

Read this when you make a usual change to Plume Calendar: a quick-add word, a setting, an event field, a view element, a text, a provider, a file property.

## Teach quick add a word or a form

1. Find the table in `src/quickadd.rs` ([internals-quickadd.md](internals-quickadd.md)): `MONTHS`, `WEEKDAYS`, `NEXT_BEFORE`, `NEXT_AFTER`, `THIS_BEFORE`, `LINKS`, `LINKS_BEFORE`, `TIME_LINKS`, `END_LINKS`, `LENGTH_LINKS`, `IN_WORDS`, `DAY_PHRASES`, `ALL_DAY`, `TODAY_WORDS`, `TOMORROW_WORDS`, `length_unit`, `days_unit`, CJK tables.
2. If the word is an ordinary word in another Plume language, put it in the matching `*_OWN` table for its own language only.
3. Add accentless spellings (`|` in phrases).
4. Add a case to that language's test in module `every_language` and run all quick-add tests: a new linking word can eat the edge of titles in other languages.

## Add a setting

1. Field in `Settings` (`src/settings.rs`) with its default in `impl Default` (serde `default` keeps old files readable).
2. A row in `paint_settings` (`src/ui/settings_view.rs`): one more row in the card's `rows_card`, then `choice_row` or `switch_row`; options produce `Id::Set(key, value)`.
3. Apply it in `App::change_setting` (it saves and repaints after the match).
4. Every label through `tr` and its French in `src/i18n.rs`; other languages via the generator.

## Add a field to events

1. `model::Event` field.
2. Read it in `ics::parse` (property in the `VEVENT` match) and write it in `write_event`; otherwise it is lost at the next save.
3. Editor: field in `Editor`, `from_event`, `build`; a `Field` variant if it is typed (`text_of`, `set_text`, `commit`, `fields`), a line of `paint_editor` (count it in the card's height).
4. Show it in the details card (`paint_peek`) if useful; expose it in `test_hook` state.
5. `change_occurrence` / `save_series` copy what the card gives; check the field survives "this event" and "all events".

## Add a text

Write it in English inside `tr("…")`; add the French to `fr` in `src/i18n.rs` (the test `all_translated` checks it); then the generated languages (global translation guide under docs/ai/global). Templates use `{}` filled by `i18n::fill`.

## Add something to a view

Draw it in `src/ui/views.rs` (or `paint.rs` for frame parts), register a hit with a new `Id` variant, handle it in `App::act` (and in `mouse_down` if it starts a drag). Keep `App::geo` updated if the pointer must map to dates there.

## Add an account provider (Google, Outlook...)

Implement `model::Provider` (`kind`, `read_only` false, `pull`, `push`, `remove`), return it from `provider_for` for its calendars (a new `provider` string and the needed fields in `Calendar`), and call `push`/`remove` where `Store` changes events of such calendars (today nothing calls them). Network calls must stay off the UI thread like `refresh_cal`. Document every new host in the README "What goes online".

## Support another RRULE part

Parse it in `RRule::parse` (it currently lands in `extra`), use it in `period`/`day_allowed`, write it in `to_ics`, add cases in `src/recur.rs` tests (including a DST case).

## Change the data folder layout

Keep `calendars.json` readable by older versions (serde defaults), keep `events\<id>.ics` standard iCalendar, and keep the damaged-file handling in `Store::load_in`.

## Bump the version

Any change under `apps/calendar` needs a higher `version` in `apps/calendar/Cargo.toml` (`python tools\versions.py bump calendar patch`).
