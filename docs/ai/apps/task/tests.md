# apps/task: tests

Read this when you run or write tests for Plume Task.

## Unit tests

`cargo test -p plume-task`.

| File | Tests |
|---|---|
| `src/model.rs` | `cpu_math`, `grouping_by_executable`, `sorting`, `battery_levels`, `summary_names_the_culprit`, `formatting`, `uptime_in_every_language`, `numbers_in_every_language`, `parents_are_ended_first`, `the_busiest_disk_counts`, `services_and_stuck_programs`, `network_counts_only_what_moved` |
| `src/sampler.rs` | `how_long_until_the_next_reading`, `a_reading_says_what_it_knows` (reads this PC) |
| `src/startup.rs` | `commands`, `commands_with_letters_that_change_size_in_lower_case`, `approved_bytes`, `test_key_round_trip`, `the_account_that_asked`, `a_long_run_value_hides_nothing` (the round trip and this one create their own key `HKCU\Software\PlumeTaskUnitTest<pid>` and delete it with `RegDeleteTreeW`) |
| `src/sys.rs` | `reads_this_process`, `why_a_process_is_out_of_reach`, `what_windows_needs_is_never_ended`, `what_belongs_to_windows`, `account_numbers_are_strict`, `ends_only_the_process_it_was_given` (starts its own `cmd.exe /c pause` and ends only it) |
| `src/shell.rs` | `a_line_as_windows_reads_it`, `the_desktop_comes_back` (stand-ins, nothing is ended) |
| `src/services.rs` | `some_services_run` (reads the real list) |
| `src/pdh.rs` | `engines` (instance name parsing, GPU split) |
| `src/ui/mod.rs` | `launch_arguments` (`Start::parse` / `args`), `what_is_not_read_is_not_drawn`, `what_is_said_after_end_task` |
| `src/ui/perf.rs` | `digits`, `digits_in_every_language` |
| `src/ui/settings_view.rs`, `src/settings.rs`, `src/i18n.rs` | languages offered, partial settings, `holes` |

## Driving the window

`cargo build --profile fast -p plume-task --features test-hook`; run with `PLUME_TASK_TEST_PORT`, `PLUME_TASK_DIR=<temp>`, `PLUME_TASK_NOACTIVATE=1`, `PLUME_TASK_STARTUP_KEY=<test key>`, `PLUME_TASK_STARTUP_DIR=<temp>`, optionally `PLUME_TASK_TEST_UAC=yes`. Commands in [interfaces.md](interfaces.md). Tests end only a dummy process they started, chosen with `select_pid`; `pretend_blocked` and `pretend_refuse` exercise refusals without asking Windows, `pretend_slow` a network path that does not answer. `python apps/task/tests/e2e.py <exe> [pictures folder]` does it: a window of its own that stops answering, End task on it, Run new task, the restart of Explorer (written down only), services, disks, graphs; closed and opened again on Startup apps, paused, minimized, for another account; three languages, light and dark. On a desktop without an Explorer (an invisible one), the steps about it are left out.

## Not covered

Real scheduled tasks and HKLM startup entries (test mode skips them), the real UAC prompt, the restart of the real Explorer, ending a real elevated or protected process, GPU counters on machines without them.
