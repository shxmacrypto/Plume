# Plume's languages

English and French are written in each app. The other languages are translations kept here and turned into Rust
by `generate.py`.

- `python extract.py`: writes `en/<app>.json`, every text of every app with a number (`id`), its English and its French.
- A translation is `<code>/<app>.json`: `{"<id>": "the text in that language", ...}`.
- `python check.py <code> [app]`: every text there, same `{placeholders}`, line breaks and spaces, not much longer.
- `python generate.py`: writes each app's `i18n_more.rs` from the translations that pass.

A text without a translation is shown in English.

The installer (`launcher/`, PlumeSetup.exe) is `setup`: its texts are `EN`/`FR` in `launcher/src/i18n.rs`, its
translations `<code>/setup.json`, and `generate.py` writes `launcher/src/i18n_more.rs`.

Plume Web has two parts:
- `web`: its interface (a web page). `node web_extract.js` writes `en/web.json` from the `TXT.en`/`TXT.fr` tables of
  `apps/web/src/ui/*.js` (a text is known by its key); `generate.py` writes `apps/web/src/ui/i18n_more.js`.
- `web-native`: what it writes from Rust (uninstall and closing dialogs, the focus page, the reader bar, the ruler and
  color picker tips, import, extension and update errors, the names it gives Windows). They are `tr("English")` with
  the French table in `apps/web/src/i18n.rs`, like the other `tr` apps: `extract.py` writes `en/web-native.json`,
  `generate.py` writes `apps/web/src/i18n_more.rs`. Run both extractions after the texts change.
