<p align="center"><img src="../../assets/brand/plume-viewer-256.png" width="96" alt="Plume Viewer logo"></p>

<h1 align="center">Plume Viewer</h1>

<p align="center"><b>Control this PC from your phone.</b> Scan a QR code, and the screen is yours.</p>

Plume Viewer shows this PC's **ID** (9 digits), a **one-time code** and a **QR code** holding both. Scan it with a
phone's camera, or type the ID and code on the viewer page in any browser: the person at the PC accepts, and the phone
sees the screen and uses the mouse and the keyboard. Nothing to install on the phone.

- **Fast**: only the parts of the screen that change are sent (256 px tiles, JPEG made by Windows), straight from the PC
  to the phone. Each frame is acknowledged, so a slow network gets fewer images instead of a growing delay.
- **Touch made for a PC**: tap to click, long press for a right-click, drag to drag, two fingers to zoom or scroll,
  the phone's keyboard to type (any language, accents included), a bar of special keys (Ctrl, Alt, Shift, Windows, Esc,
  arrows, F1 to F12) and full screen.
- **From a computer too**: in a browser, the mouse, the wheel and the keys work as on the PC itself, whatever the two
  keyboard layouts are.
- **Copy and paste between the two**, once the person at the PC says yes (texts only; what a password manager copies
  stays on the PC).
- **It comes back by itself** when the phone changes network or sleeps: the same device has three minutes, and nobody is
  asked again. The PC stays awake during a session.
- **Permanent password** (optional): for your own devices, connect without anyone accepting. Plume Viewer then keeps
  running near the clock when its window is closed, and can start with Windows.
- **Control another PC**: *Open the viewer* opens the viewer page; type the other PC's ID and code.

## Security

- The screen, mouse and keys travel **directly between the two devices**, encrypted (WebRTC: DTLS).
- The relay puts the devices in touch. The code and the password are not sent through it: the viewer proves it knows
  them by signing its offer (HMAC-SHA-256 with a key derived from the code, or PBKDF2 from the password), and the PC
  signs its answer. The signed offer and answer carry the encryption fingerprints, so nobody in between can take over.
- **The relay is trusted**, though: it serves the viewer page, and the signed offer it carries is enough for whoever
  runs it to search the one-time codes offline (they are short) or to try passwords from a list. Anyone can run their
  own relay (see `relay/README.md`).
- A one-time code needs **the person at the PC to accept** (60 seconds to answer), and changes after each session.
- **Five wrong codes or passwords in a row from one address lock that address out for 5 minutes**, not the PC: the
  owner still gets in from elsewhere. The relay also limits attempts per address and per ID.
- The permanent password is never stored: only the key derived from it, sealed by Windows for this user (DPAPI).
- While someone is connected, the window comes forward (even when Plume Viewer ran in the background) with a red
  banner that says who and a **Disconnect** button; it can be minimized, not hidden, until the session ends. Its title
  and the tip of the icon near the clock say who; with the permanent password, Windows also shows a notification.

Choose a long password: someone holding the relay could try to guess a weak one from a recorded connection.
A password may look like a code (8 small letters and digits): the page tries it both ways. Spaces before and after
are dropped.

## Limits of this version

- The **main screen** is shown first. On a PC with several screens the viewer's bar gets a **Next screen** button
  (it shows which one, as "1/2"): each tap moves to the next screen, and back to the first after the last.
- The lock screen and Windows' administrator questions (UAC) can be neither shown nor controlled: the phone says so and
  waits.
- Windows does not let a program control windows run **as administrator** (UAC prompts, some installers): they are
  visible but do not take clicks, unless Plume Viewer itself runs as administrator.
- Some networks (mobile data with shared addresses, strict company networks) block direct links between devices.
  The relay can hand out TURN servers for those once it has a TURN key (see relay/README.md); without a key,
  the devices use STUN alone and such networks still fail.

## Layout

```
src/main.rs      start, single instance, the icon near the clock, --background, --unregister
src/ui.rs        the window: ID, code, QR, password, accept prompt, session banner
src/gate.rs      who may connect: challenge, signatures, accept, lock after failures, coming back after a cut
src/relay.rs     the WebSocket to the relay (reconnects by itself)
src/rtc.rs       a session: WebRTC data channels (str0m), STUN, frame pacing
src/capture.rs   the screen: Desktop Duplication (GDI fallback), changed tiles, JPEG
src/net.rs       the addresses of this PC offered to the phone
src/input.rs     the viewer's mouse, wheel, keys and text, played with SendInput
src/clip.rs      the clipboard, once allowed
src/files.rs     files of a session, both ways, once allowed
src/crypto.rs    keys, signatures, DPAPI
relay/           the Cloudflare Worker and the viewer page (see relay/README.md)
```

## Tests

```
cargo test -p plume-viewer                                      # 48 unit tests (one captures the real screens)
cd relay && npm run dev  &&  node test/relay.test.mjs            # 19 relay checks (more in relay/README.md)
cargo build --profile fast -p plume-viewer --features test-hook  # build driven by a test socket
```

With `PLUME_VIEWER_TEST_PORT`, the test build answers JSON commands on 127.0.0.1 (`state`, `click`, `type`, `quit`);
with `PLUME_VIEWER_FAKE_INPUT=<file>` it writes the viewer's input to that file instead of moving the mouse.

## Windows Firewall

A phone on the same Wi-Fi reaches the PC directly; its browser hides its own address, so the PC can't open the way
first. On a network Windows calls *Public*, Windows Firewall drops it unless Plume Viewer is allowed. Plume Viewer reads
the rules (no rights needed) and, when they block it, shows a card with **Allow**: it runs `plume-viewer.exe --firewall
allow` as administrator (one Windows prompt), which removes any rule for the program (a *Block* left by a refused
Windows prompt) and adds an inbound *Allow* rule named "Plume Viewer". `--unregister` asks to remove it (`--firewall
remove`). Tests use `PLUME_VIEWER_FAKE_FIREWALL=<file>` (test-hook builds only) and never touch the real firewall.
