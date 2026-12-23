# apps/boost: recipes

Read this when you are about to add or change a tweak, a profile, a setting, a processor choice, a dialog or a text.

## Add a tweak

1. `src/tweaks.rs`: add a `Tweak { id, cat, title, summary, what, gain, cost, evidence, check, after, ops, group, needs }` to `TWEAKS` in its category. All seven texts in English and French (`l(en, fr)`); `catalog_is_consistent` fails otherwise.
2. Use only existing `Op` kinds. A registry op needs `absent` = what Windows does without the value (or `None`): it decides the status.
3. A new service: `managed_service` accepts it automatically from the op; also add it to `snapshot::SERVICES` so snapshots save its start type.
4. A new registry value is automatically in `registry_values()`: Undo's allow-list and `registry.reg` follow.
5. A new power setting: add its GUID to `backend::guids`, to `snapshot::POWER_SETTINGS` (or Undo refuses it: `managed_power`), and a name in `engine::setting_name`.
6. If the fake PC should start with a realistic value, add it to `fake::State::default` (`each_tweak_applies_and_undoes` requires it to start not "Unavailable").
7. Translations of the other nine languages: the generated table, see the global i18n doc. Never edit `i18n_more.rs` by hand.
8. Bump the app version (`python tools\versions.py bump boost patch`).
Mistake: writing a tweak that turns off a security feature or has no measurable effect: the module comment of `tweaks.rs` forbids it; such ideas go to `NO_EFFECT`.

## Add a check to "What slows this PC"

1. `src/checkup.rs`: a field of `Facts` (`Option`: None = could not be read), a `Brake`, a `Check`, and its line in `judge`. Put its value in `Facts::good` and `Facts::bad`.
2. `src/checkup_read.rs`: read it, without administrator rights and without writing.
3. `src/ui/slow_view.rs`: its `words` (a cost needs a source that was opened and read, or says that no measurement was found) and its `check_name`.
4. The unit tests (`each_brake_is_found_alone`, the counts), `tests/e2e.py` part `slow`, the nine translations.

## Retire a tweak

Move it from `TWEAKS` to `RETIRED` (never delete it), add a `NO_EFFECT` line saying why, remove it from `Profile::ids`. Old undo logs then still undo it.

## Change a profile

Edit `Profile::ids` (order = preference; only the first available plan is kept). Test `profiles_apply_and_undo_everything` must still pass.

## Add a processor choice

`src/ui/mod.rs`: the `*_CHOICES` arrays and `LIMIT_ROWS`; label in `cpu_view::choice_label`. A new setting also needs `limit_index`, `choices_of`, `live::limits`, `snapshot::POWER_SETTINGS`.

## Add a setting

`src/settings.rs`: field with a doc comment and a value in `Default` (the struct is `#[serde(default)]`, old files keep loading). UI row in `settings_view.rs` (`Hit::Toggle("key")` handled in `settings_act`). The test hook's `set` works on any field automatically.

## Add a dialog

Variant in `Modal`, a branch in `paint_modal` (title, lines, OK label, cancel, middle buttons), OK/Cancel in `App::act` (`Hit::ModalOk` / `Hit::ModalCancel` match). Esc and Enter work through those hits.

## Add a page

`Page` variant + `key`/`from_key`, a nav row in `paint_sidebar`, a `paint_*` method, a branch in `paint_all`, and `go()` side effects. `Settings.page` stores the key.

## Add a text

Write it in English with `tr("...")` and add its French in `i18n::fr`, or use `tf(en, fr)` where it is used. The other nine languages come from the generated table (by the English text). Same English for two meanings: use `i18n::each` with all nine translations.

## Support a new GPU knob or vendor

Add a `Knob` (with `key`, `knob_short`, `show`, `gpu_view::knob_text`), read the range from the driver and keep it only if `Range::sane`; never write outside `Caps::clamp`. A new vendor implements `gpu::Driver`, is loaded in `real::load_gpus`, and gets a fake card in `fake::fake_gpu`.
