# crates/plume-defaults: traps and invariants
Read this before changing what an app claims, or the way keys are written or removed.

## Invariants

- **Never write `UserChoice`.** Since Windows 8 it is protected by a hash; a program can only offer itself, then send the user to Windows' Default apps page where "Set default" (Windows 11 23H2 and later) applies every declared type (crate doc comment in `src/lib.rs`). Test `media_plan` fails if a plan key contains `UserChoice` or `FileExts`.
- **Per user only.** Every key is under HKCU; no administrator rights. The Notepad replacement of Windows Notepad (IFEO, HKLM) is Plume Notepad's own business, not this crate's.
- **Unregister removes only what register wrote.** Shared keys (`Software\Classes\.<ext>`, `OpenWithProgids`, `Software\Plume`) are dropped only when empty (`Op::DropIfEmpty`). Do not turn them into `DropTree`.
- **No extension claimed by two apps** (`specs_are_consistent`). That is why Music has no `mp4` (videos go to Media; comment on `MUSIC`).
- **Every `primary` extension must be in the types**: `state` is `Default` only when Windows opens all of them with the app.
- **Same ProgIDs everywhere.** Media's ProgIDs are also its "Open with" entries; Notepad's `PlumeNotepad.txt` is also in `apps/notepad/src/registry.rs`; the installer lists every ProgID and `plume-music` in `DEFAULTS` to delete them if the app's own `--unregister-defaults` could not run. Renaming one here without the others leaves orphan keys after uninstall.

## Decisions and reasons

| Decision | Reason (source) |
|---|---|
| Codec-dependent types (`needs_codec`) claimed only when a WIC decoder reads them | the doc comment of `claimable` says "the extensions of the spec this PC can open"; no further reason is written |
| A type not kept loses its old `FileAssociations` value | a codec removed since the last registration (comment on `register_plan`) |
| `register_links` separate from file types | the installer registers `plume-music://` so a Jam invite opens the app at once, without claiming audio files (comment on `register_links`) |
| `UserChoiceLatest` read before `UserChoice` | Windows 11 24H2 and later keep the choice there (comment on `user_choice`) |
| `PLUME_DEFAULTS_ROOT` skips `SHChangeNotify` and Suite skips opening Settings | Explorer only cares about the real classes; the Settings page would show the real state, not the test one (comments in `notify` and `apps/suite/src/ui.rs`) |

## Things that look wrong but are right

- `check` treats `ERROR_FILE_NOT_FOUND` as success: deleting what is already gone is the goal.
- `DropTree` calls `RegDeleteTreeW` and then `RegDeleteKeyW`: the first empties the key, the second removes the key itself.
- `OpenWithProgids` values are empty strings: Windows reads only the value names.
- `switch` looks only at the first argument: `plume-music.exe song.mp3 --register-defaults` starts the app normally.

## Traps

- `apply` stops at the first failed `Set` without undoing earlier ones; a half registration can stay. `register` still calls `notify`.
- `wic_extensions` calls `CoInitializeEx(COINIT_MULTITHREADED)` on the caller's thread; on a thread already in STA it fails silently and the enumeration still runs.
- `state` returns `Default` even without the `RegisteredApplications` entry when `UserChoice` already holds the app's ProgID.
- Media's `primary` contains `webp`, which is also in `needs_codec`: on a PC without a WebP decoder, Plume Media can never reach `Default`.
