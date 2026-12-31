# apps/drop: tests
Read this when you change Plume Drop and need to know what is tested, how to run it, and what is not covered.

```
cargo test -p plume-drop
node --test apps/drop/tests/phone_page.test.js
cargo build --profile fast -p plume-drop --features test-hook
```

## Unit tests by subject

| File | Tests | Covers |
|---|---|---|
| `hub.rs` | `the_key_is_given_once_and_then_needed`, `first_time_asks_then_remembers`, `only_hello_asks`, `refused_can_ask_again_later`, `disconnect_forgets`, `changes_move_the_revision`, `wrong_codes_lock_an_address`, `device_ids_and_names` | device states, keys, revision, lock, ids |
| `hub_wire_tests.rs` (real HTTP on 127.0.0.1, a rig with its own folder) | `a_replayed_device_id_is_not_enough`, `the_code_and_the_key_never_ride_in_an_address`, `a_device_known_only_by_its_id_must_be_let_in_again`, `idle_connections_do_not_lock_out_the_phone`, `a_head_sent_a_byte_at_a_time_is_cut_off`, `strangers_make_room_for_a_new_connection`, `a_name_with_a_right_to_left_mark_is_cleaned_and_marked_as_from_elsewhere`, `the_ten_thousandth_copy_of_a_name_never_overwrites_the_first`, `an_upload_bigger_than_the_free_space_is_refused_at_once`, `a_folder_arrives_as_one_zip_with_its_paths`, `someone_with_the_code_cannot_fill_the_pc_with_requests`, `a_file_already_named_like_a_transfer_in_progress_is_left_alone`, `every_file_said_offered_is_on_the_phones_list`, `transfers_left_by_a_crash_are_removed_at_start_and_nothing_else`, `a_transfer_in_progress_is_never_removed_even_when_its_file_looks_old`, `a_received_file_reaches_the_disk_before_it_takes_its_name`, `a_file_named_like_a_transfer_is_saved_under_another_name`, `disconnect_cancels_the_key_and_what_it_was_doing`, `disconnect_stops_a_file_that_has_stalled`, `an_upload_cut_half_way_goes_on_from_there`, `a_phone_that_comes_back_does_not_wait_for_its_old_connection`, `what_waits_for_a_phone_is_its_own_and_goes_when_it_is_cancelled_or_forgotten`, `the_pc_says_when_its_folder_cannot_be_opened`, `a_save_cut_half_way_goes_on_from_there`, `the_pc_stays_awake_during_a_transfer`, `two_launches_never_give_the_same_number`, `a_disk_that_does_not_answer_holds_neither_the_window_nor_the_other_phones` (the rig holds `Hub::disk`, a lock of test builds, to play a slow disk), `a_transfer_of_more_than_an_hour_keeps_its_phone_and_its_link`, `closing_the_window_leaves_no_beginning_of_a_file`, `closing_the_window_does_not_lose_a_file_that_has_come`, `only_the_bytes_still_to_come_are_counted_against_the_free_space`, `a_file_cancelled_at_the_last_moment_is_not_kept`, `a_file_cancelled_before_it_begins_is_not_kept`, `a_phone_disconnected_before_its_file_begins_leaves_nothing`, `stopping_an_offer_stops_the_phone_that_is_saving_it`, `a_phone_sees_the_save_of_a_folder_begin_before_its_files_are_read`, `a_file_may_stall_for_longer_than_a_head` (11 s), `a_list_of_phones_that_cannot_be_read_now_is_not_lost` | what a phone and a stranger on the network can do |
| `zip_tests.rs` | see [internals-zip.md](internals-zip.md) | the ZIP read back like an unzipper |
| `util.rs` | `tokens`, `secrets`, `names`, `device_names_beyond_digits_are_reserved_too`, `a_name_from_a_phone_is_always_a_file_of_the_folder`, `claimed_names`, `sizes`, `links`, `decoding`, `only_two_hex_digits_make_an_escape`, `types` | code, comparison, safe names, URL decoding, MIME |
| `http.rs` | `request`, `not_http`, `body`, `ranges`, `no_header_injection` | parser limits, header CR/LF |
| `net.rs` | `ranking`, `a_vpn_does_not_take_the_place_of_the_wifi`, `finds_something_or_nothing` | LAN address choice |
| `settings.rs` | `defaults_fill_missing_fields`, `a_saved_file_reaches_the_disk_before_it_takes_its_place`, `history_round_trip`, `a_file_that_cannot_be_read_now_is_not_replaced`, `a_damaged_file_is_moved_aside_and_a_first_start_is_as_before` | `write_json` flushes before the rename; what `load_json` does with a file held or damaged |
| `today.rs` | `last_file_only` | Today line never shows texts |
| `ui/mod.rs` | `every_language_is_offered`, `a_row_offers_what_fits_it`, `args`, `a_file_that_is_gone_is_not_asked_of_explorer` | language list, actions of a row, second-launch parsing, what "Show in folder" shows |
| `thumb.rs` | `which_files_have_a_picture`, `a_photo_without_transparency_is_opaque`, `only_the_pictures_drawn_lately_stay_in_memory`, `a_line_taken_off_the_history_takes_its_picture_with_it`, `a_picture_is_no_bigger_than_needed` | pictures of received files |
| `ui/paint.rs` | `a_received_program_is_not_opened_by_the_main_button`, `the_card_says_copied_only_when_it_is` | the buttons and words of the card |
| `i18n.rs` | `holes`, `french_texts` | |

## Phone page (Node)

`tests/phone_page.test.js` runs `src/web/app.js` in `node:vm` with stand-ins: every language complete and translated, language picking from regional tags, the waiting gate in each language, the busy answer, cancelling and trying again, going on after a cut, the list of offers ([internals-phone-page.md](internals-phone-page.md)).

## End to end

`python apps/drop/tests/e2e.py <plume-drop.exe> [--port N] [--shots <folder>] [--lang fr] [--theme light]` (a `--features test-hook` build): the script is the phone; it is let in, cut in the middle of a file, told where it stopped, goes on; a part of a file of the PC; a question that comes while a text is being written; pictures gone with Clear; a folder that cannot be opened; the window closed in the middle of a file. On 127.0.0.1 only.

The README lists an end-to-end script that drives a test build through its socket while playing the phone over HTTP (CSP, codes, devices, long polling, uploads of 300 MB with steady memory, folders checked with Python's zipfile and .NET…). Not established: that script is not in the repository (no such file under `apps/drop`). Variables for it: `PLUME_DROP_DIR`, `PLUME_DROP_TEST_PORT`, `PLUME_DROP_BIND=127.0.0.1` (no firewall question), `PLUME_DROP_PORT`, `PLUME_DROP_TOKEN`, `PLUME_DROP_NOACTIVATE`, `PLUME_TEST_FILES`.

## Not covered by unit tests

- The window (painting, the ask overlay, Ctrl+V, drag and drop) outside the socket.
- `net::lan_ip` on real adapters beyond "does not crash".
- Firewall prompt behaviour.
- Clipboard and browser opening of received text and links.
