# plume-update: public API, addresses, environment variables

Read this when you call this crate from an app or the hub, or need to know what it contacts and which variable
redirects it.

## Public items

| Item | File | Returns / does |
|---|---|---|
| `REPO`, `ASSET` (`"PlumeSetup.exe"`), `SUITE_VERSION`, `VERSION` | `src/lib.rs` | constants (see internals-own-version.md) |
| `file_version(path)`, `exe_version(bytes)`, `fixed_file_version(bytes)` | `src/lib.rs` | `Option<String>` "a.b.c" |
| `latest_tag()` | `src/lib.rs` | `Result<(tag, page_url), String>` |
| `latest()`, `latest_cached()` | `src/lib.rs` | `Result<Release, String>` (`Release { tag, page, asset: Option<Asset> }`, `Asset { url, size, .. }`) |
| `newer(tag, current)` | `src/lib.rs` | numeric a.b.c comparison |
| `release_asset(version)` | `src/lib.rs` | `Option<Asset>` of a given version |
| `download(asset, tag, dir, progress)` | `src/lib.rs` | `Result<PathBuf, String>`: `dir\PlumeSetup-<v>.exe`, SHA-256 checked |
| `install(setup)`, `install_apps(setup, keys)`, `run_installer(setup, args)`, `EXIT_REGISTRATION` | `src/lib.rs` | runs `setup --update [keys]`, or any switch, waits |
| `place::{Put, write_file, recover, needed, whole, waiting, lock_name}` | `src/place.rs` | a program put in place, whatever interrupts it ([internals-download-and-hash.md](internals-download-and-hash.md)); also compiled into the installer |
| `sha256_hex(bytes)` | `src/lib.rs` | lower-case hex |
| `http_get(url)` | `src/lib.rs` | GET with the update limits and retry |
| `http_post(url, body, content_type, agent, limit_ms)` | `src/lib.rs` | `Result<Posted { status, body }, PostFail>` |
| `install_dir()`, `should_check()`, `newer_release()`, `app_release(key, own)`, `open_suite_update()` | `src/lib.rs` | helpers for apps |
| `catalog::{FILE, MAX_BYTES, FORMAT, KEYS, key_of_exe, plain_version, Catalog, Entry, url, fetch}` | `src/catalog.rs` | `apps.json` |
| `startup::{Starter, STARTERS, by_name, by_key}` | `src/startup.rs` | Run-key table |
| `tools::{try_lock, lock, busy, writing, command, parse, renew, metered, Pinned, QUICKJS, Tool, Fetch, Fail, Line, disk, EXIT_*}` | `src/tools.rs` | tools protocol |
| `whatsnew::{clean_version, picture_name, video_name, address, video_address, file, notes, versions, video, release_page, notes_page, test_feed, NOTES, MANIFEST, MANIFEST_MAX, PICTURE_MAX, TOTAL_MAX, VIDEO_MAX, VideoFail}` | `src/whatsnew.rs` | what's new files |

Users: the hub (`apps/suite`) and almost every app crate (their Cargo.toml lists `plume-update`): version display,
"Update" button, tools, `http_get`/`http_post`.

## Addresses contacted

| Address | When | Function |
|---|---|---|
| `https://github.com/<REPO>/releases/latest` (and its redirect to `/releases/tag/<tag>`) | every update check | `latest_tag` |
| `https://api.github.com/repos/<REPO>/releases/latest` | an update actually starts | `latest` |
| `https://github.com/<REPO>/releases/download/<tag>/PlumeSetup.exe` and `.sha256` (and GitHub's CDN after redirects, followed by WinINet) | download | `download` |
| `https://github.com/<REPO>/releases/download/v<v>/apps.json` | after a newer tag is found | `catalog::fetch` |
| `https://raw.githubusercontent.com/<REPO>/v<v>/docs/whatsnew/<v>/…` | what's new screen | `whatsnew::file` |
| `https://api.github.com/repos/<REPO>/releases/tags/v<v>` | no manifest: release notes | `whatsnew::notes` |
| `https://api.github.com/repos/<REPO>/contents/docs/whatsnew?ref=v<v>` | "What you missed" | `whatsnew::versions` |
| `https://github.com/<REPO>/releases/download/v<v>/<name>.mp4` then `*.githubusercontent.com` | the person plays the video | `whatsnew::video` |
| `https://plumeweb.netlify.app/notes#v<v>` | opened in the browser by the hub | `whatsnew::notes_page` |

`<REPO>` is the `REPO` constant. Any other URL is passed in by the caller (`http_get`, `http_post`).

## Environment variables

| Variable | Read by | Effect |
|---|---|---|
| `PLUME_UPDATE_FEED` | `feed`, `should_check`, `whatsnew::test_feed` | a `local()` address (`http://127.0.0.1:<port>/…` or `localhost`) replaces GitHub for everything above; anything else is ignored |
| `PLUME_TEST_VERSION` | build time (`option_env!`) | replaces `SUITE_VERSION`; tests only |
| `LOCALAPPDATA` | `install_dir` | install folder base |
| `PLUME_TOOLS_TEST_HOLD` | unit test child only | folder whose lock the child holds |

## Command line handled here

`--install-tools [--check] [--hub]` through `tools::command` (each app calls it first in `main`). Lines and exit
codes: [internals-tools.md](internals-tools.md). The installer flags this crate passes: `--update [keys]`.

## Cargo

Dependencies: `serde_json`, `sha2`, `windows` 0.61 (`Win32_Foundation`, `Win32_Networking_WinInet`); dev:
`Win32_Networking_WinHttp` (for `InternetCrackUrlW` in a test). No features.
