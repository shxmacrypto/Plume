# fex: recipes

Read this when you make one of the usual changes to Plume FEx; each recipe names every place to touch.

## Add a setting

1. `src/app/settings.rs`: field in `Settings`, default in `Settings::load`, read from JSON in the `if let Some(v)` block (clamp numbers, validate strings), write in `Settings::save` (`json!` object).
2. Use it where needed; call `self.set.save()` when the user changes it.
3. A menu toggle: a new id in `actions::cmd` (free value in 0x7000..0x7FFF not used by `cmd`, `nav_cmd` or `remote::cmd`), an entry in `more_menu` or `view_items`, a branch in `App::command`.
4. Expose it in `test_hook::state` if a UI test should read it; add a check in a `tests/ui` script.
5. Document it in [data.md](data.md).

Mistake: forgetting `own_*` style flags when the value should otherwise follow Plume Suite (`lang`, `theme`, `accent`).

## Add an interface text

1. `src/app/i18n.rs`: field in `Strings`, the English value in the English table, the French value in the French table.
2. The other languages come from the generated `i18n_more.rs` (never edit or open it whole): follow `docs/ai/global/i18n.md` and the `tools/i18n` flow.
3. Use `s.fill(s.key, &[...])` for `{}` placeholders, `s.count(n, s.item)` for plurals.

## Add a keyboard shortcut

`App::key` (navigation, tabs, fields) or `actions::key_more` (file operations; a server tab has its own branch). Return `true` when handled. Check that the key is not already used (table in [ui.md](ui.md)) and add it to the README table of the app.

## Add a menu entry on rows

`row_menu` builds `top: Vec<(u32, String)>` inserted above Explorer's menu; handle the id in the `match picked` closure (`Picked::Own`). A label equal to an existing Windows entry is skipped automatically. For server tabs: `remote_row_menu` and `remote_command`.

## Add a column

`Col` enum, `App::columns` (fixed widths and drop order), drawing in `paint_list`, header click in `App::click` (`Id::Header`), a `SortKey` in fex-core if sortable, a width in `Settings::cols` if resizable (`col_width`).

## Add a search filter to the filter button

Fex-core first ([fex-core recipes](../../crates/fex-core/recipes.md)). Then either a new `Options` field (checked entry `MATCH_*` in `filter_menu`, branch in `command`) or a text appended to the query (like `DATE_FILTERS` / `SIZE_FILTERS` in `search_extra`). `filtered` must report it so "Clear filters" appears.

## Add a background job (with progress in the status bar)

Use `App::job(label, dir, asking, work)`: `work` runs on a thread and returns the name to select in `dir`; errors as `archive::Failure`, handled in `job_done`.

## Add a file operation with undo

Do it through the shell (`IFileOperation`, `menu::invoke`) inside `App::later`; after it returns, look at the disk and push only what happened with `App::remember` (new `Undo` variant + its branch in `undo_last`). Mistake: recording before the operation runs (a cancelled conflict dialog would then make Ctrl+Z delete an unrelated file).

## Add an SFTP command

`Session` method using `run`/`act` with `quote`d paths and a patience (`QUICK` or `LONG`); call it from a `remote_job` closure; finish with `remote_done` (`Done::Changed` re-reads the folder). Never put unchecked text in the command line or the command stream.

## Change the registry integration

`src/shell/integration.rs` only, keeping `Backup` and `restore` symmetrical; test under a scratch key (see `default_explorer_and_back`). The installer calls `--make-default` and `--unregister`: their exit codes are a contract.
