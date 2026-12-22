# music: lyric translation and Latin letters (romanization)

Read this when you change "Translate the lyrics" (MyMemory, DeepL), the DeepL key setting, or the readings of Korean, Japanese kana, Cyrillic and Greek lyrics in Latin letters.

Files: `src/translate.rs`, `src/romanize.rs`, `src/ui/lyrics.rs` (`translate_lyrics`, `translation_note`, `readings_of`), `src/ui/settings_view.rs` (group "Lyrics translation"). Settings `deepl_key` (string, default ""), `lyrics_latin` (bool, default false).

## Translation (only on the person's click)

- Target language: the interface's (`translate::target()` = `plume_ui::lang::current().code()`).
- `translate(lines, lang, key)` (own thread): kept answer → "already in the language" check → DeepL when a key is set, else MyMemory → result kept.
- Kept answers: `<data_dir>\translations\<fnv64 of the lines joined by \n>-<lang>.json` (`Kept { lang, service, same, lines }`), `.tmp` + rename, kept for good so the same words are never sent twice. Only `Lines` and `Same` outcomes are kept.
- `already_in(lines, lang)`: French/English by counts of common short words (`FRENCH`, `ENGLISH`; ≥ 12 words, ≥ 20 % hits, wrong-language hits ≤ 1/6 of hits); Japanese/Chinese by script (`already_in_script`: ≥ 12 CJK letters and ≥ 70 % of letters; Japanese needs kana ≥ 20 % of CJK; Chinese needs almost no kana and not more traditional than simplified characters from `SIMPLIFIED`/`TRADITIONAL`). Other languages: never presumed.
- Preparing requests: each distinct line once (`unique`, choruses come back), lines without letters skipped; long lines cut between words (`pieces`); grouped into batches one piece per request line (`batches`); answers rejoined per original line (`rejoin`), the same translation under every repeat. A translation that only repeats the line (same letters) is not shown (`worth`); all empty → `Outcome::Same`.
- `Outcome`: `Lines(Vec<String>)`, `Same`, `Limit { daily }`, `BadKey`, `Failed`. Notes shown under the lyrics: "Translating…", "These lyrics are already in French/English/Japanese/Chinese/your language.", daily limit ("…Try again tomorrow, or add a DeepL key in Settings."), DeepL monthly limit, "DeepL refused the key. Check it in Settings.", "Could not translate. Check your connection and try again.".
- User agent: `Plume-Music/<plume_update::VERSION>`.

### MyMemory (no key)

- `{mymemory_base()}/get?q=…&langpair=autodetect|<lang>` (base `https://api.mymemory.translated.net`, tests `PLUME_MUSIC_MYMEMORY`); Chinese asked as `zh-CN`.
- Query ≤ `MYMEMORY_MAX` = 480 bytes (the service refuses > 500 characters). 250 ms between requests. If a batch comes back with another number of lines, each piece is asked alone.
- `read_mymemory`: `quotaFinished`, status 429, or "MYMEMORY WARNING" → `Limit { daily: true }`; "DISTINCT LANGUAGES" → same language; HTML entities decoded (`unescape`).
- The settings row says the words are sent and MyMemory keeps them.

### DeepL (the person's own key)

- Key ending `:fx` → `https://api-free.deepl.com`, else `https://api.deepl.com` (tests `PLUME_MUSIC_DEEPL`). POST `/v2/translate` JSON `{ text: [...], target_lang }`, header `Authorization: DeepL-Auth-Key <key>`.
- Languages: `en` → `EN-US`, `pt` → `PT-BR`, others uppercased. Batches ≤ `DEEPL_MAX_BYTES` = 100 KiB and `DEEPL_MAX_TEXTS` = 50 texts; pieces ≤ 4000 bytes.
- 401/403 → `BadKey`; 456 → `Limit { daily: false }`; 429/5xx → retry after 2 s then 5 s. A text DeepL detects as already in the target language gets nothing under it.
- Key entry: only by "Paste" from the clipboard (`deepl_paste`), accepted when `looks_like_key` (20–80 chars of ASCII letters, digits and `-`, optional `:fx`). The row shows only the last 6 characters. "Remove" (`deepl_remove`) clears it. Stored in `settings.json` only DPAPI-protected (`deepl_sealed`, see [data.md](data.md)).

## Latin letters (`romanize.rs`, all on the PC)

- `readings(lines)` → per line reading ("" when nothing to read) or `None` when not offered. `offered`: ≥ 3 Hangul/Cyrillic/Greek letters, or ≥ 3 kana with fewer than half of the Japanese lines mostly kanji.
- Korean: Revised Romanization from syllable blocks (`INITIALS`, `VOWELS`, `FINALS`), with simple sound changes between syllables of a word (final carried to a vowel, nasals, ㄹ, ㅎ; `meet`).
- Japanese kana: Hepburn (small kana, long vowels with a macron, doubled consonant of っ). Kanji stay as they are, separated by spaces from kana readings.
- Cyrillic: variant chosen for the whole song (`variant`): Serbian if ђћјљњџ, Ukrainian (2010 national system) if іїєґ, Russian if ыэё, Bulgarian (2009 system) when ъ is used as a vowel or щ with ≥ 2 ъ, else Russian. Case kept (`cased`).
- Greek: ELOT 743 simplified, no accents.
- Chinese and Arabic are not offered (comment: Chinese would need a reading per character; Arabic does not write its vowels).
- Punctuation: full-width forms mapped to ASCII; a reading equal to the line is dropped.
- The UI caches the readings of the last two lyrics (`READINGS`, keyed by `translate::text_key`; two because a crossfade shows two songs). Shown under each line when `lyrics_latin` is on and line counts match.
