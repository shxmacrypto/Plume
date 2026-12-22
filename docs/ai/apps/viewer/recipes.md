# viewer: recipes

Read this when you make a usual change: a new input action, a new screen message, a pairing message, a relay change, a text, a window control.

## Add an input action (viewer → PC)

1. `relay/public/viewer.js`: `send({ t: "<name>", … })` from the gesture or the bar (`$('bar')` click handler, a `data-a` button in `index.html` with an icon and a `data-i-title` text key in `words.js`).
2. `src/input.rs` `Injector::handle`: a new arm. If it presses something, record it so `release_all` lets it go.
3. Session-level actions (not input) go in `Link::event` in `src/rtc.rs` (like `ack`, `screen`, `full`, `bye`).
4. An older PC must be able to ignore it, and the page must only offer it when the PC says it can (`{t:"can"}`).
5. Test with `PLUME_VIEWER_FAKE_INPUT` (add a line to `Injector::play`'s description) and extend `relay/test/page.test.mjs` and `relay/test/e2e.mjs`.

## Add a screen message (PC → viewer)

New type byte in the table of the `src/capture.rs` module comment, a builder like `cursor_msg`, send it as a `Frame` with `counted: false` (unless the viewer acknowledges it), and a branch in `onScreen` in `viewer.js`. Keep it under `MAX_MSG`.

## Change the pairing protocol

Both sides must change together: `src/gate.rs` (`Gate::on_message`, `answer`), `src/crypto.rs` (derivations), `viewer.js` (`keyFor`, `onSignal`, `offer`), `choose.js`. The page is served by the relay and updates when the relay is deployed; installed PCs update separately, so a new message must be ignored safely by older peers (unknown `t` is ignored by `Gate::on_message`; the page ignores unknown `t` too). Keep `same_as_webcrypto` and the `gate` tests passing; add a case.

## Change the relay

Edit `relay/src/worker.js` (keep `ice.js` and `source.js` importable by Node for their tests), run `npm run dev` and `node test/relay.test.mjs`, the Node-only tests, and `node test/docs.test.mjs` (README numbers must match the code). Deploying (`npx wrangler deploy`) is the owner's decision. A limit change must also be written in `relay/README.md`.

## Add a text

Window: a field in `Strings` (`src/i18n.rs`) with its English and French values; the other languages come from the generated `i18n_more.rs` (do not edit it; see the project translation guide). Page: a key in `relay/public/words.js` for every language (`node test/words.test.mjs`).

## Add a control to the window

A variant of `ui::Id`, drawing with `App::button` in the right card, the action in `App::act`. If it must work while an ask is open, add it to the allowed list in `Handler::event`.

## Version

Bump `apps/viewer/Cargo.toml` (`python tools/versions.py bump viewer patch`). Relay changes have no version: they go live on deploy.
