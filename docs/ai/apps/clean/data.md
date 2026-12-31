# apps/clean: files and settings

Read this when you need where Plume Clean stores anything, or a settings key with its default and allowed values.

## Files

Only `settings.json` in `settings::data_dir()` = `PLUME_CLEAN_DIR`, else `%LOCALAPPDATA%\Plume\Clean` (fallback `%TEMP%\Plume\Clean`). Written through `settings.tmp` + rename (`Settings::save`) on every settings change and on close. Scans, suggestions and duplicate results are kept in memory only, never saved. No registry key is written.

## Settings (`Settings`, `#[serde(default)]`)

| Key | Type | Default | Allowed | Effect |
|---|---|---|---|---|
| `theme` | string | `system` | `system`, `dark`, `light` | `system` follows `plume_ui::look::dark` |
| `lang` | string | `system` | `system` or a code of `plume_ui::lang::ALL` | unknown codes show as System (`lang_index` = 0) |
| `recycle` | bool | true | | removals go to the Recycle Bin (`FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE`); off = deleted for good |
| `old_days` | u32 | 90 | `OLD_DAYS` = 30, 90, 180, 365 | age of an old download |
| `large_mb` | u64 | 500 | `LARGE_MB` = 100, 500, 1000, 4000 | MB (×1,000,000 bytes) from which a file is large |
| `dup_mb` | u64 | 10 | `DUP_MB` = 1, 10, 100, 1000 | MB from which files are compared for duplicates |
| `never` | list of strings | empty | full paths | files and folders never suggested (`clean::Alone`), nor what is in them |

A file with only some keys keeps the defaults for the rest (test `defaults_and_partial_files`). The `set` test command can store any value, including one outside the arrays.

## What it reads

Environment: `LOCALAPPDATA`, `TEMP`/`TMP` (via `std::env::temp_dir`), `SystemRoot`, `ProgramData`, `USERPROFILE`, `APPDATA`, `ProgramFiles`, `ProgramFiles(x86)`, `ProgramW6432`, `PUBLIC`, `OneDrive`; known folders (`known_folders`, `downloads_folder`). Processes running (Toolhelp). Recycle Bin totals (`SHQueryRecycleBinW`). Drive list (`GetLogicalDriveStringsW`, `GetDriveTypeW`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW`).
