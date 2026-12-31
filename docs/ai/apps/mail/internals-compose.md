# mail: writing, drafts and the unsent message

Read this when you change the compose dialog: how a reply or forward is prepared, drafts on the server, closing with changes, the unsent message kept on disk, sending.

## `ComposeForm` (`src/app/forms.rs`)

| Field | Meaning |
|---|---|
| `account` | index in `App::boxes` of the sender |
| `fields: [String; 5]` | 0 To, 1 Cc, 2 Subject, 3 body, 4 Bcc |
| `initial`, `files_rev`, `initial_rev` | state at opening or at the last saved draft; `changed()` compares. Each change of the list of files takes a new number (`new_rev`): one file replaced by another is a change |
| `doubt`, `lost` | it may already have left; names of attachments that could not be read back |
| `draft: Option<(String, u32)>` | the server draft this message replaces |
| `saving`, `close_after`, `discard` | draft save in flight; close when saved; draft failed, next Cancel discards |
| `sending` | `Command::Send` in flight |
| `files: Vec<(String, Vec<u8>)>` | attachments, read into memory when attached |
| `arriving: Option<(u64, Vec<String>)>` | files being read on a thread: the number of this reading, their names. `settled()` = not sending, not saving, nothing arriving |
| `in_reply_to`, `references` | threading headers |
| `active`, `error` | focused field, message under the form |

## Opening

- `App::compose(Start::New)`: body = signature block.
- `Start::Reply { all }`: needs an open, loaded message. `answer_to`: To = `Reply-To` if present else the sender; reply-all adds the original To (minus you and the sender) and puts the original Cc (minus you and the sender) in Cc, nobody twice (a mailing list is both `Reply-To` and recipient). On your own message (read in Sent), To = its recipients with their names, minus you; a note to yourself comes back to you. Subject through `subject_with("Re:")`. `in_reply_to` = the message's ID, `references` = its references. Body = signature + `quote(...)` of the first 60,000 chars ("<who> wrote", long date). Cursor at the top of the body.
- `Start::Forward`: subject `Fwd:`, attachments re-extracted from the kept `.eml` (`files_of`; those that cannot be read are named in the error, `lost`), body = signature + quote. No `in_reply_to`.
- `App::compose_to(link)` (`mailto:`): To, Cc, subject, body + signature. Bcc is never taken from a link. `initial` = these fields, so closing at once keeps nothing. With no account it opens the account dialog; with a dialog already open it only toasts `busy_writing`.
- `App::edit_draft`: from a message in the Drafts folder: To, Cc, subject, text, Bcc (kept copies carry it), attachments, `in_reply_to` = last reference, `draft = (folder, uid)`. When an attachment cannot be read, it only says so (toast): the draft kept again would replace the whole one.
- `open_compose` loads contacts (`Store::contacts`) for suggestions and arms `TIMER_KEEP` (15 s).

## Sender (`sender_menu`, `set_sender`)

Only with two or more accounts, not for a draft (it belongs to one account's Drafts) and not while sending or saving. A menu lists the accounts; the choice replaces the old signature block by the new one in the body and in `initial` (so a switch alone is not a change). Without an old signature the new one is appended unless the body has a quote.

## Sending (`sheet_ok`)

By the button or Ctrl+Enter. Enter alone, when no field has the keyboard, gives it back to the open field (`App::key`); a click anywhere in a dialog does the same (`Event::MouseUp`). Nothing leaves while files are `arriving`.

1. To must parse (`message::addresses` non-empty), else `recipients_bad`. A non-empty Cc or Bcc that does not fully parse is refused (`words::cc_bad`, `words::bcc_bad`).
2. With `Settings::undo_send` > 0 the form leaves the dialog for the outbox (below). Otherwise: `ComposeForm::to_send(account)`; `Command::Send { draft, drop_draft: f.draft }`.
3. `sending = true`; the edit control is hidden; the dialog cannot be closed (`close_sheet` returns).
4. `on_sent`: success closes the dialog, clears the unsent message, toasts `sent_ok`. Failure shows the trouble in the dialog and lets the person edit again; `Trouble::MaybeSent` sets `doubt`; a notification says it when the window is not in front (`tell_not_sent`). The engine never retries a send.

## Outbox (`src/app/outbox.rs`)

`App::outgoing: Vec<Outgoing>`, each with its account id, form, `waiting`, and its folder `unsent-<n>`.

1. `queue(form)`: releases the previous one (only the last can be undone), keeps the form on disk, arms `TIMER_SEND`; `pending()` shows the toast with Undo.
2. `undo_send` (Undo, Ctrl+Z): the form goes to `App::returned`; `bring_next` opens it as soon as no dialog or menu is open (called after every event).
3. `release` (timer, next send, window closing, account to remove): `waiting = false`, `sending: true` on disk, `Command::Send`.
4. `on_sent_out(account, result)`: oldest released message of that account. Success deletes its folder; failure returns the form with the reason, and a notification when the window is not in front (`tell_not_sent`). Never sent again by itself.
5. `bring_back_outgoing` at launch: folders left behind; one that was `sending` comes back with `maybe_sent`.
6. `leaving` (`WM_CLOSE`): `Leaving::Now` (nothing left to do), `Later` (hidden until every server has done what was asked: sends, copies, moves, marks, drafts; `Engine::owes`), `No` (the message being written could not be kept: said once, the second request closes). `wait_to_leave` gives up 20 s after the last byte sent, 180 s when only the final answer to a message is missing.

## Drafts on the server

- `save_draft(close)` sends `Command::SaveDraft { draft, replace: f.draft }` and sets `saving`. The engine appends with `\Draft \Seen` to the folder whose role is `Drafts`, then deletes the old draft.
- `on_draft_saved`: success sets `draft` to the new `(folder, uid)` (the engine finds the UID by Message-ID when the server gives no `APPENDUID`; `None` only if even that fails), resets `initial`, closes if `close_after`, toasts `draft_saved`. Failure keeps the dialog with the error; when it was a close, the text adds `draft_discard` and `discard = true` (Cancel again closes without saving). Typing again clears `discard`.
- If the dialog is gone when the answer comes, only a toast is shown.
- `News::DraftSaved` also re-syncs that folder when it is the one shown.

## Closing (`close_sheet`)

Order of checks:
0. Compose with files `arriving`: stop waiting for them, name them in the error and stay open.
1. Compose with changes, not sending, not discarding: start `save_draft(true)` (if not already saving) and stay open.
2. Account dialog checking servers: stop waiting for the check (the dialog stays).
3. Compose sending or saving: refuse to close.
4. Account dialog waiting for Microsoft: set its `cancel` flag.
5. Close, clear suggestions, `keep_unsent`.

### Removing an account that is still sending

`remove_account(b)` releases what waits, asks for the moves, then puts the id in `App::parting`. `part_ways` (after every event, every news, and when the window closes) removes each account of `parting` once it owes nothing (`Engine::owes`, `outgoing`): its password is needed until the server has answered. An account that owes nothing goes at once; otherwise the toast says "Sending…".

- A refused message comes back as usual and its account leaves `parting`: it stays, to send it again. Same when its settings are saved again.
- Accounts are known by their place in `boxes` in dialogs, menus and `returned`: `part_ways` waits while one is open, except a message being written from another account, whose place is corrected (`forget_account`).
- When it goes later, the person stays where they were reading, if that was another account.
- `parting` is not kept on disk: if the program is ended meanwhile, the account is still there at the next start.

## The unsent message (`keep_unsent`, `bring_back_unsent`)

`keep_unsent` runs every 15 s while composing, on close of a dialog, after a send or draft result, and on window close.
- Keeps when a compose dialog is `sending`, or has changes and is not `discard`.
- Otherwise deletes `unsent\` (if it existed or was kept).
- Skips writing when the `Mark` (fields, `files_rev`, sending or doubt, account, draft, number of the files arriving) equals `App::kept`.
- Files still `arriving` are named in `message.json` without a `.bin`: if the message comes back from there, they are told as missing.
- Writes attachments as `<files_rev>-<k>.bin`, then `message.json` which names them, then deletes the former `.bin`: at every moment one whole message is on disk. All through `store::write_sure`.
- Returns false when it could not be written: said once (`told_unsaved`), tried again with the timer. On a full disk a message that is leaving is still marked, by renaming `message.json` to `message-left.json`.

`bring_back_unsent` (at launch when accounts exist): reopens the message for its account (matched by id), restores attachments, `draft`, threading; `count_as_written` so it counts as changed; attachments that could not be read back are named in its error (`lost`, `what_is_wrong`); `sending: true` gives the `maybe_sent` error (the window closed during a send; it may have left). Format: [data.md](data.md).

When its `message.json` is there but cannot be read (held by another program), `kept_form` returns an error and `App::unread` is set: `set_aside` renames `unsent` to the next free `unsent-<n>`, read again at the next start. Until that works, nothing is written in `unsent` nor erased from it.

## Suggestions

`update_suggestions(i)` on fields 0, 1, 4: the text after the last `,`/`;` outside quotation marks (`message::last_person`), without an opening quotation mark, at least 2 chars; `store::matching(contacts, typed, 12)`, minus addresses already in the field and minus an exact match; 5 kept. `accept_suggestion` replaces the typed part with `Name <address>, ` (`message::person`: the name is quoted when it has a comma).

## Attachments

`Id::Attach` opens `plume_ui::dialogs::pick_files` after the current event; `attach(paths)` notes them in `arriving` and reads them on a thread (`read_files`): size first (`metadata`), a total over `FILES_MOST` (25 MiB) stops with `attach_big`; a read error gives `attach_failed`. `attached(number, read)` puts them in the message if it still waits for that number. Meanwhile the button says "Loading…" and the message can be written, not sent. Chips show `short_name(name, 28)` and `size_text`; clicking a chip removes it. Names are cleaned again by `message::file_name` when the message is built.
