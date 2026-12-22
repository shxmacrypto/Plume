# suite: each app's own version and updating one app

Read this when you change the version shown on a card, the "1.10.0 available" pill, the card's Update button, or the
sentence of the update card that lists what a release brings.

Code: `src/versions.rs` (since 2.0.0). Format of `apps.json`: [../../crates/plume-update/internals-catalog.md](../../crates/plume-update/internals-catalog.md).

## Three sources (`versions::State`, field `Hub::versions`)

| Field | Read from | When |
|---|---|---|
| `installed[i]` | `plume_update::file_version(app.exe())` (version information of the installed program) | every `refresh()` (window open, active, after any install) |
| `kept[i]` | the kept installer's `PlumeSetup.exe --list` (`read_kept`) | in a thread, when the installer's (size, modified time) changed (`kept_of`), not while reading or installing |
| `release` | `(tag, Option<Catalog>)` of the latest release newer than this hub | each `check()` |

`read_kept` runs the listing only when the kept installer's own version information equals `SUITE_VERSION` (2.0.0 and
later installers say each program's version), with `CREATE_NO_WINDOW`; the listing must parse, be `intact` and of
version `SUITE_VERSION`. `kept_versions` takes each program's `version` field (`repair_core::Listing`). After one app
was updated from a release, the kept installer is the new one, so the others can be updated from it without a
download.

## The offer (`offer(installed, kept, published)`)

- Nothing when the app is not installed or its version is unreadable.
- Only versions newer than the installed one count (never down).
- Kept and published both newer: the kept installer wins unless the published one is newer than it.
- Returns `Offer { version, source: Source::Kept | Source::Release }`.

`Hub::app_offer(i)` takes `published` from `release`'s catalog entry for the app's key.

## On the page

- The app's menu starts with its name and installed version. With an offer, its tile (`list.rs`, `paint_tile`) and its
  menu have "Update" and the new version (`Id::AppUpdate(i)`; the tile says "Updating…" meanwhile), usable when
  `offer_ready`: nothing installs and the source is Kept, or the source is Release and `upd` is `Available`.
- Offers from the kept installer alone also give a line of the top card, "Update everything" (`Id::UpdateKept`,
  `update_kept`): one `--update <key>` after the other (`updates`, `next_update`), stopped by a failure.
- `release_line()`: under "Plume Suite {v} is available": "New versions: {apps}. Open apps take theirs when you
  restart them." with `list_line` ("Music 1.10.0, Cut 1.9.1": short names, card order, installed apps with a readable
  version that the catalog has newer); "Your apps stay as they are: only Plume Suite itself is updated." when the list
  is empty; the old sentence `s.available_sub` when the release has no `apps.json`.

## Updating one app (`update_app(i)`)

- `Source::Release`: only while `upd` is `Available`; sets `versions.updating = Some(i)` and calls
  `update_apps(vec![key])`: the new release's installer is downloaded and checked, then run `--update <key>`, which
  updates Plume Suite and that app only; the hub then restarts as for a full update
  ([internals-install-and-update.md](internals-install-and-update.md)).
- `Source::Kept`: takes the installer turn, thread `apps::run_setup(&["--update", key])` (no download, the hub is not
  replaced). Back: `updating = None`, `refresh()`, `stale_check()` (an open app keeps its old program until it
  restarts), toast on failure (`s.failed`, `s.missing_setup`).

Test hook: `{"cmd":"versions"}` returns `versions_json()` (installed, kept, release tag and app versions, offers,
line, updating); `{"cmd":"app-update","app":i}` clicks an app's Update.

## The tools command needs a version too

`tools::knows_the_command`: apps older than `SINCE` = `1.9.1` do not know `--install-tools` (they would open a
window); no readable version (a development build) is assumed to know it.
