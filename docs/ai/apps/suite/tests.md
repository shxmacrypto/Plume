# suite: tests

Read this when you run or add tests of Plume Suite.

## Unit tests

`cargo test -p plume-suite` (PATH as in AGENTS.md). They write only in the temp folder and under test registry keys
(`Software\PlumeSuiteUnitTestApproved<pid>`), never Windows' own keys.

| Subject | Tests |
|---|---|
| tidy of `.old` and updates, table layout, keys, `SHOWN` permutation, restart command | `apps.rs`: `what_updates_leave_behind_goes`, `layout`, `starting_again_runs_the_program_itself`; the work a closed window waits for: `the_end_waits_for_the_work_under_way`; `--behind` added when the window was not in front |
| shared settings file: kept values, held file never emptied, damaged file kept aside | `pages/mod.rs`: `one_value_changes_and_the_others_stay`, `a_file_held_elsewhere_is_never_emptied`, `a_damaged_file_is_kept_aside` |
| groups then `RETIRED` hold every app in the order of `SHOWN`, what a search finds, tiles side by side | `list.rs` |
| the apps' own command never opens the hub | `main.rs` |
| broken reason translated | `i18n.rs`: `broken_reason_follows_the_language` |
| update only to the offered version, never down; previous kept only on success | `ui.rs`: `an_update_only_goes_to_the_version_offered_and_never_down`, `the_installer_of_the_version_before_is_kept_only_once_the_update_worked` |
| state file, "Later" until tomorrow, unseen, clock | `state.rs` |
| metered costs, the question asked on another thread, a wait told to stop, full screen, Run key truth, StartupApproved marks | `startup.rs`: `costs`, `the_cost_of_the_connection_can_be_asked_on_another_thread`, `a_wait_told_to_stop_shows_nothing`, `whole_screen`, `the_run_key_is_the_truth`, `windows_off_mark_counts`, `test_key_is_never_windows_own` |
| offers, update line, kept listing | `versions.rs` |
| tools: versions knowing the command, which apps, exit codes, card lines | `tools.rs` |
| stale: name rule, install folder only, never forced, a login being filled left alone, a program that answers no, background args, words, groups | `stale.rs` |
| manifest parsing, published `docs/whatsnew` manifests and pictures (16:9), hostile manifests, missed versions, pictures, MP4 frame, video keeping | `news.rs` (`published_sample` reads `docs/whatsnew/*`) |
| feather: when it shows, timeline, smoothness, halo, blur area, placement | `splash.rs`; blur layers `splash_blur.rs` |
| welcome: first launch rules | `welcome.rs` |
| Appearance places and file | `pages/look_core.rs` |
| Startup table, Plume Task's values, key parsing, settings formats of Launcher/Clipboard/Passwords/Replay/Snap, conflicts; Replay's first key is nobody else's; the lists of Passwords and Notepad are those of their code, and the key used instead of one that writes a letter | `pages/autostart_core.rs` |
| Repair: listing, PE versions and whole programs, classify, folder compare, previous installer, go back (also with one app left), an app whose shortcut alone is left | `pages/repair_core.rs` |
| Move: patterns, safe paths, save/open/restore/undo, hostile packs, passwords, manifest cap on saving, an app opened during a restore, a restore cut after each of its moves, one name that is a file here and a folder there, what stays on this PC, caches left out, the phones linked to Plume Music on this PC (`the_phones_linked_to_plume_music_stay_with_their_pc`), dates of files, what a cut unpacking left, a kept copy deleted in part | `pages/moving_core.rs` (`a_restore_cut_anywhere_can_be_undone`, `a_save_too_large_to_open_again_is_refused`, `an_app_opened_during_the_unpacking_stops_the_restore_before_anything_moves`, `what_a_cut_unpacking_left_goes`, …) |
| The end of the program: long work stopped and waited for | `apps.rs` (`long_work_is_stopped_at_the_end_and_waited_for`) |
| Today: judging lines, order, args | `pages/today_core.rs`, `pages/today.rs` |
| Report: scrub, body, relay address rules | `report.rs` |
| Result of an update; a cut one; a second try | `outcome.rs` |
| Automatic updates: which version, when one is given up; weekly copy: none after a restore that was cut, secrets go, keyboard shortcuts stay, making and putting back, what describes this PC stays | `auto_update.rs`, `weekly.rs` |
| A choices file that cannot be read is never written over | `state.rs` |

## End-to-end (Python, Windows)

Build first: `cargo build --profile fast -p plume-suite --features test-hook`.

- `python apps/suite/tests/test_video.py <plume-suite.exe> [seeks] [pictures]`: the what's new video, paused: each time asked
  for shows its own picture, and a drag of the seek bar that stops the one of where it stopped. Its video is made by FFmpeg (on the PATH), each second of its own grey. It puts
  itself on the small cores, the window on a single one shared with busy programs: the defect it looks for needs a slow processor. Ports 47870, 47871.
- `python apps/suite/tests/test_news.py <plume-suite.exe> [section]`: the what's new screen, start-up entry and Broken
  pill. A local server plays GitHub and raw.githubusercontent.com (`PLUME_UPDATE_FEED`), throwaway LOCALAPPDATA, Run
  entry under `HKCU\Software\PlumeSuiteTest`; windows open without activation, pictures by PrintWindow into
  `target/shots-1.3-suite`. Ports 47866 (hook), 47867 (feed). Sections: `list`, `screen`, `motion`, `answers`,
  `fallback`, `hostile`, `startup`, `update`, `after`, `missed`, `entry`, `cost`.
- `python apps/suite/tests/test_apps_page.py <plume-suite.exe>`: the Apps page: installs that wait for each other,
  "Install all", a failure, the app menu (dots, right click), the search, the closed section of the apps without updates, the window closed during a
  removal (not waited for) and during an installation (waited for). Builds its stand-in installer
  (`tests/fake_setup.rs`) with `rustc`; its "programs" are text files. Port 47868. A stand-in for an app must never be a
  copy of the hub (which refuses `--install-tools`, the command it gives to its apps, for that reason).
- `python apps/suite/tests/test_setup.py <PlumeSetup.exe built with test programs>`: installer and hub in a sandbox
  (own LOCALAPPDATA/APPDATA, `PLUME_SETUP_SANDBOX` for install steps, `PLUME_SUITE_TEST_KEY` for registration),
  steps (its `NEW` and `COUNT` name and count the apps): fresh install, apps one by one, update, removal, the window driving the installer, registration, an update
  from a local "GitHub", uninstall. Ports 47862, 47863. Output in `target/suite-test`.

- `python apps/suite/tests/test_update_chain.py <published 1.9.0 PlumeSetup.exe> <PlumeSetup.exe> <newer one> [pictures]`:
  the published 1.9.0 updates itself (its feed's apps.json names an app nobody knows), one app held by another program,
  "Try again"; 14 updates stopped at different moments; an update that was cut and "Finish"; automatic updates (an app
  open, a wrong SHA-256, asked for, not asked for) and the weekly copy. Ports 9427, 9428.
- `python apps/suite/tests/test_installer_windows.py <PlumeSetup.exe> <older> <newer> <pictures> [language]`: the
  installer's questions ([launcher tests](../../launcher/tests.md)).

Not established: the script `report.rs` names for the real report test (t_hub_report_real) was not found in the
repository.

## Not covered

Real GitHub, real metered networks, the blur on real Windows 10 vs 11 (only failure paths are unit-tested), Media
Foundation on N editions, the real Run key, killing real stale apps (needs `PLUME_SUITE_STALE` sandbox), multi-monitor
feather placement.
