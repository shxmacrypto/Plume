# fex: features

Read this when you need the full list of what Plume FEx does for the user, with where each thing lives, its limits and defaults. Details of each subsystem are in the `internals-*` files.

| Feature | Where (item) | Limits, defaults |
|---|---|---|
| Browse folders, drives, This PC | `load::list`, `fex_core::listing` | This PC lists drives that answer `GetDiskFreeSpaceExW` (empty card readers skipped), with type, total and free |
| Sort like Explorer | `model::sort_items` → `fex_core::sort_by` | name, date modified, date created (menu only), type, size; default newest first; last choice kept for new tabs; folders first except when sorting by size with folder sizes shown |
| Hidden and system items | `load::visible` | hidden shown with `show_hidden`; protected (hidden + system) also needs `show_system`; defaults from Explorer |
| Hide extensions | `set.hide_ext` | default from Explorer |
| Live refresh | `App::poll` | re-list every 0.5–60 s, slower when the folder is slow to read; no handle kept on the folder |
| Gone folder | `App::leave_missing` | climbs to the first existing parent |
| Tabs | `App::new_tab`, `close_tab`, `move_tab` | history 200 steps per tab; restart opens a new tab in the running window |
| Command line | `start_folders` | folders or files (file: its folder, file selected); taken literally (`model::parse_given`) |
| Address bar | `commit_address`, `model::parse_address` | paths, relative paths, `%VAR%`, `~`, `X:`, files, `sftp://`, URLs and `mailto:` handed to Windows |
| Breadcrumbs | `paint_head`, `Id::Crumb` | click to go, middle-click new tab, right-click copy path |
| Type-ahead | `App::type_ahead` | 1 s window |
| Selection | `Tab::select_*`, lasso | Ctrl, Shift, lasso with auto-scroll |
| Folder filter (before the index is ready, and on servers) | `Tab::apply_filter` | every word contained; case and accents ignored |
| Instant search of all fixed drives | `search.rs`, fex-core | in the open folder and below, or everywhere (`search_everywhere`); 10,000 rows shown, total counted; full Everything-style syntax ([syntax](../../crates/fex-core/internals-query-syntax.md)) |
| Search options | filter menu, `search_opts` | type, date, size, case, whole words, path, regex, content; session only |
| Search inside files | `Options::content`, `content:` | text files (16 MiB read) and, through `shell/documents.rs`, Word, Excel, PowerPoint, OpenDocument and PDF; skips binaries, cloud-only files, files over 64 MiB; no text from scans (no OCR), protected files, old .doc/.xls/.ppt |
| Export results | `search::export` | CSV, all results |
| USB, cards, network drives in search | `follow_extras` | checked every 10 s, re-read every 15 min |
| Index sleeps when unused | service loop | after 90 s without search; back in about half a second |
| Folder sizes | `set.folder_sizes`, `search::folder_sizes` | from the index; off by default; fixed drives and indexed extras only |
| Icon views and thumbnails | `thumbs.rs` | four sizes, Ctrl+Shift+1..4, Ctrl+wheel; thumbnail cache 128 MiB |
| Preview pane | `preview.rs` | Alt+P or its button; pictures (upright as the camera noted, colours converted to sRGB), the image Windows has of a video or a PDF, text, folder counts, facts, Open, copy path; follows the file when it changes; a cloud-only file is not read (that would download it) |
| Quick look | `App::open_quick`, `paint_quick` | Space; arrows go from item to item |
| Rename several items | `names.rs`, `sheet.rs` | F2 on a selection; numbered names or replaced text, preview, extensions kept, nothing overwritten, all or nothing |
| Paste a picture | `actions::paste_picture`, `shell/clip_image.rs` | a screenshot or copied picture becomes "Pasted image.png", its name open for typing |
| Searched words marked, size bars | `mark.rs`, `Tab::biggest` | bars only when folder sizes are on |
| Side bar | `side.rs` | known folders, pinned, drives, 8 recent, categories with colours, servers; drag to arrange |
| Mini panels | `panel.rs` | Ctrl+right-click a folder; several at once |
| Explorer context menu | `menu::shell_menu` | with Open with, Send to, other programs' entries; Shift for extended; over 1,000 items only Windows' own verbs |
| Rename, delete, copy, cut, paste, new folder, properties, copy as path, terminal | `actions.rs`, `ops.rs` | through the shell |
| Drag and drop | `transfer.rs`, `dnd.rs` | inside the window by FEx; outside by Windows; drops from other apps through the shell |
| Undo | `undo.rs`, `shell/undo.rs` | 50 steps: rename (one or several), new folder (if empty), paste/move/copy, recycle |
| Archives | `shell/archive.rs` | extract many formats; ZIP/7z with AES-256 password; RAR with WinRAR; size and free-space guards; progress and Cancel; names already taken are asked about (Replace, Keep both, Skip) |
| Previous versions | `shell/backups.rs` | menu entry shown when Plume Backup is installed beside FEx and one of its plans copies the item; starts `plume-backup.exe --versions "<path>"` |
| SFTP servers (beta) | `remote.rs`, `shell/sftp.rs` | Windows' `sftp.exe`; passwords asked, never saved; host keys confirmed |
| Default explorer, right-click entry, Win+E | `shell/integration.rs`, `shell/hotkey.rs` | user registry only; reversible |
| Theme and accent | `Settings::dark`, `accent_color` | follows Plume Suite / Plume Web / Windows unless set in FEx |
| Languages | `i18n.rs`, `i18n_more.rs`, `plume_ui::lang::ALL` | English and French in `i18n.rs`, the other Plume languages from generated tables; colour names of categories hard-coded for 11 languages |
| Update notice | `watch_updates` | if `plume_update::should_check`; button opens Plume Suite (`open_suite_update`) |
| Window placement | `set.win` | saved on close |

## What it does not do

- No compaction of the index while running; a full rebuild happens at the next load when deleted items reach 1/5 of it.
- No preview, thumbnails, Cut/Copy or Properties on server tabs.
- Server tabs are not refreshed in the background.
- No setting to hide the side bar from the interface (`nav_open` is only read).
