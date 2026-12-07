//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Create's own choice, else the suite's, else Windows').

use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(false);

pub fn set(lang: &str) {
    let fr = match lang {
        "fr" => true,
        "en" => false,
        _ => system_french(),
    };
    // the other languages (plume-ui `lang`, the generated `i18n_more`): French then steps aside
    plume_ui::lang::choose(lang);
    FR.store(fr && plume_ui::lang::more().is_none(), Ordering::Relaxed);
}

pub fn french() -> bool {
    FR.load(Ordering::Relaxed)
}

fn system_french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

/// `{a}`, `{b}`… filled in order.
pub fn fill(s: &str, args: &[&str]) -> String {
    let mut out = s.to_string();
    for (i, a) in args.iter().enumerate() {
        let key = format!("{{{}}}", (b'a' + i as u8) as char);
        out = out.replace(&key, a);
    }
    out
}

pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if !french() {
        return en;
    }
    fr(en)
}

include!("i18n_fr.rs");

/// Tests that change the language take this first (the language is global).
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_and_holes() {
        let _l = TEST_LOCK.lock();
        assert_eq!(fill("{a} × {b}", &["1080", "1920"]), "1080 × 1920");
        set("fr");
        assert_eq!(tr("Layers"), "Calques");
        assert_eq!(tr("Export"), "Exporter");
        set("en");
        assert_eq!(tr("Layers"), "Layers");
    }
}
