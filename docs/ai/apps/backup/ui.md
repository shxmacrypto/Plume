# backup: interface

Read this when you change a view, a control or an input of Plume Backup (`src/ui/mod.rs` for state and actions, `src/ui/paint.rs` and `src/ui/restore_view.rs` for drawing, `src/ui/status.rs` for the state of a plan).

## Painting and hits

Hand-drawn with plume-ui; buttons, choices, switches, fields, rows, menus, dialogs, messages and scroll bars are the shared controls ([parts](../../crates/plume-ui/parts.md)). `paint_all` redraws from state; every clickable element is registered in `hits` with an `Id` while drawn (`App::hit` registers only the visible part inside a scrolled list). A click is the same `Id` under press and release (`Event::MouseUp`). Dialogs (`confirm_delete`, `confirm_room`, `errors_open`: `errors_of` or `not_back`) clear `hits` and register only their own answers and the window buttons. Six scroll zones (`Zone`), wheel 60 px per notch, bars that drag (`Id::Bar`); scrolling the editor closes the open text field. Text fields are the plume-ui edit box placed over a drawn field (`Field::Name`, `Dest`, `Excludes`, `Find`); the text is in the draft as it is typed; Enter, Esc or losing focus closes the field, Tab goes to the next control. One menu at a time (`menu: Option<Menu>`: languages, plans, versions of a file), with arrows, Home, End, Enter, Esc.

Layout: side bar (Backups, Restore, Settings at the bottom; the backup in progress above it when another page is shown), page title at 44, page margin 28, pages 920 wide at most (Restore takes the whole width).

## Views

### Backups (`View::Plans`, `paint_plans`, `paint_plan`, `ui/status.rs`)

A sentence under the title for all plans, then one card per plan: icon and pill of its state, folders and destination, Back up now (or Stop), Restore, Edit; the problem in words with its remedy; four facts (last backup, next backup, size of the newest copy with the number of versions, free space), or the backup in progress (percent, files, bytes, time left, current file).

`State::of` (tested without a window): Running, Queued, Paused, Never, Fresh, Changed (another destination or one more folder since the last backup: "Not backed up yet"), Cloud (files only in the cloud, not decided yet: "Download and back up" or "Leave them out", `Id::CloudYes`, `Id::CloudNo`), Skipped (files left out: "See them" opens the list and reasons), Stopped, Failed (Edit or Try again; for a full destination with more than 3 versions, "Remove the oldest versions", which asks first), Away (destination missing while an hourly or daily plan needs it), Old (7 days without a backup although scheduled). `Facts::of` gives the four facts; sizes and space come from `info` (`engine::held`, `sys::space`), read with the presence check and after each run; unknown numbers are dashes. A plan that is alone also shows its last backups (`paint_recent`), a click opens one in Restore. Empty list: "Create a plan".

### Editor (`View::Edit`, `paint_edit`)

Sections: Name; Folders to back up (list with remove buttons, "Add a folder…"); Save to (field, "Choose…", the kind of place); When (Every hour, Every day + "From" hour stepper wrapping 0..23, When the drive is plugged in, Only when I ask); How (Versions / Mirror with an explanation; Versions kept, Oldest version kept; Removed files kept; Make room when the destination is full); Encryption (`paint_encryption`: the switch and the password twice for a new plan, "Recovery text…" for an encrypted one); Leave out (patterns field, Skip temporary files, Back up files that are only in the cloud, Check each copy); Paused; Save, Cancel, and for an existing plan "Delete the plan" with a question. Esc leaves the editor (or the question).

`save_draft`: name trimmed (empty → "Backup"), refuses no source or no destination, refuses `Overlap` at once (the other checks wait for the drive), gives a new plan its folder (`engine::free_folder`: unique among this PC's plans and not another PC's folder at the destination), re-reads `dest_serial` when the destination changed, saves and re-checks schedules. Deleting keeps the backups at the destination (message says so).

### Restore (`View::Restore`, `src/ui/restore_view.rs`)

Plan chooser (a drop-down when the names do not fit; the plans, then the other backups opened), the round button "Open other backups…" (a full button next to "Create a plan" when there is no plan), search field, list of backups (date; what each one changed: "12 changed · 1 removed", the number of files when it is not known; mirror; removed files), then the files: breadcrumb and Up with "Only what changed", or a list (`App::list`: results of the search, or the files the backup changed with New / Changed / Removed). Below: what is selected, "Its place: <path>" or why it has none, the drop-down of the file's other versions (`history`), "Restore to…", "Restore to its place". For backups of no plan, "Restore to…" is the main button. Messages for missing destination, no backup, empty folder, nothing found. Keys: arrows, Home, End, Enter (into a folder, or to the folder of a found file), Backspace (out of a list, then up), Esc (out of a list), Ctrl+F. See [internals-restore.md](internals-restore.md).

### Settings (`View::Settings`, `paint_settings`)

In the background: Start with Windows (Run value), Keep running near the clock (`background`). Notifications: when a backup is done, when a backup fails or skips files. Appearance: Language (a drop-down of System + every Plume language in its own name), Theme (System, Dark, Light). About.

## Tray

Icon near the clock with tip, left click shows, right-click menu Open / Back up all now / Quit ([internals-scheduling.md](internals-scheduling.md)).

## Toasts

Bottom message for 5 s (`say`), checked by the `TICK` timer (500 ms), which also refreshes the tray tip while a run goes on.
