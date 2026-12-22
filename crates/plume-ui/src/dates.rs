//! Dates as each of Plume's languages writes them: the names of the months and of the days, the order of a date,
//! "today" and "yesterday". One place for every app, so that a new language is added once.
//!
//! Months are 1 to 12; days of the week are 0 = Monday to 6 = Sunday. English and French read exactly as the apps
//! wrote them before this module existed.

use crate::lang::Lang;

/// The language of the dates of an app that keeps its own English / French switch: one of the translated languages
/// when it is chosen, otherwise French or English.
pub fn lang(french: bool) -> Lang {
    crate::lang::more().unwrap_or(if french { Lang::Fr } else { Lang::En })
}

// in the order of `Lang`
const MONTHS: [[&str; 12]; 11] = [
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
    ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"],
    ["styczeń", "luty", "marzec", "kwiecień", "maj", "czerwiec", "lipiec", "sierpień", "wrzesień", "październik", "listopad", "grudzień"],
    ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
];

/// Polish names a month differently after a day ("5 grudnia").
const MONTHS_PL_OF: [&str; 12] =
    ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];

const MONTHS_SHORT: [[&str; 12]; 11] = [
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
    ["jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.", "dez."],
    ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"],
    ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"],
    ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
];

const DAYS: [[&str; 7]; 11] = [
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
    ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"],
    ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
    ["lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato", "domenica"],
    ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"],
    ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"],
    ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"],
    ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"],
    ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"],
    ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"],
];

const DAYS_SHORT: [[&str; 7]; 11] = [
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
    ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
    ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
    ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"],
    ["ma", "di", "wo", "do", "vr", "za", "zo"],
    ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."],
    ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
    ["月", "火", "水", "木", "金", "土", "日"],
    ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
];

/// One letter per day, for the column heads of a small month.
const DAYS_LETTER: [[&str; 7]; 11] = [
    ["M", "T", "W", "T", "F", "S", "S"],
    ["L", "M", "M", "J", "V", "S", "D"],
    ["L", "M", "X", "J", "V", "S", "D"],
    ["M", "D", "M", "D", "F", "S", "S"],
    ["L", "M", "M", "G", "V", "S", "D"],
    ["S", "T", "Q", "Q", "S", "S", "D"],
    ["M", "D", "W", "D", "V", "Z", "Z"],
    ["P", "W", "Ś", "C", "P", "S", "N"],
    ["P", "S", "Ç", "P", "C", "C", "P"],
    ["月", "火", "水", "木", "金", "土", "日"],
    ["一", "二", "三", "四", "五", "六", "日"],
];

const TODAY: [&str; 11] = ["Today", "Aujourd'hui", "Hoy", "Heute", "Oggi", "Hoje", "Vandaag", "Dzisiaj", "Bugün", "今日", "今天"];
const YESTERDAY: [&str; 11] = ["Yesterday", "Hier", "Ayer", "Gestern", "Ieri", "Ontem", "Gisteren", "Wczoraj", "Dün", "昨日", "昨天"];

fn mi(m: u32) -> usize {
    (m.clamp(1, 12) - 1) as usize
}

/// "November" / "novembre" / "November" / "11月".
pub fn month(l: Lang, m: u32) -> &'static str {
    MONTHS[l as usize][mi(m)]
}

/// The month after a day: the same name, except in Polish ("11 listopada").
pub fn month_of(l: Lang, m: u32) -> &'static str {
    if l == Lang::Pl { MONTHS_PL_OF[mi(m)] } else { month(l, m) }
}

/// "Nov" / "nov." / "Nov." / "11月".
pub fn month_short(l: Lang, m: u32) -> &'static str {
    MONTHS_SHORT[l as usize][mi(m)]
}

/// "Wednesday" / "mercredi" / "Mittwoch" / "水曜日" (0 = Monday).
pub fn day(l: Lang, wd: u32) -> &'static str {
    DAYS[l as usize][wd as usize % 7]
}

/// "Wed" / "mer." / "Mi" / "水".
pub fn day_short(l: Lang, wd: u32) -> &'static str {
    DAYS_SHORT[l as usize][wd as usize % 7]
}

/// "W" / "M" / "水": the column heads of a small month.
pub fn day_letter(l: Lang, wd: u32) -> &'static str {
    DAYS_LETTER[l as usize][wd as usize % 7]
}

/// "Today", with a capital where the language has one.
pub fn today(l: Lang) -> &'static str {
    TODAY[l as usize]
}

/// "Yesterday".
pub fn yesterday(l: Lang) -> &'static str {
    YESTERDAY[l as usize]
}

/// The first letter as a capital (a date at the start of a line or as a title).
pub fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// "November 2026" / "Novembre 2026" / "Noviembre de 2026" / "2026年11月": a title.
pub fn month_year(l: Lang, y: i64, m: u32) -> String {
    match l {
        Lang::Ja | Lang::Zh => format!("{y}年{m}月"),
        Lang::Es | Lang::Pt => cap(&format!("{} de {y}", month(l, m))),
        _ => cap(&format!("{} {y}", month(l, m))),
    }
}

/// The number of a day in a date: the first of a month has its own form in French ("1er"), Italian and Portuguese ("1º").
fn day_number(l: Lang, d: u32) -> String {
    match (l, d) {
        (Lang::Fr, 1) => "1er".into(),
        (Lang::It | Lang::Pt, 1) => "1º".into(),
        _ => d.to_string(),
    }
}

/// "November 11" / "11 novembre" / "11. November" / "11 de noviembre" / "11 listopada" / "11月11日".
pub fn day_month(l: Lang, d: u32, m: u32) -> String {
    match l {
        Lang::En => format!("{} {d}", month(l, m)),
        Lang::De => format!("{d}. {}", month(l, m)),
        Lang::Es | Lang::Pt => format!("{} de {}", day_number(l, d), month(l, m)),
        Lang::Ja | Lang::Zh => format!("{m}月{d}日"),
        _ => format!("{} {}", day_number(l, d), month_of(l, m)),
    }
}

/// "Nov 11" / "11 nov." / "11. Nov." / "11 de nov." / "11月11日".
pub fn day_month_short(l: Lang, d: u32, m: u32) -> String {
    match l {
        Lang::En => format!("{} {d}", month_short(l, m)),
        Lang::De => format!("{d}. {}", month_short(l, m)),
        Lang::Pt => format!("{} de {}", day_number(l, d), month_short(l, m)),
        Lang::Ja | Lang::Zh => format!("{m}月{d}日"),
        _ => format!("{} {}", day_number(l, d), month_short(l, m)),
    }
}

/// A day and month followed by its year, the way the language joins them.
fn with_year(l: Lang, date: String, d: u32, m: u32, y: i64) -> String {
    match l {
        Lang::En => format!("{date}, {y}"),
        Lang::Es | Lang::Pt => format!("{date} de {y}"),
        Lang::Ja | Lang::Zh => format!("{y}年{m}月{d}日"),
        _ => format!("{date} {y}"),
    }
}

/// "November 11, 2026" / "11 novembre 2026" / "11. November 2026" / "2026年11月11日".
pub fn date(l: Lang, d: u32, m: u32, y: i64) -> String {
    with_year(l, day_month(l, d, m), d, m, y)
}

/// "Nov 11, 2026" / "11 nov. 2026" / "11. Nov. 2026" / "2026年11月11日".
pub fn date_short(l: Lang, d: u32, m: u32, y: i64) -> String {
    with_year(l, day_month_short(l, d, m), d, m, y)
}

/// "Wednesday, November 11" / "mercredi 11 novembre" / "Mittwoch, 11. November" / "11 Kasım Çarşamba" /
/// "11月11日水曜日", and with the year when one is given. Not capitalised: see [`cap`].
pub fn long_date(l: Lang, wd: u32, d: u32, m: u32, year: Option<i64>) -> String {
    let name = day(l, wd);
    match l {
        Lang::Fr => {
            let s = format!("{name} {}", day_month(l, d, m));
            match year {
                Some(y) => format!("{s} {y}"),
                None => s,
            }
        }
        Lang::Tr => match year {
            Some(y) => format!("{d} {} {y} {name}", month(l, m)),
            None => format!("{d} {} {name}", month(l, m)),
        },
        Lang::Ja | Lang::Zh => match year {
            Some(y) => format!("{y}年{m}月{d}日{name}"),
            None => format!("{m}月{d}日{name}"),
        },
        Lang::It | Lang::Nl => {
            let s = format!("{name} {}", day_month(l, d, m));
            match year {
                Some(y) => format!("{s} {y}"),
                None => s,
            }
        }
        _ => {
            let s = day_month(l, d, m);
            match year {
                Some(y) => format!("{name}, {}", with_year(l, s, d, m, y)),
                None => format!("{name}, {s}"),
            }
        }
    }
}

/// A few days of one month: "November 9 – 15, 2026" / "9 – 15 novembre 2026" / "9. – 15. November 2026" /
/// "2026年11月9日 – 15日".
pub fn days_of_month(l: Lang, a: u32, b: u32, m: u32, y: i64) -> String {
    match l {
        Lang::En => format!("{} {a} – {b}, {y}", month(l, m)),
        Lang::De => format!("{a}. – {b}. {} {y}", month(l, m)),
        Lang::Es | Lang::Pt => format!("{} – {b} de {} de {y}", day_number(l, a), month(l, m)),
        Lang::Ja | Lang::Zh => format!("{y}年{m}月{a}日 – {b}日"),
        _ => format!("{} – {b} {} {y}", day_number(l, a), month_of(l, m)),
    }
}

/// Two days of one year, in two months: "Nov 30 – Dec 6, 2026" / "30. Nov. – 6. Dez. 2026" /
/// "2026年11月30日 – 12月6日".
pub fn days_of_year(l: Lang, a: (u32, u32), b: (u32, u32), y: i64) -> String {
    let (first, last) = (day_month_short(l, a.0, a.1), day_month_short(l, b.0, b.1));
    match l {
        // (French kept the comma of the English form; it stays as it was)
        Lang::En | Lang::Fr => format!("{first} – {last}, {y}"),
        Lang::Es | Lang::Pt => format!("{first} – {last} de {y}"),
        Lang::Ja | Lang::Zh => format!("{y}年{first} – {last}"),
        _ => format!("{first} – {last} {y}"),
    }
}

/// Two days of two years: "Dec 29 2025 – Jan 4 2026" / "2025年12月29日 – 2026年1月4日".
pub fn days_of_years(l: Lang, a: (u32, u32, i64), b: (u32, u32, i64)) -> String {
    match l {
        Lang::En | Lang::Fr => format!("{} {} – {} {}", day_month_short(l, a.0, a.1), a.2, day_month_short(l, b.0, b.1), b.2),
        _ => format!("{} – {}", date_short(l, a.0, a.1, a.2), date_short(l, b.0, b.1, b.2)),
    }
}

/// How long ago, from a number of days: "today", "yesterday", "3 days ago", "5 months ago", "2 years ago", in the
/// middle of a line (no capital where the language has none).
pub fn ago(l: Lang, days: u64) -> String {
    match days {
        0 if l == Lang::Fr => return "aujourd’hui".into(),
        0 => return today(l).to_lowercase(),
        1 => return yesterday(l).to_lowercase(),
        _ => {}
    }
    // 0 = days, 1 = months, 2 = years
    let (n, unit) = match days {
        2..=60 => (days, 0),
        61..=730 => (days / 30, 1),
        _ => (days / 365, 2),
    };
    // Polish: 2 to 4 (but not 12 to 14) take one plural, the rest another
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    match l {
        Lang::En => format!("{n} {} ago", ["days", "months", "years"][unit]),
        Lang::Fr => format!("il y a {n} {}", ["jours", "mois", "ans"][unit]),
        Lang::Es => format!("hace {n} {}", ["días", "meses", "años"][unit]),
        Lang::De => format!("vor {n} {}", ["Tagen", "Monaten", "Jahren"][unit]),
        Lang::It => format!("{n} {} fa", ["giorni", "mesi", "anni"][unit]),
        Lang::Pt => format!("há {n} {}", ["dias", "meses", "anos"][unit]),
        Lang::Nl => format!("{n} {} geleden", ["dagen", "maanden", "jaar"][unit]),
        Lang::Pl => format!("{n} {} temu", [["dni", "dni"], ["miesięcy", "miesiące"], ["lat", "lata"]][unit][few as usize]),
        Lang::Tr => format!("{n} {} önce", ["gün", "ay", "yıl"][unit]),
        Lang::Ja => format!("{n} {}", ["日前", "か月前", "年前"][unit]),
        Lang::Zh => format!("{n} {}", ["天前", "个月前", "年前"][unit]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::ALL;

    #[test]
    fn english_and_french_read_as_before() {
        assert_eq!(month_year(Lang::En, 2026, 11), "November 2026");
        assert_eq!(month_year(Lang::Fr, 2026, 11), "Novembre 2026");
        assert_eq!(long_date(Lang::En, 2, 11, 11, None), "Wednesday, November 11");
        assert_eq!(long_date(Lang::En, 2, 11, 11, Some(2026)), "Wednesday, November 11, 2026");
        assert_eq!(long_date(Lang::Fr, 2, 11, 11, Some(2026)), "mercredi 11 novembre 2026");
        assert_eq!(long_date(Lang::Fr, 6, 1, 11, None), "dimanche 1er novembre");
        assert_eq!(day_month_short(Lang::En, 9, 11), "Nov 9");
        assert_eq!(day_month_short(Lang::Fr, 9, 11), "9 nov.");
        assert_eq!(days_of_month(Lang::En, 9, 15, 11, 2026), "November 9 – 15, 2026");
        assert_eq!(days_of_month(Lang::Fr, 9, 15, 11, 2026), "9 – 15 novembre 2026");
        assert_eq!(days_of_year(Lang::En, (30, 11), (6, 12), 2026), "Nov 30 – Dec 6, 2026");
        assert_eq!(days_of_years(Lang::Fr, (29, 12, 2025), (4, 1, 2026)), "29 déc. 2025 – 4 janv. 2026");
        assert_eq!((day_short(Lang::En, 2), day_short(Lang::Fr, 2), day_letter(Lang::Fr, 3)), ("Wed", "mer.", "J"));
    }

    #[test]
    fn each_language_writes_its_own_dates() {
        assert_eq!(long_date(Lang::De, 2, 11, 11, Some(2026)), "Mittwoch, 11. November 2026");
        assert_eq!(long_date(Lang::Es, 2, 11, 11, Some(2026)), "miércoles, 11 de noviembre de 2026");
        assert_eq!(long_date(Lang::It, 2, 11, 11, None), "mercoledì 11 novembre");
        assert_eq!(long_date(Lang::Pt, 2, 11, 11, None), "quarta-feira, 11 de novembro");
        assert_eq!(long_date(Lang::Nl, 2, 11, 11, Some(2026)), "woensdag 11 november 2026");
        assert_eq!(long_date(Lang::Pl, 2, 11, 11, Some(2026)), "środa, 11 listopada 2026");
        assert_eq!(long_date(Lang::Tr, 2, 11, 11, Some(2026)), "11 Kasım 2026 Çarşamba");
        assert_eq!(long_date(Lang::Ja, 2, 11, 11, Some(2026)), "2026年11月11日水曜日");
        assert_eq!(long_date(Lang::Zh, 2, 11, 11, None), "11月11日星期三");
        assert_eq!(month_year(Lang::Pl, 2026, 12), "Grudzień 2026");
        assert_eq!(month_year(Lang::Pt, 2026, 12), "Dezembro de 2026");
        assert_eq!(month_year(Lang::Ja, 2026, 12), "2026年12月");
        assert_eq!(date(Lang::Pl, 5, 12, 2026), "5 grudnia 2026");
        assert_eq!(date_short(Lang::De, 5, 12, 2026), "5. Dez. 2026");
        assert_eq!(days_of_month(Lang::De, 9, 15, 11, 2026), "9. – 15. November 2026");
        assert_eq!(days_of_year(Lang::Zh, (30, 11), (6, 12), 2026), "2026年11月30日 – 12月6日");
        assert_eq!(days_of_years(Lang::Ja, (29, 12, 2025), (4, 1, 2026)), "2025年12月29日 – 2026年1月4日");
    }

    #[test]
    fn the_first_of_a_month() {
        assert_eq!((date(Lang::Fr, 1, 11, 2026), day_month_short(Lang::Fr, 1, 12)), ("1er novembre 2026".into(), "1er déc.".into()));
        assert_eq!((date(Lang::It, 1, 5, 2026), date(Lang::Pt, 1, 5, 2026)), ("1º maggio 2026".into(), "1º de maio de 2026".into()));
        assert_eq!(days_of_month(Lang::Fr, 1, 7, 6, 2026), "1er – 7 juin 2026");
        assert_eq!((date(Lang::En, 1, 5, 2026), date(Lang::Es, 1, 5, 2026)), ("May 1, 2026".into(), "1 de mayo de 2026".into()));
    }

    #[test]
    fn how_long_ago() {
        assert_eq!(
            (ago(Lang::En, 0), ago(Lang::En, 1), ago(Lang::En, 3), ago(Lang::En, 150), ago(Lang::En, 800)),
            ("today".into(), "yesterday".into(), "3 days ago".into(), "5 months ago".into(), "2 years ago".into())
        );
        assert_eq!(
            (ago(Lang::Fr, 0), ago(Lang::Fr, 1), ago(Lang::Fr, 3), ago(Lang::Fr, 800)),
            ("aujourd’hui".into(), "hier".into(), "il y a 3 jours".into(), "il y a 2 ans".into())
        );
        assert_eq!((ago(Lang::De, 0), ago(Lang::De, 3), ago(Lang::De, 150)), ("heute".into(), "vor 3 Tagen".into(), "vor 5 Monaten".into()));
        assert_eq!(
            (ago(Lang::Pl, 90), ago(Lang::Pl, 150), ago(Lang::Pl, 800), ago(Lang::Pl, 2000), ago(Lang::Pl, 365 * 22)),
            ("3 miesiące temu".into(), "5 miesięcy temu".into(), "2 lata temu".into(), "5 lat temu".into(), "22 lata temu".into())
        );
        assert_eq!((ago(Lang::Tr, 1), ago(Lang::Ja, 3), ago(Lang::Zh, 150)), ("dün".into(), "3 日前".into(), "5 个月前".into()));
    }

    #[test]
    fn no_language_is_left_in_english() {
        for (l, code, _) in ALL {
            if matches!(l, Lang::En) {
                continue;
            }
            // (months that are the same word in two languages exist: the whole year never is)
            assert_ne!(MONTHS[l as usize], MONTHS[0], "{code}: months");
            assert_ne!(DAYS[l as usize], DAYS[0], "{code}: days");
            assert_ne!(DAYS_SHORT[l as usize], DAYS_SHORT[0], "{code}: short days");
            assert_ne!((today(l), yesterday(l)), ("Today", "Yesterday"), "{code}");
            for m in 1..=12 {
                assert!(!month(l, m).is_empty() && !month_short(l, m).is_empty());
            }
        }
    }
}
