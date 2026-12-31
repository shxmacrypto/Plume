# apps/clean: features

Read this when you need to know what Plume Clean shows and does, page by page, with the code that does it and its defaults.

Plume Clean (`plume-clean.exe`) shows drives, scans a drive or folder into a map, and suggests what can be removed. Nothing is ticked for the user; removal goes to the Recycle Bin by default. Nothing goes online; scans stay in memory.

## Drives page (`src/ui/paint.rs` `paint_drives`, `src/drives.rs`)

- One row per fixed (type 3) and removable (type 2) drive with total > 0 (network, optical, RAM drives left out): title "Label (C:)" or "Local Disk"/"USB drive", "{free} free of {total}", bar and used %, Scan button ("Scanning…" on the one running).
- "A folder" row: "Choose a folder…" (folder picker; test builds answer from `PLUME_TEST_FOLDER`).
- "Last scan: {path}, {size}" with "Open the map".
- Drive list refreshed on page open, on F5, after a cleanup and on `Event::Devices` (a drive plugged or removed). The sidebar shows the free space of up to 4 drives on every page.
- `PLUME_CLEAN_SANDBOX` adds the sandbox folder as a drive "Test folder".

## Map page (`src/ui/map.rs`)

- While scanning: "Scanning…", "{n} files so far", a moving stripe, Stop.
- After: clickable breadcrumb (only the end when too long), Up, Rescan, Plume FEx, Explorer buttons; line "{path} · {size} in {n} files · read in {t}" (one file: only its size, `size_in`) and " · some folders could not be read" when the root is `UNSURE`/`DENIED`.
- Treemap of the current folder (click a folder to enter, a file to select, double-click a file: show it in Explorer).
- List: "In this folder" or "Biggest files" (500 under the current folder); sort by Name, Size, Changed; double-click a folder enters, a file shows in Explorer.
- Right-click on a block or row: Open here (folder) / Open (file, with its app), Show in Explorer, Open in Plume FEx, Copy path, Never suggest it / Suggest again, Send to the Recycle Bin… (also Del on the list): asks first with the size as it is now; the map follows without a new scan ([internals-removal.md](internals-removal.md)).
- See [internals-scan.md](internals-scan.md).

## Cleanup page (`src/ui/cleanup.rs`)

- Opening it the first time measures every suggestion on a worker ("Measuring…"). Heading "{size} can be freed safely. Nothing is ticked until you choose."; Refresh (F5).
- Card at the top (`paint_total`): what is selected (counted up), "Clean selected", the drive's bar with the part to be freed, "{free} free now, {after} after" (or "once the Recycle Bin is emptied", `App::to_bin`). The drive is the one most of the selection is on (`clean::main_drive`), named ("D:") when it is not the profile's; while cleaning, a progress bar (one step per suggestion).
- Rows in two groups (`groups`): "Safe to clean" with "Tick all" / "Untick all" (`safe_rows`: not blocked), and "Look before you clean" (Recycle Bin, old downloads, large files, duplicates, empty folders). A last line names what holds nothing.
- A row (the whole of it ticks): icon, title, explanation (two lines max), size and count, what blocks it (`blocked_text`), and its button: Scan (scan-based, no scan), Find duplicates / Stop with bytes read, Review (review kinds, "{a} of {b} ticked").
- Ticking a review list with nothing picked opens its review page; left with nothing picked (`close_review`), it is not ticked.
- What a cleanup removed leaves the scan (`clean::gone`, `App::forget`): it is offered no more and the map follows.
- Review page: rows with a tick, size (or "empty"), date; Tick all, Untick all, "Tick all copies but the oldest" (duplicates), Done; right-click or the menu key: Open, Show in Explorer, Copy path, Never suggest it, Never suggest its folder (not a drive's root, nor for old downloads).
- "Never suggest it" (`App::never`): the thing leaves every list at once and stays in `Settings::never`; what is in it, and a folder that holds it, are not suggested either. The map can still send it to the bin: that is asked for by name.
- A window that runs with another account's rights (`Places::other`): only the three Windows kinds, removed for good, a line that says why, and nothing goes from the map.
- Row "Some of Windows' own files need administrator rights." + "Restart as administrator" at the end of the safe group when an admin kind is blocked: confirmation dialog, then `runas plume-clean.exe --cleanup` and this window closes (never in a test build or sandbox).
- Confirmation "Clean now?" listing each suggestion and what happens (Recycle Bin, for good...).
- After a cleanup the card says "{size} freed.", what was left, the drive's free space before and after (`App.gain`), and "Empty the Recycle Bin" (`Hit::EmptyBin`, asks first) when what was cleaned went there. OK, or a new tick, closes it.
- Rules: [internals-rules.md](internals-rules.md); removal: [internals-removal.md](internals-removal.md); duplicates: [internals-dupes.md](internals-dupes.md).

## Settings page (`src/ui/settings_view.rs`)

- Look: Theme System / Dark / Light; Language (menu: System, then every Plume language by its own name).
- Cleanup: "Send to the Recycle Bin" switch (default on); Old downloads "Not touched for at least" 30 / 90 / 180 / 365 days (default 90); Large files from 100 MB / 500 MB / 1 GB / 4 GB (default 500 MB); Duplicate files from 1 / 10 / 100 / 1000 MB (default 10 MB). Changing a limit re-measures (and resets found duplicates for `dup_mb`).
- "Never suggested", only when something is: a row per file or folder, with "Suggest again" (`Hit::Again`).
- About: "Nothing goes online. Scans stay on this PC and are not saved."

## Messages

Toasts (4 s): "Scan stopped.", "Path copied.", "Windows could not open it.", "Plume FEx is not installed. Install it from Plume Suite.", "A test build does not restart as administrator.", "Windows did not give administrator rights.", and what became of a file sent to the Recycle Bin (`App::binned`).

## Units

`human(bytes)` uses decimal units (1000), B/KB/MB/GB/TB (French o/Ko/Mo/Go/To) and 0 to 2 decimals. The decimal mark follows the selected language.
