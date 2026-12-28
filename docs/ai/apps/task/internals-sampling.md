# apps/task: sampling, grouping, rates and the summary

Read this when you change how numbers are read, turned into rates, grouped into programs, scored for battery, or summarised.

Source: `src/sampler.rs` (`start`, `Sampler::sample`, `Control`, `icon_key`), `src/sys.rs` (`processes`, `system_times`, `memory`, `net_counters`, `Windows::read`, `image_path`, `file_info`, `icon_pixels`, `gpu_info`), `src/pdh.rs` (`Query`, `parse_engine`, `gpu_split`), `src/model.rs`.

## The sampling thread (`sampler::start`)

Thread named `sampler`, COM STA. Loop: `sample(visible)` → `took_us` → send a closure to the window (`deliver` → `App::on_sample`); stop when the window is gone. Wait = interval minus the time spent (interval 0 = paused: waits 3600 s); `Control::wake()` (mpsc channel) cuts the wait short; several wake-ups count as one. A visible reading without rates (`Sample::rates` false: the first one, or the window coming back) is followed by another within 500 ms, once, even when paused (`wait`, `SETTLE`). Woken after an End, a settings change, F5, and when the window is restored.
`Control { interval: AtomicU32, visible: AtomicBool }`: `visible` is set false on `Event::Resized` when the window is minimized.

## One sample (`Sampler::sample`)

Whole PC, every time:
- CPU: `GetSystemTimes` (idle, kernel, user) → `model::system_cpu` (kernel includes idle; busy = total − idle).
- Memory: `GlobalMemoryStatusEx` (used = total − available) and `GetPerformanceInfo` (commit, commit limit, system cache, × page size).
- Network: `GetIfTable2`, only adapters that are up, hardware (`InterfaceAndOperStatusFlags` bit 0) and not type 24 (loopback); `model::net_delta` sums per-adapter differences only for adapters present in both readings (an adapter coming up does not add everything it counted since boot) / seconds.
- Disks: PDH `\PhysicalDisk(*)\Disk Read Bytes/sec`, `...\Disk Write Bytes/sec`, `...\% Idle Time` arrays, one `model::Disk` each (active = 100 − idle, clamped; name from the instance, `pdh::disk_name`). The PC's `disk_active` is that of the busiest disk (`model::disks`), not the average. Free space of its drives every 30 s (`sys::free_space`).
- Own CPU: `GetProcessTimes` of Plume Task.
- Graphics (only when visible): PDH `\GPU Engine(*)\Utilization Percentage` array; instance names `pid_<pid>_luid_..._phys_N_eng_M_engtype_X` (`parse_engine`); per process = its busiest engine (≤ 100); whole card = the busiest engine summed over processes (≤ 100) (`gpu_split`). PDH values are read with `NOCAP` (above 100 allowed, clamped here). `has_gpu` = the counter exists; `gpu_read` = it was read this time.
- Uptime: `GetTickCount64`.
Minimized: stops here (`groups: None`) and clears the per-process history, so rates restart cleanly.

Per process (visible only):
- `sys::processes`: one `NtQuerySystemInformation(SystemProcessInformation)` into a reused buffer (starts at 512 KB, grows on `STATUS_INFO_LENGTH_MISMATCH` to need + 64 KB). Fields read from the 64-bit `SpiFixed` layout: PID, parent PID, name (PID 4 unnamed → "System"), create time, user + kernel time, `WorkingSetPrivateSize` (memory shown), read/write transfer counts, threads, handles, session. PID 0 is skipped.
- Identity key = (PID, create time): rates use the previous totals of the same key; a new key starts at 0.
- CPU % = `model::cpu_percent(before, now, wall 100 ns, ncpu)` = Δbusy × 100 / (Δwall × logical CPUs), clamped 0..100. Disk = Δread, Δwrite per second.
- Path: `image_path` (`QueryFullProcessImageNameW` with `PROCESS_QUERY_LIMITED_INFORMATION`), read once per key and cached.
- `windowed`: the PID owns a visible, unowned, non-tool window with a title that is really shown (`sys::Windows::read`, `EnumWindows`; cloaked windows of suspended Store apps are left out; a Store app's window belongs to the frame host (applicationframehost.exe), its own process is found by the `CoreWindow` inside).
- `hung`: one of its windows has not answered Windows for 5 s (`IsHungAppWindow`; the "Ghost" stand-in Windows draws is skipped, the real window counts). `Group.hung` = any of them. Shown as "Not responding"; it comes first in the summary.
- `services`: the display names of the services running in that process (`services::running`, `EnumServicesStatusExW`, every 5 s); `model::proc_label` names a host by them.
- Grouping (`model::group`): key = lowercase path, or `name:<exe>` when the path is hidden. Name and publisher = `FileDescription` and `CompanyName` of the exe (`file_info`: first listed translation, then 040904b0, 040904e4, 000004b0), cached per lowercase path; otherwise `pretty_name` (known system names such as `msmpeng.exe` → "Microsoft Defender Antivirus", else capitalised stem). Group CPU = sum capped at 100; GPU = sum capped at 100; memory, read, write summed; `windowed` if any process is.
- Battery impact: `impact_score` = cpu + gpu × 0.6 + disk MB/s × 0.5, smoothed per group with k = clamp(dt/20, 0.05, 1) (about 20 s); `impact_level` thresholds 0.5, 3, 10, 25 → Very low, Low, Moderate, High, Very high.
  Readings without rates leave the score as it was.
- Icons: for groups seen for the first time, at most 24 per sample, `icon_pixels` (`SHGetFileInfoW` large icon → WIC premultiplied BGRA), keyed by `icon_key(path)` (hash of lowercase path with the top bit set).

## In the window (`App::on_sample`)

History (`Hist::add`, from the second reading; the graphics' points are cleared by a reading that did not include them: `HIST` = 60 values, cleared when the refresh speed changes; `App::hist_ms` = the time between two of them, and the graphs say what they cover: 30 s, 60 s or 2 min) for cpu, memory %, disk active, net in/out, gpu, own CPU (own from the 3rd sample). When groups came: the summary (only from a reading with rates, otherwise the last one stays) uses averages of the last 5 values for cpu, disk and gpu (`model::summary`), then `rebuild` (sort, filter, rows), then a pending `--end` dialog.

## "What's slowing my PC" (`model::summary`)

Checks (value, busy, hard): memory % (80, 90), CPU (50, 80), disk active (60, 90), GPU (70, 90; 0 without counters). A program that does not answer comes before them ("{} is not responding"). The worst = highest level, then furthest past its busy limit. Titles: "Memory is filling up" / "Memory is almost full", "The processor is busy" / "The processor is working hard", "The disk is busy" / "The disk is very busy", "The graphics card is busy" / "The graphics card is working hard", each followed by "(N %)"; detail names the top group for that resource. A host of Windows' services is named without "End it". Nothing busy: "Your PC is running smoothly" and the busiest program if ≥ 1 % CPU. `key` = that group (the Show button reveals it).

## Formatting (`model`)

`size` binary units (1024) B/KB/MB/GB/TB (French o/Ko/...), `rate` (below 0.05 MB/s shows "0 MB/s" or one decimal), `bits` (network in Kbps/Mbps/Gbps; French bit/s), `percent` (0, one decimal under 10, else integer), `uptime` ("{} d {} h {} min" / "{} h {} min" / "{} min {} s"). Decimal comma for French and the other languages except Japanese and Chinese (`i18n::decimal_comma`); thousands grouping per language (`perf::group_digits`, `i18n::thousands`).
