# viewer: the session (WebRTC, screen capture and encoding, input)

Read this when you change `src/rtc.rs`, `src/net.rs`, `src/capture.rs`, `src/input.rs`, `src/clip.rs`, `src/files.rs`, or the session half of `relay/public/viewer.js`.

## Transport (`src/rtc.rs`)

- Stack: `str0m` 0.25 with the `wincrypto` feature (Windows crypto for DTLS), data channels only, over one UDP socket per address of this PC (`Sockets`). No media tracks.
- `rtc::start(offer, answer_cb, events_cb)` spawns thread "session" and returns `Session { stop, done }`.
- Local candidates: a host candidate for each of `net::addresses()` (one per network this PC is on, the way out first, so a phone on the same Wi-Fi is reached even while a VPN takes the traffic; public IPv6 included, the changing ones preferred; 8 at most; loopback if none) and, unless `PLUME_VIEWER_NO_STUN`, a server-reflexive one from `public_addr`.
- `public_addr`: STUN binding request (hand-written, magic cookie `0x2112A442`, 3 tries × 400 ms, 250 ms reads) to the first STUN server the relay handed out with the last join (`use_ice` / `stun_of`: `stun:` URLs of the list, default port 3478), then the built-in `STUN` = `stun.cloudflare.com:3478`. IPv4 only. Reads XOR-MAPPED-ADDRESS or MAPPED-ADDRESS. TURN entries are not used by the PC.
- `accept_offer` gives the answer SDP to the `answer` callback (`Ok`); the UI signs it and sends it (`gate::answer`). A bad offer gives `Err`, and the viewer is refused with `offer`.
- Every browser offer form is accepted (test `every_browser_offer_is_accepted`: no candidates, `.local` mDNS names, srflx with `raddr 0.0.0.0`, IPv6, TCP, TURN relay).

## Session loop (`run`, `Link`)

- Channels by label: `screen` (PC → viewer) and `input` (viewer → PC). Both open → `SessionEvent::Linked`, capture thread "capture" starts with a full frame wanted.
- Limits: no link within 25 s → "no link"; ICE `Disconnected` for more than 8 s → "link lost"; `rtc.is_alive()` false → "link lost"; channel closed without a goodbye → "link lost" (the phone may notice a cut first; its device may come back); viewer `{"t":"bye"}` → end.
- Socket waits: 4 ms while linked, 50 ms before; a Windows `ConnectionReset` on UDP is treated as a timeout.
- Pacing: `IN_FLIGHT` = 2. Each counted frame (ending in a frame-end message) needs an `{"t":"ack"}`; the capture gets a credit only while `sent - acked + asked < 2`. A slow network gets fewer frames, not more delay.
- Input channel messages: `ack`, `bye`, `screen` (next screen: `pick += 1`), `full` (ask a whole frame), `cg` and `cs` (clipboard, below), else handed to `Injector::handle`.
- The PC speaks on `input` too (`Session::say`, `Link::talk`): `{t:"can", clip, files, back, secs}` once linked, and the clipboard's answers. An older page ignores them; the page hides the clipboard until it hears `can`.
- End: `Injector::release_all`, capture dropped, goodbye byte `[4]` on `screen`, up to 300 ms to flush, `disconnect`. `Session::end_and_wait` (quit) waits up to 1 s for that.

## Screen messages (little endian, `src/capture.rs`)

| Type | Bytes |
|---|---|
| tile | `[1][u32 frame][u16 x][u16 y][u16 w][u16 h][jpeg]` |
| frame end | `[2][u32 frame][u16 width][u16 height][i16 cursor x][i16 cursor y][u8 visible]` |
| cursor | `[3][i16 x][i16 y][u8 visible]` |
| goodbye | `[4]` |
| screens | `[5][u8 shown][u8 count]` |
| covered | `[6][u8 yes]`: the lock screen or a UAC prompt hides everything; the last image stays |

Every message stays under `MAX_MSG` = 62 KiB.

## Capture loop (`capture::run`)

1. Screens (`screens`): `EnumDisplayMonitors`, primary first, then left to right. The screens are read again every 500 ms: one plugged in, unplugged, moved or turned keeps the screen being shown (`same_screen`). The viewer's `pick` goes to the next one; a change re-creates the duplication, clears the previous image and sends a `screens` message.
2. Source: DXGI Desktop Duplication (a turned screen comes unturned from DXGI: `turned` puts it upright; `Dxgi::new` finds the output of that monitor on any adapter, D3D11 device with BGRA support, staging texture, `AcquireNextFrame` with a 40 ms wait; a frame with `LastPresentTime == 0` is only a pointer move). On error it falls back to GDI (`gdi_grab`: `BitBlt` with `CAPTUREBLT` into a 32-bit top-down DIB, at most one grab per 66 ms, about 15 per second) and retries DXGI every 3 s.
3. No credit: only cursor messages when the pointer moves (polled every 15 ms).
4. Screens wider than 2560 px are halved (`halve`, 2×2 average); `Geom` (origin, scale, image size) is shared with the injector.
5. `changed_tiles`: `TILE` = 256 px tiles compared row by row with the previous image (all of them when `full`).
6. Each tile → 24-bit BGR → JPEG via WIC (`Jpeg::encode`), quality 0.78, else 0.55, else 0.30 until it fits; a tile that never fits is skipped.
7. Tiles + frame end are one counted `Frame`; the image becomes the reference.
8. A `full` request with no new image resends the last image whole.

Counters `capture::stats` (frames, tiles, bytes, grab µs, encode µs) appear in the test socket's `state`.

## Input (`src/input.rs`, `Injector`)

| Message | Effect |
|---|---|
| `{t:"mm", x, y}` | absolute move (`MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`), coordinates are pixels of the image sent, clamped, scaled, offset by the screen origin, mapped to 0..65535 of the virtual desktop |
| `{t:"mb", b, d, x, y}` | button 0 the main one, 1 middle, 2 the other, 3 back, 4 forward; down/up, with a move first; an up never pressed here is ignored. When the main button of this PC is the right one (`SM_SWAPBUTTON`), 0 and 2 are played swapped (`button`), since Windows swaps them again; a button comes up as it went down |
| `{t:"wh", dx, dy}` | wheel: browser pixels × 1.2, clamped ±2400; horizontal wheel uses `-dx` |
| `{t:"kd"/"ku", c, k, x?}` | `c` = `KeyboardEvent.code`, the place; `k` = `KeyboardEvent.key`, what the viewer typed; `x` = that key writes `k`. See "Keys" below; an up never pressed here is ignored |
| `{t:"tx", s}` | text (first 500 chars) as `KEYEVENTF_UNICODE` pairs; `\n`/`\r` as Enter |
| `{t:"combo", k:"win"}` | Windows key tap |

Held keys and buttons are remembered and released at the end of the session. Windows' UIPI blocks input into elevated windows unless Plume Viewer is elevated (module comment). Test builds with `PLUME_VIEWER_FAKE_INPUT=<file>` write one line per action instead.

## Keys (`plan`)

A key is played by its place (scan code, `place_of`), as a keyboard plugged in here would. When the layout in use here (that of the window in front, trait `Layout`) has another character at that place than the one typed on the viewer's keyboard:
1. with Ctrl, Alt or Windows held: the key which has that letter here (Ctrl+A stays Ctrl+A between AZERTY and QWERTY);
2. otherwise the character itself is typed (`KEYEVENTF_UNICODE`), with the held Ctrl and Alt let go first (`free_modifiers`).
Dead keys are left to this PC (`after_dead`). A message without `k` (an older page) is played by its place. The phone's keyboard has no places: its text comes as `tx`, or as `kd` with `c: ""` when a special key waits.

## Clipboard

| Message | From | Meaning |
|---|---|---|
| `{t:"cg"}` | viewer | the text copied on the PC, please |
| `{t:"cs", s, more, paste}` | viewer | a piece of a text to copy on the PC; after the last one, `paste` also presses Ctrl+V |
| `{t:"clip", s, more}` | PC | a piece of the PC's text (8,000 characters) |
| `{t:"clip", ok}` or `{t:"clip", no}` | PC | done, or why not: `wait` (the person is being asked), `denied`, `empty`, `private`, `long` (over `CLIP_MAX` = 200,000), `busy` |

Nothing is read or written before `App::clip_wanted` has a yes: "Share the clipboard" in the window, or the sheet's answer, which counts for that session only.

The question takes the front, so `ClipAsk::front` keeps the window that had it. After a yes, that window gets the front back (`sys::give_front`), and `App::paste_soon` (timer `PASTE`) presses Ctrl+V and says `ok` only once it is in front (`paste_now`, 1 s at most). If it closed, did not come back, or if Plume Viewer's own window is the one in front, nothing is pressed and the answer is `no: "busy"`: the text is on the clipboard all the same.

## Files

Channel `files` (ordered), made by the page after `can.files`. `files::Files` holds the state (idle, asked, receiving, offered, sending) and knows nothing of WebRTC; `Link::move_files` gives it to the channel after the screen: a piece of 16 KB leaves only when no tile waits and under 64 KB are on their way. Texts are JSON, the bytes of a lot follow each other in binary messages without marks (the announced sizes cut them).

| Message | From | Meaning |
|---|---|---|
| `put {id, files: [{n, s}]}` | viewer | wants to send these |
| `take {id}`, `no {id, why}` | PC | yes, or why not: `denied`, `busy`, `many`, `space`, `disk` |
| `got {id, n}` | PC | bytes written so far; the page keeps at most 1 MB ahead (over 4 MB the PC stops it) |
| `done {id}` | PC | all in Downloads |
| `give {id, files}` | PC | offers these |
| `ok {id}`, `no {id}`, `have {id}` | viewer | yes, no, all came |
| `stop {id}` | either | ends it; what was still on its way is dropped |

A cut link ends the transfer (nothing is taken up again); files picked on the phone while the link is away are announced once it is back.

## Viewer page side (`relay/public/viewer.js`)

- `RTCPeerConnection` with the relay's `iceServers` when it sent `{t:"ice"}`, else `PC_CONFIG` (STUN `stun.cloudflare.com:3478` and `stun.l.google.com:19302`).
- With a PC that asks for a proof, the page sends `proof` and waits for `go` (the relay's `ice` list arrives just before it) before building the connection; otherwise it builds it at the challenge.
- Creates the `screen` and `input` channels (ordered), gathers candidates (complete, or 2.5 s; 4 s with TURN), sends the whole offer signed. After a verified answer: 15 s to link. Once `input` opens the relay WebSocket is closed (not needed any more).
- Drawing: tiles decoded with `createImageBitmap` into an off-screen canvas, drawn on each frame end, then `ack`. The remote pointer is drawn unless the local mouse moved within 1.5 s.
- Touch: tap = click (or right click when the bar's right-click toggle is on), long press 550 ms = right click, one-finger drag = left drag (8 px threshold), two fingers = zoom 1..6× around the fingers, or wheel when not zooming. A touch that does not end as one (a second finger, `touchcancel`, the page left) goes through `dropTouch`: the button comes up where the drag began.
- Keyboard: `keydown`/`keyup` send `kd`/`ku` with place and character (`keys.js`; F5, F11, F12 without Ctrl are left to the browser; everything held is let go when the page loses the keyboard). The hidden `kbd` field is always filled with a few characters: what changed there is what was typed or erased (`typedChange`), corrected words included; an emoji of several characters is one Backspace (`backspaceStops`), other signs one each; languages composed on screen wait for the end of the word (`waitsForEnd`).
- `#keys`: the special keys. `#clip`: the clipboard sheet. `#files`: the files sheet (outside `#session`: files that came and are not saved stay in sight after the end). `#covered`: what cannot be shown (hidden at a cut: the PC says it again after the return if it is still so).
- Every step has a time limit, set by the step before (`limit`, `patience`): 12 s for the relay, 12 s for the challenge, 15 s after the proof, 20 s after the offer, 75 s once the PC says `wait` (its person has 60 s), 15 s to link. A page that slept past its limit first reads what came (3 s). While coming back, a limit leads to the next try. A cut (`lost`) goes to `comeBack` while the PC's ticket is valid.
- Bar: keyboard, special keys, clipboard and files (when the PC says `can`), Next screen ("1/2", only when count > 1), right-click toggle, full screen, Disconnect (`bye`).
- Screen Wake Lock is held while connecting and connected.
- `window.__viewer()` returns page state for tests; `window.__cut()` cuts the link as a lost network does.
