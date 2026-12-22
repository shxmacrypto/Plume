# plume-update: finding a release, downloading the installer, checking its SHA-256

Read this when you change how an update is found or downloaded, the network time limits, the retry rule, or which
addresses are trusted.

All of it is in `src/lib.rs`. Network: WinINet (`InternetOpenW` with `INTERNET_OPEN_TYPE_PRECONFIG`, so Windows' proxy
settings apply). User-Agent `Plume/<VERSION>` (the running program's own version). Every request has
`INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES`.

## The feed and the local test server

- `REPO` (const): the GitHub repository `owner/name`. release.ps1 rewrites it (comment in code).
- `feed()`: `PLUME_UPDATE_FEED` when `local()` accepts it, else `https://api.github.com/repos/<REPO>/releases/latest`.
- `local(u)`: true only for `http://127.0.0.1:<port>/…` or `http://localhost:<port>/…`, port all digits and a valid
  `u16`, a `/` after it. `127.0.0.1:1@host`, `127.0.0.1.evil`, `https://127.0.0.1…`, no path: refused. A test
  (`local_feed_is_this_pc_only`) asks `InternetCrackUrlW` that every accepted address really points to this PC.
- `origin(u)`: `scheme://host:port` (first three `/`-parts).
- `trusted(url, feed)`: with a local feed, the URL must start with `<origin(feed)>/`; else it must start (case
  ignored) with `https://github.com/<REPO>/releases/download/`.

## Two ways to learn the latest release

| Function | Request | Used by | Why |
|---|---|---|---|
| `latest_tag()` | `GET <home>/releases/latest` without auto-redirect, then follows `Location` itself (`find_tag`, at most 4 hops) until a URL starting with `<home>/releases/tag/` | start-up check (`--startup`), the hub's check, an app's `newer_release` | GitHub's HTML redirect is light and is not rate-limited like the API. `<home>` = `https://github.com/<REPO>` or the local server origin |
| `latest()` | `GET feed()` JSON (API) | only when the update really starts (`ui.rs` `update_apps`) | needs the asset list and digests |
| `latest_cached()` | `latest()` reused for `FRESH` = 30 min | "Try again" after a failed download | the API fails first when GitHub is overloaded |

`tag_in(url, prefix)`: prefix compared without case; the tag is the next path part, cut at `?`, `#`, `/`; only ASCII
letters, digits and `._+-` allowed, else None. No tag after 4 hops or a page that does not move: error
`"no published release found"`. A relative `Location` (`/x`) is joined to `origin(url)`.

`fetch_latest()` reads `tag_name` (empty: `"no release"`), `html_url`, `assets[]`. The asset named `ASSET`
(`"PlumeSetup.exe"`, case ignored) becomes `Asset { url: browser_download_url, size, digest: "digest" field,
sha_url }` only when `trusted(url)`. `sha_url` is the `PlumeSetup.exe.sha256` asset's URL, kept only when trusted
(else empty). No trusted installer: `Release.asset` is None (the hub then fails with `"no installer in this release"`).

`release_asset(version)`: the installer of a given version without asking the API:
`<release_base>/PlumeSetup.exe`, `sha_url` = same + `.sha256`, `size` 0, no digest. `release_base(v)` =
`https://github.com/<REPO>/releases/download/v<v>` (or `<origin>/releases/download/v<v>` locally); None when
`whatsnew::clean_version` refuses `v`. Used by Repair's "Download it again".

## Version comparison

`ver(v)`: strip leading `v`/`V`, split on `.`, `-`, `+`, take three numbers (non-numbers count 0). `newer(a, b)` =
`ver(a) > ver(b)` as tuples, so `1.10.0` is newer than `1.9.9`. Pre-release text is ignored (`1.3.0-beta` = `1.3.0`).

## Download and check (`download`)

1. `whatsnew::clean_version(tag)` must accept the tag, else `"the release has no valid version number"` before any
   request (the file name comes from it; test `a_tag_that_is_not_a_version_never_names_the_file`).
2. `expected_sha(asset)`: GitHub's `digest` when it is `sha256:` + 64 hex; else the first word of the `.sha256` file
   when it is 64 hex; else `"no SHA-256 published for the installer"`. Lower-cased.
3. `get(url)` with progress: percent `n*100/size` reported when it changes or at least every second while bytes come
   (the UI can tell slow from stuck). `size == 0` (from `release_asset`): no percent at all, never a made-up one.
4. SHA-256 of the whole body (in memory, max `MAX` = 64 MiB) compared to the expected one. Mismatch: clears the 30-min
   cache (`LAST`) so the next try asks GitHub again, error `"the download is damaged (SHA-256 mismatch)"`.
5. Writes `<dir>/PlumeSetup-<version>.exe` through `place::write_file` (flushed to the disk, whole or not at all) and returns that path. Nothing is written before the check passes.

`install(setup)` = `install_apps(setup, &[])`. `install_apps(setup, keys)` runs `<setup> --update <keys…>` and waits;
exit code other than 0 and 3 (`EXIT_REGISTRATION`: the programs are in place, a shortcut or the entry in Windows' settings is not): `"the installer failed (code N)"`. `run_installer(setup, args)` gives the code itself, without a console window; a file that an antivirus still holds is tried again for a few seconds. An installer older than 2.0.0 ignores the keys and updates
everything ("never less than asked").

## Putting a program in place (`src/place.rs`)

Standard library only: the installer (`launcher/`) compiles the same file by path. `write_file(path, bytes)` → `Put::{Same, New, Open}`: `.new` next to it, flushed, renamed over the target in one step; Windows refuses while the program runs → the running one set aside as `.old`…`.old9` first, put back if the rest fails; a held file is tried again for 3 s. `recover(dir, names)`: after a cut, a missing program comes back from its `.new` (if `whole`) or `.old*`. `needed(old)`: this `.old` is the only copy of its program, never delete it. `waiting(dir)`: what `recover` would do. `lock_name(dir)`: the name of the installer's mutex, so that nothing tidies the folder while one runs.

## GET: limits and retry

- `NET` (`Limits`): connect 15,000 ms, send 30,000 ms, receive 30,000 ms, pause before retry 2 s. Set on the session
  handle, so they also apply to GitHub's redirects. WinINet rounds the receive limit up to steps of 4 s: a silent
  server is dropped after 32 s, 66 s with the retry (comment).
- `TRIES` = 2: one try plus one retry, only when `Fail::transient()`: HTTP 500-599, `Timeout`, `Dropped`. 404, 403
  (rate limit), 429, no network: no retry.
- `Fail::wininet(code)`: `ERROR_INTERNET_TIMEOUT` → Timeout; connection aborted/reset or invalid server response →
  Dropped; name not resolved → `"no internet connection"`; cannot connect → `"could not connect to the server"`;
  other → `"network error N"`. Display: `"server error (HTTP N)"` for 5xx, `"HTTP N"`, `"the server did not answer in
  time"`, `"the connection was interrupted"`.
- `get_once`: status must be 200 (none: Dropped); `Content-Length` above the max: `"download too large"`; reads 16 KiB
  blocks, refuses as soon as the total passes the max; fewer bytes than announced: Dropped (then retried).
- `get_small(url, lim, max)`: same with a small max (`apps.json`, `catalog::MAX_BYTES`).
- `http_get(url)`: plain GET for other app features (comment names password leak checks and weather).

## POST (`http_post`)

`http_post(url, body, content_type, agent, limit_ms) -> Result<Posted, PostFail>`. `split_url` accepts `http`/`https`,
optional port, refuses a host with `@` or space. Same `limit_ms` for connect, send and receive. Flags add
`INTERNET_FLAG_NO_AUTO_REDIRECT` and `INTERNET_FLAG_SECURE` for https. Headers `Content-Type` and
`Accept: application/json`. Reads at most about 64 KB of answer. `PostFail::Offline` for name not resolved, cannot
connect, 12157 (secure channel); `Timeout`; `Other`. It never retries itself, but WinINet may resend the same request
up to three times when the server drops the connection before answering; a server that must act once must recognise
repeats by an id in the body (the hub's report relay does). Status codes (429…) are returned as `Posted`, not errors.

## For the apps

- `install_dir()`: `%LOCALAPPDATA%\Programs\Plume` (temp dir if the variable is missing).
- `should_check()`: true with a local `PLUME_UPDATE_FEED`, or when the running exe's folder equals `install_dir()`
  (case ignored, trailing `\` ignored). A development build never checks.
- `newer_release()`: key from the exe name (`catalog::key_of_exe`), own `VERSION`, then `app_release`.
- `app_release(key, own)`: `latest_tag()` then `catalog::fetch(tag)`; `newer` is Some only when the release's
  `apps.json` names a newer version for that key. Missing or broken `apps.json`: None (never an endless offer:
  comparing the suite's tag with an app's own version would always say "newer").
- `open_suite_update()`: runs `plume-suite.exe --update-now` from the install folder; without the hub, opens
  `https://github.com/<REPO>/releases/latest` with `explorer`.
