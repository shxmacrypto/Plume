# apps/boost: the tweak catalogue (every tweak, what it writes)

Read this when you need the exact registry value, power setting or service a tweak changes, whether it needs administrator rights, when it takes effect, or how it is undone.

Source: `src/tweaks.rs` (`TWEAKS`, `Op`, `V`, `After`, `Needs`, `Cat`), GUIDs in `src/backend/mod.rs` (`guids`). Undo is the same for every tweak: see the last section and [internals-undo.md](internals-undo.md).

## How to read a tweak

- `Op::Reg { hive, path, name, val, absent }`: writes one registry value. `Hive::User` = HKCU (no admin), `Hive::Machine` = HKLM (admin). `absent` is what Windows does when the value does not exist; it is used only to compute the status (`Engine::op_done`: current value, or `absent` when missing, compared with `val`). `absent: None` means a missing value counts as "not done".
- `Op::DxFlag { name, val }`: one `name=value;` pair inside the REG_SZ `HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings` (the string Windows' Settings > Display > Graphics page writes). Other pairs are kept in order (`dx_put`); names compare case-insensitively.
- `Op::Plan(guid)`: makes that power plan active. If no listed plan has the GUID or the same name, the plan (or hidden template) is copied with `PowerDuplicateScheme` and the copy is activated; the copy's GUID is logged as `created`.
- `Op::Power { setting, ac, val }`: a setting of subgroup `SUB_PROCESSOR` (`54533251-82be-4824-96c1-47b60b740d00`) of the plan active at that moment; `ac` true = plugged in, false = on battery.
- `Op::Service { name, start }`: service start type via `ChangeServiceConfigW` (2 automatic, 3 manual, 4 disabled).
- Admin: `Op::needs_admin` is true for `Hive::Machine` registry ops and every `Op::Service`. `Tweak::needs_admin` = any op needs it. Plans and processor power settings never ask for admin here (Windows lets a user change them).
- `After` (badge on the row, and the "Done" dialog): `Now`, `Game` ("Restart the game"), `SignOut`, `Restart`. `Engine::apply` reports the largest `After` of the applied tweaks, `None` if it is `Now`.
- `group: Some("plan")`: the three plan tweaks exclude each other (ticking one unticks the others; `Engine::apply` keeps only the last plan in the list).

## Power (`Cat::Power`)

| id | Writes | Admin | After | Needs |
|---|---|---|---|---|
| `plan_ultimate` | `Op::Plan(ULTIMATE)` = `e9a42b02-d5df-448d-aa00-03f14749eb61` (hidden template, copied the first time) | no | Now | `Needs::Plan(ULTIMATE)` |
| `plan_high` | `Op::Plan(HIGH)` = `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c` | no | Now | `Needs::Plan(HIGH)` |
| `plan_balanced` | `Op::Plan(BALANCED)` = `381b4222-f694-41f0-9685-ff5bb260df2e` | no | Now | `Needs::Plan(BALANCED)` |
| `battery_boost_efficient` | `Op::Power { BOOST_MODE, ac: false, val: 3 }`: PERFBOOSTMODE `be337238-0d82-4146-a960-4f3749d470c7` = 3 (Efficient enabled), on battery, active plan | no | Now | `Needs::Battery` |

Notes:
- `Needs::Plan(g)` is met when `find_plan(g)` finds a listed plan with that GUID or the same friendly name, or when `plan_name(g)` knows it (a hidden template). Some laptops (Modern Standby) have no Ultimate template: the tweak shows "Not on this PC".
- A plan tweak is "On" when `plan_is_active(src)`: the active GUID is `src`, or (for a template, or a built-in plan that is not in the list) the active plan has the same friendly name as `src`.
- `battery_boost_efficient` is applied after the plan of the same batch (plans are sorted first), so it lands on the new plan. Values of PERFBOOSTMODE: 0 off, 1 on, 2 aggressive, 3 efficient, 4 efficient aggressive (`boost_name`).
- `Needs::Battery` = `Backend::has_battery`; the real one reads `GetSystemPowerStatus` and says no battery when `BatteryFlag` is 128 or 255.

## Games (`Cat::Games`)

| id | Writes | absent | Admin | After |
|---|---|---|---|---|
| `game_mode` | `HKCU\Software\Microsoft\GameBar` `AutoGameModeEnabled` = DWORD 1 | 1 | no | Now |
| `hags` | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers` `HwSchMode` = DWORD 2 | none | yes | Restart |
| `windowed_opt` | DirectX string `SwapEffectUpgradeEnable=1;` | - | no | Game |
| `vrr` | DirectX string `VRROptimizeEnable=1;` | - | no | Game |
| `gamedvr_off` | `HKCU\System\GameConfigStore` `GameDVR_Enabled` = 0; `HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR` `AppCaptureEnabled` = 0 and `HistoricalCaptureEnabled` = 0 | 1, 1, 0 | no | Game |

- `game_mode`: Windows' default is on, and a missing value counts as on, so on most PCs the status is already "On" and Apply logs nothing (unit test `each_tweak_applies_and_undoes`).
- `hags`: HwSchMode 2 = on, 1 = off. Only effective on WDDM 2.7+ drivers (the tweak's own `cost` text).
- `gamedvr_off`: three ops; if one fails the tweak stops there and the earlier ones stay in the log (undoable).

## Windows (`Cat::Windows`)

| id | Writes | absent | Admin | After | Needs |
|---|---|---|---|---|---|
| `visual_fx` | `HKCU\Control Panel\Desktop` `UserPreferencesMask` = REG_BINARY `90 12 03 80 10 00 00 00`; `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects` `VisualFXSetting` = 3; `HKCU\Control Panel\Desktop\WindowMetrics` `MinAnimate` = REG_SZ "0"; `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` `TaskbarAnimations` = 0 | none, 0, "1", 1 | no | SignOut | - |
| `transparency_off` | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` `EnableTransparency` = 0 | 1 | no | Now | - |
| `startup_delay_off` | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize` `StartupDelayInMSec` = 0 | none | no | SignOut | - |
| `fast_startup_on` | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power` `HiberbootEnabled` = 1 | 1 | yes | Now | `Needs::Hibernation` |

- `visual_fx` = "Adjust for best performance" but keeps smooth screen fonts and thumbnails. VisualFXSetting 3 = custom. The whole 8-byte mask is written (not single bits); Undo writes back the exact old bytes.
- `startup_delay_off`: the `Serialize` key usually does not exist; the engine records it as the key it created (`made`) and Undo deletes the value and then the key if empty.
- `Needs::Hibernation`: available unless `HKLM\SYSTEM\CurrentControlSet\Control\Power` `HibernateEnabled` is DWORD 0 (`Engine::available`). Fast Startup is on by default, so it is usually already "On".

## Fixes (`Cat::Fixes`)

| id | Writes | Admin | After |
|---|---|---|---|
| `sysmain_off` | `Op::Service { name: "SysMain", start: 4 }` (Disabled) | yes | Restart |
| `mpo_off` | `HKLM\SOFTWARE\Microsoft\Windows\Dwm` `OverlayTestMode` = DWORD 5, absent none | yes | Restart |

`Cat::Services` ("Services (advanced)") exists with a title and note but holds no current tweak (its only member `search_off` is retired). The Tweaks page draws only categories that have tweaks.

## Status of a tweak

`Engine::status`: `Unavailable` when `available` is false; else count the ops already done (`op_done`): all = `On`, none = `Off`, some = `Partly`. `App::to_apply` keeps the ticked ids whose status is `Off` or `Partly`. A tweak already `On` is reported in `Report::already` and logs nothing; an `Unavailable` one fails with `Fail::Missing`.

Per-op "done":
- Reg: `reg_get(...)` (or `absent`) == `val` (type and value must match: a REG_SZ "0" is not DWORD 0).
- DxFlag: `dx_get(string, name) == val`.
- Plan: `plan_is_active`.
- Power: the active plan's value == `val`.
- Service: `service_start(name) == start` (read from `HKLM\SYSTEM\CurrentControlSet\Services\<name>` `Start`).

## How each op is undone

Each op logs one `Before` entry in `undo.json` just before the write (`Engine::apply_op` → `change_logged`). Nothing is logged when the setting already has the target value.

| Op | Logged as | Undo does |
|---|---|---|
| Reg | `Before::Reg { hive, path, name, old, made }` (`old` = exact type and bytes, `None` = did not exist; `made` = highest key the write created) | `old` Some: writes it back exactly (even a REG_QWORD or REG_EXPAND_SZ via `Val::Raw`); None: deletes the value, then each key from `path` up to `made` while empty |
| DxFlag | `Before::DxFlag { name, old, whole }` (`old` = the pair's value or None; `whole` = the full value before) | puts the pair back or removes it; when the remaining pairs equal those of `whole`, writes `whole` exactly; if the string becomes empty and the value did not exist, deletes it and created keys |
| Plan | `Before::Plan { old, created }` | activates `old`; if `old` no longer exists, Balanced (or another listed plan) with a notice; then deletes `created` |
| Power | `Before::Power { plan, setting, ac, old }` | writes `old` to that plan (nothing if the plan is gone) |
| Service | `Before::Service { name, old }` | sets the old start type |

Undo needs admin when any entry is HKLM, a service or a power attribute (`Before::needs_admin`).
