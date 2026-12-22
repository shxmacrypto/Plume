# passwords: generator and strength meter

Read this when you change `src/generator.rs`: generator options, randomness, the word list, the strength estimate and its thresholds.

## Options (`GenOptions`, stored in `Settings.generator`)

| Field | Default | Range / note |
|---|---|---|
| `passphrase` | false | false: characters; true: words |
| `length` | 20 | clamped to `MIN_LEN` 6 .. `MAX_LEN` 64 |
| `upper`, `lower`, `digits`, `symbols` | true | none on: lower case is used |
| `no_lookalikes` | false | drops `LOOKALIKES` = `0Oo1lI|` |
| `words` | 5 | clamped to `MIN_WORDS` 3 .. `MAX_WORDS` 10 |
| `separator` | `"-"` | UI offers `-`, `.`, `_`, space (`SEPARATORS` in `src/ui/views.rs`) |
| `capitalize` | true | first letter of each word upper case |
| `number` | true | one digit appended to one random word |

Sets: `UPPER` A-Z, `LOWER` a-z, `DIGITS` 0-9, `SYMBOLS` = `!@#$%^&*()-_=+[]{};:,.?/~`.

## Randomness

All choices use `vault::random_below(n)`: `OsRng.next_u32()` with rejection above `u32::MAX - (u32::MAX % n)` (no modulo bias).

- `password`: one char from each chosen set, the rest from the union, then a Fisher-Yates shuffle.
- `passphrase`: `words` picks from `WORDS`, optional capital, optional digit `0-9` on a random word, joined with the separator.
- `generator_bits`: passphrase `n * log2(WORDS.len()) + log2(10n)` if `number`; characters `length * log2(pool)`. The generator page shows this value ("{n} bits of randomness").

`WORDS`: 511 lowercase ASCII words, 3 to 9 letters, unique (test `word_list` requires at least 500).

Where it is used: the Generator page (`App.generated`, new value on every option change, "New", "Copy"); a new login's password (`App::new_entry`); switching a new form back to Login with an empty password; the dice button in the form (`Hit::Generate`, which also reveals the field). Options are saved at once (slider: at mouse up).

## Strength estimate (`strength(pw) -> (Strength, bits)`)

`Strength(u8)`: 0 very weak, 1 weak, 2 fair, 3 strong, 4 very strong. `Strength::weak` is `<= 1`.

| Bits | Level |
|---|---|
| < 28 | 0 |
| < 40 | 1 |
| < 60 | 2 |
| < 80 | 3 |
| else | 4 |

`bits(pw)`:
1. Empty: 0.
2. Forms: lowercase; leet-undone (`0→o`, `1 !→i`, `3→e`, `4 @→a`, `5 $→s`, `7→t`); both with trailing digits and punctuation stripped. Any form in `COMMON` (39 passwords such as `password`, `azerty`, `motdepasse`): 5 bits.
3. Split on non-letters: 3+ parts all in `WORDS`: `parts * log2(WORDS.len())`.
4. Else pool: +26 lower, +26 upper, +10 digits, +33 punctuation or space, +100 non-ASCII; `per = log2(max(pool,10))`. Walk the lowercase text and count "effective" characters:
   - run of 3+ same char: `1 + log2(len)/per`;
   - 3+ chars along a `RUNS` sequence (alphabet, digits, qwerty/azerty rows, either direction): 1.5;
   - a `WORDS` word of 4+ letters: 2;
   - a year 1900..=2099: 1.5;
   - else 1.
   Result `effective * per`.

Shown: four bars and a word (`strength_bar`, colours red, orange, yellow `0xeab308`, green) in the form and generator; a pill next to the password in the details; the Security report lists logins with `weak()` passwords.
