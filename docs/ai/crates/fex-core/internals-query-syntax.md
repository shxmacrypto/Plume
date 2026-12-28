# fex-core: search syntax (every operator)

Read this when you need to know exactly what a search text means, or to add or change an operator. Parser: `src/query.rs` (`tokens`, `Parser`, `prefix`, `Parser::function`, `Query::parse_with`). How the parsed query runs: [internals-query-engine.md](internals-query-engine.md).

## Tokens (`tokens`)

| Character | Rule |
|---|---|
| space (any `char::is_whitespace`) | ends a word, unless inside quotes |
| `"` | toggles quoting; the quote stays in the word and is removed later by `unquote` (every `"` is removed, not only the outer ones) |
| `\|` | becomes `Tok::Or`, unless quoted or the current word is a regex word (`in_regex`) |
| `<` | becomes `Tok::Open` only when the current word is empty or is `!`; otherwise it is a character of the word (`size:<1mb`) |
| `>` | becomes `Tok::Close` only when a group is open, the next character is end, space, `\|` or `>`, the word does not end with `:` `<` `>` `=`, and it is not a regex word. So `a>b` is one word and `readme>` (no open group) stays text |
| `!` alone | `Tok::Not`, applies to the next term (`! brouillon` works) |
| `!word` | negation handled in `Parser::word` |

## Grammar and precedence

- `sequence` = terms joined by AND (space). `alternatives` = terms joined by `|`. `|` binds tighter than space: `main rs|cpl` = main AND (rs OR cpl).
- `<...>` groups a sequence. An unmatched `>` at top level is skipped; an unclosed `<` is closed at the end. `<>` and `!` alone give an empty query.
- `!term` negates one term, including a group: `!<photo|rapport>`.
- Empty query (only spaces) → `Query::is_empty`, no results.

## Comparison of names (fold)

Decided once for the whole query (`Query::parse_with`, closure `has`): `case:` anywhere → `Fold::Exact`; else `diacritics:` anywhere → `Fold::Marks`; else `Fold::Plain`.

| Fold | Name and text become | Effect |
|---|---|---|
| `Plain` (default) | lower case and without accents (`plain_into`: `unaccent` table for Latin letters, `æ`→`ae`, `œ`→`oe`, `ß`→`ss`, combining marks U+0300–U+036F dropped) | `ete` finds `Été`, `cafe` finds `Cafe` + combining acute |
| `Marks` | lower case only (`fold_into`: keeps byte length; a char whose lower case has another UTF-8 length is kept as is) | `ete` does not find `Été` |
| `Exact` | unchanged bytes | `case:Main` finds only `Main...` |

## Plain words

A word with no prefix and no recognised filter is text. In `Parser::word`, in this order:

1. Contains `*` or `?` and is not quoted → `Test::Glob`: the whole folded name must match. `*` any run, `?` one UTF-8 character.
2. Contains `\` or `/` (quoted or not) → path test (see below).
3. Otherwise the interface mode (`Options`): `Mode::Plain` → `Test::Contains` (substring), `Options::word` → `Test::Word`, `Options::path` → path test.

`"two words"` is one substring with its space. A word like `foo:bar` that is not a known prefix or filter is searched as the text `foo:bar`.

## Prefixes (`prefix`, table `TABLE`, then `KINDS`)

Prefixes stack before a word: `file:case:regex:^Main`. Matching is ASCII case-insensitive. After `regex:` nothing more is read as a prefix.

| Prefix | Effect |
|---|---|
| `case:` | whole query exact (see fold) |
| `diacritics:` | whole query accent-sensitive |
| `nocase:` `nodiacritics:` `nopath:` `wildcards:` | accepted, no effect (`Prefix::Usual`). `nopath:` does not turn off the interface path option |
| `file:` `files:` | AND `Test::Dir(false)` |
| `folder:` `folders:` | AND `Test::Dir(true)` |
| `audio:` `zip:` `doc:` `exe:` `pic:` `video:` | file AND extension in the list `KINDS` (below) |
| `regex:` | rest of the word is a regular expression |
| `wfn:` `wholefilename:` | `Test::Whole`: whole name equals the text |
| `ww:` `wholeword:` | `Test::Word`: text found with a non-word byte (not ASCII alnum, not >= 0x80) or the edge on both sides |
| `path:` | path test |
| `startwith:` `startswith:` | name starts with the text |
| `endwith:` `endswith:` | name ends with the text |

A prefix alone (`file:` with nothing after) is a filter by itself: `folder:` lists every folder (combined with other words). A word with a comparison prefix (`ww:`, `regex:`...) is never read as a filter: `ww:size:1` searches the text `size:1`.

## Regular expressions

`regex:<pattern>`: `Parser::regex` builds a `regex_automata` `meta::Regex`, case-insensitive unless `Fold::Exact`. It runs on the name as written (`Index::name`), not on the folded name: accents are never ignored (`regex:ete` does not find `Été`, `regex:été` does). Quotes are removed from the pattern (`regex:"rapport (final|brouillon)"` keeps the space). Inside a regex word `|`, `<`, `>` are pattern characters. A pattern that does not compile matches nothing (`Test::Nothing`). The crate is built without Unicode tables except case, perl classes and word boundary (`Cargo.toml` features).

Interface option `Options::regex`: the whole trimmed text is one regex; no other syntax is read.

## Path tests (`path_test`, evaluated by `path_bits`)

Text split on `\` and `/` into parts. All parts empty → `Test::Nothing`.

- One part (only via `path:` or the path option): the part is contained in the name of the item or of any folder above it.
- Several parts: the last part must start the item's name (an empty last part matches any name); each middle part must equal the name of the matching ancestor; the first part must end that ancestor's name. Reaching above the drive root is accepted only if the remaining parts are empty.
- A match is inherited: everything under a matching folder also matches.

Examples (from the tests): `src\main` → files starting with `main` in a folder named `...src`; `windows\` → everything under a folder whose name ends in `windows`; `c:\windows\main` works because the root is named `C:`.

## Filters (`Parser::function`)

Value = rest of the word, `unquote`d. Ranges `n`, `>n`, `>=n`, `<n`, `<=n`, `a..b` (`range`). A value that cannot be read → `Test::Nothing` (matches nothing).

| Filter | Meaning |
|---|---|
| `ext:a;b` | extension in list, `;`-separated, leading `.` trimmed, folded; folders never match. Extension = after the last `.` unless the dot is first |
| `size:` | files only. Units (`size_value`, base 1024): none `b` `o`, `k` `kb` `ko`, `m` `mb` `mo`, `g` `gb` `go`, `t` `tb` `to`; decimals with `.` or `,`. `>n` is n+1..max, `<n` is 0..n-1, plain `n` is ±5 % (`n - n/20` .. `n + n/20`), `a..b`. Words: `empty`/`vide` 0, `tiny` 1..10 KB, `small` 10 KB+1..100 KB, `medium` 100 KB+1..1 MB, `large` 1 MB+1..16 MB, `huge` 16 MB+1..128 MB, `gigantic` > 128 MB |
| `dm:` `datemodified:` | modification date, see below. Folders match too |
| `parent:` `infolder:` `nosubfolders:` | direct child of that folder; `/` → `\`, trailing `\` trimmed, found with `Index::find` (case-insensitive). Quote paths with spaces. Unknown folder → nothing |
| `attrib:` `attributes:` | all listed letters present: `d` folder, `h` hidden, `s` system, `l` link/junction, `r` read-only, `o` offline (cloud only). Any other letter → nothing |
| `len:` | name length in characters |
| `depth:` `parents:` | number of folders above (a drive root is 0) |
| `root:` | item directly in a drive root (depth 1) |
| `childcount:` `childfilecount:` `childfoldercount:` | folders with that many live children (all, files, folders). Links and denied folders never match |
| `empty:` | `childcount:0` |
| `child:text` | folder having a live child whose name contains the text |
| `content:text` `utf8content:text` | file content contains the text; see engine |
| `dupe:` | another item has the same lower-cased name |
| `namepartdupe:` | same name without extension (a folder uses its whole name) |
| `sizedupe:` | another file of the same size; empty files ignored |
| `dmdupe:` | same modification second; items with unknown date ignored |
| `count:n` | at most n results (also caps `Found::total`). Unreadable value keeps the previous one. Produces no test |

Duplicates compare 64-bit FNV-1a hashes (`hash`) for names and ignore drive roots and deleted items.

## Dates (`date_test`)

Local calendar from `Clock`: today comes from `now_utc` + `bias`, and each bound of a span is turned into UTC with the offset in force on its own day (`utc_of`, `TzSpecificLocalTimeToSystemTime`), as the Date column does. Weeks start on Monday (1601-01-01 was a Monday, `civil_from_days`).

| Value | Span |
|---|---|
| `today` `aujourdhui`, `yesterday` `hier` | that local day |
| `thisweek`, `lastweek` | calendar week, previous week |
| `thismonth`, `lastmonth`, `thisyear`, `lastyear` | calendar periods |
| `last<N><unit>`, `past...`, `prev...` | the last N units ending now. Units: `second` `sec`, `minute` `min`, `hour`, `day`, `week`, `month` (30 days), `year` (365 days); a trailing `s` is ignored. Without N only units below a week are accepted (`lasthour`, `lastday`); `lastweek`/`lastmonth`/`lastyear` are the calendar names above |
| `2026`, `2026-11`, `2026-11-10` (`-` or `/`) | that year, month or day. A lone year must be 1601..9999 |
| `a..b` | from the start of a to the end of b |
| `>d` `>=d` `<d` `<=d` | after the end of d, from its start, before its start, up to its end (upper bound 9999-01-01) |

## Interface options (`Options`, `Kind`)

| Field | Effect |
|---|---|
| `case` | as `case:` |
| `word` | default mode `Mode::Word` for plain words (globs and paths still detected) |
| `path` | default mode `Mode::Path` (wins over `word`) |
| `regex` | whole text is one regex |
| `content` | whole text (quotes removed) becomes `content:"..."`, unless `regex` |
| `kind` | `Kind::Folders` or `Kind::Files(k)` (index into `KINDS`) ANDed with the typed query; with an empty text it finds nothing |

## `KINDS` (extensions, `src/query.rs`)

- `audio`: aac ac3 aif aifc aiff au cda dts fla flac it m1a m2a m3u m4a mid midi mka mod mp2 mp3 mpa ogg opus ra rmi snd spc umx voc wav wma xm
- `zip`: 7z ace arj bz2 cab gz gzip iso jar lzh rar tar tbz2 tgz txz xz z zip zst
- `doc`: c chm cpp csv cxx doc docm docx dot dotm dotx h hpp htm html hxx ini java json lua md mht mhtml odp ods odt pdf potm potx ppam pps ppsm ppsx ppt pptm pptx rs rtf sldm sldx thmx toml txt vsd wpd wps wri xlam xls xlsb xlsm xlsx xltm xltx xml yaml yml
- `exe`: bat cmd com exe msi msp ps1 scr
- `pic`: ani avif bmp gif heic ico jpe jpeg jpg pcx png psd svg tga tif tiff webp wmf
- `video`: 3g2 3gp 3gp2 3gpp amv asf avi divx f4v flv m1v m2t m2ts m2v m4v mkv mov mp4 mp4v mpe mpeg mpg mts ogm ogv qt rm rmvb ts vob webm wmv

The order of `KINDS` is a contract: FEx refers to kinds by position (`Kind::Files(k)`, menu ids `FILTER_KIND + k`; `KINDS[4]` is `pic`, asserted in the tests).
