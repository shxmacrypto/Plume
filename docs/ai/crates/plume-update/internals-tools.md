# plume-update: FFmpeg and yt-dlp, the shared lock and `--install-tools`

Read this when you change how Plume Music, Convert, Cut or Web fetch their tools, the lock between two programs, or
the lines and exit codes the hub reads.

Code: `src/tools.rs`. The tools live in `%LOCALAPPDATA%\Plume\tools` (module comment). The download addresses and
checksums are not here: each app keeps its own (a test in Plume Convert's `tools.rs` compares them). This module only
(1) keeps two programs from fetching the same tool at once, (2) runs the windowless `--install-tools` command the hub
starts after installing one of these apps and (3) puts a pinned program in place of an older or missing one (`renew`).

## The lock

- File `<dir>\<tool>.lock`, opened with `share_mode(0)`, access `GENERIC_WRITE | DELETE` (`0x4000_0000 | 0x0001_0000`),
  `FILE_FLAG_DELETE_ON_CLOSE` (`0x0400_0000`). Windows closes it when the process ends, even by a crash, so it can
  never stay stuck (test `a_killed_holder_frees_the_lock` kills a child holding it).
- `try_lock(dir, tool) -> io::Result<Option<Lock>>`: `None` while held. Errors 32 (sharing), 33 (lock), 5 (access:
  a file being deleted after release) mean held. Up to 3 tries when the folder vanishes between `create_dir_all` and
  open (another lock removing the empty folder it made).
- Re-entrant per thread: the thread-local `HELD` lists tools this thread holds; asking again returns a `Lock` with no
  file (so the app's own install path, called inside the command, does not wait for itself).
- `Lock::drop`: removes the tool from `HELD`; if taking the lock created the tools folder (`made`), removes it when
  still empty.
- `lock(dir, tool, on_wait)`: polls `try_lock` every 250 ms; calls `on_wait` once. If the lock file does not even exist
  after 15 s (a folder where nothing can be created), gives up with access denied.
- `busy(dir, tool)`: true when another program or thread holds it (opens the lock file for reading without sharing;
  creates nothing).
- `writing()`: a process-wide mutex held while a tool is written into the folder; `--hub` never exits in the middle.

## A pinned program in place of an older one (`renew`)

- `Pinned { tool, names, check, mark, url, sha256, older }`: the lock's name, the programs, the arguments that prove the first
  one runs, the mark file holding the SHA-256 of what is there (`ffmpeg.pinned`). `current(dir)`: programs there and the
  mark is this SHA-256. `older`: the SHA-256 pinned before; a mark that is in neither was written by a later Plume and
  is left alone (else two apps of two versions would replace each other's 120 MB at each launch). **When a pin changes,
  the former SHA-256 goes into `older`.** `QUICKJS` is the one pin kept here: yt-dlp's JavaScript runtime.
- `renew(dir, pin, download, unpack) -> Result<bool, Fail>`, blocking, for a background thread. `Ok(false)`: nothing to
  do, or not now: current, tried in the last 24 h (`<tool>.tried`), a connection paid by the amount (`metered()`).
- Order: lock, SHA-256 of the download, unpacked in `<tool>.part`, run once with `check`, then `swap`: each old program
  is renamed `<name>.old-<stamp>` and the new one takes its name; a rename that fails puts the old ones back. A program
  that runs can be renamed: another app's FFmpeg goes on to its end. `sweep` deletes the old ones nobody runs, now or
  at a later call.
- A failure changes nothing: the older program stays in use.
- An app calls it for what it already uses; it never decides to download an FFmpeg nobody asked for.

## The command

`command(args, dir, tools) -> Option<i32>`: None unless `--install-tools` is among the args (case ignored); otherwise
runs and returns the exit code, the app then exits without a window. Flags: `--check` (only report), `--hub` (stop
when standard input closes).

Steps (`run`): print `missing <tool> <MB>` for each missing tool; with `--check` return `EXIT_DONE` or `EXIT_MISSING`.
With `--hub`, a thread reads stdin until EOF, then takes `writing()` and `exit(EXIT_STOPPED)`. For each tool: present
→ `have`; else take the lock (printing `wait` once if it waits), check again (fetched meanwhile → `have`), print
`get <tool> 0`, run `Tool::fetch` with a progress callback (0..1 → whole percents, printed when they change), then
`done`. A failure prints `fail <tool> <kind> <message on one line>`; the next tool is still tried; the first failure's
code is the exit code.

| Line | Meaning |
|---|---|
| `missing <tool> <MB>` | not there; its download is about MB |
| `have <tool>` | there (or just fetched by another program): reused, never replaced |
| `wait <tool>` | another program is fetching it |
| `get <tool> <percent>` | downloading (`parse` clamps percent to 100) |
| `done <tool>` | downloaded, checked against its checksum, in place |
| `fail <tool> <kind> <message>` | kind `net`, `check`, `disk` or `other`; nothing half-written left (app's duty) |

| Exit code | Constant | `Fail` |
|---|---|---|
| 0 | `EXIT_DONE` | |
| 1 | `EXIT_OTHER` | `Fail::Other` (also an unknown argument) |
| 2 | `EXIT_NET` | `Fail::Net` |
| 3 | `EXIT_CHECK` | `Fail::Check` (checksum) |
| 4 | `EXIT_DISK` | `Fail::Disk` (`disk(io::Error)`) |
| 5 | `EXIT_STOPPED` | hub went away |
| 10 | `EXIT_MISSING` | `--check` found something missing |

`Tool { name, mb, present, fetch }`: `name` is `"ffmpeg"` or `"yt-dlp"` (also the lock name). `Fetch` is
`dyn Fn(&mut dyn FnMut(f32)) -> Result<(), Fail>`.

`parse(line) -> Option<Line>` reads a line back (`Line::Missing`, `Have`, `Wait`, `Get`, `Done`, `Fail`); trailing
`\r` and spaces trimmed; anything malformed is None. The hub's side: `apps/suite/src/tools.rs`, see
[../../apps/suite/internals-tools.md](../../apps/suite/internals-tools.md).
