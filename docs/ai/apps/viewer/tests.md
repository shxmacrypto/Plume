# viewer: tests

Read this when you run or add tests of the PC app or the relay.

## Rust unit tests

```
cargo test -p plume-viewer
```

58 tests (one, `read_this_pc`, only prints the firewall state):

| File | Tests |
|---|---|
| `src/gate.rs` | `code_needs_a_yes`, `unfinished_hellos_do_not_shut_the_owner_out`, `a_viewer_being_asked_about_stays`, `password_goes_through`, `wrong_codes_lock_out_their_address_only`, `without_addresses_from_the_relay_one_count_for_all_as_before`, `a_password_that_looks_like_a_code_works`, `password_mode_without_password_is_wrong`, `deny_and_answer_signature`, `a_viewer_cannot_tell_whether_a_password_exists`, `proof_before_the_relays_turn_servers`, `many_wrong_tries_make_the_password_ask`, `a_wrong_clock_does_not_keep_the_guard`, `the_device_that_was_cut_comes_back`, `a_return_that_does_not_link_ends_with_its_time`, `another_password_asks_for_it_again` |
| `src/crypto.rs` | `same_as_webcrypto`, `ids_and_codes`, `dpapi_round_trip` |
| `src/capture.rs` | `tiles_that_changed`, `jpeg_tile`, `screens_main_first_then_left_to_right`, `capture_follows_the_chosen_screen` (captures the real screens), `a_turned_screen_is_turned_back`, `an_unplugged_screen_gives_its_place_to_the_main_one`, `half_size` |
| `src/rtc.rs` | `every_browser_offer_is_accepted`, `a_packet_too_long_changes_nothing`, `a_text_goes_in_pieces`, `stun_servers_are_read_from_the_relays_list`, `the_relays_stun_server_is_asked_first_then_ours`, `public_address_from_a_given_stun_server` (fake STUN on 127.0.0.1 ports 48920-48922) |
| `src/files.rs` | `names_are_made_safe`, `files_are_saved_whole_beside_what_is_there`, `a_stopped_transfer_leaves_nothing_half_written`, `what_cannot_be_taken_is_refused`, `files_of_this_pc_leave_whole` (a folder of their own in the temp folder) |
| `src/firewall.rs` | `read_this_pc`, `paths_compare_like_windows` |
| `src/input.rs` | `places`, `the_same_layout_on_both_sides_goes_by_place`, `another_layout_types_the_character`, `shortcuts_follow_the_letter`, `the_number_pad_follows_the_viewers_num_lock`, `keys_are_released_as_they_were_pressed`, `the_main_button_is_the_one_windows_says`, `this_pcs_layout` (nothing is sent to Windows) |
| `src/relay.rs` | `a_403_from_something_in_between_keeps_the_id`, `the_relays_own_403_asks_for_a_new_id`, `a_silent_network_is_given_up_and_tried_again` (small servers on 127.0.0.1) |
| `src/net.rs` | `with_a_vpn_the_wifi_is_offered_too`, `this_pc_has_an_address` |
| `src/store.rs` | `a_session_is_read_back_and_a_damaged_one_is_left_out`, `a_file_that_cannot_be_read_is_not_a_first_start` |
| `src/ui.rs` | `only_a_gone_viewer_gives_its_place`, `a_session_says_how_long_it_lasts`, `a_text_is_pasted_in_the_window_it_is_for`, `yesterday_evening_is_yesterday` |

## Relay and page tests (`apps/viewer/relay`)

```
npm run dev                       # wrangler dev on 127.0.0.1:8787
node test/relay.test.mjs          # against the local relay
node test/choose.test.mjs         # code or password, address counting (Node only)
node test/words.test.mjs          # the page's languages
node test/keys.test.mjs           # what each keyboard sends
node test/page.test.mjs           # the page in a stand-in browser: joining, touches, cuts, the limit of each step (a clock the test moves)
node test/ice.test.mjs            # TURN credentials from a fake service
node test/docs.test.mjs           # relay README limits equal the code
node test/turn.test.mjs <relay>   # a relay started with a fake TURN service
```

## End to end

```
set WRANGLER_JS=<another copy>\apps\viewer\relay\node_modules\wrangler\bin\wrangler.js   # when this copy has no node_modules
node test/e2e.mjs <plume-viewer.exe> [pictures folder]
node test/dev.mjs <port> [NAME:value…] -- <program and its arguments>    # a relay for one program (with these variables), stopped at its end
```

`e2e.mjs` starts a relay (`wrangler dev`, 127.0.0.1 only), a test-hook build of the app with its own folder, and a headless Chrome of a phone's size (ports 48900 to 48903), and closes them. It covers: QR link, question, Allow, picture; taps, drag, scroll, right click; a drag the phone interrupts; the mouse's Back button; the phone's keyboard and the key bar; AZERTY and QWERTZ keys; keys released when the page loses focus; the clipboard both ways, refused, private; a paste that is asked about goes back to the window it is for, or nowhere; files both ways (asked, saved whole beside the ones there, allowed for the session, cancelled, declined, the mouse during a transfer); landscape; a cut and the return without a new code; the relay gone and back; Disconnect; wrong code; refusal; PC off; the ID kept after a restart. The app uses `PLUME_VIEWER_FAKE_INPUT`: no key or click reaches the PC. On an invisible desktop everything passes but "a picture of the screen comes" (Windows gives no picture there; the script then gives the page a size by hand, for the positions).

## Not covered

Real phones on mobile networks, a deployed relay with a real TURN key, elevated target windows, the UAC prompt of the firewall fix, multi-adapter DXGI setups.
