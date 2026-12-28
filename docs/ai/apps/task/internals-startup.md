# apps/task: startup apps (read, turn on, turn off)

Read this when you change the Startup apps page: where entries are read, how one is turned off, or the test key.

Source: `src/startup.rs` (`Source`, `Entry`, `Kind`, `list`, `set_enabled`, `approved_on`, `approved_value`, `exe_of`, `logon_tasks`, `set_task`, `Refused`), `src/ui/mod.rs` (`load_startup`, `toggle_startup`, `startup_details`), `src/ui/startup_view.rs`.

## Where entries come from (`Source::list`)

| `Kind` | Read from | On/off state in |
|---|---|---|
| `RunUser` | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (REG_SZ / REG_EXPAND_SZ values; `%VAR%` expanded) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` |
| `RunMachine` | `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` (64-bit view) | `HKLM\...\StartupApproved\Run` |
| `RunMachine32` | `HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run` | `HKLM\...\StartupApproved\Run32` |
| `FolderUser` | files of `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` (not `desktop.ini`) | `HKCU\...\StartupApproved\StartupFolder` (value = file name) |
| `FolderCommon` | files of `%ProgramData%\Microsoft\Windows\Start Menu\Programs\StartUp` | `HKLM\...\StartupApproved\StartupFolder` |
| `Task` | Task Scheduler (`ITaskService`), every folder from `\` (depth ≤ 7), hidden tasks included, except the `\Microsoft` folder; only tasks with a logon trigger (`TASK_TRIGGER_LOGON`) | the task's Enabled flag |

HKCU and `%APPDATA%` are those of the account Plume Task runs as (`Account::Own`). When it was restarted with the administrator rights of another account (`--user <SID>`, `Source::for_account`), "your account" is still the one that asked: `HKEY_USERS\<SID>` and `<its profile>\AppData\Roaming` (`Account::Other`, profile from `ProfileList`). If the SID is not well formed or that account can't be read (`Account::Unknown`), the kinds `RunUser` and `FolderUser` are left out; those of the administrator never take their place.

All registry opens use `KEY_WOW64_64KEY`. Values longer than 8 KB are read again with a bigger buffer up to 1 MB (test `a_long_run_value_hides_nothing`).
`Entry { kind, id, name, command, exe, publisher, enabled }`: `id` = value name, file name, or task path. `exe` = `exe_of(command)` (quoted path, else text up to the first `.exe` in any case, else first word); for folders, the file itself; for tasks, the first exec action's path (expanded, quotes trimmed). For Run entries the name becomes the exe's `FileDescription` when it has one; `publisher` = `CompanyName`. Sorted by name.
Listing runs on a thread (COM MTA) with the icons of the exes; it is loaded when the page is first shown (`App::go`, also for the page of last time at launch) and on Refresh.

## On or off (`approved_on`, `approved_value`)

A missing `StartupApproved` value = on. First byte odd = off. Writing: 12 bytes, first byte 2 (on) or 3 (off); when off, bytes 4..12 = now as FILETIME (like Windows). Values over 64 bytes are not read (`read_binary` buffer) and count as on. The Run value or the file itself is never changed or deleted.
Tasks: the task's `SetEnabled` with `VARIANT_TRUE` or `VARIANT_FALSE` (`set_task`).
`set_enabled` errors: `Refused::Rights` (key cannot be created or written, or task call fails) → if Plume Task is not admin, `Modal::Admin` offering a restart as administrator to `--page startup`; else toast "Windows refused: this one needs administrator rights."; `Refused::NotHere` → "This entry can't be changed here.".

## Page

Header "{} programs, {} on"; per entry: icon, name, place (`Kind::place`: "Registry, your account", "Registry, all accounts", "Startup folder", "Startup folder, all accounts", "Scheduled task at sign-in"), publisher, "running, {memory}" when a group with that exe path is running, switch On/Off. Click on a row = details (Program, Publisher, Where, Entry, Command line, State) with Open file location when the exe path is absolute.

## Test mode

`PLUME_TASK_STARTUP_KEY=<key>` (under HKCU): only `<key>\Run` (approved: `<key>\StartupApproved\Run`) and, with `PLUME_TASK_STARTUP_DIR`, that folder as `FolderUser` (approved: `<key>\StartupApproved\StartupFolder`); HKLM kinds and tasks are not read. The page shows "Test mode: a test registry key and folder.".
