# apps/clean: recipes

Read this when you add a cleanup suggestion, a setting, a page control or a text.

## Add a suggestion (a folder to empty)

1. `src/clean.rs`: a `Kind` variant; add it to `ALL` (raise the array length) in display order; `key`, `title`, `explain` (English; French in `i18n.rs`), `needs_admin` if it is a Windows folder, `review`/`scan_based` if picked one by one or from the scan.
2. `Places::folders` (content removed, folder kept) or `Places::files` (single files). Build paths from `Places` fields, never from raw env vars, so the sandbox covers them.
3. If the folder can be redirected by the user (like TEMP), guard it like `Kind::Temp` (`temp_folder_ok` with the canonical path).
4. Icon in `ui/cleanup.rs` `icon_of`.
5. A test in `clean.rs` using `Places::sandbox`.
Mistake: removing the folder itself, or building an item without `file_id`: `remove` then counts it as failed (no id = not removed).

## Add a browser

`Browser` variant with `name` and `exe`, a `Kind::Browser(..)` in `ALL` and `key`/`title`, its folders in `browser_folders` (use `chromium(...)` for Chromium layouts).

## Add a setting

Field + default in `Settings`; choices array beside `OLD_DAYS`; row in `settings_view.rs`; handling in `App::choose` (re-measure if it changes suggestions).

## Add a protected folder name

`clean::protected` `SYSTEM` list (lowercase names, any depth below the scan root) and, for a whole tree, `Places::system`. Removal-level refusals live in `allowed` (exact paths).

## Add a text

`tr("English")` with French in `i18n::fr`; other languages from the generated table. Placeholders use `{name}` holes filled in order by `fill`.

## Add a page action or key

`Hit` variant, a branch in `App::act`, keys in `App::key`. The test hook clicks by the `Debug` name of the hit.
