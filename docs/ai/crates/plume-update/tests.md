# plume-update: tests

Read this when you run or add tests of this crate.

Run: `cargo test -p plume-update` (PATH set as in AGENTS.md). All tests use local `TcpListener` servers on 127.0.0.1;
nothing reaches the Internet. Some bind fixed ports: 9401 (address only), 9402, 9403, 48610. Tests that talk to
127.0.0.1 take `tests::one_at_a_time()` (a mutex) because WinINet limits connections per server in one process; a new
network test must take it too, or it waits and times out. Tests that set `PLUME_UPDATE_FEED` with `set_var` must
remove it at the end.

| Subject | Tests (file) |
|---|---|
| retry rule, error texts | `retry_decision` (lib.rs) |
| tag from a release page, redirects, 504 on the way | `tag_from_release_page`, `latest_tag_through_redirects` |
| retry after 504, give up after second 5xx, no retry on 404 | `retries_once_after_504`, `gives_up_after_second_5xx`, `no_retry_on_404` |
| silent server, stalled and cut downloads (WinINet 4 s steps) | `silent_server_times_out`, `stalled_download_is_retried`, `cut_download_is_retried` |
| own version, PE resource reading with a decoy, Windows' Notepad has a version | `own_version_comes_from_the_program_itself` |
| app vs `apps.json` (missing/broken = no offer) | `an_app_compares_its_own_version_with_the_release_list` |
| version comparison | `versions` |
| trusted URLs, local feed is this PC only (`InternetCrackUrlW`) | `only_this_repo`, `local_feed_is_this_pc_only` |
| installer of a given version, SHA mismatch, no fake percent | `installer_of_a_given_version` |
| full feed → download → checksum | `feed_download_and_checksum` |
| a tag that is not a version never names a file | `a_tag_that_is_not_a_version_never_names_the_file` |
| POST: URL split, sent once, offline, silent | `post_split_url`, `post_once`, `post_offline_and_silent` |
| `apps.json` parse, unknown keys, hostile files, keys vs start table, address, network | `a_good_file_is_read`, `unknown_keys_and_fields_are_ignored`, `hostile_or_broken_files_are_refused`, `keys_and_programs`, `its_address_is_the_release_of_this_repository`, `fetched_missing_too_large_and_failing` (catalog.rs) |
| an app of a later release in `apps.json` | `an_app_of_a_later_release_keeps_nothing_from_being_read` (catalog.rs) |
| a program put in place, cut at any step, held, running, recovered, only copy never deleted | `place.rs` (the installer runs the same tests) |
| start table unique, commands | `one_value_per_program`, `commands` (startup.rs) |
| lock: one holder, waiter, killed holder, lines, command | `one_holder_at_a_time_and_nothing_left_after`, `a_waiter_gets_the_lock_when_it_is_let_go`, `a_killed_holder_frees_the_lock` (+ ignored child `hold_the_lock_until_killed`), `lines_are_read_back`, `the_command_reuses_fetches_and_reports` (tools.rs) |
| a pinned tool in place of an older one, also while it runs; every failure keeps the older one | `an_older_program_is_replaced_even_while_it_runs`, `a_renewal_that_fails_changes_nothing`; ignored: `the_real_quickjs` (GitHub) (tools.rs) |
| names, addresses, folders, size/time/redirect limits, video download | `versions_are_digits_and_dots`, `only_this_host_and_folder`, `folders_are_versions`, `limits_hold`, `video_names_and_address`, `video_redirects_stay_with_github`, `video_download_limits` (whatsnew.rs) |

Not covered: real GitHub answers (format changes of the API), proxies, `latest_cached` expiry, `open_suite_update`,
`should_check` with a real install folder, `--hub` stopping on stdin close (it calls `process::exit`).
