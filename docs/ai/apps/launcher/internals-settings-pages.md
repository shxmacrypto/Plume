# apps/launcher (Plume Launcher app): Windows settings pages
Read this when you add a Windows settings page, its words in a language, or change how pages are found.

Code: `src/pages.rs`. The largest hand-written file of the app; do not read `PAGES` or the language tables whole, search them.

## Data

- `Page { uri, en, fr, words }`, built with `p(uri, en, fr, words)`. `words`: comma-separated keywords in English and French (and words shared by every language: Bluetooth, USB, VPN, Wi-Fi…).
- `PAGES`: 67 entries, every `uri` starts with `ms-settings:`; the last one is `ms-settings:` itself ("Settings"). Two entries share `ms-settings:powersleep` ("Power & sleep" and "Screen timeout").
- `MORE_WORDS`: `[("es", ES), ("de", DE), ("it", IT), ("pt", PT), ("nl", NL), ("pl", PL), ("tr", TR), ("ja", JA), ("zh", ZH)]`; each table has exactly one `(page.en, "word, word…")` per page (test `more_words_cover_every_page`). No short word of a language stands alone there ("red", "per", "con", "met"): it would become a keyword for people who speak another language (comment).
- `Page::title(french)`: the page name in the interface language: `i18n_more::tr(en)` for the nine other languages, else `fr` or `en`.

## Search (`search(q, french) -> Vec<(&Page, i32)>`, q folded)

For each page, best of:

| Match | Score |
|---|---|
| name in the interface language (en or fr) | `score` if ≥ 500 |
| name in the other of en/fr | `score` − 40, if ≥ 500 |
| name in the interface language when it is one of the nine others | `score` if ≥ 500 |
| an en/fr keyword (`keyword_score`) | `keyword_total(s, own = true)` |
| a keyword of a `MORE_WORDS` language | `keyword_total(s, own = that language is the interface's)` |

`keyword_score`: `score` ≥ 500 **and** the keyword or one of its words starts with q, or q has several words each starting a word of the keyword. Letters inside a word or initials do not count: with eleven languages they would send everyday words of one language to pages of another ("der" is not "screen reader", "las" not "launch at startup"; comment).

`keyword_total(s, own)`: whole keyword typed (s = 1000) → 910 own / 900 other; otherwise s − 160 own / s − 200 other. So a keyword typed whole beats a longer page name it only starts ("update" → Windows Update, not Update history), but not a name typed whole.

In `ui::results` each page row gets the kind bonus +10 and history boost; at most 5 rows; target is the `uri`, icon the Settings app (`icons::SETTINGS_APP`).

## Tests (`pages.rs`)

`keywords_both_languages`, `every_page_is_well_formed`, `nothing_for_noise` ("note" finds nothing in French), `more_words_cover_every_page`, `whole_keyword_beats_a_longer_name`, per-language tests through `check(lang, cases)` (`finds` + `no_noise`), and `every_interface_language`: the test binary runs itself once per language with `PLUME_SUITE_LANG=<code>` and `PLUME_LAUNCHER_PAGES_CHILD=1` (`--test-threads=1`, filter `pages::tests::`), because the language is chosen once per process.

## Add a page

1. Add `p("ms-settings:…", "English name", "Nom français", "words, mots")` to `PAGES`.
2. Add one line `("English name", "words…")` to each of `ES`, `DE`, `IT`, `PT`, `NL`, `PL`, `TR`, `JA`, `ZH` (the test fails otherwise).
3. Add the page name to the translations so `i18n_more::tr(en)` gives it in each language (project i18n tools; never edit `i18n_more.rs` by hand).
4. `cargo test -p plume-launcher pages` (the language test runs the binary eleven times).
