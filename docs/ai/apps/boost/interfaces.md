# apps/boost: command line, other programs, environment, features

Read this when you call `plume-boost.exe` from another program, write a test, or need an environment variable or cargo feature.

## Command line (`src/main.rs`)

| Arguments | Does | Exit code |
|---|---|---|
| (none) | the window; a second launch brings the open window forward (`launch::start(MARK, Some(""))`) | - |
| `--elevated` | the window, started again as administrator by "Restart as administrator"; skips the single-instance check | - |
| `--undo-all` | headless (`undo_all`). Empty log → 0 and the crash guard goes. Entries that need admin, and it is not → runs `plume-boost.exe --undo-all` elevated (UAC, asked once at most; also when a card's driver refuses for want of rights); refused, or that copy failed → what does not need those rights is put back all the same. Snapshot (`Why::UndoAll`, detail "--undo-all"), `Engine::undo_all`, the guard goes when no card is left in the log, `signin_headless` | 0 everything is back (or nothing had been changed); 1 something is still as Boost set it (it stays in `undo.json`: another run, or the window, can still undo it), or the undo list was unreadable (now or earlier, until the window said so), locked, or had entries Boost never writes |
| `--user <SID>` | added by `run_elevated` to `--elevated` and `--undo-all`: the account to work for (see [architecture.md](architecture.md), Administrator rights). Malformed, or that account's profile or registry not reachable → exit 1, nothing changed | 1 on failure |
| `--apply-gpu-profile` | headless, run by the `PlumeBoostGpu` Run value at sign-in: crash guard check, then the chosen profile | 0 applied / nothing to do / guard reverted; 1 a card failed |

The uninstaller calls `--undo-all` (comment in `main.rs`) and may rely on its code: 0 is the only one that means "nothing of Plume Boost is left on this PC".

## Programs Boost starts

| Program | Arguments | Why |
|---|---|---|
| itself with verb `runas` | `--elevated` or `--undo-all` | administrator rights through UAC (`run_elevated`; never in test builds) |
| `%SystemRoot%\System32\powercfg.exe` | `/export <file> <guid>`, `/import <file> <guid>` | snapshots only (no window) |
| `%SystemRoot%\System32\nvidia-smi.exe` | `-i <n> -pl <watts>` | NVIDIA power limit when NVML says not supported |
| `plume-backup.exe` (same folder, or `PLUME_BOOST_BACKUP_EXE`) | `--ensure-plan "Plume Boost settings" --source <dir> --dest <dir> --keep 60`, then `--run-plan "Plume Boost settings"` | copy of the snapshots |
| `PlumeSetup.exe` (same folder, or `PLUME_BOOST_SETUP_EXE`) | `--install backup` | install Plume Backup on request |
| `taskmgr.exe`, `ms-settings:` pages, a source's https address | `Window::open` | buttons and links of "What slows this PC" (not on the fake PC) |
| shell open of a snapshot folder | `Window::open` | "Open" on a snapshot (not on the fake PC) |

## Libraries loaded at run time (System32, full path)

`nvapi64.dll`, `nvml.dll`, `amdadlx64.dll`, `ControlLib.dll` (see [internals-gpu.md](internals-gpu.md)); `d3dcompiler_47.dll` through `D3DCompile`; `ntdll.dll` `NtQueryTimerResolution`.

## Network

None. Settings page text: "Everything stays on this PC: Plume Boost sends nothing online." The test hook binds 127.0.0.1 only.

## Window identity

Main window title "Plume Boost", mark `PlumeBoostWindow`. Monitor window title "Plume Boost monitor", mark `PlumeBoostMonitor`, topmost, not activated.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_BOOST_DIR` | data folder |
| `PLUME_BOOST_FAKE` | use the imaginary PC kept in this folder (settings and log live there too) |
| `PLUME_BOOST_FAKE_ADMIN=1` | the fake PC starts with admin rights |
| `PLUME_BOOST_FAKE_NO_ULTIMATE=1` | the fake PC has no Ultimate template |
| `PLUME_BOOST_FAKE_NO_BATTERY=1` | the fake PC is a desktop |
| `PLUME_BOOST_FAKE_GPU` | fake cards: `nvidia`, `amd`, `arc`, `iris` (default), `none`, comma separated |
| `PLUME_BOOST_STRESS_SECS` | length of the fake stability test |
| `PLUME_BOOST_TEST_PORT` | test socket port (test-hook build); also skips the single-instance check |
| `PLUME_BOOST_NOACTIVATE` | the window opens without taking focus |
| `PLUME_BOOST_BACKUP_EXE`, `PLUME_BOOST_SETUP_EXE`, `PLUME_BOOST_BACKUP_DEST` | Plume Backup, installer, destination of a new plan |
| `PLUME_BACKUP_DIR` | set by Boost for the Plume Backup child in test builds |
| `LOCALAPPDATA`, `SystemRoot` | default folders |

Language and theme also follow Plume Suite's choice through `plume_ui::lang` and `plume_ui::look` (see the plume-ui docs).

## Cargo

Package `plume-boost`, binary `plume-boost`. Feature `test-hook` (= `plume-ui/test-hook`): the test socket, the fake PC always, real writes refused, no UAC. `build.rs` embeds icon, version information and manifest.

## Test socket commands (`src/test_hook.rs`)

One JSON per line on 127.0.0.1:`PLUME_BOOST_TEST_PORT`, one JSON answer per line: `state` (page, test, admin, battery, profile, ticked, to_apply, to_put_back, statuses, log entries, changed, drifted, rates, checking, report, modal, toast, busy, snaps, wake, live (`card_points`, `cpu_points`: length of the curves), limits, modes, plan_has_modes, settings, gpu {..., `guard_looking`}, snapshots, backup_line, attribs_shown...), `ui_lang`, `hits`, `click {id}` (id = `Debug` of `Hit`, e.g. `Tick(3)`), `key {vk}`, `go {page}`, `expand {id}`, `set {key, value}` (any `Settings` field), `scroll {y}`, `repaint`, `knob {key, value}`, `event {what: reset|crash|restart|update|slow|brakes|blind|no_modes}` (`update`: Windows turns the captures on again; `slow`: a screen and memory that could be faster; `brakes`: everything "What slows this PC" can find; `blind`: nothing readable; `no_modes`: a Windows without power modes), `guard`, `shot {file}` (a .bmp of the window as it is drawn, also where no screen shows it). Errors: `bad json`, `unknown command`, `no such target`, `window closed`, `timeout` (30 s).
