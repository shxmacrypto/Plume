# clipboard: features

Read this when you need the list of what the user can do, with the item that does it and its limits.

| Feature | Item | Limits, default |
|---|---|---|
| Watch every copy | `AddClipboardFormatListener`, `App::on_clipboard` | no polling; up to 8 tries (about 3 s) when the clipboard is busy or its program is late to give the data |
| The "copy" button of a web page | `clip::read_open`, `page::text_of` | whatever the page gives: a text, only HTML (its text is kept), only an SVG drawing (its source), a picture |
| The site a copy comes from | `clip::site`, `page::site_of`, `Item::site` | what the browser says (Chromium, Firefox, `SourceURL` of the HTML); the name of the site only, never the rest of the address; sealed with a sensitive item; found by the search; nothing for a private window, which is not read |
| Keep text with HTML and RTF | `clip::read_open`, `Model::add_text` | text up to 4 MiB (UTF-16 units), formats up to 1 MiB each |
| Detect links | `clip::is_link` | one token, scheme or `www.` |
| Keep pictures (PNG + thumbnail) | `App::ingest`, `src/image.rs` | on; largest PNG kept 10 MB (2/10/25/50); 64 Mi pixels max read |
| Keep copied files (paths) | `clip::parse_dropfiles`, `Model::add_files` | on; list up to 16 MiB |
| Dedupe: same copy moves to the top | `Store::add` | by hash and kind; counts copies |
| Refuse private content | `clip::is_private` | formats `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory`=0, `CanUploadToCloudClipboard`=0 |
| Ignore apps and sites | `Settings::ignored`, `Settings::ignored_sites`, `Settings::refuse` | apps: 5 password managers by default (incl. `plume-passwords.exe`); a site covers its subdomains; from the right-click menu or the settings |
| Only one app or one site | `App::only`, `store::Source` | right-click menu; a chip above the list shows everything again |
| Menu of an item | `ui::menu` | right click, the Menu key or Shift+F10 |
| A copied colour is shown | `color::of` | `#rgb`, `#rrggbb` (and with alpha), `rgb()`, `hsl()` |
| Listed by day | `paint::Days`, `paint::Day` | Today, Yesterday, the name of the day for a week, then the date |
| Pause | `Settings::paused` | tray menu or settings |
| Sensitive copies masked, sealed, short-lived | `src/detect.rs`, [sensitive](internals-sensitive.md) | passwords, IPs, keys on; 60 min |
| History window with filters and search | `Page`, `Store::search` | All, Text, Links, Pictures, Files, Pinned |
| Copy an item back | `App::copy`, `Model::put` | moves it to the top |
| Delete an item | `Hit::RowDelete`, Del, `Model::remove` | "Undo" in the message, Ctrl+Z (window and panel): `Model::undo_remove`, the last one only, 60 s, kept in memory with its pictures; a deleted snippet too, while the message shows (`App::gone_snippet`) |
| Open a copied link, show copied files in their folder | `Model::open_item`, `Item::address` | row button, Ctrl+Enter; only http, https, mailto and `www.` addresses |
| Real name and icon of the source app | `src/origin.rs`, `Model::origin` | read once on a thread; the exe name until then |
| Clear the history | `Hit::Clear`, `Model::clear` | confirm by clicking again within 4 s; pins and snippets stay |
| Pins kept forever, ordered | `Store::set_pin`, `Store::move_pin` | right-click menu, pin button or Ctrl+P (panel: right click pins); arrows on the Pinned page |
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
| Limits | `Store::prune` | 30 days (1/3/7/14/30/90/365/always, or 1 to 3650), 500 items (100/500/1000/5000/20000, or 10 to 50000), no limit of room (50 MB to 5 GB, or 5 to 102400 MB); each shows what is used now; lowering one asks first, with how many items would go |
| Encrypt the history with DPAPI | `Settings::encrypt`, `Model::reseal` | on |
| Start with Windows | `sys::set_autostart` | Run value, `--background`; the window says once that it is off, with the button that turns it on (`App::start_banner`, `start_told`) |
| Tray icon and menu | `sys::tray_menu` | Open, Open the panel, Pause, Clear sensitive items, Quit; tooltip shows the shortcut or "Paused" |
| Theme, language | `Settings::theme`, `Settings::lang` | system |
| Survives Explorer restart | `TaskbarCreated` | icon re-added |
| Saved at Windows sign-out | `WM_ENDSESSION` | waits for the write |

Nothing goes online: the app opens no network connection (README; no networking code in `apps/clipboard/src`).
