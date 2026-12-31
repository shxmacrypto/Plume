# fex: interfaces (command line, messages, processes, environment, test hook)

Read this when another program starts or talks to Plume FEx, when you add an environment variable or test-hook command, or need the list of programs and addresses it uses.

## Program

Package `plume-fex`, binary `plume-fex.exe` (`src/main.rs`), Windows GUI subsystem in release. Resources (icon `assets/brand/plume-fex.ico`, version info, manifest) from `build.rs` via `tools/icon_res.rs`. Dependencies: `fex-core`, `plume-ui`, `plume-update`, `serde_json`, `zip` 2 (deflate, aes-crypto), `sevenz-rust2` 0.25, `windows` 0.61. Release profile: `opt-level = 3` for `plume-fex` and `fex-core` (root `Cargo.toml`); `cargo build --profile fast -p plume-fex` for quick builds.

Cargo feature: `test-hook` (also enables `plume-ui/test-hook`). Never in a release build.

## Command line

| Arguments | Effect |
|---|---|
| none | window on This PC |
| `<path>...` (not starting with `--`) | folders open as tabs; a file opens its folder with the file selected; paths go through `parse_given`: taken literally (a folder named `%TEMP%` or `~` is that folder), relative to the current directory, `X:` → `X:\`; they must exist |
| `--make-default`, `--unregister`, `--hotkey` | see [internals-windows-integration.md](internals-windows-integration.md) (case-insensitive, anywhere in the arguments) |

Registered commands call `"<exe>" "%1"` (folders, drives) or `"<exe>" "%V"` (folder background); Win+E calls `"<exe>"`.

## Single window

Mutex and window mark `PlumeFEx-<hash of data folder>`. A second launch sends its absolute paths, one per line, through `plume-ui`'s `send_text` to the marked window and exits. The window receives `Event::Opened(text)`: each line that `parse_given` accepts opens a new active tab once a thread has found it on the disk (`open_given`); if none exists, a This PC tab opens; the window comes to the front unless `PLUME_FEX_NOACTIVATE`.

## Processes started

| Program | When | How |
|---|---|---|
| `%SystemRoot%\System32\tar.exe` | extract, list, compress | hidden; an archive with a non-ASCII path goes on stdin |
| WinRAR `UnRAR.exe`, `Rar.exe` | RAR with password | hidden, password on stdin (non-ASCII on the command line) |
| `%SystemRoot%\System32\OpenSSH\sftp.exe` | SFTP | hidden, pipes; see [internals-sftp.md](internals-sftp.md) |
| `plume-fex.exe` (itself) | as `SSH_ASKPASS` by ssh; `--hotkey` watcher; plain from the watcher on Win+E | |
| `plume-backup.exe --versions "<path>"` | "Previous versions" | beside this exe; its `plans.json` is read (`PLUME_BACKUP_DIR`, else `%LOCALAPPDATA%\Plume\Backup`) |
| `wt.exe`, else `powershell.exe` | "Open in Terminal" | `ShellExecuteW`, working directory = folder |
| any file | Open | `ShellExecuteW("open")` |

## Network

Nothing by itself except: the update check (`plume_update::should_check` / `newer_release`, in `watch_updates`; addresses in the plume-update docs) and SFTP connections the user asks for (through `sftp.exe`). The test hook listens on 127.0.0.1 only in test builds.

## Shell and COM objects used

`IContextMenu`/`2`/`3` (menus and verbs), `IFileOperation` (rename, move, copy, recycle), `IDropTarget` (window registered with `RegisterDragDrop`), `SHDoDragDrop`, `IShellLinkW` (shortcut targets), `SHGetKnownFolderPath`, system image lists (`SHIL_SMALL`, `SHIL_LARGE`, `SHIL_EXTRALARGE`, `SHIL_JUMBO`), WIC (preview), shell thumbnails, `AssocIsDangerous`, clipboard formats `CF_HDROP`, `CF_UNICODETEXT`, "Preferred DropEffect".

## Environment variables

| Variable | Read in | Effect |
|---|---|---|
| `PLUME_FEX_PROFILE` | `Settings::load`, `Classes::user` | data folder instead of `%LOCALAPPDATA%\Plume\FEx`; Plume's `plume.json` ignored; registry integration disabled unless `PLUME_FEX_CLASSES_ROOT` |
| `PLUME_FEX_CLASSES_ROOT` | `Classes::user` | registry base key for the integration (tests) |
| `PLUME_FEX_NOACTIVATE` | `main`, `Event::Opened` | window never takes focus |
| `PLUME_FEX_INDEX_ROOTS` | `search::roots` | `;`-separated folders to index instead of fixed drives; empty = no index |
| `PLUME_FEX_EXTRA_ROOTS` | `search::extra_roots` | folders treated as removable drives |
| `PLUME_FEX_EXTRA_CHECK_MS`, `PLUME_FEX_EXTRA_EVERY_MS` | service | extra drives check (10,000) and full re-read (900,000) intervals |
| `PLUME_FEX_INDEX_IDLE_MS` | service | idle delay before the index leaves memory (90,000) |
| `PLUME_FEX_RECYCLE_ROOT` | `shell::undo::bins` | fake Recycle Bin folder |
| `PLUME_FEX_NO_HOOK` | `hotkey::run` | watcher without keyboard hook |
| `PLUME_FEX_ASKPASS` (`ASKPASS_ENV`) | `main` | run as the ssh question helper on this pipe |
| `PLUME_FEX_SFTP_DIRECT` | `remote::open` (test-hook) | talk to a local SFTP server program |
| `PLUME_FEX_TEST_OPEN` | `shell::open` (test-hook) | a text file: what would open is written there, one path per line, and no program starts |
| `PLUME_FEX_SSH_KNOWN_HOSTS` | `Session::open` (test or test-hook) | separate known-hosts file, no user config |
| `PLUME_FEX_TEST_SLOW` | `test_hook::slow` (test-hook) | a text file of lines `milliseconds\|path`, read at each call: the disk takes that long to answer about this path and what it contains |
| `PLUME_FEX_TEST_PORT` | `test_hook::start` | port of the test hook |
| `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE`, `DISPLAY`, `SSH_ASKPASS_PROMPT` | set for / read from ssh | askpass protocol |
| `LOCALAPPDATA`, `USERPROFILE`, `SystemRoot`, `ProgramFiles`, `ProgramW6432`, `ProgramFiles(x86)` | various | data folder, `~`, tools |

The UI tests also use `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER`, `PLUME_TEST_FILES` (answers of plume-ui file dialogs), `FEX_OUT`, `FEX_PORT_SHIFT` (scripts).

## Test hook (`src/test_hook.rs`, feature `test-hook`)

TCP on `127.0.0.1:<PLUME_FEX_TEST_PORT>`; one JSON object per line, one JSON answer per line; the command name is the `cmd` field. Commands: `state` (the whole window state: tabs, location, rows, selection, sort, columns, views, preview, search options, index state, side bar, panels, undo, toast, sheet, edit, hover, drag, theme, language, layout...), `hits`, `names`, `mouse` (`button`: left, right, middle, back, forward; `type`: move, down, up, dblclick, wheel with `dy`; any other type is a click), `key`, `char`, `edit`, `editkey`, `nav`, `active`, `forget_free` (the free space shown becomes 0 until it is read again), `menu` (pick an entry by its text instead of showing the menu), `drop_at`, `drop_files`, `last_drag`, `menu_last`, `menu_at`, `tile` (the place of a row among icons), `size`, `shot` (the window writes its own picture in `file`, .bmp: works on a desktop nobody sees), `shell_labels`, `close`. Counters of `state`: `generation` (of the tab), `most_reading` (reads of slow folders at the same time, at most), `previews` (files read for the preview), `thumbs_received`; `free` is the free space of the open drive. In test builds menus are not displayed (`shell::menu::test::TEST` records entries and picks one) and drags are only recorded (`dnd::LAST_DRAG`). Python client: `tests/ui/fex.py`.
