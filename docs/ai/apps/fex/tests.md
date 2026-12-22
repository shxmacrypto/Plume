# fex: tests

Read this when you add, run or fix tests of Plume FEx. Tests of the index and query language are in [fex-core tests](../../crates/fex-core/tests.md).

## Unit tests

`cargo test -p fex-core -p plume-fex` (PATH of the repository first, see `AGENTS.md`). Several write in the temp folder (`fex-<tag>-<pid>`) and remove it; none touches the real registry (scratch keys under `Software\PlumeFEx-Test\...`) or the real Recycle Bin (`PLUME_FEX_RECYCLE_ROOT`).

| File | Tests |
|---|---|
| `src/app/model.rs` | `locations`, `addresses` (`parse_address`: env vars, `~`, drives, relative), selection, filter and type-ahead, `resort_keeps_focus_and_selection`, folder-only selection judged by rows, a 30,000-folder selection in one pass, `extensions_and_icons` |
| `src/app/load.rs` | `hidden_rules`, `lists_a_real_folder_sorted` (signature unchanged / changed, `NotFound`) |
| `src/app/search.rs` | `results_become_rows_with_their_folder` (scope, unknown scope, roots never rows), `volumes` |
| `src/app/mod.rs` | `the_folder_you_left_is_named` (`came_from`, local and server) |
| `src/app/actions.rs` | `every_language_in_the_menu` (menu ids ↔ language codes) |
| `src/app/mark.rs` | `the_matched_part_is_found`, `filters_and_exclusions_mark_nothing` |
| `src/app/names.rs` | `numbers_and_replacements`, `text_is_replaced_whatever_the_case`, `items_may_take_each_others_names`, `a_refusal_puts_everything_back_and_nothing_is_overwritten` |
| `src/shell/clip_image.rs` | `a_screenshot_becomes_a_png_file` |
| `src/app/undo.rs` | `only_what_the_paste_made_is_undone` |
| `src/app/transfer.rs` | `move_on_the_same_drive_copy_across` |
| `src/app/remote.rs` | `upload_plan_follows_the_answer`, `downloads_get_free_names` |
| `src/app/preview.rs` | `a_phone_photo_stands_upright`, `a_file_that_is_only_online_is_not_read` |
| `src/shell/backups.rs` | `only_what_a_plan_copies_has_previous_versions` |
| `src/app/format.rs`, `src/app/i18n.rs` | `formats_a_date`, `numbers_and_sizes` |
| `src/shell/ops.rs` | `names` (`valid_name`), `free_names_and_new_folder`, `names_from_elsewhere_and_names_already_taken`, `copy_as_path_text`, `downloads_are_marked_from_the_internet` |
| `src/shell/menu.rs` | `items_of_several_folders_are_never_taken_for_their_namesakes` (CF_HDROP names exactly the given items, same names in both folders; one folder written with another case and a final separator stays one folder), `deleting_items_of_several_folders_removes_exactly_them` (permanent delete, no confirmation in unit tests) |
| `src/app/settings.rs` | `a_settings_file_that_does_not_read_is_kept_aside` |
| `src/shell/mod.rs` | `files_that_run_code_are_asked_about`, `terminal_opens_only_the_folder` (folder names with `;` and quotes never reach `wt.exe` as commands) |
| `src/shell/undo.rs` | `reads_recycle_bin_records` (v1 and v2 `$I` files), `restores_the_latest_copy_from_a_bin` (an older copy never comes back) |
| `src/shell/integration.rs` | `right_click_entry`, `default_explorer_and_back`, `tests_never_get_the_real_registry` |
| `src/shell/sftp.rs` | `addresses`, `listing_lines`, `the_host_key_question_is_recognised`, `questions_travel_through_the_pipe`, `the_pipe_is_ours_alone`, `a_real_session` (needs Git for Windows' `sftp-server.exe` at `C:\PROGRA~1\Git\usr\lib\ssh\sftp-server.exe` and the OpenSSH client; skipped otherwise) |
| `src/shell/archive.rs` | see [internals-archives.md](internals-archives.md) |

## UI scenarios (`apps/fex/tests/ui/`)

Build `cargo build --profile fast -p plume-fex --features test-hook`, then `python apps/fex/tests/ui/run.py` (runs every `test_*.py`, prints PASS/FAIL counts) or one script alone. They drive the real window through the test hook ([interfaces.md](interfaces.md)), never the real mouse or keyboard. Each run uses a throwaway profile (`PLUME_FEX_PROFILE`), index roots limited to fixtures (`PLUME_FEX_INDEX_ROOTS`), a scratch registry key (`PLUME_FEX_CLASSES_ROOT`), and fixtures under `target/fex-ui/` (`FEX_OUT` to move them, `FEX_PORT_SHIFT` to move ports).

| Script | Covers |
|---|---|
| `test_browse.py`, `test_sort.py`, `test_refresh.py`, `test_tabs.py`, `test_instance.py`, `test_show_file.py` | browsing, sorting, live refresh, tabs, single window handoff, opening a file path |
| `test_files.py`, `test_dragdrop.py`, `test_menu_many.py` | clipboard (overwrites it), drop targets, menus on 30,000 folders (kept between runs) |
| `test_undo.py`, `test_undo_menu_delete.py`, `test_delete_mixed.py` | undo; delete of a search selection from two folders with the same names (only the selected files go, Ctrl+Z brings them back, the menu offers Delete); uses the real Recycle Bin and cleans only what it left |
| `test_search.py`, `test_search_filters.py`, `test_content.py`, `test_index.py`, `test_index_idle.py`, `test_extra_drives.py` | search syntax, filter menu, export, content search, index following the disk, sleeping, removable drives |
| `test_sidebar.py`, `test_comfort.py`, `test_preview.py`, `test_thumbs.py` | side bar, categories, comfort features, preview, icon views |
| `test_rename_many.py`, `test_quick_look.py` | rename of a selection and its Undo; quick look, paste of a picture (`PLUME_FEX_TEST_CLIP`: a picture file stands for the clipboard) |
| `test_archives.py`, `test_archive_passwords.py` | archives (RAR only with WinRAR) |
| `test_jobs.py` | progress and Cancel of a compression and an extraction, the question on names already taken, closing during a job, Previous versions |
| `test_windows_integration.py` | registry integration under a scratch key |
| `test_sftp.py`, `test_sftp_drag.py` | SFTP through `sftp.exe -D sftp-server.exe` (skipped without both programs) |
| `test_sftp_server.py` + `fake_ssh.py` | a minimal SSH server in Python on 127.0.0.1: host key question, password prompt, changed key |

Not tests: `bench_disk.py` (indexes real fixed drives into a throwaway profile and times it), `demo_shots.py` (website screenshots), `capture.ps1` (PrintWindow capture of a covered window), `fex.py` (client).

## Not covered

- Real Win+E with the keyboard hook (tests use `PLUME_FEX_NO_HOOK` or none).
- Real registry and the default explorer on a real session.
- The password prompt of a real remote server (comment in the UI README).
- Drag and drop with Windows outside the window (only recorded in test builds).
- Shell dialogs (conflicts, elevation).
