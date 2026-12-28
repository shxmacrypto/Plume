# mail-core: architecture

Read this when you change how an account works in the background: the worker thread, the IDLE watcher, commands, news, reconnection, or how sign-in secrets are fetched.

## Modules and who calls whom

| Module | Role | Uses |
|---|---|---|
| `src/net.rs` | TCP + SChannel TLS (`Conn`), `Endpoint`, `Security`, base64, SASL PLAIN | `schannel` |
| `src/providers.rs` | Known providers (`Kind`), their servers, app-password advice | `net` |
| `src/discover.rs` | MX lookup (`mx`) and HTTPS autoconfig (`autoconfig`, `read`) | `net`, `providers` |
| `src/check.rs` | `check`: sign in to IMAP then SMTP without reading or sending | `engine::sign_in`, `smtp::check` |
| `src/trouble.rs` | `Trouble`: why something failed, as data (the app words it) | `net` |
| `src/imap.rs` | IMAP client `Imap` | `net`, `message`, `trouble` |
| `src/smtp.rs` | `smtp::send`, `smtp::check` | `net`, `oauth::xoauth2` |
| `src/message.rs` | Parse (`parse`, `summary`), write (`build`, `build_kept`), `threads`, `mailto`, `file_name` | `mail-parser`, `html` |
| `src/html.rs` | `to_text`: HTML body to plain text | `message::visible` |
| `src/oauth.rs` | OAuth 2 + PKCE with loopback redirect; `refresh`; `xoauth2` | `net`, `sha2`, `serde_json` |
| `src/store.rs` | `Store`: files under the profile folder, Credential Manager | `serde_json`, `windows` |
| `src/engine.rs` | `Engine`: one worker thread per account, plus the IDLE watcher | all of the above |

No module has any UI. The crate has no async runtime: everything is blocking I/O on plain threads.

## Threads

Per account, `Engine::start(account, store, push, notify)` creates:

1. The **worker thread**. Owns a `Worker` (`account`, `store`, `keys`, `imap: Option<Imap>`, `selected: Option<String>`, `notify`). Reads `Command`s from an `mpsc` channel in order, one at a time; ends when the `Engine` (the `Sender`) is dropped, then sends `LOGOUT` if a connection is open.
2. The **watcher thread** (`watch`), only when `push` is true. A second IMAP connection selected on the inbox, waiting in `Imap::idle`.

Both share an `Arc<Keys>` (account, store, cached access token behind a `Mutex`) and the `notify` callback (`Arc<dyn Fn(News) + Send + Sync>`). The caller decides how news reach its window (Plume Mail posts a window message).

Dropping the `Engine` sets its `stop: Arc<AtomicBool>`. The same flag is given to the store through `Store::until`: once set, `save_listing`, `save_folders`, `save_body`, `set_password` write nothing. This keeps a removed or re-configured account from writing stale data. The worker skips every command after that point except `Command::Send` and `Command::SaveDraft` (a message the person asked to send still goes).

## Commands (`Command`) and the news they produce (`News`)

| Command | What the worker does | News |
|---|---|---|
| `Sync { folder }` | `LIST`, save folders; pick `folder` if selectable else the inbox; `SELECT`; if `uid_validity` changed, `Store::clear_folder`; `recent_flags(exists, LIMIT)`; fetch missing summaries newest first in batches of `BATCH` (100); sort by date then UID descending; save; `prune_bodies` | `Working(Syncing)`, `Folders`, `Messages` |
| `Older { folder }` | raises the limit of this folder by `LIMIT` for the life of the engine, then as `Sync` | as `Sync` |
| `Read { folder, uid }` | Body from disk if kept, else `UID FETCH BODY.PEEK[]` and `save_body`; parse and tell `Message`; if it was unread, `UID STORE +FLAGS.SILENT (\Seen)`, then mark it seen in the kept list once the server has taken it | `Working(Reading)` only when fetched, `Message`, then `Messages` if it was unread |
| `Flag { folder, uids, flag, on }` | `UID STORE`; update kept list (only `\Seen` and `\Flagged` are mirrored) | `Messages` |
| `Move { folder, uids, to }` | `UID MOVE` (or COPY + delete + expunge); drop from kept list | `Messages`, `Left` |
| `Remove { folder, uids }` | `\Deleted` + `UID EXPUNGE` (or `EXPUNGE`); drop from kept list | `Messages`, `Left` |
| `Send { draft, drop_draft }` | Validate To/Cc/Bcc; `message::build`; SMTP; then append `build_kept` copy to the Sent folder; then remove `drop_draft` | `Working(Sending)`, `Sent`, `NoCopy` if the copy failed |
| `SaveDraft { draft, replace }` | `build_kept`; `APPEND (\Draft \Seen)` to `folder_of(folders, Role::Drafts)`; without `APPENDUID` the new draft's UID is found by its Message-ID (`find_message_id`); remove `replace` | `Working(Sending)`, `DraftSaved` |
| `Search { folder, text }` | Local search in kept bodies first (left for later when a `Read` waits, dropped when a newer `Search` waits), then `UID SEARCH TEXT`; fetch summaries of up to 50 newest server hits not in the kept list | `Found` twice (local, then merged), `Working(Searching)` |

After every command: `News::Working { work: Work::Idle }`. A `Sync` of a folder or a `Search` asked again further in the queue is skipped. `Engine::owes`: a command that changes something (`changes`) is not finished yet, its second try and its copy included.

The watcher sends `News::Changed { folder: inbox }` on `EXISTS`, `EXPUNGE` or `FETCH` untagged lines, at most once per 500 ms, and once more when it listens again after a dropped or refused connection (something may have arrived meanwhile). The app answers `Changed` with a `Sync`.

## Failure handling in the worker (`Worker::handle`)

- A network failure (`Trouble::is_network`) while a connection was open: drop the connection and run the command once more on a fresh one (`Worker::twice`). Not for `Send` (a resend could duplicate the message); its copy in Sent and the removal of its draft have a second try of their own. Before appending again (copy, draft), the folder is searched for the Message-ID: the first try may have worked.
- Any remaining error: drop the connection and tell `News::Sent { result: Err }` (Send), `News::DraftSaved { result: Err }` (SaveDraft) or `News::Failed` (everything else; `stayed`: the folder and messages of a `Move` or `Remove` that was not done).
- `Worker::imap` connects lazily and reports `Work::Connecting`.
- `Worker::open` sends `SELECT` only when the folder differs from `selected`, and fails with `Trouble::Gone` when its `UIDVALIDITY` is not the one of the kept list (the numbers would be those of other messages): the folder is then listed again; `Sync` always re-selects (that is what gives the current `EXISTS`).

## The watcher loop (`watch`)

1. Find the inbox raw name from `folders.json` (fallback `"INBOX"`).
2. `Keys::imap()`. On a trouble that `needs_the_person` (bad password, revoked token): return for good; the app restarts the engine when the account is fixed. On other failures: sleep `backoff` (starts 5 s, doubles to 300 s) and retry.
3. If the server lacks `IDLE`: log out and end (the app polls instead).
4. `SELECT` inbox; if a try had failed before, send `Changed` now that the server answers. Then `Imap::idle` until `stop`. A clean return ends the thread. A failure waits: backoff resets to 2 s if the IDLE lasted more than 60 s, otherwise doubles (max 300 s).

Sleeps are cut in 250 ms slices so a stop is seen quickly.

## Secrets (`Keys::secret`)

- `SignIn::Password`: `Store::password(id)` or `Trouble::MissingPassword`.
- `SignIn::Microsoft`: the stored secret is the **refresh token**. A cached access token is reused until `expires - 120 s`. Otherwise `oauth::refresh`; a new refresh token, when given, replaces the stored one. If Windows cannot store it, it stays in `Keys::unsaved`, is used for the next refresh instead of the stored one, and storing is tried again each time. `Failure::Network` becomes `Trouble::Unreachable("login.microsoftonline.com")`; `Failure::Refused` becomes `Trouble::SignInAgain`. No client ID in the build: `Trouble::Microsoft`.
- A refused XOAUTH2 login or SMTP send calls `Keys::forget` so the next try fetches a new token. An IMAP `Refused` during token login becomes `SignInAgain`.

`sign_in` (crate-visible, also used by `check`) tries each name of `Account::imap_users` (iCloud: the local part first, then the full address) and returns the last `SignIn` refusal if all fail.

## Sent copy rules (`Worker::send`)

- `News::Sent { Ok }` is told as soon as SMTP accepted the message. Appending the copy happens after; its failure is told as `News::NoCopy`, never as a failed send.
- No copy when `smtp_host` contains `gmail` (Gmail files sent mail itself).
- The copy goes to `folder_of(folders, Role::Sent)`. No such folder: `News::NoCopy` with `Trouble::NoSent` (the connection is fine and stays open).
- The kept copy has the same `Message-ID` and `Date` as the sent one (same `now` and `unique`) and includes `Bcc`.

## Shutdown

The app drops each `Engine`. The worker leaves its loop when the channel closes and logs out. The watcher sees `stop` within 2 s (the IDLE read tick), sends `DONE`, and logs out.
