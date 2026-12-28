# mail-core: the IMAP client

Read this when you change `src/imap.rs`: commands sent, how answers are parsed, limits, sign-in, folder roles, IDLE.

## Scope

Only what Plume Mail needs: `CAPABILITY`, `STARTTLS`, `LOGIN` / `AUTHENTICATE PLAIN` / `AUTHENTICATE XOAUTH2`, `LIST`, `SELECT`, `FETCH`, `UID FETCH`, `UID STORE`, `UID MOVE` / `UID COPY`, `UID EXPUNGE` / `EXPUNGE`, `APPEND`, `UID SEARCH`, `IDLE`, `NOOP`, `LOGOUT`. No CONDSTORE, QRESYNC, COMPRESS, NAMESPACE, ID, ENABLE. Everything is synchronous on one `Conn`.

## Limits (constants)

| Constant | Value | Meaning |
|---|---|---|
| `LINE_MAX` | 16 MiB | One line without `\n` longer than this: `InvalidData` "a line is too long" |
| `MESSAGE_MAX` (pub) | 64 MiB | One literal `{n}` larger: "the message is too big" |
| `ANSWER_MAX` | 160 MiB | Total bytes received for one command |
| `DEPTH_MAX` | 32 | Nested parentheses beyond this are flattened |
| `COMMAND_MAX` | 15 min | Deadline of one command (checked in `fill`) |

`net.rs` adds: connect timeout `CONNECT` 15 s, read/write timeout `PATIENCE` 60 s.

## Connection (`Imap::connect`, `greeted`)

1. `Conn::connect`: TLS from the first byte for `Security::Tls`, plain for `StartTls`/`Plain`.
2. Read the greeting. Anything other than `* OK` (including `* PREAUTH`) is refused with `Error::Bad`: a pre-authenticated session would skip both password and encryption.
3. `greets_like_microsoft`: greeting contains `Microsoft Exchange` and its last `[...]` is base64 of a host name containing `.outlook.com`. Sets `microsoft`; an on-premises Exchange server (own host name) is not flagged.
4. `StartTls`: send `STARTTLS` (must be `OK`, else `Error::No`/`Bad`). If any byte was already buffered after the OK, fail with `Bad("unexpected data before encryption")` (injection before the handshake). Then rebuild `Imap` over `conn.secure(server)`; tag counter restarts at 1 and nothing received in clear is kept.
5. `CAPABILITY` (stored upper-case in `caps`; `can("MOVE")` etc.).

## Tags and answers

- Tags are `A1`, `A2`, ... (`begin` increments `tag`, resets `answered` and `deadline`).
- `send(parts)`: `Part::Text` is written as is; `Part::Bytes` sends `{len}\r\n`, waits for a `+` continuation, then the bytes (synchronising literal; no LITERAL+). An early tagged status ends the command.
- Untagged `* ...` lines are tokenised into `Tok` (`Atom`, `Text`, `List`) by `tokens`. Inside `[...]` spaces and parentheses belong to the atom (`BODY[HEADER.FIELDS (FROM TO)]`). A line ending with `{n}` reads `n` bytes as `Tok::Text` and continues with the next line. Unbalanced `)` are skipped; unclosed lists are flattened into their parent.
- `status`: `OK` gives `Ok`, `NO` gives `Error::No(text)`, anything else `Error::Bad`. The last OK line is kept in `last_ok` (used for `APPENDUID`).
- `arg`: a folder name, user or password is sent quoted when ASCII with no control char (`quoted` escapes `\` and `"`), otherwise as a literal.

## Sign-in

`login(user, password)`:
1. `microsoft` flag set: `Error::Microsoft`, nothing sent.
2. `Conn::may_carry_secrets` false (plain connection that is not a test loopback): `Error::Bad("the connection is not encrypted")`.
3. `LOGINDISABLED` without `AUTH=PLAIN`: `Error::NoPasswords`.
4. `AUTH=PLAIN` advertised: `AUTHENTICATE PLAIN`, answer the first `+` with `sasl_plain`, a second `+` with `*` (cancel). Otherwise `LOGIN user password`.
5. A `NO` becomes `Error::SignIn`, except when `passing` sees `[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]`, `[SERVERBUG]`, `TOO MANY SIMULTANEOUS` or `TRY AGAIN LATER` (stays `Error::No`, so the app retries later instead of asking for the password).
6. Re-read `CAPABILITY`.

`login_token(user, token)`: SASL XOAUTH2 (`oauth::xoauth2`). With `SASL-IR` the response goes on the command line; otherwise after the first `+`. A `+` after the token (error details) is answered with an empty line. Same encryption check.

## Folders

`folders()` sends `LIST "" "*"`. For each answer: flags, delimiter, raw name (`raw`, kept to send back), `decode_name` (modified UTF-7: `&...-` is base64 with `,` for `/` of UTF-16BE; `&-` is `&`; a broken run is kept verbatim), `name` (last segment), `path` (full decoded), `depth` (segments - 1), `no_select` (`\Noselect` or `\NonExistent`).

Role (`role_of`): special-use flags first (`\Sent`, `\Drafts`, `\Trash`, `\Junk`, `\Archive`, `\All`), else the lower-cased last segment matched against names: English and French for all roles (`sent items`, `envoyés`, `brouillons`, `corbeille`, `courrier indésirable`, `pourriel`, `all mail`, `tous les messages`, ...), and the nine other languages of the interface for Sent, Drafts and Trash (`gesendete elemente`, `borradores`, `cestino`, ...). A top-level `INBOX` (any case) is always `Role::Inbox`.

Then `choose`, once all folders are known:
- At Gmail (a top-level `[Gmail]` or `[Google Mail]`), a label named Archive without the mark becomes `Other`: archiving there goes to All Mail.
- A top-level folder named exactly `OUTBOX` is Sent when no other folder is (Orange); `Outbox` is not.
- Several folders can have the same role (a server that marks `Trash` and keeps an old `Deleted Items`). One of each is `chosen`: it can be opened, then marked by the server, then nearest to the top, then under the inbox, then by path. `folder_of(folders, role)` returns it. **Use it wherever something is put in a folder** (sent copy, draft, deletion, archiving), never the first folder with the role.

Order: by the rank of the top-level parent (Inbox 0, Drafts 1, Sent 2, Archive 3, Junk 4, Trash 5, All 6, Other 7), then by lower-cased path; a subfolder sorts right after its parent.

## Messages

| Method | Command |
|---|---|
| `select(folder)` | `SELECT`; reads `EXISTS`, `[UIDVALIDITY n]`, `[UIDNEXT n]` into `Mailbox` |
| `recent_flags(exists, limit)` | `FETCH {exists-limit+1}:* (UID FLAGS)` (sequence numbers), sorted and deduplicated by UID |
| `summaries(uids)` | `UID FETCH set (UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER.FIELDS (DATE FROM TO CC SUBJECT MESSAGE-ID IN-REPLY-TO REFERENCES CONTENT-TYPE)])`; header parsed by `message::summary`; no `Date:` falls back to `INTERNALDATE` via `parse_internal_date` |
| `body(uid)` | `UID FETCH uid (BODY.PEEK[])` (does not set `\Seen`); no body in answer: `Error::Gone` |
| `set_flag(uids, flag, on)` | `UID STORE set +FLAGS.SILENT (flag)` or `-FLAGS.SILENT` |
| `move_to(uids, folder)` | `UID MOVE` if `MOVE`, else `UID COPY` then `remove` |
| `remove(uids)` | `UID STORE +FLAGS.SILENT (\Deleted)` then `UID EXPUNGE set` if `UIDPLUS`. Without it: `UID SEARCH DELETED`, the other `\Deleted` messages lose the flag (`-FLAGS.SILENT`), `EXPUNGE`, then they get it back. A connection cut in the middle leaves at worst another program's message without its mark (still there), never one removed for good: hiding was chosen over not expunging, which would leave moved messages twice in their folder |
| `find_message_id(id)` | `UID SEARCH HEADER MESSAGE-ID "<id>"` in the selected folder (a draft the server did not number) |
| `append(folder, msg)` | `APPEND folder (\Seen) {n}` |
| `append_draft(folder, msg)` | `APPEND folder (\Draft \Seen) {n}`; returns the UID from `[APPENDUID v uid]` when present |
| `search_text(words)` | `UID SEARCH CHARSET UTF-8 TEXT w1 TEXT w2 ...`; on `NO`/`BAD` and all-ASCII words, retried without `CHARSET` |
| `noop()`, `logout(self)` | `NOOP`; `LOGOUT` with a 3 s read timeout, errors ignored |

`uid_set` sorts, deduplicates and compresses ranges: `[5,3,4,9,12,11,3]` gives `3:5,9,11:12`.

`Flags::of` reads `\Seen`, `\Flagged`, `\Answered`, `\Draft`, `\Deleted` case-insensitively.

## IDLE (`idle(stop, changed)`)

- Read timeout set to `TICK` 2 s. Each 2 s without data: if `stop()` or the IDLE is older than `RENEW` (25 min, under the 29 min server limit), send `DONE` once and allow 20 s for the tagged OK.
- The command deadline during IDLE is `RENEW + COMMAND_MAX`.
- Untagged lines ending in ` EXISTS` or ` EXPUNGE`, or containing ` FETCH `, call `changed()`.
- After the tagged OK: return if `stop()`, else start a new IDLE. Read timeout goes back to `PATIENCE` on exit.

## Errors (`Error` to `Trouble`, `Error::trouble(host)`)

`Io` → `Trouble::from_io`; `No` → `Refused(words)`; `Bad` → `Strange(words)`; `SignIn` → `SignIn(words)`; `NoPasswords` → `NoPasswords(host)`; `Microsoft` → `Trouble::Microsoft`; `Gone` → `Trouble::Gone`. `trouble::words` keeps one line of at most 240 chars and drops a leading `[CODE] `.

## Buffering

`fill` reads 16 KiB chunks, drops consumed bytes when all are consumed or more than 1 MiB is consumed, counts `answered` against `ANSWER_MAX`, and checks the deadline. `line` remembers `scanned` so a huge line is not rescanned on every chunk.
