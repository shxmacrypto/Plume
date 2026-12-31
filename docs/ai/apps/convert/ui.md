# apps/convert: the window

Read this when you add or move a control, a preset, an option row, a shortcut, or change the queue rows or the settings page.

Drawn with plume-ui's shared controls ([parts.md](../../crates/plume-ui/parts.md)); `Pal.skin` is the `Theme` given to `c.skin`. `App.hits: Hits<Hit>` is rebuilt each paint; a click = same `Hit` under press and release → `App::act`. Constants: `PANEL_W = 372`, `ROW_H = 64`. Accent `0xf4622a` (vermilion of the icon). Empty title-bar area drags the window (`Handler::area`).

## Main view (`src/ui/paint.rs`), read from left to right

- **Title bar** (`paint_top`): logo, name, gear (`Hit::Gear`), window buttons.
- **Files** (`paint_files`, left, scrolls): no file → the whole page is a dashed drop zone ("Drop files here", "Add files", "or paste copied files with Ctrl+V"). With files: title "Files", one line from `App::summary` ("2 files · 160 MB", "1 of 3 done", "3 files converted · 210 MB → 45 MB" with a green tick when all is over), "Clear finished", "Add files"; a card of rows; a dashed strip "Drop more files here or click to choose them" (`Hit::DropZone`).
  - Row (`paint_item`): sign (what the file is, then a tick or a cross), name (the result's name once done), state line (`state_line`): size; "Waiting · preset"; "n % · t left · note" and a progress bar; "before → after · preset"; "Failed: reason"; "Cancelled". A ready file the chosen preset makes nothing of says why in orange (`App::misfit`).
  - Buttons: waiting or running → cancel; done → change in size ("−81 %"), Open (`ItemPlay`, the file itself), show in folder (`ItemOpen`), remove; failed or cancelled → try again, remove; ready → remove.
- **Panel** (`paint_panel`, right): "What do you want?", the presets that fit the files (`App::presets`; all eleven with no file) two by two (`Hit::Preset`), the chosen one's title, sentence and choices (`paint_options`; for a GIF only what concerns the files there are). An option (`App::option`) is a row of choices (`Hit::Chip(key, i)`) when they fit side by side, else a drop-down (`Hit::Drop(key)`, whose list is made of the same `Chip`s); in Advanced always a drop-down. Labels and the chosen index: `App::chips_of`, changes: `App::chip` (`src/ui/choices.rs`).
- **Foot of the panel** (`paint_foot`, always in sight): "Save to" + folder button (`OutFolder`), round button back to "Next to the original" (`OutReset`), FFmpeg's download progress, "Convert" / "Convert n files" (`App::to_start`; off when there is nothing to start), "Cancel all" while busy.
- **Toast** 4 s; click hides it.

## Suggesting a preset

`opts::media` tells pictures, sounds, videos and the rest from the extension; `Preset::fits` what a preset can do with them (an unknown kind is never refused). When files are added and the chosen preset fits none of the ready ones, `App::suggest` chooses `Preset::for_media` of the first. "Convert" starts only the files that fit; the others stay ready.

## Lists

`App.menu: Option<Menu { key, at, hot }>`: the open list of a drop-down or of the languages (`key = "lang"`). Arrows, Home, End, Enter/Space, Escape (`menu_key`); a click outside (`LangShut`) or the wheel closes it.

## Settings view (`src/ui/settings_view.rs`)

Back button, "Settings", cards of rows: Appearance (Theme, Language), Converting (Save results, Keep metadata, Keep the file's date, Graphics card encoding with the encoder found, Explorer menu), FFmpeg (state, "Download now"), an about line. It scrolls with `queue_scroll`.

## End of the queue

`App::finished`: when nothing runs or waits any more, `App::call` has a screen reader say the summary and the taskbar button flash if the window is not in front (never under `PLUME_CONVERT_NOACTIVATE`).

## Keyboard and mouse

| Input | Effect |
|---|---|
| Ctrl+O | add files |
| Ctrl+V | files copied in Explorer are added (`clipboard_files`) |
| Enter (main view) | Convert (opens the picker when there is no file) |
| Escape (settings) | back to main |
| Enter, Escape in a trim field | leave the field (the text is kept); Tab goes to the next control |
| Drop files or folders on the window | added to the queue (folders: their files) |
| Drag on the pictures of "Trim" | moves the start or the end (`Hit::Cut`); with the keyboard, Tab reaches each handle's own way (`Hit::Slide(end)`, a slider for screen readers) and the arrows move it by 2 % of the film (Shift: 10 %) |
| Wheel | the panel when the pointer is over it, else the files or the settings |

Trim fields: the single native edit box is placed over the field (`place_edit`); each change updates `trim_text` and the options (`App::sync_trim`); a text that is not a time is said on the line below (`BAD_TIME`).

## The film of "Trim" (`src/ui/preview.rs`)

`paint_preview`, over the two time fields: the picture where the cut starts and the last one it keeps, then `CELLS` small pictures over the whole film, what is left out in the shade, two handles drawn outside the kept part. Which film: the first video that is Ready, else the one shown already while it is in the list (`App::film`); its name is written when several wait (the same times are for all).

- Everything starts from painting: `begin_preview` (a thread reads the file with `probe`, then the line, one key picture at a time) and `read_sides` (one picture at a time; while one is read, only the last place asked for is read next, so a drag never piles up work). Results come back through `Sender` and are dropped when the film changed (`Preview.id`).
- Nothing is read before "Trim" is chosen; another preset, another film, no film or closing call `end_preview`: both `Ctl` stop their FFmpeg and the pictures are forgotten (`App.stale`, emptied at the next paint).
- With "fast", the start shows the key picture before the time, where the copy begins (`Seek::Before`).
- No picture (a sound, a file that is no film, a file that is only online in OneDrive): the two times alone. FFmpeg not there yet: one sentence and "Download now".
- The handles write the times in the fields (tenths of a second); the end at the right edge is an empty field, "The end". `moved` keeps at least 0.1 s, `taken` decides which handle a press takes.

## The close question (`paint_ask`)

Shown over the window when it is asked to close while files are being converted or wait: "Stop and close" (`Hit::Ask(true)`) or "Keep converting" (`Hit::Ask(false)`, also Esc and a click beside it, `Hit::AskBack`).
