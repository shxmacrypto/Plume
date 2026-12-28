# snap: files, registry, settings

Read this when you need a path, a setting with its default, or what is written in the registry.

## Files

`%LOCALAPPDATA%\Plume\Snap` (`files::dir`; tests: `PLUME_SNAP_DIR\data`):

| File | Content |
|---|---|
| `settings.json` | `Settings`; the only file that "Move to another PC" carries |
| `history.json` | `{v, next, items}`: newest first, at most 3000 lines (`History`; past that, the oldest line goes, with its file when it is one of `captures\`). `next`: the number of the next capture, never given twice (absent before Snap 2.0.1: the largest + 1) |
| `captures\` | captures kept without being saved, and those the chosen folder refused; trimmed to `limit_mb`, oldest first |
| `thumbs\<id>.png` | thumbnail, longest side 480 |
| `recording\rec-*.part.mp4` | the video being recorded, in pieces |

Saved pictures and videos: `Pictures\Plume Snap` (`Settings::save_dir`), names `Plume Snap 2026-12-22 14.03.22.png`, ` (2)` when taken. A rescued recording that Windows cannot read has 0 for its size and length. Files of the person's folder are never touched by the limit; deleting sends them to the Recycle Bin.

A history item: file, kind, size, window title and program, date, length, `saved`, and when shared `link`, `link_end` (seconds since 1970) and `link_key` (sealed with DPAPI).

## Registry

- Run value `Plume Snap` = `"<exe>" --background` (`sys::set_autostart`); the switch shows the registry, not a setting.
- `HKCU\Control Panel\Keyboard`, `PrintScreenKeyForSnippingEnabled`: set to 0 by `prtsc::take` only when the person gives Print Screen to Plume Snap. What was there is kept in `print_screen_was` (-1: no value) and put back by `prtsc::give_back` when the option is switched off or at uninstall, unless something else changed it since.

## `settings.json` (`Settings`, `#[serde(default)]`)

| Key | Default | Choices, effect |
|---|---|---|
| `theme`, `lang` | `system` | as in the other apps |
| `key_area` | `Win+Alt+S` | free on Windows 11 (Win+Shift+S is the Snipping Tool's) |
| `key_window`, `key_screen`, `key_again`, `key_text`, `key_color`, `key_record` | empty | no shortcut |
| `print_screen`, `print_screen_was` | false, none | see above |
| `asked` | false | the question of the first start was answered |
| `auto_copy`, `auto_save` | false | saving also copies; copying also saves |
| `notice` | true | a word after a copy or a save |
| `share`, `share_known` | true, false | Share button; what it does was explained |
| `folder` | empty | the default folder |
| `format`, `quality` | `png`, 90 | `png`, `jpg` |
| `preview`, `preview_secs` | false, 8 | `PREVIEW_SECS` = 5, 8, 15, 0 (until closed) |
| `pointer` | false | the pointer is in pictures |
| `delay` | 0 | 0, 3, 5, 10 s, for captures asked from the window |
| `last` | none | last area, in pixels of the desktop |
| `color` | `hex` | `hex`, `rgb`, `hsl` |
| `fps`, `video` | 30, `normal` | 15, 30, 60; `small`, `normal`, `high` |
| `video_pointer`, `sound`, `mic` | true, false, false | options of a recording |
| `limit_mb` | 500 | `LIMITS` = 200, 500, 2000, 0 (no limit) |
| `ink`, `thick` | `0xff3b30`, 4 | last colour and thickness drawn with |

A file that cannot be understood is moved aside (`.bad`), never written over (`hold`).
