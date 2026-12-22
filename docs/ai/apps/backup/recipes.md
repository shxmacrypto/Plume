# backup: recipes

Read this when you make one of the usual changes to Plume Backup; each recipe names every place to touch.

## Add a plan option

1. `engine::Plan`: the field (the struct is `serde(default)`, so old `plans.json` files still load) and its value in `Plan::default`.
2. Use it in `engine::run` / `run_versions` / `run_mirror` / `prune`, with a unit test in `src/engine.rs`.
3. Editor: an `Id` variant, the control in `paint_edit` (`switch_row`, `stepper_row` or `segments`), the action in `App::act` changing `draft_mut()`.
4. Card text if it should show (`paint.rs` plan texts, test `plan_texts`).
5. Every new text through `tr("English text")` (see below).
6. `--ensure-plan` defaults in `cli::ensure` if other apps rely on it.
7. Document it in [data.md](data.md).

## Add an app setting

`settings::Settings` field + `Default`, a row in `paint_settings` (`switch_row`), an `Id` and its branch in `act` calling `self.set.save()`.

## Add a text

Write `tr("English")` (or `fill(tr("... {} ..."), &[..])`); add the French in `src/i18n.rs`; the other languages come from the generated `i18n_more.rs` through the repository's translation flow (`docs/ai/global/i18n.md`). Never edit or read `i18n_more.rs` whole. The test `every_message_goes_through_the_app_tables` checks command-line messages.

## Add a schedule kind

`engine::Schedule` variant (serde lowercase name), `ui::is_due`, `today::next_run`, schedule text in `paint.rs`, segment in the editor, test `schedules`.

## Add a failure reason

`engine::Fail` variant, `settings::fail_code` and `fail_from` (test `failures_round_trip`), `App::fail_text`, notification text if needed.

## Add a command-line option

`cli::parse` (exit 2 on incomplete arguments), the work in `here` and, if the window owns the data, a message in `cli::message` / `read_message` handled in `App::cli_request` with an answer file. Keep exit codes 0/1/2: other apps depend on them.

## Change the destination layout

Change the constants and functions in `src/engine.rs` together (`ROOT`, `VERSIONS`, `CURRENT`, `DELETED`, `SCRATCH`, `snapshots`, `versions`, `prune`), keep reading old layouts (test `a_store_made_by_1_7_0_restores_as_before`), update the README layout block.

Mistake to avoid in every engine change: deleting or overwriting anything at the destination without first checking `Scan::unreadable` and links, or writing anywhere in a source.
