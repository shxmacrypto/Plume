# backup: features

Read this when you need the complete list of what Plume Backup does for the user, with the code that does it, limits and defaults.

| Feature | Where (item) | Limits, defaults |
|---|---|---|
| Plans: sources, destination, schedule, mode, retention, excludes, verify, pause | `engine::Plan`, editor `save_draft` | defaults: daily at 12:00, versions, 30 kept, removed files 90 days, skip temporary files on, verify off |
| Destinations: folder, other disk, USB drive, network share | `sys::resolve`, `sys::place` | a USB drive found again by volume serial under another letter |
| Schedules: hourly, daily from an hour, on plug-in, manual | `ui::is_due` | 15 min wait after a failed or stopped attempt; plug-in also every 12 h if always there |
| Versions mode | `engine::run_versions` | complete dated copy per run; unchanged files hard-linked (copied on FAT32/exFAT) |
| Mirror mode | `engine::run_mirror` | one copy; removed files moved to `deleted\<date>` |
| Incremental comparison | `engine::same` | size + modified time; SHA-256 when only the time differs |
| Resume after interruption | `.partial` versions, `temp` folder, mirror meta | next run carries on; leftovers only taken from `temp` |
| Hidden files and folders kept hidden | `copy_file`, `set_hidden` | read-only attribute not kept |
| Files only in the cloud (OneDrive and the like) | `CLOUD`, `Ctx::left`, `Plan::cloud` | left out and asked about once per plan; never opened, so never downloaded, unless the plan says so |
| Excludes and temporary files | `Excludes`, `TEMP` | name or path patterns with `*` `?` |
| Links and junctions | `scan`, `no_link_under` | never followed in sources; refused in the backup folder (`Fail::Link`) |
| Verify | `Ctx::copy_once`, `hash_disk` | re-reads each copied file from the drive, past Windows' cache |
| Retention | `engine::prune` | by number and/or age, newest always kept; removed files by days |
| Make room when the destination is full | `Ctx::make_room`, `Plan::make_room` | off by default; oldest versions one at a time, 3 always stay |
| Previous versions from Plume FEx | `--versions`, `App::show_versions` | opens the restore view on a file or folder of the PC |
| Safety checks | `engine::check` | missing source stops the run; destination inside a source or source inside backups refused |
| State of a plan at a glance | `ui/status.rs`, `engine::held`, `sys::space` | last and next backup, size, free space, the problem with its remedy, the files left out and why |
| What a backup changed | `Meta::changed`, `engine::changes` | counts written by 2.0 and later; the list compares two versions on demand |
| Find a file | `engine::find` | by name, in the newest copy, the removed files, and the older versions that alone still hold a file; 2,000 results |
| Versions of a file | `engine::history` | the different contents, by size and date |
| Restore view | `snapshots`, `list`, `restore` | to its place or another folder; never overwrites (different file renamed "(before restore …)"); progress and Stop |
| Open other backups | `engine::plan_folders`, `App::open_others` | backups of another PC or of a deleted plan, from any drive or folder; read only; "Restore to…" only; forgotten when the app closes |
| What a restore could not put back | `App::not_back`, `paint_errors` | list with reasons, stays until closed |
| Encrypted backup | `src/lock.rs`, `ui/locked.rs` ([internals-encryption.md](internals-encryption.md)) | off by default, chosen when a plan is made: password (8 characters at least), recovery text to print or save; restored on another PC with either |
| Background and tray | `main.rs`, `sys.rs` | close hides when "Keep running near the clock" is on (default) |
| Start with Windows | `sys::set_autostart` | Run value with `--background` |
| Notifications | `App::notify`, `App::tell_away` | silent balloons; success and failure switchable; the same trouble of a scheduled run once a day; "No backup for N days" once a week while the destination is away |
| Today page of Plume Suite | `today.rs` | running plan and last/next backup; Plume Boost's plan left out |
| Command line for other apps | `cli.rs` | `--ensure-plan`, `--run-plan`, `--run`, `--versions`, `--background`, `--unregister` |
| Languages | `i18n.rs`, `i18n_more.rs` | English and French in `i18n.rs` (`tr` looks texts up by their English), the other Plume languages from the generated tables |
| Theme | `ui::theme` | system (Plume Suite → Plume Web → Windows), dark, light |

## What it does not do

- No network requests, no compression of backups, no cloud targets.
- An encrypted plan does not hide the names, folders, sizes and dates of the files; its password cannot be changed; an existing plan cannot be encrypted.
- No backup of the read-only attribute, of alternate data streams, ACLs or links.
- No setting for the window size or place (not saved).
