# plume-update: card

Read this first for anything about updates, release downloads, own versions, `apps.json`, the tools lock or the
what's new downloads.

Library crate `plume-update` (`crates/plume-update`), used by the hub and nearly every app. No window, no thread of
its own (the tools command starts one stdin watcher with `--hub`); callers run its blocking calls on their threads.
Network through WinINet with Windows' proxy settings.

| To change | Open | Read |
|---|---|---|
| how a newer release is found, time limits, retries | `src/lib.rs` (`latest_tag`, `NET`, `TRIES`, `with_retry`) | [internals-download-and-hash.md](internals-download-and-hash.md) |
| the installer download and SHA-256 check | `src/lib.rs` (`download`, `expected_sha`, `trusted`) | [internals-download-and-hash.md](internals-download-and-hash.md) |
| an app's own version, or reading a program's version | `src/lib.rs` (`VERSION`, `file_version`, `resource_range`) | [internals-own-version.md](internals-own-version.md) |
| per-app versions of a release | `src/catalog.rs` (`Catalog::parse`, `KEYS`) | [internals-catalog.md](internals-catalog.md) |
| which Run value each program writes | `src/startup.rs` (`STARTERS`) | [internals-own-version.md](internals-own-version.md) |
| FFmpeg/yt-dlp lock, `--install-tools`, an older tool replaced, QuickJS-NG's pin | `src/tools.rs` | [internals-tools.md](internals-tools.md) |
| what's new files, video download, limits | `src/whatsnew.rs` | [internals-whatsnew-fetch.md](internals-whatsnew-fetch.md) |
| POST to a server | `src/lib.rs` (`http_post`) | [internals-download-and-hash.md](internals-download-and-hash.md) |

Other files: [interfaces.md](interfaces.md) (public items, addresses, env vars), [tests.md](tests.md),
[traps.md](traps.md). The hub side of updates: [../../apps/suite/README.md](../../apps/suite/README.md).

Worst traps:
1. Never compare `SUITE_VERSION` with an app's `VERSION`; only `apps.json` says an app is out of date.
2. Never write the `0xFEEF04BD` signature bytes as a constant (`signature()`).
3. Keep `local()` strict: `PLUME_UPDATE_FEED` works in published builds.
4. A tag must pass `whatsnew::clean_version` before it names a file or an address.
5. Network unit tests must take `tests::one_at_a_time()`.
