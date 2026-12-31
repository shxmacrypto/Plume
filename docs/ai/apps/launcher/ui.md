# apps/launcher (Plume Launcher app): interface
Read this when you change the floating box, the settings window, the tray icon, keys, layout or painting.

Paths start at `apps/launcher/src/`. Both windows are plume-ui windows (Direct2D) with a `Handler`; hit testing uses `plume_ui::Hits`.

## The floating box (`ui.rs`, `App`)

Window: made a popup by `sys::make_popup`: `WS_POPUP | WS_CLIPCHILDREN`, ex-style `WS_EX_TOOLWINDOW | WS_EX_TOPMOST` (no taskbar button), Windows 11 rounded corners (`DWMWCP_ROUND`) and shadow, no resize edge (`WM_NCHITTEST` → client). Created hidden, shown only by `sys::place`.

Layout constants (DIP): width `W` 660; search bar `BAR_H` 60; rows `ROW_H` 48 (with a line under the title), `ROW_1_H` 40 (apps and settings pages: only a name), `CALC_H` 92 (a calculation); title of a group `HEAD_H` 30; list at most `LIST_MAX` 424, less on a small screen (`fit(room)` → where the box starts and `list_max`), beyond it scrolls in pixels (`scroll`); foot `FOOT_H` 40; padding `PAD` 8. `lines(rows, recent)` places the rows and the titles ("Pinned", "Recent", "Best match", then the kind). `wanted_height` = bar + list + foot, more while the list of actions needs it. Placed centred horizontally on the work area of the monitor under the mouse, top at a fifth of its height, or higher when the box would not fit under it.

| Part | Painting (`paint_box`, `paint_row`) | Hit |
|---|---|---|
| Search bar | magnifier icon (accent once typing), a pencil while a short name is typed; the text field is plume-ui's native edit (`edit_show`, `EditStyle` size 19, placeholder "Search apps, files, settings…") at x 52; on Glass a rounded `t.solid` field behind it | `Hit::Field` (click focuses the field) |
| Rows | `c.list_row` of the kit; title in pieces (`paint_title`: matching letters in the accent), the kind at the right only for the best match and the recent picks; a calculation: tile, expression, answer in `Font::Hero`, "↵ Copy" | `Hit::Row(i)` |
| Short name | a chip at the right of the row | |
| Icons | shell icon pixels when they arrived (`c.image` from WIC bitmap, premultiplied BGRA), else the kind's icon: `APPS` grid, `FILE`, `FOLDER`, `GEAR`, `CALC`, `GLOBE` (the last two tinted with the accent); a window has its program's icon, a command its own (`commands::Command::icon`) | |
| Scroll bar | the kit's, can be dragged | `Hit::Scrollbar` |
| List of actions, or the question before a restart | the kit's menu (`paint_actions`), against the right edge at the height of the row, or at the right click | `Hit::Act(i)`, `Hit::ActClose` |
| Foot | keys of the selected result, "Indexing files…", Save and Cancel while a short name is typed, or what went wrong (`notice`), gear | `Hit::Actions`, `Hit::Gear` |

Keys: `on_key(vk, mods, end)`. Enter, Esc, Tab, Up, Down come from the field as `EditKey`; the keys Windows' field keeps for itself (right and left arrows, Page Up/Down, Ctrl with a letter, the menu key) through `sys::watch_field`, a subclass of the edit control that asks the box first (`end`: the caret is after the last letter). `watch_field` also limits the text to `sys::LONGEST` = 2000 characters. The keyboard always stays in the field: `access::say` tells screen readers the row or action chosen. Wheel scrolls 96 px per notch. Mouse down on a row opens it immediately (no mouse-up wait).

Icons: `icons::start` worker (COM STA, `IShellItemImageFactory::GetImage` with `SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK`, up to 512 px; an icon with no alpha at all is made opaque, `fix_alpha`). Asked once per (name, pixel size) per session (`asked`); visible rows are urgent, the app list is fetched ahead in the "later" queue. Kept in the `icons` map; past `MOST_ICONS` = 500 besides those of the apps when the box hides, only those of the apps stay and the others are asked again when they show again (`keep_icons`).

## The settings window (`settings_ui.rs`, `SettingsApp`)

Normal window 640 × 760 (min 520 × 460), the kit's title bar and controls, content up to 820 wide with a margin of 28, scrolled by the wheel (60 px per notch) or its bar. Repaints every second (`TIMER` 1) for the index line. One at a time (`Shared::settings_win`).

Sections and rows: see [features.md](features.md). Rows: `toggle`, `choices`, `button`, all on the kit; the language list is the kit's menu (arrows, Enter, Esc; closed by a click elsewhere or the wheel). A web shortcut is written in a sheet over the window (`Draft`, `place_edit`, `save_draft`): two fields for the kit's one text field, Tab and a click go from one to the other, Enter saves, Esc or a click beside gives it up.

Shortcut recording (`start_capture`, `capture_key`, `end_capture`): the box's hot key is unregistered while recording; modifier keys alone wait; Esc cancels; the Win state is read with `GetKeyState(VK_LWIN/VK_RWIN)`; without Ctrl/Alt/Win the note "Add Ctrl, Alt or Win to the key" appears; with one of them and a key that has no name in `key_name` (an arrow, Home, the numeric pad), "This key cannot be used: try another one.". The button shows the sign of the key on the keyboard in use (`Hotkey::shown`). Losing focus or closing the window cancels. On end the hot key is registered again and `hotkey_ok` updated.

Esc closes the window (or the language list first).

## Tray icon (`sys.rs`)

Put back on `Event::TaskbarCreated` (Explorer restarted).

`Shell_NotifyIconW`, `uID` 1, icon resource 1 of the exe, callback `WM_TRAY` = `WM_APP + 60`. Menu `TrackPopupMenu` with `MENU_OPEN` 1 (default item), `MENU_SETTINGS` 2, separator, `MENU_QUIT` 3; the window is brought to the foreground first so the menu closes on an outside click.

## Texts

English in the code through `i18n::tr`; French in `i18n.rs` `fr`; the nine other languages in the generated `i18n_more.rs`. Test `every_string_is_translated` scans `ui.rs`, `settings_ui.rs`, `main.rs`, `actions.rs`, `commands.rs`, `typed.rs` for `tr("…")` and requires a French text (except "Web" and "Actions"). Holes are `{n}`/`{q}` filled in order by `fill`.
