# apps/clean: traps and invariants

Read this before changing anything that lists or removes files.

## Invariants

- **Nothing is ticked for the user** for review kinds (old downloads, large, duplicates, empty folders); non-review kinds start with every item selected but the suggestion itself unticked (module comment of `clean.rs`).
- **Every removal goes through `remove` / `remove_empty` / `empty_bin`**, which apply `allowed`, `named_exactly` and the file-id check `still`. An item without an id is never removed.
- **Identity is checked again just before removal** (`file_id`, opened as a reparse point). Reason (comment on `FileId`): a folder on the way swapped for a junction would lead elsewhere.
- **Links and junctions are never followed**: by the scan (`LINK`), by `size_of`, by `empty_tree`, by removal.
- **The last copy of a duplicate group always stays** (`duplicates_to_remove`), even if all were ticked.
- **An old download changed since it was listed stays** (`download_unchanged`: size and newest date).
- **A folder something works in stays whole** (`in_use`, in `remove`): never half of the files of a running program.
- **The rights may be another account's** (`Places::other`): nothing of a profile nor of a Recycle Bin is touched then.
- **Every date of a suggestion comes from `last_touched`**, at the listing and just before the removal: both must read the same thing.
- **A large file rewritten since the scan stays** (`unchanged`: size and modified time).
- **A temporary file touched in the last 24 hours stays**, and one written in since the measure too.
- **What is sent from the map goes to the Recycle Bin or stays** (`to_bin`): never deleted for good.
- **The Recycle Bin is emptied before anything is sent there** (`to_clean` puts it first).
- **A browser that runs keeps its cache**: read at the measure (`blocked`) and again at the cleanup (`clean`).
- **A node number belongs to one scan**: `start_scan` closes the menu and the question about a file of the previous tree; `ask_bin` and `Tree::forget` ignore a number past the end.
- **The place of a suggestion changes at each measure** (what holds nothing goes to the end): the list being reviewed is followed by its kind (`place_after`).
- **With a question open, only Enter and Esc act** (`App::key`).
- **Texts with several holes are filled by name** (`i18n::filled`, `named`): a translation may move them.
- **Empty folders are re-read** before removal and removed bottom-up with `remove_dir`, which refuses anything non-empty.
- **The sandbox never reaches outside itself** and never uses the real Recycle Bin.
- **TEMP is trusted only if it looks like a temp folder** and neither it nor its canonical path is or holds a guarded folder.

## Things that look wrong but are right

- Recycling is on, yet empty folders are removed directly: they hold nothing to get back (confirmation says so).
- The Recycle Bin suggestion has no items; its size comes from Windows.
- A scan of a system folder offers no large files, duplicates or empty folders at all (`root_protected`): `protected` only sees the part below the scan root.
- Hard links of one file are not duplicates (removing one frees nothing).
- Cloud-only (OneDrive online-only) files count 0 bytes and are never large or duplicates.
- `allowed` refuses only exact top folders; their children are allowed, because the rules decide what is offered.
- `failed` in the result also counts items changed or swapped since listing, not only files in use.

## Windows quirks handled

- Names ending in a dot or space, device names: `GetFullPathNameW` rewrites them, so they are refused (`named_exactly`).
- `IFileOperation` stops at the first error unless `FOFX_EARLYFAILURE` is cleared.
- What the Recycle Bin cannot take is deleted for good by Windows without asking: said in the confirmation.
- Sizes are decimal (1000), like Windows' drive bars.
