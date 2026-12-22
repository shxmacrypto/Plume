# calendar: quick add grammar (every language)

Read this when you change how a typed sentence becomes an event ("Lunch with Max tomorrow 12:30"), add a word of a language, or touch the date and time fields of the event card (`parse_date`, `parse_time`).

All in `src/quickadd.rs`. No grammar engine: word lists plus a left-to-right scan. Callers: `App::quick_add` in `src/ui/mod.rs` (calls `quickadd::parse(text, base, i18n::day_first())`) and the event card (`src/ui/editor.rs`, `parse_date` for date fields, `parse_time` for time fields).

## Output

`Quick { title, date, start: Option<u32>, end: Option<u32>, location }`. `start`/`end` are seconds after midnight of `date`; `None` start = all-day; `end` may exceed 86,400 (ends after midnight).

## Languages and the "own language" rule

All eleven Plume languages are read **whatever the interface language** (English, French, Spanish, German, Italian, Portuguese, Dutch, Polish, Turkish, Japanese, Chinese). Words that are ordinary words of another language count only when the interface (`plume_ui::lang::current()`, passed as `lang`) is their language:

| Table | Own-language words |
|---|---|
| `WEEKDAYS_OWN` | En: `mon`, `tue`; Pt: `segunda`, `terça`/`terca`, `quarta`, `quinta`, `sexta`; Tr: `sali` |
| `LINKS_OWN` | Es `al`; De `bis`; It `per`; Pt `as`, `das`, `no`, `ate`; Nl `om`, `op`, `van`, `tot`, `over`; Pl `o`, `we`, `do` |
| `TIME_LINKS_OWN` | Pt `as`, `das`; Nl `om`, `van`; Pl `o` |
| `END_LINKS_OWN` | De `bis`; Pt `as`, `ate`; Nl `tot`; Pl `do` |
| Other | `over` as "in" (`over 2 weken`) only in Dutch; `per` as a length link only in Italian |

The interface language also adds its own month and weekday names as `plume_ui::dates` writes them (`own_month`: `month`, `month_of`, `month_short`; `weekday_of`: `plume_ui::dates::day`), so short forms like Dutch `mrt` or Polish `paź` work only in their language.

## Tokens (`tokens`, `clean`)

1. Split on whitespace. A word containing CJK letters (`is_cjk`: U+3000–30FF, U+3400–4DBF, U+4E00–9FFF, U+F900–FAFF, U+FF01–FF9F) is cut by `cjk_split` (below); its pieces are `glued` to each other.
2. `clean`: trims `,;!?()¡¿` and CJK punctuation `、。，！？（）`, a trailing `.`, lower-cases, and turns `’` into `'`.
3. Each `Tok` keeps `raw` (as typed, for the title) and `word` (what the rules read).

## The scan (`parse_in`)

Left to right; at each word the first rule that matches takes 1+ words (`take`) and marks them `used`. After a match, linking words just before it (`is_link`: `LINKS`, `LINKS_BEFORE`, own `LINKS_OWN`) are also consumed. Order of rules:

1. **Location**: a word `@` or `@text` (unless it is a time like `@9`). Takes every following word until `is_when` says a date or time starts; the raw words form `location`.
2. **All day** (`ALL_DAY` phrases): `all day`, `all-day`, `toute la journée`, `todo el día`, `ganztägig`/`ganztags`, `den ganzen Tag`, `ganzer Tag`, `tutto il giorno`, `tutta la giornata`, `o dia todo|inteiro`, `dia todo|inteiro`, `de hele dag`, `hele dag`, `cały dzień`, `tüm|bütün gün`, `gün boyu`, `終日`.
3. **Day phrases** (`DAY_PHRASES`, days from today, evening flag): day after tomorrow = `après-demain`, `après demain`, `day after tomorrow`, `pasado mañana`, `übermorgen`, `dopodomani`, `depois de amanhã`, `overmorgen`, `pojutrze`, `öbür gün`, `yarından sonra`, `明後日`; tonight (today, 19:00 if no time) = `tonight`, `ce soir`, `esta noche`, `heute Abend`, `stasera`, `hoje à noite`, `esta noite`, `vanavond`, `dziś/dzisiaj wieczorem`, `bu akşam`, `今夜`. Accentless spellings are accepted (`|` alternatives).
4. **Today / tomorrow** (`TODAY_WORDS`, `TOMORROW_WORDS`): `today`, `aujourd'hui`, `auj`, `hoy`, `heute`, `oggi`, `hoje`, `vandaag`, `dzisiaj`, `dziś`, `bugün`, `今日`, `今天`; `tomorrow`, `demain`, `mañana`, `morgen`, `domani`, `amanhã`, `jutro`, `yarın`, `明日`, `明天` (and accentless forms).
5. **In N days/weeks** (`relative_at`): `IN_WORDS` (`in`, `dans`, `en`, `tra`, `fra`, `em`, `za`) + count (≤ 4 digits) + unit (`days_unit`: day/jour/día/Tag/giorno/dag/dzień/gün = 1; week/semaine/semana/Woche/settimana/weken/tydzień/hafta = 7); `daqui a N unit` (Portuguese); `N unit sonra` (Turkish); `over N unit` (Dutch interface).
6. **Weekday** (`weekday_at`, `weekday_date`): names of all languages (`WEEKDAYS`, with sentence forms like `środę`, `sobotę`, `niedzielę`, and `月曜日`…, `星期一`…).
   - `NEXT_BEFORE` + day (`next`, `próximo/a`, `nächsten/r/e`, `kommenden`, `prossimo/a`, `volgende`, `komende`, `aanstaande`, `przyszły/ą/ym`, `następny/ą`, `gelecek`, `önümüzdeki`, `haftaya`) or day + `NEXT_AFTER` (`prochain`, `próximo/a`, `prossimo/a`) or day + `que viene|vem`: the next one, **never today**.
   - `THIS_BEFORE` + day (`this`, `este/a`, `diesen/r/e`, `questo/a`, `deze`, `ten`, `tę`, `bu`) or the day alone: the coming one, **today if it is today**.
   - `来週` + day: that day of next week (Monday-based); `今週` + day: that day of this week.
7. **Day and month** (`day_month_at` + `year_at`): `14 novembre`, `20 de noviembre`, `20 listopada` (Polish genitive forms in `MONTHS_AFTER_DAY`), `Nov 14`, `November 14th`. A month may come **first only with English names** (`MONTHS_EN`) or the interface's own (so Polish `Mai 3` is not "May 3"). Day suffixes accepted by `day_num`: `st nd rd th er e ème º ° ste de`. Optional year after (`2027` or `de 2027`, 1900–2200). Without a year: this year, or next year if already passed.
8. **"le 14", "on the 14th", "el 14", "il 14"**: a day number after `le`/`el`/`il`, or after `the`/`on` when it has a suffix. This month, or next month if passed.
9. **Numeric date** (`numeric_date`): ISO `2026-11-14`; `a/b`, `a/b/y`, `a.b.`, `a.b.y`; year-first `2026/11/14`. Day or month: a part > 12 decides; otherwise `day_first` (from `i18n::day_first`) or a `.` separator means day first. Two-digit years are 20xx. Without a year: the next such date. A dotted number after a time link or before `Uhr`/`uur` is an hour, not a date (`um 10.30`, `18.30 Uhr`).
10. **Length** (`length_of`, `length_unit`): number + unit (`2h`, `1h30`, `90min`, `2 hours`, `2 Stunden`, `2 ore`, `2 uur`, `2 godziny`, `2 saat`, `2時間`, `2小时`, `30分钟`…). Counts only after `LENGTH_LINKS` (`for`, `pendant`, `pour`, `durant`, `durante`, `für`, `por`, `gedurende`, `przez`), after Italian `per`, before Turkish `boyunca`, or as a one-piece CJK token.
11. **Range in one word**: `14h-16h`, `12:30-14:00`, `2-4pm` (start borrows pm when it fits), `10-12 Uhr`. At least one side must be an unambiguous time, or `Uhr`/`uur` follows.
12. **Time** (`time_of`): `12:30`, `12h30`, `12h`, `9am`, `9:30pm`, `p.m`, `noon`/`midi` (12:00), `midnight`/`minuit` (00:00); a bare number or `18.30` only when "bare" is allowed: after `TIME_LINKS` (`at à a @ from de to until till jusqu'à - -> vers around um ab von gegen alle dalle verso às las desde rond od godz około saat` + own), after an `END_LINKS` word once a start exists, or with a Turkish ending (`15:00'te`, `10'dan`; `TR_ENDINGS`). `9 am` / `9 h` across two words and `15 Uhr` / `15 uur` work. The first time is the start; a second is the end; Turkish `…'a kadar` sets the end.

## After the scan

- Tonight without a time: start 19:00.
- "from 2 to 4pm": a start before 08:00 and more than 12 h before an afternoon end moves to the afternoon.
- All day: start and end cleared.
- Start without end: end = start + length, else + 1 hour.
- End not after start: + 24 h (`Party saturday 22:00-02:00` ends at 26:00).
- No date: today.

## Title (`title_of`)

Unused tokens, minus `LINKS` words at either edge (a leading `a` is kept: "a van"). CJK pieces lose a particle where the text was cut (`PARTICLES_START`: `に の で は を 、 ， 。 的`; `PARTICLES_END` the same without `的`). Spaces are restored only where the user typed them. Commas, dashes and spaces are trimmed from the ends. `LINKS_BEFORE` words are not trimmed from the edges ("Am Strand", "Van Gogh" stay).

## Japanese and Chinese (`cjk_split`, `cjk_at`)

Text without spaces is cut around recognised pieces (full-width digits and signs normalised by `half`; an ASCII word glued to CJK is not cut inside):

| Piece | Read as |
|---|---|
| `CJK_WORDS`: 今天晚上/今夜/今晩/今晚 → 今夜; 明後日/あさって/后天/後天 → 明後日; 今日/きょう, 今天; 明日/あした, 明天; 一整天/終日/全天/整天 → 終日; 正午 → 12:00 | day words |
| `CJK_WEEK` before a weekday: 来週(の)/來週/下个/下個/下 → 来週; 今週(の)/这个/這個/这/這/本 → 今週 | which week |
| Weekdays: `月曜日`/`月曜` … (Japanese), `星期一`, `礼拜一`, `禮拜一`, `周一`, `週一` … (`天`/`日` = Sunday) | the canonical name |
| Part of day + hour (`CJK_PARTS`): 午前/上午/早上/早晨/凌晨/朝 (morning), 午後/下午/晚上/傍晚/夕方/夜 (pm), 中午 (midday: 12, or +12 for 1–10) | `HH:MM` |
| Hours: `15時`, `3点`, `3點`, `3点半`, `10時30分`, `9点整`, `12:30` | `HH:MM` |
| After a time: から, まで, 〜, ~, -, 到, 至, —, – | `-` (range) |
| Lengths: N + 時間, 小时, 小時, 个小时, 個小時, 分間, 分钟, 分鐘 | length |
| In N days/weeks: N + 日/天/週間/周/週/个星期/個星期/星期 + 後/后/以後/以后 | ISO date |
| Dates: `2027年1月5日`, `11月20日`, `20日`/`20号`/`20號` (this or next month) | ISO date |
| `11/20` inside a word | read by the numeric date rule |

## Day-first for numeric dates (`i18n::day_first`)

Japanese and Chinese: month first. English: from Windows' short date format (`settings::short_date_format`, `LOCALE_SSHORTDATE`): day first when `d` comes before `M`. Every other language: day first.

## `parse_date` (event card date fields)

Numeric date first; otherwise the text minus weekday names (unless alone) goes through `parse_in`, and is accepted only if nothing is left as title and a date was found (or a today word). Fallback for three words `day month year` or `month day, year` ("Thursday, November 12, 2026", "3 janvier 2027"). `parse_time` = `time_of` with bare numbers allowed and spaces removed (`2 pm`, `7h05`, `9`, `18.30`).

## Robustness

Counts are at most four digits, years 1900–2200 (written) or 1–9999 (numeric), day numbers 1–31 checked against the month; nothing panics on arbitrary text (`odd_text_never_stops_the_program`, `any_mix_of_signs_is_read`).

## Tests

`english`, `french`, `times`, and module `every_language`: `english_and_french_more`, `spanish`, `german`, `italian`, `portuguese`, `dutch`, `polish`, `turkish`, `japanese`, `chinese`, `every_name_of_every_language` (every `plume_ui::dates` weekday and month name of every language is read under English, French and its own interface). Today in tests is Wednesday 2026-11-11. Each case lists sentence, title, date, start, end: add one per new rule.

## Adding a word

Put it in the right table (all-language tables only when it is not an ordinary word of another language; otherwise the `*_OWN` table for its language), add a case to that language's test, and check the other languages' tests still pass (a new link word can eat a title word).
