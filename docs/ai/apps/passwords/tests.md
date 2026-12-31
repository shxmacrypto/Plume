# passwords: tests

Read this when you run or add tests.

## Run

```
cargo test -p plume-passwords
PLUME_PASSWORDS_CLIPBOARD_TEST=1 cargo test -p plume-passwords clip::     # touches the real clipboard, restores it
cargo build --profile fast -p plume-passwords --features test-hook        # build a scriptable window
```

Unit tests use `vault::KDF = (1024, 1, 1)` and temp folders named `plume-passwords-test-<pid>-<name>`.

## Unit tests by subject

| File | Tests | Proves |
|---|---|---|
| `src/vault.rs` | `round_trip_and_wrong_password` | nothing readable on disk, wrong password, `check`, data-key unlock, change of password invalidates old password and old key |
| | `tampering_is_refused` | flipped parameter byte, flipped data byte, cut file; "hello" file is `Corrupt` |
| | `hostile_kdf_settings_are_refused`, `hostile_backup_is_refused_at_once` | `kdf_allowed` bounds; refusal under 1 s |
| | `backup_from_a_newer_version` | unknown kinds counted in backups; vault refused with `Newer`; wrong password and bad item still reported |
| | `write_newer_backup` (ignored) | writes a fixture to `PLUME_PW_NEWER_OUT` for UI scripts |
| | `creating_never_replaces_a_vault`, `new_key_made_apart` | `create_new` refuses an existing file; the new key is made apart |
| | `a_failed_change_of_master_password_changes_nothing`, `what_could_not_be_saved_is_not_lost`, `damaged_is_not_wrong` | a disk that refuses: the old password stays, unsaved changes survive a lock and a restart |
| | `going_back_to_a_copy`, `bin_and_earlier_passwords` | automatic copies, also after a change of password; bin, 30 days, history |
| | `set_aside_and_read_again` | what a lock sets aside opens with the same vault only |
| | `a_file_put_there_by_something_else_is_kept`, `a_kept_file_is_kept_once`, `a_file_deleted_while_open_is_written_again` | a file changed while the vault is open is never lost, nor copied again at each try of a save that fails; one deleted comes back at the lock |
| | `a_write_that_fails_leaves_nothing_behind` | the file stays as it was, no `.tmp` beside it |
| | `merge_keeps_newer`, `writing_leaves_other_files_alone`, `no_secret_left_in_freed_memory`, `random_below_is_in_range` | |
| `src/copies.rs` | `one_a_day_and_the_last_ten`, `only_our_names`, `what_was_cut_is_swept` | when a copy is made, which are kept, a damaged vault put aside |
| `src/alloc.rs` | `the_check_sees_a_marker_and_giving_back_wipes_it` | the leak check works |
| `src/totp.rs` | `rfc6238_vectors`, `base32_and_uri`, `any_text_is_refused_or_read_never_a_crash` | RFC vectors, parsing, no panic on multibyte text |
| `src/csv.rs` | `chrome_edge_plume`, `firefox`, `bitwarden`, `bitwarden_fields_and_note_only_logins_are_kept`, `bitwarden_several_addresses`, `no_password_left_in_freed_memory`, `not_a_password_file`, `nothing_of_the_file_is_lost_as_already_there`, `other_password_managers`, `keepass_quotes_and_backslashes`, `a_text_that_ends_inside_quotes_is_refused`, `the_text_of_a_file`, `a_2fa_key_without_code_goes_to_the_notes`, `a_card_is_found_again`, `a_file_saved_again_by_a_spreadsheet`, `what_is_written_is_read_back` | import and export rules |
| `src/field.rs` | `a_secret_is_copied_by_the_app_only`, `a_closed_field_keeps_nothing` | real native fields, never shown; the clipboard is not touched |
| `src/generator.rs` | `word_list`, `passwords_follow_the_options`, `passphrases`, `strength_meter` | |
| `src/autotype.rs` | `matching_and_describing`, `focus_lost_between_steps_stops_typing`, `a_title_alone_never_types_by_itself`, `nothing_chosen_when_nothing_fits`, `a_login_that_does_not_fit_is_not_chosen`, `rights_of_a_program` | |
| `src/settings.rs` | `damaged_settings_are_kept_aside`, `a_shortcut_that_writes_a_letter_is_not_taken` | an unreadable file is moved aside, never written over; AltGr |
| `src/qr.rs` | `reads_a_qr_code_from_a_picture_file` | QR rendered with `qrcode`, saved as BMP, read through WIC |
| `src/hello.rs` | `dpapi_round_trip` | DPAPI seal, tamper, enable/key/disable (real DPAPI, no Hello prompt) |
| `src/clip.rs` | `a_refused_copy_says_so`; `copy_marks_and_clears` | opt-in, see above |
| `src/i18n.rs` | `holes`, `every_text_has_its_french` | |
| `src/ui/views.rs` | `every_language_is_offered` | |
| `src/ui/paint.rs` | `the_time_bar_glides`, `without_animations_it_goes_down_once_a_second` | steps under a pixel at every scale, 16 to 30 images a second, the fade to orange |

## UI scripts

The test socket ([interfaces](interfaces.md)) drives a test-hook build. Typical environment: `PLUME_PASSWORDS_DIR` (temp), `PLUME_PASSWORDS_TEST_PORT`, `PLUME_PASSWORDS_NOACTIVATE`, `PLUME_PASSWORDS_FAKE_INPUT`, `PLUME_PASSWORDS_FAKE_CLIPBOARD`, `PLUME_PASSWORDS_FAKE_HELLO`, `PLUME_PASSWORDS_RUN_KEY`, plus plume-ui's `PLUME_TEST_FILES`/`PLUME_TEST_SAVE` for the file dialogs. The script of the app: `apps/passwords/tests/ui/run.py [program] [folder for pictures] [parts]` (parts: `the_vault`, `the_form`, `moving`, `typing`, `the_bar`); start it on another desktop ([testing](../../global/testing.md)).

## Not covered

Real Windows Hello prompts, real `SendInput` into another app, the global shortcut (never registered in test runs), the tray menu, session-lock notices, elevated target windows.
