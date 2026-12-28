# apps/task: features

Read this when you need to know what Plume Task shows and does, page by page, with the code that does it and its defaults.

Plume Task (`plume-task.exe`): a task manager. Programs grouped by executable, live graphs, startup apps. Nothing goes online.

## Apps page (`src/ui/apps.rs`)

- "What's slowing my PC" card (green/orange/red badge, title, detail, Show button when level > 0 and a program is named): see [internals-sampling.md](internals-sampling.md).
- "Run new task" (title line, Ctrl+N): a program, a folder, a document or an address, with "Browse" and "as administrator": see [internals-end-task.md](internals-end-task.md).
- "Not responding" next to the name of a program with a window that no longer answers; the card at the top says it first.
- Search box ("Search a program, a process or a PID"; Ctrl+F): matches program name, key (lowercase path), publisher, a process name, or an exact PID (`model::matches`).
- "{} programs, {} processes" count; buttons Details and End task (enabled with a selection).
- Columns: Name, Processor, Memory (private working set), Disk (read + write per second), Graphics (busiest engine; "—" without GPU counters), Battery impact (Very low … Very high). Header click sorts; same column flips; a new column starts descending except Name. Sort and direction saved (`sort`, `desc`).
- Cells tinted orange by load: CPU / 40 %, memory / 20 % of RAM, disk / 16 MB/s, GPU / 40 %, impact level / 5 − 0.15; strength ≤ 0.55.
- Sections "Apps" (a visible window) and "Background processes" with counts (setting `sections`, default on); otherwise one list.
- A program with several processes has a chevron; expanded rows list its processes; the hosts of Windows' services are named by the services they run (also in Details, "Services"). Double-click: expand (several processes) or Details.
- Right-click menu: End task (red), Open file location, Details, Show its processes / Collapse.
- Details dialog: for a program (Program, Publisher, Processes, PIDs (first 12 + "…"), Started, Location, Command line, Memory, Processor, Threads) or a process (Program, Process, PID, Parent PID, Started, Location, Command line, Memory, Processor, Threads, Handles); "Not available" when Windows refuses; Open file location (Explorer with the file selected).
- Empty states: "Reading the programs…", "No program matches this search" + Clear the search, "The list is paused" + Resume (sets 1 s).
- End task: see [internals-end-task.md](internals-end-task.md). On the Explorer that draws the desktop, it proposes to restart it.

## Performance page (`src/ui/perf.rs`)

Subtitle "Windows has been running for {} · {} processes · {} threads". Cards with a graph that says what it covers ("30 seconds", "60 seconds", "2 minutes", by the refresh speed): Processor (CPU name; Logical processors, Handles, Up time), Memory ("{} of {} in use"; Available, Committed, Cached), a Disk card per disk (its drives, active time; Read, Write, Free space), Network ("All connected adapters"; Receive, Send in bits), Graphics (card name or "Graphics card"; Dedicated memory when known). Two cards per row when wide enough.

## Startup apps page (`src/ui/startup_view.rs`)

Run keys (your account, all accounts 64/32-bit), the two Startup folders, logon scheduled tasks (not `\Microsoft`); a switch each; Refresh; details on click. See [internals-startup.md](internals-startup.md).

## Settings page (`src/ui/settings_view.rs`)

Appearance: Language (drop-down: "Same as Windows", then every Plume language by its own name), Theme (Same as Windows / Dark / Light). Numbers: Refresh — Fast (½ s) 500 ms, Normal (1 s) 1000 ms (default), Slow (2 s) 2000 ms, Paused 0; "Apps apart from background processes" switch. About: "Plume Task itself uses {} of the processor (average of the last minute)." and "Everything stays on this PC: Plume Task sends nothing online.".

## Sidebar (`src/ui/paint.rs`)

Logo and name; Apps, Performance, Startup apps; two gauges always visible (Processor with "{} processes", Memory with "{} of {}"); Settings at the bottom.

## While minimized

Only whole-PC numbers are read (graphs continue); the process list and the graphics card are not read, so the Graphics graph starts again when the window comes back. Restoring wakes the sampler at once.
