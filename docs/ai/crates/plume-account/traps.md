# plume-account: traps

- Change a rule in `merge.rs`, `batch.rs`, `order.rs` or `text.rs` and the page's module must change the same way, with the examples (`node test/vectors.mjs` writes them again). Two devices that merge differently never agree.
- `text::fold` names songs: changing it gives every file of everybody a new name. Never do it without a new record version.
- Never write a stamp from the PC's clock directly: `Clock::next`.
- What comes from the account is not trusted: names (`good_name`), covers (`good_cover`), lengths, sizes (`batch::PLAIN`: a small batch must not become gigabytes), the page opened by "Add" (https only).
- A batch of a later version (`Bad::Later`) or a sealed one stops the reading there (`State::later`): nothing is packed then, so that nothing we do not understand is lost.
- `Fail::SignedOut` never removes music: the app says it and works on.
- `Session` prints as `Session(..)`: keep it so. Tokens are in headers only, never in an address or a log.
- Limits (bytes for a person, batches, devices) live in the database (`services/account/supabase/migrations`), not here.
