# fex-core: NTFS change journal without administrator rights

Read this when you touch `src/usn.rs` or how the index learns which folders changed.

## Idea

Windows records every create, delete, rename and write in the NTFS change journal (USN journal). An ordinary user can read it with `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`. File names are not returned in that mode, but each record gives the NTFS id of the **parent folder** of the changed item. That is enough: the caller re-lists only those folders (`Index::sync_dirs`). The volume handle is opened for one read and closed (`Volume` closes it on drop): no handle stays on the disk.

## Constants

| Name | Value | Why |
|---|---|---|
| `FSCTL_QUERY_USN_JOURNAL` | `0x0009_00F4` | journal id, first and next USN |
| `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` | `0x0009_03AB` | read records without admin rights |
| `VOLUME_ACCESS` | `0x0020 \| 0x0010_0000` | FILE_TRAVERSE + SYNCHRONIZE: the minimum, granted to every user on a volume |
| read buffer | 64 KiB (`vec![0u64; 64 * 1024 / 8]`, 8-byte aligned) | |

## API

- `Position { journal: u64, next: i64 }`: `journal` changes when the journal is recreated (old positions become worthless); `next` is the next USN to read.
- `position(root) -> io::Result<Position>`: current end of the journal. Error when the volume has no journal (FAT, exFAT, network) or access is refused.
- `read(root, from, changed: &mut dyn FnMut(u64)) -> io::Result<Read>`: calls `changed(parent_id)` for every record since `from` (often many times the same id). Returns `Read::UpTo(new_position)` or `Read::Lost`.

`open(root)`: takes the first character of the root (must be an ASCII letter) and opens `\\.\X:` with `CreateFileW`, sharing read, write and delete. A UNC root or empty path → `InvalidInput`.

## `read` step by step

1. `query`: `FSCTL_QUERY_USN_JOURNAL` into an 80-byte `USN_JOURNAL_DATA_V0`; uses UsnJournalID (offset 0), FirstUsn (8), NextUsn (16). Less than 24 bytes returned → `InvalidData`.
2. `journal != from.journal` or `from.next < FirstUsn` → `Read::Lost` (journal recreated, or old records already purged).
3. Loop: input is a 48-byte `READ_USN_JOURNAL_DATA_V1`: StartUsn = `next` (0..8), ReasonMask = `u32::MAX` (8..12), ReturnOnlyOnClose, Timeout and BytesToWaitFor left 0, UsnJournalID (32..40), MinMajorVersion 2 (40..42), MaxMajorVersion 3 (42..44).
4. Errors: `ERROR_HANDLE_EOF` → stop normally. Win32 codes 1178..=1181 (journal being deleted, not active, entry deleted...) → `Read::Lost`. Anything else → `Err`.
5. Output: first 8 bytes = next USN to ask for; then records. Each record: length at +0 (must be >= 60 and fit), major version at +4. Version 2: parent id (64 bits) at +16. Version 3 (128-bit ids, record length >= 76): parent id at +24, of which the low 64 bits are the usual NTFS id. Other versions are skipped.
6. Stop when the new next USN does not advance or the output held only the 8-byte header; else continue from it.
7. `Read::UpTo(Position { journal, next })`.

## How the app uses it

FEx (`apps/fex/src/app/search.rs`, `catch_up`): keeps one `Position` per fixed volume, reads every 1.5 s, maps parent ids through `Index::dir_by_id` for the roots of that volume, ignores ids it does not know (a new folder is found when its parent is re-listed), then syncs those folders in batches. `Read::Lost` at start → full rebuild; during watching → that volume is no longer followed until the next open of the index. Details in the FEx docs.

## Limits

- Only volumes with an NTFS (or other USN-capable) journal; removable and network drives, and fixed ones without a journal (exFAT, FAT32), are handled by periodic full re-reads in FEx instead.
- Records do not say what changed; any record re-lists the whole parent folder.
- The low 64 bits of a version 3 id are assumed to equal the id returned by `FileIdBothDirectoryInfo` (`listing`). Not established for ReFS volumes: no test covers them.
