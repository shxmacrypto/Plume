# mail-core: what is stored, where, in which format

Read this when you change `src/store.rs`: the profile folder, `accounts.json`, per-folder caches, kept message files, Credential Manager entries, contacts.

## Profile folder (`Store::open`)

- Release: `%LOCALAPPDATA%\Plume\Mail` (falls back to the temp folder if `LOCALAPPDATA` is missing).
- Test builds (`cfg(test)` or feature `test-hook`): `PLUME_MAIL_PROFILE` replaces it. In that mode secrets go to `test-secrets.json` in the profile unless `PLUME_MAIL_TEST_VAULT` is set (then the real Credential Manager is used under test names).
- `Store::at(dir)` (tests): a given folder, secrets in a file.

Every write goes through `write(path, data)`: create parent folders, write `<name>.tmp` (same stem, extension replaced), rename over the target. No half-written file. `accounts.json` and the unsent messages of the app go through `write_sure`, which also flushes to the disk before the rename; `read_sure` waits 400 ms for a file another program holds.

## Layout

```
Mail\
  accounts.json                 list of accounts (pretty JSON)
  test-secrets.json             test builds only
  <id>\                         one per account: a1, a2, ...
    folders.json                the folder list of the last LIST
    <16 hex>\                   one per server folder: stable_hash(raw name)
      index.json                the kept list of that folder
      <uid>.eml                 messages already read, raw as the server gave them
```

The app itself adds its own files to the same folder (settings, drafts in progress); see the Plume Mail docs.

## `accounts.json`

An array of objects written by `Account::to_json`:

| Key | Type | Notes |
|---|---|---|
| `id` | string | `a<n>`, ASCII alphanumeric only; others make the entry ignored (it names a folder) |
| `name` | string | sender name |
| `email` | string | required |
| `user` | string | sign-in name, required |
| `imap_host`, `imap_port`, `imap_security` | string, u16, `tls`/`starttls` | required; unknown security reads as `tls` |
| `smtp_host`, `smtp_port`, `smtp_security` | same | required |
| `signature` | string | empty: none |
| `sign_in` | `"microsoft"` | omitted for password accounts |
| `imap_pin`, `smtp_pin` | lower-case hex SHA-256 | only for servers on this PC; omitted when empty |

An entry missing a required key or with a port outside u16 is skipped by `Store::accounts`, and the file as it was is kept as `accounts.json.bad`. `accounts` returns an error, never an empty list, when the file is there and cannot be read.

`Store::new_id(accounts)`: first `a<n>` not used by an account and with no folder on disk.

`Store::remove_account(id)`: forgets the secret, deletes `<id>\` (only if the id is alphanumeric). Nothing changes on the server. `Store::clear_account(id)`: the folder only, the secret stays (the account leads to another mailbox).

## `folders.json`

Array of `{ "raw", "name", "path", "role", "no_select", "depth", "chosen" }`. `chosen` (2.3.1; absent reads as false) marks, among the folders with the same role, the one where things are put (`imap::folder_of`). `role` is one of `inbox`, `drafts`, `sent`, `archive`, `junk`, `trash`, `all`, `other`. Written by `save_folders` after each `Sync`.

## Folder cache name (`stable_hash`)

The folder directory is `format!("{:016x}", stable_hash(raw))`. `stable_hash` is SipHash-1-3 with a zero key over the name's bytes followed by `0xFF`: exactly what Rust's `DefaultHasher` gave for a `str` up to 1.7.0. It is written out by hand because `DefaultHasher` is not promised to stay the same across Rust versions; changing it would orphan every kept folder and re-download all mail. Never change it (a unit test pins known values).

## `index.json` (`Listing`)

```json
{ "uid_validity": 77, "older": 0, "messages": [ { "uid": 4, "size": 1234, "date": 1794312000, "subject": "...",
  "from_name": "...", "from": "...", "to": "...", "id": "m1@example.com", "refs": ["..."], "att": false,
  "flags": [seen, flagged, answered, draft, deleted] } ] }
```

Newest first, at most `engine::LIMIT` (500) messages, more once older ones were asked for (`Command::Older`, until the engine ends). `older`: how many the server has beyond them. When the server's `UIDVALIDITY` differs, `clear_folder` deletes the whole folder directory (list and bodies).

## `<uid>.eml`

Raw bytes from `UID FETCH BODY.PEEK[]`, written by `save_body` when a message is first read. `prune_bodies` deletes every `.eml` whose UID is no longer in the kept list after a sync, except the message open now. Local search parses these files.

## Credential Manager (`credentials` module)

- Target name: `Plume Mail/<id>` (`target`). Test hook with `PLUME_MAIL_TEST_VAULT=<name>`: `Plume Mail test <name>/<id>`.
- Generic credential, `CRED_PERSIST_LOCAL_MACHINE`, `UserName` = the account's `user`, blob = UTF-8 secret bytes.
- Value: the password, or for `SignIn::Microsoft` the OAuth refresh token.
- Up to `PIECE` (2048 bytes, one entry holds at most 2560): the secret is the target's own blob, written in one call.
- Longer (Microsoft tokens): pieces under `<target>#g<generation>.<k>` (`generation_piece`) are written first, then the target's blob becomes the pointer `\0plume-pieces:<generation>:<count>` (`POINTER`), then the pieces of the previous generation and any old-style pieces are deleted. A write that fails changes nothing (`write_with` deletes the new pieces it wrote; the old secret still reads).
- Reading: a pointer blob reads its pieces (all must be there); otherwise the blob, followed by `<target>#2`, `#3`... as written by 1.9.0 and before.
- `delete` removes the pointed pieces, old-style pieces and the entry.
- `set_password` writes nothing once the account's store is dead (`Store::until`).
- Writes of the kept mailbox and secrets (`save_folders`, `save_listing`, `save_body`, `set_password`, `clear_folder`, `prune_bodies`) take the global lock `WRITING` and check the dead flag under it (`Store::writing`); `remove_account` and `clear_account` take the same lock, so an old account thread cannot recreate files, nor erase the new ones, afterwards.

## Contacts (`Store::contacts`, `matching`)

Not stored: computed from every kept `index.json` of the account. Each sender and each `To` person (not `Cc`), except the account's own address, counted; the most recent non-empty name wins. Sorted by count, then most recent, then address.

`matching(contacts, typed, limit)`: `typed` folded (lower case, accents removed); a contact matches when its address starts with it or any word of name or address (split on whitespace and `<>"'.@_-`) starts with it. List order kept.

## Limits

- 500 messages per folder list (`LIMIT`); older messages come 500 at a time with `Command::Older`, or through server search (up to 50 extra rows per search).
- Bodies are kept forever while their UID stays in the list.
- Nothing is encrypted on disk except the secrets (Windows protects Credential Manager per user).
