# apps/boost: live numbers and the wake-up delay

Read this when you change what Overview, the sidebar, the Processor page or the monitor window show, or how a number is measured.

Source: `src/live.rs` (`Live`, `History`, `Control`, `Wake`, `start`, `measure_wake`, `Pdh`, `Nvml`), `src/ui/mod.rs` (`take_snap`, `on_live`).

## The reader thread (`live::start`)

One thread, COM multithreaded, loops every 1000 ms (`TURN`) until `Control.stop`.

While nobody looks (`Control::watch(false)`), nothing is read: `deliver(None)` every 5 s (`IDLE_TURN`), for the crash guard only. `App::watch` decides: window not minimized, or monitor open, or a try or a stability test under way, or the first reading not there yet; called at `Event::Resized` and at each turn. `watch(true)` wakes the thread at once; away for more than 3 s, the curves start again empty (`Live::resume`), everything is read at the first tick, and `samples` starts so that this tick also refreshes the window and checks the guard.

Each tick:
- PDH (English counter names, `PdhAddEnglishCounterW`): `\Processor Information(_Total)\Processor Frequency` (base MHz) and `\Processor Information(_Total)\% Processor Performance`; effective clock = base × perf / 100; `peak_mhz` = max seen since start; load = `\Processor(_Total)\% Processor Time` clamped 0-100. If the two frequency counters cannot be added, no processor numbers at all.
- Telemetry of the card chosen on the Graphics page (`Control.card`, set by `reload_gpu`) via `Backend::gpu_telemetry`. Another card: the graphics curves start again (`Live::read_card`, `History::forget_card`), the others go on.
- `History::add` (after timer and memory, before the plan of this tick): 120 values (`HISTORY`) per series, NaN for missing: cpu %, cpu MHz, memory %, gpu %, gpu MHz, gpu temp, gpu W, gpu fan (% or rpm).
- Timer resolution via `ntdll!NtQueryTimerResolution` (100 ns units → ms): (current, finest, coarsest).
- Memory: `GlobalMemoryStatusEx` (used = total − available).
- Active plan GUID and name (`live::plan`).
- Every 2nd tick: DXGI adapter names joined with NVML read-only clocks (`nvml.dll` from System32: `nvmlDeviceGetClockInfo` graphics 0 / memory 2, `nvmlDeviceGetMaxClockInfo`; at most 4 devices; matched by name).
- `samples += 1`, then the `Live` copy is sent to the window (`App::on_live`).

`cpu_name()` = `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0` `ProcessorNameString`.

## What the window does with a tick (`App::on_live(Option<Live>)`)

- `None`: only `check_guard`.
- `samples % 3 == 1` and not busy: `refresh()` (statuses, log copy, plan limits, attribute visibility, admin) and, if no try/test and no unsaved draft, `reload_gpu()`.
- First tick: opens the monitor if `Settings.monitor`; toasts refused log entries; toasts an unreadable log kept aside (last, so it wins).
- `samples % 5 == 1`: `check_guard`.
- Forwards readings to the monitor window, or forgets it if closed (`monitor::alive` = `IsWindow`), saving `monitor = false`.

## Wake-up delay (`measure_wake(rounds)`)

A high-resolution waitable timer (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) set to 1 ms relative (−10,000 × 100 ns), `WaitForSingleObject` up to 100 ms, lateness = elapsed (QPC) − 1000 µs, floored at 0. Sorted: median, p99 (index n×99/100), max. Overview's "Measure" uses 400 rounds; the before/after snapshot of an Apply uses 250. No processor load is generated (the thread sleeps).

## Before / after an Apply

`take_snap` (worker thread): plan name, `cpu_now()` (two PDH reads 500 ms apart), timer, memory used, wake (250). Taken after the safety snapshot and before `Engine::apply`, then again 600 ms after it. Shown in Overview "Before and after the last Apply" (`App.snaps`); not saved.

## Processor page numbers

`live::limits(be, plan)` = `[[min, max, boost, epp, park]; plugged in, on battery]` of the active plan (`power_get` on `SUB_PROCESSOR`). `App.attribs_shown` = all three `ATTRIB_SETTINGS` have attribute 0.
