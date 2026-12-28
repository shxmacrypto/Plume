# apps/pdf: files, settings and memory

Read this when you add a setting, change what is remembered between sessions, or need to know what the app writes to disk.

## Folder

`settings::data_dir()`: `PLUME_PDF_DIR` if set, else `%LOCALAPPDATA%\Plume\PDF` (falls back to the temp folder when `LOCALAPPDATA` is missing). Created on first write.

Every JSON file is written by `store`: `serde_json::to_vec_pretty` to `<name>.tmp`, flushed to the disk, then renamed over `<name>`. Reading (`load`): a missing or unreadable file gives the type's `Default` (each struct is `#[serde(default)]`, so unknown or missing keys are tolerated).

## `settings.json` (`Settings`)

| Key | Type | Default | Values and effect |
|---|---|---|---|
| `theme` | string | `"system"` | `system`, `dark`, `light`. `system` follows `plume_ui::look::dark("system")` and `Event::SystemTheme`. |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL` (`en`, `fr`, `es`…); `i18n::set`. |
| `zoom` | string | `"width"` | How a file opens: `width` (fit width), `page` (whole page), `100`. Anything else = fit width. |
| `dark_pages` | bool | `false` | Pages rendered inverted (`render::invert`); the file is not changed. Also the toolbar moon button. |
| `remember_page` | bool | `true` | Reopen each file at its last page. |
| `sidebar` | bool | `true` | Thumbnails / outline panel (toolbar button only). |
| `mark` | number | `0` | What the marker does: 0 highlight, 1 underline, 2 strike out (more than 2 = 2). |
| `turn_pages` | bool | `true` | Printing turns a page to fill the paper. |
| `hl_color`, `ink_color` | number | `0` | Colour of the highlighter, of the pen and text boxes: places in `HL_COLORS`, `INK_COLORS` (more than 3 = 3). |
| `ink_width` | number | `2.0` | Width of the pen in points (kept within 0.5..12). |
| `text_size` | number | `12.0` | Size of a text box in points (kept within 6..72). |

Saved on every change from the settings page (`App::settings_changed`), on the sidebar and dark-pages buttons, and on close.

## `state.json` (`Memory`)

- `recent: Vec<path>`: most recent first, unique, at most 12 (`Memory::opened`). Updated and saved when a file is opened or saved. The start screen shows up to 8; each can be forgotten.
- `pages: { "<lowercased path>": page index }` (`Memory::key`): last page read, written on tab close and on window close (`App::remember_page_of`, current page = the one at 35 % of the view height), only for a tab that was shown. Page 0 is never restored. When there are more than 400 entries, one arbitrary entry (the first a `HashMap` yields) is removed per insertion.

## `signature.json` (`Signature`)

`{ "strokes": [[[x, y], …], …], "aspect": w/h }`: strokes as fractions (0..1, y down) of the signature's box. Written when a signature is saved from the pad, deleted by "Forget" in settings. Ignored when empty or `aspect <= 0`. It is the drawing only (no key, no certificate), stored in clear.

## Temporary files

- `<target>.pdf.plume-tmp`: written beside the target during a save (`edit::write_file`), renamed over it, removed on failure.
- Split reserves its output names by creating empty files first (`edit::reserve_file`).
- Tests only: `plume-pdf-fuzz-<i>.pdf` in the temp folder for a damaged file that panicked or took more than 5 s; `plume-pdf-test-names-<pid>` folder in a unit test.

## Documents in memory

The whole PDF is read into memory on open (`Tab.bytes`); the file on disk is not held open. The original is only written on "Replace" after Ctrl+S. A document made by merging has no path until saved.

## Registry

The app writes no registry key itself except through `plume_defaults::switch` (`--register-defaults`, `--register-links`, `--unregister-defaults`, run by Plume Suite and the installer): ProgID `PlumePDF.Document` ("PDF document (Plume PDF)") for `.pdf`, capabilities under `Software\Plume\PDF\Capabilities`, an entry in `Software\RegisteredApplications`, all in HKCU. See the plume-defaults crate's documents. The settings button only opens Windows' Default apps page; the app never writes `UserChoice`.
