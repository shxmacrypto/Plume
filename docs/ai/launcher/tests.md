# launcher (installer): tests
Read this when you change the installer and need to know what is tested, how to run it, and what is not covered.

## Unit tests

`launcher/` is its own cargo workspace: `cargo test -p` from the root does not reach it. Its `build.rs` packs real programs, so a test run needs every one of them, as `build.ps1` sets them:

| Variable | Program |
|---|---|
| `PLUME_SUITE_EXE` | `plume-suite.exe` |
| `PLUME_CORE_EXE` | `plume.exe` (Plume Web) |
| `PLUME_LOADER_DLL` | `WebView2Loader.dll` (x64, from the `webview2-com-sys` crate in the cargo registry) |
| `PLUME_<APP>_EXE` | `plume-<app>.exe` for fex, viewer, music, drop, launcher, passwords, media, task, clean, backup, clipboard, pdf, calendar, convert, notepad, cut, create, boost, snap, replay, and mail unless `PLUME_WITH_MAIL=0` |

Windows paths (backslashes). Built programs in the root `target\release` serve. Then `cargo test --manifest-path launcher\Cargo.toml` (no `fast` profile in this workspace). The tests use temp folders and test keys under HKCU only: never run the installer itself against the real profile, only in its sandbox (`apps/suite/tests/test_setup.py`).

The tests start console programs (`cmd`, `ping`, `reg`). `src/main.rs` makes the installer a windowed program **except in tests**: a console program started by a program without a console opens a terminal window of its own on the screen; from a program that has one, it uses that one.

| Test (`src/main.rs` unless said) | Covers |
|---|---|
| `the_apps_are_the_ones_of_the_start_table` | every app's key, name, exe equal a line `s("key", "Name", "exe",` of `crates/plume-update/src/startup.rs`; that table has `ONES.len() + 2` lines (suite + web) |
| `a_removed_app_leaves_no_start_with_windows` | `start_cleanup` on a test key `Software\PlumeSetupUnitTestRun<pid>`: every app's Run value and its StartupApproved mark go; other programs and a same-named value starting another exe stay |
| `crc32_matches_the_standard` | `crc32("123456789")` = `0xCBF43926` |
| `unpacks_each_file_in_any_order_and_only_as_far_as_needed` | `pack` + `Payload`: ratio < 1/3 on samples, decompresses only up to the file asked, any order, case-insensitive, `NotFound` |
| `a_damaged_stream_never_gives_wrong_bytes` | flipped byte, cut stream, wrong CRC: `InvalidData`, never wrong bytes |
| `the_installer_carries_every_program` | `FILES` contiguous, non-empty; the five base files and every `ONES` exe (Mail optional) carried; all decompress; exes start with `MZ`; blob < half |
| `the_listing_gives_each_file_its_size_and_hash_and_spots_damage` | `--list` JSON shape, empty-file hash, `"sha256":null` + `"intact":false` on damage, real table, `VERSION` has 3 parts and is not `1.4.1`, each exe's `version` equals `exever::exe_version` |
| `an_update_can_name_its_apps` | `update_keys` and `writes` rules |
| `repair_rewrites_only_what_it_is_asked_for` | unknown name writes nothing; only named files rewritten; other files untouched; Web brings its DLL |
| `the_sandbox_switch_works_only_in_a_sandbox` | `sandbox_for` ignores `PLUME_SETUP_SANDBOX` when `LOCALAPPDATA` is the real one (case and trailing `\` ignored) |
| `notepads_replacement_is_read_where_windows_keeps_it` | `notepad_replaced` on a test key under HKCU: filters in subkeys, other debuggers, case |
| `plume_notepad_is_removed_only_once_windows_notepad_is_given_back` | `notepad_off` decision table |
| `plume_boost_is_removed_only_once_windows_has_its_settings_back` | `boost_off` decision table; `changes_left` on `undo.json` texts |
| `the_installer_of_the_version_before_is_kept_by_the_one_that_replaces_it` | `keep_before`: older kept with its record; same or newer version: untouched; one version back only |
| `a_program_that_deletes_itself_is_waited_for` | `gone_within` |
| `the_suites_registration_goes_even_without_its_program` | `suite_cleanup` on a test root: shortcuts, Run value and entry named `Plume Suite` go; others stay |
| `a_missing_program_is_written_back_and_one_that_is_there_stays` | `write_back`; `removal_order` with and without `plume-suite.exe` |
| `what_a_silent_installation_answers` | `exit_code` |
| `src/report.rs`: `what_is_told_to_plume_suite` | the text of `last-update.json` |
| `src/desk.rs`: `one_installer_at_a_time`, `the_programs_of_the_folder`, `versions_are_read_and_compared` | the lock, what runs from a folder, versions |
| `place.rs`: `an_update_cut_anywhere_ends_with_a_working_program`, `a_running_program_is_set_aside`, `a_file_held_for_a_moment_is_waited_for`… (also run by plume-update) | writing and recovering a program |
| `put_writes_skips_identical_files_and_replaces_old_ones` | identical file not rewritten (same mtime); old replaced; nothing left aside |
| `a_new_file_that_cannot_be_moved_in_leaves_the_old_one_in_place` | `.new` held without `FILE_SHARE_DELETE`: error, old program still there |
| `a_new_file_that_cannot_be_written_whole_leaves_nothing_behind` | a locked byte range: error, no `.new` left |
| `the_new_file_reaches_the_disk_before_it_takes_the_old_ones_place` | reads the source of `write_file`: `.sync_all()` before the swap, no `fs::write(` |
| `an_undo_switch_is_waited_for_at_most_its_limit` | `run_within` returns -1 after its limit, the code otherwise; `UNDO_LIMIT` = 180 s |
| `notepads_replacement_needs_the_folder_only_when_it_starts_its_program` | `notepad_needs_folder`: 1.9.0 value (person's folder) vs 2.0.0 protected copy, mixed filters, unreadable values; `notepad_debuggers` on a test key |
| `plume_webs_registration_goes_even_without_its_program` | `web_cleanup` on a test root: Plume Web's keys and shortcuts go; another browser, the person's shortcut and the suite's Uninstall entry stay |
| `uninstalling_the_suite_removes_only_plumes_files` | `plumes`, `remove_programs` (foreign files and folders stay, folder removed only when empty, an open file is left), `leftover_command` (no path, no `/s`, only Plume's names) |
| `src/i18n.rs`: `the_language_chosen_for_plume_comes_first`, `otherwise_the_language_of_windows_otherwise_english`, `every_text_has_its_english_and_its_french` | language choice; every language has the same `{holes}` |
| `src/sha256.rs`: `known_answers` | FIPS vectors, padding edges |

Registry tests write under `HKCU\Software\PlumeSetupUnitTest\…` or `Software\PlumeSetupUnitTestRun<pid>` and remove it.

## End to end

`python apps/suite/tests/test_setup.py <PlumeSetup.exe built with test programs>`: a throwaway `LOCALAPPDATA`/`APPDATA` under `target/suite-test`, `PLUME_SETUP_SANDBOX=1` for install steps; the registration step uses `PLUME_SUITE_TEST_KEY`; updates come from a local server that plays GitHub (`PLUME_UPDATE_FEED`). Needs a Plume Suite built with `--features test-hook` inside the installer. Covers first install, kept installer copy, installing the apps, updates, `--uninstall-all --quiet`, the Uninstall entry pointing at the kept installer.

`python apps/suite/tests/test_installer_windows.py <PlumeSetup.exe> <older> <newer> <pictures folder> [language]`: the questions on the screen (open apps, same version and Repair, older version, second installer), pressed by messages, in a sandbox, with pictures.

## Not covered

- `fex_cleanup` and `defaults_cleanup` against real keys.
- Exit code 4 (program still open) and the 20-try loop.
- The delayed `cmd` of `uninstall_all`.
