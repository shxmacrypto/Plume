# mail-core: recipes

Read this when you make a usual change to the mail engine: a provider, a command, a news item, a field of the account, a stored value.

## Add a known provider

1. `src/providers.rs`: add a `Kind` variant; fill `servers`, `app_password`/`has_advice`, `page` (official HTTPS page only), `name`.
2. Map its domains in `of_domain`, its server names in `of_server`, its MX hosts in `of_mx`. Use `under` (domain boundary), never `contains`.
3. Extend the tests `providers_of_addresses` and `providers_of_servers` (the second asserts every kind with a page has HTTPS, advice and servers).
4. In Plume Mail, add the advice text for the new kind (all languages; see the app's recipes).
Mistake: matching a server name with `ends_with("example.com")` lets `evil-example.com` through.

## Add a command to the engine

1. `src/engine.rs`: a `Command` variant; handle it in `Worker::run`.
2. If it needs a new IMAP verb, add a method on `Imap` (`src/imap.rs`) using `command` or `send` with `Imap::arg` for any name or user text (never format raw user text into a command).
3. Choose its result news: reuse `News::Messages` (after changing the kept list with `Worker::update`) or add a `News` variant.
4. Decide whether it may be retried after a network failure (`Worker::handle`; `Send` is excluded) and whether it may run after the account was dropped (the worker loop lets only `Send` and `SaveDraft` through).
5. Add a scripted test with `imap::tests::stage`.
Mistake: forgetting that the folder must be selected (`Worker::open`) before UID commands.

## Add a field to `Account`

1. `src/store.rs`: the field, `Account::guess` default, `to_json` and `from_json` (optional keys with `unwrap_or_default`, or old files lose all accounts because a required key is missing).
2. Extend `accounts_and_passwords`.
Mistake: making a new key required in `from_json`.

## Add something kept per folder

Keep it under `Store::folder_dir(account, raw)`; write through the module's `write` (temp then rename); respect `is_dead()`; delete it in `clear_folder` (same directory) when `UIDVALIDITY` changes. Never change `stable_hash`.

## Parse a new header into the list

1. Add it to the `fields` list of `Imap::summaries` (otherwise the header is not fetched).
2. Read it in `message::summary_of`, store it in `Summary`.
3. Add it to `summary_json` / `summary_from` with a short key, optional on read.

## Change what is written in sent messages

`message::write` (shared by `build` and `build_kept`). Keep every value through `one_line`/`encoded`/`address_header`, keep `Bcc` only when `keep_bcc`. Re-run `writes_what_it_can_read_back` and `nothing_received_can_add_a_header`.

## Support another OAuth provider

`src/oauth.rs` is generic over `Provider`; add a constructor like `microsoft()`. The engine only knows `SignIn::Microsoft` (`Keys::secret`, `store::SignIn`): add a `SignIn` variant, its stored name in `SignIn::name`/`SignIn::parse`, and the branch in `Keys::secret`. Client IDs come from build-time variables, never from the source.

## Make a stored message format change

Old files must still read: add keys, never rename them. A damaged file reads as empty (`a_damaged_mailbox_never_breaks`).
