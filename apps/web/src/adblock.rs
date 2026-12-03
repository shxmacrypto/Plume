//! Bloqueur de pubs / traqueurs : ~3 600 domaines (liste Peter Lowe + ajouts), recherche
//! par suffixe dans un HashSet (quelques nanosecondes par requête), liste blanche par site.
use std::collections::HashSet;
use std::sync::{
    OnceLock, RwLock,
    atomic::{AtomicBool, Ordering},
};

/// La liste (assets/adlist.txt), gardée compressée dans l'exe (build.rs).
fn list() -> &'static str {
    static CELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    crate::unpacked(&CELL, include_bytes!(concat!(env!("OUT_DIR"), "/adlist.z")))
}
static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
pub static ON: AtomicBool = AtomicBool::new(true);
/// Sites où l'utilisateur a désactivé le bloqueur.
pub static ALLOW: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Le domaine (ou un domaine parent) est-il dans la liste ?
pub fn listed(host: &str) -> bool {
    if !ON.load(Ordering::Relaxed) {
        return false;
    }
    let set = SET.get_or_init(|| list().lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect());
    let mut h = host;
    loop {
        if set.contains(h) {
            return true;
        }
        match h.split_once('.') {
            Some((_, rest)) if rest.contains('.') => h = rest,
            _ => return false,
        }
    }
}

/// Le bloqueur est-il désactivé sur ce site ?
pub fn allowed(page_host: &str) -> bool {
    ALLOW.read().is_ok_and(|a| a.iter().any(|s| s == page_host))
}

pub fn count() -> usize {
    list().lines().filter(|l| !l.trim().is_empty()).count()
}

/// Mode Lite par site (#5) : bits 1 = JavaScript, 2 = images, 4 = polices web, 8 = lecture auto.
/// None = fonction désactivée (aucun coût).
pub static LITE: RwLock<Option<(u8, std::collections::HashMap<String, u8>)>> = RwLock::new(None);
pub const LITE_JS: u8 = 1;
pub const LITE_IMG: u8 = 2;
pub const LITE_FONT: u8 = 4;
pub const LITE_AUTO: u8 = 8;

/// Ce qui est coupé sur ce site (règle du site, sinon les valeurs par défaut).
pub fn lite(host: &str) -> u8 {
    LITE.read().ok().and_then(|l| l.as_ref().map(|(d, m)| *m.get(host).unwrap_or(d))).unwrap_or(0)
}
