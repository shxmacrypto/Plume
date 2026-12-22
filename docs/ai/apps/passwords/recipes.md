# passwords: recipes

Read this when you make a usual change: a setting, an entry field, a kind, a dialog, a text, a copy target, a vault format change.

## Add a setting

1. `src/settings.rs`: field in `Settings` and its value in `impl Default`. `#[serde(default)]` keeps old files readable.
2. `src/ui/views.rs` `paint_settings`: a `row(...)` with a `Ctl` in the right group; its hit `Hit::Toggle("name")` or `Hit::Choice("name", i)`.
3. `views_act`: handle the hit, then `self.settings_changed(cx)` (it saves, re-applies theme, language, shortcut and keep-running).
4. Use the value where needed. Texts through `tr("…")` (see below).
5. If Plume Suite shows it (startup page), update `apps/suite/src/pages/autostart_core.rs`.
Mistake: calling `self.set.save()` alone when the change must re-register the shortcut or theme.

## Add a field to entries

1. `vault::Entry`: new `String` field (keeps `#[serde(default)]`: old vaults read fine; a newer field is dropped by older versions at save).
2. Add it to `Entry::wipe` (and to `Entry::haystack` only if it is not secret).
3. `ui::F` variant; `App::value` and `App::set_value`; `form_fields` for the kinds that use it; `App::masked` if secret.
4. `paint_form` label and hint; `paint_detail` row with its copy/show buttons; `Hit::Copy` text in `App::act`.
5. CSV: column names in `csv::parse` if importers carry it.
6. Test state: `test_hook::state` must never print it if secret.
Mistake: forgetting `Entry::wipe`, which leaves the secret in memory after lock.

## Add an entry kind

`vault::Kind` variant (lowercase serde name), `form_fields`, `kind_name`, the sidebar list in `paint_sidebar`, the kind menu (`NEW_KINDS` in `paint.rs`) and the choices of `paint_form` (`KINDS`), `badge`, list subline in `paint_list`, `detail_rows`, `App::visible` and `App::count` if the view is special. Older versions refuse a vault that holds it (`Error::Newer`) and skip it in backups: this is intended.

## Change the file format or KDF

- Raising Argon2 costs: change `vault::KDF`; old files keep their own parameters (read from the header) until the master password changes. Keep `kdf_allowed` above the new value or new vaults will not open.
- A new layout needs a new magic (`PPW2`), a reader for `PPW1`, and an upgrade on next save. Keep the header in the AAD of the data seal.
- Run the vault tests (`round_trip_and_wrong_password`, `tampering_is_refused`, `hostile_*`, `no_secret_left_in_freed_memory`).

## Add a dialog

`Modal` variant; `App::open_modal` (which field gets focus), `App::masked` (secret fields), `paint_modal` (title, text, button, fields), `App::modal_ok`. Zero `modal_a..c` on close (done by `close_modal`).

## Add a copy target

Add the arm in `Hit::Copy` (in `App::act`) and a `(&icons::COPY, Hit::Copy("name"))` action in `paint_detail`. Always go through `App::copy` (exclusion formats and timed clearing).

## Add an interface text

Write it in English inside `tr("…")` (holes as `{n}`, filled with `i18n::fill`). Add its French to `fr` in `src/i18n.rs` (test `every_text_has_its_french` scans every `tr("` in `src/`). The nine other languages come from `tools/i18n/<lang>/passwords.json` generated into `i18n_more.rs` (never edit or read it; see the project translation guide).

## Add a test-socket command

Arm in `test_hook::run`; document it in the module comment. Never return secret text, only lengths.

## Version

Any change in `apps/passwords` needs a higher `version` in `apps/passwords/Cargo.toml` (`python tools/versions.py bump passwords patch`).
