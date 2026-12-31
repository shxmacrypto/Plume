# plume-update: traps and invariants

Read this before changing anything in this crate: what must stay true and why.

1. **Never compare the suite's tag with an app's own version.** Since 2.0.0 an app's version (`VERSION`) is not the
   suite's (`SUITE_VERSION`). An app is out of date only when `apps.json` of the latest release says so; no
   `apps.json` means no offer (code comment in `newer_release`; test `an_app_compares_its_own_version_with_the_release_list`).
2. **Do not put the `VS_FIXEDFILEINFO` signature in a constant.** `signature()` builds it at run time; published
   hubs search a program for the first match, so a constant copy earlier in the installer would be read as its
   version (comment on `signature`).
3. **The update check uses the HTML redirect, not the API** (`latest_tag`), because anonymous API calls are
   rate-limited and the API fails first when GitHub is overloaded (comment). The API is only asked when an update
   starts, and its answer is cached 30 minutes for "Try again".
4. **The installer's file name comes from the tag**: `download` refuses any tag `clean_version` does not accept, before
   any request, so a tag cannot name a path (test).
5. **Only trusted URLs are downloaded**: the installer and its `.sha256` must be under
   `https://github.com/<REPO>/releases/download/` or the local test origin; the video's redirects are checked one by
   one (`redirect_ok`); the what's new files use no redirect at all.
6. **`PLUME_UPDATE_FEED` must stay local only.** `local()` is strict on purpose (user-info tricks such as
   `127.0.0.1:1@host` are refused); a published build honours the variable, so loosening it would let anything that
   sets an environment variable redirect updates.
7. **WinINet resends POSTs by itself** when the server drops the connection before answering; there is no flag to stop
   it. Callers that must act once put an id in the body (comment on `http_post`).
8. **WinINet's receive limit counts in 4-second steps**: a 1 s limit waits 4 s; 30 s waits 32 s (comments and tests).
9. **Network tests run one at a time** (`one_at_a_time`), or WinINet's per-server connection limit makes them wait.
10. **The tools lock must be `FILE_FLAG_DELETE_ON_CLOSE` with no sharing**: that is what frees it when a program
    crashes. A lock taken twice by the same thread goes through (`HELD`); another thread of the same process waits.
11. **`--install-tools --hub` stops only between two writes** (`writing()`), so a tool is never left half-written by
    the hub closing.
12. **A tool is replaced by renames, never written over** (`tools::renew`): another app may be running it. The old one
    keeps running under its new name and is deleted at a later call.
13. The SHA-256 protects against a damaged or swapped download, not against a compromised release: the expected hash
    comes from the same GitHub release (its `digest` field or `PlumeSetup.exe.sha256`). Nothing checks an Authenticode
    signature (not established that one exists).
