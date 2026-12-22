# global: the "what's new" screen (docs/whatsnew)

Read this when you prepare the pictures, texts or video shown by Plume Suite after an update, or change the code that reads them.

Human guide with examples: `docs/whatsnew/README.md` (it agrees with the code on every limit checked below).

## Who reads it, and how

Only Plume Suite (`apps/suite/src/news.rs`, shown by `apps/suite/src/screen.rs` and `apps/suite/src/video_slide.rs`; fetched through `crates/plume-update/src/whatsnew.rs`). It is decoration: nothing here chooses, downloads or checks the installer.

- Address of every file: `https://raw.githubusercontent.com/<repo>/v<version>/docs/whatsnew/<version>/<file>` (`whatsnew::address`), so the folder is read **at the tag**: it must be committed before the tag is pushed. Redirections refused; per-file time limit 20 s; manifest at most `MANIFEST_MAX` = 64 KiB.
- The version must pass `whatsnew::clean_version` (2 to 4 numbers of at most 5 digits, optional `v`).
- Files are kept on the PC in `%LOCALAPPDATA%\Plume\Suite\whatsnew\<version>\`; folders of other versions are removed except the current one and `plume_update::SUITE_VERSION` (`news::clean`).
- No manifest: the release notes from GitHub (at most `MAX_NOTES` = 8000 chars, Markdown made plain) are shown instead, kept as `notes.txt`.
- **What you missed**: someone who skipped versions also sees the titles and sentences of the versions in between, newest first, at most `MAX_MISSED` = 8; the list of folders comes from one GitHub API call at the shown version's tag (`whatsnew::versions`), each manifest read at its own tag, pictures never downloaded, time budget 15 s. So **keep every folder of every version** (`AGENTS.md` rule 7).

## `whatsnew.json`

```json
{"schema": 1, "version": "2.0.0", "apps": ["web", "music"],
 "items": [{"app": "suite", "title": {"en": "...", "fr": "..."}, "text": {"en": "...", "fr": "..."},
            "picture": {"dark": "versions-dark.jpg", "light": "versions-light.jpg"}}],
 "video": {"file": "whatsnew-2-0-0.mp4", "poster": {"dark": "video-dark.jpg", "light": "video-light.jpg"},
           "title": {"en": "...", "fr": "..."}, "text": {"en": "...", "fr": "..."}}}
```

Checked by `news::parse`:

| Field | Rule (code) |
|---|---|
| `schema` | must be 1, else "unknown schema" (keep 1 even with a video: Plume Suite 1.8.1 and older read only `schema`, `version`, `apps`, `items`) |
| `version` | must equal the version asked, else refused |
| `items` | at most `MAX_ITEMS` = 12 kept, in order; an item whose English title is empty is skipped; no item left: refused |
| `title` | English and French, cut to `MAX_TITLE` = 80 chars |
| `text` | English and French, cut to `MAX_TEXT` = 240 chars |
| `app` | an app key or `suite`; its logo stands by the title |
| `picture` | one name (both themes) or `{"dark", "light"}`; a name must pass `whatsnew::picture_name`: stem of 1 to 60 chars `[a-z0-9_-]`, extension `png`, `jpg` or `jpeg` (no WebP: some PCs need a Store extension) |
| `apps` | keys shown with their logos (at most 64 read, duplicates removed); empty: the apps of the items |
| `video.file` | `whatsnew::video_name`: `[a-z0-9_-]{1,60}` + `.mp4`; a bad name means no video slide, items still shown |

Pictures (`news::check_picture`, `news::header`): PNG or JPEG read from their header; at most `PICTURE_MAX` = 2 MiB each and `TOTAL_MAX` = 12 MiB per version; refused when wider than `MAX_W` = 2560, higher than `MAX_H` = 1600, or a side under `MIN_SIDE` = 32. Make them 1600 x 900 (16:9; another shape is cropped around its middle); the test requires 16:9.

## The video

- Not in git (`.gitignore`), uploaded by `release.ps1` as a release asset next to `PlumeSetup.exe` (`release.md`). Address: `https://github.com/<repo>/releases/download/v<version>/<file>`; only GitHub's hosts are followed (at most `VIDEO_HOPS` = 3 hops).
- Downloaded only when the person clicks Play; at most `VIDEO_MAX` = 128 MiB, 10 minutes, given up after 16 s without data. The MP4 box structure is checked (`news::mp4_check`: known brands, at most 4096 boxes) before Media Foundation reads it.
- Use MP4 H.264 + AAC, 1920 x 1080, `-movflags +faststart` (README; HEVC, VP9, AV1 need Store extensions on many PCs).

## Steps for a version

1. Make `docs/whatsnew/<version>/whatsnew.json` and its pictures (dark and light when the window has a theme).
2. `cargo test -p plume-suite published_sample`: every folder: both languages, app keys, accepted pictures at 16:9, video name, posters, and the video file when present.
3. Commit before the tag (`release.ps1` commits everything, then tags).
