# crates/plume-defaults: card
Read this when you touch how a Plume app becomes a Windows default app (file types, "Set as default", `plume-music://` links).

Library crate `plume-defaults`, one file `src/lib.rs`. Registers a Plume app as a **capable handler** for the current user (HKCU only, no admin): ProgIDs, `OpenWithProgids`, `Software\Plume\<App>\Capabilities`, `RegisteredApplications`, and app URL schemes. It **never writes `UserChoice`**: the user clicks "Set default" on Windows' Default apps page, which the hub opens. It reads `UserChoice`/`UserChoiceLatest` to tell the state. No window, no thread, no file, no network.

Users: Plume Media, Music, PDF, Notepad, Cut, Create (each calls `switch` first in `main`); Plume Suite (reads `state`, runs `--register-defaults`, opens `Spec::settings_link`); the installer runs `--register-links` (Music) and `--unregister-defaults`, and keeps its own copy of the names (`DEFAULTS` in `launcher/src/main.rs`).

## To change X, open Y

| To change | Open | Read |
|---|---|---|
| which extensions an app claims | `src/lib.rs`, the `Spec` constants | [data.md](data.md), [recipes.md](recipes.md) |
| when the hub says "default" | `state`, `Spec::primary` | [data.md](data.md) |
| the keys written / removed | `register_plan`, `links_plan`, `unregister_plan`, `apply` | [data.md](data.md) |
| the command-line switches | `switch` | [interfaces.md](interfaces.md) |
| codec detection | `wic_extensions`, `claimable` | [data.md](data.md) |
| test isolation | `Root`, `PLUME_DEFAULTS_ROOT` | [tests.md](tests.md) |
| add an app | `Spec`, then Suite `App::defaults`, installer `DEFAULTS` | [recipes.md](recipes.md) |

## Other files

- [data.md](data.md): every key and value, removal rules, how the state is read.
- [interfaces.md](interfaces.md): `--register-defaults`, `--register-links`, `--unregister-defaults`, the API, who calls what.
- [recipes.md](recipes.md): add an extension, an app, a scheme.
- [tests.md](tests.md): unit tests and their test root.
- [traps.md](traps.md): invariants and reasons.

## Worst traps

1. Never write `UserChoice`; only Windows' page can make the app the default.
2. Shared keys (`.ext`, `OpenWithProgids`, `Software\Plume`) are removed only when empty; never `DropTree` them.
3. A ProgID or app name lives in three places (this crate, the app's own list, the installer's `DEFAULTS`): change them together.
4. `apply` stops at the first error without undoing earlier writes.
5. Tests must use a test root (`TestRoot`, `PLUME_DEFAULTS_ROOT`), never the real HKCU classes.
