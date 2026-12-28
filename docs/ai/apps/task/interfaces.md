# apps/task: command line, environment, test socket

Read this when you start Plume Task from another program or a test, or need an environment variable.

## Command line (`ui::Start::parse`)

| Arguments | Does |
|---|---|
| (none) | the window; a second launch brings the open one forward (its arguments are not passed on) |
| `--end g:<pid>:<create>` | Apps page; once the list is read, the End dialog of the program holding that process (create = FILETIME start time) |
| `--end p:<pid>:<create>` | same, for that one process |
| `--page <apps|perf|startup|settings>` | opens on that page (unknown → apps; without it, the page of last time) |
| `--user <SID>` | beside one of the others: the account whose startup entries are "your account" ([internals-startup.md](internals-startup.md)). It only chooses what is read |

`--end` and `--page startup` are what "Restart as administrator" passes (verb `runas`), with `--user`. Ending still needs the user's confirmation.

## Programs started

Itself elevated (`runas`); Explorer through `plume_ui::folder::show` (Open file location; never in test-hook builds); what is typed in "Run new task" (`shell::run`, with `runas` when "as administrator" is on); `explorer.exe` when the desktop is restarted (`shell::restart_explorer`). Test builds never ask for rights nor touch Explorer: they write `run.txt` and `explorer.txt` in the data folder.

## Network

None ("Everything stays on this PC: Plume Task sends nothing online.").

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_TASK_DIR` | settings folder |
| `PLUME_TASK_STARTUP_KEY` | startup page reads and writes only `HKCU\<key>\Run` and `HKCU\<key>\StartupApproved\...`; no HKLM, no tasks |
| `PLUME_TASK_STARTUP_DIR` | with the key: the Startup folder used |
| `PLUME_TASK_TEST_PORT` | test socket (test-hook build); also skips the single-instance check |
| `PLUME_TASK_NOACTIVATE` | window opens without focus |
| `PLUME_TASK_TEST_UAC` | test builds: `yes` = pretend Windows accepted the restart as administrator |
| `APPDATA`, `ProgramData`, `LOCALAPPDATA` | Startup folders, data folder |

Language and theme also follow Plume Suite's choice through plume-ui (`PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` per README).

## Cargo

Package `plume-task`, feature `test-hook` (= `plume-ui/test-hook`).

## Test socket (`src/test_hook.rs`)

One JSON per line on 127.0.0.1:`PLUME_TASK_TEST_PORT`: `state` (pages, numbers, the list's first rows), `hits`, `click {id}`, `dclick {id}`, `rclick {id}` (ids = `Debug` of `Hit`, e.g. `Header(Mem)`, `Row(3)`), `type {text}` (search field, or the line of "Run new task" while it is open), `key {vk, ctrl}`, `go {page}`, `select_pid {pid}`, `set {key, value}`, `scroll {y}`, `repaint`, `pretend_blocked {pid, why: elevated|system|service|own|gone}`, `pretend_slow {ms}` (Run new task takes that long to look for each file), `pretend_refuse {on}`.
