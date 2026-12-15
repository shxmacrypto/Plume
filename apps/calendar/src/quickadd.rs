//! The quick-add box: "Lunch with Max tomorrow 12:30", "Dentiste jeudi 14h-15h", "Zahnarzt am Freitag um 15 Uhr",
//! "Reunión el próximo lunes de 10 a 11:30", "明日12:30に田中さんとランチ". Simple rules; the words of the eleven
//! languages of Plume are understood whatever the interface language: day words (today, tomorrow, the day after,
//! tonight, weekdays, "next"), dates (14/11, 2026-11-14, 14 novembre, Nov 14, 20 de noviembre, 20 listopada,
//! 11月20日), times (12:30, 14h, 9am, noon, 15 Uhr, 15:00'te, 下午3点), ranges (14h-16h, from 2pm to 4pm, von 10
//! bis 12), lengths (for 2 hours, pendant 1h30, durante 2 horas), "all day", "in 2 weeks" and "@ place". The rest is
//! the title. Short words that are ordinary words of another language ("mon" is French for "my", the Portuguese
//! "segunda" is Spanish for "second", the Dutch "van" is English) count only in their own interface language.
//! Japanese and Chinese, written without spaces, are first cut around their dates and times.

use crate::date::{Date, days_in_month};
use plume_ui::lang::Lang;

#[derive(Clone, Debug, PartialEq)]
pub struct Quick {
    pub title: String,
    pub date: Date,
    /// Seconds after midnight; None = all-day.
    pub start: Option<u32>,
    /// End time (seconds after midnight of `date`, may pass 24 h), when given.
    pub end: Option<u32>,
    pub location: String,
}

/// The months in every language, with and without accents (lower case): before or after the day.
const MONTHS: [&[&str]; 12] = [
    &["january", "jan", "janvier", "janv", "enero", "januar", "jänner", "gennaio", "janeiro", "januari", "styczeń", "styczen", "ocak"],
    &[
        "february",
        "feb",
        "février",
        "fevrier",
        "févr",
        "fevr",
        "fév",
        "fev",
        "febrero",
        "februar",
        "febbraio",
        "fevereiro",
        "februari",
        "luty",
        "şubat",
        "subat",
    ],
    &["march", "mar", "mars", "marzo", "märz", "maerz", "março", "maart", "marzec", "mart"],
    &["april", "apr", "avril", "avr", "abril", "aprile", "kwiecień", "kwiecien", "nisan"],
    &["may", "mai", "mayo", "maggio", "maio", "mei", "maj", "mayıs", "mayis"],
    &["june", "jun", "juin", "junio", "juni", "giugno", "junho", "czerwiec", "haziran"],
    &["july", "jul", "juillet", "juil", "julio", "juli", "luglio", "julho", "lipiec", "temmuz"],
    &["august", "aug", "août", "aout", "agosto", "augustus", "sierpień", "sierpien", "ağustos", "agustos"],
    &["september", "sep", "sept", "septembre", "septiembre", "setiembre", "settembre", "setembro", "wrzesień", "wrzesien", "eylül", "eylul"],
    &["october", "oct", "octobre", "octubre", "oktober", "ottobre", "outubro", "październik", "pazdziernik", "ekim"],
    &["november", "nov", "novembre", "noviembre", "novembro", "listopad", "kasım", "kasim"],
    &["december", "dec", "décembre", "decembre", "déc", "diciembre", "dezember", "dicembre", "dezembro", "grudzień", "grudzien", "aralık", "aralik"],
];

/// English writes the month before the day ("Nov 20", "November 20th"): only its names (and those of the interface's
/// own language) may come first ("Urodziny Mai 3 maja" is a birthday for Maja on 3 May, not on "Mai 3").
const MONTHS_EN: [&[&str]; 12] = [
    &["january", "jan"],
    &["february", "feb"],
    &["march", "mar"],
    &["april", "apr"],
    &["may"],
    &["june", "jun"],
    &["july", "jul"],
    &["august", "aug"],
    &["september", "sep", "sept"],
    &["october", "oct"],
    &["november", "nov"],
    &["december", "dec"],
];

/// Polish names a month differently after a day ("20 listopada"): those forms only there.
const MONTHS_AFTER_DAY: [&[&str]; 12] = [
    &["stycznia"],
    &["lutego"],
    &["marca"],
    &["kwietnia"],
    &["maja"],
    &["czerwca"],
    &["lipca"],
    &["sierpnia"],
    &["września", "wrzesnia"],
    &["października", "pazdziernika"],
    &["listopada"],
    &["grudnia"],
];

/// The weekdays in every language (0 = Monday), with the forms a sentence needs ("w środę") and without accents.
const WEEKDAYS: [&[&str]; 7] = [
    &["monday", "lundi", "lunes", "montag", "lunedì", "lunedi", "segunda-feira", "maandag", "poniedziałek", "poniedzialek", "pazartesi", "月曜日", "星期一"],
    &["tuesday", "tues", "mardi", "martes", "dienstag", "martedì", "martedi", "terça-feira", "terca-feira", "dinsdag", "wtorek", "salı", "火曜日", "星期二"],
    &[
        "wednesday",
        "wed",
        "mercredi",
        "miércoles",
        "miercoles",
        "mittwoch",
        "mercoledì",
        "mercoledi",
        "quarta-feira",
        "woensdag",
        "środa",
        "sroda",
        "środę",
        "srode",
        "çarşamba",
        "carsamba",
        "水曜日",
        "星期三",
    ],
    &[
        "thursday",
        "thu",
        "thurs",
        "jeudi",
        "jueves",
        "donnerstag",
        "giovedì",
        "giovedi",
        "quinta-feira",
        "donderdag",
        "czwartek",
        "perşembe",
        "persembe",
        "木曜日",
        "星期四",
    ],
    &["friday", "fri", "vendredi", "viernes", "freitag", "venerdì", "venerdi", "sexta-feira", "vrijdag", "piątek", "piatek", "cuma", "金曜日", "星期五"],
    &[
        "saturday",
        "sat",
        "samedi",
        "sábado",
        "sabado",
        "samstag",
        "sonnabend",
        "sabato",
        "zaterdag",
        "sobota",
        "sobotę",
        "sobote",
        "cumartesi",
        "土曜日",
        "星期六",
    ],
    &["sunday", "dimanche", "domingo", "sonntag", "domenica", "zondag", "niedziela", "niedzielę", "niedziele", "pazar", "日曜日", "星期日"],
];

/// Short weekday names that are ordinary words of another language ("mon" is French, "tue" Italian, "segunda"
/// Spanish, "sali" Italian): understood only when the interface speaks their language.
const WEEKDAYS_OWN: &[(Lang, [&[&str]; 7])] = &[
    (Lang::En, [&["mon"], &["tue"], &[], &[], &[], &[], &[]]),
    (Lang::Pt, [&["segunda"], &["terça", "terca"], &["quarta"], &["quinta"], &["sexta"], &[], &[]]),
    (Lang::Tr, [&[], &["sali"], &[], &[], &[], &[], &[]]),
];

/// Before a weekday: the next one, never today ("next friday", "próximo lunes", "nächsten Montag", "przyszły piątek").
const NEXT_BEFORE: &[&str] = &[
    "next",
    "próximo",
    "proximo",
    "próxima",
    "proxima",
    "nächsten",
    "nächster",
    "nächste",
    "naechsten",
    "naechster",
    "naechste",
    "kommenden",
    "kommender",
    "kommende",
    "prossimo",
    "prossima",
    "volgende",
    "komende",
    "aanstaande",
    "przyszły",
    "przyszly",
    "przyszłą",
    "przyszla",
    "przyszłym",
    "następny",
    "nastepny",
    "następną",
    "nastepna",
    "gelecek",
    "önümüzdeki",
    "onumuzdeki",
    "haftaya",
];

/// After a weekday ("lundi prochain", "lunedì prossimo", "el lunes próximo").
const NEXT_AFTER: &[&str] = &["prochain", "próximo", "proximo", "próxima", "proxima", "prossimo", "prossima"];

/// Before a weekday: the coming one ("this friday", "este viernes", "diesen Freitag", "bu cuma").
const THIS_BEFORE: &[&str] = &["this", "este", "esta", "diesen", "dieser", "diese", "questo", "questa", "deze", "ten", "tę", "bu"];

/// Words that only link the others ("at", "on"…): dropped when they end up at the edge of the title or before
/// a date or a time.
const LINKS: &[&str] = &[
    "at", "on", "the", "à", "a", "le", "la", "on", "for", "from", "de", "du", "pour", "pendant", "this", "ce", "cet", "cette", "-", "@", "to", "until", "till",
    "jusqu'à", "and", "et", "vers", "around",
];

/// Linking words of the other languages: dropped only just before a date or a time (at the start of a title they
/// can be a real word: "Am Strand", "Van Gogh").
const LINKS_BEFORE: &[&str] = &[
    "el",
    "las",
    "los",
    "del",
    "en",
    "desde",
    "hasta",
    "durante",
    "am",
    "um",
    "ab",
    "von",
    "vom",
    "gegen",
    "für",
    "fuer",
    "il",
    "alle",
    "all'",
    "dalle",
    "dal",
    "verso",
    "fino",
    "às",
    "na",
    "em",
    "até",
    "por",
    "rond",
    "gedurende",
    "w",
    "od",
    "godz",
    "około",
    "okolo",
    "przez",
    "saat",
    "günü",
    "gunu",
    "durant",
];

/// Linking words that are ordinary words of another language (English "van", "as", "we", "do"): only in their own
/// interface language.
const LINKS_OWN: &[(Lang, &[&str])] = &[
    (Lang::Es, &["al"]),
    (Lang::De, &["bis"]),
    (Lang::It, &["per"]),
    (Lang::Pt, &["as", "das", "no", "ate"]),
    (Lang::Nl, &["om", "op", "van", "tot", "over"]),
    (Lang::Pl, &["o", "we", "do"]),
];

/// After these a plain number is an hour ("at 9", "um 15", "alle 15", "às 9", "saat 15").
const TIME_LINKS: &[&str] = &[
    "at", "à", "a", "@", "from", "de", "to", "until", "till", "jusqu'à", "-", "->", "vers", "around", "um", "ab", "von", "gegen", "alle", "dalle", "verso",
    "às", "las", "desde", "rond", "od", "godz", "około", "okolo", "saat",
];

/// The same in their own interface language only ("om" and "van" are Dutch, "o" Polish, "as" Portuguese).
const TIME_LINKS_OWN: &[(Lang, &[&str])] = &[(Lang::Pt, &["as", "das"]), (Lang::Nl, &["om", "van"]), (Lang::Pl, &["o"])];

/// After these, once a start is known, a plain number is the end ("von 10 bis 12", "alle 10 e alle 12", "tot 12").
const END_LINKS: &[&str] = &["to", "until", "till", "jusqu'à", "-", "->", "à", "a", "and", "et", "hasta", "alle", "às", "até", "fino", "y"];

/// The same in their own interface language only ("bis" is French, "do" and "tot" English, "as" and "ate" too).
const END_LINKS_OWN: &[(Lang, &[&str])] = &[(Lang::De, &["bis"]), (Lang::Pt, &["as", "ate"]), (Lang::Nl, &["tot"]), (Lang::Pl, &["do"])];

/// Before a length: "for 2 hours", "pendant 1h30", "durante 2 horas", "für 2 Stunden", "przez 2 godziny".
const LENGTH_LINKS: &[&str] = &["for", "pendant", "pour", "durant", "durante", "für", "fuer", "por", "gedurende", "przez"];

/// "in 2 days" and its kind: the word before the number.
const IN_WORDS: &[&str] = &["in", "dans", "en", "tra", "fra", "em", "za"];

/// Days from today said in words, and whether it is the evening (19:00 when no time is given). Each word of a
/// phrase may have several spellings ("mañana|manana").
const DAY_PHRASES: &[(&[&str], i64, bool)] = &[
    (&["après-demain|apres-demain"], 2, false),
    (&["après|apres", "demain"], 2, false),
    (&["day", "after", "tomorrow"], 2, false),
    (&["pasado", "mañana|manana"], 2, false),
    (&["übermorgen|uebermorgen"], 2, false),
    (&["dopodomani"], 2, false),
    (&["depois", "de", "amanhã|amanha"], 2, false),
    (&["overmorgen"], 2, false),
    (&["pojutrze"], 2, false),
    (&["öbür|obur", "gün|gun"], 2, false),
    (&["yarından|yarindan", "sonra"], 2, false),
    (&["明後日"], 2, false),
    (&["tonight"], 0, true),
    (&["ce", "soir"], 0, true),
    (&["esta", "noche"], 0, true),
    (&["heute", "abend"], 0, true),
    (&["stasera"], 0, true),
    (&["hoje", "à|a", "noite"], 0, true),
    (&["esta", "noite"], 0, true),
    (&["vanavond"], 0, true),
    (&["dziś|dzis|dzisiaj", "wieczorem"], 0, true),
    (&["bu", "akşam|aksam"], 0, true),
    (&["今夜"], 0, true),
];

/// "All day" in every language (the longer phrases first).
const ALL_DAY: &[&[&str]] = &[
    &["all", "day"],
    &["all-day"],
    &["toute", "la", "journée|journee"],
    &["todo", "el", "día|dia"],
    &["ganztägig|ganztaegig|ganztags"],
    &["den", "ganzen", "tag"],
    &["ganzer", "tag"],
    &["tutto", "il", "giorno"],
    &["tutta", "la", "giornata"],
    &["o", "dia", "todo|inteiro"],
    &["dia", "todo|inteiro"],
    &["de", "hele", "dag"],
    &["hele", "dag"],
    &["cały|caly", "dzień|dzien"],
    &["tüm|tum|bütün|butun", "gün|gun"],
    &["gün|gun", "boyu"],
    &["終日"],
];

fn clean(w: &str) -> String {
    w.trim_matches(|c: char| matches!(c, ',' | ';' | '!' | '?' | '(' | ')' | '¡' | '¿' | '、' | '。' | '，' | '！' | '？' | '（' | '）'))
        .trim_end_matches('.')
        .to_lowercase()
        .replace('’', "'")
}

/// "Today" and "tomorrow" in each of Plume's languages.
const TODAY_WORDS: &[&str] =
    &["today", "aujourd'hui", "auj", "hoy", "heute", "oggi", "hoje", "vandaag", "dzisiaj", "dziś", "dzis", "bugün", "bugun", "今日", "今天"];
const TOMORROW_WORDS: &[&str] = &["tomorrow", "demain", "mañana", "manana", "morgen", "domani", "amanhã", "amanha", "jutro", "yarın", "yarin", "明日", "明天"];

fn is_today(w: &str) -> bool {
    TODAY_WORDS.contains(&w)
}

fn is_tomorrow(w: &str) -> bool {
    TOMORROW_WORDS.contains(&w)
}

/// A word of a phrase: one of its spellings ("journée|journee").
fn one_of(spellings: &str, w: &str) -> bool {
    spellings.split('|').any(|s| s == w)
}

/// How many words a phrase takes at `i`, if the words are there.
fn phrase_at(words: &[String], i: usize, phrase: &[&str]) -> Option<usize> {
    phrase.iter().enumerate().all(|(k, p)| words.get(i + k).is_some_and(|w| one_of(p, w))).then_some(phrase.len())
}

/// Whether a word of the "own language" lists counts: only with the interface in that language.
fn own(list: &[(Lang, &[&str])], lang: Lang, w: &str) -> bool {
    list.iter().any(|(l, ws)| *l == lang && ws.contains(&w))
}

fn is_link(w: &str, lang: Lang) -> bool {
    LINKS.contains(&w) || LINKS_BEFORE.contains(&w) || own(LINKS_OWN, lang, w)
}

/// A month: every language's names (the abbreviations of English and French too), and the short names of the
/// interface's own language ("mrt", "paź"; only that one: a short name of another language can be an ordinary word).
fn month_of(w: &str, lang: Lang) -> Option<u32> {
    let w = w.trim_end_matches('.');
    MONTHS.iter().position(|names| names.contains(&w)).map(|i| i as u32 + 1).or_else(|| own_month(w, lang))
}

/// The interface's own names of a month ("mrt", "paź", "Kas"; only that language's: a short name of another language
/// can be an ordinary word).
fn own_month(w: &str, lang: Lang) -> Option<u32> {
    (1..=12).find(|m| {
        plume_ui::dates::month(lang, *m).to_lowercase() == w
            || plume_ui::dates::month_of(lang, *m).to_lowercase() == w
            || plume_ui::dates::month_short(lang, *m).trim_end_matches('.').to_lowercase() == w
    })
}

/// A month before a day: English names ("Nov 20"), or the interface's own.
fn month_first(w: &str, lang: Lang) -> Option<u32> {
    let w = w.trim_end_matches('.');
    MONTHS_EN.iter().position(|names| names.contains(&w)).map(|i| i as u32 + 1).or_else(|| own_month(w, lang))
}

/// A month written after a day: also the Polish forms ("20 listopada").
fn month_after_day(w: &str, lang: Lang) -> Option<u32> {
    month_of(w, lang).or_else(|| {
        let w = w.trim_end_matches('.');
        MONTHS_AFTER_DAY.iter().position(|names| names.contains(&w)).map(|i| i as u32 + 1)
    })
}

/// A weekday (0 = Monday): every language's names, and the short ones of the interface's own language.
fn weekday_of(w: &str, lang: Lang) -> Option<u32> {
    WEEKDAYS
        .iter()
        .position(|names| names.contains(&w))
        .or_else(|| WEEKDAYS_OWN.iter().filter(|(l, _)| *l == lang).find_map(|(_, days)| days.iter().position(|names| names.contains(&w))))
        .map(|i| i as u32)
        .or_else(|| (0..7).find(|d| plume_ui::dates::day(lang, *d).to_lowercase() == w))
}

/// "14", "14th", "1st", "1er", "2nd", "1º", "2de" → day of the month.
fn day_num(w: &str) -> Option<u32> {
    let digits: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    let rest = &w[digits.len()..];
    if digits.is_empty() || digits.len() > 2 || !matches!(rest, "" | "st" | "nd" | "rd" | "th" | "er" | "e" | "ème" | "º" | "°" | "ste" | "de") {
        return None;
    }
    digits.parse().ok().filter(|d| (1..=31).contains(d))
}

/// A small count ("2" in "in 2 weeks"): at most four digits, so no date overflows.
fn count_of(w: &str) -> Option<i64> {
    (!w.is_empty() && w.len() <= 4 && w.bytes().all(|b| b.is_ascii_digit())).then(|| w.parse().ok()).flatten()
}

/// A time: "12:30", "12h30", "12h", "9am", "9:30pm", "noon", "midi". `bare`: a plain number is accepted (after
/// "at", "à", "from"…), and "18.30". Returns seconds after midnight.
fn time_of(w: &str, bare: bool) -> Option<u32> {
    match w {
        "noon" | "midi" => return Some(12 * 3600),
        "midnight" | "minuit" => return Some(0),
        _ => {}
    }
    let (body, pm) = if let Some(b) = w.strip_suffix("pm").or_else(|| w.strip_suffix("p.m")) {
        (b, Some(true))
    } else if let Some(b) = w.strip_suffix("am").or_else(|| w.strip_suffix("a.m")) {
        (b, Some(false))
    } else {
        (w, None)
    };
    let hd: String = body.chars().take_while(|c| c.is_ascii_digit()).collect();
    if hd.is_empty() || hd.len() > 2 {
        return None;
    }
    let rest = &body[hd.len()..];
    let (sep, mins) = match rest.chars().next() {
        Some(c @ (':' | 'h' | 'H')) => (Some(c), &rest[1..]),
        Some('.') if bare => (Some('.'), &rest[1..]),
        None => (None, ""),
        _ => return None,
    };
    if !mins.is_empty() && (mins.len() != 2 || !mins.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    if sep.is_none() && pm.is_none() && !bare {
        return None;
    }
    if matches!(sep, Some(':' | '.')) && mins.is_empty() {
        return None;
    }
    let mut h: u32 = hd.parse().ok()?;
    let m: u32 = if mins.is_empty() { 0 } else { mins.parse().ok()? };
    if m > 59 {
        return None;
    }
    match pm {
        Some(true) if h < 12 => h += 12,
        Some(false) if h == 12 => h = 0,
        Some(_) if h > 12 => return None,
        _ => {}
    }
    (h <= 24).then_some(h.min(23) * 3600 + if h == 24 { 59 * 60 } else { m * 60 })
}

/// The unit of a length: seconds in one.
fn length_unit(u: &str) -> Option<u32> {
    match u {
        "h" | "hr" | "hrs" | "hour" | "hours" | "heure" | "heures" | "hora" | "horas" | "stunde" | "stunden" | "std" | "ora" | "ore" | "uur" | "godzina"
        | "godziny" | "godzin" | "godz" | "saat" | "時間" | "小时" | "小時" | "个小时" | "個小時" => Some(3600),
        "m" | "min" | "mins" | "minute" | "minutes" | "minuto" | "minutos" | "minuten" | "minuti" | "minut" | "minuty" | "dakika" | "dk" | "分間" | "分钟"
        | "分鐘" => Some(60),
        _ => None,
    }
}

/// A length: "2h", "1h30", "90min", "2 hours", "2時間" (number then unit).
fn length_of(w: &str, next: Option<&str>) -> Option<(u32, usize)> {
    let digits: String = w.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    if digits.is_empty() || digits.len() > 6 {
        return None;
    }
    let n: f32 = digits.replace(',', ".").parse().ok()?;
    let unit = &w[digits.len()..];
    if unit.is_empty() {
        let u = length_unit(next?)?;
        return Some(((n * u as f32) as u32, 2));
    }
    if let Some((_, m)) = unit.split_once('h').filter(|(a, b)| a.is_empty() && b.len() == 2 && b.bytes().all(|x| x.is_ascii_digit())) {
        return Some(((n * 3600.0) as u32 + m.parse::<u32>().ok()? * 60, 1));
    }
    Some(((n * length_unit(unit)? as f32) as u32, 1))
}

/// Days in a unit of "in 2 weeks".
fn days_unit(w: &str) -> Option<i64> {
    match w {
        "day" | "days" | "jour" | "jours" | "día" | "días" | "dia" | "dias" | "tag" | "tage" | "tagen" | "giorno" | "giorni" | "dag" | "dagen" | "dzień"
        | "dzien" | "dni" | "gün" | "gun" => Some(1),
        "week" | "weeks" | "semaine" | "semaines" | "semana" | "semanas" | "woche" | "wochen" | "settimana" | "settimane" | "weken" | "tydzień" | "tydzien"
        | "tygodnie" | "tygodni" | "hafta" => Some(7),
        _ => None,
    }
}

/// "in 2 days", "dans 3 semaines", "en 2 días", "tra 3 giorni", "za 2 tygodnie", "daqui a 2 semanas", "over 2
/// weken" (Dutch interface), "2 gün sonra": (days from today, words taken).
fn relative_at(words: &[String], i: usize, lang: Lang) -> Option<(i64, usize)> {
    let w = |k: usize| words.get(i + k).map(String::as_str).unwrap_or("");
    if IN_WORDS.contains(&w(0)) || (w(0) == "over" && lang == Lang::Nl) {
        return Some((count_of(w(1))? * days_unit(w(2))?, 3));
    }
    if w(0) == "daqui" && w(1) == "a" {
        return Some((count_of(w(2))? * days_unit(w(3))?, 4));
    }
    if w(2) == "sonra" {
        return Some((count_of(w(0))? * days_unit(w(1))?, 3));
    }
    None
}

/// Which day a weekday names.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Which {
    /// The coming one (today if it is today).
    Coming,
    /// The coming one, never today.
    Next,
    /// The one of next week (Monday to Sunday): Japanese 来週, Chinese 下周.
    NextWeek,
    /// The one of this week: Japanese 今週, Chinese 本周.
    ThisWeek,
}

/// A weekday at `i`, with what is around it ("next friday", "lundi prochain", "el lunes que viene"): (weekday,
/// which, words taken).
fn weekday_at(words: &[String], i: usize, lang: Lang) -> Option<(u32, Which, usize)> {
    let w = |k: usize| words.get(i + k).map(String::as_str).unwrap_or("");
    let before = |list: &[&str], which: Which| list.contains(&w(0)).then(|| weekday_of(w(1), lang).map(|d| (d, which, 2))).flatten();
    if let Some(x) = before(NEXT_BEFORE, Which::Next).or_else(|| before(THIS_BEFORE, Which::Coming)) {
        return Some(x);
    }
    if let Some(x) = before(&["来週"], Which::NextWeek).or_else(|| before(&["今週"], Which::ThisWeek)) {
        return Some(x);
    }
    let d = weekday_of(w(0), lang)?;
    if NEXT_AFTER.contains(&w(1)) {
        return Some((d, Which::Next, 2));
    }
    if w(1) == "que" && matches!(w(2), "viene" | "vem") {
        return Some((d, Which::Next, 3));
    }
    Some((d, Which::Coming, 1))
}

fn weekday_date(today: Date, wd: u32, which: Which) -> Date {
    match which {
        Which::Coming | Which::Next => {
            let mut ahead = (wd as i64 + 7 - today.weekday() as i64) % 7;
            if which == Which::Next && ahead == 0 {
                ahead = 7;
            }
            today.add_days(ahead)
        }
        Which::NextWeek => today.week_start(0).add_days(7 + wd as i64),
        Which::ThisWeek => today.week_start(0).add_days(wd as i64),
    }
}

/// A year after a date ("14 nov 2027", "20 de noviembre de 2027"): (year, words taken).
fn year_at(words: &[String], i: usize) -> Option<(i32, usize)> {
    let year = |w: Option<&String>| w.and_then(|w| w.parse::<i32>().ok()).filter(|y| (1900..=2200).contains(y));
    if let Some(y) = year(words.get(i)) {
        return Some((y, 1));
    }
    if matches!(words.get(i).map(String::as_str), Some("de" | "del")) {
        return year(words.get(i + 1)).map(|y| (y, 2));
    }
    None
}

/// A day and a month at `i`: "14 novembre", "20 de noviembre", "20 listopada", "nov 14", "November 14th": (day,
/// month, words taken before a year).
fn day_month_at(words: &[String], i: usize, lang: Lang) -> Option<(u32, u32, usize)> {
    let w = |k: usize| words.get(i + k).map(String::as_str).unwrap_or("");
    if let Some(d) = day_num(w(0)) {
        if let Some(m) = month_after_day(w(1), lang) {
            return Some((d, m, 2));
        }
        if matches!(w(1), "de" | "del")
            && let Some(m) = month_after_day(w(2), lang)
        {
            return Some((d, m, 3));
        }
        return None;
    }
    let m = month_first(w(0), lang)?;
    Some((day_num(w(1))?, m, 2))
}

/// "14/11", "14/11/2026", "11/14" (month first when the day cannot be the month), "2026-11-14", "2026/11/14",
/// "14.11.2026".
fn numeric_date(w: &str, today: Date, day_first: bool) -> Option<Date> {
    if let Some(d) = Date::parse_iso(w) {
        return Some(d);
    }
    let sep = if w.contains('/') {
        '/'
    } else if w.matches('.').count() >= 1 && w.chars().all(|c| c.is_ascii_digit() || c == '.') {
        '.'
    } else {
        return None;
    };
    let parts: Vec<&str> = w.split(sep).collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    if parts.len() == 3 && parts[0].len() == 4 {
        // the year first (Japanese, Chinese)
        let date = Date::new(parts[0].parse().ok()?, parts[1].parse().ok()?, parts[2].parse().ok()?);
        return date.valid().then_some(date);
    }
    let a: u32 = parts[0].parse().ok()?;
    let b: u32 = parts[1].parse().ok()?;
    let (d, m) = if a > 12 {
        (a, b)
    } else if b > 12 {
        (b, a)
    } else if day_first || sep == '.' {
        (a, b)
    } else {
        (b, a)
    };
    let y = match parts.get(2) {
        Some(y) if y.len() == 2 => 2000 + y.parse::<i32>().ok()?,
        Some(y) => y.parse().ok().filter(|y| (1..=9999).contains(y))?,
        None => {
            // without a year: the next such date
            let this = Date::new(today.y, m, d);
            if this.valid() && this < today { today.y + 1 } else { today.y }
        }
    };
    let date = Date::new(y, m, d);
    date.valid().then_some(date)
}

// ───────────────────────── Japanese and Chinese ─────────────────────────

/// A letter of Japanese or Chinese (and their punctuation and full-width forms).
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff9f}')
}

/// Full-width digits and signs ("１２：３０") as plain ones.
fn half(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        _ => c,
    }
}

/// Words said as they are (the rules know them): (written, read as), the longer ones first.
const CJK_WORDS: &[(&str, &str)] = &[
    ("今天晚上", "今夜"),
    ("明後日", "明後日"),
    ("あさって", "明後日"),
    ("后天", "明後日"),
    ("後天", "明後日"),
    ("今日", "今日"),
    ("今天", "今天"),
    ("きょう", "今日"),
    ("明日", "明日"),
    ("明天", "明天"),
    ("あした", "明日"),
    ("今夜", "今夜"),
    ("今晩", "今夜"),
    ("今晚", "今夜"),
    ("一整天", "終日"),
    ("終日", "終日"),
    ("全天", "終日"),
    ("整天", "終日"),
    ("正午", "12:00"),
];

/// Before a weekday: next week's (来週の月曜日, 下周一, 下个星期一) or this week's (今週の, 本周一, 这周一).
const CJK_WEEK: &[(&str, &str)] = &[
    ("来週の", "来週"),
    ("来週", "来週"),
    ("來週", "来週"),
    ("下个", "来週"),
    ("下個", "来週"),
    ("下", "来週"),
    ("今週の", "今週"),
    ("今週", "今週"),
    ("这个", "今週"),
    ("這個", "今週"),
    ("这", "今週"),
    ("這", "今週"),
    ("本", "今週"),
];

/// Parts of the day before an hour: (written, the afternoon?). 中午 (midday) is handled apart.
const CJK_PARTS: &[(&str, bool)] = &[
    ("午前", false),
    ("午後", true),
    ("上午", false),
    ("下午", true),
    ("早上", false),
    ("早晨", false),
    ("凌晨", false),
    ("晚上", true),
    ("傍晚", true),
    ("夕方", true),
    ("朝", false),
    ("夜", true),
];

/// Whether the letters at `p` are `s`; how many.
fn lit(c: &[char], p: usize, s: &str) -> Option<usize> {
    let n = s.chars().count();
    (c.len() >= p + n && c[p..p + n].iter().copied().eq(s.chars())).then_some(n)
}

/// A weekday written in Japanese (月曜日, 月曜) or Chinese (星期一, 周一, 礼拜天): (letters, weekday).
fn cjk_weekday(c: &[char], p: usize) -> Option<(usize, u32)> {
    let jp = "月火水木金土日";
    if let Some(d) = c.get(p).and_then(|ch| jp.chars().position(|x| x == *ch))
        && lit(c, p + 1, "曜").is_some()
    {
        return Some((if lit(c, p + 2, "日").is_some() { 3 } else { 2 }, d as u32));
    }
    for pre in ["星期", "礼拜", "禮拜", "周", "週"] {
        if let Some(n) = lit(c, p, pre)
            && let Some(ch) = c.get(p + n)
            && let Some(d) = "一二三四五六日天".chars().position(|x| x == *ch)
        {
            return Some((n + 1, d.min(6) as u32));
        }
    }
    None
}

/// Digits at `p` (at most four): (value, how many).
fn cjk_number(c: &[char], p: usize) -> Option<(u32, usize)> {
    let n = c[p..].iter().take_while(|x| x.is_ascii_digit()).count();
    if n == 0 || n > 4 {
        return None;
    }
    Some((c[p..p + n].iter().collect::<String>().parse().ok()?, n))
}

/// An hour at `p`: "15時", "3点半", "10時30分", "12:30": (letters, hour, minute).
fn cjk_time(c: &[char], p: usize) -> Option<(usize, u32, u32)> {
    let (h, n) = cjk_number(c, p)?;
    let mut q = p + n;
    if c.get(q) == Some(&':') {
        let (m, k) = cjk_number(c, q + 1).filter(|(m, k)| *k == 2 && *m < 60)?;
        return (h <= 24).then_some((q + 1 + k - p, h, m));
    }
    let n = lit(c, q, "時").or_else(|| lit(c, q, "点")).or_else(|| lit(c, q, "點"))?;
    if h > 24 || lit(c, q + n, "間").is_some() {
        return None;
    }
    q += n;
    let mut m = 0;
    if let Some(k) = lit(c, q, "半") {
        m = 30;
        q += k;
    } else if let Some((mm, k)) = cjk_number(c, q).filter(|(mm, _)| *mm < 60)
        && let Some(u) = lit(c, q + k, "分")
    {
        m = mm;
        q += k + u;
    } else if let Some(k) = lit(c, q, "整") {
        q += k;
    }
    Some((q - p, h, m))
}

/// A date or a time at `p` of a Japanese or Chinese word: (letters taken, the word the rules read).
fn cjk_at(c: &[char], p: usize, today: Date, after_time: bool) -> Option<(usize, String)> {
    for (w, read) in CJK_WORDS {
        if let Some(n) = lit(c, p, w) {
            return Some((n, read.to_string()));
        }
    }
    if after_time {
        // "10時から11時まで", "10点到11点", "10時〜11時"
        for w in ["から", "まで", "〜", "~", "-", "到", "至", "—", "–"] {
            if let Some(n) = lit(c, p, w) {
                return Some((n, "-".into()));
            }
        }
    }
    for (pre, read) in CJK_WEEK {
        if let Some(n) = lit(c, p, pre)
            && cjk_weekday(c, p + n).is_some()
        {
            return Some((n, read.to_string()));
        }
    }
    if let Some((n, d)) = cjk_weekday(c, p) {
        // the form the rules know (月曜日 or 星期一)
        let read = if c.get(p + 1) == Some(&'曜') {
            ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"]
        } else {
            ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]
        };
        return Some((n, read[d as usize].to_string()));
    }
    // an hour after a part of the day: 午後3時, 下午3点, 晚上8点, 中午12点
    for (part, pm) in CJK_PARTS.iter().copied().chain([("中午", true)]) {
        if let Some(n) = lit(c, p, part) {
            if let Some((k, mut h, m)) = cjk_time(c, p + n) {
                if pm && h < 12 && (part != "中午" || h < 11) {
                    h += 12;
                } else if !pm && h == 12 {
                    h = 0;
                }
                return Some((n + k, format!("{h:02}:{m:02}")));
            }
            if part == "中午" {
                return Some((n, "12:00".into()));
            }
        }
    }
    let (num, n) = cjk_number(c, p)?;
    let q = p + n;
    // a length: 2時間, 2小时, 30分钟
    for unit in ["時間", "个小时", "個小時", "小时", "小時", "分間", "分钟", "分鐘"] {
        if let Some(k) = lit(c, q, unit) {
            return Some((n + k, format!("{num}{unit}")));
        }
    }
    // in some days or weeks: 3日後, 3天后, 2週間後, 2周后
    for (unit, days) in [("日", 1), ("天", 1), ("週間", 7), ("周", 7), ("週", 7), ("个星期", 7), ("個星期", 7), ("星期", 7)] {
        if let Some(k) = lit(c, q, unit)
            && let Some(after) = ["以後", "以后", "後", "后"].iter().find_map(|a| lit(c, q + k, a))
        {
            return Some((n + k + after, today.add_days(num as i64 * days).iso()));
        }
    }
    // a date: 2027年1月5日, 11月20日, 20日
    let date = |y: Option<i32>, m: u32, d: u32| -> Option<String> {
        let date = match y {
            Some(y) => Date::new(y, m, d),
            None => {
                let this = Date::new(today.y, m, d);
                if this.valid() && this < today { Date::new(today.y + 1, m, d) } else { this }
            }
        };
        date.valid().then(|| date.iso())
    };
    let day_end = |at: usize| lit(c, at, "日").or_else(|| lit(c, at, "号")).or_else(|| lit(c, at, "號"));
    if let Some(k) = lit(c, q, "年")
        && let Some((m, mn)) = cjk_number(c, q + k)
        && let Some(mk) = lit(c, q + k + mn, "月")
        && let Some((d, dn)) = cjk_number(c, q + k + mn + mk)
        && let Some(dk) = day_end(q + k + mn + mk + dn)
    {
        let y = i32::try_from(num).ok().filter(|y| (1900..=2200).contains(y))?;
        return Some((n + k + mn + mk + dn + dk, date(Some(y), m, d)?));
    }
    if let Some(mk) = lit(c, q, "月")
        && let Some((d, dn)) = cjk_number(c, q + mk)
        && let Some(dk) = day_end(q + mk + dn)
    {
        return Some((n + mk + dn + dk, date(None, num, d)?));
    }
    if let Some(dk) = day_end(q)
        && lit(c, q + dk, "間").is_none()
        && (1..=31).contains(&num)
    {
        // a day of this month, or of the next one when it has passed
        let mut d = Date::new(today.y, today.m, num);
        if !d.valid() || d < today {
            d = Date::new(today.y, today.m, 1).add_months_raw(1);
            d.d = num;
        }
        return d.valid().then(|| (n + dk, d.iso()));
    }
    if let Some((k, h, m)) = cjk_time(c, p) {
        return Some((k, format!("{h:02}:{m:02}")));
    }
    // "11/20" inside a word: the date rules read it
    if c.get(q) == Some(&'/') {
        let len = c[p..].iter().take_while(|x| x.is_ascii_digit() || **x == '/').count();
        return Some((len, c[p..p + len].iter().collect()));
    }
    None
}

/// A word with Japanese or Chinese letters cut into pieces: (the piece as typed, the word the rules read when it
/// is a date or a time).
fn cjk_split(s: &str, today: Date) -> Vec<(String, Option<String>)> {
    let orig: Vec<char> = s.chars().collect();
    let c: Vec<char> = orig.iter().map(|x| half(*x)).collect();
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let mut plain = String::new();
    let mut after_time = false;
    let mut p = 0;
    while p < c.len() {
        // (an ASCII word glued to Japanese is not cut in the middle: "Max", "B2")
        let in_word = p > 0 && c[p - 1].is_ascii_alphanumeric() && c[p].is_ascii_alphanumeric();
        if !in_word && let Some((n, read)) = cjk_at(&c, p, today, after_time) {
            if !plain.is_empty() {
                out.push((std::mem::take(&mut plain), None));
            }
            after_time = read.contains(':') || (read == "-" && after_time);
            out.push((orig[p..p + n].iter().collect(), Some(read)));
            p += n;
        } else {
            plain.push(orig[p]);
            after_time = false;
            p += 1;
        }
    }
    if !plain.is_empty() {
        out.push((plain, None));
    }
    out
}

/// Particles left where a Japanese or Chinese title was cut ("明日の会議" → "会議", "会議は明日" → "会議").
const PARTICLES_START: &[char] = &['に', 'の', 'で', 'は', 'を', '、', '，', '。', '的'];
const PARTICLES_END: &[char] = &['は', 'の', 'に', 'で', 'を', '、', '，', '。'];

/// A piece of the text: as typed, the word the rules read, glued to the piece before it (no space between them),
/// cut out of a Japanese or Chinese word.
struct Tok {
    raw: String,
    word: String,
    glued: bool,
    cjk: bool,
}

fn tokens(text: &str, today: Date) -> Vec<Tok> {
    let mut out = Vec::new();
    for w in text.split_whitespace() {
        if w.chars().any(is_cjk) {
            for (k, (raw, read)) in cjk_split(w, today).into_iter().enumerate() {
                out.push(Tok { word: read.unwrap_or_else(|| clean(&raw)), raw, glued: k > 0, cjk: true });
            }
        } else {
            out.push(Tok { raw: w.to_string(), word: clean(w), glued: false, cjk: false });
        }
    }
    out
}

/// A date typed in a field: "2026-11-14", "14/11", "14 nov", "tomorrow", "lundi", "11月14日"…
pub fn parse_date(text: &str, today: Date, day_first: bool) -> Option<Date> {
    parse_date_in(text, today, day_first, plume_ui::lang::current())
}

fn parse_date_in(text: &str, today: Date, day_first: bool, lang: Lang) -> Option<Date> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(d) = numeric_date(&clean(t), today, day_first) {
        return Some(d);
    }
    // "Thu 12 Nov 2026" as the field shows it: the weekday is not needed
    let words: Vec<String> = t.split_whitespace().map(clean).filter(|w| weekday_of(w, lang).is_none() || t.split_whitespace().count() == 1).collect();
    let q = parse_in(&words.join(" "), today, day_first, lang);
    (q.title.is_empty() && (q.date != today || words.iter().any(|w| is_today(w)))).then_some(q.date).or_else(|| {
        let dd: Vec<&str> = words.iter().map(String::as_str).collect();
        match dd.as_slice() {
            [a, b, y] => {
                let y: i32 = y.trim_end_matches(',').parse().ok().filter(|y| (1..=9999).contains(y))?;
                let (d, m) = match (day_num(a), month_after_day(b, lang)) {
                    (Some(d), Some(m)) => (d, m),
                    _ => (day_num(b.trim_end_matches(','))?, month_of(a, lang)?),
                };
                let date = Date::new(y, m, d);
                date.valid().then_some(date)
            }
            _ => None,
        }
    })
}

/// A time typed in a field: "14:30", "14h", "2pm", "9", "18.30".
pub fn parse_time(text: &str) -> Option<u32> {
    let t = clean(text).replace(' ', "");
    time_of(&t, true)
}

/// The quick-add text, read with the words of the interface's language too.
pub fn parse(text: &str, today: Date, day_first: bool) -> Quick {
    parse_in(text, today, day_first, plume_ui::lang::current())
}

/// Turkish endings after an hour ("15:00'te", "10'dan", "11:30'a kadar").
const TR_ENDINGS: &[&str] = &["te", "ta", "de", "da", "e", "a", "ye", "ya", "den", "dan", "ten", "tan"];

fn parse_in(text: &str, today: Date, day_first: bool, lang: Lang) -> Quick {
    let toks = tokens(text, today);
    let words: Vec<String> = toks.iter().map(|t| t.word.clone()).collect();
    let n = words.len();
    let mut used = vec![false; n];
    let mut date: Option<Date> = None;
    let mut start: Option<u32> = None;
    let mut end: Option<u32> = None;
    let mut length: Option<u32> = None;
    let mut all_day = false;
    let mut location = String::new();
    let mut evening = false;
    let w = |i: usize| words.get(i).map(String::as_str).unwrap_or("");
    let time_link = |p: &str| TIME_LINKS.contains(&p) || own(TIME_LINKS_OWN, lang, p);
    let unit_next = |i: usize| matches!(w(i + 1), "uhr" | "uur");

    let mut i = 0;
    while i < n {
        let cur = w(i);
        let prev = if i > 0 { w(i - 1) } else { "" };
        let mut take = 0usize;
        // location: "@ place" or "@place" (to the end, or until a date/time word is met later on)
        if (cur == "@" || (cur.starts_with('@') && cur.len() > 1)) && time_of(cur.trim_start_matches('@'), true).is_none() {
            let mut parts: Vec<&str> = Vec::new();
            if cur.len() > 1 {
                let raw = toks[i].raw.as_str();
                parts.push(&raw[raw.find('@').map_or(0, |k| k + 1)..]);
            }
            let mut j = i + 1;
            while j < n && !is_when(&words, j, today, day_first, lang) {
                parts.push(&toks[j].raw);
                j += 1;
            }
            location = parts.join(" ");
            for u in used.iter_mut().take(j).skip(i) {
                *u = true;
            }
            i = j;
            continue;
        }
        let day_phrase = DAY_PHRASES.iter().find_map(|(p, days, eve)| phrase_at(&words, i, p).map(|k| (k, *days, *eve)));
        // all day
        if let Some(k) = ALL_DAY.iter().find_map(|p| phrase_at(&words, i, p)) {
            all_day = true;
            take = k;
        }
        // the day after tomorrow, tonight
        else if let Some((k, days, eve)) = day_phrase {
            date = Some(today.add_days(days));
            evening |= eve;
            take = k;
        }
        // relative days
        else if is_today(cur) {
            date = Some(today);
            take = 1;
        } else if is_tomorrow(cur) {
            date = Some(today.add_days(1));
            take = 1;
        } else if let Some((days, k)) = relative_at(&words, i, lang) {
            date = Some(today.add_days(days));
            take = k;
        }
        // weekdays, "next monday", "lundi prochain", "nächsten Montag", 来週の月曜日
        else if let Some((wd, which, k)) = weekday_at(&words, i, lang) {
            date = Some(weekday_date(today, wd, which));
            take = k;
        }
        // "14 novembre", "14 nov 2027", "nov 14", "november 14th", "20 de noviembre de 2027", "20 listopada"
        else if let Some((d, m, k)) = day_month_at(&words, i, lang)
            && let Some((y, extra)) = year_at(&words, i + k).or(Some((if Date::new(today.y, m, d) < today { today.y + 1 } else { today.y }, 0)))
            && d <= days_in_month(y, m)
        {
            date = Some(Date::new(y, m, d));
            take = k + extra;
        }
        // "le 14", "on the 14th", "el 14", "il 14"
        else if let Some(d) =
            day_num(cur).filter(|_| matches!(prev, "le" | "the" | "on") && !cur.chars().all(|c| c.is_ascii_digit()) || matches!(prev, "le" | "el" | "il"))
        {
            let mut dt = Date::new(today.y, today.m, d);
            if !dt.valid() || dt < today {
                dt = Date::new(today.y, today.m, 1).add_months_raw(1);
                dt.d = d;
            }
            if dt.valid() {
                date = Some(dt);
                take = 1;
            }
        }
        // "14/11", "24.12.", "2026-12-24" (not "um 10.30", "10.30 Uhr": an hour)
        else if let Some(d) = numeric_date(cur, today, day_first).filter(|_| !(cur.contains('.') && (time_link(prev) || unit_next(i)))) {
            date = Some(d);
            take = 1;
        }
        // lengths: "for 2 hours", "pendant 1h30", "per 2 ore", "2 saat boyunca", "2時間"
        else if let Some((secs, k)) = length_of(cur, words.get(i + 1).map(String::as_str))
            .filter(|(_, k)| LENGTH_LINKS.contains(&prev) || (prev == "per" && lang == Lang::It) || w(i + k) == "boyunca" || (*k == 1 && toks[i].cjk))
        {
            length = Some(secs);
            take = k + usize::from(w(i + k) == "boyunca");
        }
        // ranges in one word: "14h-16h", "12:30-14:00", "2-4pm", "10-12 Uhr"
        else if let Some((a, b)) = cur.split_once('-').filter(|(a, b)| !a.is_empty() && !b.is_empty())
            && let Some(e) = time_of(b, true)
            && let Some(s) =
                time_of(a, true).map(|s| if b.ends_with("pm") && !a.ends_with("am") && s < 12 * 3600 && s + 12 * 3600 <= e { s + 12 * 3600 } else { s })
            && (time_of(a, false).is_some() || time_of(b, false).is_some() || unit_next(i))
        {
            start = Some(s);
            end = Some(e);
            take = 1 + usize::from(unit_next(i));
        }
        // times: "12:30", "à 14h", "at 9", "9 am", "um 15 Uhr", "18.30 Uhr", "15:00'te", "11:30'a kadar"
        else {
            let (core, ending) = match cur.split_once('\'') {
                Some((c, e)) if TR_ENDINGS.contains(&e) && !c.is_empty() => (c, true),
                _ => (cur, false),
            };
            let bare = ending || time_link(prev) || (start.is_some() && (END_LINKS.contains(&prev) || own(END_LINKS_OWN, lang, prev)));
            let mut t = time_of(core.trim_start_matches('@'), bare);
            let mut k = 1;
            if t.is_none() && matches!(w(i + 1), "am" | "pm" | "a.m" | "p.m" | "h") {
                t = time_of(&format!("{core}{}", w(i + 1)), true);
                k = 2;
            } else if t.is_none() && unit_next(i) {
                t = time_of(core, true);
                k = 2;
            } else if t.is_some() && unit_next(i) {
                k = 2;
            }
            if let Some(t) = t {
                let until = ending && w(i + k) == "kadar";
                // a second hour is the end ("von 10 bis 12", "de las 10 a las 12")
                if start.is_some() && (end.is_none() || until) {
                    end = Some(t);
                } else if start.is_none() {
                    start = Some(t);
                }
                take = k + usize::from(until);
            }
        }
        if take > 0 {
            for u in used.iter_mut().skip(i).take(take) {
                *u = true;
            }
            // the linking word just before ("at", "à", "le", "from", "am", "um", "w"…)
            let mut j = i;
            while j > 0 && !used[j - 1] && is_link(w(j - 1), lang) {
                used[j - 1] = true;
                j -= 1;
            }
            i += take;
        } else {
            i += 1;
        }
    }
    if evening && start.is_none() {
        start = Some(19 * 3600);
    }
    // "from 2 to 4pm": the start borrows the afternoon
    if let (Some(s), Some(e)) = (start, end)
        && e > 12 * 3600
        && s < 12 * 3600
        && s + 12 * 3600 < e
        && s < 8 * 3600
    {
        start = Some(s + 12 * 3600);
    }
    if all_day {
        start = None;
        end = None;
    }
    if let (Some(s), None) = (start, end) {
        end = Some(s + length.unwrap_or(3600));
    }
    if let (Some(s), Some(e)) = (start, end)
        && e <= s
    {
        end = Some(e + 24 * 3600);
    }
    Quick { title: title_of(&toks, &used), date: date.unwrap_or(today), start, end, location }
}

/// What is left: the title, without the linking words at its edges, and spaced as it was typed.
fn title_of(toks: &[Tok], used: &[bool]) -> String {
    let n = toks.len();
    let mut keep: Vec<usize> = (0..n).filter(|&k| !used[k]).collect();
    // linking words left at the edges
    while keep.last().is_some_and(|&k| LINKS.contains(&toks[k].word.as_str())) {
        keep.pop();
    }
    while keep.first().is_some_and(|&k| LINKS.contains(&toks[k].word.as_str()) && toks[k].word != "a") {
        keep.remove(0);
    }
    // what is not in the title: a particle beside it was where the text was cut
    let gone: Vec<bool> = (0..n).map(|k| !keep.contains(&k)).collect();
    let mut title = String::new();
    let mut last: Option<usize> = None;
    for &k in &keep {
        let mut piece = toks[k].raw.as_str();
        if toks[k].cjk {
            // a particle where the word was cut
            if k > 0 && gone[k - 1] && toks[k].glued {
                piece = piece.trim_start_matches(PARTICLES_START);
            }
            if k + 1 < n && gone[k + 1] && toks[k + 1].glued {
                piece = piece.trim_end_matches(PARTICLES_END);
            }
        }
        if piece.is_empty() {
            continue;
        }
        if let Some(l) = last
            && (l + 1..=k).any(|j| !toks[j].glued)
        {
            title.push(' ');
        }
        title.push_str(piece);
        last = Some(k);
    }
    title.trim_matches(|c: char| c == ',' || c == '-' || c.is_whitespace()).to_string()
}

/// Whether the word at `j` starts a date or a time (where a location given with "@" stops).
fn is_when(words: &[String], j: usize, today: Date, day_first: bool, lang: Lang) -> bool {
    let cur = words[j].as_str();
    let next = words.get(j + 1).map(String::as_str).unwrap_or("");
    let linked = matches!(cur, "at" | "à" | "le" | "on" | "am" | "um" | "el" | "il" | "alle" | "às" | "w" | "saat" | "las");
    matches!(cur, "next" | "来週" | "今週")
        || is_today(cur)
        || is_tomorrow(cur)
        || DAY_PHRASES.iter().any(|(p, _, _)| phrase_at(words, j, p).is_some())
        || weekday_at(words, j, lang).is_some()
        || numeric_date(cur, today, day_first).is_some()
        || time_of(cur, false).is_some()
        || day_month_at(words, j, lang).is_some()
        || (linked && (time_of(next, true).is_some() || weekday_of(next, lang).is_some() || numeric_date(next, today, day_first).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Wednesday 11 November 2026
    const TODAY: Date = Date::new(2026, 11, 11);

    fn q(s: &str) -> Quick {
        parse_in(s, TODAY, false, plume_ui::lang::Lang::En)
    }
    fn qf(s: &str) -> Quick {
        parse_in(s, TODAY, true, plume_ui::lang::Lang::Fr)
    }
    fn hm(h: u32, m: u32) -> Option<u32> {
        Some(h * 3600 + m * 60)
    }

    #[test]
    fn english() {
        let x = q("Lunch with Max tomorrow 12:30");
        assert_eq!(x.title, "Lunch with Max");
        assert_eq!(x.date, Date::new(2026, 11, 12));
        assert_eq!((x.start, x.end), (hm(12, 30), hm(13, 30)));

        let x = q("Dentist on Friday at 3pm");
        assert_eq!(x.title, "Dentist");
        assert_eq!(x.date, Date::new(2026, 11, 13));
        assert_eq!(x.start, hm(15, 0));

        let x = q("Team meeting next wednesday from 2 to 4pm");
        assert_eq!(x.title, "Team meeting");
        assert_eq!(x.date, Date::new(2026, 11, 18));
        assert_eq!((x.start, x.end), (hm(14, 0), hm(16, 0)));

        let x = q("Call mom 9am for 30 min");
        assert_eq!(x.title, "Call mom");
        assert_eq!(x.date, TODAY);
        assert_eq!((x.start, x.end), (hm(9, 0), hm(9, 30)));

        let x = q("Holiday 12/24 all day");
        assert_eq!(x.title, "Holiday");
        assert_eq!(x.date, Date::new(2026, 12, 24));
        assert_eq!(x.start, None);

        let x = q("Concert Nov 20th 8:30pm @ Le Zénith");
        assert_eq!(x.title, "Concert");
        assert_eq!(x.date, Date::new(2026, 11, 20));
        assert_eq!(x.start, hm(20, 30));
        assert_eq!(x.location, "Le Zénith");

        let x = q("Birthday party");
        assert_eq!((x.title.as_str(), x.date, x.start), ("Birthday party", TODAY, None));

        let x = q("Standup 9:15-9:30 in 2 days");
        assert_eq!(x.date, Date::new(2026, 11, 13));
        assert_eq!((x.start, x.end), (hm(9, 15), hm(9, 30)));
        assert_eq!(x.title, "Standup");

        let x = q("Flight 2027-01-05 at noon");
        assert_eq!((x.date, x.start), (Date::new(2027, 1, 5), hm(12, 0)));
        assert_eq!(x.title, "Flight");

        // a date that passed this year means next year
        assert_eq!(q("Party 3/1").date, Date::new(2027, 3, 1));
        assert_eq!(q("Party 1/3").date, Date::new(2027, 1, 3));
        assert_eq!(q("Movie tonight").start, hm(19, 0));
        assert_eq!(q("Gym wednesday").date, TODAY);
    }

    #[test]
    fn french() {
        let x = qf("Déjeuner avec Max demain 12h30");
        assert_eq!(x.title, "Déjeuner avec Max");
        assert_eq!(x.date, Date::new(2026, 11, 12));
        assert_eq!((x.start, x.end), (hm(12, 30), hm(13, 30)));

        let x = qf("Dentiste jeudi à 14h");
        assert_eq!(x.title, "Dentiste");
        assert_eq!(x.date, Date::new(2026, 11, 12));
        assert_eq!(x.start, hm(14, 0));

        let x = qf("Réunion lundi prochain de 10h à 11h30");
        assert_eq!(x.title, "Réunion");
        assert_eq!(x.date, Date::new(2026, 11, 16));
        assert_eq!((x.start, x.end), (hm(10, 0), hm(11, 30)));

        let x = qf("Cours de piano le 20 novembre 17h-18h");
        assert_eq!(x.title, "Cours de piano");
        assert_eq!(x.date, Date::new(2026, 11, 20));
        assert_eq!((x.start, x.end), (hm(17, 0), hm(18, 0)));

        let x = qf("Anniversaire de Léa 03/12 toute la journée");
        assert_eq!(x.title, "Anniversaire de Léa");
        assert_eq!(x.date, Date::new(2026, 12, 3));
        assert_eq!(x.start, None);

        let x = qf("Match après-demain 20h pendant 2h");
        assert_eq!(x.title, "Match");
        assert_eq!(x.date, Date::new(2026, 11, 13));
        assert_eq!((x.start, x.end), (hm(20, 0), hm(22, 0)));

        let x = qf("Pot de départ ce soir");
        assert_eq!((x.title.as_str(), x.date, x.start), ("Pot de départ", TODAY, hm(19, 0)));

        let x = qf("Médecin le 3");
        assert_eq!(x.date, Date::new(2026, 12, 3));
        assert_eq!(x.title, "Médecin");

        let x = qf("Fête 1er décembre");
        assert_eq!(x.date, Date::new(2026, 12, 1));
        assert_eq!(x.title, "Fête");

        let x = qf("Train dans 2 semaines à 7h05 @ Gare de Lyon");
        assert_eq!(x.date, Date::new(2026, 11, 25));
        assert_eq!(x.start, hm(7, 5));
        assert_eq!(x.location, "Gare de Lyon");
        assert_eq!(x.title, "Train");
    }

    #[test]
    fn times() {
        assert_eq!(time_of("12:30", false), hm(12, 30));
        assert_eq!(time_of("12h", false), hm(12, 0));
        assert_eq!(time_of("9am", false), hm(9, 0));
        assert_eq!(time_of("12am", false), hm(0, 0));
        assert_eq!(time_of("12pm", false), hm(12, 0));
        assert_eq!(time_of("9:45pm", false), hm(21, 45));
        assert_eq!(time_of("9", false), None);
        assert_eq!(time_of("9", true), hm(9, 0));
        assert_eq!(time_of("25:00", false), None);
        assert_eq!(time_of("13pm", false), None);
        assert_eq!(time_of("1234", true), None);
        assert_eq!(parse_time("2 pm"), hm(14, 0));
        assert_eq!(parse_time("7h05"), hm(7, 5));
        assert_eq!(parse_date("2026-12-01", TODAY, false), Some(Date::new(2026, 12, 1)));
        assert_eq!(parse_date("tomorrow", TODAY, false), Some(Date::new(2026, 11, 12)));
        // "tomorrow" in the other languages, as their example in the box says it
        for w in ["mañana", "morgen", "domani", "amanhã", "jutro", "yarın", "明日", "明天"] {
            assert_eq!(parse_date(w, TODAY, false), Some(Date::new(2026, 11, 12)), "{w}");
        }
        let got = parse("Lunch z Maxem jutro 12:30", TODAY, false);
        assert_eq!((got.title.as_str(), got.date, got.start), ("Lunch z Maxem", Date::new(2026, 11, 12), Some(12 * 3600 + 1800)));
        let got = parse("Almoço com Max amanhã 12:30", TODAY, false);
        assert_eq!((got.title.as_str(), got.date, got.start), ("Almoço com Max", Date::new(2026, 11, 12), Some(12 * 3600 + 1800)));
        assert_eq!(parse_date("today", TODAY, false), Some(TODAY));
        assert_eq!(parse_date("3 janvier 2027", TODAY, true), Some(Date::new(2027, 1, 3)));
        assert_eq!(parse_date("Thursday, November 12, 2026", TODAY, false), Some(Date::new(2026, 11, 12)));
        assert_eq!(parse_date("nonsense", TODAY, false), None);
        // an evening that ends after midnight
        let x = q("Party saturday 22:00-02:00");
        assert_eq!((x.start, x.end), (hm(22, 0), Some(26 * 3600)));
    }
}

/// The quick-add box in each of Plume's eleven languages (night of 2026-12-14, item 3): the same kind of sentences
/// a user of that language types, with their weekday and month names, their linking words and their way of writing
/// hours.
#[cfg(test)]
mod every_language {
    use super::*;
    use plume_ui::lang::Lang;

    // Wednesday 11 November 2026
    const TODAY: Date = Date::new(2026, 11, 11);

    fn hm(h: u32, m: u32) -> Option<u32> {
        Some(h * 3600 + m * 60)
    }
    fn d(m: u32, dd: u32) -> Date {
        Date::new(2026, m, dd)
    }

    fn quick(s: &str, lang: Lang) -> Quick {
        parse_in(s, TODAY, !matches!(lang, Lang::En | Lang::Ja | Lang::Zh), lang)
    }
    fn weekday(w: &str, lang: Lang) -> Option<u32> {
        weekday_of(w, lang)
    }

    /// (title, date, start, end) of a sentence typed with the interface in `lang`.
    fn qa(s: &str, lang: Lang) -> (String, Date, Option<u32>, Option<u32>) {
        let x = quick(s, lang);
        (x.title, x.date, x.start, x.end)
    }

    type Case = (&'static str, &'static str, Date, Option<u32>, Option<u32>);

    /// Every sentence is checked; the wrong ones are all listed.
    fn check(lang: Lang, cases: &[Case]) {
        let mut bad = Vec::new();
        for &(s, title, date, start, end) in cases {
            let got = qa(s, lang);
            let want = (title.to_string(), date, start, end);
            if got != want {
                bad.push(format!("  {s:?}\n      got  {got:?}\n      want {want:?}"));
            }
        }
        assert!(bad.is_empty(), "{lang:?}: {} of {} wrong:\n{}", bad.len(), cases.len(), bad.join("\n"));
    }

    #[test]
    fn english_and_french_more() {
        check(
            Lang::En,
            &[
                ("Dentist next friday 3pm", "Dentist", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Gym mon 7am", "Gym", d(11, 16), hm(7, 0), hm(8, 0)),
                ("Rent a van friday", "Rent a van", d(11, 13), None, None),
            ],
        );
        // "mon" is French for "my"
        check(Lang::Fr, &[("Mon rendez-vous jeudi 14h", "Mon rendez-vous", d(11, 12), hm(14, 0), hm(15, 0))]);
    }

    #[test]
    fn spanish() {
        check(
            Lang::Es,
            &[
                ("Comida con Max mañana 12:30", "Comida con Max", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Dentista el viernes a las 15:00", "Dentista", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Reunión el próximo lunes de 10 a 11:30", "Reunión", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Cumpleaños de Ana 20 de noviembre", "Cumpleaños de Ana", d(11, 20), None, None),
                ("Vacaciones 3/12 todo el día", "Vacaciones", d(12, 3), None, None),
                ("Partido pasado mañana 20:00 durante 2 horas", "Partido", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Cena esta noche", "Cena", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Viaje en 2 semanas", "Viaje", d(11, 25), None, None),
                ("Clase sábado a las 9", "Clase", d(11, 14), hm(9, 0), hm(10, 0)),
                ("Cita de las 10 a las 12 el jueves", "Cita", d(11, 12), hm(10, 0), hm(12, 0)),
                // "segunda" is Portuguese for Monday, Spanish for "second"
                ("Segunda reunión mañana", "Segunda reunión", d(11, 12), None, None),
            ],
        );
    }

    #[test]
    fn german() {
        check(
            Lang::De,
            &[
                ("Mittagessen mit Max morgen 12:30", "Mittagessen mit Max", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Zahnarzt am Freitag um 15 Uhr", "Zahnarzt", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Besprechung nächsten Montag von 10 bis 11:30", "Besprechung", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Konzert am 20. November 20:00", "Konzert", d(11, 20), hm(20, 0), hm(21, 0)),
                ("Urlaub 24.12. ganztägig", "Urlaub", d(12, 24), None, None),
                ("Spiel übermorgen 20 Uhr für 2 Stunden", "Spiel", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Kino heute Abend", "Kino", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Reise in 2 Wochen", "Reise", d(11, 25), None, None),
                ("Yoga Dienstag 18.30 Uhr", "Yoga", d(11, 17), hm(18, 30), hm(19, 30)),
                ("Termin 10-12 Uhr", "Termin", d(11, 11), hm(10, 0), hm(12, 0)),
                // "am" starting a title is a word of it
                ("Am Strand grillen Samstag", "Am Strand grillen", d(11, 14), None, None),
            ],
        );
    }

    #[test]
    fn italian() {
        check(
            Lang::It,
            &[
                ("Pranzo con Max domani 12:30", "Pranzo con Max", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Dentista venerdì alle 15", "Dentista", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Riunione lunedì prossimo dalle 10 alle 11:30", "Riunione", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Concerto il 20 novembre alle 21", "Concerto", d(11, 20), hm(21, 0), hm(22, 0)),
                ("Ferie 24/12 tutto il giorno", "Ferie", d(12, 24), None, None),
                ("Partita dopodomani 20:00 per 2 ore", "Partita", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Cena stasera", "Cena", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Viaggio tra 2 settimane", "Viaggio", d(11, 25), None, None),
                ("Lezione giovedi 9:00", "Lezione", d(11, 12), hm(9, 0), hm(10, 0)),
                // "tue" is Italian for "your"
                ("Portare le tue foto giovedì", "Portare le tue foto", d(11, 12), None, None),
            ],
        );
    }

    #[test]
    fn portuguese() {
        check(
            Lang::Pt,
            &[
                ("Almoço com Max amanhã 12:30", "Almoço com Max", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Dentista sexta-feira às 15h", "Dentista", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Reunião na próxima segunda das 10h às 11h30", "Reunião", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Aniversário da Ana 20 de novembro", "Aniversário da Ana", d(11, 20), None, None),
                ("Férias 24/12 o dia todo", "Férias", d(12, 24), None, None),
                ("Jogo depois de amanhã 20h durante 2 horas", "Jogo", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Jantar hoje à noite", "Jantar", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Viagem daqui a 2 semanas", "Viagem", d(11, 25), None, None),
                ("Aula sábado às 9", "Aula", d(11, 14), hm(9, 0), hm(10, 0)),
            ],
        );
    }

    #[test]
    fn dutch() {
        check(
            Lang::Nl,
            &[
                ("Lunch met Max morgen 12:30", "Lunch met Max", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Tandarts vrijdag om 15 uur", "Tandarts", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Vergadering volgende maandag van 10 tot 11:30", "Vergadering", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Concert op 20 november 20:00", "Concert", d(11, 20), hm(20, 0), hm(21, 0)),
                ("Vakantie 24/12 de hele dag", "Vakantie", d(12, 24), None, None),
                ("Wedstrijd overmorgen 20:00 gedurende 2 uur", "Wedstrijd", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Diner vanavond", "Diner", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Reis over 2 weken", "Reis", d(11, 25), None, None),
            ],
        );
    }

    #[test]
    fn polish() {
        check(
            Lang::Pl,
            &[
                ("Lunch z Maxem jutro 12:30", "Lunch z Maxem", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Dentysta w piątek o 15:00", "Dentysta", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Spotkanie w przyszły poniedziałek od 10 do 11:30", "Spotkanie", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Koncert 20 listopada 20:00", "Koncert", d(11, 20), hm(20, 0), hm(21, 0)),
                ("Urlop 24.12 cały dzień", "Urlop", d(12, 24), None, None),
                ("Mecz pojutrze 20:00 przez 2 godziny", "Mecz", d(11, 13), hm(20, 0), hm(22, 0)),
                ("Kolacja dziś wieczorem", "Kolacja", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Wyjazd za 2 tygodnie", "Wyjazd", d(11, 25), None, None),
                ("Basen w środę o 7", "Basen", d(11, 11), hm(7, 0), hm(8, 0)),
                // "Mai" (to Maja) is not May here
                ("Urodziny Mai 3 maja", "Urodziny Mai", Date::new(2027, 5, 3), None, None),
            ],
        );
    }

    #[test]
    fn turkish() {
        check(
            Lang::Tr,
            &[
                ("Max ile öğle yemeği yarın 12:30", "Max ile öğle yemeği", d(11, 12), hm(12, 30), hm(13, 30)),
                ("Dişçi cuma saat 15:00", "Dişçi", d(11, 13), hm(15, 0), hm(16, 0)),
                ("Toplantı gelecek pazartesi 10:00-11:30", "Toplantı", d(11, 16), hm(10, 0), hm(11, 30)),
                ("Konser 20 Kasım 20:00", "Konser", d(11, 20), hm(20, 0), hm(21, 0)),
                ("Tatil 24.12 tüm gün", "Tatil", d(12, 24), None, None),
                ("Maç yarından sonra 20:00", "Maç", d(11, 13), hm(20, 0), hm(21, 0)),
                ("Akşam yemeği bu akşam", "Akşam yemeği", d(11, 11), hm(19, 0), hm(20, 0)),
                ("Gezi 2 hafta sonra", "Gezi", d(11, 25), None, None),
                ("Toplantı salı 10'dan 11:30'a kadar", "Toplantı", d(11, 17), hm(10, 0), hm(11, 30)),
            ],
        );
    }

    #[test]
    fn japanese() {
        check(
            Lang::Ja,
            &[
                ("明日12:30に田中さんとランチ", "田中さんとランチ", d(11, 12), hm(12, 30), hm(13, 30)),
                ("金曜日15時に歯医者", "歯医者", d(11, 13), hm(15, 0), hm(16, 0)),
                ("来週の金曜日 飲み会", "飲み会", d(11, 20), None, None),
                ("来週の月曜日10時から11時半まで会議", "会議", d(11, 16), hm(10, 0), hm(11, 30)),
                ("10時から11時までに会議", "会議", d(11, 11), hm(10, 0), hm(11, 0)),
                ("11月20日 20:00 コンサート", "コンサート", d(11, 20), hm(20, 0), hm(21, 0)),
                ("12月24日 終日 休み", "休み", d(12, 24), None, None),
                ("明後日 午後8時 試合", "試合", d(11, 13), hm(20, 0), hm(21, 0)),
                ("今夜 飲み会", "飲み会", d(11, 11), hm(19, 0), hm(20, 0)),
                ("2027年1月5日12時 フライト", "フライト", Date::new(2027, 1, 5), hm(12, 0), hm(13, 0)),
                ("２０２７年１月５日 フライト", "フライト", Date::new(2027, 1, 5), None, None),
                ("12/3 会議", "会議", d(12, 3), None, None),
                ("3日後 歯医者", "歯医者", d(11, 14), None, None),
                ("会議 明日 10時 2時間", "会議", d(11, 12), hm(10, 0), hm(12, 0)),
                ("田中さんと明日の12時にランチ", "田中さんとランチ", d(11, 12), hm(12, 0), hm(13, 0)),
            ],
        );
    }

    #[test]
    fn chinese() {
        check(
            Lang::Zh,
            &[
                ("明天12:30和小王吃午饭", "和小王吃午饭", d(11, 12), hm(12, 30), hm(13, 30)),
                ("周五下午3点看牙医", "看牙医", d(11, 13), hm(15, 0), hm(16, 0)),
                ("下周一10点到11点半开会", "开会", d(11, 16), hm(10, 0), hm(11, 30)),
                ("11月20日晚上8点音乐会", "音乐会", d(11, 20), hm(20, 0), hm(21, 0)),
                ("12月24日全天休假", "休假", d(12, 24), None, None),
                ("后天20:00比赛", "比赛", d(11, 13), hm(20, 0), hm(21, 0)),
                ("今晚聚餐", "聚餐", d(11, 11), hm(19, 0), hm(20, 0)),
                ("星期三 9点 游泳", "游泳", d(11, 11), hm(9, 0), hm(10, 0)),
                ("下周五 团建", "团建", d(11, 20), None, None),
                ("明天中午和小王吃饭", "和小王吃饭", d(11, 12), hm(12, 0), hm(13, 0)),
            ],
        );
    }

    /// Every weekday and month name of every language (as Plume writes them) is understood whatever the interface
    /// language, and the short month names in their own language.
    #[test]
    fn every_name_of_every_language() {
        for (l, code, _) in plume_ui::lang::ALL {
            for wd in 0..7 {
                let name = plume_ui::dates::day(l, wd).to_lowercase();
                for ui in [Lang::En, Lang::Fr, l] {
                    assert_eq!(weekday(&name, ui), Some(wd), "{code}: {name} with the interface in {ui:?}");
                }
            }
            if matches!(l, Lang::Ja | Lang::Zh) {
                // (written with the day: 11月20日, see `japanese` and `chinese`)
                continue;
            }
            for m in 1..=12 {
                for name in [plume_ui::dates::month(l, m), plume_ui::dates::month_of(l, m)] {
                    let name = name.to_lowercase();
                    for ui in [Lang::En, Lang::Fr, l] {
                        let got = qa(&format!("x 20 {name}"), ui);
                        assert_eq!((got.0.as_str(), got.1.m, got.1.d), ("x", m, 20), "{code}: 20 {name} with the interface in {ui:?}");
                    }
                }
                let short = plume_ui::dates::month_short(l, m).to_lowercase();
                let got = qa(&format!("x 20 {short}"), l);
                assert_eq!((got.0.as_str(), got.1.m, got.1.d), ("x", m, 20), "{code}: 20 {short}");
            }
        }
    }

    /// Nothing typed stops the program (its release build stops at any panic).
    #[test]
    fn odd_text_never_stops_the_program() {
        let odd = [
            "in 99999999999 days",
            "（@会議室",
            "@",
            "@@",
            "12345678901234567890h",
            "99999-01-01",
            "1/1/99999",
            "明日99999時",
            "下",
            "来週の",
            "'a",
            "10'",
            "-",
            "—",
            "11:30'a kadar",
            "2026年",
            "13月40日",
            "0日",
            "下周",
            "x 1 de",
            "daqui a",
            "2 gün",
            "für 99999999 Stunden",
        ];
        for s in odd {
            for lang in [Lang::En, Lang::Ja, Lang::Tr, Lang::Pt] {
                let _ = qa(s, lang);
            }
        }
        assert_eq!(qa("Party in 99999999999 days", Lang::En).1, TODAY);
        assert_eq!(qa("（@会議室", Lang::Ja).0, "");
    }
}

/// Whatever is typed, in any language, the reader answers: it never stops the app (the lead's check, 2026-12-14).
#[cfg(test)]
mod never_stops {
    use super::*;
    use plume_ui::lang::Lang;

    #[test]
    fn any_mix_of_signs_is_read() {
        #[rustfmt::skip]
        const PARTS: &[&str] = &[
            "3", "14", "99", "0", "/", "-", ".", ":", "h", "pm", "am", "a.m", "@", " ", " ", "é", "ü", "ı", "İ", "ß", "１", "４", "：", "月", "日", "時", "分", "半", "年",
            "明日", "来週", "火曜", "午後", "に", "の", "から", "まで", "点", "下午", "周", "星期", "th", "º", "ème", "min", "u", "st", "std", "tomorrow", "demain", "morgen",
            "next", "lundi", "viernes", "wtorek", "salı", "nov", "märz", "grudnia", "in", "za", "for", "bis", "to", "de", "a", "o", "e", "\u{301}", "\u{200d}", "👩‍👩‍👧", "🇫🇷", ",", "，",
        ];
        let today = Date::new(2026, 11, 11);
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let langs = [Lang::En, Lang::Fr, Lang::Es, Lang::De, Lang::It, Lang::Pt, Lang::Nl, Lang::Pl, Lang::Tr, Lang::Ja, Lang::Zh];
        for round in 0..30_000 {
            let n = 1 + next() % 9;
            let text: String = (0..n).map(|_| PARTS[next() % PARTS.len()]).collect();
            let lang = langs[round % langs.len()];
            let _ = parse_in(&text, today, round % 2 == 0, lang);
            let _ = parse_date_in(&text, today, round % 2 == 1, lang);
            let _ = parse_time(&text);
        }
    }
}
