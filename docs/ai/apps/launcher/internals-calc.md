# apps/launcher (Plume Launcher app): the calculator
Read this when you change what the search box computes: expressions, percentages, unit conversions, or the words it understands.

Code: `src/calc.rs`, pure logic, no window. Entry `eval(input, comma) -> Option<Answer>` (`comma`: `decimal_comma()`, true but in English, Japanese and Chinese; the value is written with that sign too, so that it can be pasted); `Answer { value, detail }`: `value` is shown as the title and copied on Enter, `detail` is the line under it (`"<input> ="` or `"<n> <unit> ="`).

## `eval` step by step

1. Full-width characters U+FF01..U+FF5E become ASCII (Japanese and Chinese keyboards: "１０＋５").
2. Trim; a leading `=` forces a calculation (`forced`) and is removed. Empty → none.
3. `convert(s)` first: a unit conversion wins.
4. `lex(s)`; any unknown character → none.
5. Not forced: `written_number` (a date like 2026-12-28 or 28/12/2026, a telephone number, groups that begin with 0) → none.
6. Not forced: a lone number (only `Num` tokens) → none; a single token (a word like `pi`, `e`) → none.
7. `Parser::expr`; must consume every token and be finite → `Answer { value: format_num(v), detail: "<s> =" }`.

## Lexer (`lex`)

- Numbers: digits with `.` and `,`, read by `number(typed, comma)`: "1,500" is 1500 in English and 1.5 in French, "1.500" the other way round; with both signs the last one is the decimal one; a sign that cannot be what the language makes of it is the other ("3,5" in English). Groups must be of three (`1,50,000` is no number). Exponent `e`/`E` with optional sign (`1e3`).
- Spaces, NBSP (U+00A0) and narrow NBSP (U+202F) skipped; between a digit and exactly three digits they separate thousands ("12 500").
- Turkish suffixes after a number or `)`: `'nin`, `'in`, `'nun`, `'un` → word `of`; `'si`, `'su`, `'i`, `'u` → nothing ("150'nin %20'si"); other suffix → none.
- `x`/`X` alone after a number or `)` → `*` ("6 x 7"). Not in `0x` touching a hexadecimal digit: "0x80070005" is the code of an error → none ("0 x 5" is a product).
- Words: letters, `π`, `°`; `√` → `sqrt`; Latin words keep digits (`log2`), CJK words do not ("150の20%").
- Operators: `+ - * / ^ % ( ) !`, `×` → `*`, `÷` → `/`, `−` and `–` → `-`, `²` → `^2`, `³` → `^3`.

## Grammar (`Parser`)

```
expr    := term (('+'|'-') (percent_term | term))*
term    := unary (('*'|'/'|'mod'|OF-word|implicit) unary)*
unary   := '-' unary | '+' unary | power
power   := postfix ('^' unary)?          (right-assoc: 2^3^2 = 512; -3^2 = -9)
postfix := primary ('%' | '!')*
primary := number | '%' primary (Turkish "%20") | '(' expr ')'? | constant | function arg
```

- `A + B%` / `A − B%`: B percent **of A** (`80 + 15%` = 92); also `A + %B`. Applies only when the `%` term is followed by the end, `)`, `+` or `-` (`percent_term`).
- `%` elsewhere is always "/100", never modulo; `mod` is the modulo (`rem_euclid`).
- An `OF` word multiplies ("20% of 150" = 0.2 × 150). `OF` = of, de, des, von, vom, di, del, della, dei, da, do, das, dos, van, z, ze, の, 的.
- Implicit product before `(` or a word: `2(3+4)`, `2pi`.
- Division or modulo by 0 → none. `!` only for integers 0..=170.
- Missing final `)` forgiven only at the end.
- Constants `pi`/`π`, `e`, `tau`. Functions: `SQRT` words (sqrt, racine, raíz, wurzel, radice, raiz, wortel, pierwiastek, karekök, ルート, 平方根, 根号), `cbrt`, `abs`, `ROUND` words (round, arrondi, arrondir, redondear, …, 四捨五入, 四舍五入), `floor`, `ceil`, `ln`, `log` (base 10), `log2`, `exp`, `sin cos tan asin acos atan` (radians). Argument: a parenthesis, else a `power`. Non-finite result → none.
- `MAX_DEPTH` = 200 nesting levels (`deeper`): a pasted wall of `((((` must not overflow the stack (comment).
- `memo` caches `primary` results per token position: `80 + 15%` reads a term twice, and without it `1+(1+(1+…` would double the time per `+` (comment).

## Numbers (`format_num`)

0 → "0". |v| outside [1e-6, 1e15) → `{:.6e}` with trailing zeros trimmed ("1.5e3"). Otherwise up to 12 significant digits, trailing zeros and dot trimmed, "-0" → "0". So `0.1+0.2` = "0.3", `2pi` = "6.28318530718".

## Unit conversion (`convert`, `convert_parts`, `unit`)

1. Lower-case the text; for each separator of `INTO` (spaces around: " in ", " to ", " into ", " -> ", " → ", " = ", " en ", " vers ", " a ", " nach ", " em ", " para ", " naar ", " na ", " w ", " kaç ") then `INTO_CJK` (no spaces, longest first: 等于多少 … を, は何, は), split at the **last** occurrence and try.
2. Right side → target unit (`unit`, after stripping `BEFORE_UNIT` 何/多少 and `AFTER_UNIT` に変換して, に, へ, ですか, `?`… and a trailing `.`).
3. Left side (`unit_at`): a unit whose name ends in a digit (`m2`, `ft2`, `m3`) after a number, the longest first; else the last digit, `)` or `%` ends the number expression. The rest is the source unit. The number part is parsed with the same `Parser` ("2*3 m in cm").
4. Same dimension only (`Dim`: Length, Mass, Volume, Temp, Data, Time, Speed, Area).
5. Temperatures through Kelvin (`TEMP_WORDS`: c/°c/celsius/℃…, f/°f/fahrenheit/℉…, k/kelvin…).
6. Value = `"<format_num> <unit>"`; data units shown as `B`, `KB`, `MB`, `KiB`… (`pretty`).

`UNITS` (names, dimension, size in the base unit) covers mm cm m km in ft yd mi nmi; mg g kg t oz lb st; ml cl dl l m3 gal qt pt cup floz tbsp tsp (US); b kb mb gb tb (×1000) and kib mib gib tib (×1024), French `o ko mo go to kio…`; ms s min h d wk yr (year = 365.25 days); m/s km/h mph kn; cm2 m2 km2 ha acre ft2. The fluid ounce and the spoons are exact parts of `GALLON`, the knot is 1852/3600 m/s, so that round answers are round (1 gal = 128 floz). `UNIT_WORDS` adds the names in es, de, it, pt, nl, pl, tr, ja, zh, mapped to the first name of a `UNITS` entry. Comparison by `plain` (lower case, accents and Polish/Turkish letters folded, `ß` → `ss`).

Short separators (`" a "`, `" na "`, `" w "`) are tried on every input; both sides must then be units, so "2 a 3", "5 km na", "7 zip", "photo de 2024" stay non-calculations (test `other_languages_do_not_make_noise`). `in` is both a unit (inch) and a separator: "5 in to cm" works because the last separator is used.

## Tests

`calc.rs` `mod tests`: `arithmetic`, `functions_and_constants`, `percentages`, `not_calculations`, `units`, `squares_and_cubes`, `exact_units`, `codes_are_not_products`, and one test per language (`lang_en` … `lang_zh`) with that language's words (en, fr, es, de, it, pt, nl, pl, tr, ja, zh), `other_languages_do_not_make_noise`, `numbers_as_each_language_writes_them`, `a_long_paste_does_not_crash` (200,000 `(`), `nested_sums_take_no_time` (< 500 ms), `number_format`.
