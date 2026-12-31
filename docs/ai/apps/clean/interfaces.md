# apps/clean: command line, environment, test socket

Read this when you start Plume Clean from another program or a test, or need an environment variable.

## Command line (`src/main.rs`)

| Arguments | Does |
|---|---|
| (none) | the window, on Drives; a second launch brings the open one forward |
| `--cleanup` | the window on the Cleanup page (also forwarded to an open window). Used by "Restart as administrator" |
| `--for <profile folder>` | added to `--cleanup` by the window that asks for administrator rights: the profile of its user. Another one than this process's own (`clean::asked_by`): Windows gave the rights of another account, see `Places::other` |

## Programs started

`plume-clean.exe --cleanup --for "<profile>"` with verb `runas` (elevation); `plume-fex.exe <folder>`; the shell for Open and Show in Explorer. None in test-hook builds.

## Network

None. Settings page: "Nothing goes online. Scans stay on this PC and are not saved."

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_CLEAN_DIR` | settings folder |
| `PLUME_CLEAN_SANDBOX` | every cleanup place lives inside this folder (`LocalAppData`, `LocalAppData\Temp`, `Windows`, `ProgramData`, `Downloads`, `RecycleBin`); nothing outside it can be removed; removals are permanent; the real Recycle Bin is never touched; the folder is listed as the drive "Test folder"; elevation refused |
| `PLUME_CLEAN_SANDBOX_RUNNING` | with the sandbox: comma list of exe names treated as running |
| `PLUME_CLEAN_SANDBOX_ADMIN` | with the sandbox: `1` = act as administrator |
| `PLUME_CLEAN_SANDBOX_OTHER` | with the sandbox: `1` = as if started with another account's rights |
| `PLUME_CLEAN_TEST_PORT` | test socket port (test-hook build); also skips the single-instance check |
| `PLUME_CLEAN_NOACTIVATE` | window opens without focus |
| `PLUME_TEST_FOLDER` | answer of the folder picker in a test build (plume-ui `dialogs`) |

## Cargo

Package `plume-clean`; dependencies `plume-ui`, `plume-update` (install dir), `fex-core` (fast listing), `sha2`; feature `test-hook` (= `plume-ui/test-hook`).

## Test socket (`src/test_hook.rs`)

One JSON per line on 127.0.0.1:`PLUME_CLEAN_TEST_PORT`: `state` (scan, suggestions, last cleanup, log), `ui_lang`, `hits`, `click {id}`, `dclick {id}`, `rclick {id}` (id = `Debug` of `Hit`, e.g. `Tab(Cleanup)`), `key {vk}`, `scan {path}` (no dialog), `go {view: drives|map|cleanup|settings}`, `set {key, value}`, `wheel {dy, x?, y?}`, `shot {file}` (a .bmp of the window, taken where it is drawn), `repaint`.
