# crates/plume-defaults: tests
Read this when you change the crate and need to know what the tests cover and how they stay off the real registry.

Run: `cargo test -p plume-defaults`. All tests are in `src/lib.rs`, `mod tests`.

## Isolation

`TestRoot::new(name)` makes a root `Software\PlumeDefaultsUnitTest\<name>-<pid>` under HKCU, wiped first; its `Drop` removes it and the parent if empty. Tests pass that root to `apply`, `state`, `register_links`. Only `switches_and_codecs` sets `PLUME_DEFAULTS_ROOT` (process-wide), then removes it.

## Cases

| Test | Proves |
|---|---|
| `specs_are_consistent` | per spec: no extension twice; `primary` and `needs_codec` are subsets of the types; extensions lower case, no dot; `owns` case-insensitive; `exe` is `plume-*.exe`; `MEDIA.settings_link()`; no extension claimed by two apps |
| `media_plan` | exact keys of a Media plan (command, icon, FileAssociations, OpenWithProgids, RegisteredApplications); an extension not kept is not set and its old FileAssociations value is deleted; nothing touches `UserChoice`, `FileExts` or keys outside `Software\Classes`, `Software\Plume\Media`, `RegisteredApplications` |
| `register_then_unregister_leaves_nothing` | for all six apps: register twice gives the same values (idempotent); state `NotRegistered` → `Registered`; unregister leaves no value at all; unregister again is fine |
| `links_of_the_app` | `register_links` writes `URL:Plume Music`, `URL Protocol`, the command; touches no file type and does not register the app; unregister removes the scheme but keeps another scheme key; PDF has no links |
| `what_was_there_stays` | an extension's default value, another ProgID in `OpenWithProgids`, another app in `RegisteredApplications`, other values under `Software\Plume` survive register + unregister |
| `default_state_follows_user_choice` | `UserChoice` decides `Registered` vs `Default`; `UserChoiceLatest` wins over it; Media needs all eight `primary` types |
| `one_key_that_resists_does_not_keep_the_others` | an unregister that cannot delete one key removes all the others and returns the error |
| `switches_and_codecs` | `switch` ignores other arguments, is case-insensitive, returns 0; `wic_extensions` contains jpg and png on any PC; `claimable` respects codecs |

## Not covered

- `SHChangeNotify` (skipped for test roots).
- A real `UserChoice` hash or the Windows Settings page: only the user can make the app the default.
- Partial failure while registering.
- The other end of the shared lists (Media's `image.rs`, Music's `library.rs`, Notepad's `registry.rs`, the installer's `DEFAULTS`): no test compares them with the specs.

End to end, `apps/suite/tests/test_setup.py` runs `plume-media.exe --unregister-defaults` and checks it takes everything back.
