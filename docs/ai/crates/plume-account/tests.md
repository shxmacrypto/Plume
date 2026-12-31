# plume-account: tests

Read this when you run or add tests of the account.

| Command | What |
|---|---|
| `cargo test -p plume-account` | this crate |
| `npm ci` once, then `npm test`, in `services/account` | the database (a real Postgres in memory, two people who try each other's data on every table and call), the function that deletes an account, the page's module, the false server |

| Subject | File |
|---|---|
| the shared examples: packing, places, tags, clock, two values of one field | `tests/vectors.rs` with `services/account/test/vectors.json` |
| three devices, thousands of random steps (offline, cut before and after the answer, wrong clocks, old copies of the library, packing), which must all end equal | `tests/devices.rs` `three_devices_end_the_same` |
| what each action becomes on the other device: removals, moves, a file and a video of the same song, history on and off | `tests/devices.rs` |
| the client against the false server: sign-in with PKCE, a token that ends, devices, deletion | `tests/server.rs` (needs node and `services/account/node_modules`, else it says so and passes) |

The false server: `node services/account/test/fake.mjs [port]` prints its address and key and ends with its standard input. `/fake/person`, `/fake/say`, `/fake/providers` and `/fake/seen` play the person, a failure, the sign-ins offered, and tell what was asked. `node test/peer.mjs <url> <key> <e-mail> [like|unlike|list …]` is another device of the same person, with the page's own code.

**No test may ever contact a real project.** A test build of Plume Music only knows `PLUME_ACCOUNT_TEST_URL`, and only on 127.0.0.1.
