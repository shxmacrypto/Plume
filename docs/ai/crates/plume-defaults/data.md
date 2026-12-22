# crates/plume-defaults: registry keys and state
Read this when you need the exact keys and values a Plume app writes to become a Windows default app, what is removed again, and how the "default" state is read.

Everything is under `HKEY_CURRENT_USER` (no administrator rights). Code: `src/lib.rs`. With `PLUME_DEFAULTS_ROOT` set, every path below is prefixed by `HKCU\<value>` (`Root::from_env`, `Root::path`).

## The six apps (`Spec` constants)

| Const | `app` (name in Default apps) | `key` | `exe` | ProgIDs → extensions | `primary` | `needs_codec` | `schemes` |
|---|---|---|---|---|---|---|---|
| `MEDIA` | Plume Media | `Media` | `plume-media.exe` | `PlumeMedia.Photo` "Photo (Plume Media)": jpg jpeg jpe jfif png gif bmp dib tif tiff webp heic heif avif ico jxr wdp cr2 cr3 nef nrw arw dng orf rw2 raf pef srw; `PlumeMedia.Video` "Video (Plume Media)": mp4 m4v mov mkv avi wmv webm mpg mpeg ts m2ts mts 3gp 3g2 asf | jpg jpeg png gif webp mp4 mov mkv | webp heic heif avif cr2 cr3 nef nrw arw dng orf rw2 raf pef srw | none |
| `MUSIC` | Plume Music | `Music` | `plume-music.exe` | `PlumeMusic.Audio` "Audio (Plume Music)": mp3 m4a aac flac ogg oga opus wav alac aiff aif aifc | mp3 m4a flac wav | none | `plume-music` |
| `PDF` | Plume PDF | `PDF` | `plume-pdf.exe` | `PlumePDF.Document` "PDF document (Plume PDF)": pdf | pdf | none | none |
| `NOTEPAD` | Plume Notepad | `Notepad` | `plume-notepad.exe` | `PlumeNotepad.txt` "Text document": txt log ini md csv json xml cfg conf nfo | txt | none | none |
| `CUT` | Plume Cut | `Cut` | `plume-cut.exe` | `PlumeCut.Project` "Plume Cut project": plumecut | plumecut | none | none |
| `CREATE` | Plume Create | `Create` | `plume-create.exe` | `PlumeCreate.Project` "Plume Create project": plumecreate | plumecreate | none | none |

The comments tie these lists to other files: Media's lists mirror `apps/media/src/image.rs` (`PHOTO_EXT`, `VIDEO_EXT`) and its "Open with" ProgIDs (`apps/media/src/openwith.rs`); Music's mirror `apps/music/src/library.rs` (`AUDIO_EXT`, without mp4); Notepad's mirror `apps/notepad/src/registry.rs` (`assoc_plan`); Cut's `apps/cut/src/project.rs`. Nothing checks those links at build time: change both sides together.

The installer keeps its own copy of the names, Capabilities keys and ProgIDs (`launcher/src/main.rs`, `DEFAULTS`) for its clean-up. See [../../launcher/internals-uninstall.md](../../launcher/internals-uninstall.md).

## What `register_plan(spec, exe, keep)` writes

`<icon>` = `"<exe>",0`; `<open>` = `"<exe>" "%1"`. All values are `REG_SZ`. `""` is the key's default value.

| Key | Value name | Data |
|---|---|---|
| `Software\Classes\<ProgID>` | `""` and `FriendlyTypeName` | the type's `name` |
| `Software\Classes\<ProgID>\DefaultIcon` | `""` | `<icon>` |
| `Software\Classes\<ProgID>\shell\open` | `FriendlyAppName` | `spec.app` |
| `Software\Classes\<ProgID>\shell\open\command` | `""` | `<open>` |
| `Software\Plume\<key>\Capabilities` | `ApplicationName`, `ApplicationDescription`, `ApplicationIcon` | `spec.app`, `spec.description`, `<icon>` |
| `Software\Classes\.<ext>\OpenWithProgids` (each ext kept) | `<ProgID>` | empty string |
| `Software\Plume\<key>\Capabilities\FileAssociations` (each ext kept) | `.<ext>` | `<ProgID>` |
| same, each ext NOT kept | `.<ext>` | value deleted (`Op::Delete`): a codec removed since the last registration loses its claim |
| `Software\RegisteredApplications` | `spec.app` | `Software\Plume\<key>\Capabilities` |
| `links_plan` for each scheme: `Software\Classes\<scheme>` | `""` = `URL:<app>`, `URL Protocol` = empty | |
| `Software\Classes\<scheme>\DefaultIcon`, `...\shell\open\command` | `""` | `<icon>`, `<open>` |

`keep` comes from `claimable(spec)`: every extension, except those in `needs_codec` that no installed Windows Imaging Component decoder reads (`wic_extensions`, which enumerates `WICDecoder` components and splits each `GetFileExtensions` list on commas). `wic_extensions` runs only when `needs_codec` is not empty (Media only).

Never written: `UserChoice`, `UserChoiceLatest`, anything under `FileExts`, any HKLM key (unit test `media_plan` checks this).

## What `unregister_plan(spec)` removes

In this order:

1. `Op::Delete` of `RegisteredApplications\<app>`.
2. `Op::DropTree` of `Software\Plume\<key>\Capabilities` (whole tree).
3. `Op::DropIfEmpty` of `Software\Plume\<key>`, then of `Software\Plume` (other apps' settings there survive).
4. `Op::DropTree` of each `Software\Classes\<ProgID>` and each `Software\Classes\<scheme>`.
5. For each (ext, ProgID): delete the `<ProgID>` value of `.<ext>\OpenWithProgids`, then `DropIfEmpty` of `OpenWithProgids` and of `.<ext>`.

`DropIfEmpty` deletes only a key with 0 values and 0 subkeys (`counts`). So an extension's own default value (`jpegfile`) or another app's `OpenWithProgids` entry keeps its key (test `what_was_there_stays`). Running it twice is fine: `check` treats `ERROR_FILE_NOT_FOUND` as success.

## How `apply` runs an `Op`

| Op | Win32 |
|---|---|
| `Set` | `RegCreateKeyExW` (`KEY_WRITE`, non volatile) + `RegSetValueExW` `REG_SZ`; first failure returns `Err("<key>: error <n>")` and stops |
| `Delete` | `RegDeleteKeyValueW` |
| `DropIfEmpty` | `RegQueryInfoKeyW` counts, then `RegDeleteKeyW` |
| `DropTree` | if `exists`: `RegDeleteTreeW` then `RegDeleteKeyW` |

Ops are applied one by one: when registering, a failure in the middle leaves the earlier ones written (no rollback); `unregister` tries every one, then returns the first error. After `register`, `unregister` and `register_links`, `notify` calls `SHChangeNotify(SHCNE_ASSOCCHANGED)` unless the root is a test root.

## The state (`state`, `State`)

| `State` | Condition |
|---|---|
| `Default` | for every `primary` extension, `user_choice` returns a ProgID the spec `owns` (case-insensitive) |
| `Registered` | not `Default`, and `RegisteredApplications\<app>` exists (`is_registered`) |
| `NotRegistered` | otherwise |

`user_choice(root, ext)` reads `Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.<ext>\UserChoiceLatest\ProgId` value `ProgId` first (Windows 11 24H2 and later), then `...\.<ext>\UserChoice` value `ProgId`; empty counts as none. Read only. Note: `Default` is checked before `is_registered`, so an app whose types Windows already opens with its ProgID reads as `Default` even when it is not in `RegisteredApplications`.

`Spec::settings_link()` = `ms-settings:defaultapps?registeredAppUser=<app with spaces as %20>` (Windows 11 Default apps page of that app). `Spec::caps_key()` = `Software\Plume\<key>\Capabilities`.
