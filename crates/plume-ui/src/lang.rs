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
        for f in [base.join("Suite").join("settings.json"), base.join("plume.json")] {
            if let Some(l) = std::fs::read_to_string(f).ok().and_then(|cfg| chosen_in(&cfg)) {
                return l;
            }
        }
        Lang::windows()
    }
}

/// La langue écrite dans un fichier de réglages de Plume : `"lang":"es"` (avec ou sans espaces).
pub fn chosen_in(cfg: &str) -> Option<Lang> {
    let at = cfg.find("\"lang\"")?;
    let rest = cfg[at + 6..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Lang::parse(&rest[..rest.find('"')?])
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
