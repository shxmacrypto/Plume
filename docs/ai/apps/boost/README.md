# apps/boost: the card

Read this first for Plume Boost: what it is, where each thing lives, which file of this folder to open next.

Plume Boost (`plume-boost.exe`, crate `plume-boost`, folder `apps/boost`): Windows' own performance settings (14 tweaks), the active plan's processor settings, and graphics card tuning through each maker's driver; each change logged before it is made, undoable one by one or all at once, preceded by a snapshot copied with Plume Backup. Window mark `PlumeBoostWindow`; monitor `PlumeBoostMonitor`. Threads: UI, live readings (1 s), one worker per change, stress test, test socket. Nothing goes online.

## To change X, open Y

| To change | Open | Read |
|---|---|---|
| a tweak, what it writes | `src/tweaks.rs` `TWEAKS` | [tweaks.md](tweaks.md) |
| profiles, retired tweaks, "not offered" | `src/tweaks.rs` `Profile`, `RETIRED`, `NO_EFFECT` | [tweaks-profiles.md](tweaks-profiles.md) |
| apply / status / undo / undo.json | `src/engine.rs` `Engine` | [internals-undo.md](internals-undo.md) |
| registry, plans, services, restore point access | `src/backend/real.rs` `Real` | [architecture.md](architecture.md) |
| snapshots, .reg, Plume Backup | `src/snapshot.rs`, `src/regfile.rs`, `src/backup_link.rs` | [internals-snapshots.md](internals-snapshots.md) |
| graphics cards, try/keep, guard, profiles | `src/gpu/`, `src/ui/flows.rs` | [internals-gpu.md](internals-gpu.md) |
| "What slows this PC": what is judged, what is read, its texts | `src/checkup.rs` `judge`, `src/checkup_read.rs` `read`, `src/ui/slow_view.rs` `words` | [internals-checkup.md](internals-checkup.md) |
| live numbers, wake-up delay | `src/live.rs` | [internals-live.md](internals-live.md) |
| what the tweak switches mean | `src/ui/switches.rs` `Switches` | [features.md](features.md) |
| a page, dialog, control | `src/ui/*_view.rs`, `src/ui/paint.rs`, `src/ui/mod.rs` | [ui.md](ui.md), [features.md](features.md) |
| a setting, a file | `src/settings.rs` | [data.md](data.md) |
| command line, env vars, test socket | `src/main.rs`, `src/test_hook.rs` | [interfaces.md](interfaces.md) |
| the imaginary PC | `src/backend/fake.rs` | [tests.md](tests.md) |

## Files of this folder

- [features.md](features.md): every page and what it does.
- [tweaks.md](tweaks.md): each tweak's id, registry keys and values, admin, when it takes effect, how it is undone.
- [tweaks-profiles.md](tweaks-profiles.md): profiles, retired tweaks, not-offered list, allow-list source.
- [architecture.md](architecture.md): start-up, threads, flow of a change, elevation, shutdown.
- [ui.md](ui.md): hits, dialogs, keys, scrolling, monitor window.
- [data.md](data.md): files, settings keys and defaults, system state touched.
- [interfaces.md](interfaces.md): command line, child programs, env vars, test commands.
- [internals-undo.md](internals-undo.md), [internals-snapshots.md](internals-snapshots.md), [internals-gpu.md](internals-gpu.md), [internals-live.md](internals-live.md), [internals-checkup.md](internals-checkup.md).
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Five worst traps

1. Any write that bypasses `Engine::change_logged` cannot be undone, and the uninstaller's `--undo-all` will miss it.
2. Something new Boost writes must also enter the allow-list (`registry_values`, `snapshot::SERVICES`, `POWER_SETTINGS`), or its own Undo refuses it.
3. Never remove an entry of `RETIRED`: old undo logs refer to it.
4. Never send a GPU value that did not go through `Caps::clamp`; never load a driver DLL except by `system_dll`.
5. New `Real` writers must start with `may_write()?`, or test builds will change the developer's PC.
