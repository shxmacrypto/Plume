# viewer: the window

Read this when you change the window of Plume Viewer (`src/ui.rs`) or its texts (`src/i18n.rs`).

## Layout (`impl Handler for App` `paint`)

One column that scrolls, width `clamp(w - 56, 300, 860)`, from top to bottom. Controls are drawn by plume-ui's `parts` ([parts.md](../../crates/plume-ui/parts.md)).

1. "Control this PC from your phone"; the three steps (`paint_steps`, `i18n::steps`) until a device has connected once (`Store.used`), then the line "Scan the code with the phone's camera, or type the ID and the code on {site}." and a "How to connect" button (`Id::How`) that shows them again.
2. Firewall card (`paint_firewall`), only when `fw == Some(Blocked)`: "Phones on this Wi-Fi can't reach this PC yet", explanation, "Allow" (`Id::Firewall`).
3. Main card (`paint_main`): state (orange "Wrong codes were tried: that device is blocked for a few minutes" when any address is locked out, else green "Ready", orange "Connecting…", red "Offline"); "Your ID" as `123 456 789` and "One-time code" as `abcd efgh`, in `BIG` text, each with a copy button (`Id::CopyNumber`, `Id::CopyCode`; a check for 2 s), "New code" (`Id::NewCode`); "Copy the link" (`Id::CopyLink`: the text of the QR code); the QR code (white card, EC level M, whole device pixels per module) with "Scan to connect". The code is drawn in `c.secret`.
4. With a session, items 1 to 3 give way to the session card (`paint_live`): orange "{name} is connecting…" or red "{name} is controlling this PC", the time it lasts, how the device came in, and a red "Disconnect" (`Id::Disconnect`); a red line crosses the top of the window. A device whose link was cut: orange "{name} lost the connection. It can come back by itself for {time}." and a button to end it.
5. Password card (`paint_password`): "Permanent password"; off: "For your own devices: connect without anyone at this PC accepting." and "Set a password"; on (green): "On: your devices can connect with it while Plume Viewer runs." with "Change" and "Remove". Editing: a masked native field (hint "At least 8 characters") with "Save" and "Cancel"; Enter saves, Esc cancels; under 8 chars → toast "The password needs at least 8 characters."
6. More card (`paint_more`): "Start with Windows" switch (the whole row toggles, `Id::Autostart`); "Share the clipboard" switch; "Control another PC" with "Open the viewer" (`Id::OpenViewer`, opens `{relay}/` in the default browser).
7. "Last connections" (`paint_history`): the 5 last sessions (name, when, how long, code or password), "Clear" (`Id::ClearHistory`).
8. Toast, 4 s.
9. Accept prompt (`paint_ask`): "{name} wants to control this PC", "It will see your screen and use your mouse and keyboard. Only allow someone you know.", the time left as a bar, "Refuse ({seconds left})" and "Allow". Enter alone does nothing; Tab reaches Refuse first.
10. Clipboard sheet (`ClipAsk`): the device asks for the text copied here, or gives one; "Allow" (`Id::ClipAllow`) and "Refuse" (`Id::ClipRefuse`) count for the session. No answer in time = no.

11. Files (`paint_files`), under the session card, only when the device's page can: "Files" with "Send files" (`Id::SendFiles`), or the transfer with its bar and "Cancel" (`Id::StopFiles`); a second line says how the last one ended, with "Show in folder" (`Id::ShowFiles`) for files that came; that line stays after the session, until the next one.
12. Files sheet (in `paint_ask`, `Way::Asked`): names and size, "Refuse", "Allow", "Allow every file until this session ends" (`Id::FilesAlways`). No answer in 60 s = no; three refusals = not asked again in this session.

## Input

- Clicks fire on release over the same hit (`Id`), with mouse capture during the press.
- While an ask is shown, only Allow, Refuse, Min, Max, Close act; Esc refuses.
- `Area`: Max → `MaxButton`; Min/Close → control; the title strip → caption.
- Copy uses `Window::copy_text`.

## Timer

`TICK` (500 ms) runs while a toast, an ask, a session or a recent copy exists: expires asks, clears the toast after 4 s, re-shows a hidden window during a linked session, updates keep-running.

## Texts (`src/i18n.rs`)

`Strings` struct with one field per text (`title`, `hero`, `sub`, `your_id`, `code`, …, `tray_tip`), constant `EN` and its French counterpart; `i18n::strings(fr)` returns the generated table of another language when `plume_ui::lang` picks one (`i18n_more::strings`), else French or English. `i18n::fill` replaces `{name}`, `{id}`, `{site}`. A text outside the struct carries its eleven languages itself (`i18n::each`: the steps, "Copy the link", "Last connections"…). The language is fixed at start (no setting in this app).
