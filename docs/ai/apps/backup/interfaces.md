# backup: interfaces (command line, window messages, other apps, test hook)

Read this when another program starts or drives Plume Backup, or when you change a command-line option, a message to the window, an environment variable or a test-hook command.

## Program

Package `plume-backup`, binary `plume-backup.exe` (`src/main.rs`), GUI subsystem in release. Dependencies: `plume-ui`, `plume-update`, `serde`, `serde_json`, `sha2`, `windows` 0.61. Feature `test-hook` (with `plume-ui/test-hook`), never in a release. No network request of its own (README "What goes online": nothing); a share is reached through Windows file sharing.

## Command line

| Arguments | Effect | Exit |
|---|---|---|
| none | the window (or brings the running one forward) | |
| `--background` | starts hidden with the tray icon; if one is running, nothing | |
| `--run` | running instance: sends `run` (every non-paused plan queued); else starts and queues them | |
| `--versions "<path>"` | the window on the backups of that file or folder (sent to the running one). Used by "Previous versions" of Plume FEx | |
| `--unregister` | deletes the Run value, sends `quit` to the running instance and waits up to 5 s for its window to go | 0 |
| `--ensure-plan "<name>" --source "<dir>" --dest "<dir>" [--keep <n>]` | create or update a plan (below) | 0 ok, 1 refused (or `plans.json` cannot be read or written now), 2 bad arguments |
| `--run-plan "<name>"` | back up that plan now and wait | 0 ok (summary on stdout), 1 failure (reason on stderr), 2 bad arguments |

Flags are matched case-insensitively. `cli::parse` takes the value after a flag unless it starts with `--`. For `--ensure-plan` and `--run-plan`, the language of messages is the app's (`i18n::set` from settings) because Plume Boost shows them.

### `--ensure-plan` (`cli::ensure` = `ensure_known`, then `new_plan`)

- Name trimmed, not empty; source and dest absolute; source must be a folder.
- A plan with that name (trimmed, case-insensitive) exists → its sources become exactly `[source]`; destination, schedule and versions kept (the user may have changed them); refused if that makes it overlap (`Overlap`, `NoDest`). Changed or not is reported ("Plan saved." / "Plan already up to date.").
- Else a new plan: Versions mode, `Schedule::Manual`, `keep_versions` = `--keep` or 30; `check`: a missing destination is created (only after the overlap test passed); folder name unique on this PC; `dest_serial` read.

### `--run-plan` (`cli::runnable`, `run_once`, `record`)

Unknown plan → "No plan named ..."; paused → refused. The summary is "Files: N, copied: N, unchanged: N, errors: N" (`report_text`).

### With or without a running window

`main` looks for the window mark first.

- Window found (`handed`): sends `ensure-plan <nonce>\n<JSON of Ensure>` or `run-plan <nonce>\n<name>` (nonce = `<pid>-<nanos>`), then polls `<data>\cli\<nonce>.json` every 150 ms for an `Answer { ok, message }` (written through a `.tmp` and renamed, then deleted by the reader). Limits: 20 s for ensure, 30 min for run; the window closing → error. The window queues the plan again if it is already running ("it runs once more afterwards, so the answer covers files written just now") and answers in `on_done`. A successful run asked this way shows no balloon.
- No window (`here`): loads `plans.json`, does the work in this process, saves. `plans.json` held by another program for more than 2 s: exit code 1, nothing is written; a running window answers the same. After a run it reloads `plans.json` and records only that plan's state.

Plume Boost uses this for the plan `Plume Boost settings` (`apps/boost/src/backup_link.rs`, named in `src/today.rs`).

## Window messages (`Event::Opened` text through plume-ui `launch::start`)

| Text | Effect |
|---|---|
| `quit` | quit for good |
| `ensure-plan ...` / `run-plan ...` | `App::cli_request` |
| `run` | queue every non-paused plan |
| anything else (`open`) | show and bring the window forward |

Window mark: `PlumeBackupWindow`, or `PlumeBackupWindow-<8 hex FNV-1a of the lower-cased PLUME_BACKUP_DIR>` when that variable is set (a test copy and the real one never answer each other). With `PLUME_BACKUP_TEST_PORT` set, a launch does not hand off to a running instance.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_BACKUP_DIR` | data folder instead of `%LOCALAPPDATA%\Plume\Backup`; also changes the window mark |
| `PLUME_BACKUP_NOACTIVATE` | window opens without focus |
| `PLUME_BACKUP_TEST_PORT` | test hook port (test-hook builds); also disables hand-off and balloons |
| `PLUME_BACKUP_RUN_KEY` | registry key used for "Start with Windows" (test-hook builds) |
| `PLUME_TEST_FOLDER` | answer of the folder dialog (plume-ui, test-hook builds; settable with the `env` command) |
| `PLUME_TEST_SETTLED` | set: a destination that is away is told without waiting ten minutes (test-hook builds; settable with `env`) |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | language and theme overrides read by plume-ui (README) |
| `LOCALAPPDATA` | data folder |

## Test hook (`src/test_hook.rs`)

TCP on 127.0.0.1, one JSON command per line (`cmd`), one JSON answer per line: `state` (plans, runs, restore view with `other` and `others`, `closed` = the password is asked, `not_back`, `recovery` = the text shown, toast, log), `ui_lang`, `hits`, `click` (`id` as `hits` names it, e.g. `Run(0)`), `dblclick`, `type` (`text` into the open field), `key` (`vk`), `keydown`, `wheel` (`x`, `y`, `dy`), `leave`, `env` (`key`, `value`), `wait` (`timeout` seconds: until no run, queue or restore), `schedules`, `devices`, `shot` (`file`: a .bmp of the window as it is drawn, on the invisible desktop too), `quit`.
