# plume-update: fetching what is new (manifest, pictures, notes, video)

Read this when you change where the what's new screen gets its files, their size and time limits, or the video
download.

Code: `src/whatsnew.rs`. Decoration only: nothing here chooses, downloads or checks the installer. Addresses are built
here from a clean version and a checked file name, never read from a file. Parsing and drawing are in the hub
(`apps/suite/src/news.rs`, see [../../apps/suite/internals-whatsnew.md](../../apps/suite/internals-whatsnew.md)).

## Names

- `clean_version(tag)`: strip one leading `v`/`V`; 2 to 4 parts, each 1-5 ASCII digits; else None. Used everywhere a
  version ends up in an address or a folder name (also by `download` and `release_base`).
- `picture_name(n)`: stem 1-60 chars of `a-z0-9-_`, extension exactly `png`, `jpg` or `jpeg` (no WebP: needs a Store
  codec on some PCs; no upper case).
- `video_name(n)`: stem 1-60 chars of `a-z0-9-_`, then `.mp4`.

## Addresses

| Function | Address (GitHub) | Local test server (`PLUME_UPDATE_FEED`) |
|---|---|---|
| `address(version, file)` | `https://raw.githubusercontent.com/<REPO>/v<v>/docs/whatsnew/<v>/<file>` | `<origin>/raw/<REPO>/v<v>/docs/whatsnew/<v>/<file>` |
| `video_address(version, file)` | `https://github.com/<REPO>/releases/download/v<v>/<file>` | `<origin>/releases/download/v<v>/<file>` |
| `notes(version)` | `https://api.github.com/repos/<REPO>/releases/tags/v<v>` (`body` field) | `<origin>/releases/tags/v<v>` |
| `versions(version)` | `https://api.github.com/repos/<REPO>/contents/docs/whatsnew?ref=v<v>` | `<origin>/contents/docs/whatsnew?ref=v<v>` |
| `release_page(version)` | `https://github.com/<REPO>/releases/tag/v<v>` | same |
| `notes_page(version)` | `NOTES` + `#v<v>`; `NOTES` = `https://plumeweb.netlify.app/notes` | same |

`address` and `video_address` require the version to be given without `v` (`clean_version(v) == v`); `file` must be
`MANIFEST` (`whatsnew.json`) or a picture name. `test_feed()`: a local feed is set (the hub then notes links instead of
opening them).

## Limits (no retry, no redirect)

`capped(url, lim, max, per_file)`: one GET with `INTERNET_FLAG_NO_AUTO_REDIRECT` (a 302 is an error `"HTTP 302"`),
status 200, announced size ≤ max, reads only what `InternetQueryDataAvailable` says is there (a read never waits
longer than the receive limit), stops past `max` (`"file too large"`) or past `per_file` (Timeout), fewer bytes than
announced = Dropped.

| Constant | Value |
|---|---|
| `LIMITS` | connect, send, receive 8,000 ms; no retry |
| `PER_FILE` | 20 s per file, even when it trickles |
| `MANIFEST_MAX` | 64 KiB |
| `PICTURE_MAX` | 2 MiB per picture |
| `TOTAL_MAX` | 12 MiB for all pictures of a version (enforced by the hub's loader) |
| `NOTES_MAX` | 512 KiB (API answer) |
| `LIST_MAX` | 1 MiB (folder list; at most 1000 entries kept) |

`folders(body)`: entries with `type == "dir"` whose `name` is already a clean version (`v1.4.0`, `../x` dropped).

## The video of a version

`video(version, name, max, to, progress) -> Result<u64, VideoFail>`: downloads a release asset into the file `to`.
- `VIDEO_MAX` = 128 MiB (also the cap for `max`); `VIDEO_TIME` = 10 min total; `VIDEO_LIMITS`: connect/send
  8,000 ms, receive 16,000 ms (nothing for 16 s: given up).
- Redirects followed by hand, at most `VIDEO_HOPS` = 3. Each target must pass `redirect_ok`: https only, port none
  or 443, no `@` or `\`, host `github.com` or `*.githubusercontent.com`; with a local feed only the same origin. A
  relative `Location` (not `//`) is joined to the current origin.
- Announced size above `max` or bytes past it: `VideoFail::TooLarge`. `progress(got, announced)` returning false:
  `Cancelled`. Anything else (404, cut, too slow, refused redirect, disk): `Other(text)`.
- On any error the file `to` is removed (`video_from`).
