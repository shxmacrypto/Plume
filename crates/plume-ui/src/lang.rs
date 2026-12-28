//! La langue de l'interface, commune aux applis Plume : celle choisie dans l'appli, sinon celle choisie pour Plume
//! (Plume Suite ou le navigateur), sinon celle de Windows. L'anglais et le français sont écrits dans chaque appli ;
//! les autres langues sont des traductions (`tools/i18n`), et un texte sans traduction s'affiche en anglais.

use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lang {
    En = 0,
    Fr = 1,
    Es = 2,
    De = 3,
    It = 4,
    Pt = 5,
    Nl = 6,
    Pl = 7,
    Tr = 8,
    Ja = 9,
    Zh = 10,
}

/// Toutes les langues, dans l'ordre où une liste les montre : (langue, code, son nom dans cette langue).
pub const ALL: [(Lang, &str, &str); 11] = [
    (Lang::En, "en", "English"),
    (Lang::Fr, "fr", "Français"),
    (Lang::Es, "es", "Español"),
    (Lang::De, "de", "Deutsch"),
    (Lang::It, "it", "Italiano"),
    (Lang::Pt, "pt", "Português"),
    (Lang::Nl, "nl", "Nederlands"),
    (Lang::Pl, "pl", "Polski"),
    (Lang::Tr, "tr", "Türkçe"),
    (Lang::Ja, "ja", "日本語"),
    (Lang::Zh, "zh", "简体中文"),
];

impl Lang {
    /// « fr », « es »… (sans tenir compte de la casse ni d'une région : « pt-BR » est « pt »). None : pas une langue
    /// de Plume (« system », « auto », vide…).
    pub fn parse(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        let c = c.split(['-', '_']).next().unwrap_or("");
        ALL.iter().find(|l| l.1 == c).map(|l| l.0)
    }

    pub fn code(self) -> &'static str {
        ALL[self as usize].1
    }

    /// Son nom dans cette langue (« Deutsch »).
    pub fn name(self) -> &'static str {
        ALL[self as usize].2
    }

    /// La langue de Windows (son identifiant principal), l'anglais si ce n'est pas une langue de Plume.
    pub fn windows() -> Lang {
        Self::of_windows_id(unsafe { GetUserDefaultUILanguage() })
    }

    /// La langue d'un identifiant de langue de Windows (ses 10 bits bas : la langue sans la région).
    pub fn of_windows_id(id: u16) -> Lang {
        // le chinois de Plume est le simplifié : Chine et Singapour (ailleurs, l'écriture traditionnelle : l'anglais)
        if matches!(id, 0x0804 | 0x1004) {
            return Lang::Zh;
        }
        match id & 0x3ff {
            0x0c => Lang::Fr,
            0x0a => Lang::Es,
            0x07 => Lang::De,
            0x10 => Lang::It,
            0x16 => Lang::Pt,
            0x13 => Lang::Nl,
            0x15 => Lang::Pl,
            0x1f => Lang::Tr,
            0x11 => Lang::Ja,
            _ => Lang::En,
        }
    }

    /// La langue choisie pour Plume (Plume Suite, sinon le navigateur), sinon celle de Windows.
    pub fn system() -> Lang {
        if let Some(l) = std::env::var("PLUME_SUITE_LANG").ok().and_then(|l| Lang::parse(&l)) {
            return l;
        }
        let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("Plume");
        let read = |f: std::path::PathBuf| std::fs::read_to_string(f).ok();
        // a choice made in Plume Suite decides, "Windows' language" ("system") included; Plume Web's only without one
        match read(base.join("Suite").join("settings.json")).as_deref().and_then(setting_in) {
            Some(choice) => choice.unwrap_or_else(Lang::windows),
            None => read(base.join("plume.json")).as_deref().and_then(chosen_in).unwrap_or_else(Lang::windows),
        }
    }
}

/// La langue écrite dans un fichier de réglages de Plume : `"lang":"es"` (avec ou sans espaces).
pub fn chosen_in(cfg: &str) -> Option<Lang> {
    setting_in(cfg).flatten()
}

/// Le réglage `"lang"` d'un fichier : None s'il n'y en a pas ; Some(None) pour « system » (ou ce qui n'est pas une
/// langue de Plume), c'est-à-dire la langue de Windows.
fn setting_in(cfg: &str) -> Option<Option<Lang>> {
    let at = cfg.find("\"lang\"")?;
    let rest = cfg[at + 6..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(Lang::parse(&rest[..rest.find('"')?]))
}

/// 255 : pas encore choisie (c'est alors celle de Plume ou de Windows, lue une fois).
static NOW: AtomicU8 = AtomicU8::new(255);

/// À l'ouverture de l'appli et quand son réglage change : `setting` est le réglage de l'appli (« fr », « es »…),
/// et tout le reste (« system », « auto », vide) veut dire la langue de Plume ou de Windows.
pub fn choose(setting: &str) {
    NOW.store(Lang::parse(setting).unwrap_or_else(Lang::system) as u8, Ordering::Relaxed);
}

/// La langue de l'interface en ce moment.
pub fn current() -> Lang {
    let n = NOW.load(Ordering::Relaxed);
    if n == 255 {
        let l = Lang::system();
        NOW.store(l as u8, Ordering::Relaxed);
        return l;
    }
    ALL[(n as usize).min(ALL.len() - 1)].0
}

/// La langue en cours quand ce n'est ni l'anglais ni le français : une de celles qui sont des traductions.
pub fn more() -> Option<Lang> {
    Some(current()).filter(|l| !matches!(l, Lang::En | Lang::Fr))
}

/// Whether `l` writes "1,5" rather than "1.5": all but English, Japanese and Chinese.
pub fn decimal_comma(l: Lang) -> bool {
    !matches!(l, Lang::En | Lang::Ja | Lang::Zh)
}

/// What groups the thousands in `l`: "1,234,567", "1 234 567", "1.234.567".
pub fn thousands(l: Lang) -> char {
    match l {
        Lang::En | Lang::Ja | Lang::Zh => ',',
        Lang::Fr => '\u{202f}',
        Lang::Pl => '\u{a0}',
        _ => '.',
    }
}

/// A whole number as `l` writes it: 1234567 is "1,234,567" in English, "1.234.567" in German.
pub fn count(l: Lang, n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(thousands(l));
        }
        out.push(ch);
    }
    out
}

/// A number written with a point and no thousands ("1.5", "0.56 ms"), with the decimal mark of `l`. To be shown only:
/// a file, a log or another program's argument keeps the point.
pub fn decimal(l: Lang, english: &str) -> String {
    if decimal_comma(l) { english.replace('.', ",") } else { english.to_string() }
}

/// A size written in English ("3.4 MB", "820 KB", "12 B") as `l` writes it: "3,4 Mo" in French, "3,4 MB" where the
/// decimal mark is a comma.
pub fn size(l: Lang, english: &str) -> String {
    let s = decimal(l, english);
    match s.strip_suffix('B') {
        Some(n) if l == Lang::Fr => format!("{n}o"),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_as_each_language_writes_them() {
        assert_eq!(size(Lang::En, "3.4 MB"), "3.4 MB");
        assert_eq!(size(Lang::Fr, "3.4 MB"), "3,4 Mo");
        assert_eq!(size(Lang::Fr, "12 B"), "12 o");
        assert_eq!(size(Lang::De, "2.50 GB"), "2,50 GB");
        assert_eq!(size(Lang::Ja, "2.50 GB"), "2.50 GB");
    }

    /// In the order of `Lang`: a number, a size and a duration in every language.
    #[test]
    fn numbers_as_each_language_writes_them() {
        let wanted = [
            ("1,234,567", "7.5 GB", "0.56 ms"),
            ("1\u{202f}234\u{202f}567", "7,5 Go", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1\u{a0}234\u{a0}567", "7,5 GB", "0,56 ms"),
            ("1.234.567", "7,5 GB", "0,56 ms"),
            ("1,234,567", "7.5 GB", "0.56 ms"),
            ("1,234,567", "7.5 GB", "0.56 ms"),
        ];
        for ((l, code, _), (n, s, d)) in ALL.into_iter().zip(wanted) {
            assert_eq!(count(l, 1_234_567), n, "{code}");
            assert_eq!(size(l, "7.5 GB"), s, "{code}");
            assert_eq!(decimal(l, "0.56 ms"), d, "{code}");
            // nothing to group, nothing to change
            assert_eq!((count(l, 0), count(l, 999)), ("0".into(), "999".into()), "{code}");
            assert_eq!(decimal(l, "1500"), "1500", "{code}");
        }
        assert_eq!(count(Lang::De, 1000), "1.000");
        assert_eq!(count(Lang::En, u64::MAX), "18,446,744,073,709,551,615");
    }

    #[test]
    fn codes_and_names() {
        for (i, (l, code, name)) in ALL.iter().enumerate() {
            assert_eq!(*l as usize, i, "une langue est à sa place dans la liste");
            assert_eq!((Lang::parse(code), l.code(), l.name()), (Some(*l), *code, *name));
        }
        assert_eq!(Lang::parse(" PT-br "), Some(Lang::Pt));
        assert_eq!(Lang::parse("es_MX"), Some(Lang::Es));
        for none in ["", "system", "auto", "xx", "english"] {
            assert_eq!(Lang::parse(none), None, "{none}");
        }
    }

    #[test]
    fn windows_languages() {
        // français de France et du Canada, espagnol d'Espagne et du Mexique, portugais du Brésil et du Portugal
        for (id, l) in [(0x040c, Lang::Fr), (0x0c0c, Lang::Fr), (0x0c0a, Lang::Es), (0x080a, Lang::Es), (0x0416, Lang::Pt), (0x0816, Lang::Pt)] {
            assert_eq!(Lang::of_windows_id(id), l);
        }
        for (id, l) in [(0x0407, Lang::De), (0x0410, Lang::It), (0x0413, Lang::Nl), (0x0415, Lang::Pl), (0x041f, Lang::Tr), (0x0409, Lang::En)] {
            assert_eq!(Lang::of_windows_id(id), l);
        }
        // une langue que Plume ne parle pas : l'anglais
        assert_eq!(Lang::of_windows_id(0x0412), Lang::En);
        // japonais ; chinois simplifié (Chine, Singapour) mais pas le traditionnel (Taïwan, Hong Kong)
        for (id, l) in [(0x0411, Lang::Ja), (0x0804, Lang::Zh), (0x1004, Lang::Zh), (0x0404, Lang::En), (0x0c04, Lang::En)] {
            assert_eq!(Lang::of_windows_id(id), l);
        }
    }

    #[test]
    fn a_settings_file() {
        assert_eq!(chosen_in(r#"{"theme":"dark","lang":"de"}"#), Some(Lang::De));
        assert_eq!(chosen_in("{\n  \"lang\" : \"fr\"\n}"), Some(Lang::Fr));
        // « system » ou rien : pas un choix
        assert_eq!(chosen_in(r#"{"lang":"system"}"#), None);
        assert_eq!(chosen_in(r#"{"language":"de"}"#), None);
        assert_eq!(chosen_in("{}"), None);
    }

    /// Which file decides, for every combination of Plume Suite's settings and Plume Web's `plume.json`.
    #[test]
    fn suite_then_web_then_windows() {
        let _env = crate::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let win = Lang::windows();
        // a language that is not Windows', for Plume Web and for Plume Suite
        let web_lang = if win == Lang::Fr { Lang::De } else { Lang::Fr };
        let suite_lang = if win == Lang::Es { Lang::It } else { Lang::Es };
        let web = format!(r#"{{"cfg":{{"lang":"{}","theme":"dark"}}}}"#, web_lang.code());
        let suite = format!(r#"{{"lang":"{}","theme":"dark"}}"#, suite_lang.code());
        let suite_system = r#"{"lang":"system","theme":"dark"}"#;
        let suite_other = r#"{"theme":"dark"}"#;
        let web_auto = r#"{"cfg":{"lang":"auto"}}"#;
        // (Suite\settings.json, plume.json, the language of the interface)
        let table: [(Option<&str>, Option<&str>, Lang); 12] = [
            (None, None, win),
            (None, Some(&web), web_lang),
            (None, Some(web_auto), win),
            (Some(&suite), None, suite_lang),
            (Some(&suite), Some(&web), suite_lang),
            // "Windows' language" chosen in Plume Suite: Windows', whatever Plume Web says
            (Some(suite_system), None, win),
            (Some(suite_system), Some(&web), win),
            (Some(suite_system), Some(web_auto), win),
            // Plume Suite's file without a language: Plume Web's choice, otherwise Windows'
            (Some(suite_other), Some(&web), web_lang),
            (Some(suite_other), None, win),
            (Some(""), Some(&web), web_lang),
            (Some(suite_other), Some(web_auto), win),
        ];
        let base = std::env::temp_dir().join(format!("plume-lang-{}", std::process::id()));
        let plume = base.join("Plume");
        std::fs::create_dir_all(plume.join("Suite")).unwrap();
        let before = (std::env::var_os("LOCALAPPDATA"), std::env::var_os("PLUME_SUITE_LANG"));
        unsafe {
            std::env::set_var("LOCALAPPDATA", &base);
            std::env::remove_var("PLUME_SUITE_LANG");
        }
        let mut wrong = vec![];
        for (suite, web, want) in table {
            for (file, text) in [(plume.join("Suite").join("settings.json"), suite), (plume.join("plume.json"), web)] {
                match text {
                    Some(t) => std::fs::write(&file, t).unwrap(),
                    None => {
                        let _ = std::fs::remove_file(&file);
                    }
                }
            }
            let got = Lang::system();
            if got != want {
                wrong.push(format!("Suite {suite:?}, Web {web:?}: {got:?} instead of {want:?}"));
            }
        }
        unsafe {
            match before.0 {
                Some(v) => std::env::set_var("LOCALAPPDATA", v),
                None => std::env::remove_var("LOCALAPPDATA"),
            }
            if let Some(v) = before.1 {
                std::env::set_var("PLUME_SUITE_LANG", v);
            }
        }
        let _ = std::fs::remove_dir_all(&base);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
