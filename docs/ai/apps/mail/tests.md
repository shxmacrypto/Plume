# mail: tests

Read this when you add or run tests of Plume Mail: unit tests of the app, the end-to-end UI scripts, their fake servers and environment.

## Unit tests

```powershell
cargo test -p plume-mail          # the app
cargo test -p mail-core           # the engine (see mail-core tests.md)
```

| Test | File | Covers |
|---|---|---|
| `servers_and_sizes` | `src/app/forms.rs` | `server` parsing (`host:port`), `short_name`, `size_text` |
| `a_message_that_comes_back_counts_as_written`, `a_file_that_cannot_be_read_is_told`, `files_are_read_for_a_message`, `another_mailbox_is_told_from_other_settings` | `src/app/forms.rs` | `count_as_written`, `files_of`, `read_files` and the files still arriving, `same_mailbox` |
| `who_an_answer_goes_to` | `src/app/forms.rs` | `answer_to`: reply, reply all, mailing list, own message, note to oneself |
| `templates` | `src/app/i18n.rs` | `Strings::fill`, `Strings::count`, `Lang::parse`, `strings` |
| `every_language_is_kept` | `src/app/mod.rs` | `lang_code` keeps every `plume_ui::lang::ALL` code, anything else is `auto` |
| `links_show_where_they_lead` | `src/app/mod.rs` | `real_address` (userinfo trick, backslash, port, punycode), `needs_a_look`, `links_in` (no `file:`, no `javascript:`) |
| `long_messages_are_cut_for_display` | `src/app/mod.rs` | `paragraphs` limits |
| `quotes_are_found_and_folded`, `first_words_say_what_is_new` | `src/app/mod.rs` | `quotes`, `unquote`, `preview` |
| `people_keep_their_color_and_letter`, `moments_know_their_day` | `src/app/view.rs` | `soft_color`, `initial`, `local`, `days_between` |
| `kept_messages_come_back_in_order` | `src/app/outbox.rs` | `kept_dirs`, `keep_form`, `kept_form`: files replaced, not writable, gone, held by another program |
| `labels_are_cut_in_every_language` | `src/app/settings_view.rs` | `split` over the texts of the 11 languages |
| `every_provider_is_explained_in_both_languages`, `troubles_are_plain_words`, `texts_are_pairs` | `src/app/words.rs` | advice for each kind, trouble texts, the `pair` convention |

## End-to-end UI tests (`apps/mail/tests/ui`)

Build a test binary, then run the scripts (Python 3.8+):

```powershell
cargo build --profile fast -p plume-mail --features test-hook
python apps/mail/tests/ui/test_mail.py
python apps/mail/tests/ui/test_first.py
python apps/mail/tests/ui/test_bcc.py
python apps/mail/tests/ui/test_undo.py
python apps/mail/tests/ui/test_oauth.py
python apps/mail/tests/ui/test_safe.py      # or some parts: send remove people mailbox focus files back accounts many older notices handover starts
```

Output (profiles, certificates, screenshots) goes to `target/mail-ui/`; `MAIL_OUT`, `MAIL_SHOTS`, `MAIL_EXE` change the folder, the screenshot folder and the program.

| Script | Scenario |
|---|---|
| `test_mail.py` | first launch, known provider servers, refused address and password (nothing written), no password in `accounts.json`, folders and sub-folders, list, reading plain and HTML, links, saving an attachment, search (accents, people, server text), reply / reply all / forward, answering one's own message from Sent, new message with attachment, signature, suggestions, drafts, flags, delete, IDLE push, conversations, languages and themes, offline reading, removing the account, then everything again over TLS (needs `openssl`; refused first, then accepted with `PLUME_MAIL_TEST_TRUST`) |
| `test_first.py` | advice for every provider and Microsoft blocked, MX and autoconfig answers played by the test, wrong password, dead / slow / hanging / cutting / refusing servers, several accounts, STARTTLS, pinned local certificate, a server that turns out to be Microsoft 365, deceptive links and attachments, one window, `mailto:`, unsent message across restarts, real Credential Manager under `Plume Mail test ...` (`in_vault`, removed at the end) |
| `test_bcc.py` | Bcc Tab order, a bad Bcc refused, hidden recipients receive but do not appear, Sent and Drafts copies keep Bcc |
| `test_undo.py` | undo send (Undo, Ctrl+Z, two in a row, refusal, window closed or killed during the wait, the setting), archive, move, right-click menu, star of a row, first words without a download, folded quotes |
| `test_safe.py` | the copy in Sent when the connection fell, a send without its last answer, an attachment not writable, closing while the server is slow, removing an account while its message leaves (accepted, refused, window closed), an inline photo read and forwarded, names with a comma in address fields, a server without a Sent folder, an account edited to another mailbox, the keyboard after a click and Enter in a message, files slow to be read, messages that come back (untouched, held by another program), `accounts.json` held or damaged, several messages with undo, older messages, notifications (new mail, a message refused) and the icon, a hand-over to a window asked to close, a start while the former one closes (`MAIL_ROUNDS` times, 100 by default) |
| `test_oauth.py` | Sign in with Microsoft against a fake page (`http.server` handlers): PKCE, loopback return, token exchange and renewal, reading and sending with XOAUTH2 |

Helpers:
- `mail.py`: `Mail` class launches the exe with `PLUME_MAIL_TEST_PORT`, `PLUME_MAIL_PROFILE`, `PLUME_MAIL_NOACTIVATE` and the given env; `cmd`, `state`, `wait(pred)`, `click(id)`, `wheel`, `key`, `edit`, `editkey`, `field(i, text)`, `resize`, `menu(button, label)` (`"More"`: the settings page, by the old menu's labels), `undo_send=` (0 by default so that messages leave at once), `shot`, `close`; a `check(label, cond)` counter with `done()`.
- `fake_server.py`: in-memory IMAP + SMTP on `127.0.0.1` (`Server(user, password, tls, tokens, ...)`, `deliver(raw, name, flags)`, `drop_all`, `stop`, mailboxes in `box`, sent mail in `sent`; faults: `late`, `cut_at_end`, `drop_on_send`, `append_refuses`, `drop_imap`). Optional TLS with a self-signed certificate. Supports the commands Plume Mail uses, IDLE, XOAUTH2 tokens.

Rules: never the real mouse or keyboard, never a real mail account, everything under a throwaway profile; file dialogs answer from `PLUME_TEST_SAVE` / `PLUME_TEST_FILES`; servers forced to `plain` or `tls` with `PLUME_MAIL_TEST_SECURITY`.

## Not covered

- Real providers (Gmail, iCloud, Microsoft...) and their sign-in rules.
- Real Microsoft endpoints (only the fake page).
- The real notification and the real icon near the clock (silent in a test profile).
- Painting details are checked by state and screenshots, not pixel comparisons.
