# mail-core: tests

Read this when you add or run tests of the mail engine, or need to know what is not covered.

## Run

```powershell
cargo test -p mail-core                    # all unit tests
cargo test -p mail-core -- --ignored       # also the real DNS test
$env:PLUME_FUZZ = "20"; cargo test -p mail-core hostile   # longer fuzzing before a release
```

- `PLUME_FUZZ`: multiplies the time budget of every fuzz loop (`fuzz::run`); default 1.
- `PLUME_FUZZ_SEED`: start from this seed (1-based) to replay a failure; a run that takes more than 5 s for one seed fails with its seed number.
- `src/fuzz.rs` (`cfg(test)` only): `Rng` (xorshift, reproducible), `Rng::mangle` (byte flips, truncations, duplications, deletions, random noise, and 24 traps such as `{99999999999999999999}`, unbalanced parentheses, encoded CRLF, bidi chars).

No network: IMAP and SMTP tests talk to scripted servers on `127.0.0.1` with `Security::Plain` (allowed only in tests). `imap::tests::stage(greeting, script)` checks that each received command contains the expected text and answers its line (`{tag}` replaced); `imap::tests::stages` plays several connections one after the other; `smtp::tests::stage(auth_line)` accepts everything except `RCPT TO:<nobody@...>` and returns what it received.

One test (`windows_keeps_a_password`) writes, reads and deletes a uniquely named entry `Plume Mail/test-<pid>` in the **real** Credential Manager: long secrets, the 1.9.0 layout, and writes that fail half way. All other store tests use a temp folder and the file vault.

## Tests by subject

| Subject | Tests (file) |
|---|---|
| Providers and domains | `providers_of_addresses`, `providers_of_servers` (`src/providers.rs`) |
| Autoconfig parsing, refusing plain, IPs, this PC, bad ports, injected names | `a_published_configuration`, `random_documents_never_break_it` (`src/discover.rs`); `the_dns_of_windows_answers` is `#[ignore]` (real DNS) |
| TLS error naming, base64, Security parsing | `refused_certificates_are_named`, `base64_text` (`src/net.rs`) |
| Trouble mapping | `network_failures_are_sorted` (`src/trouble.rs`) |
| IMAP session: login, LIST roles and UTF-7, SELECT, FETCH, STORE, MOVE, EXPUNGE, APPEND | `a_whole_session`, `each_role_leads_to_one_folder`, `names_and_sets` |
| Drafts (APPENDUID), search with CHARSET fallback, IDLE | `drafts_search_and_waiting_for_news` |
| Without UIDPLUS: other `\Deleted` messages kept; draft found by Message-ID | `others_deleted_messages_stay_without_uidplus`, `a_draft_without_appenduid_is_found_again` (`src/engine.rs`) |
| STARTTLS stripping and injection, PREAUTH refused | `encryption_cannot_be_turned_off` (IMAP and SMTP) |
| No password to Microsoft 365, LOGINDISABLED, busy versus refused | `passwords_are_not_given_where_they_are_not_wanted` |
| Hostile IMAP answers | `random_and_mangled_answers`, `huge_and_nested_answers`, `names_never_break` |
| SMTP send, AUTH LOGIN, refusals, endless answers | `sends_a_message`, `older_login_and_refusals`, `random_and_endless_answers` |
| Parsing, HTML-only, dates, recipients | `reads_a_message`, `html_only_and_broken_messages`, `dates`, `recipients` |
| Inline photos, HTML beside text, empty text version | `a_photo_among_the_text_is_listed`, `a_page_is_read_whatever_is_beside_it` |
| Names and unfinished addresses in address fields | `a_person_in_an_address_field`, `a_draft_keeps_unfinished_addresses` |
| Building and reading back, Bcc kept only in kept copy, header injection | `writes_what_it_can_read_back`, `the_kept_copy_remembers_bcc`, `nothing_received_can_add_a_header` |
| Threads, contacts folding, attachment names, mailto, reply subject and quote | `conversations_people_and_folding`, `names_of_attachments_are_safe`, `links_that_ask_to_write`, `replies` |
| Hostile messages | `random_and_mangled_messages`, `huge_and_nested_messages` |
| HTML to text | `a_newsletter_becomes_readable_text`, `odd_html_does_not_break` |
| OAuth full flow against a fake provider (chunked answers, favicon request, refresh) | `signs_in_through_the_browser`, `a_refusal_or_a_wrong_state_is_reported`, `texts_for_the_web` |
| Store: accounts, secrets, cache names fixed forever, damaged files, contacts, bodies | `accounts_and_passwords`, `folder_cache_names_never_change`, `a_damaged_mailbox_never_breaks`, `contacts_come_from_the_mailbox`, `the_mailbox_is_kept_on_disk`, `servers_are_guessed_from_the_address`, `windows_keeps_a_password` |
| Engine end to end | `syncs_and_reads_through_a_scripted_server`, `bcc_reaches_its_people_and_stays_hidden` |
| Second tries, numbers of a folder made anew, older messages, searches | `the_copy_in_sent_survives_a_connection_that_fell`, `a_missing_copy_is_told_and_nothing_is_sent_again`, `a_draft_is_not_kept_twice_after_a_cut`, `a_folder_made_anew_is_not_touched_by_old_numbers`, `older_messages_are_read_and_listed`, `only_the_last_search_is_done` (`src/engine.rs`) |
| Read mark after a cut, no Sent folder, the watcher after a cut (takes about 15 s) | `a_message_read_as_the_connection_falls_is_read_on_the_server`, `no_sent_folder_is_told`, `what_came_while_the_watch_was_down_is_told` (`src/engine.rs`) |

End-to-end tests of the app against a fake IMAP/SMTP/OAuth server are in `apps/mail/tests/ui` (see the Plume Mail docs).

## Not covered

- Real TLS handshakes and certificate pinning (`Conn::secure` with a pin): no test server with a certificate in unit tests.
- The `watch` thread: only its first reconnection is tested, not the growth of the backoff.
- Servers without `MOVE` (the `UID COPY` path): no scripted test.
- `autoconfig` and `mx` against real hosts (only the ignored DNS test).
- Microsoft's real endpoints.
