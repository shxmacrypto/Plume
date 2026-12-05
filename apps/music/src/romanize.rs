//! Lyrics in Latin letters: each line's reading, for someone who cannot read its script. Worked out here on the PC
//! from the public rules of each script, nothing sent anywhere:
//! - Korean (Hangul): Revised Romanization, from the syllable blocks, with the usual sound changes between two
//!   syllables of a word where they are simple and certain (a final carried over to a vowel, nasals, ㄹ, ㅎ);
//! - Japanese kana: Hepburn (small kana, long vowels with a macron, the doubled consonant of っ). Kanji cannot be read
//!   without a dictionary: they stay as they are, and a song whose lines are mostly kanji is not offered;
//! - Cyrillic: Russian, Ukrainian (its 2010 national system), Bulgarian (its 2009 system), Serbian (its own Latin
//!   alphabet), the kind told from the letters of the whole song;
//! - Greek: ELOT 743, simplified (no accents).
//!
//! Chinese is not read (it would need a reading table for every character) and Arabic neither (it does not write its
//! vowels): lyrics in those scripts are not offered.

/// The reading of each line ("" where there is nothing to read: a line already in Latin letters, kanji only…), or
/// None when the song has nothing worth reading (no such script, or Japanese written mostly in kanji).
pub fn readings(lines: &[String]) -> Option<Vec<String>> {
    if !offered(lines) {
        return None;
    }
    let cyr = variant(lines);
    Some(lines.iter().map(|l| reading(l, cyr)).collect())
}

/// The song has letters of a script read here, enough of them, and its Japanese is not mostly kanji.
pub fn offered(lines: &[String]) -> bool {
    let (mut other, mut kana, mut jp_lines, mut kanji_lines) = (0usize, 0usize, 0usize, 0usize);
    for l in lines {
        let (mut k, mut h) = (0usize, 0usize);
        for c in l.chars() {
            match script(c) {
                S::Hangul | S::Cyr | S::Greek => other += 1,
                S::Kana if c != 'ー' => k += 1,
                S::Han => h += 1,
                _ => {}
            }
        }
        kana += k;
        if k > 0 || h > 0 {
            jp_lines += 1;
            if h > k {
                kanji_lines += 1;
            }
        }
    }
    other >= 3 || (kana >= 3 && kanji_lines * 2 < jp_lines)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum S {
    Hangul,
    Kana,
    Han,
    Cyr,
    Greek,
    Other,
}

fn script(c: char) -> S {
    match c {
        '\u{AC00}'..='\u{D7A3}' | '\u{3131}'..='\u{318E}' => S::Hangul,
        '\u{3041}'..='\u{3096}' | 'ゝ' | 'ゞ' | '\u{30A1}'..='\u{30FA}' | 'ー' | 'ヽ' | 'ヾ' => S::Kana,
        '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}' | '々' => S::Han,
        '\u{0400}'..='\u{04FF}' => S::Cyr,
        '\u{0370}'..='\u{03FF}' if c.is_alphabetic() => S::Greek,
        _ => S::Other,
    }
}

/// One line in Latin letters ("" when it has nothing to read, or reads the same).
fn reading(line: &str, cyr: Cyr) -> String {
    let chars: Vec<char> = line.chars().collect();
    // the line cut into runs of one script (an apostrophe inside a Cyrillic word belongs to it)
    let mut runs: Vec<(S, Vec<char>)> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let mut s = script(c);
        if matches!(c, '\'' | '’' | 'ʼ') && i > 0 && script(chars[i - 1]) == S::Cyr && chars.get(i + 1).is_some_and(|n| script(*n) == S::Cyr) {
            s = S::Cyr;
        }
        match runs.last_mut() {
            Some((rs, v)) if *rs == s => v.push(c),
            _ => runs.push((s, vec![c])),
        }
    }
    if !runs.iter().any(|(s, _)| matches!(s, S::Hangul | S::Kana | S::Cyr | S::Greek)) {
        return String::new();
    }
    let mut out = String::new();
    let mut last = S::Other;
    for (s, run) in &runs {
        // kanji left as they are, set apart from the kana read around them
        if matches!((last, s), (S::Kana, S::Han) | (S::Han, S::Kana)) {
            out.push(' ');
        }
        match s {
            S::Hangul => out.push_str(&hangul(run)),
            S::Kana => out.push_str(&kana(run)),
            S::Cyr => out.push_str(&cyrillic(run, cyr)),
            S::Greek => out.push_str(&greek(run)),
            S::Han | S::Other => {
                for &c in run {
                    match c {
                        '、' | '，' => out.push_str(", "),
                        '。' => out.push_str(". "),
                        '「' | '」' | '『' | '』' => out.push('"'),
                        '・' | '\u{3000}' => out.push(' '),
                        '〜' => out.push('~'),
                        // full-width letters, digits and signs
                        '\u{FF01}'..='\u{FF5E}' => out.push(char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)),
                        c => out.push(c),
                    }
                }
            }
        }
        last = *s;
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let out = out.replace(" ,", ",").replace(" .", ".");
    if out == line.split_whitespace().collect::<Vec<_>>().join(" ") { String::new() } else { out }
}

// ───────────────────────── Korean ─────────────────────────

const INITIALS: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const VOWELS: [&str; 21] = ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
/// A final before a pause (or a consonant that changes nothing).
const FINALS: [&str; 28] =
    ["", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t"];
/// A final before a vowel: carried over to it (what stays, what goes on). ㅇ stays; ㅎ is not heard.
const CARRIED: [(&str, &str); 28] = [
    ("", ""),
    ("", "g"),
    ("", "kk"),
    ("k", "s"),
    ("", "n"),
    ("n", "j"),
    ("", "n"),
    ("", "d"),
    ("", "r"),
    ("l", "g"),
    ("l", "m"),
    ("l", "b"),
    ("l", "s"),
    ("l", "t"),
    ("l", "p"),
    ("", "r"),
    ("", "m"),
    ("", "b"),
    ("p", "s"),
    ("", "s"),
    ("", "ss"),
    ("ng", ""),
    ("", "j"),
    ("", "ch"),
    ("", "k"),
    ("", "t"),
    ("", "p"),
    ("", ""),
];
// indexes of the initials
const I_G: usize = 0;
const I_N: usize = 2;
const I_D: usize = 3;
const I_R: usize = 5;
const I_M: usize = 6;
const I_S: usize = 9;
const I_NONE: usize = 11;
const I_J: usize = 12;
const V_I: usize = 20;

/// The final `t` of a syllable and the initial `l` (vowel `v`) of the next one in the same word, as they are heard:
/// (the final written, the initial written).
fn meet(t: usize, l: usize, v: usize) -> (&'static str, &'static str) {
    // the families of finals heard as k, t and p
    let k_like = matches!(t, 1 | 2 | 3 | 9 | 24);
    let t_like = matches!(t, 7 | 19 | 20 | 22 | 23 | 25 | 27);
    let p_like = matches!(t, 14 | 17 | 18 | 26);
    match l {
        I_NONE => {
            // ㄷ, ㅌ before 이: ji, chi
            if v == V_I {
                match t {
                    7 => return ("", "j"),
                    25 => return ("", "ch"),
                    13 => return ("l", "ch"),
                    _ => {}
                }
            }
            CARRIED[t]
        }
        // ㅎ with ㄱ, ㄷ, ㅈ: k, t, ch
        I_G | I_D | I_J if matches!(t, 27 | 6 | 15) => {
            let rest = match t {
                6 => "n",
                15 => "l",
                _ => "",
            };
            (rest, ["k", "t", "ch"][[I_G, I_D, I_J].iter().position(|x| *x == l).unwrap_or(0)])
        }
        I_S if t == 27 => ("", "ss"),
        // before ㄴ and ㅁ the k, t and p sounds become nasal
        I_N | I_M => {
            if k_like {
                ("ng", INITIALS[l])
            } else if t_like {
                ("n", INITIALS[l])
            } else if p_like {
                ("m", INITIALS[l])
            } else if l == I_N && matches!(t, 8 | 12 | 13 | 15) {
                ("l", "l")
            } else {
                (FINALS[t], INITIALS[l])
            }
        }
        I_R => match t {
            0 => ("", "r"),
            4 | 8 | 11 | 12 | 13 | 15 => ("l", "l"),
            10 | 16 => ("m", "n"),
            21 => ("ng", "n"),
            _ if k_like => ("ng", "n"),
            _ if p_like => ("m", "n"),
            _ => ("n", "n"),
        },
        _ => (FINALS[t], INITIALS[l]),
    }
}

/// The compatibility letters written alone (ㅋㅋ): their sound, letter by letter.
fn jamo(c: char) -> &'static str {
    const CONS: [&str; 30] = [
        "g", "kk", "gs", "n", "nj", "nh", "d", "tt", "r", "lg", "lm", "lb", "ls", "lt", "lp", "lh", "m", "b", "pp", "bs", "s", "ss", "ng", "j", "jj", "ch",
        "k", "t", "p", "h",
    ];
    let n = c as usize;
    if (0x3131..0x3131 + 30).contains(&n) {
        CONS[n - 0x3131]
    } else if (0x314F..0x314F + 21).contains(&n) {
        VOWELS[n - 0x314F]
    } else {
        ""
    }
}

fn hangul(run: &[char]) -> String {
    // (initial, vowel, final) of each block; None: a letter written alone
    let blocks: Vec<Option<(usize, usize, usize)>> = run
        .iter()
        .map(|&c| {
            let s = (c as u32).checked_sub(0xAC00).filter(|s| *s < 11172)? as usize;
            Some((s / 588, (s % 588) / 28, s % 28))
        })
        .collect();
    let mut out = String::new();
    // the initial of the block, as the final before it left it
    let mut init: Option<&str> = None;
    for (k, b) in blocks.iter().enumerate() {
        let Some((l, v, t)) = *b else {
            out.push_str(jamo(run[k]));
            init = None;
            continue;
        };
        out.push_str(init.take().unwrap_or(INITIALS[l]));
        out.push_str(VOWELS[v]);
        match blocks.get(k + 1).copied().flatten() {
            Some((nl, nv, _)) => {
                let (fin, next) = meet(t, nl, nv);
                out.push_str(fin);
                init = Some(next);
            }
            None => out.push_str(FINALS[t]),
        }
    }
    out
}

// ───────────────────────── Japanese ─────────────────────────

/// The hiragana from ぁ (U+3041) to ゖ (U+3096). っ is the doubled consonant, handled apart.
const KANA: [&str; 86] = [
    "a", "a", "i", "i", "u", "u", "e", "e", "o", "o", "ka", "ga", "ki", "gi", "ku", "gu", "ke", "ge", "ko", "go", "sa", "za", "shi", "ji", "su", "zu", "se",
    "ze", "so", "zo", "ta", "da", "chi", "ji", "", "tsu", "zu", "te", "de", "to", "do", "na", "ni", "nu", "ne", "no", "ha", "ba", "pa", "hi", "bi", "pi", "fu",
    "bu", "pu", "he", "be", "pe", "ho", "bo", "po", "ma", "mi", "mu", "me", "mo", "ya", "ya", "yu", "yu", "yo", "yo", "ra", "ri", "ru", "re", "ro", "wa", "wa",
    "i", "e", "o", "n", "vu", "ka", "ke",
];

/// Katakana as hiragana (the same sounds); the four katakana with no hiragana kept apart.
fn hira(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        'ヽ' => 'ゝ',
        'ヾ' => 'ゞ',
        c => c,
    }
}

fn small_vowel(c: char) -> Option<char> {
    Some(match c {
        'ぁ' => 'a',
        'ぃ' => 'i',
        'ぅ' => 'u',
        'ぇ' => 'e',
        'ぉ' => 'o',
        _ => return None,
    })
}

fn small_y(c: char) -> Option<&'static str> {
    Some(match c {
        'ゃ' => "a",
        'ゅ' => "u",
        'ょ' => "o",
        _ => return None,
    })
}

/// A kana and the small one after it, read as one sound (きゃ kya, しゃ sha, ふぁ fa, てぃ ti, うぃ wi…).
fn joined(base: &str, small: char) -> String {
    let stem = |s: &str| s[..s.len() - 1].to_string();
    if let Some(v) = small_y(small) {
        return match base {
            "shi" | "chi" | "ji" => stem(base) + v,
            b if b.len() > 1 => stem(b) + "y" + v,
            b => format!("{b}y{v}"),
        };
    }
    if small == 'ゎ' {
        return match base {
            "ku" | "gu" => stem(base) + "wa",
            b => format!("{b}wa"),
        };
    }
    let Some(v) = small_vowel(small) else { return base.to_string() };
    match (base, v) {
        ("u", v) => format!("w{v}"),
        ("i", 'e') => "ye".into(),
        ("shi" | "chi" | "ji", v) => stem(base) + &v.to_string(),
        ("tsu" | "fu" | "vu", v) => stem(base) + &v.to_string(),
        ("te" | "de", 'i') | ("to" | "do", 'u') => stem(base) + &v.to_string(),
        ("ku" | "gu", 'a') => stem(base) + "wa",
        (b, 'e') if b.len() > 1 && b.ends_with('i') => stem(b) + "ye",
        (b, v) => format!("{b}{v}"),
    }
}

/// A kana's sound with the two dots (か ka → が ga).
fn voiced(s: &str) -> String {
    for (from, to) in [("shi", "ji"), ("chi", "ji"), ("tsu", "zu"), ("fu", "bu"), ("k", "g"), ("s", "z"), ("t", "d"), ("h", "b")] {
        if let Some(rest) = s.strip_prefix(from) {
            return format!("{to}{rest}");
        }
    }
    s.to_string()
}

fn macron(v: char) -> Option<char> {
    Some(match v {
        'a' => 'ā',
        'i' => 'ī',
        'u' => 'ū',
        'e' => 'ē',
        'o' => 'ō',
        _ => return None,
    })
}

/// The last vowel written made long, when there is one.
fn lengthen(out: &mut String) -> bool {
    match out.chars().last().and_then(macron) {
        Some(m) => {
            out.pop();
            out.push(m);
            true
        }
        None => false,
    }
}

enum Tok {
    Syl(String),
    /// っ: the next consonant doubled
    Double,
    /// ー: the vowel before made long
    Long,
}

fn kana(run: &[char]) -> String {
    let run: Vec<char> = run.iter().map(|c| hira(*c)).collect();
    let mut toks: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < run.len() {
        let c = run[i];
        i += 1;
        let syl = match c {
            'ー' => {
                toks.push(Tok::Long);
                continue;
            }
            'っ' => {
                toks.push(Tok::Double);
                continue;
            }
            // ゝ ゞ: the kana before again (ゞ: voiced)
            'ゝ' | 'ゞ' => match toks.iter().rev().find_map(|t| if let Tok::Syl(s) = t { Some(s.clone()) } else { None }) {
                Some(s) if c == 'ゞ' => voiced(&s),
                Some(s) => s,
                None => continue,
            },
            'ヷ' => "va".into(),
            'ヸ' => "vi".into(),
            'ヹ' => "ve".into(),
            'ヺ' => "vo".into(),
            c => {
                let base = KANA.get((c as u32).wrapping_sub(0x3041) as usize).copied().unwrap_or("");
                let regular = small_vowel(c).is_none() && small_y(c).is_none() && !matches!(c, 'ゎ' | 'ん');
                match run.get(i) {
                    Some(&n) if regular && (small_vowel(n).is_some() || small_y(n).is_some() || n == 'ゎ') => {
                        i += 1;
                        joined(base, n)
                    }
                    _ => base.to_string(),
                }
            }
        };
        toks.push(Tok::Syl(syl));
    }
    let mut out = String::new();
    let (mut double, mut after_n, mut prev_syl) = (false, false, false);
    for t in toks {
        match t {
            Tok::Double => {
                double = true;
                prev_syl = false;
            }
            Tok::Long => {
                lengthen(&mut out);
                after_n = false;
                prev_syl = false;
            }
            Tok::Syl(s) => {
                // おう, おお, うう: one long vowel
                if prev_syl && !double && ((s == "u" && (out.ends_with('o') || out.ends_with('u'))) || (s == "o" && out.ends_with('o'))) && lengthen(&mut out) {
                    after_n = false;
                    continue;
                }
                if double {
                    if s.starts_with("ch") {
                        out.push('t');
                    } else if let Some(f) = s.chars().next().filter(|f| !"aiueon".contains(*f)) {
                        out.push(f);
                    }
                    double = false;
                }
                // ん before a vowel or a y: n'
                if after_n && s.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) {
                    out.push('\'');
                }
                after_n = s == "n";
                out.push_str(&s);
                prev_syl = true;
            }
        }
    }
    out
}

// ───────────────────────── Cyrillic ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cyr {
    Russian,
    Ukrainian,
    Bulgarian,
    Serbian,
}

/// Which language the Cyrillic of the song is, from the letters only some of them have.
fn variant(lines: &[String]) -> Cyr {
    let text: String = lines.join("\n").to_lowercase();
    let has = |set: &str| text.chars().any(|c| set.contains(c));
    if has("ђћјљњџ") {
        return Cyr::Serbian;
    }
    if has("іїєґ") {
        return Cyr::Ukrainian;
    }
    if has("ыэё") {
        return Cyr::Russian;
    }
    // Bulgarian writes ъ as a vowel, Russian only before е, ё, ю, я
    let chars: Vec<char> = text.chars().collect();
    let vowel_ъ = chars.iter().enumerate().any(|(i, c)| *c == 'ъ' && !chars.get(i + 1).is_some_and(|n| "еёюя".contains(*n)));
    if vowel_ъ || has("щ") && text.matches('ъ').count() >= 2 { Cyr::Bulgarian } else { Cyr::Russian }
}

/// `s` with the case of the letter it reads: capital first letter, or all capitals in a word written so.
fn cased(s: &str, upper: bool, word_upper: bool) -> String {
    if !upper {
        return s.to_string();
    }
    if word_upper {
        return s.to_uppercase();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn cyrillic(run: &[char], var: Cyr) -> String {
    let low: Vec<char> = run.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    // (an apostrophe inside a word does not start a new one)
    let letter = |c: char| c.is_alphabetic() || matches!(c, '\'' | '’' | 'ʼ');
    let mut out = String::new();
    for (i, &c) in low.iter().enumerate() {
        let start = i == 0 || !letter(low[i - 1]);
        let prev = if start { None } else { Some(low[i - 1]) };
        let end = low.get(i + 1).is_none_or(|n| !letter(*n));
        let s: &str = match var {
            Cyr::Russian => {
                let soft = start || prev.is_some_and(|p| "аеёиоуыэюяъь".contains(p));
                match c {
                    'е' if soft => "ye",
                    'ё' if prev.is_some_and(|p| "жчшщ".contains(p)) => "o",
                    'ё' => "yo",
                    'х' => "kh",
                    'щ' => "shch",
                    'ы' => "y",
                    'э' => "e",
                    c => common(c),
                }
            }
            Cyr::Ukrainian => match c {
                'г' if prev == Some('з') => "gh",
                'г' => "h",
                'ґ' => "g",
                'и' => "y",
                'і' => "i",
                'є' if start => "ye",
                'є' => "ie",
                'ї' if start => "yi",
                'ї' => "i",
                'й' if start => "y",
                'й' => "i",
                'ю' if start => "yu",
                'ю' => "iu",
                'я' if start => "ya",
                'я' => "ia",
                'х' => "kh",
                'щ' => "shch",
                '\'' | '’' | 'ʼ' => "",
                c => common(c),
            },
            Cyr::Bulgarian => match c {
                'х' => "h",
                'щ' => "sht",
                'ъ' => "a",
                'ь' => "y",
                'я' if end && prev == Some('и') => "a",
                c => common(c),
            },
            Cyr::Serbian => match c {
                'ђ' => "đ",
                'ж' => "ž",
                'ј' => "j",
                'љ' => "lj",
                'њ' => "nj",
                'ћ' => "ć",
                'ц' => "c",
                'ч' => "č",
                'џ' => "dž",
                'ш' => "š",
                'х' => "h",
                c => common(c),
            },
        };
        let upper = run[i].is_uppercase();
        let word_upper = upper && (run.get(i + 1).is_some_and(|n| n.is_uppercase()) || (i > 0 && run[i - 1].is_uppercase()));
        if s.is_empty() && !matches!(c, 'ъ' | 'ь' | '\'' | '’' | 'ʼ') {
            // a letter none of these languages has: as it is
            out.push(run[i]);
        } else {
            out.push_str(&cased(s, upper, word_upper));
        }
    }
    out
}

/// The letters read the same way in the four.
fn common(c: char) -> &'static str {
    match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ю' => "yu",
        'я' => "ya",
        'ё' => "yo",
        'є' => "ye",
        'і' => "i",
        'ї' => "yi",
        'ґ' => "g",
        'ў' => "w",
        'ѓ' => "gj",
        'ќ' => "kj",
        'ѕ' => "dz",
        'ј' => "j",
        'љ' => "lj",
        'њ' => "nj",
        'џ' => "dž",
        _ => "",
    }
}

// ───────────────────────── Greek ─────────────────────────

/// A Greek letter without its accent: (the small letter, a capital, an accent, a diaeresis).
fn greek_base(c: char) -> Option<(char, bool, bool, bool)> {
    let (base, tonos, dia) = match c {
        'ά' => ('α', true, false),
        'έ' => ('ε', true, false),
        'ή' => ('η', true, false),
        'ί' => ('ι', true, false),
        'ό' => ('ο', true, false),
        'ύ' => ('υ', true, false),
        'ώ' => ('ω', true, false),
        'ϊ' => ('ι', false, true),
        'ϋ' => ('υ', false, true),
        'ΐ' => ('ι', true, true),
        'ΰ' => ('υ', true, true),
        'Ά' => ('Α', true, false),
        'Έ' => ('Ε', true, false),
        'Ή' => ('Η', true, false),
        'Ί' => ('Ι', true, false),
        'Ό' => ('Ο', true, false),
        'Ύ' => ('Υ', true, false),
        'Ώ' => ('Ω', true, false),
        'Ϊ' => ('Ι', false, true),
        'Ϋ' => ('Υ', false, true),
        c => (c, false, false),
    };
    let upper = ('Α'..='Ω').contains(&base);
    let low = if upper { char::from_u32(base as u32 + 0x20)? } else { base };
    ('α'..='ω').contains(&low).then_some((low, upper, tonos, dia))
}

fn greek_letter(c: char) -> &'static str {
    match c {
        'α' => "a",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' => "e",
        'ζ' => "z",
        'η' => "i",
        'θ' => "th",
        'ι' => "i",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' => "o",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'υ' => "y",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        'ω' => "o",
        _ => "",
    }
}

fn greek(run: &[char]) -> String {
    let g: Vec<Option<(char, bool, bool, bool)>> = run.iter().map(|c| greek_base(*c)).collect();
    let low = |i: usize| g.get(i).copied().flatten().map(|x| x.0);
    let mut out = String::new();
    let mut i = 0;
    while i < run.len() {
        let Some((c, upper, tonos, _)) = g[i] else {
            out.push(run[i]);
            i += 1;
            continue;
        };
        let start = i == 0 || g[i - 1].is_none();
        let next = g.get(i + 1).copied().flatten();
        let upper_word = upper && (next.is_some_and(|n| n.1) || (i > 0 && g[i - 1].is_some_and(|p| p.1)));
        // two letters read as one sound
        let (s, n): (String, usize) = match (c, next) {
            // ου
            ('ο', Some(('υ', _, _, false))) if !tonos => ("ou".into(), 2),
            // αυ, ευ, ηυ: v before a vowel or a voiced consonant, f before the others and at the end
            ('α' | 'ε' | 'η', Some(('υ', _, _, false))) if !tonos => {
                let voiced = low(i + 2).is_some_and(|a| "αεηιουωβγδζλμνρ".contains(a));
                (format!("{}{}", greek_letter(c), if voiced { "v" } else { "f" }), 2)
            }
            // μπ, ντ at the start of a word: b, d
            ('μ', Some(('π', ..))) if start => ("b".into(), 2),
            ('ν', Some(('τ', ..))) if start => ("d".into(), 2),
            // γ before γ, ξ, χ: n
            ('γ', Some(('γ' | 'ξ' | 'χ', ..))) => ("n".into(), 1),
            _ => (greek_letter(c).into(), 1),
        };
        out.push_str(&cased(&s, upper, upper_word));
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> String {
        reading(s, variant(&[s.to_string()]))
    }

    fn v(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn korean_syllables_and_their_meetings() {
        for (ko, rr) in [
            // letter by letter
            ("가나다", "ganada"),
            ("바다", "bada"),
            ("하늘", "haneul"),
            ("우리", "uri"),
            ("의자", "uija"),
            ("왜", "wae"),
            ("꽃", "kkot"),
            ("밤 하늘", "bam haneul"),
            // a final carried over to the vowel after it
            ("한국어", "hangugeo"),
            ("음악", "eumak"),
            ("맞아", "maja"),
            ("있어", "isseo"),
            ("없어", "eopseo"),
            ("읽어", "ilgeo"),
            ("않아", "ana"),
            ("싫어", "sireo"),
            ("좋아요", "joayo"),
            ("영어", "yeongeo"),
            // ㄷ, ㅌ before 이
            ("같이", "gachi"),
            ("굳이", "guji"),
            // nasals
            ("감사합니다", "gamsahamnida"),
            ("백마", "baengma"),
            ("꽃눈", "kkonnun"),
            ("앞문", "ammun"),
            // ㄹ
            ("신라", "silla"),
            ("설날", "seollal"),
            ("빨리", "ppalli"),
            ("종로", "jongno"),
            ("독립", "dongnip"),
            ("음료", "eumnyo"),
            // ㅎ
            ("좋고", "joko"),
            ("많다", "manta"),
            ("축하", "chukha"),
            ("사랑해", "saranghae"),
            // across words: nothing changes
            ("꽃 아래", "kkot arae"),
            // letters written alone, Latin letters and signs kept
            ("ㅋㅋㅋ", "kkk"),
            ("Baby 너를 기다려!", "Baby neoreul gidaryeo!"),
        ] {
            assert_eq!(r(ko), rr, "{ko}");
        }
    }

    #[test]
    fn japanese_kana_in_hepburn() {
        for (ja, he) in [
            ("さくら", "sakura"),
            ("ひかり", "hikari"),
            ("しずか", "shizuka"),
            ("ちいさな", "chiisana"),
            ("つきよ", "tsukiyo"),
            ("ふね", "fune"),
            ("を", "o"),
            // small kana
            ("きょう", "kyō"),
            ("しゃしん", "shashin"),
            ("ちゃいろ", "chairo"),
            ("じゅう", "jū"),
            ("りょこう", "ryokō"),
            ("にゃあ", "nyaa"),
            // the doubled consonant
            ("きって", "kitte"),
            ("まっちゃ", "matcha"),
            ("ざっし", "zasshi"),
            ("いっぱい", "ippai"),
            ("あっ", "a"),
            // long vowels
            ("おとうさん", "otōsan"),
            ("とおい", "tōi"),
            ("すうがく", "sūgaku"),
            ("ラーメン", "rāmen"),
            ("コーヒー", "kōhī"),
            ("スーパー", "sūpā"),
            // ん before a vowel or y
            ("きんえん", "kin'en"),
            ("ほんや", "hon'ya"),
            ("さんぽ", "sanpo"),
            // katakana sounds of other languages
            ("ファン", "fan"),
            ("ティー", "tī"),
            ("ウィンド", "windo"),
            ("シェフ", "shefu"),
            ("ヴァイオリン", "vaiorin"),
            ("ディスコ", "disuko"),
            // marks and signs
            ("ここ、そこ。", "koko, soko."),
            ("いすゞ", "isuzu"),
            ("ドリーム・ボート", "dorīmu bōto"),
        ] {
            assert_eq!(r(ja), he, "{ja}");
        }
    }

    #[test]
    fn kanji_are_left_as_they_are() {
        // the kana around them read, set apart; nothing guessed for the kanji
        // (no words cut: Japanese writes none, and finding them needs a dictionary)
        assert_eq!(r("空がひかる"), "空 gahikaru");
        assert_eq!(r("青い海へ"), "青 i 海 he");
        // kanji alone: nothing to read
        assert_eq!(r("青空"), "");
        // a song mostly in kanji: not offered; mostly kana: offered
        assert!(!offered(&v(&["青空白雲の歌", "春夏秋冬", "月光と星光", "ゆめ"])));
        assert!(offered(&v(&["そらがひかる", "青いうみへ", "ふねはゆく"])));
        // Chinese: never
        assert!(readings(&v(&["月亮照着小船", "风吹过山谷", "我们一起唱"])).is_none());
    }

    #[test]
    fn cyrillic_by_language() {
        // Russian
        let ru = v(&["Ёжик и дым", "Ещё щука ест", "Съешь хлеб"]);
        assert_eq!(readings(&ru).unwrap(), v(&["Yozhik i dym", "Yeshcho shchuka yest", "Syesh khleb"]));
        assert_eq!(r("Мы поём"), "My poyom");
        assert_eq!(r("ЖАРКО"), "ZHARKO");
        // Ukrainian (2010): initial and inner forms
        assert_eq!(r("Їжак і ялинка"), "Yizhak i yalynka");
        assert_eq!(r("Згорів гай, моя"), "Zghoriv hai, moia");
        assert_eq!(reading("пʼять", Cyr::Ukrainian), "piat");
        assert_eq!(reading("п'ять", Cyr::Ukrainian), "piat");
        assert_eq!(variant(&v(&["Їжак", "пʼять"])), Cyr::Ukrainian);
        assert_eq!(r("Ґанок, Євген"), "Ganok, Yevhen");
        // Bulgarian
        let bg = v(&["Щъркел в дъжда", "Мъгла и слънце", "Ябълка"]);
        assert_eq!(variant(&bg), Cyr::Bulgarian);
        assert_eq!(readings(&bg).unwrap(), v(&["Shtarkel v dazhda", "Magla i slantse", "Yabalka"]));
        // Serbian: its own Latin letters
        assert_eq!(r("Ђак чува џеп"), "Đak čuva džep");
        assert_eq!(r("Љубав и ћуп"), "Ljubav i ćup");
        assert_eq!(r("њива"), "njiva");
        // Latin letters in between stay
        assert_eq!(r("Hey, ночь!"), "Hey, noch!");
    }

    #[test]
    fn greek_letters() {
        for (el, lat) in [
            ("Καλημέρα", "Kalimera"),
            ("θάλασσα", "thalassa"),
            ("ουρανός", "ouranos"),
            ("αυγή", "avgi"),
            ("αυτός", "aftos"),
            ("ευχή", "efchi"),
            ("μπάλα", "bala"),
            ("ντομάτα", "domata"),
            ("έμπορος", "emporos"),
            ("άγγελος", "angelos"),
            ("Ψάρι και χαρά", "Psari kai chara"),
            ("ΦΩΣ", "FOS"),
        ] {
            assert_eq!(r(el), lat, "{el}");
        }
    }

    #[test]
    fn what_is_offered() {
        // Latin letters only, or almost nothing: no button
        assert!(readings(&v(&["the copper owl", "a slow red bus"])).is_none());
        assert!(!offered(&v(&["la lune", "ок"])));
        // Arabic: not read
        assert!(readings(&v(&["مرحبا يا قمر", "نور"])).is_none());
        // a mixed song: only the lines that need it
        let mixed = readings(&v(&["Baby baby", "너를 기다려", "", "♪"])).unwrap();
        assert_eq!(mixed, v(&["", "neoreul gidaryeo", "", ""]));
    }
}
