# mail: traps and invariants

Read this before changing Plume Mail: rules that must hold, decisions that look odd, and Windows quirks handled. The engine's own invariants are in [mail-core traps](../../crates/mail-core/traps.md).

## Invariants

- **The UI thread never waits for the network.** Checks, MX, autoconfig, OAuth and the update check run on spawned threads and come back through `Window::sender()`. (module comment of `src/app/mod.rs`)
- **Stale answers are ignored by identity**, never by timing: engine news by `(account id, serial)` (`App::on_news`), account checks by `checking == Some(id)`, lookups by the domain, OAuth by `OAuth::Waiting`. When adding a background job, add such a check. (comments)
- **An account restarted with new settings drops the old `MailBox` before the new one starts**, so the old thread's store is dead and cannot write after the new one. (comment in `account_done`)
- **The password field is never shown in test state** (`test_hook::state` masks field 2) and never written to a file in release builds.
- **A sent message is on disk until the server accepts it** (`src/app/outbox.rs`): the window hidden by `WM_CLOSE` still lives to send it (`wait_to_leave`). Do not end the process early on that path.
- **A window that closes must not accept another start** (`main.rs`: the `going` cell and `close_waits`): the other process would trust it and exit, and no window would be left. The mutex is owned by the first process so that the next one can wait for its end.
- **Every `Command` that changes something is counted** (`Engine::owes`) until it is done: a new one must be in `engine::changes`.
- **Messages in `App::leaves` are hidden, not removed**: every list that is shown goes through `leaving_from`; `Left` and `stayed` decide their end.
- **An account to remove may stay a moment** (`App::parting`): only `part_ways` takes it out, once nothing of it is on its way. Nothing else may call `Store::remove_account`.
- **`accounts.json` unreadable is not "no account"** (`no_accounts`): nothing may save the accounts, the unsent message or the first-launch dialog in that state.
- **In a test profile nothing reaches the taskbar** (`sys::quiet`): tests read `told` and `icon`.
- **An account edited to another mailbox forgets the former one** (`same_mailbox`: address, user, IMAP server; `App::forget_mailbox`): message numbers mean nothing there. Whatever keeps a UID outside the `MailBox` must be dropped in `forget_mailbox`.
- **A message is never sent by Enter alone**: Ctrl+Enter or the button (`App::key`).
- **The answer to a send is matched by account id, not by serial** (`on_sent_out`): the account may have been restarted meanwhile.
- **First words of messages never cause a download**: `find_previews` only reads bodies already kept.
- **A message being sent from its dialog (no undo delay) cannot be closed** (`close_sheet`): otherwise nobody would know whether it left. (comment)
- **A link never adds Bcc or files** (`compose_to`, `message::mailto`). (comment)
- **Only `http`/`https` URLs open**, and suspicious ones (`needs_a_look`) are confirmed showing the real host (punycode for non-ASCII). (comments)
- **Saved attachments get the Internet zone mark** so Windows warns before running them. (comment in `save_attachment`)
- **Automatic sync skips accounts whose error `needs_the_person`**: retrying a refused password gets the account blocked by its server; F5 still tries. (comment in `App::sync`)
- **The window mark uses `stable_hash`**, not `DefaultHasher`, so a newer version finds an older running window. (comment in `main`)
- Texts are in 11 languages: English and French in `src/app/i18n.rs` and `src/app/words.rs` (`pair`), the others generated into `i18n_more.rs` / `words_more.rs`. Never edit the generated files.

## Looks wrong, is right

- `Lang` has only `En` and `Fr`: other languages use `En` as base and `i18n_more::strings()` replaces the whole table when `plume_ui::lang::more()` says so. (comment in `Lang::parse`)
- Dates in the interface come from `plume_ui::dates`; the numeric date (`date_text(ts, true)`) is only for quotes.
- Some fields of `Strings` are `#[allow(dead_code)]`: no longer shown, but the generated tables hold them.
- `Settings::load` ignores the accent of `plume.json`: Plume Mail keeps its icon's pink unless Plume Suite's look sets one. (comment)
- The security of a server is not a field: it is chosen from the port (993 and 465 TLS, others STARTTLS). (comment on `security`)
- Editing an account and saving runs the check again with `learn`, so a reinstalled local program (new certificate) is fixed by "save again"; the error text for `CertWhy::Changed` says so.
- `ComposeForm::changed` counts a switch of sender as no change: the signature swap is applied to `initial` too. (comment)
- A message that comes back (`bring_back_unsent`, `bring_next`) calls `ComposeForm::count_as_written`, so it counts as changed and is kept again if closed. `files_rev` is 0 for a message without a file: 0 would not do.
- Closing a changed compose dialog first saves a draft on the server and stays open until it is saved; if that fails, Cancel a second time discards. (comment)
- The search box closes on blur, dialog fields do not. (comment)
- Reading the message list for contacts happens each time a compose dialog opens: it is not cached.

## Windows quirks

- One Windows edit control is shared by every field (`plume-ui`): after any layout change call `place_edit` (done at the end of each paint too); after a dialog text is measured the app posts itself a `place_edit` (`measure`). (comment)
- `WM_COPYDATA` from a second launch also grants `AllowSetForegroundWindow`, so the first window can come forward.
- Saving a file and picking files run after the current event (`cx.after`): modal dialogs must not run inside the handler borrow.
- `OleInitialize` is needed for the clipboard and the file dialogs. (comment)
