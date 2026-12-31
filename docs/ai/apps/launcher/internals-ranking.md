# apps/launcher (Plume Launcher app): matching, ranking and history
Read this when you change how results are matched, ordered, capped, or remembered (frecency).

Code: `src/rank.rs` (pure, tested), `src/ui.rs` `results`.

## Folding

`rank::fold(s)` = `fex_core::query::plain(s)` as text: lower case, no accents, the same folding as Plume FEx's search. Both the query and names are folded before `score`.

## `score(q, name) -> Option<i32>` (both folded)

`extra` = name length − query length, clamped 0..60. First rule that matches wins:

| Rule | Score |
|---|---|
| empty query | 0 |
| empty name | none |
| equal | 1000 |
| name starts with q | 900 − extra |
| a word of the name starts with q ("code" → Visual Studio Code) | 820 − 6 × word index − extra/2 |
| several typed words, each starts a word of the name, any order | 780 − extra/2 |
| initials start with q (q ≥ 2 chars, no space; "vsc") | 720 − (initials length − q length, clamped 0..20) |
| q inside the name at byte `pos` | 600 − min(pos, 80) − extra/3 |
| several typed words, each inside the name | 520 − extra/3 |
| fuzzy: q's letters (spaces dropped, ≥ 3) in order, starting at the start of a word, span ≤ 2 × q length | best of 300 + 12 × adjacent runs − 4 × (span − q length) − min(start, 40) |
| else | none |

Words split on any non-alphanumeric character.

`marks(q, title)` gives the letters to show in colour, by the same rules in the same order.

## Kind bonus (`kind_bonus`)

App +60, Window +40, Setting and Command +10, Folder −10, File −30, Calc and Web 0.

## History (`History`, saved as `history.json`)

```json
{"picks":{"App:c:\\…\\firefox.lnk":{"count":3,"last":1765000000,"item":{"kind":"App","title":"Firefox","sub":"App","target":"C:\\…\\Firefox.lnk","icon":"C:\\…\\Firefox.lnk"}}},"queries":{"fi":"App:c:\\…\\firefox.lnk"}}
```

- Key of a result: `Item::key()` = `"<Kind>:<target lower case>"`.
- `remembered()`: every kind except `Calc`, `Web`, `Window` (titles are private and pass) and `Command`.
- `record(q, item, now)`: count + 1 (saturating), `last` = now, item replaced; `queries[fold(q)]` = key. Above `MAX_PICKS` = 400 the weakest (lowest frecency, then oldest) go and their queries with them; above `MAX_QUERIES` = 600 the queries whose pick is oldest go.
- `frecency(key, now)` = min(count, 40) × weight by days since last pick: 0 → 1.0, 1–3 → 0.8, 4–13 → 0.6, 14–30 → 0.4, 31–90 → 0.2, older → 0.1.
- `boost(q, key, now)` = min(frecency × 18, 320); + 450 if `queries[q]` is this key; else + 180 if q ≥ 2 bytes and some remembered query that starts with q points to it.
- `forget(key)`: no longer among the recent picks. `gone(key)`: a file, a folder or an app's shortcut that no longer exists, its short name goes too.
- `names`: short name folded → `{name, item}`. `name(item, "vs")` replaces the one it had; a name given to a second result leaves the first; empty: none; 40 characters. Kept by `clear` and `forget`. `items()`: all that is picked or named, to find what is gone.
- `join(other)`: what was picked while the file was held by another program.
- `rename(key, title)`: an app picked under a name it no longer shows (Windows changed language).
- `recent(n, now, keep)`: of the kinds that `keep` accepts, what is pinned (`Pick::pinned`, the moment it was), then by frecency, then last. `pin`, `is_pinned`; `clear` keeps the pinned ones; the pinned ones are never evicted.

## `ui::results(q, set, from, hist, fr, now)`

`from: Sources { apps, found, open }`: the apps, the files found, the open windows.

1. Empty query → `hist.recent(8)` of the enabled sources: those turned off take no line. Here and in 3, a settings page of the history has its name in the language in use (`named_now`), not the one it was picked with.
2. Each candidate: total = source score + `kind_bonus` + `hist.boost`; a key is added once (`seen`).
3. Order of addition (matters only for duplicates): calculator (1,000,000), short names (2,000,000 typed whole, else the name's score, 880 at least), a site searched by its short name (860), a place typed whole (900,000), apps (their other name −30), open windows, commands, settings pages, files, last changed first (+25 when changed in the last 7 days), then history picks whose title matches (so a remembered file shows before the file search answers).
4. Sort by total, descending (stable).
5. Caps by group: app 8, setting 5, window 5, command 3, file (files and folders) 10, other 2; at most 24 rows.
6. The first row stays; rows 1… are sorted by group (`group_of`), in the order in which the groups first appear (stable: the order inside a group is the score's).
7. Web row appended last when `web` is on.

## Selection

`App::refresh(keep)`: the selection goes back to row 0, except when `keep` and the person had moved it (sel > 0) and its key is still present. Late answers (files, apps) therefore never leave the top row unselected (comment in `refresh`).

## Tests

`rank.rs`: `match_order`, `accents_and_case`, `no_match`, `several_words`, `frecency_and_queries`, `history_stays_small`, `short_names`, `two_histories_joined`. `ui.rs`: `short_names_and_sites`, `sources_together`, `windows_and_commands`, `the_newest_file_first`, `the_empty_box_is_full_of_what_is_searched`, `pages_are_named_in_the_language_in_use`, `calculation_first`, `picks_come_first`, `sources_can_be_turned_off`, `folder_shown_from_the_user_folder`.
