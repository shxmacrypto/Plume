# plume-update: `apps.json`, each app's version in a release

Read this when you change the per-app versions of a release, how an app decides it is out of date, or the format of
`apps.json`.

Code: `src/catalog.rs`. Written by build.ps1 and uploaded by release.ps1 next to `PlumeSetup.exe` since 2.0.0 (module
comment; those scripts are documented in the tools area).

## Format (`FORMAT` = 1)

```json
{"format":1,"suite":"2.0.0","apps":{"web":{"version":"1.10.0","exe":"plume.exe","size":7340032,"sha256":"…"}}}
```

| Field | Rule in `Catalog::parse` | On failure |
|---|---|---|
| whole file | at most `MAX_BYTES` = 64 KiB (the real one is under 4 KB), UTF-8, a JSON object | whole file refused |
| `format` | must be the number 1 (`"1"` refused) | refused |
| `suite` | `plain_version` and equal to the tag without its `v` | `"apps.json is for X, not for Y"` |
| `apps` | an object | refused |
| `apps.<key>` with a key not in `KEYS` | skipped (an app added later) | none |
| `version` | `plain_version`: exactly `a.b.c`, each 1-5 digits | `"apps.json: the entry of <key> is wrong"`, whole file refused |
| `size` | integer 1 ..= 64 MiB | same |
| `sha256` | 64 hex characters; stored lower-case | same |
| any other field (`exe`, `signed`…) | ignored | none |

Rule: anything wrong in what this version knows refuses the whole file, as if it were missing; never half-read.

## The keys

`KEYS: [(&str, &str); 22]`: (key, program) in the hub's order: web `plume.exe`, fex, mail, viewer, music, drop,
launcher, passwords, media, task, clean, backup, clipboard, pdf, calendar, convert, notepad, cut, create, boost, snap,
replay (each `plume-<key>.exe`). The key is also the installer's command-line name (`--install music`). `key_of_exe(name)` maps a
program file name (case ignored) to its key; `plume-suite.exe` and `PlumeSetup.exe` give None. A test checks every key
and program also appears in `startup.rs`'s table.

## Reading it

- `url(tag)`: `<release_base(tag)>/apps.json`; None when the tag is not a clean version.
- `fetch(tag) -> Result<Option<Catalog>, String>`: `get_small` with `NET` limits and `MAX_BYTES`. HTTP 404 → `Ok(None)`
  (a release before 2.0.0); other network errors → `Err`; parse errors → `Err`.
- `Catalog::newer_for(key, own)`: `Some(version)` only if the key is present and `crate::newer(version, own)`. Never
  down.

## Who uses it

- Apps: `newer_release()` / `app_release()` in `src/lib.rs` (their own "Update" button). Missing or broken file: no
  offer.
- The hub: `apps/suite/src/versions.rs` (`fetch_release`, `brings`, the card's version pill). See
  [../../apps/suite/internals-versions.md](../../apps/suite/internals-versions.md).
- The `sha256` and `size` fields are parsed but nothing in this crate or the hub checks a program against them (the
  installer's own checks are documented in the launcher area).
