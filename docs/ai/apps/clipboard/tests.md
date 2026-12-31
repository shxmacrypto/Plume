# clipboard: tests

Read this when you run or add tests.

## Run

```
cargo test -p plume-clipboard
cargo build --profile fast -p plume-clipboard --features test-hook
```

Unit tests never touch the real clipboard; they write in temp folders `plume-clipboard-test-*-<pid>`.

## Unit tests by file

| File | Tests |
|---|---|
| `src/store.rs` | `files_are_replaced_whole`, `dedupe_moves_to_top`, `limits_keep_pins`, `pins_reorder`, `search_words_and_filters`, `snippets_in_the_panel`, `panel_pins_first`, `unreadable_history_is_kept`, `kept_history_keeps_its_pictures`, `saved_plain_and_sealed`, `secrets_are_masked_and_not_searched`, `secrets_expire_sooner`, `secrets_sealed_on_disk_even_without_encryption`, `reclassify_follows_the_settings`, `large_items_preview_reads_only_their_start`, `search_of_large_items_reads_only_what_it_needs`, `search_finds_words_in_any_case`, `pictures_no_history_refers_to_are_cleaned`, `saver_writes_on_its_own_thread_in_order`, `stable_hash`, `several_as_one`, `hiding_an_old_copy_does_not_delete_it`, `an_old_item_unpinned_is_not_deleted`, `pictures_take_the_form_of_the_setting`, `a_link_with_an_accent_opens`, `a_limit_of_room`, `sites_are_kept_and_sealed`, `old_addresses_are_forgotten` |
| `src/page.rs` | sites of addresses, the HTML Format without its address, HTML as text |
| `src/color.rs` | `colours`, `what_is_no_colour` |
| `src/clip.rs` | `private_writes_carry_every_mark`, `links`, `private_formats`, `dropfiles_round_trip`, `texts`, `registered_formats`, `large_screenshots_are_read`, `the_program_that_started_another` |
| `src/ocr.rs` | `words_of_a_line`, `the_size_it_is_read_at` |
| `src/detect.rs` | `passwords`, `not_passwords`, `ips`, `keys`, `kinds_can_be_turned_off`, `normal_texts_are_left_alone`, `what_copy_buttons_give` |
| `src/settings.rs` | `apps`, `damaged_settings_are_kept_aside`, `locked_settings_are_not_written_over`, `old_files_get_defaults`, `limits_typed`, `absurd_numbers_are_brought_back`, `ignored_sites` |
| `src/image.rs` | `huge_pictures_are_refused_before_decoding`, `png_round_trip_and_thumb`, `dib_round_trip`, `thumb_sizes` |
| `src/hotkey.rs` | `parse_and_label` |
| `src/ui/mod.rs` | `keys_that_cannot_be_the_shortcut` |
| `src/ui/paint.rs` | `what_a_copy_says`, `places_by_day_and_side_by_side`, `days_start_at_midnight` |
| `src/sys.rs` | `a_file_that_is_gone_is_not_shown` |
| `src/crypto.rs` | `round_trip` (real DPAPI) |
| `src/ui/panel.rs` | `placed_on_screen` |
| `src/ui/settings_view.rs` | `every_language_is_offered` |
| `src/i18n.rs` | `holes`, `all_translated` |

## UI scripts

`CLIPBOARD_EXE=<built exe> python apps/clipboard/tests/ui/test_clipboard.py [words of a test's name]` (`CLIPBOARD_PORT` to change the port), on a desktop of its own ([testing](../../global/testing.md)): the menu of Ctrl+E, unpinning, a snippet being written, ends of line, the chosen line of the panel, opening a link that is slow or fails, pictures and the "encrypt" setting, Ctrl+V refused as the shortcut, the start with Windows read again, the right-click menu, a lower limit that asks first, the banner, the days, closing and killing the app, one copy running.

`CLIPBOARD_EXE=<built exe> python apps/clipboard/tests/ui/test_copies.py` reads and writes a real clipboard, that of a window station of its own (never the person's; one run at a time on a PC): what a page's button gives, private windows, late data, a busy clipboard, a program that is gone, .NET, Plume's own writes, ignored sites. `--browser chrome` or `msedge` presses the buttons of a real page (Playwright for Python).

Drive a test-hook build through the socket ([interfaces](interfaces.md)) with `PLUME_CLIPBOARD_DIR` (temp), `PLUME_CLIPBOARD_TEST_PORT`, `PLUME_CLIPBOARD_HOTKEY=none`, `PLUME_CLIPBOARD_LISTEN=0`, `PLUME_CLIPBOARD_FAKE_INPUT`, `PLUME_CLIPBOARD_NOACTIVATE`, `PLUME_CLIPBOARD_RUN_KEY`. `capture` tests the keep/skip decision without the clipboard; `roundtrip` is the only command that touches the real clipboard and restores it exactly.

## Not covered

Real `SendInput` pastes, links and folders really opened, the real global shortcut, caret placement in other apps, DPAPI failure paths in `for_disk`.
