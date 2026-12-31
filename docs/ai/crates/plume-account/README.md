# plume-account: card

Read this first for anything about the Plume account: signing in, what is kept online, how two devices end up the same.

Library crate `plume-account` (`crates/plume-account`), used by Plume Music only for now. No window, no thread, no file but the one the app names, no network of its own (the app gives a `Net`). The server is a Supabase project: `services/account` (database, one function, the protocol, the owner's steps). The same protocol is spoken by the web page with `services/account/client/plume-library.mjs`: **both follow `services/account/PROTOCOL.md`, and `test/vectors.json` holds examples both must read and write the same**.

| To change | Open | Read |
|---|---|---|
| a record, two values of one field, the clock | `src/merge.rs` (`Doc`, `Clock`, `merge`) | [internals-merge.md](internals-merge.md) |
| songs, playlists, their order, the history: from a library to records and back | `src/music.rs` (`View`, `round`, `plays`) | [internals-merge.md](internals-merge.md) |
| places in a list | `src/order.rs` (`between`, `run`) | [internals-merge.md](internals-merge.md) |
| how records are packed | `src/batch.rs` (`pack`, `unpack`) | `services/account/PROTOCOL.md` |
| one exchange, packing old batches, the state file | `src/store.rs` (`State`) | [internals-merge.md](internals-merge.md) |
| signing in, devices, errors of the server | `src/client.rs` (`Client`, `Fail`) | `services/account/PROTOCOL.md` |
| the pages in Plume Music | `apps/music/src/account/`, `apps/music/src/ui/account.rs` | [music: internals-account.md](../../apps/music/internals-account.md) |

Other files: [tests.md](tests.md), [traps.md](traps.md).

Worst traps:
1. The account is never needed: an app works the same without it, and nothing is asked of the server while nobody is signed in.
2. A refresh token serves once: the new one is written (`keep`) before the new access token is used, and one thing is asked at a time.
3. The state is saved **after** the library, never before, with the number (`mark`) the library carries.
4. It is not end-to-end encrypted. No text may say or suggest that the server cannot read it.
