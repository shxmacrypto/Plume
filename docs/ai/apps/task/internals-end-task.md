# apps/task: ending a program or a process

Read this when you change End task, its dialog, the reasons a process cannot be ended, or the restart as administrator.

The Explorer that draws the desktop is not ended but restarted: see "The desktop's Explorer" below.

Source: `src/ui/mod.rs` (`open_end`, `confirm_end`, `elevate`, `elevate_for_end`, `Start`, `open_pending_end`), `src/sys.rs` (`can_end`, `verdict`, `end`, `run_as_admin`, `unmark`, `elevated`), `src/model.rs` (`parents_first`), `src/ui/paint.rs` (`paint_modal`).

## Opening the dialog (`open_end`)

From the End task button, Delete key, or the row menu. Selection = a program (all its processes) or one process. For each process a `Target { pid, ppid, create, ok }`; `ok` = Plume Task's own PID → `Why::Own`, else `sys::can_end(process)`: PID ≤ 4 → `System`, otherwise `verdict(Facts)`, the first that fits:
1. Windows calls it critical (`IsProcessCritical`), or it is Windows' `winlogon.exe` or `lsass.exe` (`holds_session`: the session closes, or the PC restarts, when it ends) → `System`.
2. It hosts services and is one of Windows' own programs → `Service`, whatever the rights: Windows restarts the PC when some of these hosts end. `svchost.exe` counts even when the list of services could not be read.
3. `OpenProcess(PROCESS_TERMINATE)` works → Ok (also another program's service, as administrator).
4. It hosts services → `Service`.
5. It runs as administrator and Plume Task does not → `Elevated`.
6. Session 0 and not one of Windows' programs (the helper of another program's service) → `Elevated`, or `Service` when Plume Task is administrator already.
7. Else `System` (Memory Compression, Registry, `smss.exe`...).
"One of Windows' own" (`of_windows`): the file is in the folder of Windows; when Windows does not say where it is, a file of that name is in `System32`, `System32\wbem` or the folder of Windows, or the name is not one of an `.exe`.
The card at the top does not say "End it" about these processes, only "{} uses {} of the processor." (`keeps_windows_running` in `model::summary`).
(test builds: `pretend` overrides per PID.)

## Dialog text (`Modal::End`)

The reason shown is the first `Elevated` (fixable), else the first non-`Gone`, else the first. Texts: Elevated "It runs as administrator. To end it, open Plume Task as administrator."; System "It is part of Windows, which protects it."; Service "It is a Windows service. Services are stopped from Windows' Services app."; Own "Close its window instead."; Gone "It has already closed.".
- None can be ended: "Plume Task can't end {}" + reason; buttons Restart as administrator (only when the reason is `Elevated` and Plume Task is not admin) and Close.
- All can: "End {}?" + "Its {} processes will close. Anything not saved in it will be lost." (or "It will close. ...").
- Some: "End {}?" + "{} of its {} processes will close; the others can't be ended. {}".

## Ending (`confirm_end`)

Only targets with `ok`; ordered by `model::parents_first` (each process before the ones it started, so a parent does not restart a helper; a "parent" must have started no later than the child, because a later one only reused the PID). A thread calls `sys::end(pid, create)` for each:
1. `OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)`. If it fails: `System` when the list still holds that PID with that create time, else `Gone`.
2. The creation time of the process behind that handle (`creation_time`, `GetProcessTimes`) must equal `create`; otherwise `Gone` (another process got the PID). Comparing on the handle means the process checked is the one terminated. A critical process → `System`.
3. `TerminateProcess(h, 1)`, wait up to 1000 ms: `Ended::Gone`, or `Ended::Closing` when it is still there.
Then wakes the sampler and toasts (`end_said`): "Windows refused to end part of {}." when one was refused, or was out of reach already in the dialog; else "Windows is still closing {}."; else "{} was ended.".

## The desktop's Explorer (`src/shell.rs`)

End task on the program or process that owns the desktop (`shell::desktop_pid`, `GetShellWindow`) opens `Modal::Explorer` ("Restart Windows Explorer?"). OK: `restart_explorer(list)` on a thread ends its processes, gives Windows 3 s to bring the desktop back by itself, else starts `explorer.exe`, and waits up to 10 s; the toast says whether the desktop is back. When Plume Task runs as administrator, the new Explorer gets the rights of the old one (a copy of its token), never Plume Task's.
Another Explorer window's process (a separate folder process) is ended like any program.

## Run new task (`src/shell.rs`)

`Modal::Run { admin }`, from the button of the title line or Ctrl+N; the text is `App::run_text`. `parse(line, there)` reads it as Windows' own Run box does: variables expanded, quoted or not, the longest existing path wins when it has spaces, the rest is arguments; a document, a folder or an address opens with its program. The new program starts in the user's folder. Reading the line looks for files, which takes as long as the network does on a server that is off: `run_line` does it on the thread that starts the program, never on the window's. Meanwhile (`App::run_busy`, a number per start) the Run button is off and Enter does nothing; Cancel works, and a late answer closes only the dialog that asked. A failure is said (`NotRun`) and the dialog stays with the text. Refusing the UAC prompt is not a failure.

## Restart as administrator

`elevate(Start)`: removes the window mark (`unmark`, property `PlumeTaskWindow`) so the new instance does not hand itself to this one, then `run_as_admin(hwnd, args)` (`ShellExecuteW` verb `runas`, same exe). Success: save settings, close. Refused: mark again, toast "Windows did not give administrator rights.".
Arguments: from End `--end g:<pid>:<create>` (whole program) or `--end p:<pid>:<create>` (one process; `group` = selection is not a process); from the startup page `--page startup`. Then `--user <SID>`, the account that asks: Windows may give the rights of another account (its password is typed in Windows' question), and the Startup apps page must still show the entries of the person ([internals-startup.md](internals-startup.md)).
The new instance (`Start::parse` in `main`): `--end` → Apps page, `pending_end`; at the first sample with groups, `open_pending_end` selects the program or process (expands it) and opens the End dialog again, or toasts "It has already closed." if no process has that PID and create time. Ending still needs the user's OK.
Test builds: `run_as_admin` never asks Windows; it writes `elevate.txt` in the data folder (`args=`, `old_window_found=`, `answer=`) and answers yes only if `PLUME_TASK_TEST_UAC=yes`.
