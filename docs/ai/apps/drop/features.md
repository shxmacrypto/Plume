# apps/drop: features
Read this when you need every behaviour of Plume Drop the person sees, the code that does it, its limits and defaults.

Paths start at `apps/drop/src/`. `App` is `ui/mod.rs`; painting in `ui/paint.rs`.

| Feature | Code | Limits / defaults |
|---|---|---|
| QR code to connect a phone | `paint::paint_qr` of `App::link` = `http://<LAN IP>:<port>/#<code>`, error correction M | grey square when no network or no server; whole device pixels per module |
| Address and Copy link | `Id::CopyLink` | "Copied" for 2 s; works for any browser on the LAN (another computer too) |
| New code | `Id::NewCode` | every phone must scan again |
| A phone asks to connect | `HubEvent::Ask` → dialog "{} wants to connect", Allow / Refuse (`paint_ask`, `App::answer`) | once per device; Esc refuses; other buttons blocked meanwhile, and a text being written is hidden until the answer; at most 16 waiting (4 per address) |
| Devices list | `paint_devices` from `Hub::devices` | states "Waiting for your OK", "Connected" (seen < 45 s), "Not connected"; button Disconnect, or Forget for a known device not connected (both `Hub::revoke`: its key is cancelled, its transfers stop; it may ask again and gets a new key) |
| Receive files | `/api/upload` ([internals-transfers.md](internals-transfers.md)) | to `Downloads\Plume Drop` (setting); never overwrites; a file cut on its way goes on from where it stopped, for 15 minutes; closing the window drops what is not whole; keeps 2 GiB free; marked as from the internet |
| Receive text | `/api/text` | copied to the clipboard (setting, default on; the card says so only if it was); 1 MiB max |
| Receive links | `/api/text` + `util::is_link` | opened in the browser only with the setting (default off) |
| Offer files | "Send files…", drop on the window, Ctrl+V of Explorer files, command line | the first 60 of one action; the phones see the newest 60 offers |
| Offer a folder | same, a folder path | one ZIP `<name>.zip` built while sent ([internals-zip.md](internals-zip.md)); 10,000 items, 64 levels |
| Offer text or a link | "Send text…" (compose field, Enter = send, Esc = cancel) | link if `http(s)://` and no spaces |
| Stop offering | history row "Stop" (`Hub::withdraw`) | a phone that is saving it stops too; an offer that only gave way to 60 newer ones is saved to its end |
| Picture previews on the phone | `/api/file/<id>?inline=1` | jpg, png, gif, webp, bmp |
| What arrives | `paint_arrival`, `App.got` | from whom, what, up to 3 pictures, Open / Show in folder / Copy (`card_buttons`: chosen from the newest file that has come; a program is only shown in its folder); files that follow each other from one phone are one arrival; the taskbar button flashes when the window is behind |
| History | `paint_history`, `row_acts`, `settings::Entry` | last 300 saved; a click opens (files, links) or copies (texts); folder or copy button, Stop (offers), menu "More" with the other actions: send it (again) to the phones, remove the line; pictures of received files; "saved by {}" and save counts; Clear keeps running and offered rows |
| Toasts | `App::say` | 4 s |
| Today line in Plume Suite | `today::publish` | last received file only |
| Single instance | `MARK`, `Event::Opened` | a second launch hands over its paths, also while the first is still starting (`plume_ui::launch`) |

## Settings view

| Row | Default | Code |
|---|---|---|
| Received files: folder, Open folder, Change… | `Downloads\Plume Drop` (Windows' Downloads, moved or not) | `Id::ChangeFolder` (`dialogs::pick_folder`, applies to the server at once), `Id::OpenFolder` |
| Received text: Copy it to the clipboard | on | `Id::CopyTextSwitch` |
| Received links: Open them in the browser | off | `Id::OpenLinksSwitch` |
| Language | System | drop-down list of System + 11 languages |
| Security, About | text only | |

## The connect part's status

With an address: the QR code, the address and the two buttons. Without: a card in place of the code, "Not on a network" ("Connect this PC to Wi-Fi or Ethernet.") or "Can't start" (no port). Until a first device has come: "If Windows Firewall asks, allow private networks."

## The phone side

See [internals-phone-page.md](internals-phone-page.md): send files (queue, progress, cancel, retry), send text, list of what the PC offers with Save / Open / Copy, picture previews, eleven languages.

## Network

Only the LAN server; no internet request (README "What goes online"). The port is 53917 or one of the next nine, else any free one. IPv4 address chosen by `net::lan_ip` ([interfaces.md](interfaces.md), [data.md](data.md)).
