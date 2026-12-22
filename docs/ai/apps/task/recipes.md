# apps/task: recipes

Read this when you add a column, a number, a startup source, a setting, a key or a text.

## Add a column to Apps

1. `model::Col` variant, `Col::ALL`, `label`, `proc_value`, `group_value` (and the field on `Proc`/`Group`, summed in `model::group`).
2. Read the raw number in `Sampler::sample` (rates from the previous totals keyed by (pid, create)).
3. `ui/apps.rs`: `col_w`, the `cells` array in `paint_row` (with a tint scale).
4. A unit test in `model.rs`. `Col` is serialised in settings: keep old variant names.

## Add a whole-PC number or graph

Field on `model::Sys`, read in `Sampler::sample` before the `!visible` return if it must keep going while minimized; history in `ui::Hist` + `on_sample`; a card in `ui/perf.rs`.

## Add a startup source

`startup::Kind` variant with `place`; read it in `Source::list`; its on/off place in `run_place`/`folder_place` or its own setter in `set_enabled`; honour the test key (return None in test mode unless it lives under the key).

## Add a setting

Field + default in `Settings`; row in `ui/settings_view.rs` with `Hit::Choice`/`Hit::Toggle` handled in `settings_act`; react in `settings_changed`.

## Add a key

`App::key` (Apps-only keys check `self.page`). Keys that must work in dialogs go in the `modal.is_some()` branch.

## Add a text

`tr("English")` with French in `i18n::fr`; other languages from the generated table. Numbers through `model::percent`, `size`, `rate`, `bits`, `perf::group_digits` (they follow the language's decimal mark and grouping).
