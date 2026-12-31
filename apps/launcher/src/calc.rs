//! The calculator: expressions (+ − × ÷ ^ %, parentheses, functions, constants), percentages ("20% of 150",
//! "80 + 15%") and unit conversions ("5 km in mi", "70 f to c", "1.5 GB in MB").
//! Pure logic, no window: tested below.

/// What the box shows for a calculation: the value to copy, and the line under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub value: String,
    pub detail: String,
}

/// Do numbers have a decimal comma in the interface's language ("1.500,25")? English, Japanese and Chinese write
/// "1,500.25".
pub fn decimal_comma() -> bool {
    use plume_ui::lang::{Lang, current};
    !matches!(current(), Lang::En | Lang::Ja | Lang::Zh)
}

/// Tries the text as a calculation. None: it is not one (a plain word, a lone number, a syntax error). `comma`: see
/// [`decimal_comma`]; the answer is written the same way, so that it can be pasted where that language is used.
pub fn eval(input: &str, comma: bool) -> Option<Answer> {
    let mut a = compute(input, comma)?;
    if comma {
        // (only the number: "1,609344 km")
        let end = a.value.find(' ').unwrap_or(a.value.len());
        a.value = a.value[..end].replace('.', ",") + &a.value[end..];
    }
    Some(a)
}

fn compute(input: &str, comma: bool) -> Option<Answer> {
    // full-width digits and signs (Japanese and Chinese keyboards): "１０＋５" is "10+5"
    let s: String = input.chars().map(|c| if ('\u{ff01}'..='\u{ff5e}').contains(&c) { char::from_u32(c as u32 - 0xfee0).unwrap_or(c) } else { c }).collect();
    let s = s.trim();
    let forced = s.starts_with('=');
    let s = s.trim_start_matches('=').trim();
    if s.is_empty() {
        return None;
    }
    if let Some(a) = convert(s, comma) {
        return Some(a);
    }
    if !forced && written_number(s) {
        return None;
    }
    let toks = lex(s, comma)?;
    // a lone number is not a calculation (unless "=" asks for one)
    if !forced && !toks.iter().any(|t| !matches!(t, Tok::Num(_))) {
        return None;
    }
    // a single word ("pi", "e") only with "="
    if !forced && toks.len() == 1 {
        return None;
    }
    let mut p = Parser::new(&toks);
    let v = p.expr()?;
    if p.at != toks.len() || !v.is_finite() {
        return None;
    }
    Some(Answer { value: format_num(v), detail: format!("{s} =") })
}

/// A date ("2026-12-28", "28/12/2026") or a telephone number ("06-12-34-56-78", "800-555-1234"): typed to find a file, it
/// is not a subtraction nor a division. ("=2026-12-28" still is.)
fn written_number(s: &str) -> bool {
    let Some(sign) = s.chars().find(|c| !c.is_ascii_digit()).filter(|c| matches!(c, '-' | '/')) else { return false };
    let parts: Vec<&str> = s.split(sign).collect();
    if parts.iter().any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let n = |i: usize| parts[i].parse::<u32>().unwrap_or(0);
    let year = |i: usize| parts[i].len() == 4 && (1000..3000).contains(&n(i));
    let day_month = |a: u32, b: u32| (1..=12).contains(&a.min(b)) && (1..=31).contains(&a.max(b));
    let date = parts.len() == 3 && (year(0) && day_month(n(1), n(2)) || year(2) && day_month(n(0), n(1)));
    // nobody writes 05 for 5 in a sum
    let zero = parts.iter().any(|p| p.len() > 1 && p.starts_with('0'));
    let lengths: Vec<usize> = parts.iter().map(|p| p.len()).collect();
    date || zero || sign == '-' && (lengths.ends_with(&[3, 3, 4]) && (lengths.len() == 3 || lengths.len() == 4 && parts[0] == "1"))
}

// ───────────────────────── the words of every language ─────────────────────────
// The calculator understands all of them whatever the interface's language: a French speaker may type in English.
// Compared without accents nor case (`plain`): "raiz" is "raíz", "Kilometrow" is "kilometrów".

/// "of" after a percentage: "20% of 150" (en), de/des (fr), de (es, pt), von (de), di (it), van (nl), z (pl); the
/// Japanese and Chinese order is the other way round ("150の20%"), which a product does not mind. Turkish: see `lex`.
const OF: &[&str] = &["of", "de", "des", "von", "vom", "di", "del", "della", "dei", "da", "do", "das", "dos", "van", "z", "ze", "の", "的"];

/// Square root: en, fr, es, de, it, pt, nl, pl, tr, ja, zh.
const SQRT: &[&str] = &["sqrt", "racine", "raíz", "wurzel", "radice", "raiz", "wortel", "pierwiastek", "karekök", "ルート", "平方根", "根号"];

/// Rounding: en, fr, es, de, it, pt, nl, pl, tr, ja, zh.
const ROUND: &[&str] = &[
    "round",
    "arrondi",
    "arrondir",
    "redondear",
    "redondea",
    "runden",
    "arrotonda",
    "arrotondare",
    "arredondar",
    "arredonda",
    "afronden",
    "zaokrąglij",
    "yuvarla",
    "四捨五入",
    "四舍五入",
];

/// Between a quantity and the unit it is converted to, spaces around: en, fr ("en", "vers"), es/it ("a"), es ("en"),
/// de ("in", "nach"), pt ("em", "para"), nl ("in", "naar"), pl ("na", "w"), tr ("kaç": "5 km kaç mil").
const INTO: &[&str] = &[" in ", " to ", " into ", " -> ", " → ", " = ", " en ", " vers ", " a ", " nach ", " em ", " para ", " naar ", " na ", " w ", " kaç "];

/// The same in Japanese and Chinese, written without spaces ("5キロメートルをマイルに", "5公里是多少英里"); longer first.
const INTO_CJK: &[&str] = &[
    "等于多少",
    "等於多少",
    "是多少",
    "换算成",
    "换算为",
    "換算成",
    "转换成",
    "转换为",
    "轉換成",
    "转成",
    "转为",
    "等于",
    "等於",
    "转",
    "轉",
    "到",
    "を",
    "は何",
    "は",
];

/// Around the target unit in Japanese and Chinese: "…を マイル に", "…は 何 分", "…是 多少 英里".
const BEFORE_UNIT: &[&str] = &["何", "多少"];
const AFTER_UNIT: &[&str] = &["に変換して", "に変換", "にして", "に", "へ", "ですか", "?"];

/// Unit names in the suite's languages (es, de, it, pt, nl, pl, tr, ja, zh; English and French are in `UNITS`),
/// by the first name of their unit in `UNITS`.
const UNIT_WORDS: &[(&str, &[&str])] = &[
    ("mm", &["milímetro", "milímetros", "millimeter", "millimetro", "millimetri", "milimetr", "milimetry", "milimetrów", "milimetre", "ミリメートル", "毫米"]),
    (
        "cm",
        &[
            "centímetro",
            "centímetros",
            "zentimeter",
            "centimetro",
            "centimetri",
            "centymetr",
            "centymetry",
            "centymetrów",
            "santimetre",
            "santim",
            "センチメートル",
            "センチ",
            "厘米",
            "公分",
        ],
    ),
    ("m", &["metro", "metros", "metri", "metr", "metry", "metrów", "metre", "メートル", "米", "公尺"]),
    (
        "km",
        &[
            "kilómetro",
            "kilómetros",
            "chilometro",
            "chilometri",
            "quilômetro",
            "quilômetros",
            "quilómetro",
            "quilómetros",
            "kilometr",
            "kilometry",
            "kilometrów",
            "kilometre",
            "キロメートル",
            "公里",
            "千米",
        ],
    ),
    ("in", &["pulgada", "pulgadas", "zoll", "pollice", "pollici", "polegada", "polegadas", "duim", "cal", "cale", "cali", "inç", "インチ", "英寸"]),
    ("ft", &["pie", "pies", "fuß", "fuss", "piede", "piedi", "pé", "pés", "voet", "stopa", "stopy", "stóp", "fit", "フィート", "英尺"]),
    ("yd", &["yarda", "yardas", "iarda", "iarde", "jarda", "jardas", "jard", "jardy", "ヤード", "码"]),
    ("mi", &["milla", "millas", "meile", "meilen", "miglio", "miglia", "milha", "milhas", "mijl", "mijlen", "mila", "mile", "mil", "マイル", "英里"]),
    ("mg", &["miligramo", "miligramos", "milligramm", "milligrammo", "milligrammi", "miligrama", "miligramas", "miligram", "miligramy", "ミリグラム", "毫克"]),
    ("g", &["gramo", "gramos", "gramm", "grammo", "grammi", "grama", "gramas", "gram", "gramy", "gramów", "グラム", "克"]),
    (
        "kg",
        &[
            "kilogramo",
            "kilogramos",
            "kilogramm",
            "chilogrammo",
            "chilogrammi",
            "chilo",
            "chili",
            "quilograma",
            "quilogramas",
            "quilo",
            "quilos",
            "kilogrammen",
            "kilogramy",
            "kilogramów",
            "キログラム",
            "公斤",
            "千克",
        ],
    ),
    ("t", &["tonelada", "toneladas", "tonnellata", "tonnellate", "tona", "tony", "ton", "トン", "吨"]),
    ("oz", &["onza", "onzas", "unze", "unzen", "oncia", "onça", "onças", "uncja", "uncje", "uncji", "オンス", "盎司"]),
    ("lb", &["libra", "libras", "pfund", "libbra", "libbre", "pond", "ponden", "funt", "funty", "funtów", "libre", "ポンド", "磅"]),
    ("ml", &["mililitro", "mililitros", "milliliter", "millilitro", "millilitri", "mililitr", "mililitry", "mililitrów", "mililitre", "ミリリットル", "毫升"]),
    ("l", &["litro", "litros", "litri", "litr", "litry", "litrów", "litre", "リットル", "升", "公升"]),
    ("gal", &["galón", "galones", "gallone", "gallonen", "galloni", "galão", "galões", "galon", "galony", "ガロン", "加仑"]),
    ("b", &["bayt", "バイト", "字节"]),
    ("s", &["segundo", "segundos", "sekunde", "sekunden", "secondo", "secondi", "seconden", "sekunda", "sekundy", "sekund", "saniye", "秒"]),
    ("min", &["minuto", "minutos", "minuten", "minuti", "minuut", "minuta", "minuty", "minut", "dakika", "分", "分間", "分钟", "分鐘"]),
    ("h", &["hora", "horas", "stunde", "stunden", "std", "ora", "ore", "uur", "godzina", "godziny", "godzin", "saat", "時間", "小时", "小時"]),
    ("d", &["día", "días", "tag", "tage", "tagen", "giorno", "giorni", "dia", "dias", "dag", "dagen", "dzień", "dni", "gün", "日", "天"]),
    ("wk", &["semana", "semanas", "woche", "wochen", "settimana", "settimane", "weken", "tydzień", "tygodnie", "tygodni", "hafta", "週", "週間", "周", "星期"]),
    ("yr", &["año", "años", "jahr", "jahre", "jahren", "anno", "anni", "ano", "anos", "jaar", "jaren", "rok", "lata", "lat", "yıl", "年"]),
    ("ha", &["hectárea", "hectáreas", "hektar", "hektare", "ettaro", "ettari", "hektary", "ヘクタール", "公顷", "公頃"]),
];

/// Temperatures: Celsius, Fahrenheit, Kelvin, in the languages that do not write them as in English.
const TEMP_WORDS: [&[&str]; 3] = [
    &["c", "°c", "celsius", "degc", "degrés", "centígrado", "centígrados", "centigradi", "santigrat", "摂氏", "摄氏", "摄氏度", "攝氏", "攝氏度", "℃"],
    &["f", "°f", "fahrenheit", "degf", "fahrenhayt", "華氏", "华氏", "华氏度", "華氏度", "℉"],
    &["k", "kelvin", "kelvins", "ケルビン", "开尔文"],
];

/// A word as it is compared: lower case, without accents.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' | 'ę' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ı' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ç' | 'ć' => out.push('c'),
            'ñ' | 'ń' => out.push('n'),
            'ł' => out.push('l'),
            'ś' | 'ş' => out.push('s'),
            'ź' | 'ż' => out.push('z'),
            'ğ' => out.push('g'),
            'ß' => out.push_str("ss"),
            '\u{307}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Is `w` one of `words` (compared plain)?
fn is_word(w: &str, words: &[&str]) -> bool {
    let w = plain(w);
    words.iter().any(|x| plain(x) == w)
}

// ───────────────────────── numbers ─────────────────────────

/// A number as people write it: up to 12 significant digits, no trailing zeros, exponent when very large or small.
pub fn format_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-6..1e15).contains(&a) {
        let s = format!("{v:.6e}");
        // 1.500000e3 → 1.5e3
        if let Some((m, e)) = s.split_once('e') {
            let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
            return format!("{m}e{e}");
        }
        return s;
    }
    let digits = (12 - a.log10().floor() as i32 - 1).clamp(0, 12) as usize;
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// An answer as it is shown: a long tail of decimals cut to six, with "≈" in front (what is copied stays whole).
pub fn short(value: &str) -> String {
    let (num, unit) = value.split_once(' ').unwrap_or((value, ""));
    let long = num.split_once(['.', ',']).is_some_and(|(_, d)| d.len() > 6 && !d.contains('e'));
    let Some(v) = num.replace(',', ".").parse::<f64>().ok().filter(|v| long && v.abs() >= 0.001) else { return value.to_string() };
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let s = if num.contains(',') { s.replace('.', ",") } else { s.to_string() };
    if unit.is_empty() { format!("\u{2248} {s}") } else { format!("\u{2248} {s} {unit}") }
}

// ───────────────────────── tokens ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Word(String),
    Op(char),
}

/// The digits and signs of a number as they are typed ("1,500.25") as a number, by the language's own signs: "1,500" is
/// fifteen hundred in English and one and a half in French, "1.500" the other way round. A sign that cannot be what that
/// language makes of it is taken for the other ("3,5" in English, "3.5" in French).
fn number(typed: &str, comma: bool) -> Option<f64> {
    let (decimal, thousands) = if comma { (',', '.') } else { ('.', ',') };
    // groups of three: "12,345,678"
    let grouped = |s: &str, sign: char| {
        let mut parts = s.split(sign);
        parts.next().is_some_and(|p| (1..=3).contains(&p.len()) && p != "0") && parts.all(|p| p.len() == 3)
    };
    let (d, t) = match (typed.matches(decimal).count(), typed.matches(thousands).count()) {
        (0, 0) => return typed.parse().ok(),
        // both: the last one is the decimal sign, whatever the language
        (a, b) if a > 0 && b > 0 => {
            if typed.rfind(decimal) > typed.rfind(thousands) {
                (decimal, thousands)
            } else {
                (thousands, decimal)
            }
        }
        (1, 0) => (decimal, thousands),
        (_, 0) => (thousands, decimal),
        (_, 1) if !grouped(typed, thousands) => (thousands, decimal),
        _ => (decimal, thousands),
    };
    let (whole, rest) = typed.split_once(d).map_or((typed, None), |(w, r)| (w, Some(r)));
    if whole.contains(t) && !grouped(whole, t) || rest.is_some_and(|r| r.contains([d, t])) {
        return None;
    }
    format!("{}.{}", whole.replace(t, ""), rest.unwrap_or("0")).parse().ok()
}

fn lex(s: &str, comma: bool) -> Option<Vec<Tok>> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    // where a number written "0" has just ended
    let mut zero = None;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() || c == '\u{a0}' || c == '\u{202f}' {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let digit = |k: usize| cs.get(k).is_some_and(|n| n.is_ascii_digit());
            let mut t = String::new();
            let mut spaced = false;
            while i < cs.len() {
                let d = cs[i];
                // the space of the thousands: "12 500" (exactly three digits after it)
                let space = matches!(d, ' ' | '\u{a0}' | '\u{202f}') && digit(i + 1) && digit(i + 2) && digit(i + 3) && !digit(i + 4);
                if space && (spaced || (1..=3).contains(&t.len())) && !t.contains(['.', ',']) {
                    spaced = true;
                    i += 1;
                    continue;
                }
                if !d.is_ascii_digit() && !(matches!(d, '.' | ',') && digit(i + 1)) {
                    break;
                }
                t.push(d);
                i += 1;
            }
            let mut v = number(&t, comma)?;
            zero = (t == "0").then_some(i);
            // "1e3", "2.5E-9"
            if i < cs.len() && matches!(cs[i], 'e' | 'E') {
                let sign = matches!(cs.get(i + 1), Some('-' | '+')) as usize;
                if digit(i + 1 + sign) {
                    let from = i + 1;
                    i = from + sign;
                    while digit(i) {
                        i += 1;
                    }
                    let e: String = cs[from..i].iter().collect();
                    v = format!("{v}e{e}").parse().ok()?;
                }
            }
            out.push(Tok::Num(v));
            continue;
        }
        // Turkish suffixes after a number: "150'nin %20'si" is 20% of 150 ("'nin": of, "'si": nothing)
        if matches!(c, '\'' | '’') && matches!(out.last(), Some(Tok::Num(_) | Tok::Op(')'))) && cs.get(i + 1).is_some_and(|n| n.is_alphabetic()) {
            let mut w = String::new();
            i += 1;
            while i < cs.len() && cs[i].is_alphabetic() {
                w.extend(cs[i].to_lowercase());
                i += 1;
            }
            match plain(&w).as_str() {
                "nin" | "in" | "nun" | "un" => out.push(Tok::Word("of".into())),
                "si" | "su" | "i" | "u" => {}
                _ => return None,
            }
            continue;
        }
        // "0x80070005" is the code of an error, to be searched as it is, not 0 times something
        if matches!(c, 'x' | 'X') && zero == Some(i) && cs.get(i + 1).is_some_and(|n| n.is_ascii_hexdigit()) {
            return None;
        }
        // "2 x 3": an x alone between two numbers is a product
        if matches!(c, 'x' | 'X') && matches!(out.last(), Some(Tok::Num(_)) | Some(Tok::Op(')'))) && !cs.get(i + 1).is_some_and(|n| n.is_alphabetic()) {
            out.push(Tok::Op('*'));
            i += 1;
            continue;
        }
        if c.is_alphabetic() || c == 'π' || c == '°' || c == '√' {
            if c == '√' {
                out.push(Tok::Word("sqrt".into()));
                i += 1;
                continue;
            }
            let mut t = String::new();
            // a digit goes on a Latin word ("log2"), not on a Japanese or Chinese one ("150の20%")
            let latin = c.is_ascii_alphabetic();
            while i < cs.len() && ((cs[i].is_alphanumeric() && (latin || !cs[i].is_ascii_digit())) || cs[i] == 'π' || cs[i] == '°') {
                t.extend(cs[i].to_lowercase());
                i += 1;
            }
            out.push(Tok::Word(t));
            continue;
        }
        let op = match c {
            '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' | '!' => c,
            '×' => '*',
            '÷' => '/',
            '−' | '–' => '-',
            '²' => {
                out.push(Tok::Op('^'));
                out.push(Tok::Num(2.0));
                i += 1;
                continue;
            }
            '³' => {
                out.push(Tok::Op('^'));
                out.push(Tok::Num(3.0));
                i += 1;
                continue;
            }
            _ => return None,
        };
        out.push(Tok::Op(op));
        i += 1;
    }
    Some(out)
}

// ───────────────────────── expressions ─────────────────────────

/// How deep parentheses, signs and functions may nest (about a hundred parentheses): a pasted wall of "((((" must not
/// overflow the stack.
const MAX_DEPTH: usize = 200;

struct Parser<'a> {
    toks: &'a [Tok],
    at: usize,
    depth: usize,
    /// What `primary` read from each place already: "80 + 15%" reads a term twice, and without this "1+(1+(1+(…"
    /// would take twice as long for each "+".
    memo: std::collections::HashMap<usize, Option<(usize, f64)>>,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [Tok]) -> Self {
        Parser { toks, at: 0, depth: 0, memo: Default::default() }
    }

    /// Runs `f` one level deeper; None past `MAX_DEPTH`.
    fn deeper(&mut self, f: fn(&mut Self) -> Option<f64>) -> Option<f64> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let v = f(self);
        self.depth -= 1;
        v
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn eat_op(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn eat_word(&mut self, words: &[&str]) -> bool {
        if let Some(Tok::Word(w)) = self.peek()
            && words.contains(&w.as_str())
        {
            self.at += 1;
            return true;
        }
        false
    }

    /// Is a percentage next, with nothing after it but the end, a closing parenthesis or + −?
    fn percent_term(&mut self) -> Option<Option<f64>> {
        let save = self.at;
        // the percent sign before the number, in Turkish: "80 + %15"
        if self.eat_op('%') {
            if let Some(v) = self.primary()
                && matches!(self.peek(), None | Some(Tok::Op(')' | '+' | '-')))
            {
                return Some(Some(v));
            }
            self.at = save;
            return Some(None);
        }
        let Some(v) = self.primary() else {
            self.at = save;
            return Some(None);
        };
        if self.eat_op('%') && matches!(self.peek(), None | Some(Tok::Op(')' | '+' | '-'))) {
            return Some(Some(v));
        }
        self.at = save;
        Some(None)
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            let sign = if self.eat_op('+') {
                1.0
            } else if self.eat_op('-') {
                -1.0
            } else {
                return Some(v);
            };
            // "80 + 15%": 15 % of 80
            if let Some(p) = self.percent_term()? {
                v += sign * v * p / 100.0;
                continue;
            }
            v += sign * self.term()?;
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat_op('*') {
                v *= self.unary()?;
            } else if self.eat_op('/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return None;
                }
                v /= d;
            } else if self.eat_word(&["mod"]) {
                let d = self.unary()?;
                if d == 0.0 {
                    return None;
                }
                v = v.rem_euclid(d);
            } else if matches!(self.peek(), Some(Tok::Word(w)) if is_word(w, OF)) {
                // "20% of 150": the percentage already made 20 into 0.2
                self.at += 1;
                v *= self.unary()?;
            } else if matches!(self.peek(), Some(Tok::Op('(')) | Some(Tok::Word(_))) && !matches!(self.peek(), Some(Tok::Word(w)) if w == "mod") {
                // implicit product: 2(3+4), 2pi
                v *= self.unary()?;
            } else {
                return Some(v);
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        self.deeper(Self::unary_here)
    }

    fn unary_here(&mut self) -> Option<f64> {
        if self.eat_op('-') {
            return Some(-self.unary()?);
        }
        if self.eat_op('+') {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.postfix()?;
        if self.eat_op('^') {
            let e = self.unary()?;
            return Some(base.powf(e));
        }
        Some(base)
    }

    fn postfix(&mut self) -> Option<f64> {
        let mut v = self.primary()?;
        loop {
            if self.peek() == Some(&Tok::Op('%')) {
                // "50 % 3" is not a modulo here: % is always a percentage
                self.at += 1;
                v /= 100.0;
            } else if self.eat_op('!') {
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                    return None;
                }
                v = (1..=v as u64).map(|k| k as f64).product();
            } else {
                return Some(v);
            }
        }
    }

    fn primary(&mut self) -> Option<f64> {
        let start = self.at;
        if let Some(read) = self.memo.get(&start).copied() {
            let (end, v) = read?;
            self.at = end;
            return Some(v);
        }
        let v = self.deeper(Self::primary_here);
        self.memo.insert(start, v.map(|v| (self.at, v)));
        v
    }

    fn primary_here(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Tok::Num(n) => {
                self.at += 1;
                Some(n)
            }
            // "%20" is 20% in Turkish
            Tok::Op('%') if matches!(self.toks.get(self.at + 1), Some(Tok::Num(_) | Tok::Op('('))) => {
                self.at += 1;
                Some(self.primary()? / 100.0)
            }
            Tok::Op('(') => {
                self.at += 1;
                let v = self.expr()?;
                // a missing closing parenthesis at the end is forgiven
                if !self.eat_op(')') && self.peek().is_some() {
                    return None;
                }
                Some(v)
            }
            Tok::Word(w) => {
                self.at += 1;
                match w.as_str() {
                    "pi" | "π" => return Some(std::f64::consts::PI),
                    "e" => return Some(std::f64::consts::E),
                    "tau" => return Some(std::f64::consts::TAU),
                    _ => {}
                }
                let f: fn(f64) -> f64 = match w.as_str() {
                    w if is_word(w, SQRT) => f64::sqrt,
                    "cbrt" => f64::cbrt,
                    "abs" => f64::abs,
                    w if is_word(w, ROUND) => f64::round,
                    "floor" => f64::floor,
                    "ceil" => f64::ceil,
                    "ln" => f64::ln,
                    "log" => f64::log10,
                    "log2" => f64::log2,
                    "exp" => f64::exp,
                    "sin" => f64::sin,
                    "cos" => f64::cos,
                    "tan" => f64::tan,
                    "asin" => f64::asin,
                    "acos" => f64::acos,
                    "atan" => f64::atan,
                    _ => return None,
                };
                let arg = if self.peek() == Some(&Tok::Op('(')) { self.primary()? } else { self.power()? };
                let v = f(arg);
                v.is_finite().then_some(v)
            }
            _ => None,
        }
    }
}

// ───────────────────────── units ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dim {
    Length,
    Mass,
    Volume,
    Temp,
    Data,
    Time,
    Speed,
    Area,
}

/// The gallon of the United States in litres: its spoons and ounces are exact parts of it.
const GALLON: f64 = 3.785_411_784;

/// (names, dimension, size in the base unit). Temperatures are handled apart.
const UNITS: &[(&[&str], Dim, f64)] = &[
    (&["mm", "millimeter", "millimeters", "millimetre", "millimetres", "millimètre", "millimètres"], Dim::Length, 0.001),
    (&["cm", "centimeter", "centimeters", "centimetre", "centimetres", "centimètre", "centimètres"], Dim::Length, 0.01),
    (&["m", "meter", "meters", "metre", "metres", "mètre", "mètres"], Dim::Length, 1.0),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres", "kilomètre", "kilomètres"], Dim::Length, 1000.0),
    (&["in", "inch", "inches", "pouce", "pouces", "\""], Dim::Length, 0.0254),
    (&["ft", "foot", "feet", "pied", "pieds", "'"], Dim::Length, 0.3048),
    (&["yd", "yard", "yards"], Dim::Length, 0.9144),
    (&["mi", "mile", "miles"], Dim::Length, 1609.344),
    (&["nmi", "nautical mile", "nautical miles"], Dim::Length, 1852.0),
    (&["mg", "milligram", "milligrams", "milligramme", "milligrammes"], Dim::Mass, 0.001),
    (&["g", "gram", "grams", "gramme", "grammes"], Dim::Mass, 1.0),
    (&["kg", "kilo", "kilos", "kilogram", "kilograms", "kilogramme", "kilogrammes"], Dim::Mass, 1000.0),
    (&["t", "tonne", "tonnes", "ton", "tons"], Dim::Mass, 1_000_000.0),
    (&["oz", "ounce", "ounces", "once", "onces"], Dim::Mass, 28.349_523_125),
    (&["lb", "lbs", "pound", "pounds", "livre", "livres"], Dim::Mass, 453.592_37),
    (&["st", "stone", "stones"], Dim::Mass, 6_350.293_18),
    (&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Dim::Volume, 0.001),
    (&["cl", "centiliter", "centiliters", "centilitre", "centilitres"], Dim::Volume, 0.01),
    (&["dl", "deciliter", "deciliters", "décilitre", "décilitres"], Dim::Volume, 0.1),
    (&["l", "liter", "liters", "litre", "litres"], Dim::Volume, 1.0),
    (&["m3", "m³", "cubic meter", "cubic meters"], Dim::Volume, 1000.0),
    (&["gal", "gallon", "gallons"], Dim::Volume, GALLON),
    (&["qt", "quart", "quarts"], Dim::Volume, 0.946_352_946),
    (&["pt", "pint", "pints", "pinte", "pintes"], Dim::Volume, 0.473_176_473),
    (&["cup", "cups", "tasse", "tasses"], Dim::Volume, 0.24),
    (&["floz", "fl oz", "fluid ounce", "fluid ounces"], Dim::Volume, GALLON / 128.0),
    (&["tbsp", "tablespoon", "tablespoons"], Dim::Volume, GALLON / 256.0),
    (&["tsp", "teaspoon", "teaspoons"], Dim::Volume, GALLON / 768.0),
    (&["b", "byte", "bytes", "octet", "octets", "o"], Dim::Data, 1.0),
    (&["kb", "kilobyte", "kilobytes", "ko"], Dim::Data, 1e3),
    (&["mb", "megabyte", "megabytes", "mo"], Dim::Data, 1e6),
    (&["gb", "gigabyte", "gigabytes", "go"], Dim::Data, 1e9),
    (&["tb", "terabyte", "terabytes", "to"], Dim::Data, 1e12),
    (&["kib", "kio"], Dim::Data, 1024.0),
    (&["mib", "mio"], Dim::Data, 1_048_576.0),
    (&["gib", "gio"], Dim::Data, 1_073_741_824.0),
    (&["tib", "tio"], Dim::Data, 1_099_511_627_776.0),
    (&["ms", "millisecond", "milliseconds", "milliseconde", "millisecondes"], Dim::Time, 0.001),
    (&["s", "sec", "second", "seconds", "seconde", "secondes"], Dim::Time, 1.0),
    (&["min", "mins", "minute", "minutes"], Dim::Time, 60.0),
    (&["h", "hr", "hrs", "hour", "hours", "heure", "heures"], Dim::Time, 3600.0),
    (&["d", "day", "days", "jour", "jours", "j"], Dim::Time, 86_400.0),
    (&["wk", "week", "weeks", "semaine", "semaines"], Dim::Time, 604_800.0),
    (&["yr", "year", "years", "an", "ans", "année", "années"], Dim::Time, 31_557_600.0),
    (&["m/s", "mps"], Dim::Speed, 1.0),
    (&["km/h", "kmh", "kph"], Dim::Speed, 1.0 / 3.6),
    (&["mph", "mi/h"], Dim::Speed, 0.447_04),
    (&["kn", "knot", "knots", "noeud", "noeuds", "nœud", "nœuds"], Dim::Speed, 1852.0 / 3600.0),
    (&["cm2", "cm²"], Dim::Area, 0.0001),
    (&["m2", "m²", "square meter", "square meters"], Dim::Area, 1.0),
    (&["km2", "km²"], Dim::Area, 1e6),
    (&["ha", "hectare", "hectares"], Dim::Area, 10_000.0),
    (&["acre", "acres"], Dim::Area, 4_046.856_422_4),
    (&["ft2", "ft²", "sqft", "sq ft"], Dim::Area, 0.092_903_04),
];

/// The unit of a name; for temperatures, the base is the Kelvin and `Temp` units are recognized apart.
fn unit(name: &str) -> Option<(Dim, f64, &'static str)> {
    let mut n = name.trim();
    // "…は何分", "…是多少英里", "…をマイルに", "in mi?"
    for w in BEFORE_UNIT {
        n = n.strip_prefix(w).unwrap_or(n).trim_start();
    }
    for w in AFTER_UNIT {
        n = n.strip_suffix(w).unwrap_or(n).trim_end();
    }
    let n = plain(n.trim_end_matches('.'));
    if n.is_empty() {
        return None;
    }
    if let Some(i) = TEMP_WORDS.iter().position(|names| names.iter().any(|x| plain(x) == n)) {
        return Some((Dim::Temp, i as f64, ["°C", "°F", "K"][i]));
    }
    let names_of = |first: &str| UNITS.iter().find(|(names, _, _)| names[0] == first);
    UNITS
        .iter()
        .find(|(names, _, _)| names.iter().any(|x| plain(x) == n))
        .or_else(|| UNIT_WORDS.iter().find(|(_, words)| words.iter().any(|x| plain(x) == n)).and_then(|(first, _)| names_of(first)))
        .map(|(names, d, f)| (*d, *f, names[0]))
}

fn to_kelvin(v: f64, which: f64) -> f64 {
    match which as u8 {
        0 => v + 273.15,
        1 => (v - 32.0) * 5.0 / 9.0 + 273.15,
        _ => v,
    }
}

fn from_kelvin(k: f64, which: f64) -> f64 {
    match which as u8 {
        0 => k - 273.15,
        1 => (k - 273.15) * 9.0 / 5.0 + 32.0,
        _ => k,
    }
}

/// "5 km in mi", "70f to c", "3 ft 2 in cm" (not the last), "100 kmh en mph".
fn convert(s: &str, comma: bool) -> Option<Answer> {
    let low = s.to_lowercase();
    INTO.iter().chain(INTO_CJK).find_map(|sep| low.rsplit_once(sep).and_then(|(l, r)| convert_parts(l, r, comma)))
}

/// Short name of a unit as it is shown ("MB", "KiB", "km").
fn pretty(name: &'static str, dim: Dim) -> String {
    if dim != Dim::Data {
        return name.to_string();
    }
    match name {
        "b" => "B".into(),
        n if n.ends_with("ib") => format!("{}iB", n[..1].to_uppercase()),
        n => n.to_uppercase(),
    }
}

/// Where the number of "100 m2" ends and its unit begins. The number ends with a digit, a parenthesis or a percent sign;
/// so do the names of a few units ("m2", "ft2", "m3"), looked for first, the longest first ("km2" is not "k" and "m2").
fn unit_at(left: &str) -> Option<usize> {
    let ends = |s: &str| s.ends_with(|c: char| c.is_ascii_digit() || matches!(c, ')' | '%'));
    let names = UNITS.iter().flat_map(|u| u.0).filter(|n| n.ends_with(|c: char| c.is_ascii_digit()));
    let named = names.filter_map(|n| left.strip_suffix(n)).filter(|number| ends(number.trim_end())).map(str::len).min();
    named.or_else(|| left.char_indices().rev().find(|(_, c)| c.is_ascii_digit() || matches!(c, ')' | '%')).map(|(i, c)| i + c.len_utf8()))
}

fn convert_parts(left: &str, right: &str, comma: bool) -> Option<Answer> {
    let (to_dim, to_f, to_name) = unit(right)?;
    // the number (an expression, even) is followed by its unit
    let left = left.trim();
    let (num, from) = left.split_at(unit_at(left)?);
    let (from_dim, from_f, from_name) = unit(from)?;
    if from_dim != to_dim {
        return None;
    }
    let v = {
        let toks = lex(num, comma)?;
        let mut p = Parser::new(&toks);
        let v = p.expr()?;
        (p.at == toks.len()).then_some(v)?
    };
    let out = if from_dim == Dim::Temp { from_kelvin(to_kelvin(v, from_f), to_f) } else { v * from_f / to_f };
    if !out.is_finite() {
        return None;
    }
    let value = format!("{} {}", format_num(out), pretty(to_name, to_dim));
    let from = if comma { format_num(v).replace('.', ",") } else { format_num(v) };
    Some(Answer { value, detail: format!("{from} {} =", pretty(from_name, from_dim)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> String {
        eval(s, false).map(|a| a.value).unwrap_or_else(|| "none".into())
    }

    /// The same in a language with a decimal comma.
    fn c(s: &str) -> String {
        eval(s, true).map(|a| a.value).unwrap_or_else(|| "none".into())
    }

    /// "1,500" is fifteen hundred in English; the answer is written as the language writes numbers.
    #[test]
    fn numbers_as_each_language_writes_them() {
        for (typed, en, fr) in [
            ("1,500 * 2", "3000", "3"),
            ("1.500 * 2", "3", "3000"),
            ("1,234,567 + 0", "1234567", "1234567"),
            ("1,500.25 * 2", "3000.5", "3000,5"),
            ("1.500,25 * 2", "3000.5", "3000,5"),
            ("3,5 * 2", "7", "7"),
            ("7 / 2", "3.5", "3,5"),
            ("0,125 * 2", "0.25", "0,25"),
            ("0.125 * 2", "0.25", "0,25"),
            ("12 500 * 2", "25000", "25000"),
            ("1\u{202f}234\u{202f}567,5 * 2", "2469135", "2469135"),
            ("1,609.344 m in km", "1.609344 km", "1,609344 km"),
            ("2.5e-9 * 1", "2.5e-9", "2,5e-9"),
            ("2024 100 + 1", "none", "none"),
            // not numbers
            ("1,2,3 + 1", "none", "none"),
            ("1.2.3 + 1", "none", "none"),
            ("1,50,000 + 1", "none", "none"),
        ] {
            assert_eq!((v(typed).as_str(), c(typed).as_str()), (en, fr), "{typed}");
        }
        assert_eq!(eval("5,5 km in m", true).unwrap().detail, "5,5 km =");
        assert_eq!(short("3,10685596119 mi"), "\u{2248} 3,106856 mi");
    }

    #[test]
    fn arithmetic() {
        assert_eq!(v("1+2*3"), "7");
        assert_eq!(v("(1+2)*3"), "9");
        assert_eq!(v("2^10"), "1024");
        assert_eq!(v("2^3^2"), "512");
        assert_eq!(v("-3^2"), "-9");
        assert_eq!(v("10/4"), "2.5");
        assert_eq!(v("7 mod 3"), "1");
        assert_eq!(v("5!"), "120");
        assert_eq!(v("3,5 * 2"), "7");
        assert_eq!(v("2(3+4)"), "14");
        assert_eq!(v("12 × 3 ÷ 4"), "9");
        assert_eq!(v("6 x 7"), "42");
        assert_eq!(v("0.1+0.2"), "0.3");
        assert_eq!(v("1e3 + 1"), "1001");
        assert_eq!(v("(2+3"), "5");
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(v("sqrt(16)"), "4");
        assert_eq!(v("√9"), "3");
        assert_eq!(v("2pi"), "6.28318530718");
        assert_eq!(v("=pi"), "3.14159265359");
        assert_eq!(v("log(1000)"), "3");
        assert_eq!(v("abs(-4)+1"), "5");
    }

    #[test]
    fn percentages() {
        assert_eq!(v("20% of 150"), "30");
        assert_eq!(v("20% de 150"), "30");
        assert_eq!(v("80 + 15%"), "92");
        assert_eq!(v("200 - 10%"), "180");
        assert_eq!(v("50 * 10%"), "5");
        assert_eq!(v("(100 + 20%) * 2"), "240");
    }

    #[test]
    fn not_calculations() {
        assert_eq!(v("chrome"), "none");
        assert_eq!(v("42"), "none");
        assert_eq!(v("pi"), "none");
        assert_eq!(v("1/0"), "none");
        assert_eq!(v("notes 2024"), "none");
        assert_eq!(v("3 +"), "none");
        assert_eq!(v(""), "none");
        assert_eq!(v("photo.jpg"), "none");
    }

    /// Dates and telephone numbers are typed to find something; sums that look a little like them are still sums.
    #[test]
    fn dates_are_not_calculations() {
        for q in ["2026-12-28", "28/12/2026", "12/28/2026", "2026/1/5", "06-12-34-56-78", "05/07", "1-800-555-1234", "800-555-1234"] {
            assert_eq!(v(q), "none", "{q}");
        }
        assert_eq!((v("=2026-12-28").as_str(), v("2026 - 12 - 28").as_str()), ("1986", "1986"));
        for (q, a) in
            [("100-20-30", "50"), ("2026-40-1", "1985"), ("24/7", "3.42857142857"), ("1000-1", "999"), ("10/2/5", "1"), ("0-5", "-5"), ("3000-10-20", "2970")]
        {
            assert_eq!(v(q), a, "{q}");
        }
    }

    #[test]
    fn units() {
        assert_eq!(v("5 km in mi"), "3.10685596119 mi");
        assert_eq!(v("1 mile to km"), "1.609344 km");
        assert_eq!(v("100 c to f"), "212 °F");
        assert_eq!(v("70f in c"), "21.1111111111 °C");
        assert_eq!(v("0 k en c"), "-273.15 °C");
        assert_eq!(v("1.5 GB in MB"), "1500 MB");
        assert_eq!(v("2048 kib en mib"), "2 MiB");
        assert_eq!(v("5 in to cm"), "12.7 cm");
        assert_eq!(v("1 gib to mb"), "1073.741824 MB");
        assert_eq!(v("2 h in min"), "120 min");
        assert_eq!(v("10 kg to lb"), "22.0462262185 lb");
        assert_eq!(v("100 kmh in mph"), "62.1371192237 mph");
        assert_eq!(v("2*3 m in cm"), "600 cm");
        assert_eq!(v("5 km in kg"), "none");
        assert_eq!(v("3 litres en ml"), "3000 ml");
    }

    /// Units whose name ends in a digit.
    #[test]
    fn squares_and_cubes() {
        assert_eq!(v("100 m2 in ft2"), "1076.39104167 ft2");
        assert_eq!(v("100m² in ft2"), "1076.39104167 ft2");
        assert_eq!(v("2 m3 in l"), "2000 l");
        assert_eq!(v("50 km2 en ha"), "5000 ha");
        assert_eq!(v("50km2 en ha"), "5000 ha");
        assert_eq!(v("5cm2 in m2"), "0.0005 m2");
        assert_eq!(v("(2+3) m2 in cm2"), "50000 cm2");
        assert_eq!(v("2*3 m2 in cm2"), "60000 cm2");
        assert_eq!(v("1 ha in m2"), "10000 m2");
        assert_eq!(c("2,5 m2 en cm2"), "25000 cm2");
        assert_eq!(v("３ m2 in cm2"), "30000 cm2");
        assert_eq!(v("2 m2 in l"), "none");
        assert_eq!(v("2 dm2 in m2"), "none");
        assert_eq!(v("m2 in cm2"), "none");
    }

    /// Units that are an exact part of another give a round answer.
    #[test]
    fn exact_units() {
        assert_eq!(v("100 kn in km/h"), "185.2 km/h");
        assert_eq!(v("20 noeuds en km/h"), "37.04 km/h");
        assert_eq!(v("1 kn in km/h"), "1.852 km/h");
        assert_eq!(v("1 gal in floz"), "128 floz");
        assert_eq!(v("1 qt in floz"), "32 floz");
        assert_eq!(v("1 pt in floz"), "16 floz");
        assert_eq!(v("1 tbsp in tsp"), "3 tsp");
    }

    /// The code of an error is not a product; the products written with an x still are.
    #[test]
    fn codes_are_not_products() {
        for q in ["0x80070005", "0X80004005", "0x8007000e", "0x5", "0xC000007B", "0x800F0922", "error 0x80070643"] {
            assert_eq!(v(q), "none", "{q}");
        }
        for (q, a) in [("6 x 7", "42"), ("6x7", "42"), ("0 x 5", "0"), ("10x5", "50"), ("(1+2)x3", "9"), ("%20 x 150", "30"), ("６x７", "42"), ("0.5x4", "2")]
        {
            assert_eq!(v(q), a, "{q}");
        }
    }

    // Every language of the suite: the percentage's "of", a conversion with the unit names and the word between them,
    // a function name. The answers are the same whatever the interface's language.

    #[test]
    fn lang_en() {
        assert_eq!(v("20% of 150"), "30");
        assert_eq!(v("5 kilometers to miles"), "3.10685596119 mi");
        assert_eq!(v("3 hours into minutes"), "180 min");
        assert_eq!(v("5 km in mi?"), "3.10685596119 mi");
        assert_eq!(v("round(2.6)"), "3");
    }

    #[test]
    fn lang_fr() {
        assert_eq!(v("20 % des 150"), "30");
        assert_eq!(v("2 heures en minutes"), "120 min");
        assert_eq!(v("10 kilos en livres"), "22.0462262185 lb");
        assert_eq!(v("racine(16)"), "4");
        assert_eq!(v("arrondi(2,6)"), "3");
    }

    #[test]
    fn lang_es() {
        assert_eq!(v("20% de 150"), "30");
        assert_eq!(v("5 kilómetros en millas"), "3.10685596119 mi");
        assert_eq!(v("2 horas a minutos"), "120 min");
        assert_eq!(v("10 kilogramos a libras"), "22.0462262185 lb");
        assert_eq!(v("3 litros en mililitros"), "3000 ml");
        assert_eq!(v("raíz(16)"), "4");
        assert_eq!(v("raiz(16)"), "4");
        assert_eq!(v("redondear(2,6)"), "3");
    }

    #[test]
    fn lang_de() {
        assert_eq!(v("20% von 150"), "30");
        assert_eq!(v("5 Kilometer in Meilen"), "3.10685596119 mi");
        assert_eq!(v("2 Stunden in Minuten"), "120 min");
        assert_eq!(v("10 Kilogramm nach Pfund"), "22.0462262185 lb");
        assert_eq!(v("5 Zoll in Zentimeter"), "12.7 cm");
        assert_eq!(v("Wurzel(16)"), "4");
        assert_eq!(v("runden(2,6)"), "3");
    }

    #[test]
    fn lang_it() {
        assert_eq!(v("20% di 150"), "30");
        assert_eq!(v("5 chilometri in miglia"), "3.10685596119 mi");
        assert_eq!(v("2 ore in minuti"), "120 min");
        assert_eq!(v("3 litri a millilitri"), "3000 ml");
        assert_eq!(v("radice(16)"), "4");
        assert_eq!(v("arrotonda(2,6)"), "3");
    }

    #[test]
    fn lang_pt() {
        assert_eq!(v("20% de 150"), "30");
        assert_eq!(v("5 quilômetros em milhas"), "3.10685596119 mi");
        assert_eq!(v("2 horas para minutos"), "120 min");
        assert_eq!(v("10 quilogramas em libras"), "22.0462262185 lb");
        assert_eq!(v("raiz(16)"), "4");
        assert_eq!(v("arredondar(2,6)"), "3");
    }

    #[test]
    fn lang_nl() {
        assert_eq!(v("20% van 150"), "30");
        assert_eq!(v("5 kilometer naar mijl"), "3.10685596119 mi");
        assert_eq!(v("2 uur in minuten"), "120 min");
        assert_eq!(v("5 duim in centimeter"), "12.7 cm");
        assert_eq!(v("wortel(16)"), "4");
        assert_eq!(v("afronden(2,6)"), "3");
    }

    #[test]
    fn lang_pl() {
        assert_eq!(v("20% z 150"), "30");
        assert_eq!(v("5 kilometrów na mile"), "3.10685596119 mi");
        assert_eq!(v("2 godziny na minuty"), "120 min");
        assert_eq!(v("3 litry na mililitry"), "3000 ml");
        assert_eq!(v("pierwiastek(16)"), "4");
        assert_eq!(v("zaokrąglij(2,6)"), "3");
    }

    #[test]
    fn lang_tr() {
        assert_eq!(v("150'nin %20'si"), "30");
        assert_eq!(v("%20 x 150"), "30");
        assert_eq!(v("80 + %15"), "92");
        assert_eq!(v("5 km kaç mil"), "3.10685596119 mi");
        assert_eq!(v("2 saat kaç dakika"), "120 min");
        assert_eq!(v("100 santigrat kaç fahrenhayt"), "212 °F");
        assert_eq!(v("karekök(16)"), "4");
        assert_eq!(v("yuvarla(2,6)"), "3");
    }

    #[test]
    fn lang_ja() {
        assert_eq!(v("150の20%"), "30");
        assert_eq!(v("１０＋５"), "15");
        assert_eq!(v("5キロメートルをマイルに"), "3.10685596119 mi");
        assert_eq!(v("2時間は何分"), "120 min");
        assert_eq!(v("10キログラムをポンド"), "22.0462262185 lb");
        assert_eq!(v("平方根(16)"), "4");
        assert_eq!(v("四捨五入(2.6)"), "3");
    }

    #[test]
    fn lang_zh() {
        assert_eq!(v("150的20%"), "30");
        assert_eq!(v("5公里是多少英里"), "3.10685596119 mi");
        assert_eq!(v("2小时等于多少分钟"), "120 min");
        assert_eq!(v("10公斤换算成磅"), "22.0462262185 lb");
        assert_eq!(v("100摄氏度转华氏度"), "212 °F");
        assert_eq!(v("平方根(16)"), "4");
        assert_eq!(v("四舍五入(2.6)"), "3");
    }

    #[test]
    fn other_languages_do_not_make_noise() {
        // the new words do not turn names and plain words into calculations
        assert_eq!(v("7 zip"), "none");
        assert_eq!(v("2 a 3"), "none");
        assert_eq!(v("5 km na"), "none");
        assert_eq!(v("photo de 2024"), "none");
        assert_eq!(v("の"), "none");
        assert_eq!(v("5'in"), "none");
    }

    #[test]
    fn a_long_paste_does_not_crash() {
        // each parenthesis or sign is one level of the parser: a pasted wall of them must not overflow the stack
        assert_eq!(v(&"(".repeat(200_000)), "none");
        assert_eq!(v(&format!("{}1", "-".repeat(200_000))), "none");
        // ordinary nesting still works
        assert_eq!(v(&format!("{}2{}*3", "(".repeat(40), ")".repeat(40))), "6");
        assert_eq!(v(&format!("{}2", "-".repeat(40))), "2");
    }

    #[test]
    fn nested_sums_take_no_time() {
        // "1+(1+(1+(…": each "+" first tries "a percentage follows" and then reads the same group again
        let n = 24;
        let s = format!("{}1{}", "1+(".repeat(n), ")".repeat(n));
        let t = std::time::Instant::now();
        assert_eq!(v(&s), (n + 1).to_string());
        assert!(t.elapsed() < std::time::Duration::from_millis(500), "{:?}", t.elapsed());
    }

    #[test]
    fn shown_short() {
        assert_eq!(short("3.10685596119 mi"), "\u{2248} 3.106856 mi");
        assert_eq!(short("0.333333333333"), "\u{2248} 0.333333");
        // nothing lost: shown as it is
        for v in ["36", "1.609344 km", "212 °F", "2.5e-9", "0.000012345678", "1234567"] {
            assert_eq!(short(v), v);
        }
    }

    #[test]
    fn number_format() {
        assert_eq!(format_num(1.0 / 3.0), "0.333333333333");
        assert_eq!(format_num(1e20), "1e20");
        assert_eq!(format_num(-0.0), "0");
        assert_eq!(format_num(1234567.0), "1234567");
        assert_eq!(format_num(2.5e-9), "2.5e-9");
    }
}
