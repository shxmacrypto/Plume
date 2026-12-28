# apps/boost: graphics card tuning, stability test, crash guard

Read this when you change the Graphics card page, a maker's driver binding, the try/keep flow, the stability test, the crash guard, profiles or "apply at sign-in".

Source: `src/gpu/mod.rs` (types, profiles, `Guard`, `system_dll`, `sym`), `src/gpu/nvidia.rs`, `src/gpu/amd.rs`, `src/gpu/intel.rs`, `src/gpu/stress.rs`, `src/ui/flows.rs`, `src/ui/gpu_view.rs`, `src/backend/real.rs` (`load_gpus`, `dxgi_cards`).

## Model

- `Knob` (key in test hook / JSON): `CoreOffset` `core_offset` (MHz, NVIDIA, Intel Arc), `MemOffset` `mem_offset` (MHz, NVIDIA), `CoreMax` `core_max` (MHz, AMD), `MemMax` `mem_max` (MHz, AMD), `Voltage` `voltage` (mV, AMD; lower = undervolt), `VoltOffset` `volt_offset` (mV, Intel Arc), `Power` `power` (W, or % around stock on AMD: `Caps.power_percent`), `TempLimit` `temp_limit` (°C, Intel Arc).
- `Range { min, max, step, default }`; `Range::new` forces step > 0 and clamps default; `sane()` = finite, min < max, default inside; `clamp(v)` = inside and on the steps.
- `Fan`: `Auto`, `Fixed(%)`, `Curve(Vec<(°C, %)>)`. `Caps { knobs, fan_fixed, fan_curve: CurveCaps { temp, speed, points }, power_percent }`. `Caps::clamp(tuning)` drops unknown knobs, clamps values, cuts the curve to `points`, sorts it and makes speeds never decrease; a fixed speed or curve the card lacks becomes `Auto`. `Caps::stock()` = defaults + `Auto`.
- `Card { id, name, vendor, integrated, caps, api, why_not, needs_waiver }`. Ids: `nvidia-<bus>-<slug>`, `amd-<uniqueid>-<slug>`, `intel-<bdf bus>-<slug>`, and `<vendor>-x-<slug>` for cards seen only by DXGI. `slug` = lowercase ASCII alphanumerics, max 40.
- `why_not` codes: `integrated`, `no-library` (DXGI sees a vendor no library answered for), `driver` (library answered, nothing tunable). Texts in `gpu_view::why_not_text`.
- `Telemetry`: core/mem MHz, temp, hotspot, fan %/rpm, power W, power limit W, usage %; each optional.

## Loading drivers

`system_dll(name)`: full path `GetSystemDirectoryW()\name`, only if the file exists, then `LoadLibraryW` (never the current folder or PATH). `sym<T>` = `GetProcAddress` transmuted. `Real` loads drivers lazily on first card question (`with_gpus`), in order NVIDIA, AMD, Intel, then adds DXGI adapters (vendor ids 0x10DE, 0x1002, 0x8086; software adapters skipped; integrated = dedicated memory < 512 MB) for vendors with no card yet. Calls go through a `Mutex` (one thread at a time).

### NVIDIA (`nvidia.rs`)
- NVAPI `nvapi64.dll`, functions from `nvapi_QueryInterface` ids (`NVAPI_INITIALIZE` 0x0150E828, `NVAPI_GPU_GET_PSTATES20` 0x6FF81213, `NVAPI_GPU_SET_PSTATES20` 0x0F4DAE6B...). Offsets of graphics (`CLOCK_GRAPHICS` 0) and memory (`CLOCK_MEMORY` 4) clocks in P0, kHz in the driver, MHz in Boost. A range is used only if editable, `sane`, includes 0, and spans ≤ 6000 MHz. Struct `P20` is asserted at 7416 bytes (v2), v1 = 7316 (`P20_V1_SIZE`).
- NVML `nvml.dll`: readings, power limit (range and default from the driver; used only if ≤ 2000 W and the setter exists), fixed fan speed (range from the driver, ≤ 100) or back to auto. If NVML returns NOT_SUPPORTED for the power limit, `nvidia-smi.exe -i <index> -pl <watts>` from System32 is run (`smi_power_limit`). NVML error 4 = needs admin.
- No fan curve (NVIDIA's driver keeps none; a curve would need a resident program). Offsets and the power limit go back to stock when Windows restarts; "At sign-in" re-applies them.
- Module comment: never run on a real NVIDIA card during development.

### AMD (`amd.rs`)
- ADLX `amdadlx64.dll`: `ADLXQueryFullVersion`, `ADLXInitialize`; objects are vtables, method indexes are constants (`SYS_GET_GPUS` 1, `TS_RESET` 5, `GFX_MAX_SET` 8...). Up to 8 GPUs.
- Knobs: `CoreMax` and `Voltage` (IADLXManualGraphicsTuning2, RX 5000+), `MemMax` (IADLXManualVRAMTuning2), `Power` in % (IADLXManualPowerTuning). Stock is unknown to ADLX: the value read at first load stands for `default` (`read_range`).
- Fan: curve only (driver keeps it); needs ≥ 2 points and speed max ≤ 100. "Fixed" is written as a flat curve on the current temperatures. There is no "Auto" for AMD: `fan_mode` index 0 on an AMD card falls through to the curve; `get` always reports `Fan::Curve`; `Driver::set` ignores `Fan::Auto`. "Stock settings" calls AMD's own reset (`TS_RESET`).
- Integrated (GPU type 1): readings only.

### Intel (`intel.rs`)
- IGCL `ControlLib.dll`, `ctlInit` with API 1.1 and Level Zero flag, up to 8 devices, only `device_type == 1` (graphics).
- Arc: `ctlOverclock{GpuFrequencyOffset,GpuVoltageOffset,PowerLimit,TemperatureLimit}{Get,Set}` (`OC`), ranges from `ctlOverclockGetProperties`. Units are rescaled: voltage in volts (|max| < 5) → mV ×1000; power in mW (max > 5000) → W ×0.001 (`IntelCard.scale`).
- Fans: `ctlFanSetDefaultMode`, `ctlFanSetFixedSpeedMode` (0-100 %), `ctlFanSetSpeedTableMode` (temp 25-100 °C, speed 0-100 %, at most min(max_points, 5) points).
- `needs_waiver` = tunable and `ctlOverclockWaiverSet` exists. Boost shows `Modal::Waiver { stock }`; on accept `Settings.intel_waiver = true` and what was asked goes on (Try, or Stock settings when `stock`), then the engine calls `gpu_waiver` before each `set_gpu` (`Engine::waiver_ok`; error text `NO_WAIVER` = `"waiver"` reopens the dialog). The driver forgets it with each program: everything that puts a card back (undo, Stock settings, Revert, crash guard, snapshot restore) calls `engine::going_back` first, which tells it again; only a new overclock needs the person's yes.
- Integrated (Iris Xe, UHD): readings only (power and load from energy/activity counters between two readings).
- Read-only probe: `cargo test -p plume-boost probe_ -- --ignored --nocapture`.

## Try, Keep, Revert

1. Controls change only `App.draft` (steps: knobs `max(step, 5)` for clocks/voltage, `max(step, 1)` otherwise; fan ±5; sliders map x to min..max). "Discard" copies `gpu_now` back.
2. "Try" (`gpu_try`): waiver check, `caps.clamp(draft)`, `guarded(Pending::GpuTry)` → snapshot → `under_guard` writes `gpu_guard.json` (refused by the disk: nothing is changed) → `Engine::set_gpu` (clamps again, logs `Before::Gpu` under "gpu" with the full previous tuning; a driver that refuses one value gets the previous ones back).
3. `Modal::Keep` with `KEEP_SECS` = 15 s countdown (`KEEP_TIMER` id 3, ticks every 250 ms). Keep → toast "Kept. For the next 10 minutes...". No answer, Cancel/Esc, or closing the window → `revert`: `Engine::revert_gpu` sets `prev` and removes the log entry the try added (only if it added one), puts back the guard of the change before (`back_to`), or clears it.
4. "Stock settings" (`gpu_stock`) = `Engine::reset_gpu` (logged, guard armed), no Keep question.

## Stability test (`stress.rs`)

Direct3D 11 compute shader compiled at run time (`D3DCompile`, cs_5_0) on the adapter of that vendor/name. `THREADS` = 262,144 per round; each thread iterates an LCG + xorshift; the CPU recomputes `CHECKS` = 64 results (`expected`) and counts mismatches. Iterations double/halve to keep each round 25-100 ms (target ~50 ms, far below Windows' 2 s TDR). Telemetry every 500 ms: max temp, clock, power; `min_clock_late` in the second half. Length `STRESS_SECS` = 60 s (`PLUME_BOOST_STRESS_SECS` for the fake card). `unstable()` = device lost or wrong results, even when the test was then stopped. `passed()` = not unstable, not stopped, started. `throttled()` = late min clock < 75 % of max. `calm()` (the green dot) = ran, not unstable, not throttled. Launched from Keep (countdown paused) or the page; `unstable()` during a try reverts at once and shows `Modal::StressDone { reverted: true }`; a test that was stopped or could not start says nothing of the settings: back to Keep with a new countdown, or a plain "Stability test" title (`paint::stress_title`).

## Crash guard

`Guard { card, changed_at, previous, boot, also, boot_id, uptime, asking, resets_from }` in `gpu_guard.json`, `GUARD_SECS` = 600. Written before the change. A second change within the minutes keeps the oldest settings of each card (`also`: the other cards). `Guard::verdict(&Sight)`:
- a driver reset in the minutes after the change → `Revert(DriverReset)`. Counted over `Guard::blamed()`: from `changed_at`, or from `resets_from` when another change was tried since and undone (`back_to`: now + `LATE_RESET` 5 s, since Windows may write the event a moment late), unless the reset came before that try;
- Windows started since (another `boot_id`; for files without it, an uptime that went back or a start more than 60 s later): without a clean shutdown since the change, and if the last sign of life (`last_alive`) is within the 600 s → `Revert(UncleanRestart)`; a crash hours later is not blamed on the card;
- "Keep these settings?" was not answered (`asking`) and Boost is gone → `Revert(NotKept)`;
- 600 s passed (counted with the PC's uptime, not its clock) → `Stable`; else `Wait`.
Sensors (`Real`): boot = now − `GetTickCount64`; clean shutdown = `HKLM\SYSTEM\CurrentControlSet\Control\Windows` `ShutdownTime` (FILETIME); resets = System log events Provider `Display`, EventID 4101, since the change (`EvtQuery`; the search of the whole log takes 0.1 s or more); `last_alive` is asked only after a restart (`Guard::restarted`).
Checked every 5th live tick in the window, each turn while nobody looks (`check_guard`, skipped during a try/test/busy): `guard_verdict` runs on a worker, one at a time, and `on_verdict` does nothing if a change began meanwhile or `gpu_guard.json` is another one. Headless at `--apply-gpu-profile` (`guard_headless`), at once.
A guard file that is damaged (`Guard::read` → `NoGuard::Damaged`): what the card had is not known, so nothing is set; the sign-in profile is paused (`unclean_restart`) and the file goes. One that can't be read at the moment (`Unread`): nothing is applied, and it is looked at again later. Revert: `revert_guard` sets `caps.clamp(previous)` on every card of the guard; refused, the guard stays and it is tried again once a minute; a card that is gone clears it; the log entries of cards that have their first settings again go (`Engine::forget_cards_put_back`); `Settings.gpu_signin_blocked = true`, `gpu_notice = reason.code()` (`driver_reset` / `unclean_restart`; `not_kept` does not block the sign-in); `Modal::GpuReverted`. `Reason::notice_text` also understands the full English/French sentences older versions stored. Undo (one or all) clears the guard once the card is back.

## Profiles and sign-in

`gpu_profiles.json` = `Profiles { list: [Profile { name, cards: {card id: Tuning} }], signin: Option<name> }`. Shown and applied through `Profiles::load` (never written from there); changed through `Profiles::to_change`, which keeps a damaged file aside as `gpu_profiles.bad.json` and refuses when the file can't be read; `save()` says when the disk refused, and the window says it. "Save as a profile" stores every tunable card's current tuning under `next_name()` ("Profile 1"...). "Load" puts this card's tuning in the draft (Try applies). "Delete" also clears sign-in if it was the one. "At sign-in" (`set_signin`): writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` `PlumeBoostGpu` = `"<exe>" --apply-gpu-profile` through `Engine::set_reg("gpu_signin", ...)` (logged, so Undo removes it), then the choice in the file (`choose_signin`: if one is refused, the other is not kept; switched off, the Run value goes in any case). Delete and "At sign-in" are off while a change is under way (it holds the engine). Clicking the chosen one again removes it; choosing one clears `gpu_signin_blocked` and `gpu_notice`.
`apply_profile_headless`: guard first (a revert ends with exit 0); blocked → 0; else `set_gpu` for each card of the profile (logged, all under one guard written before); exit 1 if any card failed. Refused for want of administrator rights: `gpu_notice` = `needs_admin`, and the page says why.
