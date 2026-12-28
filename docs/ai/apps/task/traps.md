# apps/task: traps and invariants

Read this before changing sampling, ending, elevation or startup entries.

## Invariants

- **A process is (PID, create time), never a PID alone.** PIDs are reused; rates, selection, `--end` and `sys::end` all compare the start time (comment in `end`).
- **Nothing is ended without the dialog's OK**, even after a restart as administrator (`open_pending_end` only reopens the dialog).
- **Parents are ended before their children** (`parents_first`): a running parent would restart a helper.
- **The desktop never stays away**: Explorer is restarted, not ended, with the rights it had (`shell::restart_explorer`).
- **Startup entries are never deleted.** Off = a `StartupApproved` value or the task's Enabled flag, like Windows (module comment of `startup.rs`).
- **The window does no Windows reading per refresh**: everything comes from the sampler thread; only Details reads the command line on demand.
- **Tests never touch real startup entries, real processes nor Explorer**: `PLUME_TASK_STARTUP_KEY` confines the page; tests end only their own dummy process.

## Things that look wrong but are right

- Memory is the private working set, not the working set (what only this process uses).
- Graphics per process is its busiest engine, not the sum of engines; the card total is the busiest engine summed over processes.
- Group CPU and GPU are capped at 100.
- The disk percentage of the PC is the busiest disk's: with an average, a full second disk would hide.
- The first sample shows 0 % everywhere (no previous totals): no point of the graphs and no summary is made from it, and the next one comes within 500 ms, even when refreshing is paused. Own CPU history starts at the 3rd sample.
- While minimized the per-process history is cleared, so the first visible sample after restoring shows 0 for rates (the summary waits for the next one, 500 ms later at most).
- The Graphics graph is shorter than the others after the window was minimized: it is not read then, and "not read" is not 0 %.
- As administrator, End task refuses the hosts of Windows' services although Windows would allow it: see `sys::verdict`.
- The window mark is removed before asking for elevation (`unmark`): otherwise the new elevated instance would find this window and hand itself over to it.
- A second launch does not forward its arguments to the open window. When Plume Task runs as administrator, `sys::hear_launches` lets that launch reach it.
- A `StartupApproved` value longer than 64 bytes is read as "on" (buffer of `read_binary`).

## Windows quirks handled

- `NtQuerySystemInformation` buffer grows on `STATUS_INFO_LENGTH_MISMATCH`.
- `GetSystemTimes` kernel time includes idle time.
- Network: filter/port drivers repeat the real adapter's counters, so only hardware interfaces count; deltas per adapter avoid jumps when an adapter comes up.
- PDH formatted values are read with `NOCAP` (several engines or disks can exceed 100).
- `exe_of` finds ".exe" case-insensitively on the original bytes (lowercasing can change byte length, e.g. "İ").
