# clipboard: features

Read this when you need the list of what the user can do, with the item that does it and its limits.

| Feature | Item | Limits, default |
|---|---|---|
| Watch every copy | `AddClipboardFormatListener`, `App::on_clipboard` | no polling; up to 6 retries when the clipboard is busy |
| Keep text with HTML and RTF | `clip::read_open`, `Model::add_text` | text up to 4 MiB (UTF-16 units), formats up to 1 MiB each |
| Detect links | `clip::is_link` | one token, scheme or `www.` |
| Keep pictures (PNG + thumbnail) | `App::ingest`, `src/image.rs` | on; largest PNG kept 10 MB (2/10/25/50); 64 Mi pixels max read |
| Keep copied files (paths) | `clip::parse_dropfiles`, `Model::add_files` | on; list up to 16 MiB |
| Dedupe: same copy moves to the top | `Store::add` | by hash and kind; counts copies |
| Refuse private content | `clip::is_private` | formats `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory`=0, `CanUploadToCloudClipboard`=0 |
| Ignore apps | `Settings::ignored`, `Model::refuse` | 5 password managers by default (incl. `plume-passwords.exe`) |
| Pause | `Settings::paused` | tray menu or settings |
| Sensitive copies masked, sealed, short-lived | `src/detect.rs`, [sensitive](internals-sensitive.md) | passwords, IPs, keys on; 60 min |
| History window with filters and search | `Page`, `Store::search` | All, Text, Links, Pictures, Files, Pinned |
| Copy an item back | `App::copy`, `Model::put` | moves it to the top |
| Delete an item | `Hit::RowDelete`, Del, `Model::remove` | "Undo" in the message, Ctrl+Z (window and panel): `Model::undo_remove`, the last one only, 60 s, kept in memory with its pictures; a deleted snippet too, while the message shows (`App::gone_snippet`) |
| Open a copied link, show copied files in their folder | `Model::open_item`, `Item::address` | row button, Ctrl+Enter; only http, https, mailto and `www.` addresses |
| Real name and icon of the source app | `src/origin.rs`, `Model::origin` | read once on a thread; the exe name until then |
| Clear the history | `Hit::Clear`, `Model::clear` | confirm by clicking again within 4 s; pins and snippets stay |
| Pins kept forever, ordered | `Store::set_pin`, `Store::move_pin` | right click or pin button; arrows on the Pinned page |
| Snippets with triggers | `Store::save_snippet`, `Store::panel` | trigger without spaces, e.g. `;sig` |
| Make a snippet of an item | `Hit::RowSnippet` | the button of a text that is not sensitive (up to 100,000 bytes); opens the editor with the text and its first line as the name; a snippet being written is saved first |
| A snippet being written | `App::draft`, `App::draft_unsaved` | waits on the Snippets page while another page is shown (not if nothing was changed); Cancel and Esc there give it up; quitting loses it |
| Panel near the caret | `Panel::open`, `panel::anchor` | Ctrl+Shift+V default; any Ctrl/Alt/Win combination that writes no sign on the keyboard in use (AltGr); pressed again, it closes |
| Paste into the previous app | `Panel::pick`, `input::paste` | `paste` on; Shift for plain text; 1-9 quick pick, Ctrl+1-9 while something is typed |
| Kinds in the panel | `panel::KINDS`, `Panel::set_kind` | left and right arrows, or a click |
| Preview in the panel | `Panel::paint_whole` | picture, first 2400 characters of a text, 40 file paths; a sensitive item stays masked |
| Text from a picture | `src/ocr.rs`, `Model::read_picture` | Windows' own reader (`Windows.Media.Ocr`), on this PC; "Copy its text" in the window, Ctrl+T in the panel; the text is copied and kept as a new item (sensitive detection applies); needs a language Windows can read |
| Several together | `Panel::marks`, `Store::together` | Ctrl+Space or Ctrl+click marks lines, Enter pastes them one under the other in the order chosen; files alone stay files; pictures one at a time |
| Paste changed | `src/transform.rs`, `Panel::ask_change`, `Model::put_changed` | Ctrl+E in the panel: link without trackers, tidy JSON, on one line, upper case, lower case; only the forms that would change this text; not for a sensitive item; the history keeps the original |
| A full disk is said | `Model::unsaved`, `Model::check_saved` | "Not saved" in the window, the panel's message and the icon; tried again by itself |
| Limits | `Store::prune` | 500 items (100/500/1000/5000), 30 days (1/7/30/365/always) |
| Encrypt the history with DPAPI | `Settings::encrypt`, `Model::reseal` | on |
| Start with Windows | `sys::set_autostart` | Run value, `--background` |
| Tray icon and menu | `sys::tray_menu` | Open, Open the panel, Pause, Clear sensitive items, Quit; tooltip shows the shortcut or "Paused" |
| Theme, language | `Settings::theme`, `Settings::lang` | system |
| Survives Explorer restart | `TaskbarCreated` | icon re-added |
| Saved at Windows sign-out | `WM_ENDSESSION` | waits for the write |

Nothing goes online: the app opens no network connection (README; no networking code in `apps/clipboard/src`).
