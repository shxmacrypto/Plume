# tools: the translation scripts (tools/i18n)

Read this when you change `tools/i18n/*.py` or `web_extract.js`, or need the exact file formats and rules of extraction and generation. How to add a text or a language: `docs/ai/global/i18n.md`.

Never open the translation files whole (`tools/i18n/<code>/*.json`, about 2 million tokens in all).

## Files

| File | Role |
|---|---|
| `common.py` | `ROOT`, `HERE`; `LANGS` (9 × (code, Rust variant, own name)); **TR_APPS**, **TR_OUT**, `PAIRS`, **STRUCT_APPS**, `SETUP`; Rust literal helpers `LIT`, `unescape`, `escape`, `read` (UTF-8, CRLF → LF), `load(code, app)`, **struct_body(text, name)** |
| `extract.py` | writes `en/<app>.json` for every `tr`, struct and setup app |
| `web_extract.js` | writes `en/web.json` from Plume Web's JS tables |
| `check.py <code> [app]` | reports what is missing or wrong in one language |
| `generate.py` | writes every generated table |
| `README.md` | short human guide |
| `en/<app>.json` | the source texts with their ids: 27 files from these scripts (apps, `suite-pages`, `web`, `web-native`, `mail-words`, `setup`) plus `site.json`, written by the website's extractor |
| `<code>/<app>.json` | translations, `{"<id>": "text"}` |

## `en/<app>.json` formats

```json
{"app": "boost", "kind": "tr", "items": [{"id": 0, "en": "(not set)", "fr": "(absent)"}]}
{"app": "viewer", "kind": "struct", "items": [{"id": 3, "field": "title", "n": 0, "en": "...", "fr": "..."}]}
{"app": "web", "kind": "js", "items": [{"id": 7, "key": "settings", "en": "...", "fr": "..."}]}
{"app": "site", "kind": "site", "items": [{"id": 0, "en": "...", "fr": "...", "field": "text"}]}
```

## `extract.py`

- Ids: **old_ids** reads the existing file; a text keeps its id (key = its English for `tr`, (field, n) for struct); new texts get `max(id) + 1` onwards. A text that disappears leaves the file (its translations are then ignored). Old files without `n` are numbered in id order.
- `tr` apps: arms of the French table matched by `ARM` (`"English" => "French"`, optionally `=> {`), unless the app's file is itself a `PAIRS` source; then the pairs of `PAIRS` (regex: opener, then `n` string literals separated by commas; which literal is English and French given per entry). Skipped: English `"fr"`/`"en"` (the language switch), an empty English, an English already seen.
- Struct apps and `SETUP`: **struct_body(text, "EN")** and `"FR"` (brace matching aware of strings), `lits` gives each literal with its field (last `name:` before it) and index; the two lists must have the same length (`assert`).
- Prints each app's count and the total.

## `web_extract.js`

Reads every `apps/web/src/ui/*.js` except `i18n_more.js`: in `i18n.js` the object literal after `const TXT` (`literal` skips strings, templates and `//` comments, then `eval` of the object); in every file the `Object.assign(TXT.en|fr, {...})` blocks. Ids by key, new keys get the next id; French defaults to the English when missing. Run with `node tools/i18n/web_extract.js`.

## Checks (`check.py`, and `good` in `generate.py`)

`HOLE` = `[{][a-zA-Z0-9_]*[}]|%[sd]|<[^<>]{1,12}>`. A translation fails when: missing or blank (English not blank); placeholders differ (sorted lists); count of `\n` differs; leading/trailing whitespace differs; `width(t) > max(len(en), len(fr)) * 1.6 + 8` (`width`: characters at U+2E80 and above count 2). `check.py` prints up to 12 problems per app, counts translations of texts that are gone (ignored), lists apps with no file, and exits 1 on any error or missing file.

## `generate.py`

- `tr` apps → `i18n_more.rs` next to the app's file (or **TR_OUT**: `apps/mail/src/app/words_more.rs`): header comment, `pub fn tr(en: &str) -> Option<&'static str>` matching `plume_ui::lang::more()?` to `to_<code>(en)`; one `#[rustfmt::skip] fn to_<code>` per language with a `match` of English → translation. Translations equal to the English are left out. A language with none gets no arm; an app with none gets a stub returning `None`.
- Struct apps → `i18n_more.rs` with `static <CODE>: Strings = Strings {...}`: the `EN` body with each literal replaced by its good translation (else the English stays), and `pub fn strings() -> Option<&'static Strings>`. Imports `use super::i18n::{Lang, Strings};` when the body names `Lang::`, else `use super::i18n::Strings;`; `plume_ui::lang::Lang` is imported as `Plume`.
- Plume Web → `apps/web/src/ui/i18n_more.js`: `TXT.<code> = {key: text, ...};` (JSON-escaped).
- Installer → `launcher/src/i18n_more.rs` with `pub fn strings(lang: Lang)` and the installer's own `Lang`.
- Files are written only when their content changes (no needless rebuild). Prints per language how many texts are good.
- `escape` writes control characters and bidi marks (`BIDI`) as `\u{..}` so generated Rust stays readable and safe.

## Traps

- Editing an English text in the code gives it a new id: every language loses it until retranslated (shown in English meanwhile).
- Two places with the same English in a `tr` app share one translation; for different meanings use a separate mechanism (Plume Boost's `each`).
- Struct fields are matched by position inside the field: reordering literals inside an array field shuffles translations; run `extract.py` and re-check.
- `generate.py` reads `en/<app>.json`, not the code: run `extract.py` first.
- `en/site.json` is written by the website's script (`docs/ai/global/website.md`); `generate.py` does not use it.
