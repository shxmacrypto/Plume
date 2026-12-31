# viewer: features

Read this when you need the list of user-visible behaviour, with the item that does it and its limits.

| Feature | Item | Limits, default |
|---|---|---|
| PC ID, one-time code, QR code | `Store::load`, `crypto::new_code`, `App::qr_text` | 9 digits; 8-char code; QR = `{relay}/#{id}.{code}` |
| New code | `Id::NewCode` | also renewed after each code session |
| Connect from any browser | `relay/public/` | phone or computer; nothing installed |
| Person at the PC accepts (code) | `Action::Ask`, `paint_ask` | 60 s, then refused |
| Permanent password (no prompt) | `Store::set_password`, `Mode::Password` | 8+ chars, trimmed; PBKDF2 key sealed by DPAPI |
| Lockout after wrong secrets | `gate::Gate` | 5 in a row per address → 5 min for that address |
| Password guard | `Gate::guarded` | 20 wrong tries in an hour (all addresses) → password logins need Accept for an hour or until one is accepted |
| One session at a time | `Gate.busy` | others get `busy` |
| Screen sent as changed JPEG tiles | `src/capture.rs` | 256 px tiles; halved above 2560 px wide; 2 frames in flight |
| Several screens | `capture::screens`, viewer "Next screen" | main screen first; cycles |
| Mouse (5 buttons), wheel, keys on any layout, typed text | `src/input.rs`, `relay/public/keys.js` | a key is played by its place; where this PC's layout has another character there, the character itself is typed; text up to 500 chars per message; keys/buttons released at the end |
| Special keys (Ctrl, Alt, Shift, Windows, Esc, Tab, arrows, F1-F12…) | `#keys` bar of the page | Ctrl, Alt, Shift and Windows wait for the next key; arrows, Delete, Tab and Page keys repeat while held |
| Clipboard, both ways | `src/clip.rs`, `App::clip_wanted`, the page's clipboard sheet | texts only, 200,000 characters; the person at the PC says yes once per session, or for good with "Share the clipboard"; a text marked private by a password manager is never given |
| Files, both ways | `src/files.rs`, `App::on_files`, `App::offer_files`, the page's files sheet | to the PC: 50 files and 2 GB at once, the person says yes to each lot or to all of the session, saved in Downloads beside what is there, marked as from elsewhere, never opened; to the device: chosen at the PC, 50 files and 500 MB, the device says yes, then a tap on each name keeps it; one transfer at a time; nothing of it shows with a page that does not know files |
| Coming back after a cut | `Gate::new_ticket`, `comeBack` | 3 minutes, the same device only, nobody is asked again; Disconnect on either side ends it |
| The PC stays awake | `plume_ui::awake::screen` | while a session is linked |
| Turned screens | `capture::turned` | 90°, 180°, 270° shown upright |
| Touch gestures | `viewer.js` | tap, long press (right click), drag, pinch zoom up to 6×, two-finger wheel |
| Full screen, right-click toggle | viewer bar | |
| Visible control | `App::signal` | window forward, red banner, title and tray tip name the device; balloon with the password; cannot be hidden while linked |
| Disconnect | `Id::Disconnect`, viewer "Disconnect" | goodbye message to the other side |
| Keeps running when closed | `App::update_keep` | only with a password, a session or a pending ask |
| Start with Windows | `sys::set_autostart` | off by default; `--background` |
| Windows Firewall fix | `firewall::elevate("allow")` | one UAC prompt; rule removed on uninstall |
| Control another PC | `Id::OpenViewer` | opens the relay page |
| Plume Suite Today line | `today::publish` | device name and since when |
| Languages | `src/i18n.rs`, `relay/public/words.js` | window: Plume's language; page: the browser's |

## Limits stated in the README

- The lock screen of Windows and the UAC prompt cannot be shown nor controlled: the page says so (message 6) until they are gone.
- Windows refuses input into windows of elevated programs unless Plume Viewer is elevated.
- Some networks block direct links; the relay can hand out TURN servers when it has a TURN key, otherwise only STUN is used.
