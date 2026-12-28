# Plume FEx UI tests

These scenarios drive the real Plume FEx window and check what it does: browsing, selection, sorting, live
refresh, renaming, the Explorer context menu, copy and paste, drag and drop targets, archives (with and without
a password), instant search and its whole syntax, the filter button and the export, the index following the
disk and leaving memory when idle, folders that are slow to answer, folder sizes, column widths, the maximise button as Windows sees it, the
Windows integration, servers over SFTP, and the single-window handoff. One `test_*.py` script per scenario; `run.py` runs them all.

They never use the real mouse or keyboard. A test build of Plume FEx (Cargo feature `test-hook`) listens on
`127.0.0.1` when `PLUME_FEX_TEST_PORT` is set, and the scripts send it events and read back its state. In that
build:

- the window opens without taking focus (`PLUME_FEX_NOACTIVATE`);
- menus are not displayed: their entries are recorded and one is "picked";
- a drag is recorded, never performed;
- Windows' file dialogs do not open: they answer from `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER` and
  `PLUME_TEST_FILES`;
- settings and the search index live in a throwaway folder (`PLUME_FEX_PROFILE`), and the index covers only the
  test folders (`PLUME_FEX_INDEX_ROOTS`);
- the registry is not touched: the Windows integration writes under a scratch key (`PLUME_FEX_CLASSES_ROOT`);
- for SFTP, the window talks to a real SFTP server program run on this PC (`PLUME_FEX_SFTP_DIRECT`), through
  Windows' own `sftp.exe`, without network or password.

The `test-hook` feature is never part of a release build.

## Run

```bash
cargo build --profile fast -p plume-fex --features test-hook
```

```bash
python apps/fex/tests/ui/run.py
```

Each scenario can also be run alone, for example `python apps/fex/tests/ui/test_search.py`. Fixtures, profiles
and screenshots go to `target/fex-ui/`.

`bench_disk.py` is not a test: it indexes the real fixed drives into a throwaway profile and prints timings
(first index, restart from the saved index, a few searches).

## Notes

- `test_files.py` copies a file with Ctrl+C / Ctrl+V and "Copy as path": it overwrites the clipboard.
- `test_menu_many.py` makes a folder of 30,000 folders (kept for the next run) and copies them all: it overwrites
  the clipboard too.
- `test_sftp_drag.py` drags items of a server onto folders of this PC; it needs the same two programs as
  `test_sftp.py`.
- `test_undo.py` and `test_undo_menu_delete.py` send test files to the real Recycle Bin, bring them back, and at
  the end remove from it only what they left there.
- `FEX_OUT` puts fixtures and profiles somewhere else (write it with backslashes), and `FEX_PORT_SHIFT` moves
  every test port, when several runs share one PC.
- `test_sftp_care.py` opens files of a server without starting any program (`PLUME_FEX_TEST_OPEN`: their paths are
  written in a file). It uses the server of `test_sftp.py`, then a small one in memory (`fake_sftp.py`) whose names this
  PC cannot hold.
- `test_sftp_server.py` connects through Windows' `sftp.exe` over TCP to a small SSH server of the tests
  (`fake_ssh.py`, standard library only, on 127.0.0.1): the server key question, the password prompt, a
  changed key. It needs the same two programs as `test_sftp.py`.
- `test_sftp.py` needs Windows' OpenSSH client and the `sftp-server.exe` of Git for Windows; without them it
  is skipped. It cannot check the password prompt of a real server.
- `test_slow_folders.py` and `test_preview.py` make some folders slow to answer: the test build waits as long as a small
  text file says (`PLUME_FEX_TEST_SLOW`: lines of `milliseconds|path`, read at each call).
- `test_archive_passwords.py` checks RAR only when WinRAR is installed.
- Needs Python 3.8 or later and Windows 10 or 11.
