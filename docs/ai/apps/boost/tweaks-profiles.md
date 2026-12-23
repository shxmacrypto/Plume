# apps/boost: profiles, retired tweaks, "not offered" list, categories

Read this when you change the three profiles, retire or add a tweak, or touch the "No measurable effect: not offered" list.

Source: `src/tweaks.rs` (`Profile`, `RETIRED`, `NO_EFFECT`, `Cat`, `registry_values`, `any_by_id`).

## Profiles (`Profile`)

A profile only sets switches; it never applies anything. `Profile::ids` lists tweaks in order of preference; `Profile::ticks(available)` keeps the available ones and only the first available plan (group `"plan"`).

| `Profile` | `key` | title | ids (in order) |
|---|---|---|---|
| `Gaming` | `gaming` | Gaming | `plan_ultimate`, `plan_high`, `game_mode`, `hags`, `windowed_opt`, `vrr`, `gamedvr_off` |
| `Balanced` | `balanced` | Balanced | `plan_balanced`, `game_mode`, `windowed_opt`, `gamedvr_off`, `startup_delay_off`, `fast_startup_on` |
| `Battery` | `battery` | Laptop on battery | `plan_balanced`, `game_mode`, `transparency_off`, `visual_fx`, `gamedvr_off`, `fast_startup_on` |

- Gaming on a PC without the Ultimate template falls back to `plan_high` (unit test `profiles_tick_one_plan`).
- `App::choose_profile` sets `Settings.profile` to the key; `App::tick` calls `match_profile`, which sets `profile` to the key of the profile whose ticks equal the current ticks (sorted), or "" ("Your own choice").
- Overview's "Start from a profile" (`Hit::StartProfile`) and the Tweaks page cards (`Hit::Profile`) both call `choose_profile`, then go to Tweaks.

## Retired tweaks (`RETIRED`)

Removed from the offer in Boost 1.2 (comment on `RETIRED`, CHANGELOG audit). They stay so an old `undo.json` still shows their names (`any_by_id`) and Undo/allow-lists still accept their entries (`managed_reg`, `managed_service`), and snapshots still save their values.

| id | Cat | Writes |
|---|---|---|
| `background_apps_off` | Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications` `GlobalUserDisabled` = 1 (absent 0); `HKCU\Software\Microsoft\Windows\CurrentVersion\Search` `BackgroundAppGlobalToggle` = 0 (absent 1) |
| `search_off` | Services | service `WSearch` start 4 (Disabled), After Restart |
| `battery_boost_efficient` (retired in 2.1) | Power | PERFBOOSTMODE = 3 on battery, active plan: the same as 1 on processors that choose their own clocks |

Never delete an entry of `RETIRED`: an undo log holding its entries would then refuse them ("not put back: Plume Boost never changes this").

## "No measurable effect: not offered" (`NO_EFFECT`)

Pairs (title, reason), English and French, drawn at the bottom of the Tweaks page. Items: Stop background apps (Windows 11); Turn off Windows Search indexing; Gentler turbo on battery; "RAM cleaners"; registry cleaners and "speed" values (NetworkThrottlingIndex, SystemResponsiveness = 0, Win32PrioritySeparation, TcpAckFrequency); a global 0.5 ms timer resolution; HPET off / bcdedit / MSI mode; turning off Defender, memory integrity, Windows Update; a "performance score". The module comment states the policy: only Windows' own settings, none that weakens security, none whose gain is folklore.

## Categories (`Cat`)

`Cat::ALL` order on the page: `Power`, `Games`, `Windows`, `Services`, `Fixes`. Each has `title()` and `note()` (one line under the title). `Fixes` note: "Not speed-ups: answers to one known problem. Tick only if you have it."

## Texts of a tweak

Each `Tweak` carries `title`, `summary`, `what`, `gain`, `cost`, `evidence`, `check` as `L { en, fr }` (`l(en, fr)`). `L::get` calls `i18n::tf`, which first looks the English up in the generated table of the other nine languages. Unit test `catalog_is_consistent`: unique ids, at least one op, every text non-empty in both languages, retired ids not offered, profile ids exist.

## Everything the allow-list knows

`registry_values()` = every `Op::Reg` of `TWEAKS` and `RETIRED`, the DirectX value (`HKCU\Software\Microsoft\DirectX\UserGpuPreferences` `DirectXUserGlobalSettings`) when any `Op::DxFlag` exists, and the sign-in value `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` `PlumeBoostGpu` (`RUN_KEY`, `RUN_NAME`). It drives three things: `engine::managed_reg` (what Undo may write back), `snapshot::managed_values` (what `registry.reg` holds) and the snapshot restore vetting.
