# crates/plume-defaults: interfaces
Read this when you call the crate from an app, the hub or the installer, or need its command-line switches and environment variable.

## Command-line switches (`switch`)

Each app that has a `Spec` calls `plume_defaults::switch(&plume_defaults::<SPEC>, &args)` first thing in `main` (`apps/media`, `music`, `pdf`, `notepad`, `cut`, `create`, each `src/main.rs`). Only the FIRST argument is looked at, compared in lower case.

| First argument | Does | Exit code returned |
|---|---|---|
| `--register-defaults` | `register(spec, root, current_exe)`: the full plan for the types this PC can open | `Some(0)` ok, `Some(1)` error |
| `--register-links` | `register_links`: only the app's own URL schemes (`plume-music://`), no file type | `Some(0)` / `Some(1)` |
| `--unregister-defaults` | `unregister`: removes everything `register_plan` writes | `Some(0)` / `Some(1)` |
| anything else, or none | nothing | `None`: the app starts normally |

The app exits with the returned code. `current_exe()` failing: nothing is registered, `Some(1)`.

Who runs them:

| Caller | Switch | Where |
|---|---|---|
| Plume Suite, card button "Set as default" | `--register-defaults`, then opens `Spec::settings_link()` (not in test roots) | `apps/suite/src/ui.rs` `set_default`, `apps::run_app` |
| Installer, after each install/update/repair | `--register-links` on `plume-music.exe` only, if installed | `launcher/src/main.rs` `register` |
| Installer, before deleting an app's program | `--unregister-defaults` | `launcher/src/main.rs` `uninstall` |

## Rust API (`src/lib.rs`)

| Item | Signature / meaning |
|---|---|
| `Spec`, `ProgId` | static description of an app's claims (see [data.md](data.md)) |
| `MEDIA`, `MUSIC`, `PDF`, `NOTEPAD`, `CUT`, `CREATE` | the six `Spec` constants |
| `Spec::pairs` | iterator of (extension, ProgID) |
| `Spec::caps_key`, `Spec::settings_link`, `Spec::owns` | key path, `ms-settings:` link, case-insensitive ProgID test |
| `Root` | `Root::user()` (HKCU), `Root::test(prefix)`, `Root::from_env()`, `is_test`, `prefix` |
| `Op` | `Set`, `Delete`, `DropIfEmpty`, `DropTree` |
| `register_plan(spec, exe: &str, keep: &dyn Fn(&str) -> bool) -> Vec<Op>` | pure, no registry access |
| `links_plan(spec, exe) -> Vec<Op>` | pure |
| `unregister_plan(spec) -> Vec<Op>` | pure |
| `apply(root, ops) -> Result<(), String>` | runs ops in order, stops at the first error |
| `get(root, key, name) -> Option<String>`, `exists(root, key)` | `REG_SZ` reads |
| `user_choice(root, ext) -> Option<String>` | the ProgID Windows opens `.ext` with (read only) |
| `is_registered(spec, root)`, `state(spec, root) -> State` | see [data.md](data.md) |
| `wic_extensions() -> HashSet<String>` | lower-case extensions of installed WIC decoders; initialises COM (`COINIT_MULTITHREADED`) on the calling thread |
| `claimable(spec) -> Vec<&str>` | extensions to claim on this PC |
| `register(spec, root, exe: &Path) -> Result<usize, String>` | number of types claimed |
| `unregister(spec, root)`, `register_links(spec, root, exe)` | |
| `switch(spec, args) -> Option<i32>` | the command line above |

Plume Suite also reads `state` for each installed app with a `Spec` (`apps/suite/src/ui.rs`, `Hub::refresh`; mapping `App::defaults` in `apps/suite/src/apps.rs`) and its test hook prints `not-registered`, `registered`, `default` (`apps/suite/src/test_hook.rs`).

## Environment variable

| Variable | Effect |
|---|---|
| `PLUME_DEFAULTS_ROOT` (`ROOT_VAR`) | non-empty: every key goes under `HKCU\<value>` instead of HKCU itself; `SHChangeNotify` is skipped; Plume Suite then does not open the Settings page. Used by tests only. |

No file, no network, no window.

## Cargo

Package `plume-defaults`, version from the workspace. Only dependency: `windows` 0.61 (features `Win32_Foundation`, `Win32_Graphics_Imaging`, `Win32_Security`, `Win32_System_Com`, `Win32_System_Registry`, `Win32_UI_Shell`). No cargo features.
